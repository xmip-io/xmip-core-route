//! The gathering: every property a set of filters names, each compiled once
//! by the route technology that reads it, and read from every Message
//! into the one [`Promoted`] set routing decides over.
//!
//! What is compiled is only what the filters use. A Message's context is not
//! rendered whole; a property no filter names is never read (ADR-0046,
//! amended 2026-09-27). A property that cannot be read — one no loaded
//! technology reads, or a name its technology refuses — is found when it is
//! compiled and kept as that refusal, so every Message it would be read from
//! is refused at arrival with the reason, as ADR-0046 has it, without the
//! name being compiled again.

use std::collections::BTreeSet;
use std::sync::Arc;

use expression::Name;
use message::XmipMessage;
use path::Content;

use crate::source::{Reading, Source, SourceError, compile, source_of};
use crate::{Promoted, Subscription};

/// One property and its compiled reading, or why it has none.
struct Gathered {
    /// Shared with every [`Promoted`] set it is read into.
    property: Arc<str>,
    /// The technologies that read it: one, and where it reads of what
    /// another reads, that one too.
    technologies: Vec<&'static str>,
    reading: Result<Box<dyn Reading>, SourceError>,
}

impl Gathered {
    fn of(name: &Name, sources: &[&dyn Source]) -> Self {
        Self {
            property: Arc::from(name.text()),
            technologies: technologies(name, sources),
            reading: compile(name, sources)
                .map_err(|refused| SourceError::new(name.text(), refused.message)),
        }
    }
}

fn technologies(name: &Name, sources: &[&dyn Source]) -> Vec<&'static str> {
    let own = source_of(name, sources).map(Source::technology);
    let before = name.before_last();
    let others = before.map(|(before, _)| technologies(&before, sources));
    own.into_iter()
        .chain(others.into_iter().flatten())
        .collect()
}

/// Every property a set of filters names, compiled once.
#[derive(Clone)]
pub struct Gathering {
    gathered: Vec<Arc<Gathered>>,
}

/// The properties gathered: a compiled reading has no words of its own.
impl std::fmt::Debug for Gathering {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let properties = std::fmt::from_fn(|f| f.debug_list().entries(self.properties()).finish());
        f.debug_struct("Gathering")
            .field("properties", &properties)
            .finish_non_exhaustive()
    }
}

impl Gathering {
    /// Compile `properties`, each through the one of `sources` that reads it
    /// ([`compile`]).
    #[must_use]
    pub fn new(sources: &[&dyn Source], properties: &[&str]) -> Self {
        let gathered = properties
            .iter()
            .map(|property| {
                Arc::new(match Name::parse(property) {
                    Ok(name) => Gathered::of(&name, sources),
                    Err(refused) => Gathered {
                        property: Arc::from(*property),
                        technologies: Vec::new(),
                        reading: Err(SourceError::new(*property, refused.message)),
                    },
                })
            })
            .collect();
        Self { gathered }
    }

    /// Share only the compiled readings needed for a particular operation.
    #[must_use]
    pub fn selecting(&self, names: &[&str]) -> Self {
        Self {
            gathered: self
                .gathered
                .iter()
                .filter(|item| names.contains(&item.property.as_ref()))
                .cloned()
                .collect(),
        }
    }

    /// Compile every name `subscriptions`' filters use, each once however
    /// many filters name it.
    #[must_use]
    pub fn of(sources: &[&dyn Source], subscriptions: &[Subscription]) -> Self {
        let mut names: Vec<&Name> = subscriptions
            .iter()
            .flat_map(|subscription| subscription.filter.names())
            .collect();
        names.sort_unstable();
        names.dedup();
        Self {
            gathered: names
                .into_iter()
                .map(|name| Arc::new(Gathered::of(name, sources)))
                .collect(),
        }
    }

    /// The properties gathered, in the order they were compiled.
    pub fn properties(&self) -> impl Iterator<Item = &str> {
        self.gathered
            .iter()
            .map(|gathered| gathered.property.as_ref())
    }

