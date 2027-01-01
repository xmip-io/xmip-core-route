//! Which section of a Message a name reads of: `message.section[0]`, by its
//! number from zero, or `message.section["Invoice"]`, by its name. The one
//! place it is read from a [`Name`]; a technology reads what follows it.

use expression::{MESSAGE, Name, Step};
use message::{XmipMessage, XmipMessageSection};

/// The word a Message's sections are read by.
pub const SECTION: &str = "section";

/// One section of a Message, as a name picks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Section {
    /// `section[0]`, counted from zero.
    Number(usize),
    /// `section["Invoice"]`, by the name it has.
    Called(String),
}

impl Section {
    /// The section `name` reads of, and the steps after it; `None` where it
    /// reads of no one section.
    #[must_use]
    pub fn of(name: &Name) -> Option<(Self, &[Step])> {
        if name.root() != MESSAGE {
            return None;
        }
        let [Step::Property(word), picked, after @ ..] = name.steps() else {
            return None;
        };
        let section = match picked {
            _ if word != SECTION => return None,
            Step::Number(number) => Self::Number(*number),
            Step::Key(called) => Self::Called(called.clone()),
            Step::Property(_) | Step::Read { .. } | Step::Count => return None,
        };
        Some((section, after))
    }

    /// The section of `message` it picks, or `None` where the Message has
    /// none such.
    #[must_use]
    pub fn in_message<'m>(&self, message: &'m XmipMessage) -> Option<&'m XmipMessageSection> {
        match self {
            Self::Number(number) => message.sections().get(*number),
            Self::Called(called) => message
                .sections()
                .iter()
                .find(|section| section.name() == Some(called)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_is_picked_by_its_number_or_its_name() {
        let named = |text: &str| Name::parse(text).expect("the name should parse");
        let first = named("message.section[0].size");
        let (section, after) = Section::of(&first).expect("it reads of a section");
        assert_eq!(section, Section::Number(0));
        assert_eq!(after, [Step::Property("size".to_string())]);

        let invoice = named("message.section[\"Invoice\"].contract");
        let (section, _) = Section::of(&invoice).expect("it reads of a section");
        assert_eq!(section, Section::Called("Invoice".to_string()));

        for none in [
            "message.section.len()",
            "message.lines[0].size",
            "stream.section[0].size",
            "message.Amount",
        ] {
            assert_eq!(Section::of(&named(none)), None, "{none}");
        }
    }
}
