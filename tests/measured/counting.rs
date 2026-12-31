//! The stand-in source a gathering is tested with, and the Message it
//! reads: what `gathering.rs`'s tests and the module's timing program both
//! promote. Shared, not copied: `.src/gathering.rs` takes it with
//! `#[path]` for its tests, and the includer brings the route's and the
//! Message's names into scope for it (`super`).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::{
    Content, Context, Reading, ReadingError, ScalarValue, Source, XmipMessage, XmipMessageId,
    XmipMessageTreatment,
};

/// Reads `metadata:generation`, counting how often it compiles a name.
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

    fn compile(&self, name: &str) -> Result<Box<dyn Reading>, ReadingError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        match name {
            "generation" => Ok(Box::new(Generation)),
            "nothing" => Ok(Box::new(Nothing)),
            _ => Err(ReadingError::new("not a thing a Message has")),
        }
    }

    fn holds_whole(&self) -> Option<&'static str> {
        None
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
}

impl Reading for Nothing {
    fn read(
        &self,
        _: &XmipMessage,
        _: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        Ok(None)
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
