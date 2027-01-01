#![forbid(unsafe_code)]

//! The party route technology — a technology of `xmip-core-route`.
//!
//! A Subscription's filter names what it reads, and each name is read by one
//! technology. This one reads who sent the Stream and who will receive it:
//! `stream.party.sender` and `stream.party.receiver`, each the Party's
//! identifier as text, or nothing promoted where no Party was resolved — an
//! unrecognized caller is still authenticated or refused on its own terms,
//! and a Party is a shortcut to an identity, not a permission (ADR-0019
//! clause 4). ADR-0046, amendment 2026-12-31.
//!
//! **Where the two are read from.** The runtime's arrival promotes what the
//! gates concluded under `xmip.`-prefixed context keys, so a Contract
//! promoting `Party` cannot collide with Xmip promoting one.
//! `stream.party.sender` reads `xmip.party`, the accountable Party of the
//! transmission — the one `promote_identity` in `xmip-core-runtime` writes
//! from the transport identity. `stream.party.receiver` reads
//! `xmip.party.receiver`, which nothing writes yet: the receiving Party is
//! resolved on the way out, by Send preparation, and that key is the name it
//! is to be written under. This paragraph is the record of that convention.
//!
//! Both keys read through `route::routable`: a key not written and a `Null`
//! are absent, bytes are refused (ADR-0046, amended 2026-09-24).
//!
//! A route technology does not decide anything: it reads.

use context::property::{PARTY, PARTY_RECEIVER};
use expression::{Name, context_key};
use route::{ContextKey, Reading, ReadingError, Source};

/// The manifest leaf.
pub const TECHNOLOGY: &str = "party";

/// Reads `stream.party.sender` and `stream.party.receiver`.
#[derive(Debug)]
pub struct PartySource;

impl Source for PartySource {
    fn technology(&self) -> &'static str {
        TECHNOLOGY
    }

    fn reads(&self, name: &Name) -> bool {
        context_key(name).is_ok_and(|key| key == PARTY || key == PARTY_RECEIVER)
    }

    /// The context key the party is promoted under.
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
    use xcore::{PartyId, XmipMessageId};

    const SENDER: &str = "stream.party.sender";
    const RECEIVER: &str = "stream.party.receiver";

    /// Both parties, read from a Message whose Context is `context`.
    fn promote(context: Context) -> Result<Promoted, SourceError> {
        let message = XmipMessage::received(
            XmipMessageId::new(1),
            Vec::new(),
            context,
            XmipMessageTreatment::default(),
        );
        Gathering::new(&[&PartySource], &[SENDER, RECEIVER]).promote(&message)
    }

    #[test]
    fn the_sender_is_the_accountable_party_the_runtime_promoted() {
        assert_eq!(PartySource.technology(), "party");
        // The runtime writes the Party's identifier in its canonical form.
        let sender = PartyId::new(42).to_string();
        let promoted = promote(
            Context::new()
                .with_value(PARTY, ScalarValue::Text(sender.clone().into()))
                .with_value(PARTY_RECEIVER, ScalarValue::Text("party-x".into())),
        )
        .expect("the parties should be readable");
        assert_eq!(promoted.get(SENDER), Some(sender.as_str()));
        assert!(
            expression::Expression::parse("stream.party.receiver == \"party-x\"")
                .expect("the filter should compile")
                .evaluate(&promoted)
                .holds()
        );
    }

    #[test]
    fn no_party_resolved_is_nothing_promoted_not_an_error() {
        let promoted = promote(Context::new().with_value(PARTY_RECEIVER, ScalarValue::Null))
            .expect("the parties should be readable");
        assert_eq!(promoted.get(SENDER), None);
        assert_eq!(promoted.get(RECEIVER), None);
    }

    #[test]
    fn a_name_that_is_no_party_is_refused_naming_the_two_and_bytes_are_refused() {
        let carrier = Name::parse("stream.party.carrier").expect("the name should parse");
        assert!(!PartySource.reads(&carrier));
        let refused = PartySource
            .compile(&carrier, &[])
            .err()
            .expect("an unknown role should be refused");
        assert!(refused.message.contains(SENDER), "{refused}");
        assert!(refused.message.contains(RECEIVER), "{refused}");

        let bytes = promote(Context::new().with_value(PARTY, ScalarValue::Binary(vec![7])))
            .expect_err("bytes should be refused");
        assert!(bytes.reason.contains("holds 1 bytes"), "{bytes}");
    }
}
