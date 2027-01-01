#![forbid(unsafe_code)]

//! The content route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names what it reads, and each name is read by one
//! technology. This one follows a path into the content:
//! `message.<language>("…")` runs the path language `<language>` over the
//! first section's Stream through `xmip-core-path` and reads the scalar it
//! finds — `message.dot("order.total")` in the Xmip content selector,
//! `message.jsonpath("$.order.total")` in RFC 9535 — and
//! `message.section[1].<language>("…")`, or `message.section["Invoice"]`,
//! runs it over that section's. The scalar reads through `route::routable`,
//! as a context value does: as the text a filter compares, a JSON `null`
//! absent, bytes refused (ADR-0046, amended 2026-09-24 and 2026-12-31). A
//! Message without the section has no such content and promotes nothing.
//!
//! **Once.** The languages are the ones the [`PathEngine`] this source is
//! configured with carries; nothing here names any of them but where a
//! build links one by its feature, which [`ContentSource::linked`] carries:
//! the one list of them a build makes. Each name's path is compiled through
//! that engine once, when the filter is, and a language the engine does not
//! carry, or an expression it refuses, is refused then. The first section is
//! parsed once per Message into each form its paths read, however many names
//! read it (`path::Content`), so `message.dot("a")` and
//! `message.jsonpath("$.b")` share one JSON parse; a later section is parsed
//! for each name that reads it. Content the language cannot parse, or a path
//! that lands on an object or an array rather than a value, is an error with
//! the engine's own reason.
//!
//! **Namespaces.** A prefix in a name's path is bound by the namespaces
//! the source is built with, the table configured beside the filter, and
//! never by the content it reads (ADR-0066, amendment 2026-11-08); a prefix
//! the table does not bind is refused as the filter compiles.
//!
//! A route technology does not decide anything: it reads.

use expression::{MESSAGE, Name, Step};
use message::XmipMessage;
use path::{CompiledPath, Content, Namespaces, Path, PathEngine, PathLanguage};
use route::{Reading, ReadingError, Section, Source};

/// The manifest leaf.
pub const TECHNOLOGY: &str = "content";

/// Reads `message.<language>("…")` from a section's content, in the
/// languages its engine carries, its prefixes bound by its namespaces.
pub struct ContentSource {
    engine: PathEngine,
    namespaces: Namespaces,
}

impl ContentSource {
    /// A source reading the languages `engine` carries, a prefix in a path
    /// bound by `namespaces`.
    #[must_use]
    pub const fn new(engine: PathEngine, namespaces: Namespaces) -> Self {
        Self { engine, namespaces }
    }

    /// The source over every path language this build links, by its
    /// features — `edi`, a segment, element and component of an EDIFACT or
    /// X12 interchange — with no prefix bound: the one place the list is
    /// made, which `xmip-service` hands the node it starts and a reader that
    /// predicts a node's routes calls alike (ADR-0046, amendment 2026-11-11).
    #[must_use]
    pub fn linked() -> Self {
        // Each language a feature links chains on here; a build without one
        // leaves the chain empty.
        let languages = std::iter::empty::<Box<dyn PathLanguage>>();
        #[cfg(feature = "edi")]
        let languages = languages.chain([Box::new(path_edi::EdiLanguage) as Box<dyn PathLanguage>]);
        Self::new(PathEngine::new(languages.collect()), Namespaces::new())
    }
}

/// The namespaces it binds: the engine's languages have no words of their
/// own.
impl std::fmt::Debug for ContentSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContentSource")
            .field("namespaces", &self.namespaces)
            .finish_non_exhaustive()
    }
}

impl Source for ContentSource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    /// A method read of the Message itself, or of one section of it.
    fn reads(&self, name: &Name) -> bool {
        asked(name).is_some()
    }

    fn compile(&self, name: &Name, _: &[&dyn Source]) -> Result<Box<dyn Reading>, ReadingError> {
        let (section, language, expression) = asked(name).ok_or_else(|| {
            ReadingError::new("a path into the content is message.<language>(\"<path>\")")
        })?;
        if expression.is_empty() {
            return Err(ReadingError::new("the path is empty"));
        }
        let path = self
            .engine
            .compile(&Path::new(language, expression).with_namespaces(self.namespaces.clone()))
            .map_err(|refused| ReadingError::new(refused.message))?;
        Ok(Box::new(Compiled { section, path }))
    }
}

