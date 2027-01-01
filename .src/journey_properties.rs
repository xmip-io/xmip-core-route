//! The context properties of a Xmip Journey that a Xmip Subscription declares.
//!
//! Routing creates a Xmip Journey when a Xmip Subscription matches a Xmip
//! Message, and creates it with these.
//!
//! ```toml
//! [[subscriptions]]
//! id = "billing"
//! destination = { send-port = "Billing" }
//! filter = 'message.MessageType == "Order"'
//! journey = { Region = "EU", Rank = 1 }
//! ```
//!
//! A Work Process and a Correlation's key read each by its name:
//! `journey.Region`. What a Xmip Journey knows of itself is never declared
//! ([`expression::JOURNEY_WORDS`]).

use std::fmt;
use std::sync::Arc;

use context::{Context, property};
use expression::{JOURNEY, JOURNEY_WORDS, is_word};
use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::ser::{Error as _, SerializeMap, Serializer};
use serde::{Deserialize, Serialize};
use xcore::ScalarValue;

/// The context properties a Xmip Subscription declares, each a text, a number
/// or a truth under one word. A clone shares them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JourneyProperties(Arc<Context>);

// No decimal it holds is other than itself: `plain` admits none.
impl Eq for JourneyProperties {}

impl JourneyProperties {
    /// `declared`, where each name may be declared.
    ///
    /// # Errors
    /// The name that is no word, or that is what a Xmip Journey knows of
    /// itself, or the value a person cannot write, in words.
    pub fn new(declared: Context) -> Result<Self, String> {
        for (name, value) in declared.iter() {
            admitted(name)?;
            if !plain(value) {
                return Err(format!(
                    "{JOURNEY}.{name} is a text, a number, true or false"
                ));
            }
        }
        Ok(Self(Arc::new(declared)))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The properties, as routing creates a Xmip Journey with them.
    #[must_use]
    pub const fn shared(&self) -> &Arc<Context> {
        &self.0
    }
}

/// Whether `value` is one a person writes: a text, a finite number or a truth.
const fn plain(value: &ScalarValue) -> bool {
    match value {
        ScalarValue::Text(_) | ScalarValue::Integer(_) | ScalarValue::Bool(_) => true,
        ScalarValue::Decimal(decimal) => decimal.is_finite(),
        ScalarValue::Null | ScalarValue::Binary(_) => false,
    }
}

/// Whether a Xmip Subscription may declare a property `name`.
fn admitted(name: &str) -> Result<(), String> {
    if !is_word(name) {
        return Err(format!(
            "'{name}' is no name for a context property of a Xmip Journey: a name is one word \
             of letters, digits and underscores, and begins with no digit"
        ));
    }
    if JOURNEY_WORDS.contains(&name) {
        return Err(format!(
            "{JOURNEY}.{name} is what a Xmip Journey knows of itself, and no Xmip Subscription \
             declares it"
        ));
    }
    Ok(())
}

impl Serialize for JourneyProperties {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.iter().len()))?;
        for (name, value) in self.0.iter() {
            match value {
                ScalarValue::Text(text) => map.serialize_entry(name, text.as_str())?,
                ScalarValue::Integer(integer) => map.serialize_entry(name, integer)?,
                ScalarValue::Decimal(decimal) => map.serialize_entry(name, decimal)?,
                ScalarValue::Bool(truth) => map.serialize_entry(name, truth)?,
                ScalarValue::Null | ScalarValue::Binary(_) => {
                    return Err(S::Error::custom(format!("'{name}' has no text")));
                }
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for JourneyProperties {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(Declared)
    }
}

struct Declared;

impl<'de> Visitor<'de> for Declared {
    type Value = JourneyProperties;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the context properties of a Xmip Journey, as { Region = \"EU\" }")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut declared = Context::new();
        while let Some(name) = map.next_key::<String>()? {
            admitted(&name).map_err(de::Error::custom)?;
            let Plain(value) = map.next_value()?;
            declared = declared.with_value(property::word(&name), value);
        }
        Ok(JourneyProperties(Arc::new(declared)))
    }
}

/// One value as a person writes it.
struct Plain(ScalarValue);

impl<'de> Deserialize<'de> for Plain {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(PlainValue)
    }
}

struct PlainValue;

impl Visitor<'_> for PlainValue {
    type Value = Plain;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a text, a number, true or false")
    }

    fn visit_bool<E: de::Error>(self, truth: bool) -> Result<Plain, E> {
        Ok(Plain(ScalarValue::Bool(truth)))
    }

    fn visit_i64<E: de::Error>(self, integer: i64) -> Result<Plain, E> {
        Ok(Plain(ScalarValue::Integer(integer)))
    }

    fn visit_u64<E: de::Error>(self, integer: u64) -> Result<Plain, E> {
        i64::try_from(integer)
            .map(|integer| Plain(ScalarValue::Integer(integer)))
            .map_err(|_past| E::invalid_value(de::Unexpected::Unsigned(integer), &self))
    }

    fn visit_f64<E: de::Error>(self, decimal: f64) -> Result<Plain, E> {
        let value = ScalarValue::Decimal(decimal);
        if plain(&value) {
            Ok(Plain(value))
        } else {
            Err(E::invalid_value(de::Unexpected::Float(decimal), &self))
        }
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Plain, E> {
        Ok(Plain(ScalarValue::Text(property::word(text))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Subscription;

    fn subscription(journey: &str) -> Result<Subscription, String> {
        toml::from_str(&format!(
            "id = \"billing\"\ndestination = {{ send-port = \"Billing\" }}\n\
             filter = 'message.MessageType == \"Order\"'\n{journey}"
        ))
        .map_err(|refused: toml::de::Error| refused.to_string())
    }

    #[test]
    fn a_subscription_says_what_its_journeys_have_and_is_written_back_as_it_was() {
        let read =
            subscription("journey = { Region = \"EU\", Rank = 1, Share = 2.5, Paid = true }")
                .expect("reads");
        let declared = read.journey.shared();
        assert_eq!(
            declared.get("Region"),
            Some(&ScalarValue::Text("EU".into()))
        );
        assert_eq!(declared.get("Rank"), Some(&ScalarValue::Integer(1)));
        assert_eq!(declared.get("Share"), Some(&ScalarValue::Decimal(2.5)));
        assert_eq!(declared.get("Paid"), Some(&ScalarValue::Bool(true)));
        let written = toml::to_string(&read).expect("writes");
        assert_eq!(toml::from_str(&written), Ok(read));
        let bare = subscription("").expect("reads");
        assert!(bare.journey.is_empty());
        assert!(!toml::to_string(&bare).expect("writes").contains("journey"));
    }

    #[test]
    fn a_name_a_journey_has_of_itself_one_that_is_no_word_and_a_list_are_refused() {
        for (journey, said) in [
            ("journey = { depth = 1 }", "knows of itself"),
            ("journey = { \"Ship To\" = \"EU\" }", "one word"),
            ("journey = { Region = [\"EU\"] }", "a text, a number"),
            ("journey = { Share = nan }", "a text, a number"),
        ] {
            let refused = subscription(journey).expect_err(journey);
            assert!(refused.contains(said), "{refused}");
        }
        for word in JOURNEY_WORDS {
            let declared = Context::new().with_value(word, ScalarValue::Bool(true));
            JourneyProperties::new(declared).expect_err(word);
        }
        for value in [ScalarValue::Null, ScalarValue::Decimal(f64::NAN)] {
            let declared = Context::new().with_value("Share", value);
            JourneyProperties::new(declared).expect_err("no value a person writes");
        }
    }
}
