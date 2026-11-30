//! What the human sees: projections of coordination onto human surfaces.
//!
//! Work is never retried blindly, but showing something is display only and
//! idempotent (Gateway edits the same card), so a failed projection can always
//! be retried. A projection tracks whether a message meant for a human surface
//! actually got there, and how far the evidence goes: the platform accepting
//! it is not the same as the human seeing it.

use crate::{Coordination, Delivery, Event, Hold, Return, TaskState};
use serde::{Deserialize, Serialize};

/// Where a human can see something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    /// A Telegram topic.
    Telegram,
    /// The web home or DaimonApp.
    Web,
    /// The Holodeck house.
    Holodeck,
}

impl Surface {
    /// Whether the surface can report that the human actually viewed something.
    /// Telegram bots get no read receipts, so the best evidence there is acceptance.
    pub fn reports_views(self) -> bool {
        matches!(self, Self::Web | Self::Holodeck)
    }
}

/// How far a projection got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// Not yet sent to the surface.
    Pending,
    /// The surface refused or the send failed. Safe to retry.
    Failed,
    /// The surface accepted it and returned a reference (e.g. a message id).
    Accepted,
    /// The surface reported that the human viewed it.
    Viewed,
}

/// What happened to a projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectionEvent {
    /// The send or edit failed.
    SendFailed,
    /// The surface accepted it.
    Accepted,
    /// The surface reported a view.
    Viewed,
    /// New content to show (a state change). Accepted or viewed cards need an edit.
    Changed,
    /// Retry after a failure.
    Retry,
}

/// One message or card on one surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Projection {
    /// The surface.
    pub surface: Surface,
    /// How far it got.
    pub shown: Shown,
}

/// A projection transition that is not allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IllegalProjection {
    /// The projection before the event.
    pub from: Projection,
    /// The refused event.
    pub event: ProjectionEvent,
}

impl Projection {
    /// A new projection waiting to be sent.
    pub fn new(surface: Surface) -> Self {
        Self {
            surface,
            shown: Shown::Pending,
        }
    }

    /// Applies one event, or refuses it without changing anything.
    pub fn apply(self, event: ProjectionEvent) -> Result<Self, IllegalProjection> {
        use ProjectionEvent as E;
        let next = match (self.shown, event) {
            (Shown::Pending, E::SendFailed) => Shown::Failed,
            (Shown::Pending, E::Accepted) => Shown::Accepted,
            (Shown::Failed, E::Retry) => Shown::Pending,
            (Shown::Accepted, E::Viewed) if self.surface.reports_views() => Shown::Viewed,
            (Shown::Accepted | Shown::Viewed, E::Changed) => Shown::Pending,
            (Shown::Pending | Shown::Failed, E::Changed) => self.shown,
            _ => return Err(IllegalProjection { from: self, event }),
        };
        Ok(Self {
            shown: next,
            ..self
        })
    }

    /// The human-facing answer to "did it get there?".
    pub fn arrived(&self) -> bool {
        matches!(self.shown, Shown::Accepted | Shown::Viewed)
    }
}

/// How a coordination event should appear to the paired human.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    /// Not worth showing; still in the dashboard.
    Silent,
    /// Update the request's card in the topics where it lives.
    UpdateCard,
    /// Update the card and call for attention: someone has to act.
    Alert,
}

/// Which topic's surface shows a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    /// The topic that asked.
    Caller,
    /// The topic doing the work.
    Destination,
    /// Both.
    Both,
}

/// How a coordination event appears to the human, and where. Pure policy.
pub fn visibility(event: Event, after: &Coordination) -> (Visibility, Audience) {
    use Audience as A;
    use Visibility as V;
    match event {
        Event::DeliveryConfirmed => (V::UpdateCard, A::Both),
        Event::Started | Event::Resumed | Event::CancelRequested => (V::UpdateCard, A::Both),
        Event::InputRequired | Event::AuthRequired => (V::Alert, A::Both),
        Event::DeliveryUncertain | Event::DeliveryKnownUnsent => (V::Alert, A::Caller),
        Event::DeliveryRecovered => (V::UpdateCard, A::Caller),
        Event::Refused(_) => (V::Alert, A::Caller),
        // The destination has received nothing yet, but its topic shows what is coming.
        Event::Held | Event::HoldReleased => (V::UpdateCard, A::Both),
        Event::HoldExpired => (V::Alert, A::Caller),
        Event::Failed(_) | Event::Declined => (V::Alert, A::Both),
        Event::Completed | Event::Canceled => (V::UpdateCard, A::Both),
        Event::OutcomeRetained => (V::Silent, A::Caller),
        Event::OutcomeDelivered => (V::UpdateCard, A::Both),
        Event::OutcomeIncorporated => {
            debug_assert!(after.is_closed());
            (V::UpdateCard, A::Both)
        }
    }
}

