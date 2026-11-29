//! A2A v1 task lifecycle for daimon coordination.
//!
//! One request between conversations (an "encargo") is one A2A [`TaskState`]
//! plus two axes A2A leaves open and Gateway needs:
//!
//! - [`Delivery`]: whether the request reached the destination's harness.
//!   An uncertain delivery is never retried automatically.
//! - [`Return`]: whether the terminal outcome (result, failure, refusal or
//!   cancellation) came back to the caller and was incorporated.
//!
//! A request is closed only when its task is terminal **and** the caller has
//! incorporated the outcome. Every other reachable state names at least one
//! [`Action`], so no request can sit in a state nobody can act on. The
//! exhaustive tests at the bottom of this file walk every reachable state to
//! prove it.
//!
//! The crate is pure: no IO, no clock, no storage. Gateway appends [`Event`]s
//! to its log and folds them with [`Coordination::apply`].

pub mod projection;

use serde::{Deserialize, Serialize};

/// A2A specification version this crate follows.
pub const A2A_VERSION: &str = "1.0.1";

/// URI of the daimon coordination extension (delivery and return axes).
pub const EXTENSION_URI: &str = "urn:daimon-matrix:a2a:coordination:v1";

/// A2A v1 task state, serialized with the specification's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaskState {
    /// Accepted by Gateway, not yet started by the destination.
    #[serde(rename = "TASK_STATE_SUBMITTED")]
    Submitted,
    /// The destination is working on it.
    #[serde(rename = "TASK_STATE_WORKING")]
    Working,
    /// Interrupted: the destination needs an answer to continue.
    #[serde(rename = "TASK_STATE_INPUT_REQUIRED")]
    InputRequired,
    /// Interrupted: a permission or approval is needed to continue.
    #[serde(rename = "TASK_STATE_AUTH_REQUIRED")]
    AuthRequired,
    /// Terminal: finished with a result.
    #[serde(rename = "TASK_STATE_COMPLETED")]
    Completed,
    /// Terminal: finished with an error.
    #[serde(rename = "TASK_STATE_FAILED")]
    Failed,
    /// Terminal: canceled at the caller's request.
    #[serde(rename = "TASK_STATE_CANCELED")]
    Canceled,
    /// Terminal: refused at admission or declined by the destination.
    #[serde(rename = "TASK_STATE_REJECTED")]
    Rejected,
}

impl TaskState {
    /// All states, for exhaustive checks.
    pub const ALL: [TaskState; 8] = [
        Self::Submitted,
        Self::Working,
        Self::InputRequired,
        Self::AuthRequired,
        Self::Completed,
        Self::Failed,
        Self::Canceled,
        Self::Rejected,
    ];

    /// Terminal states never change again (A2A: follow-ups are new tasks).
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Canceled | Self::Rejected
        )
    }

    /// Interrupted states wait on someone other than the destination.
    pub fn is_interrupted(self) -> bool {
        matches!(self, Self::InputRequired | Self::AuthRequired)
    }
}

/// Whether the request reached the destination's native harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// Not yet handed to the destination.
    Pending,
    /// The hand-off happened but its arrival is unproven. Inspect, never resend.
    Uncertain,
    /// Proven not to have arrived. Can be recovered explicitly.
    KnownUnsent,
    /// The destination acknowledged it.
    Confirmed,
}

/// Whether the terminal outcome came back to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Return {
    /// Nothing retained yet.
    None,
    /// Gateway holds the outcome; it has not reached the caller.
    Retained,
    /// The caller's conversation received it.
    Delivered,
    /// The caller acknowledged it in a turn. Only now is the request closed.
    Incorporated,
}

/// Why a task failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureReason {
    /// The provider's usage quota ran out.
    Quota,
    /// The provider returned an error or was unreachable.
    Provider,
    /// A policy in the destination's body denied a required action.
    Policy,
    /// The work exceeded its time limit.
    Timeout,
    /// The harness crashed or lost the native session.
    Harness,
}

/// Why a task was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectionReason {
    /// The destination cannot receive this kind of request.
    Unsupported,
    /// The original instruction's dependency limit was reached.
    Limit,
    /// The request would loop back into its own chain.
    Cycle,
    /// The chain is deeper than allowed.
    Depth,
    /// The destination declined after looking at it.
    Declined,
}