    /// The technologies that read what is gathered, each once: what a node
    /// loads of the route capability.
    #[must_use]
    pub fn technologies(&self) -> BTreeSet<&'static str> {
        self.gathered
            .iter()
            .flat_map(|gathered| gathered.technologies.iter().copied())
            .collect()
    }

    /// Every property gathered whose reading holds a Message's content
    /// whole, and why ([`Reading::holds_whole`]): a large Message
    /// leaves it unread ([`Gathering::promote_large`]), and a node refuses
    /// to start a Location or Port that takes large Messages where its
    /// Correlation keys on one (open problem 256).
    pub fn whole(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.gathered.iter().filter_map(|gathered| {
            let why = gathered.reading.as_ref().ok()?.holds_whole()?;
            Some((gathered.property.as_ref(), why))
        })
    }

    /// Every property that did not compile, and why: one no loaded
    /// technology reads, or a name its technology refuses. A node that
    /// starts with a gathering asks this and refuses to start while it
    /// holds one (ADR-0066 clause 1); [`Gathering::promote`] refuses each
    /// Message with the same reason wherever a gathering is used without
    /// asking.
    pub fn refusals(&self) -> impl Iterator<Item = &SourceError> {
        self.gathered
            .iter()
            .filter_map(|gathered| gathered.reading.as_ref().err())
    }

    /// Read every property from `message`. The first section's content is
    /// parsed at most once per form, whichever readings ask for it.
    ///
    /// # Errors
    /// A property could not be compiled, a reading refused the Message, or a
    /// value it names holds bytes.
    pub fn promote(&self, message: &XmipMessage) -> Result<Promoted, SourceError> {
        self.promoting(message, false)
    }

    /// As [`Gathering::promote`], for a large Message, one over its node's
    /// ceiling that is read a chunk at a time and never whole (open problem
    /// 256): a property whose reading holds the content whole
    /// is left unread, why kept, so a filter naming it is unknown in those
    /// words and declines, and the Message is routed on what it carries
    /// beside its content.
    ///
    /// # Errors
    /// As [`Gathering::promote`].
    pub fn promote_large(&self, message: &XmipMessage) -> Result<Promoted, SourceError> {
        self.promoting(message, true)
    }

    fn promoting(&self, message: &XmipMessage, large: bool) -> Result<Promoted, SourceError> {
        let content = message
            .sections()
            .first()
            .map(|section| Content::of(section.stream()));
        let mut promoted = Promoted::new();
        for gathered in &self.gathered {
            let reading = gathered.reading.as_ref().map_err(Clone::clone)?;
            if let Some(why) = reading.holds_whole().filter(|_| large) {
                promoted = promoted.unread(
                    Arc::clone(&gathered.property),
                    format!(
                        "{} is not read of a large Message, which is read a chunk at a time and \
                         never whole: {why}",
                        gathered.property
                    ),
                );
                continue;
            }
            let value = reading
                .read(message, content.as_ref())
                .map_err(|refused| SourceError::new(&*gathered.property, refused.message))?;
            if let Some(value) = value {
                promoted = promoted.set(Arc::clone(&gathered.property), value);
            }
        }
        Ok(promoted)
    }
}

