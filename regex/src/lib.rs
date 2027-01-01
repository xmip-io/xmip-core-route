#![forbid(unsafe_code)]

//! The regex route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names what it reads, and each name is read by one
//! technology. This one extracts a capture from any value a name reads:
//! `<name>.regex(r"<pattern>")` applies the pattern to the text of what
//! `<name>` reads, whichever technology reads that, and gives what the
//! `regex` path language gives — the first capture group, or the whole match
//! where the pattern has no group, or the group a trailing `#name` picks —
//! `message.OrderNo.regex(r"^INV-(\d+)$")` the digits of an order number,
//! `message.Subject.regex("urgent|asap")` whichever word is there. The
//! pattern is `xmip-core-path-regex`'s [`Pattern`], compiled once when the
//! filter is, and one extraction for route and path alike. A value that is
//! absent, a pattern that does not match, and a group that took no part in
//! the match promote nothing, so a filter over them declines with its
//! reason. A pattern that does not compile, and bytes, are errors. ADR-0046,
//! amendment 2026-12-31.
//!
//! The text is the value rendered as a filter would compare it — text as it
//! is, a boolean as `true` or `false`, a number as it prints — so a pattern
//! can read a digit out of an integer as easily as out of a string.
//!
//! A route technology does not decide anything: it reads.

use expression::{Name, Step};
use message::XmipMessage;
use path::Content;
use path_regex::Pattern;
use route::{Reading, ReadingError, Section, Source};

/// The manifest leaf, and the method a pattern is given to.
pub const TECHNOLOGY: &str = "regex";

/// Reads `<name>.regex("<pattern>")` as the first capture, or the match.
#[derive(Debug)]
pub struct RegexSource;

impl Source for RegexSource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    fn reads(&self, name: &Name) -> bool {
        asked(name).is_some()
    }

    fn compile(
        &self,
        name: &Name,
        sources: &[&dyn Source],
    ) -> Result<Box<dyn Reading>, ReadingError> {
        let (of, pattern) = asked(name).ok_or_else(|| {
            ReadingError::new("a pattern is given to what it reads: message.OrderNo.regex(\"…\")")
        })?;
        if pattern.is_empty() {
            return Err(ReadingError::new("the pattern is empty"));
        }
        Ok(Box::new(Extraction {
            of: route::compile(&of, sources)?,
            pattern: Pattern::parse(pattern)
                .map_err(|refused| ReadingError::new(refused.message))?,
        }))
    }
}

/// What `name` applies a pattern to, and the pattern, where it does. A
/// section's content is a path's to read, in the `regex` path language where
/// a build links it, and no value a name reads.
fn asked(name: &Name) -> Option<(Name, &str)> {
    let (of, last) = name.before_last()?;
    let Step::Read { method, text } = last else {
        return None;
    };
    let whole_section = Section::of(&of).is_some_and(|(_, after)| after.is_empty());
    (method == TECHNOLOGY && !whole_section).then_some((of, text))
}

/// A pattern compiled, and the reading it is applied to.
struct Extraction {
    of: Box<dyn Reading>,
    pattern: Pattern,
}

impl Reading for Extraction {
    fn read(
        &self,
        message: &XmipMessage,
        content: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        let Some(mut text) = self.of.read(message, content)? else {
            return Ok(None);
        };
        let Some(range) = self.pattern.find(&text) else {
            return Ok(None);
        };
        // The text read is the reading's own: the capture is cut out of it
        // in place.
        text.truncate(range.end);
        text.replace_range(..range.start, "");
        Ok(Some(text))
    }

    fn holds_whole(&self) -> Option<&'static str> {
        self.of.holds_whole()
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
            .with_value("Blob", ScalarValue::Binary(vec![0, 1]))
            .with_value("file.name", ScalarValue::Text("order-17.xml".into()));
        XmipMessage::received(
            XmipMessageId::new(1),
            Vec::new(),
            context,
            XmipMessageTreatment::default(),
        )
    }

    fn promote(names: &[&str]) -> Result<Promoted, SourceError> {
        Gathering::new(&[&RegexSource], names).promote(&message())
    }

    fn read(of: &str, pattern: &str) -> Result<Option<String>, SourceError> {
        let name = format!("{of}.regex(r#\"{pattern}\"#)");
        let written = Name::parse(&name)
            .map_err(|refused| SourceError::new(name.as_str(), refused.message))?;
        Ok(promote(&[name.as_str()])?
            .get(written.text())
            .map(str::to_string))
    }

    #[test]
    fn the_first_capture_is_read_and_the_whole_match_where_there_is_none() {
        for (of, pattern, found) in [
            ("message.OrderNo", r"^INV-(\d+)$", "0012345"),
            ("message.Subject", "(?i)urgent|asap", "ASAP"),
            ("message.Amount", r"\d\d$", "00"),
            ("message.When", r"T(\d\d:\d\d):", "09:30"),
            ("stream.file.name", r"order-(\d+)", "17"),
            ("message.Subject", "(?i)(?<word>urgent|asap)#word", "ASAP"),
        ] {
            let value = read(of, pattern).expect("the value should read");
            assert_eq!(value.as_deref(), Some(found), "{of} {pattern}");
        }
    }

    #[test]
    fn no_match_an_absent_property_and_a_null_promote_nothing() {
        for (of, pattern) in [
            ("message.OrderNo", r"^PO-(\d+)$"),
            ("message.Region", ".*"),
            ("message.Note", ".*"),
            ("message.Subject", "(?i)(urgent)|(asap)"),
        ] {
            let value = read(of, pattern).expect("nothing should read as none");
            assert_eq!(value, None, "{of} {pattern}");
        }
    }

    #[test]
    fn a_pattern_that_does_not_compile_bytes_and_what_nothing_reads_are_refused() {
        let broken =
            read("message.OrderNo", "(unclosed").expect_err("an unclosed pattern is refused");
        assert!(broken.name.contains("(unclosed"), "{}", broken.name);
        assert!(
            broken.reason.contains("regex parse error"),
            "{}",
            broken.reason
        );

        let bytes = read("message.Blob", ".").expect_err("bytes should be refused");
        assert!(bytes.reason.contains("Blob holds 2 bytes"), "{bytes}");
        assert!(read("message.OrderNo", "").is_err(), "an empty pattern");

        let unread = read("message.dot(\"order.id\")", ".")
            .expect_err("a path no technology here reads should be refused");
        assert!(unread.reason.contains("nothing here reads it"), "{unread}");
    }

    #[test]
    fn a_pattern_over_the_content_is_a_paths_to_read() {
        for other in [
            "message.regex(\"x\")",
            "message.section[0].regex(\"x\")",
            "message.Amount",
        ] {
            let name = Name::parse(other).expect("the name should parse");
            assert!(!RegexSource.reads(&name), "{other}");
        }
    }

    #[test]
    fn the_technology_is_regex_and_a_filter_reads_it() {
        assert_eq!(RegexSource.technology(), "regex");

        let number = r#"message.OrderNo.regex(r"^INV-(\d+)$")"#;
        let gathering = Gathering::new(&[&RegexSource], &[number]);
        assert_eq!(gathering.whole().count(), 0, "no content is held");
        let promoted = gathering
            .promote(&message())
            .expect("the message should be readable");

        assert_eq!(promoted.get(number), Some("0012345"));
        assert!(
            expression::Expression::parse(&format!("{number} == 12345 && {number} == \"0012345\""))
                .expect("the filter should compile")
                .evaluate(&promoted)
                .holds()
        );
    }
}