/// The section, the language and the path `name` asks for, where it is a
/// path into the content.
fn asked(name: &Name) -> Option<(Section, &str, &str)> {
    let (section, after) = Section::of(name).unwrap_or_else(|| (Section::Number(0), name.steps()));
    match after {
        [Step::Read { method, text }] if name.root() == MESSAGE => Some((section, method, text)),
        _ => None,
    }
}

/// A path, compiled, and the section it is read in.
struct Compiled {
    section: Section,
    path: CompiledPath,
}

impl Reading for Compiled {
    fn read(
        &self,
        message: &XmipMessage,
        first: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        let found = if self.section == Section::Number(0) {
            // Parsed once for every name that reads the first section.
            first.map(|content| self.path.read(content))
        } else {
            self.section
                .in_message(message)
                .map(|section| self.path.read(&Content::of(section.stream())))
        };
        let found = found
            .transpose()
            .map_err(|refused| ReadingError::new(refused.message))?
            .flatten();
        route::routable(&self.path.path().expression, found.as_ref())
    }

    fn holds_whole(&self) -> Option<&'static str> {
        Some("a path into the content parses all of it")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use context::Context;
    use contract::ContractError;
    use message::{XmipMessageSection, XmipMessageTreatment};
    use path::{CompiledExpression, Form, Rewriting};
    use path_dot::DotLanguage;
    use path_jsonpath::JsonPathLanguage;
    use route::{Gathering, Promoted, SourceError};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use stream::{BaseStream, XmipStream};
    use xcore::{ScalarValue, SectionId, XmipMessageId, XmipStreamId};

