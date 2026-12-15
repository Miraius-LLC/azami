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

/// Durable evidence permitting a fresh attempt, independent of readiness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryRecoveryProof {
    BeforeAdmission,
    ConfirmedNonSubmission,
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
        if state.input_abandoned || !state.receipts.is_empty() || state.deferred.is_none() {
            return None;
        }
        if state.input.is_none() {
            return Some(DeliveryRecoveryProof::BeforeAdmission);
        }
        let (admission, details) = state.non_submission.as_ref()?;
        if admission.is_empty() || details.reason == DeliveryNonSubmissionReason::SessionMismatch {
            return None;
        }
        Some(DeliveryRecoveryProof::ConfirmedNonSubmission)
    }

    fn recovery_intent_eligible(&self, delivery: &DeliveryId) -> bool {
        let Some(state) = self.deliveries.get(delivery) else {
            return false;
        };
        let Some(task) = state
            .task
            .as_ref()
            .and_then(|task| self.open_task(task).ok())
        else {
            return false;
        };
        if self.ended
            || !task.reports.is_empty()
            || task.generation != state.task_generation
            || self.seat_bindings.get(&task.task.member) != Some(&state.destination)
        {
            return false;
        }
        let Some(root) = self.delivery_root(delivery) else {
            return false;
        };
        // Historical registrations have no Message lineage. Never guess that an
        // unrelated registration for the same Task was another safe attempt.
        !self.deliveries.iter().any(|(id, other)| {
            other.task == state.task
                && other.task_generation == state.task_generation
                && self.delivery_root(id) != Some(root)
        })
    }

    /// A deferred head that can be inspected without sending input.
    pub fn delivery_recovery_target(&self, delivery: &DeliveryId) -> Option<&SeatBinding> {
        let state = self.deliveries.get(delivery)?;
        if !self.recovery_intent_eligible(delivery)
            || state.successor.is_some()
            || self.delivery_recovery_proof(delivery).is_none()
            || state
                .recovery_outcome
                .is_some_and(DeliveryRecoveryOutcome::is_blocked)
            || !matches!(
                state.deferred.map(DeliveryDeferralReason::without_detail),
                Some(
                    DeliveryDeferralReason::WorkerUnavailable
                        | DeliveryDeferralReason::WorkerAtCapacity
                        | DeliveryDeferralReason::ObservationUnavailable
                        | DeliveryDeferralReason::NoEligibleNativeRoute
                )
            )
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
        if prior.recovery_outcome != Some(DeliveryRecoveryOutcome::Ready) {
            return Err(TransitionError::InvalidReceiptEvidence);
        }
        let task = prior.task.clone().ok_or(TransitionError::UnknownDelivery)?;
        self.register_delivery(delivery, &task, &destination)?;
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
        if state.predecessor.is_none() {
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
    pub fn delivery_recovery_summaries(&self) -> Vec<DeliveryRecoverySummary> {
        let mut summaries = Vec::new();
        for (root, original) in &self.deliveries {
            if self.is_cancellation_delivery(root)
                || original.predecessor.is_some()
                || (original.deferred.is_none() && original.successor.is_none())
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
            } else if current.input_abandoned || current.input_unresolved() {
                ("uncertain", "input_outcome_unknown")
            } else if !self.recovery_intent_eligible(head) {
                ("stopped", "task_or_destination_changed")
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
                ("retrying", "awaiting_handoff")
            } else {
                waiting_detail = current.deferred.filter(|reason| {
                    reason.has_detail() && *reason != DeliveryDeferralReason::WorkerQueueFull
                });
                let base = current.deferred.map(|reason| match reason {
                    DeliveryDeferralReason::WorkerQueueFull => {
                        DeliveryDeferralReason::WorkerAtCapacity
                    }
                    other => other.without_detail(),
                });
                match base {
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
            transition: RunTransition::Start(RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                )
                .unwrap(),
                definition_digest: "fixture".into(),
                azami_version: "test".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            }),
        };
        let mut run = Run::replay(&[start]).unwrap();
        let binding = SeatBinding {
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
                evidence: DeliveryHookEvidence {
                    session_id: "session".into(),
                    token_digest: [7; 32],
                },
                native_session_id: Some("native".into()),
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
            assert_eq!(run.delivery_recovery_proof(&delivery), None);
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
