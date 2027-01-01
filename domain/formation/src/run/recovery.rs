//! Proof and lineage for automatic continuation of a deferred handoff.

use super::*;

/// A readiness observation, never evidence about an earlier input attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryRecoveryOutcome {
    Ready,
    Unavailable,
    AtCapacity,
    ObservationUnavailable,
    BindingChanged,
    InvalidIdentity,
    UnsupportedRuntime,
    PayloadTooLarge,
}

impl DeliveryRecoveryOutcome {
    pub fn is_blocked(self) -> bool {
        matches!(
            self,
            Self::BindingChanged
                | Self::InvalidIdentity
                | Self::UnsupportedRuntime
                | Self::PayloadTooLarge
        )
    }
}

/// Why a Task stays undelivered until its coordinator acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskDeliveryFailure {
    BindingChanged,
    InvalidIdentity,
    UnsupportedRuntime,
    PayloadTooLarge,
    NoticesExpired,
}

/// Durable evidence permitting a fresh attempt, independent of readiness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryRecoveryProof {
    BeforeAdmission,
    ConfirmedNonSubmission,
}

/// The publication step that an earlier Delivery still needs.
#[derive(Clone, Copy)]
pub enum WindowTaskProbeKind {
    NeedsReservation,
    InPublication,
    Cancellation { needs_reservation: bool },
}

/// Current Worker evidence about an earlier intent.
pub type WindowTaskProbe<'a> =
    &'a (dyn Fn(&str, &DeliveryId, &SeatBinding, WindowTaskProbeKind) -> bool + Send + Sync);

/// Which pending intents must keep their place when offering a Task.
#[derive(Clone, Copy)]
pub enum WindowTaskOrder<'a> {
    /// New Tasks wait for existing capacity deferrals.
    Capacity,
    /// Recovery also orders initial observation waits, older reservations, and current offers.
    Recovery(&'a str, Option<WindowTaskProbe<'a>>),
}

impl WindowTaskOrder<'_> {
    fn includes(
        self,
        delivery: &DeliveryId,
        destination: &SeatBinding,
        needs_reservation: bool,
    ) -> bool {
        match self {
            Self::Recovery(generation, Some(probe)) => {
                let kind = if needs_reservation {
                    WindowTaskProbeKind::NeedsReservation
                } else {
                    WindowTaskProbeKind::InPublication
                };
                probe(generation, delivery, destination, kind)
            }
            _ => needs_reservation,
        }
    }
}

impl Run {
    /// The original identity of a handoff intent.
    pub fn delivery_root(&self, delivery: &DeliveryId) -> Option<&DeliveryId> {
        let (mut id, mut state) = self.deliveries.get_key_value(delivery)?;
        while let Some(predecessor) = &state.predecessor {
            (id, state) = self.deliveries.get_key_value(predecessor)?;
        }
        Some(id)
    }

    /// How many earlier offers this handoff intent has made to the same seat.
    pub fn delivery_prior_attempts(&self, delivery: &DeliveryId) -> u32 {
        let mut attempts = 0;
        let mut current = self.deliveries.get(delivery);
        while let Some(state) = current {
            current = state
                .predecessor
                .as_ref()
                .and_then(|predecessor| self.deliveries.get(predecessor))
                .filter(|prior| prior.destination == state.destination);
            attempts += u32::from(current.is_some());
        }
        attempts
    }

    /// Whether this Task's notices to its current seat have expired too often to
    /// send another. Each one cost the agent a turn without handing over the body.
    /// A seat that moved away and came back starts a new count.
    fn notices_exhausted(&self, current: &DeliveryState) -> bool {
        const MAX_EXPIRED_NOTICES: usize = 3;
        std::iter::successors(Some(current), |state| {
            self.deliveries
                .get(state.predecessor.as_ref()?)
                .filter(|prior| prior.destination == current.destination && !prior.retired)
        })
        .filter(|state| {
            state.non_submission.as_ref().is_some_and(|(_, details)| {
                details.reason == DeliveryNonSubmissionReason::NoticeExpired
            })
        })
        .count()
            >= MAX_EXPIRED_NOTICES
    }

    pub fn delivery_successor(&self, delivery: &DeliveryId) -> Option<&DeliveryId> {
        self.deliveries.get(delivery)?.successor.as_ref()
    }

    pub fn delivery_recovery_outcome(
        &self,
        delivery: &DeliveryId,
    ) -> Option<DeliveryRecoveryOutcome> {
        self.deliveries.get(delivery)?.recovery_outcome
    }

    pub fn delivery_recovery_proof(&self, delivery: &DeliveryId) -> Option<DeliveryRecoveryProof> {
        let state = self.deliveries.get(delivery)?;
        if state.input_abandoned || !state.receipts.is_empty() {
            return None;
        }
        if state.input.is_none() {
            return (state.deferred.is_some()
                || self.rebound_delivery_awaits_first_offer(delivery)
                || (state.task.is_some()
                    && state
                        .offered_generation
                        .as_ref()
                        .is_some_and(|generation| state.fenced_generations.contains(generation))))
            .then_some(DeliveryRecoveryProof::BeforeAdmission);
        }
        state.deferred?;
        let (admission, details) = state.non_submission.as_ref()?;
        if admission.is_empty() || details.reason == DeliveryNonSubmissionReason::SessionMismatch {
            return None;
        }
        Some(DeliveryRecoveryProof::ConfirmedNonSubmission)
    }

    /// Return the generation to defer before recording a rebound predecessor.
    pub fn rebind_predecessor_without_deferral(
        &self,
        delivery: &DeliveryId,
    ) -> Option<Option<String>> {
        let state = self.deliveries.get(delivery)?;
        (state.deferred.is_none()
            && self.delivery_recovery_proof(delivery)
                == Some(DeliveryRecoveryProof::BeforeAdmission))
        .then(|| state.offered_generation.clone())
    }

    fn recovery_intent_eligible(&self, delivery: &DeliveryId) -> bool {
        self.recovery_intent(delivery).is_some_and(|(state, task)| {
            !state.retired && self.seat_bindings.get(&task.task.member) == Some(&state.destination)
        })
    }

    fn recovery_intent(&self, delivery: &DeliveryId) -> Option<(&DeliveryState, &TaskState)> {
        let state = self.deliveries.get(delivery)?;
        let task = state
            .task
            .as_ref()
            .and_then(|task| self.open_task(task).ok())?;
        if self.ended || !task.reports.is_empty() || task.generation != state.task_generation {
            return None;
        }
        let root = self.delivery_root(delivery)?;
        // Historical registrations have no Message lineage. Never guess that an
        // unrelated registration for the same Task was another safe attempt.
        (!self.deliveries.iter().any(|(id, other)| {
            other.task == state.task
                && other.task_generation == state.task_generation
                && self.delivery_root(id) != Some(root)
        }))
        .then_some((state, task))
    }

    fn rebind_head(&self, delivery: &DeliveryId) -> Option<(&DeliveryState, &TaskState)> {
        let state = self.deliveries.get(delivery)?;
        if state.successor.is_some()
            || self.is_cancellation_delivery(delivery)
            || self.delivery_recovery_proof(delivery).is_none()
        {
            return None;
        }
        let (state, task) = self.recovery_intent(delivery)?;
        let mut predecessor = state.predecessor.as_ref();
        while let Some(id) = predecessor {
            self.delivery_recovery_proof(id)?;
            predecessor = self.deliveries.get(id)?.predecessor.as_ref();
        }
        Some((state, task))
    }