/// Something that happened to a request. Gateway appends these to its log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "event", content = "reason", rename_all = "snake_case")]
pub enum Event {
    /// Gateway refused the request at admission.
    Refused(RejectionReason),
    /// The hand-off happened without proof of arrival.
    DeliveryUncertain,
    /// The hand-off is proven not to have arrived.
    DeliveryKnownUnsent,
    /// The destination acknowledged the request.
    DeliveryConfirmed,
    /// An owner explicitly re-queued a known-unsent request after fixing its cause.
    DeliveryRecovered,
    /// The destination started working.
    Started,
    /// The destination needs an answer.
    InputRequired,
    /// The destination needs a permission or approval.
    AuthRequired,
    /// The answer or approval arrived; work continues.
    Resumed,
    /// The destination finished with a result.
    Completed,
    /// The work failed.
    Failed(FailureReason),
    /// The destination declined after starting.
    Declined,
    /// The caller asked to cancel.
    CancelRequested,
    /// The cancellation took effect.
    Canceled,
    /// Gateway retained the terminal outcome.
    OutcomeRetained,
    /// The caller's conversation received the outcome.
    OutcomeDelivered,
    /// The caller incorporated the outcome.
    OutcomeIncorporated,
}

impl Event {
    /// Every event, with one representative reason, for exhaustive checks.
    pub const ALL: [Event; 17] = [
        Self::Refused(RejectionReason::Limit),
        Self::DeliveryUncertain,
        Self::DeliveryKnownUnsent,
        Self::DeliveryConfirmed,
        Self::DeliveryRecovered,
        Self::Started,
        Self::InputRequired,
        Self::AuthRequired,
        Self::Resumed,
        Self::Completed,
        Self::Failed(FailureReason::Quota),
        Self::Declined,
        Self::CancelRequested,
        Self::Canceled,
        Self::OutcomeRetained,
        Self::OutcomeDelivered,
        Self::OutcomeIncorporated,
    ];
}

/// Something someone can do about a request, mapped to an existing scoped control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Wait for the destination; nothing is wrong.
    Wait,
    /// Inspect an uncertain hand-off. Never resend it blindly.
    InspectDelivery,
    /// Re-queue a request proven not to have arrived, after fixing the cause.
    RecoverUnsent,
    /// Answer the destination's question.
    ProvideInput,
    /// Grant or deny the pending permission.
    Authorize,
    /// Ask the destination to stop.
    Cancel,
    /// Push the retained outcome to the caller again. Reads; never reruns work.
    RedeliverOutcome,
    /// The caller has the outcome and must incorporate it.
    Incorporate,
}

/// A transition that the lifecycle forbids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IllegalTransition {
    /// The state before the event.
    pub from: Coordination,
    /// The refused event.
    pub event: Event,
}

impl std::fmt::Display for IllegalTransition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} is not allowed from {:?}", self.event, self.from)
    }
}

impl std::error::Error for IllegalTransition {}

/// The complete coordination state of one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Coordination {
    /// A2A task state.
    pub state: TaskState,
    /// Hand-off to the destination.
    pub delivery: Delivery,
    /// Outcome back to the caller.
    #[serde(rename = "return")]
    pub ret: Return,
    /// Set exactly when `state` is `Failed`.
    pub failure: Option<FailureReason>,
    /// Set exactly when `state` is `Rejected`.
    pub rejection: Option<RejectionReason>,
    /// The caller asked to cancel.
    pub cancel_requested: bool,
}

impl Default for Coordination {
    fn default() -> Self {
        Self::admitted()
    }
}

impl Coordination {
    /// The state of a request Gateway has just admitted.
    pub fn admitted() -> Self {
        Self {
            state: TaskState::Submitted,
            delivery: Delivery::Pending,
            ret: Return::None,
            failure: None,
            rejection: None,
            cancel_requested: false,
        }
    }

