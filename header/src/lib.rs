#![forbid(unsafe_code)]

//! The header route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names what it reads, and each name is read by one
//! technology. This one reads what the transport delivered beside the bytes:
//! `stream.<protocol>.header["<name>"]` is the header called `<name>` that
//! `<protocol>` carried. The name's case counts exactly where the protocol
//! says it does: `stream.http.header["content-type"]` and
//! `stream.http.header["Content-Type"]` read one property because HTTP folds
//! field names, while `stream.kafka.header["Trace-Id"]` and
//! `stream.kafka.header["trace-id"]` read two because Kafka does not —
//! `context::property::HEADER_CASE_FOLDING` is the one table. ADR-0046,
//! amendment 2026-12-31.
//!
//! **Whose header it is, is part of its name.** A transport writes a header
//! into the Message Context under `<protocol>.header.<name>`, built by
//! `context::property::header`, and `expression::context_key` names it
//! through the same builder (the owner, 2026-09-24; ADR-0019, amendment
//! 2026-09-24). A header value reads through `route::routable`, as every
//! context value a filter names does: as the text it was, a `Null` absent
//! and bytes refused (ADR-0046, amended 2026-09-24).
//!
//! A route technology does not decide anything: it reads.

use context::property;
use expression::{Name, context_key};
use route::{ContextKey, Reading, ReadingError, Source};

/// The manifest leaf.
pub const TECHNOLOGY: &str = "header";

/// Reads `stream.<protocol>.header["<name>"]`.
#[derive(Debug)]
pub struct HeaderSource;

impl Source for HeaderSource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    fn reads(&self, name: &Name) -> bool {
        context_key(name).is_ok_and(|key| property::header_of(&key).is_some())
    }

    /// The context key, built once: the builder folds what the protocol
    /// folds, so every Message after is one exact lookup, and case is kept
    /// wherever it counts.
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
            .with_value(
                property::header("http", codec::header::CONTENT_TYPE),
                ScalarValue::Text(codec::mime::JSON.into()),
            )
            .with_value(
                property::header("http", codec::header::CONTENT_LENGTH),
                ScalarValue::Integer(42),
            )
            .with_value(property::header("http", "X-Empty"), ScalarValue::Null)
            .with_value(
                property::header("http", "X-Bytes"),
                ScalarValue::Binary(vec![1, 2]),
            )
            .with_value(
                property::header("amqp", "content-type"),
                ScalarValue::Text(codec::mime::PLAIN_TEXT.into()),
            )
            .with_value(
                property::header("kafka", "trace.id"),
                ScalarValue::Text("4bf92f35".into()),
            )
            .with_value(
                property::header("kafka", "Trace-Id"),
                ScalarValue::Text("upper".into()),
            )
            .with_value(
                property::header("kafka", "trace-id"),
                ScalarValue::Text("lower".into()),
            )
            .with_value("MessageType", ScalarValue::Text("Order".into()));
        XmipMessage::received(
            XmipMessageId::new(1),
            Vec::new(),
            context,
            XmipMessageTreatment::default(),
        )
    }

    fn promote(properties: &[&str]) -> Result<Promoted, SourceError> {
        Gathering::new(&[&HeaderSource], properties).promote(&message())
    }

    fn read(name: &str) -> Result<Option<String>, SourceError> {
        let (protocol, called) = name.split_once('.').expect("a protocol and a name");
        let property = format!("stream.{protocol}.header[\"{called}\"]");
        Ok(promote(&[property.as_str()])?
            .get(&property)
            .map(str::to_string))
    }

    #[test]
    fn a_header_reads_whatever_case_the_filter_spells_it_in() {
        let json = Some(codec::mime::JSON.to_string());
        assert_eq!(
            read("http.content-type").expect("the lowercase name should read"),
            json
        );
        assert_eq!(
            read("http.Content-Type").expect("the canonical name should read"),
            json
        );
        assert_eq!(
            read("http.CONTENT-TYPE").expect("the uppercase name should read"),
            json
        );
        assert_eq!(
            read("http.Content-Length").expect("the number should read"),
            Some("42".into())
        );
    }

    #[test]
    fn kafka_keeps_two_spellings_apart_where_http_folds_them() {
        assert_eq!(
            read("kafka.Trace-Id").expect("the uppercase name should read"),
            Some("upper".into())
        );
        assert_eq!(
            read("kafka.trace-id").expect("the lowercase name should read"),
            Some("lower".into())
        );
        assert_eq!(
            read("kafka.TRACE-ID").expect("a name in neither case should read as none"),
            None
        );
        assert_eq!(read("http.CONTENT-type"), read("http.content-type"));
    }

    #[test]
    fn the_protocol_named_is_the_protocol_read() {
        assert_eq!(
            read("amqp.content-type").expect("the AMQP header should read"),
            Some(codec::mime::PLAIN_TEXT.into())
        );
        assert_eq!(
            read("kafka.content-type").expect("the Kafka header should read"),
            None
        );
        // The protocol ends at the first dot; the header's name may hold one.
        assert_eq!(
            read("kafka.trace.id").expect("the dotted name should read"),
            Some("4bf92f35".into())
        );
    }

    #[test]
    fn a_header_that_was_not_delivered_reads_as_nothing_promoted() {
        assert_eq!(
            read("http.Authorization").expect("the header should be readable"),
            None
        );
        assert_eq!(
            read("http.X-Empty").expect("the header should be readable"),
            None
        );
        // A plain context key is not a header, whatever its name.
        assert_eq!(
            read("http.MessageType").expect("the header should be readable"),
            None
        );
    }

    #[test]
    fn bytes_are_refused_with_a_reason_and_what_is_no_header_is_not_its_to_read() {
        let refused = read("http.X-Bytes").expect_err("bytes should be refused");
        assert!(
            refused.reason.contains("holds 2 bytes"),
            "{}",
            refused.reason
        );

        for other in [
            "stream.file.name",
            "stream.http.method",
            "message.MessageType",
        ] {
            let name = Name::parse(other).expect("the name should parse");
            assert!(!HeaderSource.reads(&name), "{other}");
        }
    }

    #[test]
    fn the_technology_is_header_and_a_filter_reads_it() {
        assert_eq!(HeaderSource.technology(), "header");

        let promoted = promote(&[
            "stream.http.header[\"Content-Type\"]",
            "stream.http.header[\"Authorization\"]",
        ])
        .expect("the header should be readable");

        assert_eq!(
            promoted.get("stream.http.header[\"Content-Type\"]"),
            Some(codec::mime::JSON)
        );
        assert_eq!(promoted.get("stream.http.header[\"Authorization\"]"), None);
        assert!(
            expression::Expression::parse(
                "stream.http.header[\"Content-Type\"].starts_with(\"application/\")"
            )
            .expect("the filter should compile")
            .evaluate(&promoted)
            .holds()
        );
        assert_eq!(
            expression::Expression::parse("stream.http.header[\"Authorization\"] == \"x\"")
                .expect("the filter should compile")
                .evaluate(&promoted)
                .reason(),
            Some("nothing promoted stream.http.header[\"Authorization\"]")
        );
    }
}
