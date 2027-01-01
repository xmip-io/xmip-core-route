//! The promoted properties of one Message, as routing sees them.
//!
//! Matching reads this and nothing else, which is what makes it a pure function
//! rather than a query — see the crate documentation, point 1.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

use expression::{Name, Names};
use xcore::ScalarValue;

use crate::ReadingError;

/// The promoted properties of one Message, as routing sees them.
///
/// Ordered by name so an explanation reads the same way twice, and so two sets
/// with the same content are the same set. A name is shared with the
/// [`crate::Gathering`] that compiled it, so a Message copies none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Promoted {
    values: BTreeMap<Arc<str>, String>,
    /// What was left unread, and why: a filter naming one is unknown in
    /// those words rather than in "nothing promoted" (open problem 256).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    unread: BTreeMap<Arc<str>, String>,
}

impl Promoted {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add one property. A later promotion of the same name replaces an earlier
    /// one, because the last handler to speak is the one that knew most.
    #[must_use]
    pub fn set(mut self, property: impl Into<Arc<str>>, value: impl Into<String>) -> Self {
        self.values.insert(property.into(), value.into());
        self
    }

    /// `property` left unread, and why: a filter naming it is unknown in
    /// those words (open problem 256, [`crate::Gathering::promote_large`]).
    #[must_use]
    pub fn unread(mut self, property: impl Into<Arc<str>>, why: impl Into<String>) -> Self {
        self.unread.insert(property.into(), why.into());
        self
    }

    #[must_use]
    pub fn get(&self, property: &str) -> Option<&str> {
        self.values.get(property).map(String::as_str)
    }

    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.values.keys().map(AsRef::as_ref).collect()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }
}

/// A filter reads its names here, and a name nothing promoted is unknown
/// with that reason.
impl Names for Promoted {
    fn value(&self, name: &Name) -> Option<&str> {
        self.get(name.text())
    }

    fn absent(&self, name: &Name) -> String {
        self.unread
            .get(name.text())
            .cloned()
            .unwrap_or_else(|| format!("nothing promoted {name}"))
    }
}

/// The one reading of a value a filter names, whatever reads it: a property
/// of the Context, a path into the content and a pattern all read through
/// this. A value that is not there and a `Null` are absent: nothing
/// is promoted, so `.is_some()` fails and no comparison matches, not even one
/// with empty text. A `Binary` value is refused, with the reason as the
/// error, because bytes are not text. Anything else is its one rendering,
/// `ScalarValue::text` (foundation/core): text as it is, a boolean and a
/// number as they are written. `key` is what the reason names. ADR-0046,
/// amended 2026-09-24.
///
/// # Errors
/// The value is `Binary`.
pub fn routable(key: &str, value: Option<&ScalarValue>) -> Result<Option<String>, ReadingError> {
    match value {
        None | Some(ScalarValue::Null) => Ok(None),
        Some(ScalarValue::Binary(bytes)) => Err(ReadingError::new(format!(
            "{key} holds {} bytes, and bytes are not routable as text",
            bytes.len()
        ))),
        Some(value) => Ok(value.text().map(std::borrow::Cow::into_owned)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routable_reads_missing_and_null_as_absent_and_refuses_bytes() {
        let read = |value: Option<&ScalarValue>| {
            routable("Key", value).expect("the value should be routable")
        };
        assert_eq!(read(None), None);
        assert_eq!(read(Some(&ScalarValue::Null)), None);
        assert_eq!(read(Some(&ScalarValue::Integer(1500))), Some("1500".into()));
        let refused = routable("Blob", Some(&ScalarValue::Binary(vec![0, 1, 2])))
            .expect_err("bytes should be refused");
        assert_eq!(
            refused.message,
            "Blob holds 3 bytes, and bytes are not routable as text"
        );
    }
}
