//! The module's timing program (`doc/governance/rust-style.md` section
//! 5c): routing held to a time. A plain `cargo test` leaves it out; the
//! landing runs it after every other test of the module, alone, one test
//! at a time (`cargo test --test measured --all-features --
//! --test-threads=1`), so what is measured is Xmip's work and not its
//! neighbors':
//!
//! - a promoted name is read from every Message in microseconds, over the
//!   stand-in source `gathering.rs`'s tests use (`counting.rs`, shared);
//! - a Message is published among 500 Subscriptions in microseconds.

#![expect(
    clippy::expect_used,
    reason = "a test's helper: a failed expect is the test failing"
)]

mod counting;

use context::Context;
use expression::{Expression, Name};
use message::{XmipMessage, XmipMessageTreatment};
use path::Content;
use xcore::{ScalarValue, XmipMessageId};
use xmip_core_route::{
    Gathering, Promoted, Reading, ReadingError, Source, Subscriber, Subscription, publish,
};

use counting::{Counting, message};

#[test]
fn a_name_is_read_from_every_message_in_microseconds() {
    let counting = Counting::default();
    let sources: [&dyn Source; 1] = [&counting];
    let gathering = Gathering::new(&sources, &["message.generation", "message.MessageType"]);
    let message = message();
    // Each read timed, the fastest of five (`xcore::latency::spread`): a
    // busy machine preempts some, a slower read slows every one. It waits
    // on no wake, so no plain wake is measured beside it. Until 2026-11-15
    // the ten thousand were timed together.
    let each = Vec::from_fn(10_000, |_| {
        let started = std::time::Instant::now();
        let promoted = gathering
            .promote(&message)
            .expect("the message should be readable");
        let took = started.elapsed();
        assert_eq!(promoted.len(), 2);
        took
    });
    let each = xcore::latency::spread("a promoted name read from a Message", each);
    assert!(
        each.fastest_of_five.as_micros() < 200,
        "{each:?} per Message"
    );
}

/// `count` Subscriptions, each to a Send Port of its own, whose filters a
/// Message of the kind "Order" matches at the last alone.
fn asked(count: usize) -> Vec<Subscription> {
    (1..=count)
        .map(|at| {
            let kind = if at == count {
                "Order".to_string()
            } else {
                format!("Kind {at}")
            };
            let filter =
                format!("message.MessageType == \"{kind}\" && stream.party.sender == \"Party-A\"");
            Subscription::new(
                format!("Subscription {at} of the Orders application"),
                Subscriber::SendPort(format!("Send Port {at} to the ERP")),
                Expression::parse(&filter).expect("the filter should compile"),
            )
        })
        .collect()
}

/// A Subscription that passes on a Message costs its filter alone: a
/// routed Message is published among 500 in a small part of a millisecond
/// (open problem 714: 263 microseconds of copies until 2026-12-26).
#[test]
fn a_message_is_published_among_five_hundred_subscriptions_in_microseconds() {
    let promoted = |kind: &str| {
        Promoted::new()
            .set("message.MessageType", kind)
            .set("stream.party.sender", "Party-A")
    };
    for (kind, matched) in [("Order", 1), ("Other", 0)] {
        let promoted = promoted(kind);
        for count in [1, 50, 500] {
            let asked = asked(count);
            let each = Vec::from_fn(2_000, |_| {
                let started = std::time::Instant::now();
                let routing = std::hint::black_box(publish(&promoted, &asked));
                let took = started.elapsed();
                assert_eq!(routing.matches.len(), matched);
                took
            });
            let each = xcore::latency::spread(
                &format!("a Message published, {matched} of {count} matching"),
                each,
            );
            assert!(
                matched == 0 || each.fastest_of_five.as_micros() < 100,
                "{each:?} among {count}"
            );
        }
    }
}
