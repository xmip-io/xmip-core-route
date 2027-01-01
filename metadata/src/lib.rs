#![forbid(unsafe_code)]

//! The metadata route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names what it reads, and each name is read by one
//! technology. This one reads what the Message knows of itself, none of
//! which is content and none of which is context: `message.generation`, how
//! many times content or metadata changed since Receive; `message.created_by`,
//! which of receive, assignment, transformation, batch and debatch produced
//! this generation; `message.section.len()`, how many addressable parts it
//! has; `message.size`, the bytes across them, and `message.section[0].size`,
//! or `message.section["Invoice"].size`, the bytes of one; `message.priority`
//! and `message.durability`, the treatment it was declared with; and
//! `message.id`, its identifier in canonical UUID form. Every one but the
//! size of a section the Message does not have always has a value. ADR-0046,
//! amendment 2026-12-31.
//!
//! A route technology does not decide anything: it reads.

use expression::{MESSAGE, Name, Step};
use message::{XmipMessage, XmipMessageCreationSource, XmipMessageDurability, XmipMessagePriority};
use path::Content;
use route::{Reading, ReadingError, SECTION, Section, Source};

/// The manifest leaf.
pub const TECHNOLOGY: &str = "metadata";

/// Reads what the Message knows of itself.
#[derive(Debug)]
pub struct MetadataSource;

impl Source for MetadataSource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    fn reads(&self, name: &Name) -> bool {
        Known::of(name).is_some()
    }

    fn compile(&self, name: &Name, _: &[&dyn Source]) -> Result<Box<dyn Reading>, ReadingError> {
        let known = Known::of(name)
            .ok_or_else(|| ReadingError::new("it is nothing a Message knows of itself"))?;
        Ok(Box::new(known))
    }
}

/// One thing a Message knows of itself, decided when compiled.
enum Known {
    Generation,
    CreatedBy,
    Sections,
    Size,
    SizeOf(Section),
    Priority,
    Durability,
    Id,
}

impl Known {
    fn of(name: &Name) -> Option<Self> {
        if let Some((section, after)) = Section::of(name) {
            return match after {
                [Step::Property(word)] if word == "size" => Some(Self::SizeOf(section)),
                _ => None,
            };
        }
        if name.root() != MESSAGE {
            return None;
        }
        match name.steps() {
            [Step::Property(word), Step::Count] if word == SECTION => Some(Self::Sections),
            [Step::Property(word)] => match word.as_str() {
                "generation" => Some(Self::Generation),
                "created_by" => Some(Self::CreatedBy),
                "size" => Some(Self::Size),
                "priority" => Some(Self::Priority),
                "durability" => Some(Self::Durability),
                "id" => Some(Self::Id),
                _ => None,
            },
            _ => None,
        }
    }
}

impl Reading for Known {
    fn read(
        &self,
        message: &XmipMessage,
        _: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        Ok(Some(match self {
            Self::Generation => message.generation().to_string(),
            Self::CreatedBy => created_by(message.created_by()).to_string(),
            Self::Sections => message.sections().len().to_string(),
            Self::Size => message.length().to_string(),
            Self::SizeOf(section) => match section.in_message(message) {
                Some(section) => section.stream().len().to_string(),
                None => return Ok(None),
            },
            Self::Priority => priority(message.treatment().priority).to_string(),
            Self::Durability => durability(message.treatment().durability).to_string(),
            Self::Id => message.message_id().to_string(),
        }))
    }

    fn holds_whole(&self) -> Option<&'static str> {
        None
    }
}

/// The word the artifact vocabulary uses for each creation source.
const fn created_by(source: XmipMessageCreationSource) -> &'static str {
    match source {
        XmipMessageCreationSource::Receive => "receive",
        XmipMessageCreationSource::Assignment => "assignment",
        XmipMessageCreationSource::Transformation => "transformation",
        XmipMessageCreationSource::Batch => "batch",
        XmipMessageCreationSource::Debatch => "debatch",
    }
}

const fn priority(priority: XmipMessagePriority) -> &'static str {
    match priority {
        XmipMessagePriority::Immediate => "immediate",
        XmipMessagePriority::High => "high",
        XmipMessagePriority::Normal => "normal",
        XmipMessagePriority::Low => "low",
        XmipMessagePriority::Background => "background",
    }
}

