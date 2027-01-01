//! Where a Message goes, why every Subscription passed on one nobody took,
//! and the act of publishing one Message against all of them.
//!
//! **No subscriber is a disposition, not an exception.** `BizTalk` raises a
//! routing failure and suspends the Message; here it is [`Dispatch::Unroutable`]
//! and the Message is kept for retention.
//!
//! **What a publication copies is what it matched.** Every Subscription is
//! asked, and one that passes on the Message costs its filter alone: its
//! identifier, its destination and its reason are written only where the
//! reason is kept, for a Message nothing matched (open problem 714).

use crate::{JourneyProperties, Promoted, Subscriber, Subscription};

/// One Subscription that matched a Message, and where it sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matched {
    pub subscription_id: String,
    pub destination: Subscriber,
    /// The context properties its Journey is created with, shared with the
    /// Subscription.
    pub journey: JourneyProperties,
}

/// One Subscription that passed on a Message, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Declined {
    subscription_id: String,
    why: String,
}

/// Where a Message goes; where nothing matched it, why each Subscription
/// passed on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routing {
    /// The Subscriptions that matched, in the order they were asked.
    pub matches: Vec<Matched>,
    /// Every Subscription's reason, where `matches` is empty.
    declines: Vec<Declined>,
}

impl Routing {
    /// The destinations this Message is bound for, in subscription order.
    #[must_use]
    pub fn destinations(&self) -> Vec<&Subscriber> {
        self.matches.iter().map(|one| &one.destination).collect()
    }

    /// What routing decided, as a disposition.
    #[must_use]
    pub const fn dispatch(&self) -> Dispatch {
        match self.matches.len() {
            0 => Dispatch::Unroutable,
            matched => Dispatch::Routed(matched),
        }
    }

    /// Why each Subscription declined a Message nothing matched, in the
    /// order they were asked: the diagnosis its Dead Message Queue entry
    /// keeps. Empty where one matched, for nobody reads it there.
    #[must_use]
    pub fn declines(&self) -> Vec<(&str, &str)> {
        self.declines
            .iter()
            .map(|one| (one.subscription_id.as_str(), one.why.as_str()))
            .collect()
    }

    /// The bytes this routing holds, for a reader that keeps many under a
    /// budget.
    #[must_use]
    pub fn held(&self) -> usize {
        let matches = self.matches.iter().map(|one| {
            size_of::<Matched>() + one.subscription_id.len() + one.destination.name().len()
        });
        let declines = self
            .declines
            .iter()
            .map(|one| size_of::<Declined>() + one.subscription_id.len() + one.why.len());
        matches.chain(declines).sum()
    }
}

/// The routing outcome for one published Message.
///
/// Unroutable is a disposition, not a failure. The Message was valid, it passed
/// its Contract, and nobody wanted it — a statement about configuration, not
/// about the Message. It is kept under retention so the question can be
/// answered later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    Routed(usize),
    Unroutable,
}

impl Dispatch {
    /// Whether the Message must be kept because nothing took it.
    #[must_use]
    pub const fn retains(&self) -> bool {
        matches!(self, Self::Unroutable)
    }
}

/// Publish one Message's promoted set against every Subscription.
#[must_use]
pub fn publish(promoted: &Promoted, subscriptions: &[Subscription]) -> Routing {
    publish_unless(promoted, subscriptions, |_| None)
}

/// As [`publish`], where a destination `refuses` has words for is no match:
/// it cannot take the Message, and those words are its Subscription's
/// reason — a Message over the node's ceiling at a destination that takes no
/// large Messages (open problem 256).
///
/// Every Subscription is asked. Where none is left, each is asked again for
/// its reason, because the declines are the diagnosis.
#[must_use]
pub fn publish_unless(
    promoted: &Promoted,
    subscriptions: &[Subscription],
    refuses: impl Fn(&Subscriber) -> Option<String>,
) -> Routing {
    let matches: Vec<Matched> = subscriptions
        .iter()
        .filter(|one| one.filter.holds(promoted) && refuses(&one.destination).is_none())
        .map(|one| Matched {
            subscription_id: one.id.clone(),
            destination: one.destination.clone(),
            journey: one.journey.clone(),
        })
        .collect();
    let declines = if matches.is_empty() {
        subscriptions
            .iter()
            .filter_map(|one| {
                let why = match one.filter.evaluate(promoted).into_reason() {
                    Some(why) => why,
                    None => refuses(&one.destination)?,
                };
                Some(Declined {
                    subscription_id: one.id.clone(),
                    why,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    Routing { matches, declines }
}
