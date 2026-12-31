//! The gathering: every property a set of filters names, each compiled once
//! by the route technology its prefix names, and read from every Message
//! into the one [`Promoted`] set routing decides over.
//!
//! What is compiled is only what the filters use. A Message's context is not
//! rendered whole; a property no filter names is never read (ADR-0046,
//! amended 2026-09-27). A property that cannot be read — a prefix no loaded
//! technology provides, a name its technology refuses — is found when it is
//! compiled and kept as that refusal, so every Message it would be read from
//! is refused at arrival with the reason, as ADR-0046 has it, without the
//! name being compiled again.

use std::sync::Arc;

use message::XmipMessage;
use path::Content;

use crate::source::{CONTEXT, Reading, ReadingError, Source, SourceError, split};
use crate::{Promoted, Subscription, routable};

/// One property and its compiled reading, or why it has none.
struct Gathered {
    /// Shared with every [`Promoted`] set it is read into.
    property: Arc<str>,
    technology: String,
    name: String,
    reading: Result<Box<dyn Reading>, SourceError>,
    /// Why its technology holds a Message's content whole to read it,
    /// where it does ([`Source::holds_whole`]).
    whole: Option<&'static str>,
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

/// One context key, read as the context value itself through [`routable`]:
/// a bare name, `context:` when no technology of that name is loaded, and
/// what the `context` and `header` technologies compile a name into.
#[derive(Debug)]
pub struct ContextKey(String);

impl ContextKey {
    /// A reading of the context value held under `key`.
    #[must_use]
    pub const fn new(key: String) -> Self {
        Self(key)
    }
}

impl Reading for ContextKey {
    fn read(
        &self,
        message: &XmipMessage,
        _: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        routable(&self.0, message.context().get(&self.0))
    }
}

impl Gathering {
    /// Compile `properties`, each through the source whose technology it
    /// carries. Context is read from the Message itself when no source
    /// claims it, so a set of sources may be empty and a filter over context
    /// alone still works.
    #[must_use]
    pub fn new(sources: &[&dyn Source], properties: &[&str]) -> Self {
        let gathered = properties
            .iter()
            .map(|property| {
                let (technology, name) = split(property);
                let source = sources
                    .iter()
                    .find(|source| source.technology() == technology);
                let reading = match source {
                    Some(source) => source
                        .compile(name)
                        .map_err(|refused| SourceError::new(technology, name, refused.message)),
                    None if technology == CONTEXT => {
                        Ok(Box::new(ContextKey::new(name.to_string())) as Box<dyn Reading>)
                    }
                    None => Err(SourceError::new(
                        technology,
                        *property,
                        "no route technology of that name is loaded",
                    )),
                };
                Arc::new(Gathered {
                    property: Arc::from(*property),
                    technology: technology.to_string(),
                    name: name.to_string(),
                    reading,
                    whole: source.and_then(|source| source.holds_whole()),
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
        let mut names: Vec<&str> = subscriptions
            .iter()
            .flat_map(|subscription| subscription.filter.names())
            .collect();
        names.sort_unstable();
        names.dedup();
        Self::new(sources, &names)
    }

    /// The properties gathered, in the order they were compiled.
    pub fn properties(&self) -> impl Iterator<Item = &str> {
        self.gathered
            .iter()
            .map(|gathered| gathered.property.as_ref())
    }

    /// Every property gathered whose technology holds a Message's content
    /// whole to read it, and why ([`Source::holds_whole`]): a large Message
    /// leaves it unread ([`Gathering::promote_large`]), and a node refuses
    /// to start a Location or Port that takes large Messages where its
    /// Correlation keys on one (open problem 256).
    pub fn whole(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.gathered
            .iter()
            .filter_map(|gathered| gathered.whole.map(|why| (gathered.property.as_ref(), why)))
    }

    /// Every property that did not compile, and why: a prefix no loaded
    /// technology provides, or a name its technology refuses. A node that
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
    /// 256): a property whose technology holds the content whole to read it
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
            if let Some(why) = gathered.whole.filter(|_| large) {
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
            let value = reading.read(message, content.as_ref()).map_err(|refused| {
                SourceError::new(&gathered.technology, &gathered.name, refused.message)
            })?;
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
        let gathering = Gathering::new(&sources, &["metadata:generation", "MessageType"]);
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
        let all = Gathering::new(&sources, &["metadata:generation", "missing:other"]);
        let keys = all.selecting(&["metadata:generation"]);
        assert!(all.promote(&message()).is_err());
        drop(all);
        let promoted = keys.promote(&message()).expect("only the selected key");
        assert_eq!(promoted.get("metadata:generation"), Some("0"));
        assert_eq!(counting.0.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn context_is_promoted_with_no_source_and_a_technology_adds_what_it_reads() {
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let promoted = promote(&sources, &["MessageType", "metadata:generation"])
            .expect("both properties should be readable");
        assert_eq!(promoted.get("MessageType"), Some("Order"));
        assert_eq!(promoted.get("metadata:generation"), Some("0"));

        let none = promote(&[], &["MessageType"]).expect("the context alone should be readable");
        assert_eq!(none.get("MessageType"), Some("Order"));
        // Neither holds the content whole to read it (`Source::holds_whole`).
        let gathering = Gathering::new(&sources, &["MessageType", "metadata:generation"]);
        assert_eq!(gathering.whole().count(), 0);
    }

    #[test]
    fn only_the_names_the_filters_use_are_gathered_each_once() {
        let filter = |text: &str| Expression::parse(text).expect("the filter should compile");
        let to = |id: &str, text: &str| {
            Subscription::new(id, Subscriber::SendPort(id.to_string()), filter(text))
        };
        let subscriptions = [
            to("a", "MessageType = 'Order' and metadata:generation = 0"),
            to("b", "MessageType = 'Invoice'"),
        ];
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let gathering = Gathering::of(&sources, &subscriptions);
        assert_eq!(
            gathering.properties().collect::<Vec<_>>(),
            vec!["MessageType", "metadata:generation"]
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
        assert_eq!(promoted.names(), vec!["MessageType", "metadata:generation"]);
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

        let promoted = gather(&["MessageType", "Note", "Region"])
            .promote(&message)
            .expect("the message should be readable");
        assert_eq!(promoted.get("MessageType"), Some("Order"));
        assert_eq!(promoted.get("Note"), None);
        assert_eq!(promoted.get("Region"), None);
        let holds = |text: &str| {
            Expression::parse(text)
                .expect("the filter should compile")
                .evaluate(&promoted)
                .holds()
        };
        assert!(holds("exists MessageType"));
        assert!(!holds("exists Note"));
        assert!(!holds("exists Region"));
        assert!(!holds("Note = ''"));

        let refused = gather(&["Blob"])
            .promote(&message)
            .expect_err("bytes should be refused");
        assert_eq!(refused.technology, "context");
        assert_eq!(refused.property, "Blob");
        assert!(refused.reason.contains("3 bytes"));
    }

    #[test]
    fn nothing_read_is_nothing_promoted_and_a_missing_technology_is_an_error() {
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let promoted =
            promote(&sources, &["metadata:nothing"]).expect("the message should be readable");
        assert_eq!(promoted.get("metadata:nothing"), None);

        let missing = Gathering::new(&sources, &["party:sender"])
            .promote(&message())
            .expect_err("a missing party should be refused");
        assert_eq!(missing.technology, "party");
        assert!(missing.to_string().contains("no route technology"));

        let refused = Gathering::new(&sources, &["metadata:color"])
            .promote(&message())
            .expect_err("an unknown property should be refused");
        assert_eq!(refused.property, "color");
    }

    #[test]
    fn what_did_not_compile_is_said_before_any_message_is_read() {
        let counting = Counting::default();
        let sources: [&dyn Source; 1] = [&counting];
        let gathering = Gathering::new(
            &sources,
            &[
                "MessageType",
                "metadata:generation",
                "metadata:color",
                "party:sender",
            ],
        );

        let refused: Vec<(&str, &str)> = gathering
            .refusals()
            .map(|error| (error.technology.as_str(), error.property.as_str()))
            .collect();

        assert_eq!(refused, [("metadata", "color"), ("party", "party:sender")]);
        assert_eq!(
            Gathering::new(&sources, &["MessageType"])
                .refusals()
                .count(),
            0
        );
    }
}