// Declared here, beside the file, and not in `tests`: a path from an
// inline module passes through a directory named for it that does not
// exist, which Windows forgives and Linux does not. It names the route's
// and the Message's words from here (`super`).
#[cfg(test)]
#[path = "../tests/measured/counting.rs"]
mod counting;
#[cfg(test)]
use {
    crate::ReadingError,
    context::Context,
    message::XmipMessageTreatment,
    xcore::{ScalarValue, XmipMessageId},
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Subscriber;
    use expression::Expression;
    use std::sync::atomic::Ordering;

    use super::counting::{Counting, message};

    fn promote(sources: &[&dyn Source], properties: &[&str]) -> Result<Promoted, SourceError> {
        Gathering::new(sources, properties).promote(&message())
    }

    /// How long each read takes is the timing program's
    /// (tests/measured).
    #[test]
    fn a_name_compiles_once_however_many_messages_read_it() {
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let gathering = Gathering::new(&sources, &["message.generation", "message.MessageType"]);
        let message = message();
        for _ in 0..10_000 {
            let promoted = gathering
                .promote(&message)
                .expect("the message should be readable");
            assert_eq!(promoted.len(), 2);
        }
        assert_eq!(counting.0.load(Ordering::Relaxed), 1, "compiled once");
    }

    #[test]
    fn selected_keys_share_compiled_readings_and_ignore_unrelated_errors() {
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let all = Gathering::new(&sources, &["message.generation", "order.id"]);
        let keys = all.selecting(&["message.generation"]);
        assert!(all.promote(&message()).is_err());
        drop(all);
        let promoted = keys.promote(&message()).expect("only the selected key");
        assert_eq!(promoted.get("message.generation"), Some("0"));
        assert_eq!(counting.0.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn context_is_promoted_with_no_source_and_a_technology_adds_what_it_reads() {
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let promoted = promote(&sources, &["message.MessageType", "message.generation"])
            .expect("both properties should be readable");
        assert_eq!(promoted.get("message.MessageType"), Some("Order"));
        assert_eq!(promoted.get("message.generation"), Some("0"));

        let none =
            promote(&[], &["message.MessageType"]).expect("the context alone should be readable");
        assert_eq!(none.get("message.MessageType"), Some("Order"));
        // Neither holds the content whole to read it (`Reading::holds_whole`).
        let gathering = Gathering::new(&sources, &["message.MessageType", "message.generation"]);
        assert_eq!(gathering.whole().count(), 0);
    }

    #[test]
    fn only_the_names_the_filters_use_are_gathered_each_once() {
        let filter = |text: &str| Expression::parse(text).expect("the filter should compile");
        let to = |id: &str, text: &str| {
            Subscription::new(id, Subscriber::SendPort(id.to_string()), filter(text))
        };
        let subscriptions = [
            to(
                "a",
                "message.MessageType == \"Order\" && message.generation == 0",
            ),
            to("b", "message.MessageType == \"Invoice\""),
        ];
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let gathering = Gathering::of(&sources, &subscriptions);
        assert_eq!(
            gathering.properties().collect::<Vec<_>>(),
            vec!["message.MessageType", "message.generation"]
        );

        let context = Context::new()
            .with_value("MessageType", ScalarValue::Text("Order".into()))
            .with_value("Unused", ScalarValue::Binary(vec![0, 1]));
        let message = XmipMessage::received(
            XmipMessageId::new(3),
            Vec::new(),
            context,
            XmipMessageTreatment::default(),
        );
        let promoted = gathering
            .promote(&message)
            .expect("unused bytes should never be read");
        assert_eq!(
            promoted.names(),
            vec!["message.MessageType", "message.generation"]
        );
    }

    #[test]
    fn a_bare_property_reads_missing_and_null_as_absent_and_refuses_bytes() {
        let context = Context::new()
            .with_value("MessageType", ScalarValue::Text("Order".into()))
            .with_value("Note", ScalarValue::Null)
            .with_value("Blob", ScalarValue::Binary(vec![0, 1, 2]));
        let message = XmipMessage::received(
            XmipMessageId::new(2),
            Vec::new(),
            context,
            XmipMessageTreatment::default(),
        );
        let gather = |properties: &[&str]| Gathering::new(&[], properties);

        let promoted = gather(&["message.MessageType", "message.Note", "message.Region"])
            .promote(&message)
            .expect("the message should be readable");
        assert_eq!(promoted.get("message.MessageType"), Some("Order"));
        assert_eq!(promoted.get("message.Note"), None);
        assert_eq!(promoted.get("message.Region"), None);
        let holds = |text: &str| {
            Expression::parse(text)
                .expect("the filter should compile")
                .evaluate(&promoted)
                .holds()
        };
        assert!(holds("message.MessageType.is_some()"));
        assert!(!holds("message.Note.is_some()"));
        assert!(!holds("message.Region.is_some()"));
        assert!(!holds("message.Note == \"\""));

        let refused = gather(&["message.Blob"])
            .promote(&message)
            .expect_err("bytes should be refused");
        assert_eq!(refused.name, "message.Blob");
        assert!(refused.reason.contains("3 bytes"));
    }

    #[test]
    fn nothing_read_is_nothing_promoted_and_a_missing_technology_is_an_error() {
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let promoted =
            promote(&sources, &["message.section.len()"]).expect("the message should be readable");
        assert_eq!(promoted.get("message.section.len()"), None);

        let missing = Gathering::new(&sources, &["message.edi(\"UNH/2/1\")"])
            .promote(&message())
            .expect_err("a path no loaded technology reads should be refused");
        assert!(missing.reason.contains("nothing here reads it"));

        let refused = Gathering::new(&sources, &["message.priority"])
            .promote(&message())
            .expect_err("an unknown property should be refused");
        assert_eq!(refused.name, "message.priority");
    }

    #[test]
    fn what_did_not_compile_is_said_before_any_message_is_read() {
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let gathering = Gathering::new(
            &sources,
            &[
                "message.MessageType",
                "message.generation",
                "message.priority",
                "message.edi(\"UNH/2/1\")",
            ],
        );

        let refused: Vec<&str> = gathering
            .refusals()
            .map(|error| error.name.as_str())
            .collect();

        assert_eq!(refused, ["message.priority", "message.edi(\"UNH/2/1\")"]);
        assert_eq!(
            Gathering::new(&sources, &["message.MessageType"])
                .refusals()
                .count(),
            0
        );
    }
}