const fn durability(durability: XmipMessageDurability) -> &'static str {
    match durability {
        XmipMessageDurability::Ephemeral => "ephemeral",
        XmipMessageDurability::Durable => "durable",
        XmipMessageDurability::Recoverable => "recoverable",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use context::Context;
    use message::{ExecutionProfile, XmipMessageSection, XmipMessageTreatment};
    use route::{Gathering, Promoted, SourceError};
    use stream::XmipStream;
    use xcore::{SectionId, XmipMessageId, XmipStreamId};

    fn section(id: u128, bytes: &[u8]) -> XmipMessageSection {
        XmipMessageSection::new(
            SectionId::new(id),
            None,
            XmipStream::new(XmipStreamId::new(id), bytes.to_vec(), None),
            None,
        )
    }

    fn received() -> XmipMessage {
        treated(XmipMessageTreatment::default())
    }

    fn treated(treatment: XmipMessageTreatment) -> XmipMessage {
        XmipMessage::received(
            XmipMessageId::new(7),
            vec![section(10, b"<order/>"), section(11, b"attachment")],
            Context::new(),
            treatment,
        )
    }

    fn promote(message: &XmipMessage, properties: &[&str]) -> Result<Promoted, SourceError> {
        Gathering::new(&[&MetadataSource], properties).promote(message)
    }

    fn read(message: &XmipMessage, name: &str) -> String {
        let property = format!("message.{name}");
        promote(message, &[property.as_str()])
            .expect("the metadata should be readable")
            .get(&property)
            .expect("the property should always have a value")
            .to_string()
    }

    #[test]
    fn a_received_message_knows_its_generation_origin_sections_and_size() {
        let message = received();
        assert_eq!(read(&message, "generation"), "0");
        assert_eq!(read(&message, "created_by"), "receive");
        assert_eq!(read(&message, "section.len()"), "2");
        assert_eq!(read(&message, "size"), "18");
        assert_eq!(read(&message, "section[1].size"), "10");
        assert_eq!(read(&message, "id"), XmipMessageId::new(7).to_string());
    }

    #[test]
    fn the_treatment_reads_as_the_words_an_artifact_declares() {
        let message = treated(XmipMessageTreatment {
            priority: XmipMessagePriority::Background,
            execution_profile: ExecutionProfile::PassThrough,
            durability: XmipMessageDurability::Ephemeral,
        });
        assert_eq!(read(&message, "priority"), "background");
        assert_eq!(read(&message, "durability"), "ephemeral");
        assert_eq!(read(&received(), "priority"), "normal");
        assert_eq!(read(&received(), "durability"), "recoverable");
    }

    #[test]
    fn a_later_generation_says_what_produced_it() {
        let assigned = received().assigned(XmipMessageId::new(8), Context::new());
        assert_eq!(read(&assigned, "generation"), "1");
        assert_eq!(read(&assigned, "created_by"), "assignment");

        let transformed = assigned.transformed(
            XmipMessageId::new(9),
            vec![section(12, b"{}")],
            Context::new(),
            XmipMessageCreationSource::Transformation,
        );
        assert_eq!(read(&transformed, "generation"), "2");
        assert_eq!(read(&transformed, "created_by"), "transformation");
        assert_eq!(read(&transformed, "size"), "2");
    }

    #[test]
    fn a_word_it_does_not_know_is_not_its_to_read() {
        for other in ["message.color", "message.section[0].color", "stream.size"] {
            let name = Name::parse(other).expect("the name should parse");
            assert!(!MetadataSource.reads(&name), "{other}");
        }
        let beyond = promote(&received(), &["message.section[7].size"])
            .expect("a section the Message does not have should read as none");
        assert_eq!(beyond.get("message.section[7].size"), None);
    }

    #[test]
    fn the_technology_is_metadata_and_a_filter_reads_it() {
        assert_eq!(MetadataSource.technology(), "metadata");

        let promoted = promote(&received(), &["message.size", "message.created_by"])
            .expect("the metadata should be readable");

        assert!(
            expression::Expression::parse(
                "message.size < 1024 && message.created_by == \"receive\""
            )
            .expect("the filter should compile")
            .evaluate(&promoted)
            .holds()
        );
    }
}