    /// The current seat of an input that was proven unsent only after its seat moved.
    /// The move itself could not continue this Delivery without that proof.
    pub fn unsent_delivery_moved_seat(
        &self,
        delivery: &DeliveryId,
    ) -> Option<(&MemberId, &SeatBinding)> {
        let (state, task) = self.rebind_head(delivery)?;
        if !state.retired
            || self.delivery_recovery_proof(delivery)
                != Some(DeliveryRecoveryProof::ConfirmedNonSubmission)
        {
            return None;
        }
        self.seat_bindings.get_key_value(&task.task.member)
    }

    /// Return eligible heads for the original placement, before replacing it.
    pub fn rebind_delivery_heads(&self, member: &MemberId) -> Vec<DeliveryId> {
        let mut heads: Vec<_> = self
            .deliveries
            .iter()
            .filter(|(id, state)| {
                !state.retired
                    && self.seat_binding(member) == Some(&state.destination)
                    && state
                        .task
                        .as_ref()
                        .and_then(|task| self.task(task))
                        .is_some_and(|task| &task.task.member == member)
                    && self.rebind_head(id).is_some()
            })
            .map(|(id, _)| id.clone())
            .collect();
        heads.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        heads
    }

    pub(super) fn register_rebound_delivery(
        &mut self,
        delivery: &DeliveryId,
        predecessor: &DeliveryId,
        destination: &SeatBinding,
        before_admission: bool,
    ) -> Result<(), TransitionError> {
        let required = if before_admission {
            DeliveryRecoveryProof::BeforeAdmission
        } else {
            DeliveryRecoveryProof::ConfirmedNonSubmission
        };
        if self.delivery_recovery_proof(predecessor) != Some(required) {
            return Err(TransitionError::InvalidReceiptEvidence);
        }
        let (prior, task) = self
            .rebind_head(predecessor)
            .ok_or(TransitionError::InvalidReceiptEvidence)?;
        // A seat may return to its first conversation before the input is proven
        // unsent, so a retired predecessor can name the same destination.
        if !prior.retired {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        let task = task.task.id.clone();
        self.link_delivery_successor(delivery, predecessor, &task, destination)
    }

    /// Whether the next ready Task offer can use the registered rebind head directly.
    pub fn rebound_delivery_awaits_first_offer(&self, delivery: &DeliveryId) -> bool {
        self.deliveries.get(delivery).is_some_and(|state| {
            state.task.is_some()
                && state.offered_generation.is_none()
                && state.deferred.is_none()
                && state
                    .predecessor
                    .as_ref()
                    .is_some_and(|id| self.deliveries.get(id).is_some_and(|prior| prior.retired))
        })
    }

    /// Original identities of pending Task intents in the same window.
    pub fn pending_window_task_roots<'a>(
        &'a self,
        destination: &'a SeatBinding,
        order: WindowTaskOrder<'a>,
    ) -> impl Iterator<Item = &'a DeliveryId> + 'a {
        self.deliveries.iter().filter_map(move |(head, state)| {
            if state.successor.is_some()
                || !self.is_task_work_delivery(head)
                || !state.destination.same_delivery_window(destination)
            {
                return None;
            }

            let reserved = self.delivery_reoffer_target(head);
            if let WindowTaskOrder::Recovery(generation, _) = order
                && let Some((destination, offered)) = reserved
            {
                let needs_reservation =
                    self.delivery_reoffer_target_for(head, generation).is_some();
                if (offered == generation || needs_reservation)
                    && order.includes(head, destination, needs_reservation)
                {
                    return self.delivery_root(head);
                }
                return None;
            }
            if reserved.is_none()
                && (self.delivery_recovery_target(head).is_none()
                    || !order.includes(head, &state.destination, true))
            {
                return None;
            }
            if matches!(order, WindowTaskOrder::Recovery(..))
                && state.offered_generation.is_none()
                && state.deferred == Some(DeliveryDeferralReason::ObservationUnavailable)
            {
                return self.delivery_root(head);
            }

            let mut id = head;
            let mut at_capacity = false;
            loop {
                let ancestor = self.deliveries.get(id)?;
                at_capacity |= matches!(
                    ancestor.deferred,
                    Some(
                        DeliveryDeferralReason::WorkerQueueFull
                            | DeliveryDeferralReason::WorkerAtCapacity
                    )
                );
                match &ancestor.predecessor {
                    Some(parent) => id = parent,
                    None => return at_capacity.then_some(id),
                }
            }
        })
    }

    /// Whether a pending window Task precedes this offer in the Team.
    pub fn has_earlier_window_task(
        &self,
        destination: &SeatBinding,
        before: Option<&DeliveryId>,
        order: WindowTaskOrder<'_>,
    ) -> bool {
        if let WindowTaskOrder::Recovery(generation, Some(probe)) = order
            && self.has_earlier_pending_cancellation(destination, before, |notice, offered| {
                probe(
                    generation,
                    notice,
                    destination,
                    WindowTaskProbeKind::Cancellation {
                        needs_reservation: offered != Some(generation),
                    },
                )
            })
        {
            return true;
        }
        let before = before
            .and_then(|delivery| self.delivery_root(delivery))
            .map_or(usize::MAX, |root| self.deliveries[root].registered_at);
        self.pending_window_task_roots(destination, order)
            .any(|root| self.deliveries[root].registered_at < before)
    }

    /// A deferred or newly rebound head that can be inspected without sending input.
    pub fn delivery_recovery_target(&self, delivery: &DeliveryId) -> Option<&SeatBinding> {
        let state = self.deliveries.get(delivery)?;
        let deferred = matches!(
            state.deferred.map(DeliveryDeferralReason::without_detail),
            Some(
                DeliveryDeferralReason::WorkerUnavailable
                    | DeliveryDeferralReason::WorkerAtCapacity
                    | DeliveryDeferralReason::ObservationUnavailable
                    | DeliveryDeferralReason::NoEligibleNativeRoute
            )
        ) && self.delivery_recovery_proof(delivery).is_some();
        if !self.recovery_intent_eligible(delivery)
            || state.successor.is_some()
            || !(deferred || self.rebound_delivery_awaits_first_offer(delivery))
            || state
                .recovery_outcome
                .is_some_and(DeliveryRecoveryOutcome::is_blocked)
            || self.notices_exhausted(state)
        {
            return None;
        }
        let mut predecessor = state.predecessor.as_ref();
        while let Some(id) = predecessor {
            self.delivery_recovery_proof(id)?;
            predecessor = self.deliveries.get(id)?.predecessor.as_ref();
        }
        Some(&state.destination)
    }

    pub(super) fn record_delivery_recovery(
        &mut self,
        delivery: &DeliveryId,
        outcome: DeliveryRecoveryOutcome,
    ) -> Result<(), TransitionError> {
        if self.delivery_recovery_target(delivery).is_none() {
            return Err(TransitionError::DeliveryOutcomeRecorded);
        }
        self.deliveries
            .get_mut(delivery)
            .expect("validated Delivery")
            .recovery_outcome = Some(outcome);
        Ok(())
    }

