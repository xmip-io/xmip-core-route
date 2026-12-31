#![forbid(unsafe_code)]

//! The metadata route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names properties, and each property is read from
//! one source. This source reads what the Message knows about itself, none of
//! which is content and none of which is context: `metadata:generation`, how
//! many times content or metadata changed since Receive; `metadata:created-by`,
//! which of receive, assignment, transformation, batch and debatch produced
//! this generation; `metadata:sections`, how many addressable parts it has;
//! `metadata:size`, the bytes across them; `metadata:priority` and
//! `metadata:durability`, the treatment it was declared with; and
//! `metadata:id`, its identifier in canonical UUID form. Every name always has
//! a value, so this source never promotes nothing; a name outside the set is an
//! error naming the set. ADR-0046.
//!
//! A route technology does not decide anything: it reads.

use message::{XmipMessage, XmipMessageCreationSource, XmipMessageDurability, XmipMessagePriority};
use path::Content;
use route::{Reading, ReadingError, Source};

/// The manifest leaf and the prefix a property carries.
pub const TECHNOLOGY: &str = "metadata";

/// The names this technology reads, in the order the crate documentation
/// gives them.
pub const NAMES: [&str; 7] = [
    "generation",
    "created-by",
    "sections",
    "size",
    "priority",
    "durability",
    "id",
];

/// Reads what the Message knows about itself.
#[derive(Debug)]
pub struct MetadataSource;

impl Source for MetadataSource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    fn compile(&self, name: &str) -> Result<Box<dyn Reading>, ReadingError> {
        let known = match name {
            "generation" => Known::Generation,
            "created-by" => Known::CreatedBy,
            "sections" => Known::Sections,
            "size" => Known::Size,
            "priority" => Known::Priority,
            "durability" => Known::Durability,
            "id" => Known::Id,
            _ => {
                return Err(ReadingError::new(format!(
                    "not a thing a Message knows about itself; the names are {}",
                    NAMES.join(", ")
                )));
            }
        };
        Ok(Box::new(known))
    }

    fn holds_whole(&self) -> Option<&'static str> {
        None
    }
}

/// One thing a Message knows about itself, decided when compiled.
#[derive(Clone, Copy)]
enum Known {
    Generation,
    CreatedBy,
    Sections,
    Size,
    Priority,
    Durability,
    Id,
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
            Self::Priority => priority(message.treatment().priority).to_string(),
            Self::Durability => durability(message.treatment().durability).to_string(),
            Self::Id => message.message_id().to_string(),
        }))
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
        let property = format!("metadata:{name}");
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
        assert_eq!(read(&message, "created-by"), "receive");
        assert_eq!(read(&message, "sections"), "2");
        assert_eq!(read(&message, "size"), "18");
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
        assert_eq!(read(&assigned, "created-by"), "assignment");

        let transformed = assigned.transformed(
            XmipMessageId::new(9),
            vec![section(12, b"{}")],
            Context::new(),
            XmipMessageCreationSource::Transformation,
        );
        assert_eq!(read(&transformed, "generation"), "2");
        assert_eq!(read(&transformed, "created-by"), "transformation");
        assert_eq!(read(&transformed, "size"), "2");
    }

    #[test]
    fn a_name_outside_the_set_is_refused_naming_the_set() {
        let refused = promote(&received(), &["metadata:color"])
            .expect_err("an unknown property should be refused");
        assert_eq!(refused.technology, "metadata");
        assert_eq!(refused.property, "color");
        assert!(refused.reason.contains("generation, created-by, sections"));
    }

    #[test]
    fn the_technology_is_metadata_and_promote_reads_the_prefixed_property() {
        assert_eq!(MetadataSource.technology(), "metadata");

        let promoted = promote(&received(), &["metadata:size", "metadata:created-by"])
            .expect("the metadata should be readable");

        assert!(
            expression::Expression::parse(
                "metadata:size < 1024 and metadata:created-by = 'receive'"
            )
            .expect("the filter should compile")
            .evaluate(&promoted)
            .holds()
        );
    }
}
