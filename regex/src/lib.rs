#![forbid(unsafe_code)]

//! The regex route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names properties, and each property is read from
//! one source. This source extracts a capture from any text value:
//! `regex:<property>:<pattern>` applies `<pattern>` to the text of the context
//! value `<property>` and reads what the `regex` path language reads — the
//! first capture group, or the whole match where the pattern has no group, or
//! the group a trailing `#name` picks — `regex:OrderNo:^INV-(\d+)$` reads the
//! digits of an order number, `regex:Subject:urgent|asap` reads whichever word
//! is there. The pattern is `xmip-core-path-regex`'s [`Pattern`], compiled
//! once when the filter is, and one extraction for route and path alike. The
//! pattern is everything after the second colon, so it may hold colons of its
//! own. A property the context does not hold, a `Null`, a pattern that does
//! not match, and a group that took no part in the match promote nothing, so
//! a filter over them declines with its reason. A pattern that does not
//! compile, bytes, and a property with no pattern are errors. ADR-0046.
//!
//! The text is the value rendered as a filter would compare it — text as it
//! is, a boolean as `true` or `false`, a number as it prints — so a pattern
//! can read a digit out of an integer as easily as out of a string. It is read
//! through `route::routable`, as every context value a filter names is
//! (ADR-0046, amended 2026-09-24).
//!
//! A route technology does not decide anything: it reads.

use message::XmipMessage;
use path::Content;
use path_regex::Pattern;
use route::{Reading, ReadingError, Source};

/// The manifest leaf and the prefix a property carries.
pub const TECHNOLOGY: &str = "regex";

/// Reads `regex:<property>:<pattern>` as the first capture, or the match.
#[derive(Debug)]
pub struct RegexSource;

impl Source for RegexSource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    fn compile(&self, name: &str) -> Result<Box<dyn Reading>, ReadingError> {
        let Some((property, pattern)) = name.split_once(':') else {
            return Err(ReadingError::new(
                "a property is regex:<property>:<pattern>",
            ));
        };
        if property.is_empty() || pattern.is_empty() {
            return Err(ReadingError::new(
                "both a property and a pattern are needed",
            ));
        }
        Ok(Box::new(Extraction {
            property: property.to_string(),
            pattern: Pattern::parse(pattern)
                .map_err(|refused| ReadingError::new(refused.message))?,
        }))
    }

    fn holds_whole(&self) -> Option<&'static str> {
        None
    }
}

/// A pattern compiled, and the context value it reads.
struct Extraction {
    property: String,
    pattern: Pattern,
}

impl Reading for Extraction {
    fn read(
        &self,
        message: &XmipMessage,
        _: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        let Some(mut text) =
            route::routable(&self.property, message.context().get(&self.property))?
        else {
            return Ok(None);
        };
        let Some(range) = self.pattern.find(&text) else {
            return Ok(None);
        };
        // The text read is the routable rendering's own: the capture is cut
        // out of it in place.
        text.truncate(range.end);
        text.replace_range(..range.start, "");
        Ok(Some(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use context::Context;
    use message::XmipMessageTreatment;
    use route::{Gathering, Promoted, SourceError};
    use xcore::ScalarValue;
    use xcore::XmipMessageId;

    fn message() -> XmipMessage {
        let context = Context::new()
            .with_value("OrderNo", ScalarValue::Text("INV-0012345".into()))
            .with_value("Subject", ScalarValue::Text("Please treat as ASAP".into()))
            .with_value("When", ScalarValue::Text("2026-09-10T09:30:00Z".into()))
            .with_value("Amount", ScalarValue::Integer(1500))
            .with_value("Note", ScalarValue::Null)
            .with_value("Blob", ScalarValue::Binary(vec![0, 1]));
        XmipMessage::received(
            XmipMessageId::new(1),
            Vec::new(),
            context,
            XmipMessageTreatment::default(),
        )
    }

    fn promote(properties: &[&str]) -> Result<Promoted, SourceError> {
        Gathering::new(&[&RegexSource], properties).promote(&message())
    }

    fn read(name: &str) -> Result<Option<String>, SourceError> {
        let property = format!("regex:{name}");
        Ok(promote(&[property.as_str()])?
            .get(&property)
            .map(str::to_string))
    }

    #[test]
    fn the_first_capture_is_read_and_the_whole_match_where_there_is_none() {
        assert_eq!(
            read(r"OrderNo:^INV-(\d+)$").expect("the capture should read"),
            Some("0012345".into())
        );
        assert_eq!(
            read("Subject:(?i)urgent|asap").expect("the match should read"),
            Some("ASAP".into())
        );
        assert_eq!(
            read(r"Amount:\d\d$").expect("the integer should read as text"),
            Some("00".into())
        );
    }

    #[test]
    fn a_pattern_may_hold_colons_of_its_own() {
        assert_eq!(
            read(r"When:T(\d\d:\d\d):").expect("the time should read"),
            Some("09:30".into())
        );
    }

    #[test]
    fn no_match_an_absent_property_and_a_null_promote_nothing() {
        assert_eq!(
            read(r"OrderNo:^PO-(\d+)$").expect("no match should read as none"),
            None
        );
        assert_eq!(
            read(r"Region:.*").expect("an absent property should read as none"),
            None
        );
        assert_eq!(read(r"Note:.*").expect("a null should read as none"), None);
        assert_eq!(
            read(r"Subject:(?i)(urgent)|(asap)").expect("a group that took no part should read"),
            None
        );
        assert_eq!(
            read(r"Subject:(?i)(?<word>urgent|asap)#word").expect("the named group should read"),
            Some("ASAP".into())
        );
    }

    #[test]
    fn a_pattern_that_does_not_compile_bytes_and_a_missing_pattern_are_refused() {
        let broken = read("OrderNo:(unclosed").expect_err("an unclosed pattern should be refused");
        assert_eq!(broken.technology, "regex");
        assert_eq!(broken.property, "OrderNo:(unclosed");
        assert!(broken.reason.contains("regex parse error"));

        let bytes = read("Blob:.").expect_err("bytes should be refused");
        assert!(bytes.reason.contains("Blob holds 2 bytes"));

        let shape = read("OrderNo").expect_err("a key without a pattern should be refused");
        assert!(shape.reason.contains("regex:<property>:<pattern>"));
        assert!(read(":x").is_err());
        assert!(read("OrderNo:").is_err());
    }

    #[test]
    fn the_technology_is_regex_and_promote_reads_the_prefixed_property() {
        assert_eq!(RegexSource.technology(), "regex");

        let number = r"regex:OrderNo:^INV-(\d+)$";
        let promoted = promote(&[number, "regex:Note:.*"]).expect("the message should be readable");

        assert_eq!(promoted.get(number), Some("0012345"));
        assert_eq!(promoted.get("regex:Note:.*"), None);
        assert!(
            expression::Expression::parse(
                r#""regex:OrderNo:^INV-(\d+)$" = 12345 and "regex:OrderNo:^INV-(\d+)$" = '0012345'"#
            )
            .expect("the filter should compile")
            .evaluate(&promoted)
            .holds()
        );
    }
}