/// A short human label for a request's current state, for cards and the dashboard.
pub fn label(state: &Coordination) -> &'static str {
    match (state.state, state.delivery, state.ret) {
        (_, _, Return::Incorporated) => "closed",
        (s, _, Return::Delivered) if s.is_terminal() => "answer received, not yet used",
        (s, _, Return::Retained) if s.is_terminal() => "answer held, not delivered",
        (s, _, Return::None) if s.is_terminal() => "finished, answer missing",
        (TaskState::Submitted, _, _) if state.hold == Hold::Held => {
            "waiting for its start condition"
        }
        (TaskState::Submitted, Delivery::Uncertain, _) => "hand-off uncertain",
        (TaskState::Submitted, Delivery::KnownUnsent, _) => "never arrived",
        (TaskState::Submitted, Delivery::Pending, _) => "sending",
        (TaskState::Submitted, Delivery::Confirmed, _) => "arrived, not started",
        (TaskState::Working, _, _) => "working",
        (TaskState::InputRequired, _, _) => "needs an answer",
        (TaskState::AuthRequired, _, _) => "needs approval",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    const EVENTS: [ProjectionEvent; 5] = [
        ProjectionEvent::SendFailed,
        ProjectionEvent::Accepted,
        ProjectionEvent::Viewed,
        ProjectionEvent::Changed,
        ProjectionEvent::Retry,
    ];

    #[test]
    fn every_projection_can_still_arrive() {
        for surface in [Surface::Telegram, Surface::Web, Surface::Holodeck] {
            let mut seen = HashSet::from([Projection::new(surface)]);
            let mut queue = VecDeque::from([Projection::new(surface)]);
            while let Some(p) = queue.pop_front() {
                for e in EVENTS {
                    if let Ok(n) = p.apply(e) {
                        if seen.insert(n) {
                            queue.push_back(n);
                        }
                    }
                }
            }
            for start in &seen {
                let mut reach = HashSet::from([*start]);
                let mut queue = VecDeque::from([*start]);
                let mut ok = start.arrived();
                while let Some(p) = queue.pop_front() {
                    if p.arrived() {
                        ok = true;
                        break;
                    }
                    for e in EVENTS {
                        if let Ok(n) = p.apply(e) {
                            if reach.insert(n) {
                                queue.push_back(n);
                            }
                        }
                    }
                }
                assert!(ok, "stuck projection {start:?}");
            }
        }
    }

    #[test]
    fn telegram_cannot_claim_a_view() {
        let p = Projection::new(Surface::Telegram)
            .apply(ProjectionEvent::Accepted)
            .unwrap();
        assert!(p.apply(ProjectionEvent::Viewed).is_err());
        let web = Projection::new(Surface::Web)
            .apply(ProjectionEvent::Accepted)
            .and_then(|p| p.apply(ProjectionEvent::Viewed))
            .unwrap();
        assert_eq!(web.shown, Shown::Viewed);
    }

    #[test]
    fn a_change_needs_a_new_acceptance() {
        let p = Projection::new(Surface::Telegram)
            .apply(ProjectionEvent::Accepted)
            .and_then(|p| p.apply(ProjectionEvent::Changed))
            .unwrap();
        assert!(!p.arrived());
    }

    #[test]
    fn every_reachable_coordination_state_has_a_label() {
        let mut seen = HashSet::from([Coordination::admitted()]);
        let mut queue = VecDeque::from([Coordination::admitted()]);
        while let Some(s) = queue.pop_front() {
            assert_ne!(label(&s), "unknown", "{s:?}");
            for e in Event::ALL {
                if let Ok(n) = s.apply(e) {
                    let _ = visibility(e, &n);
                    if seen.insert(n) {
                        queue.push_back(n);
                    }
                }
            }
        }
    }

    #[test]
    fn needing_the_human_always_alerts() {
        let working = Coordination::replay(&[Event::DeliveryConfirmed, Event::Started]).unwrap();
        for e in [Event::InputRequired, Event::AuthRequired] {
            let after = working.apply(e).unwrap();
            assert_eq!(visibility(e, &after).0, Visibility::Alert);
        }
    }
}
