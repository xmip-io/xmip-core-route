#![forbid(unsafe_code)]

//! The context route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names what it reads, and each name is read by one
//! technology. This one reads a property of the Message Context, by the name
//! `expression::context_key` gives it: what the incoming stream had is
//! `stream.file.name`, what the Message says is `message.Amount`. It reads as
//! the text a filter compares — text as it is, a boolean as `true` or
//! `false`, a number as it prints. Routing reads the same property itself
//! where this technology is not loaded, through the same
//! [`route::ContextKey`], so the two agree: a key the Context does not hold
//! and a `Null` are absent — nothing promoted, so a filter over it declines
//! with its reason, `.is_some()` fails, and empty text does not match. A
//! `Binary` value is refused with a reason, because bytes are not text.
//! ADR-0046, amended 2026-09-24 and 2026-12-31.
//!
//! A route technology does not decide anything: it reads.

use expression::{Name, context_key};
use route::{ContextKey, Reading, ReadingError, Source};

/// The manifest leaf.
pub const TECHNOLOGY: &str = "context";

/// Reads `stream.…` and `message.…` where they name a property of the
/// Message Context.
#[derive(Debug)]
pub struct ContextSource;

impl Source for ContextSource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    fn reads(&self, name: &Name) -> bool {
        context_key(name).is_ok()
    }

    fn compile(&self, name: &Name, _: &[&dyn Source]) -> Result<Box<dyn Reading>, ReadingError> {
        Ok(Box::new(ContextKey::of(name)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use context::Context;
    use message::{XmipMessage, XmipMessageTreatment};
    use route::{Gathering, Promoted, SourceError};
    use xcore::ScalarValue;
    use xcore::XmipMessageId;

    fn message() -> XmipMessage {
        let context = Context::new()
            .with_value("MessageType", ScalarValue::Text("Order".into()))
            .with_value("Amount", ScalarValue::Integer(1500))
            .with_value("Urgent", ScalarValue::Bool(true))
            .with_value("Weight", ScalarValue::Decimal(2.5))
            .with_value("Note", ScalarValue::Null)
            .with_value("Blob", ScalarValue::Binary(vec![0, 1, 2]))
            .with_value("file.name", ScalarValue::Text("order.xml".into()));
        XmipMessage::received(
            XmipMessageId::new(1),
            Vec::new(),
            context,
            XmipMessageTreatment::default(),
        )
    }

    fn promote(sources: &[&dyn Source], names: &[&str]) -> Result<Promoted, SourceError> {
        Gathering::new(sources, names).promote(&message())
    }

    #[test]
    fn text_a_boolean_and_numbers_read_as_the_text_a_filter_compares() {
        for (name, text) in [
            ("message.MessageType", "Order"),
            ("message.Amount", "1500"),
            ("message.Urgent", "true"),
            ("message.Weight", "2.5"),
            ("stream.file.name", "order.xml"),
        ] {
            let promoted =
                promote(&[&ContextSource], &[name]).expect("the property should be readable");
            assert_eq!(promoted.get(name), Some(text), "{name}");
        }
    }

    #[test]
    fn what_is_in_no_context_is_not_its_to_read() {
        assert_eq!(ContextSource.technology(), "context");
        for other in [
            "message.size",
            "message.dot(\"order.id\")",
            "message.file.name",
            "journey.depth",
        ] {
            let name = Name::parse(other).expect("the name should parse");
            assert!(!ContextSource.reads(&name), "{other}");
        }
    }

    /// Loaded or not, a property reads alike.
    #[test]
    fn loaded_or_not_a_property_present_missing_null_and_bytes_reads_alike() {
        let loaded: [&dyn Source; 1] = [&ContextSource];
        for sources in [loaded.as_slice(), &[]] {
            let promoted = promote(
                sources,
                &["message.Amount", "message.Region", "message.Note"],
            )
            .expect("the property should be readable");
            assert_eq!(promoted.get("message.Amount"), Some("1500"));
            assert_eq!(promoted.get("message.Region"), None);
            assert_eq!(promoted.get("message.Note"), None);

            let holds = |text: &str| {
                expression::Expression::parse(text)
                    .expect("the filter should compile")
                    .evaluate(&promoted)
                    .holds()
            };
            assert!(holds("message.Amount.is_some() && message.Amount > 1000"));
            assert!(!holds("message.Region.is_some()"));
            assert!(!holds("message.Note.is_some()"));
            assert!(
                !holds("message.Note == \"\""),
                "a null is absent, not empty text"
            );

            let refused = promote(sources, &["message.Blob"]).expect_err("bytes should be refused");
            assert_eq!(refused.name, "message.Blob");
            assert!(refused.reason.contains("Blob holds 3 bytes"), "{refused}");
        }
    }
}
