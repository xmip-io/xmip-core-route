#![forbid(unsafe_code)]

//! The contract route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names what it reads, and each name is read by one
//! technology. This one names the Contract a section of the Message is bound
//! to: `message.section[0].contract`, counted from zero, or
//! `message.section["Invoice"].contract`, by the section's name. A section
//! bound to no Contract, and one the Message does not have, promote nothing,
//! so a filter over them declines with its reason. The type the content
//! announced is a property like any other, `message.MessageType`. ADR-0046,
//! amendment 2026-12-31.
//!
//! A route technology does not decide anything: it reads.

use expression::{Name, Step};
use message::XmipMessage;
use path::Content;
use route::{Reading, ReadingError, Section, Source};

/// The manifest leaf, and the word a section's Contract is read by.
pub const TECHNOLOGY: &str = "contract";

/// Reads `message.section[…].contract`.
#[derive(Debug)]
pub struct ContractSource;

impl Source for ContractSource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    fn reads(&self, name: &Name) -> bool {
        bound(name).is_some()
    }

    fn compile(&self, name: &Name, _: &[&dyn Source]) -> Result<Box<dyn Reading>, ReadingError> {
        let section = bound(name).ok_or_else(|| {
            ReadingError::new("a Contract is read of a section: message.section[0].contract")
        })?;
        Ok(Box::new(Binding(section)))
    }
}

/// The section whose Contract `name` reads, where it reads one.
fn bound(name: &Name) -> Option<Section> {
    match Section::of(name)? {
        (section, [Step::Property(word)]) if word == TECHNOLOGY => Some(section),
        _ => None,
    }
}

/// The Contract one section is bound to.
struct Binding(Section);

impl Reading for Binding {
    fn read(
        &self,
        message: &XmipMessage,
        _: Option<&Content<'_>>,
    ) -> Result<Option<String>, ReadingError> {
        let section = self.0.in_message(message);
        Ok(section.and_then(|section| section.contract().map(str::to_owned)))
    }

    fn holds_whole(&self) -> Option<&'static str> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use context::Context;
    use message::{XmipMessageSection, XmipMessageTreatment};
    use route::{Gathering, Promoted};
    use stream::XmipStream;
    use xcore::{SectionId, XmipMessageId, XmipStreamId};

    fn section(id: u128, name: Option<&str>, contract: Option<&str>) -> XmipMessageSection {
        XmipMessageSection::new(
            SectionId::new(id),
            name.map(str::to_string),
            XmipStream::new(XmipStreamId::new(id), b"<order/>".to_vec(), None),
            contract.map(str::to_string),
        )
    }

    fn promote(properties: &[&str]) -> Promoted {
        let message = XmipMessage::received(
            XmipMessageId::new(1),
            vec![
                section(10, None, Some("Order.v2")),
                section(11, Some("Note"), None),
                section(12, Some("Invoice"), Some("Invoice.v1")),
            ],
            Context::new(),
            XmipMessageTreatment::default(),
        );
        Gathering::new(&[&ContractSource], properties)
            .promote(&message)
            .expect("the message should be readable")
    }

    #[test]
    fn a_sections_contract_is_read_by_its_number_or_its_name() {
        for (name, contract) in [
            ("message.section[0].contract", Some("Order.v2")),
            ("message.section[1].contract", None),
            ("message.section[7].contract", None),
            ("message.section[\"Invoice\"].contract", Some("Invoice.v1")),
            ("message.section[\"Nowhere\"].contract", None),
        ] {
            assert_eq!(promote(&[name]).get(name), contract, "{name}");
        }
    }

    #[test]
    fn what_is_no_sections_contract_is_not_its_to_read() {
        for other in [
            "message.contract",
            "message.section[0].version",
            "message.section.len()",
            "message.MessageType",
        ] {
            let name = Name::parse(other).expect("the name should parse");
            assert!(!ContractSource.reads(&name), "{other}");
        }
    }

    #[test]
    fn the_technology_is_contract_and_a_filter_reads_it() {
        assert_eq!(ContractSource.technology(), "contract");
        let promoted = promote(&["message.section[0].contract"]);
        assert!(
            expression::Expression::parse("message.section[0].contract.starts_with(\"Order.\")")
                .expect("the filter should compile")
                .evaluate(&promoted)
                .holds()
        );
    }
}