    pub(super) fn register_delivery_successor(
        &mut self,
        delivery: &DeliveryId,
        predecessor: &DeliveryId,
    ) -> Result<(), TransitionError> {
        let destination = self
            .delivery_recovery_target(predecessor)
            .ok_or(TransitionError::DeliveryOutcomeRecorded)?
            .clone();
        let prior = &self.deliveries[predecessor];
        if self.rebound_delivery_awaits_first_offer(predecessor)
            || prior.recovery_outcome != Some(DeliveryRecoveryOutcome::Ready)
        {
            return Err(TransitionError::InvalidReceiptEvidence);
        }
        let task = prior.task.clone().ok_or(TransitionError::UnknownDelivery)?;
        self.link_delivery_successor(delivery, predecessor, &task, &destination)
    }

    fn link_delivery_successor(
        &mut self,
        delivery: &DeliveryId,
        predecessor: &DeliveryId,
        task: &TaskId,
        destination: &SeatBinding,
    ) -> Result<(), TransitionError> {
        self.register_delivery(delivery, task, destination)?;
        self.deliveries
            .get_mut(delivery)
            .expect("registered Delivery")
            .predecessor = Some(predecessor.clone());
        self.deliveries
            .get_mut(predecessor)
            .expect("validated predecessor")
            .successor = Some(delivery.clone());
        Ok(())
    }

    pub(super) fn require_recovery_admission(
        &self,
        delivery: &DeliveryId,
    ) -> Result<(), TransitionError> {
        let state = self
            .deliveries
            .get(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        if state.successor.is_some() {
            return Err(TransitionError::DeliveryOutcomeRecorded);
        }
        // Notice predecessors are retired without admission when linked.
        // Their current seat and input fence are checked by the notice path.
        if state.predecessor.is_none() || self.is_message_notice(delivery) {
            return Ok(());
        }
        if !self.recovery_intent_eligible(delivery) {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        let mut predecessor = state.predecessor.as_ref();
        while let Some(id) = predecessor {
            if self.delivery_recovery_proof(id).is_none() {
                return Err(TransitionError::InvalidReceiptEvidence);
            }
            predecessor = self.deliveries[id].predecessor.as_ref();
        }
        Ok(())
    }
}

/// Current intent state for existing status and inbox readers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeliveryRecoverySummary {
    pub node_id: String,
    pub task_id: String,
    pub root_delivery_id: String,
    pub current_delivery_id: String,
    pub attempt_count: u64,
    pub state: String,
    pub reason_code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_detail: Option<DeliveryDeferralReason>,
    pub proof_kind: String,
}

impl Run {
    /// The current deferral for a Task's initial or successor offer.
    pub fn current_task_delivery_deferral<'a>(
        &'a self,
        mut delivery: &'a DeliveryId,
    ) -> Option<DeliveryDeferralReason> {
        while let Some(successor) = self.delivery_successor(delivery) {
            delivery = successor;
        }
        if !self.delivery_receipts(delivery).is_empty()
            || self.has_unresolved_delivery_input(delivery)
        {
            return None;
        }
        self.delivery_deferral_reason(delivery)
    }

    /// A current, definitive reason a Task could not reach its assignee.
    pub fn task_delivery_failure(&self, delivery: &DeliveryId) -> Option<TaskDeliveryFailure> {
        let (state, _) = self.recovery_intent(delivery)?;
        if state.successor.is_some()
            || state.retired
            || !state.receipts.is_empty()
            || state.input_unresolved()
            || state.input_abandoned
            || self.is_cancellation_delivery(delivery)
        {
            return None;
        }
        if self.notices_exhausted(state) {
            return Some(TaskDeliveryFailure::NoticesExpired);
        }
        if let Some(outcome) = state.recovery_outcome {
            return match outcome {
                DeliveryRecoveryOutcome::BindingChanged => {
                    Some(TaskDeliveryFailure::BindingChanged)
                }
                DeliveryRecoveryOutcome::InvalidIdentity => {
                    Some(TaskDeliveryFailure::InvalidIdentity)
                }
                DeliveryRecoveryOutcome::UnsupportedRuntime => {
                    Some(TaskDeliveryFailure::UnsupportedRuntime)
                }
                DeliveryRecoveryOutcome::PayloadTooLarge => {
                    Some(TaskDeliveryFailure::PayloadTooLarge)
                }
                DeliveryRecoveryOutcome::Ready
                | DeliveryRecoveryOutcome::Unavailable
                | DeliveryRecoveryOutcome::AtCapacity
                | DeliveryRecoveryOutcome::ObservationUnavailable => None,
            };
        }
        match state.deferred? {
            DeliveryDeferralReason::BindingChanged => Some(TaskDeliveryFailure::BindingChanged),
            DeliveryDeferralReason::PayloadTooLarge => Some(TaskDeliveryFailure::PayloadTooLarge),
            DeliveryDeferralReason::WorkerIncompatible
            | DeliveryDeferralReason::NativeAgentUnsupported => {
                Some(TaskDeliveryFailure::UnsupportedRuntime)
            }
            _ => None,
        }
    }

    /// Classify a failed window move without guessing that an unresolved input was absent.
    pub fn window_rebind_input_unconfirmed(&self, delivery: &DeliveryId) -> Option<bool> {
        let (state, _) = self.recovery_intent(delivery)?;
        if state.successor.is_some()
            || state.retired
            || !state.receipts.is_empty()
            || state.recovery_outcome == Some(DeliveryRecoveryOutcome::Ready)
            || self.is_cancellation_delivery(delivery)
        {
            return None;
        }
        Some(self.delivery_recovery_proof(delivery).is_none())
    }

    pub fn task_delivery_failure_reason(&self, task: &TaskId) -> Option<TaskDeliveryFailure> {
        self.deliveries.iter().find_map(|(delivery, state)| {
            (state.task.as_ref() == Some(task))
                .then(|| self.task_delivery_failure(delivery))
                .flatten()
        })
    }