    /// Folds a sequence of events from admission, stopping at the first illegal one.
    pub fn replay<'a>(
        events: impl IntoIterator<Item = &'a Event>,
    ) -> Result<Self, IllegalTransition> {
        events
            .into_iter()
            .try_fold(Self::admitted(), |state, event| state.apply(*event))
    }

    /// Closed: terminal and incorporated by the caller. Nothing left to do.
    pub fn is_closed(&self) -> bool {
        self.state.is_terminal() && self.ret == Return::Incorporated
    }

    /// Applies one event, or refuses it without changing anything.
    pub fn apply(self, event: Event) -> Result<Self, IllegalTransition> {
        use Delivery as D;
        use TaskState as S;
        let illegal = Err(IllegalTransition { from: self, event });
        let mut next = self;
        let open = !self.state.is_terminal();
        match event {
            Event::Refused(reason) => {
                if self.state != S::Submitted || self.delivery != D::Pending {
                    return illegal;
                }
                next.state = S::Rejected;
                next.rejection = Some(reason);
            }
            Event::DeliveryUncertain => {
                if !open || self.delivery != D::Pending {
                    return illegal;
                }
                next.delivery = D::Uncertain;
            }
            Event::DeliveryKnownUnsent => {
                if self.state != S::Submitted || !matches!(self.delivery, D::Pending | D::Uncertain)
                {
                    return illegal;
                }
                next.delivery = D::KnownUnsent;
            }
            Event::DeliveryConfirmed => {
                if !matches!(self.delivery, D::Pending | D::Uncertain) {
                    return illegal;
                }
                next.delivery = D::Confirmed;
            }
            Event::DeliveryRecovered => {
                if self.state != S::Submitted || self.delivery != D::KnownUnsent {
                    return illegal;
                }
                next.delivery = D::Pending;
            }
            Event::Started => {
                // Starting proves arrival, even if the acknowledgment was lost.
                if self.state != S::Submitted
                    || self.cancel_requested
                    || self.delivery == D::KnownUnsent
                {
                    return illegal;
                }
                next.state = S::Working;
                next.delivery = D::Confirmed;
            }
            Event::InputRequired | Event::AuthRequired => {
                if self.state != S::Working {
                    return illegal;
                }
                next.state = if event == Event::InputRequired {
                    S::InputRequired
                } else {
                    S::AuthRequired
                };
            }
            Event::Resumed => {
                if !self.state.is_interrupted() {
                    return illegal;
                }
                next.state = S::Working;
            }
            Event::Completed => {
                if self.state != S::Working {
                    return illegal;
                }
                next.state = S::Completed;
            }
            Event::Failed(reason) => {
                if !open {
                    return illegal;
                }
                next.state = S::Failed;
                next.failure = Some(reason);
            }
            Event::Declined => {
                if !matches!(self.state, S::Working) && !self.state.is_interrupted() {
                    return illegal;
                }
                next.state = S::Rejected;
                next.rejection = Some(RejectionReason::Declined);
            }
            Event::CancelRequested => {
                if !open || self.cancel_requested {
                    return illegal;
                }
                next.cancel_requested = true;
            }
            Event::Canceled => {
                if !open || !self.cancel_requested {
                    return illegal;
                }
                next.state = S::Canceled;
            }
            Event::OutcomeRetained => {
                if !self.state.is_terminal() || self.ret != Return::None {
                    return illegal;
                }
                next.ret = Return::Retained;
            }
            Event::OutcomeDelivered => {
                if self.ret != Return::Retained {
                    return illegal;
                }
                next.ret = Return::Delivered;
            }
            Event::OutcomeIncorporated => {
                if self.ret != Return::Delivered {
                    return illegal;
                }
                next.ret = Return::Incorporated;
            }
        }
        Ok(next)
    }

    /// What can be done now. Empty only when the request is closed.
    pub fn actions(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.state.is_terminal() {
            match self.ret {
                Return::None => actions.push(Action::Wait),
                Return::Retained => actions.push(Action::RedeliverOutcome),
                Return::Delivered => actions.push(Action::Incorporate),
                Return::Incorporated => {}
            }
            return actions;
        }
        match self.delivery {
            Delivery::Uncertain => actions.push(Action::InspectDelivery),
            Delivery::KnownUnsent => actions.push(Action::RecoverUnsent),
            Delivery::Pending | Delivery::Confirmed => {}
        }
        match self.state {
            TaskState::InputRequired => actions.push(Action::ProvideInput),
            TaskState::AuthRequired => actions.push(Action::Authorize),
            TaskState::Submitted | TaskState::Working => {
                if matches!(self.delivery, Delivery::Pending | Delivery::Confirmed) {
                    actions.push(Action::Wait);
                }
            }
            _ => {}
        }
        if !self.cancel_requested {
            actions.push(Action::Cancel);
        }
        actions
    }

    /// Checks the invariants every reachable state must satisfy.
    pub fn check_invariants(&self) -> Result<(), &'static str> {
        use TaskState as S;
        if self.ret != Return::None && !self.state.is_terminal() {
            return Err("an outcome can only return from a terminal task");
        }
        if (self.state == S::Failed) != self.failure.is_some() {
            return Err("failure reason is set exactly when the task failed");
        }
        if (self.state == S::Rejected) != self.rejection.is_some() {
            return Err("rejection reason is set exactly when the task was rejected");
        }
        if matches!(
            self.state,
            S::Working | S::InputRequired | S::AuthRequired | S::Completed
        ) && self.delivery != Delivery::Confirmed
        {
            return Err("work can only happen on a confirmed delivery");
        }
        if self.state == S::Canceled && !self.cancel_requested {
            return Err("cancellation needs a request");
        }
        if !self.is_closed() && self.actions().is_empty() {
            return Err("an open request must offer an action");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    fn reachable() -> HashSet<Coordination> {
        let mut seen = HashSet::from([Coordination::admitted()]);
        let mut queue = VecDeque::from([Coordination::admitted()]);
        while let Some(state) = queue.pop_front() {
            for event in Event::ALL {
                if let Ok(next) = state.apply(event) {
                    if seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
        }
        seen
    }

    #[test]
    fn every_reachable_state_satisfies_the_invariants() {
        let states = reachable();
        assert!(states.len() > 20, "walk too small: {}", states.len());
        for state in &states {
            if let Err(broken) = state.check_invariants() {
                panic!("{broken}: {state:?}");
            }
        }
    }

    #[test]
    fn terminal_tasks_never_change_state() {
        for state in reachable().into_iter().filter(|s| s.state.is_terminal()) {
            for event in Event::ALL {
                if let Ok(next) = state.apply(event) {
                    assert_eq!(next.state, state.state, "{event:?} moved {state:?}");
                }
            }
        }
    }

    #[test]
    fn every_reachable_state_can_still_close() {
        let states = reachable();
        let closed: HashSet<_> = states.iter().filter(|s| s.is_closed()).copied().collect();
        assert!(!closed.is_empty());
        for start in &states {
            let mut seen = HashSet::from([*start]);
            let mut queue = VecDeque::from([*start]);
            let mut closes = start.is_closed();
            while let Some(state) = queue.pop_front() {
                if closed.contains(&state) {
                    closes = true;
                    break;
                }
                for event in Event::ALL {
                    if let Ok(next) = state.apply(event) {
                        if seen.insert(next) {
                            queue.push_back(next);
                        }
                    }
                }
            }
            assert!(closes, "dead end: {start:?}");
        }
    }

    #[test]
    fn refused_events_leave_the_state_unchanged() {
        let start = Coordination::admitted();
        let error = start.apply(Event::Completed).unwrap_err();
        assert_eq!(error.from, start);
        assert_eq!(error.event, Event::Completed);
    }

    #[test]
    fn destination_finished_with_nothing_returned_is_visible() {
        let state =
            Coordination::replay(&[Event::DeliveryConfirmed, Event::Started, Event::Completed])
                .unwrap();
        assert!(!state.is_closed());
        assert_eq!(state.ret, Return::None);
        assert_eq!(state.actions(), vec![Action::Wait]);
    }

    #[test]
    fn provider_failure_must_still_reach_the_caller() {
        let failed = Coordination::replay(&[
            Event::DeliveryConfirmed,
            Event::Started,
            Event::Failed(FailureReason::Quota),
            Event::OutcomeRetained,
        ])
        .unwrap();
        assert_eq!(failed.failure, Some(FailureReason::Quota));
        assert_eq!(failed.actions(), vec![Action::RedeliverOutcome]);
        let closed = failed
            .apply(Event::OutcomeDelivered)
            .and_then(|s| s.apply(Event::OutcomeIncorporated))
            .unwrap();
        assert!(closed.is_closed());
    }

    #[test]
    fn uncertain_delivery_is_inspected_never_resent() {
        let state = Coordination::replay(&[Event::DeliveryUncertain]).unwrap();
        assert!(state.actions().contains(&Action::InspectDelivery));
        assert!(!state.actions().contains(&Action::RecoverUnsent));
        assert!(state.apply(Event::DeliveryRecovered).is_err());
        let unsent = state.apply(Event::DeliveryKnownUnsent).unwrap();
        assert!(unsent.actions().contains(&Action::RecoverUnsent));
        assert!(unsent.apply(Event::Started).is_err());
    }

    #[test]
    fn a_start_proves_a_lost_acknowledgment() {
        let state = Coordination::replay(&[Event::DeliveryUncertain, Event::Started]).unwrap();
        assert_eq!(state.delivery, Delivery::Confirmed);
    }

    #[test]
    fn admission_refusal_is_terminal_and_returns() {
        let state = Coordination::replay(&[Event::Refused(RejectionReason::Cycle)]).unwrap();
        assert_eq!(state.state, TaskState::Rejected);
        assert!(state.apply(Event::Started).is_err());
        assert!(state.apply(Event::OutcomeRetained).is_ok());
    }

    #[test]
    fn states_use_the_a2a_v1_names() {
        let json = serde_json::to_string(&TaskState::InputRequired).unwrap();
        assert_eq!(json, "\"TASK_STATE_INPUT_REQUIRED\"");
        let event = serde_json::to_string(&Event::Failed(FailureReason::Provider)).unwrap();
        assert_eq!(event, r#"{"event":"failed","reason":"provider"}"#);
        let state: Coordination =
            serde_json::from_str(&serde_json::to_string(&Coordination::admitted()).unwrap())
                .unwrap();
        assert_eq!(state, Coordination::admitted());
    }
}
