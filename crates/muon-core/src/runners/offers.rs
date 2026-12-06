//! Which turn offers a shared host makes this device claim without asking
//! (docs/multiplayer/protocol.md §9.4, §10.7): only turns for messages it
//! sent itself. Anything else would run on this person's account because
//! a host said so, so the person is asked.

use std::collections::HashMap;

use crate::protocol::{AgentId, Millis, TurnOfferReason};

/// How long after sending a message its turn's offer counts as expected.
pub(super) const OFFER_WINDOW_MS: Millis = 2 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OfferDecision {
    /// Run it now, on this person's account.
    Claim,
    /// Show it to the person, who decides.
    Ask,
    /// About a thread this device doesn't follow on that host: drop it.
    Ignore,
}

/// What this device knows when an offer for `agent` arrives.
pub(super) struct OfferContext<'a> {
    /// The thread is one this link mirrors.
    pub known_thread: bool,
    /// Threads this device sent a message to or started, and when.
    pub sent: &'a mut HashMap<AgentId, Millis>,
    /// A message this person queued in the thread is still waiting.
    pub queued_by_you: bool,
    pub now: Millis,
}

pub(super) fn decide(agent: &AgentId, reason: TurnOfferReason, cx: OfferContext) -> OfferDecision {
    if !cx.known_thread {
        return OfferDecision::Ignore;
    }
    cx.sent
        .retain(|_, at| cx.now.saturating_sub(*at) <= OFFER_WINDOW_MS);
    match reason {
        // Claimed once: a second offer for the same send is asked about.
        TurnOfferReason::Message if cx.sent.remove(agent).is_some() => OfferDecision::Claim,
        TurnOfferReason::Queued if cx.queued_by_you => OfferDecision::Claim,
        // A schedule's record of who confirmed it isn't kept here yet.
        TurnOfferReason::Message | TurnOfferReason::Queued | TurnOfferReason::Schedule => {
            OfferDecision::Ask
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx(sent: &mut HashMap<AgentId, Millis>, queued_by_you: bool) -> OfferContext<'_> {
        OfferContext {
            known_thread: true,
            sent,
            queued_by_you,
            now: 10 * OFFER_WINDOW_MS,
        }
    }

    #[test]
    fn claims_the_turn_of_a_message_it_just_sent_once() {
        let thread = "t_1".to_owned();
        let mut sent = HashMap::from([(thread.clone(), 10 * OFFER_WINDOW_MS - 1000)]);
        let reason = TurnOfferReason::Message;
        assert_eq!(
            decide(&thread, reason, cx(&mut sent, false)),
            OfferDecision::Claim
        );
        assert_eq!(
            decide(&thread, reason, cx(&mut sent, false)),
            OfferDecision::Ask
        );
    }

    #[test]
    fn asks_about_offers_nobody_here_asked_for() {
        let thread = "t_1".to_owned();
        let mut sent = HashMap::new();
        for reason in [
            TurnOfferReason::Message,
            TurnOfferReason::Queued,
            TurnOfferReason::Schedule,
        ] {
            assert_eq!(
                decide(&thread, reason, cx(&mut sent, false)),
                OfferDecision::Ask
            );
        }
        // A send long ago no longer counts.
        sent.insert(thread.clone(), 0);
        let reason = TurnOfferReason::Message;
        assert_eq!(
            decide(&thread, reason, cx(&mut sent, false)),
            OfferDecision::Ask
        );
    }

    #[test]
    fn claims_its_own_queued_message_when_it_comes_up() {
        let thread = "t_1".to_owned();
        let mut sent = HashMap::new();
        let reason = TurnOfferReason::Queued;
        assert_eq!(
            decide(&thread, reason, cx(&mut sent, true)),
            OfferDecision::Claim
        );
    }

    #[test]
    fn ignores_offers_for_threads_it_does_not_follow() {
        let thread = "t_1".to_owned();
        let mut sent = HashMap::from([(thread.clone(), 10 * OFFER_WINDOW_MS)]);
        let unknown = OfferContext {
            known_thread: false,
            ..cx(&mut sent, true)
        };
        assert_eq!(
            decide(&thread, TurnOfferReason::Message, unknown),
            OfferDecision::Ignore
        );
    }
}