    const ORDER: &[u8] = br#"{"order": {"id": "A-1", "total": 1500, "weight": 2.5,
        "paid": false, "note": null, "lines": [{"sku": "X"}, {"sku": "Y"}]}}"#;

    fn message(bytes: &[u8]) -> XmipMessage {
        let section = XmipMessageSection::new(
            SectionId::new(10),
            None,
            XmipStream::new(
                XmipStreamId::new(10),
                bytes.to_vec(),
                Some(codec::mime::JSON.into()),
            ),
            None,
        );
        XmipMessage::received(
            XmipMessageId::new(1),
            vec![section],
            Context::new(),
            XmipMessageTreatment::default(),
        )
    }

    fn json() -> ContentSource {
        ContentSource::new(
            PathEngine::new(vec![Box::new(DotLanguage), Box::new(JsonPathLanguage)]),
            Namespaces::new(),
        )
    }

    fn promote(message: &XmipMessage, properties: &[&str]) -> Result<Promoted, SourceError> {
        Gathering::new(&[&json()], properties).promote(message)
    }

    fn read_from(message: &XmipMessage, name: &str) -> Result<Option<String>, SourceError> {
        let property = format!("message.{name}");
        Ok(promote(message, &[property.as_str()])?
            .get(&property)
            .map(str::to_string))
    }

    fn read(name: &str) -> Result<Option<String>, SourceError> {
        read_from(&message(ORDER), name)
    }

    #[test]
    fn a_path_into_the_content_holds_it_whole_and_the_gathering_says_which() {
        let source = json();
        let gathering = Gathering::new(
            &[&source],
            &["message.dot(\"order.id\")", "message.MessageType"],
        );
        let whole: Vec<(&str, &str)> = gathering.whole().collect();
        assert_eq!(whole.len(), 1, "{whole:?}");
        assert_eq!(whole[0].0, "message.dot(\"order.id\")");
        assert!(whole[0].1.contains("parses all of it"), "{whole:?}");
    }

    /// A large Message is read a chunk at a time and never whole: a path
    /// into its content is left unread, and a filter naming it declines in
    /// those words (open problem 256).
    #[test]
    fn a_large_message_leaves_a_path_into_its_content_unread_and_says_why() {
        let source = json();
        let subscriptions = [route::Subscription::new(
            "orders",
            route::Subscriber::SendPort("Orders".to_string()),
            expression::Expression::parse("message.dot(\"order.id\") == \"A-1\"")
                .expect("the filter should compile"),
        )];
        let gathering = Gathering::of(&[&source], &subscriptions);
        let order = message(ORDER);

        let small = gathering
            .promote(&order)
            .expect("the message should be readable");
        assert_eq!(small.get("message.dot(\"order.id\")"), Some("A-1"));
        let matched = route::publish(&small, &subscriptions);
        assert_eq!(matched.declines(), Vec::<(&str, &str)>::new(), "matched");

        let large = gathering
            .promote_large(&order)
            .expect("nothing should be refused");
        assert_eq!(large.get("message.dot(\"order.id\")"), None);
        let routing = route::publish(&large, &subscriptions);
        let declines = routing.declines();
        assert_eq!(declines.len(), 1);
        assert!(
            declines[0]
                .1
                .starts_with("message.dot(\"order.id\") is not read of a large Message"),
            "{declines:?}"
        );
        assert!(declines[0].1.contains("parses all of it"), "{declines:?}");
    }

    #[test]
    fn a_dot_selector_and_a_jsonpath_query_read_the_same_scalar_as_text() {
        assert_eq!(
            read("dot(\"order.id\")").expect("the text should read"),
            Some("A-1".into())
        );
        assert_eq!(
            read("dot(\"order.total\")").expect("the integer should read"),
            Some("1500".into())
        );
        assert_eq!(
            read("dot(\"order.weight\")").expect("the decimal should read"),
            Some("2.5".into())
        );
        assert_eq!(
            read("dot(\"order.paid\")").expect("the boolean should read"),
            Some("false".into())
        );
        assert_eq!(
            read("dot(\"order.lines[1].sku\")").expect("the ordinal should read"),
            Some("Y".into())
        );

        assert_eq!(
            read("jsonpath(\"$.order.id\")").expect("the text should read"),
            Some("A-1".into())
        );
        assert_eq!(
            read("jsonpath(\"$.order.lines[?@.sku == 'Y'].sku\")").expect("the filter should read"),
            Some("Y".into())
        );
    }

    #[test]
    fn a_null_an_absent_place_and_a_message_without_content_promote_nothing() {
        assert_eq!(
            read("dot(\"order.note\")").expect("a null should read as none"),
            None
        );
        assert_eq!(
            read("dot(\"order.missing\")").expect("an absent field should read as none"),
            None
        );
        assert_eq!(
            read("jsonpath(\"$.order.missing\")").expect("an absent field should read as none"),
            None
        );

        assert_eq!(
            read("section[3].dot(\"order.id\")").expect("no such section should read as none"),
            None
        );
        assert_eq!(
            read("section[0].dot(\"order.id\")").expect("the first section should read"),
            Some("A-1".into())
        );

        let empty = XmipMessage::received(
            XmipMessageId::new(2),
            Vec::new(),
            Context::new(),
            XmipMessageTreatment::default(),
        );
        assert_eq!(
            read_from(&empty, "dot(\"order.id\")").expect("no content should read as none"),
            None
        );
    }

    #[test]
    fn an_unloaded_language_a_bad_property_and_content_that_is_not_a_value_are_refused() {
        let language = read("xpath(\"/order/id\")").expect_err("xpath should be refused");
        assert_eq!(language.name, "message.xpath(\"/order/id\")");
        assert!(
            language.reason.contains("the languages are dot, jsonpath"),
            "{}",
            language.reason
        );

        assert!(read("dot(\"\")").is_err());
        assert!(read("dot(\"lines[\")").is_err(), "refused as it compiles");

        let not_scalar = read("dot(\"order.lines\")").expect_err("an array should be refused");
        assert!(not_scalar.reason.contains("not a scalar"));

        let broken = read_from(&message(b"{not json"), "dot(\"order.id\")")
            .expect_err("text that is not JSON should be refused");
        assert!(broken.reason.contains("not valid JSON"));
    }

    /// A language that reads the Stream's length through a form counting
    /// how often it is parsed.
    struct Measured;

    struct Length(usize);

    static PARSED: AtomicUsize = AtomicUsize::new(0);

    impl Form for Length {
        fn parse(stream: &BaseStream) -> Result<Self, ContractError> {
            PARSED.fetch_add(1, Ordering::Relaxed);
            Ok(Self(stream.len()))
        }
    }

    impl PathLanguage for Measured {
        fn language(&self) -> &'static str {
            "length"
        }

        fn compile(
            &self,
            _: &str,
            namespaces: &Namespaces,
        ) -> Result<Box<dyn CompiledExpression>, ContractError> {
            namespaces.unused_by(self.language())?;
            Ok(Box::new(Self))
        }
    }

    impl CompiledExpression for Measured {
        fn read(&self, content: &Content<'_>) -> Result<Option<ScalarValue>, ContractError> {
            let length = i64::try_from(content.form::<Length>()?.0).unwrap_or(i64::MAX);
            Ok(Some(ScalarValue::Integer(length)))
        }

        fn write(&self, _: &mut Rewriting, _: ScalarValue) -> Result<(), ContractError> {
            Err(ContractError::new("read-only"))
        }
    }

    #[test]
    fn the_sources_namespaces_reach_the_language_a_path_is_compiled_by() {
        let source = ContentSource::new(
            PathEngine::new(vec![Box::new(Measured)]),
            Namespaces::new().bind("o", "urn:example:order"),
        );
        let name = Name::parse("message.length(\"a\")").expect("the name should parse");
        let refused = source
            .compile(&name, &[])
            .map(drop)
            .expect_err("length should be refused, having no namespaces");
        assert_eq!(
            refused.message,
            "length has no namespaces, and the path binds o"
        );
    }

    #[test]
    fn content_is_parsed_once_per_message_however_many_properties_read_it() {
        let source =
            ContentSource::new(PathEngine::new(vec![Box::new(Measured)]), Namespaces::new());
        let gathering = Gathering::new(
            &[&source],
            &[
                "message.length(\"a\")",
                "message.length(\"b\")",
                "message.length(\"c\")",
            ],
        );
        let order = message(ORDER);
        for _ in 0..100 {
            let promoted = gathering
                .promote(&order)
                .expect("the message should be readable");
            assert_eq!(promoted.len(), 3);
        }
        assert_eq!(PARSED.load(Ordering::Relaxed), 100, "once per Message");
    }

    #[test]
    fn the_technology_is_content_and_the_gathering_reads_a_method_of_the_message() {
        assert_eq!(json().technology(), "content");

        let promoted = promote(
            &message(ORDER),
            &[
                "message.dot(\"order.total\")",
                "message.jsonpath(\"$.order.note\")",
            ],
        )
        .expect("the message should be readable");

        assert_eq!(promoted.get("message.dot(\"order.total\")"), Some("1500"));
        assert_eq!(promoted.get("message.jsonpath(\"$.order.note\")"), None);
        assert!(
            expression::Expression::parse("message.dot(\"order.total\") > 1000")
                .expect("the filter should compile")
                .evaluate(&promoted)
                .holds()
        );
    }

    /// The one list of the languages a build links: what it carries reads,
    /// what it left out is refused as the filter compiles.
    #[test]
    fn the_linked_source_carries_the_languages_the_build_links_and_no_other() {
        let linked = ContentSource::linked();
        assert_eq!(linked.technology(), TECHNOLOGY);
        let compiles = |text: &str| {
            let name = Name::parse(text).expect("the name should parse");
            linked.compile(&name, &[]).is_ok()
        };
        assert!(!compiles("message.dot(\"order.id\")"), "never linked here");
        assert_eq!(
            compiles("message.edi(\"UNH/2/1\")"),
            cfg!(feature = "edi"),
            "the message type, where the build links edi"
        );
    }

    #[cfg(feature = "edi")]
    #[test]
    fn an_edifact_interchange_is_routed_by_its_message_type_and_recipient() {
        const ORDERS: &[u8] = b"UNA:+.? 'UNB+UNOC:3+PARTY-A:ZZZ+SYSTEM-TEST:ZZZ+261111:1200+1'\
UNH+1+ORDERS:D:24A:UN'BGM+220+PO-1+9'UNT+3+1'UNZ+1+1'";
        let source = ContentSource::linked();
        let sources: [&dyn Source; 1] = [&source];
        let gathering = Gathering::new(
            &sources,
            &["message.edi(\"UNH/2/1\")", "message.edi(\"UNB/3/1\")"],
        );
        let promoted = gathering
            .promote(&message(ORDERS))
            .expect("the message should be readable");
        assert_eq!(promoted.get("message.edi(\"UNH/2/1\")"), Some("ORDERS"));
        assert_eq!(
            promoted.get("message.edi(\"UNB/3/1\")"),
            Some("SYSTEM-TEST")
        );
    }
}
