//! Where a Subscription's filter reads from — the route technologies.
//!
//! A filter names what it reads: `stream.file.name`, how the Stream came;
//! `message.Amount`, what the Message says. A property of the Message
//! Context is read here, through [`crate::routable`]. What is in no Context
//! — `message.edi("UNH/2/1")`, a path into the content; `message.size`,
//! what a Message knows of itself; `message.section[0].contract`;
//! `message.OrderNo.regex(r"…")` — is read by the technology that says it
//! reads the name ([`Source::reads`]). ADR-0046, amendments 2026-12-30 and
//! 2026-12-31; the eighth technology, `expression`, went when a filter
//! became an expression itself (ADR-0066).
//!
//! A name is compiled once, when configuration is read, and the compiled
//! [`Reading`] answers every Message after that without parsing it again
//! (ADR-0046, amended 2026-09-27). The capability owns the choice of
//! technology ([`compile`]) and the gathering ([`crate::Gathering`]); a
//! technology owns one reading.

use expression::{JOURNEY, MESSAGE, Name, STREAM, WORK_PROCESS, context_key};
use message::XmipMessage;
use path::Content;

use crate::routable;

/// A route technology: compiles the names it reads from a Message.
pub trait Source: Send + Sync {
    /// The manifest leaf: `content`, `metadata`, `contract`, `regex`,
    /// `header`, `party` or `context`.
    fn technology(&self) -> &'static str;

    /// Whether `name` is this technology's to read.
    fn reads(&self, name: &Name) -> bool;

    /// `name`, one it [`reads`](Self::reads), compiled, once. `sources` is
    /// every technology loaded, for one that reads of what another reads
    /// ([`compile`]).
    ///
    /// # Errors
    /// The name is not one this technology can read, with the reason.
    fn compile(
        &self,
        name: &Name,
        sources: &[&dyn Source],
    ) -> Result<Box<dyn Reading>, ReadingError>;
}

/// One compiled name, read from every Message.
pub trait Reading: Send + Sync {
    /// The value for `message`, or `None` when the Message has no such thing.
    /// A filter treats `None` as nothing promoted, which is a decline with a
    /// reason, not an error. `content` is the first section's, parsed at most
    /// once per form for every reading of the Message; `None` when the
    /// Message has no section.
    ///
    /// # Errors
    /// The Message's content or context cannot be read the way the name
    /// asks, with the reason.
    fn read(
        &self,
        message: &XmipMessage,
        content: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError>;

    /// Why this holds a Message's content whole to read it, where it does —
    /// a path into the content parses all of it — or `None` where it reads
    /// only what the Message carries beside its content. No default: every
    /// reading says. A large Message is never read whole, so what such a
    /// reading would give is left unread for it, and why
    /// ([`crate::Gathering::promote_large`]), and a node refuses to start a
    /// Location or Port that takes large Messages where its Correlation keys
    /// on one ([`crate::Gathering::whole`]; open problem 256).
    fn holds_whole(&self) -> Option<&'static str>;
}

xcore::declare_error!(
    /// Why a technology could not compile a name, or a reading could not
    /// read a Message: the reason alone, which the gathering carries on a
    /// [`SourceError`] beside the name.
    ReadingError
);

/// Why a name could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError {
    /// The name, as the filter writes it.
    pub name: String,
    pub reason: String,
}

impl SourceError {
    #[must_use]
    pub fn new(name: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            reason: reason.into(),
        }
    }
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.name, self.reason)
    }
}

impl std::error::Error for SourceError {}

/// One property of the Message Context, read through [`routable`].
#[derive(Debug)]
pub struct ContextKey {
    name: String,
    key: String,
}

impl ContextKey {
    /// The property `name` reads ([`context_key`]).
    ///
    /// # Errors
    /// It reads none, with what does.
    pub fn of(name: &Name) -> Result<Self, ReadingError> {
        Ok(Self {
            name: name.text().to_string(),
            key: context_key(name).map_err(ReadingError::new)?,
        })
    }
}

impl Reading for ContextKey {
    fn read(
        &self,
        message: &XmipMessage,
        _: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        routable(&self.name, message.context().get(&self.key))
    }

    fn holds_whole(&self) -> Option<&'static str> {
        None
    }
}

/// The technology of `sources` that reads `name`, where one does.
pub(crate) fn source_of<'a>(name: &Name, sources: &[&'a dyn Source]) -> Option<&'a dyn Source> {
    sources.iter().copied().find(|source| source.reads(name))
}

/// `name` compiled by the technology of `sources` that reads it, or as a
/// property of the Message Context where none does: so a set of sources may
/// be empty and a filter over the Context alone still works.
///
/// # Errors
/// Nothing loaded reads it, with the reason.
pub fn compile(name: &Name, sources: &[&dyn Source]) -> Result<Box<dyn Reading>, ReadingError> {
    if let Some(source) = source_of(name, sources) {
        return source.compile(name, sources);
    }
    match name.root() {
        STREAM | MESSAGE => Ok(Box::new(ContextKey::of(name)?)),
        JOURNEY => Err(ReadingError::new(
            "the XmipJourney is created when a filter has matched, so a filter reads none; a Work \
             Process does",
        )),
        WORK_PROCESS => Err(ReadingError::new(
            "it is a Work Process's own value, which its design alone reads",
        )),
        root => Err(ReadingError::new(format!(
            "{root} is nothing a Message has; what is read is {STREAM} and {MESSAGE}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_no_technology_reads_is_refused_in_words() {
        for (name, says) in [
            ("journey.subscription", "created when a filter has matched"),
            ("workprocess.Delivered", "its design alone reads"),
            ("order.id", "order is nothing a Message has"),
            ("message.size", "nothing here reads it"),
            ("message.edi(\"UNH/2/1\")", "nothing here reads it"),
            ("message.file.name", "stream.file.name"),
        ] {
            let name = Name::parse(name).expect("the name should parse");
            let refused = compile(&name, &[])
                .err()
                .expect("what nothing reads should be refused");
            assert!(refused.message.contains(says), "{name}: {refused}");
        }
    }

    #[test]
    fn a_source_error_names_what_was_read() {
        let error = SourceError::new("message.OrderNo.regex(\"(\")", "does not compile");
        assert_eq!(
            error.to_string(),
            "message.OrderNo.regex(\"(\"): does not compile"
        );
    }
}