    pub fn delivery_recovery_summaries(&self) -> Vec<DeliveryRecoverySummary> {
        let mut summaries = Vec::new();
        for (root, original) in &self.deliveries {
            if self.is_cancellation_delivery(root)
                || original.predecessor.is_some()
                || (original.deferred.is_none()
                    && original.successor.is_none()
                    && !original.input_unresolved()
                    && !(original.offered_generation.is_some() && original.receipts.is_empty()))
            {
                continue;
            }
            let mut head = root;
            let mut attempt_count = 1;
            while let Some(next) = self.delivery_successor(head) {
                head = next;
                attempt_count += 1;
            }
            let current = &self.deliveries[head];
            let mut waiting_detail = None;
            let (state, reason) = if !current.receipts.is_empty() {
                ("recovered", "receipt_recorded")
            } else if current.input_abandoned {
                ("uncertain", "input_outcome_unknown")
            } else if current.input_unresolved() {
                ("confirming_input", "awaiting_input_confirmation")
            } else if !self.recovery_intent_eligible(head) {
                ("stopped", "task_or_destination_changed")
            } else if self.notices_exhausted(current) {
                ("blocked", "no_eligible_native_route")
            } else if let Some(outcome) = current
                .recovery_outcome
                .filter(|outcome| outcome.is_blocked())
            {
                (
                    "blocked",
                    match outcome {
                        DeliveryRecoveryOutcome::BindingChanged => "binding_changed",
                        DeliveryRecoveryOutcome::InvalidIdentity => "invalid_identity",
                        DeliveryRecoveryOutcome::UnsupportedRuntime => "unsupported_runtime",
                        DeliveryRecoveryOutcome::PayloadTooLarge => "payload_too_large",
                        _ => unreachable!(),
                    },
                )
            } else if let Some(outcome) = current
                .recovery_outcome
                .filter(|outcome| *outcome != DeliveryRecoveryOutcome::Ready)
            {
                (
                    "waiting",
                    match outcome {
                        DeliveryRecoveryOutcome::AtCapacity => "worker_at_capacity",
                        DeliveryRecoveryOutcome::ObservationUnavailable => {
                            "observation_unavailable"
                        }
                        _ => "native_route_unavailable",
                    },
                )
            } else if current.deferred.is_none() {
                (
                    if attempt_count == 1 {
                        "pending"
                    } else {
                        "retrying"
                    },
                    "awaiting_handoff",
                )
            } else {
                waiting_detail = current.deferred.filter(|reason| {
                    reason.has_detail() && *reason != DeliveryDeferralReason::WorkerQueueFull
                });
                let base = self
                    .delivery_deferral_reason(head)
                    .map(|reason| match reason {
                        DeliveryDeferralReason::WorkerQueueFull => {
                            DeliveryDeferralReason::WorkerAtCapacity
                        }
                        other => other.without_detail(),
                    });
                match base {
                    Some(DeliveryDeferralReason::AwaitingFirstTurn) => {
                        ("waiting", "awaiting_first_turn")
                    }
                    Some(DeliveryDeferralReason::WorkerUnavailable) => {
                        ("waiting", "worker_unavailable")
                    }
                    Some(DeliveryDeferralReason::WorkerAtCapacity) => {
                        ("waiting", "worker_at_capacity")
                    }
                    Some(DeliveryDeferralReason::ObservationUnavailable) => {
                        ("waiting", "observation_unavailable")
                    }
                    Some(DeliveryDeferralReason::NoEligibleNativeRoute)
                        if self.delivery_recovery_proof(head).is_some() =>
                    {
                        ("waiting", "checking_native_route")
                    }
                    Some(DeliveryDeferralReason::PayloadTooLarge) => {
                        ("blocked", "payload_too_large")
                    }
                    Some(DeliveryDeferralReason::BindingChanged) => ("blocked", "binding_changed"),
                    _ => {
                        waiting_detail = None;
                        ("blocked", "non_submission_unproven")
                    }
                }
            };
            let Some(task) = current.task.as_ref() else {
                continue;
            };
            summaries.push(DeliveryRecoverySummary {
                node_id: current.destination.node_id.clone(),
                task_id: task.0.clone(),
                root_delivery_id: root.0.clone(),
                current_delivery_id: head.0.clone(),
                attempt_count,
                state: state.into(),
                reason_code: reason.into(),
                waiting_detail,
                proof_kind: match self.delivery_recovery_proof(head) {
                    Some(DeliveryRecoveryProof::BeforeAdmission) => "before_admission",
                    Some(DeliveryRecoveryProof::ConfirmedNonSubmission) => {
                        "confirmed_non_submission"
                    }
                    None => "none",
                }
                .into(),
            });
        }
        summaries.sort_by(|a, b| a.root_delivery_id.cmp(&b.root_delivery_id));
        summaries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(run: &mut Run, transition: RunTransition) -> Result<(), TransitionError> {
        run.apply(&RunEvent {
            run: run.id().clone(),
            transition,
        })
    }

    fn fixture() -> (Run, DeliveryId) {
        let id = RunId("recovery".into());
        let start = RunEvent {
            run: id,
            transition: RunTransition::Start(Box::new(RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                )
                .unwrap(),
                definition_digest: "fixture".into(),
                azami_version: "test".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            })),
        };
        let mut run = Run::replay(&[start]).unwrap();
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        apply(
            &mut run,
            RunTransition::SeatMember {
                role: RoleId("lead".into()),
                member: MemberId("lead".into()),
            },
        )
        .unwrap();
        run.seat_bindings
            .insert(MemberId("lead".into()), binding.clone());
        apply(
            &mut run,
            RunTransition::IssueTask {
                by: MemberId("lead".into()),
                task: Task {
                    id: TaskId("task".into()),
                    member: MemberId("lead".into()),
                    summary: "work".into(),
                    touching: vec![],
                    acceptance: vec!["done".into()],
                },
            },
        )
        .unwrap();
        let delivery = DeliveryId("delivery:original".into());
        apply(
            &mut run,
            RunTransition::RegisterDelivery {
                delivery: delivery.clone(),
                task: TaskId("task".into()),
                destination: binding,
            },
        )
        .unwrap();
        apply(
            &mut run,
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: delivery.clone(),
                generation: "generation".into(),
                previous_generation: None,
            },
        )
        .unwrap();
        (run, delivery)
    }

    fn admit(run: &mut Run, delivery: &DeliveryId) {
        apply(
            run,
            RunTransition::BindDeliverySession {
                delivery: delivery.clone(),
                evidence: DeliveryBindEvidence::NativeHook {
                    session_id: "session".into(),
                    token_digest: [7; 32],
                    native_session_id: Some("native".into()),
                },
            },
        )
        .unwrap();
        apply(
            run,
            RunTransition::AdmitDeliveryInput {
                delivery: delivery.clone(),
                admission: DeliveryInputAdmission {
                    generation: "generation".into(),
                    expected_session_id: "session".into(),
                    bind_event_id: "bind".into(),
                    abandon_after_ms: 100,
                },
            },
        )
        .unwrap();
    }

    #[test]
    fn report_display_evidence_follows_the_assignment_generation() {
        let id = RunId("recovery".into());
        let event = |transition| RunEvent {
            run: id.clone(),
            transition,
        };
        let lead = MemberId("lead".into());
        let first = MemberId("first".into());
        let role = RoleId("worker".into());
        let task = TaskId("task".into());
        let original = DeliveryId("delivery:original".into());
        let binding = |pane: &str| SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: pane.into(),
            session_id: pane.into(),
        };
        let register = |delivery: &DeliveryId, destination| {
            event(RunTransition::RegisterDelivery {
                delivery: delivery.clone(),
                task: task.clone(),
                destination,
            })
        };
        let report = |id: &str, by| {
            event(RunTransition::RecordReport {
                task: task.clone(),
                report: Report {
                    id: ReportId(id.into()),
                    kind: ReportKind::Progress,
                    by,
                },
            })
        };
        let mut events = vec![
            event(RunTransition::StartWithSeating {
                start: Box::new(RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'worker'\n",
                    )
                    .unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "test".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                }),
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: 2,
                name: None,
            }),
            event(RunTransition::ChangeSeat(SeatingChange::Add {
                role: RoleId("lead".into()),
                member: lead.clone(),
                binding: binding("lead"),
            })),
            event(RunTransition::ChangeSeat(SeatingChange::Add {
                role: role.clone(),
                member: first.clone(),
                binding: binding("original-pane"),
            })),
            event(RunTransition::IssueTask {
                by: lead.clone(),
                task: Task {
                    id: task.clone(),
                    member: first.clone(),
                    summary: "work".into(),
                    touching: vec![],
                    acceptance: vec!["done".into()],
                },
            }),
            register(&original, binding("original-pane")),
            report("original-progress", first.clone()),
        ];
        assert!(
            Run::replay(&events)
                .unwrap()
                .delivery_has_current_assignment_report(&original)
        );

        let mut outgoing = first;
        for (member, pane) in [("successor", "other-pane"), ("returning", "original-pane")] {
            let successor = MemberId(member.into());
            let destination = binding(pane);
            let delivery = DeliveryId(format!("delivery:{member}"));
            events.extend([
                event(RunTransition::SeatingPlanApplied { entries: 2 }),
                event(RunTransition::ChangeSeat(SeatingChange::Transfer {
                    role: role.clone(),
                    outgoing,
                    successor: successor.clone(),
                    binding: destination.clone(),
                    tasks: vec![],
                })),
                event(RunTransition::SeatingHandover {
                    task: task.clone(),
                    successor: successor.clone(),
                    by: Some(lead.clone()),
                }),
                register(&delivery, destination),
            ]);
            let run = Run::replay(&events).unwrap();
            let assignment = run.task(&task).unwrap();
            assert_eq!(assignment.task().member, successor);
            assert_eq!(assignment.reports().len(), 1);
            assert!(!run.delivery_has_current_assignment_report(&delivery));
            outgoing = successor;
        }

        let returned = DeliveryId("delivery:returning".into());
        events.push(report("new-progress", outgoing));
        let run = Run::replay(&events).unwrap();
        assert!(run.delivery_has_current_assignment_report(&returned));
        assert!(!run.delivery_has_current_assignment_report(&original));
    }

    #[test]
    fn rebind_keeps_work_and_does_not_revive_a_retired_head() {
        let (mut run, delivery) = fixture();
        let member = MemberId("lead".into());
        let original = run.seat_binding(&member).unwrap().clone();
        let replacement = SeatBinding {
            window_id: None,
            session_id: "replacement".into(),
            ..original.clone()
        };
        apply(
            &mut run,
            RunTransition::DeferDelivery {
                delivery: delivery.clone(),
                generation: Some("generation".into()),
                reason: DeliveryDeferralReason::WorkerUnavailable,
            },
        )
        .unwrap();
        assert_eq!(run.delivery_recovery_target(&delivery), Some(&original));

        for (placement, destination) in
            [("original", replacement), ("replacement", original.clone())]
        {
            apply(
                &mut run,
                RunTransition::MemberRebound {
                    member: member.clone(),
                    previous_placement: placement.into(),
                    coordinator_placement: "coordinator".into(),
                    destination,
                    binding_revision: "verified".into(),
                    administrator_recovery: false,
                },
            )
            .unwrap();
            assert!(run.delivery_recovery_target(&delivery).is_none());
            let task = run.task(&TaskId("task".into())).unwrap();
            assert_eq!(task.task().member, member);
            assert!(!task.is_closed());
        }
        assert_eq!(run.seat_binding(&member), Some(&original));
        assert_eq!(run.delivery_destination(&delivery), Some(&original));
        assert_eq!(
            run.delivery_recovery_proof(&delivery),
            Some(DeliveryRecoveryProof::BeforeAdmission)
        );
    }

    #[test]
    fn pre_admission_rebound_waits_for_the_normal_recovery_check() {
        let (mut run, original) = fixture();
        let member = MemberId("lead".into());
        let destination = SeatBinding {
            session_id: "next-conversation".into(),
            ..run.seat_binding(&member).unwrap().clone()
        };
        apply(
            &mut run,
            RunTransition::DeferDelivery {
                delivery: original.clone(),
                generation: Some("generation".into()),
                reason: DeliveryDeferralReason::BindingChanged,
            },
        )
        .unwrap();
        assert_eq!(
            run.rebind_delivery_heads(&member),
            std::slice::from_ref(&original)
        );
        apply(
            &mut run,
            RunTransition::MemberRebound {
                member,
                previous_placement: "original".into(),
                coordinator_placement: "coordinator".into(),
                destination: destination.clone(),
                binding_revision: "verified".into(),
                administrator_recovery: false,
            },
        )
        .unwrap();
        let rebound = DeliveryId("delivery:unadmitted-rebound".into());
        let registration = |before_admission| RunTransition::RegisterReboundDelivery {
            delivery: rebound.clone(),
            predecessor: original.clone(),
            destination: destination.clone(),
            before_admission,
        };
        assert_eq!(
            apply(&mut run, registration(false)),
            Err(TransitionError::InvalidReceiptEvidence),
        );
        apply(&mut run, registration(true)).unwrap();
        assert_eq!(run.delivery_recovery_target(&rebound), Some(&destination));
        let reserve = || RunTransition::ReserveFencedDeliveryOffer {
            delivery: rebound.clone(),
            generation: "replacement".into(),
            previous_generation: None,
        };
        assert_eq!(
            apply(&mut run, reserve()),
            Err(TransitionError::InvalidReceiptEvidence)
        );
        apply(
            &mut run,
            RunTransition::RecordDeliveryRecovery {
                delivery: rebound.clone(),
                outcome: DeliveryRecoveryOutcome::Ready,
            },
        )
        .unwrap();
        apply(&mut run, reserve()).unwrap();
    }

    #[test]
    fn a_pending_fenced_offer_is_eligible_for_rebind_only_before_admission() {
        let (mut run, delivery) = fixture();
        let member = MemberId("lead".into());
        assert_eq!(
            run.rebind_delivery_heads(&member),
            std::slice::from_ref(&delivery)
        );
        admit(&mut run, &delivery);
        assert!(run.rebind_delivery_heads(&member).is_empty());
    }

    #[test]
    fn rebound_delivery_uses_only_definitive_head_evidence_and_keeps_late_receipts_separate() {
        for confirmed in [false, true] {
            let (mut run, original) = fixture();
            let member = MemberId("lead".into());
            let destination = SeatBinding {
                window_id: None,
                session_id: "replacement".into(),
                ..run.seat_binding(&member).unwrap().clone()
            };
            admit(&mut run, &original);
            if confirmed {
                apply(
                    &mut run,
                    RunTransition::ConfirmDeliveryNoInput {
                        delivery: original.clone(),
                        generation: "generation".into(),
                        admission_event_id: Some("admission".into()),
                        details: DeliveryNonSubmission {
                            reason: DeliveryNonSubmissionReason::DeadlineExpired,
                            route: DeliveryNativeRoute::SessionQueue,
                        },
                    },
                )
                .unwrap();
            }
            assert_eq!(
                run.rebind_delivery_heads(&member).contains(&original),
                confirmed
            );
            apply(
                &mut run,
                RunTransition::MemberRebound {
                    member,
                    previous_placement: "old".into(),
                    coordinator_placement: "coordinator".into(),
                    destination: destination.clone(),
                    binding_revision: "checked".into(),
                    administrator_recovery: false,
                },
            )
            .unwrap();
            assert!(!run.delivery_is_pending(&original));
            if !confirmed {
                assert_eq!(
                    run.delivery_recovery_summaries()[0].reason_code,
                    "awaiting_input_confirmation"
                );
            }
            let rebound = DeliveryId("delivery:rebound".into());
            assert_eq!(
                apply(
                    &mut run,
                    RunTransition::RegisterReboundDelivery {
                        delivery: rebound.clone(),
                        predecessor: original.clone(),
                        destination: destination.clone(),
                        before_admission: false,
                    }
                )
                .is_ok(),
                confirmed
            );
            let receipt = |digest| RunTransition::RecordDeliveryReceipt {
                delivery: original.clone(),
                receipt: DeliveryReceiptRecord {
                    event_id: "receipt".into(),
                    occurred_at: 3,
                    source_at: None,
                    stage: DeliveryReceiptStage::TurnStarted,
                    source: DeliveryReceiptSource::AgentHook,
                    after_run_end: false,
                },
                owned_evidence: None,
                hook_evidence: Some(DeliveryHookEvidence {
                    session_id: "native".into(),
                    token_digest: [digest; 32],
                }),
            };
            assert!(apply(&mut run, receipt(8)).is_err());
            assert_eq!(apply(&mut run, receipt(7)).is_ok(), !confirmed);
            assert_eq!(
                run.delivery_receipts(&original).len(),
                usize::from(!confirmed)
            );
            assert!(run.delivery_receipts(&rebound).is_empty());
            if confirmed {
                assert!(run.delivery_deferral_reason(&original).is_some());
                assert_eq!(run.current_task_delivery_deferral(&original), None);
                assert_eq!(run.delivery_root(&rebound), Some(&original));
                assert_eq!(run.delivery_recovery_target(&rebound), Some(&destination));
                let reserve = || RunTransition::ReserveFencedDeliveryOffer {
                    delivery: rebound.clone(),
                    generation: "rebound".into(),
                    previous_generation: None,
                };
                assert!(run.rebound_delivery_awaits_first_offer(&rebound));
                assert!(apply(&mut run, reserve()).is_err());
                let ready = || RunTransition::RecordDeliveryRecovery {
                    delivery: rebound.clone(),
                    outcome: DeliveryRecoveryOutcome::Ready,
                };
                apply(&mut run, ready()).unwrap();
                let continuation = DeliveryId("delivery:continuation".into());
                let successor = || RunTransition::RegisterDeliverySuccessor {
                    delivery: continuation.clone(),
                    predecessor: rebound.clone(),
                };
                assert!(apply(&mut run, successor()).is_err());
                apply(&mut run, reserve()).unwrap();
                assert!(run.delivery_successor(&rebound).is_none());
                assert!(!run.rebound_delivery_awaits_first_offer(&rebound));
                apply(
                    &mut run,
                    RunTransition::DeferDelivery {
                        delivery: rebound.clone(),
                        generation: Some("rebound".into()),
                        reason: DeliveryDeferralReason::WorkerAtCapacity,
                    },
                )
                .unwrap();
                apply(&mut run, ready()).unwrap();
                apply(&mut run, successor()).unwrap();
                assert_eq!(run.delivery_root(&continuation), Some(&original));
                assert_eq!(run.delivery_destination(&continuation), Some(&destination));
            }
        }
    }

    #[test]
    fn an_unsent_input_follows_its_moved_seat_only_while_the_task_still_needs_it() {
        let member = MemberId("lead".into());
        let move_to = |run: &mut Run, session: &str| {
            let destination = SeatBinding {
                session_id: session.into(),
                ..run.seat_binding(&member).unwrap().clone()
            };
            apply(
                run,
                RunTransition::MemberRebound {
                    member: member.clone(),
                    previous_placement: "old".into(),
                    coordinator_placement: "coordinator".into(),
                    destination: destination.clone(),
                    binding_revision: "checked".into(),
                    administrator_recovery: false,
                },
            )
            .unwrap();
            destination
        };
        let unsent = |delivery: &DeliveryId| RunTransition::ConfirmDeliveryNoInput {
            delivery: delivery.clone(),
            generation: "generation".into(),
            admission_event_id: Some("admission".into()),
            details: DeliveryNonSubmission {
                reason: DeliveryNonSubmissionReason::DeadlineExpired,
                route: DeliveryNativeRoute::SessionQueue,
            },
        };

        // Without a move, the normal recovery path owns the Delivery.
        let (mut run, original) = fixture();
        admit(&mut run, &original);
        let mut unmoved = run.clone();
        apply(&mut unmoved, unsent(&original)).unwrap();
        assert_eq!(unmoved.unsent_delivery_moved_seat(&original), None);

        // The move alone proves nothing about an unresolved input.
        move_to(&mut run, "second");
        assert_eq!(run.unsent_delivery_moved_seat(&original), None);

        let mut uncertain = run.clone();
        apply(
            &mut uncertain,
            RunTransition::AbandonDeliveryInput {
                delivery: original.clone(),
                reason: "unknown after disconnect".into(),
                checked_at_ms: 1000,
            },
        )
        .unwrap();
        let _ = apply(&mut uncertain, unsent(&original));
        assert_eq!(uncertain.unsent_delivery_moved_seat(&original), None);

        let destination = move_to(&mut run, "session");
        apply(&mut run, unsent(&original)).unwrap();
        assert_eq!(
            run.unsent_delivery_moved_seat(&original),
            Some((&member, &destination)),
            "a seat that returned still needs the Task"
        );
        let task = TaskId("task".into());
        let changes: [fn(&mut Run, &TaskId, &MemberId); 4] = [
            |run, task, _| run.tasks.get_mut(task).unwrap().closed = true,
            |run, task, _| run.tasks.get_mut(task).unwrap().generation += 1,
            |run, _, member| drop(run.seat_bindings.remove(member)),
            |run, _, _| run.ended = true,
        ];
        for change in changes {
            let mut stopped = run.clone();
            change(&mut stopped, &task, &member);
            assert_eq!(stopped.unsent_delivery_moved_seat(&original), None);
        }

        let rebound = DeliveryId("delivery:rebound".into());
        let registration = |delivery: &DeliveryId| RunTransition::RegisterReboundDelivery {
            delivery: delivery.clone(),
            predecessor: original.clone(),
            destination: destination.clone(),
            before_admission: false,
        };
        apply(&mut run, registration(&rebound)).unwrap();
        assert!(run.rebound_delivery_awaits_first_offer(&rebound));
        assert_eq!(run.delivery_recovery_target(&rebound), Some(&destination));
        assert_eq!(run.unsent_delivery_moved_seat(&original), None);
        assert!(apply(&mut run, registration(&DeliveryId("delivery:other".into()))).is_err());

        // A third expired notice reported after the seat left and returned
        // continues there instead of counting against the earlier visit.
        let (mut run, mut delivery) = fixture();
        for _ in 0..2 {
            expire(
                &mut run,
                &delivery,
                DeliveryNonSubmissionReason::NoticeExpired,
            );
            delivery = offer_again(&mut run, &delivery);
        }
        admit(&mut run, &delivery);
        move_to(&mut run, "second");
        let destination = move_to(&mut run, "session");
        apply(
            &mut run,
            RunTransition::ConfirmDeliveryNoInput {
                delivery: delivery.clone(),
                generation: "generation".into(),
                admission_event_id: Some("admission".into()),
                details: DeliveryNonSubmission {
                    reason: DeliveryNonSubmissionReason::NoticeExpired,
                    route: DeliveryNativeRoute::SessionSocket,
                },
            },
        )
        .unwrap();
        assert_eq!(
            run.unsent_delivery_moved_seat(&delivery),
            Some((&member, &destination))
        );
        apply(
            &mut run,
            RunTransition::RegisterReboundDelivery {
                delivery: rebound.clone(),
                predecessor: delivery,
                destination: destination.clone(),
                before_admission: false,
            },
        )
        .unwrap();
        assert_eq!(run.delivery_recovery_target(&rebound), Some(&destination));
    }

    #[test]
    fn an_existing_receipt_blocks_admission_as_a_recorded_outcome() {
        let (mut run, delivery) = fixture();
        apply(
            &mut run,
            RunTransition::RecordDeliveryReceipt {
                delivery: delivery.clone(),
                receipt: DeliveryReceiptRecord {
                    event_id: "receipt".into(),
                    occurred_at: 1,
                    source_at: None,
                    stage: DeliveryReceiptStage::Received,
                    source: DeliveryReceiptSource::Worker,
                    after_run_end: false,
                },
                owned_evidence: None,
                hook_evidence: None,
            },
        )
        .unwrap();
        assert_eq!(
            apply(
                &mut run,
                RunTransition::AdmitDeliveryInput {
                    delivery: delivery.clone(),
                    admission: DeliveryInputAdmission {
                        generation: "generation".into(),
                        expected_session_id: "session".into(),
                        bind_event_id: "bind".into(),
                        abandon_after_ms: 100,
                    },
                },
            ),
            Err(TransitionError::DeliveryOutcomeRecorded)
        );
        assert_eq!(run.delivery_receipts(&delivery).len(), 1);
    }

    #[test]
    fn retirement_ignores_closed_task_reservations_only_without_unresolved_input() {
        let (mut unused, delivery) = fixture();
        let task = TaskId("task".into());
        let mut unresolved = unused.clone();
        admit(&mut unresolved, &delivery);

        unused.tasks.get_mut(&task).unwrap().closed = true;
        assert!(unused.delivery_is_pending(&delivery));
        assert!(unused.delivery_reoffer_target(&delivery).is_none());
        assert!(unused.delivery_retirement_ready("node", "generation"));

        // CloseTask rejects this state. Exercise the audit's defensive check directly.
        unresolved.tasks.get_mut(&task).unwrap().closed = true;
        assert!(!unresolved.delivery_retirement_ready("node", "generation"));
    }

    #[test]
    fn recovery_keeps_legacy_reason_codes_with_additive_waiting_detail() {
        use DeliveryDeferralReason as Reason;
        for (reason, base) in [
            (Reason::WorkerOffline, "worker_unavailable"),
            (Reason::WorkerMaintenance, "worker_unavailable"),
            (Reason::WorkerIncompatible, "worker_unavailable"),
            (Reason::NativeExecutableMissing, "checking_native_route"),
            (Reason::NativeAgentUnsupported, "checking_native_route"),
            (Reason::NativeSocketMissing, "checking_native_route"),
        ] {
            let (mut run, delivery) = fixture();
            apply(
                &mut run,
                RunTransition::DeferDelivery {
                    delivery,
                    generation: Some("generation".into()),
                    reason,
                },
            )
            .unwrap();
            let summary = run.delivery_recovery_summaries().pop().unwrap();
            assert_eq!(summary.state, "waiting");
            assert_eq!(summary.reason_code, base);
            assert_eq!(summary.waiting_detail, Some(reason));
        }
    }

    #[test]
    fn all_deferral_causes_keep_proof_separate_from_recoverability() {
        for (reason, eligible) in [
            (DeliveryDeferralReason::WorkerUnavailable, true),
            (DeliveryDeferralReason::WorkerAtCapacity, true),
            (DeliveryDeferralReason::ObservationUnavailable, true),
            (DeliveryDeferralReason::NoEligibleNativeRoute, true),
            (DeliveryDeferralReason::BindingChanged, false),
            (DeliveryDeferralReason::PayloadTooLarge, false),
        ] {
            let (mut run, delivery) = fixture();
            assert!(run.delivery_recovery_target(&delivery).is_none());
            apply(
                &mut run,
                RunTransition::DeferDelivery {
                    delivery: delivery.clone(),
                    generation: Some("generation".into()),
                    reason,
                },
            )
            .unwrap();
            assert_eq!(
                run.delivery_recovery_proof(&delivery),
                Some(DeliveryRecoveryProof::BeforeAdmission)
            );
            assert_eq!(run.delivery_recovery_target(&delivery).is_some(), eligible);
            assert!(run.delivery_reoffer_target(&delivery).is_none());
        }
    }

    #[test]
    fn admitted_unknown_and_abandoned_input_never_prove_non_submission() {
        let (mut run, delivery) = fixture();
        admit(&mut run, &delivery);
        assert_eq!(run.delivery_recovery_proof(&delivery), None);
        assert!(
            apply(
                &mut run,
                RunTransition::DeferDelivery {
                    delivery: delivery.clone(),
                    generation: Some("generation".into()),
                    reason: DeliveryDeferralReason::WorkerUnavailable
                }
            )
            .is_err()
        );
        apply(
            &mut run,
            RunTransition::AbandonDeliveryInput {
                delivery: delivery.clone(),
                reason: "unknown after disconnect".into(),
                checked_at_ms: 1000,
            },
        )
        .unwrap();
        assert_eq!(run.delivery_recovery_proof(&delivery), None);
        assert!(run.delivery_recovery_target(&delivery).is_none());
    }

    #[test]
    fn exact_non_submission_preserves_separate_admission_proof() {
        for reason in [
            DeliveryNonSubmissionReason::Unavailable,
            DeliveryNonSubmissionReason::RejectedBeforeInput,
            DeliveryNonSubmissionReason::DeadlineExpired,
            DeliveryNonSubmissionReason::SessionMismatch,
        ] {
            let (mut run, delivery) = fixture();
            admit(&mut run, &delivery);
            apply(
                &mut run,
                RunTransition::ConfirmDeliveryNoInput {
                    delivery: delivery.clone(),
                    generation: "generation".into(),
                    admission_event_id: Some("admission".into()),
                    details: DeliveryNonSubmission {
                        route: DeliveryNativeRoute::SessionQueue,
                        reason,
                    },
                },
            )
            .unwrap();
            assert_eq!(
                run.delivery_recovery_proof(&delivery).is_some(),
                reason != DeliveryNonSubmissionReason::SessionMismatch
            );
        }
    }

    fn expire(run: &mut Run, delivery: &DeliveryId, reason: DeliveryNonSubmissionReason) {
        admit(run, delivery);
        apply(
            run,
            RunTransition::ConfirmDeliveryNoInput {
                delivery: delivery.clone(),
                generation: "generation".into(),
                admission_event_id: Some("admission".into()),
                details: DeliveryNonSubmission {
                    route: DeliveryNativeRoute::SessionSocket,
                    reason,
                },
            },
        )
        .unwrap();
    }

    fn offer_again(run: &mut Run, delivery: &DeliveryId) -> DeliveryId {
        let next = DeliveryId(format!("{}+", delivery.0));
        for transition in [
            RunTransition::RecordDeliveryRecovery {
                delivery: delivery.clone(),
                outcome: DeliveryRecoveryOutcome::Ready,
            },
            RunTransition::RegisterDeliverySuccessor {
                delivery: next.clone(),
                predecessor: delivery.clone(),
            },
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: next.clone(),
                generation: "generation".into(),
                previous_generation: None,
            },
        ] {
            apply(run, transition).unwrap();
        }
        next
    }

    #[test]
    fn the_third_expired_notice_to_one_seat_stops_the_next_and_names_the_failure() {
        use DeliveryNonSubmissionReason::{
            DeadlineExpired, NoticeExpired, RejectedBeforeInput, Unavailable,
        };
        let (mut run, mut delivery) = fixture();
        let destination = run.deliveries[&delivery].destination.clone();
        // Attempts that put nothing into the conversation do not count.
        for reason in [
            NoticeExpired,
            DeadlineExpired,
            Unavailable,
            DeadlineExpired,
            NoticeExpired,
            RejectedBeforeInput,
            DeadlineExpired,
        ] {
            expire(&mut run, &delivery, reason);
            assert_eq!(run.delivery_recovery_target(&delivery), Some(&destination));
            assert_eq!(run.task_delivery_failure(&delivery), None, "{reason:?}");
            delivery = offer_again(&mut run, &delivery);
        }
        expire(&mut run, &delivery, NoticeExpired);
        assert_eq!(run.delivery_recovery_target(&delivery), None);
        assert_eq!(
            run.task_delivery_failure(&delivery),
            Some(TaskDeliveryFailure::NoticesExpired)
        );
        let summaries = run.delivery_recovery_summaries();
        let [summary] = summaries.as_slice() else {
            panic!("expected one Task: {summaries:?}");
        };
        assert_eq!(
            (summary.state.as_str(), summary.reason_code.as_str()),
            ("blocked", "no_eligible_native_route")
        );
        // The stopped Task does not hold back later work for the window.
        assert!(!run.has_earlier_window_task(
            &destination,
            None,
            WindowTaskOrder::Recovery("generation", None)
        ));

        // A seat that moved away and back counts from zero.
        let mut returned = run.clone();
        returned.deliveries.get_mut(&delivery).unwrap().retired = true;
        let next = DeliveryId("delivery:returned".into());
        let task = TaskId("task".into());
        returned
            .link_delivery_successor(&next, &delivery, &task, &destination)
            .unwrap();
        assert!(!returned.notices_exhausted(&returned.deliveries[&next]));

        // The Task stays unsent, so another window may still receive it.
        let member = MemberId("lead".into());
        assert_eq!(
            run.rebind_delivery_heads(&member),
            std::slice::from_ref(&delivery)
        );
        let moved = SeatBinding {
            pane_id: "another-pane".into(),
            ..destination
        };
        let rebound = DeliveryId("delivery:moved".into());
        for transition in [
            RunTransition::MemberRebound {
                member,
                previous_placement: "original".into(),
                coordinator_placement: "coordinator".into(),
                destination: moved.clone(),
                binding_revision: "verified".into(),
                administrator_recovery: false,
            },
            RunTransition::RegisterReboundDelivery {
                delivery: rebound.clone(),
                predecessor: delivery.clone(),
                destination: moved.clone(),
                before_admission: false,
            },
        ] {
            apply(&mut run, transition).unwrap();
        }
        assert_eq!(run.task_delivery_failure(&delivery), None);
        for transition in [
            RunTransition::RecordDeliveryRecovery {
                delivery: rebound.clone(),
                outcome: DeliveryRecoveryOutcome::Ready,
            },
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: rebound.clone(),
                generation: "generation".into(),
                previous_generation: None,
            },
        ] {
            apply(&mut run, transition).unwrap();
        }
        // The new window gets its own three notices.
        expire(&mut run, &rebound, NoticeExpired);
        assert_eq!(run.delivery_recovery_target(&rebound), Some(&moved));
        assert_eq!(run.task_delivery_failure(&rebound), None);
    }

    #[test]
    fn temporary_observation_failure_allows_recovery_of_the_same_destination() {
        let (mut run, delivery) = fixture();
        let destination = run.deliveries[&delivery].destination.clone();
        apply(
            &mut run,
            RunTransition::DeferDelivery {
                delivery: delivery.clone(),
                generation: Some("generation".into()),
                reason: DeliveryDeferralReason::ObservationUnavailable,
            },
        )
        .unwrap();
        apply(
            &mut run,
            RunTransition::RecordDeliveryRecovery {
                delivery: delivery.clone(),
                outcome: DeliveryRecoveryOutcome::ObservationUnavailable,
            },
        )
        .unwrap();
        assert_eq!(run.delivery_recovery_target(&delivery), Some(&destination));

        apply(
            &mut run,
            RunTransition::RecordDeliveryRecovery {
                delivery: delivery.clone(),
                outcome: DeliveryRecoveryOutcome::Ready,
            },
        )
        .unwrap();
        let successor = DeliveryId("delivery:successor".into());
        apply(
            &mut run,
            RunTransition::RegisterDeliverySuccessor {
                delivery: successor.clone(),
                predecessor: delivery,
            },
        )
        .unwrap();
        assert_eq!(run.deliveries[&successor].destination, destination);
    }

    #[test]
    fn successor_is_unique_and_reports_stop_admission() {
        let (mut run, delivery) = fixture();
        apply(
            &mut run,
            RunTransition::DeferDelivery {
                delivery: delivery.clone(),
                generation: Some("generation".into()),
                reason: DeliveryDeferralReason::WorkerAtCapacity,
            },
        )
        .unwrap();
        let next = DeliveryId("delivery:successor".into());
        assert!(
            apply(
                &mut run,
                RunTransition::RegisterDeliverySuccessor {
                    delivery: next.clone(),
                    predecessor: delivery.clone()
                }
            )
            .is_err()
        );
        apply(
            &mut run,
            RunTransition::RecordDeliveryRecovery {
                delivery: delivery.clone(),
                outcome: DeliveryRecoveryOutcome::Ready,
            },
        )
        .unwrap();
        apply(
            &mut run,
            RunTransition::RegisterDeliverySuccessor {
                delivery: next.clone(),
                predecessor: delivery.clone(),
            },
        )
        .unwrap();
        assert!(
            apply(
                &mut run,
                RunTransition::RegisterDeliverySuccessor {
                    delivery: DeliveryId("competing".into()),
                    predecessor: delivery.clone()
                }
            )
            .is_err()
        );
        assert_eq!(run.delivery_root(&next), Some(&delivery));
        assert!(run.require_recovery_admission(&delivery).is_err());
        assert!(run.require_recovery_admission(&next).is_ok());
        apply(
            &mut run,
            RunTransition::RecordReport {
                task: TaskId("task".into()),
                report: Report {
                    id: ReportId("progress".into()),
                    kind: ReportKind::Progress,
                    by: MemberId("lead".into()),
                },
            },
        )
        .unwrap();
        assert!(run.require_recovery_admission(&next).is_err());
    }

    #[test]
    fn competing_registration_cancel_and_run_end_stop_recovery() {
        for competing in [false, true] {
            let (mut run, delivery) = fixture();
            apply(
                &mut run,
                RunTransition::DeferDelivery {
                    delivery: delivery.clone(),
                    generation: Some("generation".into()),
                    reason: DeliveryDeferralReason::WorkerAtCapacity,
                },
            )
            .unwrap();
            assert!(run.delivery_recovery_target(&delivery).is_some());
            if competing {
                let destination = run.delivery_recovery_target(&delivery).unwrap().clone();
                apply(
                    &mut run,
                    RunTransition::RegisterDelivery {
                        delivery: DeliveryId("independent-intent".into()),
                        task: TaskId("task".into()),
                        destination,
                    },
                )
                .unwrap();
            } else {
                apply(
                    &mut run,
                    RunTransition::CancelTask {
                        task: TaskId("task".into()),
                        reason: "no longer needed".into(),
                    },
                )
                .unwrap();
                apply(&mut run, RunTransition::End).unwrap();
            }
            assert!(run.delivery_recovery_target(&delivery).is_none());
            assert!(
                apply(
                    &mut run,
                    RunTransition::RecordDeliveryRecovery {
                        delivery,
                        outcome: DeliveryRecoveryOutcome::Ready,
                    }
                )
                .is_err()
            );
        }
    }
}
