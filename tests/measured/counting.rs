//! The stand-in source a gathering is tested with, and the Message it
//! reads: what `gathering.rs`'s tests and the module's timing program both
//! promote. Shared, not copied: `.src/gathering.rs` takes it with
//! `#[path]` for its tests, and the includer brings the route's and the
//! Message's names into scope for it (`super`).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::{
    Content, Context, Name, Reading, ReadingError, ScalarValue, Source, XmipMessage, XmipMessageId,
    XmipMessageTreatment,
};

/// The names [`Counting`] reads.
const READS: [&str; 3] = [
    "message.generation",
    "message.section.len()",
    "message.priority",
];

/// Reads `message.generation`, counting how often it compiles a name.
#[derive(Default)]
pub(crate) struct Counting(pub(crate) AtomicUsize);

/// The Message's generation, read.
pub(crate) struct Generation;

/// Nothing, read.
pub(crate) struct Nothing;

impl Source for Counting {
    fn technology(&self) -> &'static str {
        "metadata"
    }

    fn reads(&self, name: &Name) -> bool {
        READS.contains(&name.text())
    }

    fn compile(&self, name: &Name, _: &[&dyn Source]) -> Result<Box<dyn Reading>, ReadingError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        match name.text() {
            "message.generation" => Ok(Box::new(Generation)),
            "message.section.len()" => Ok(Box::new(Nothing)),
            _ => Err(ReadingError::new("not a thing it can say")),
        }
    }
}

impl Reading for Generation {
    fn read(
        &self,
        message: &XmipMessage,
        _: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        Ok(Some(message.generation().to_string()))
    }

    fn holds_whole(&self) -> Option<&'static str> {
        None
    }
}

impl Reading for Nothing {
    fn read(
        &self,
        _: &XmipMessage,
        _: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        Ok(None)
    }

    fn holds_whole(&self) -> Option<&'static str> {
        None
    }
}

/// A Message of type `Order`.
pub(crate) fn message() -> XmipMessage {
    let context = Context::new().with_value("MessageType", ScalarValue::Text("Order".into()));
    XmipMessage::received(
        XmipMessageId::new(1),
        Vec::new(),
        context,
        XmipMessageTreatment::default(),
    )
}
