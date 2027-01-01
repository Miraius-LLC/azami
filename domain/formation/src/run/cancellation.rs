//! Cancellation notice eligibility, independent of the closed work it describes.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CancellationNotice {
    task: TaskId,
    member: MemberId,
    destination: Option<SeatBinding>,
    withdrawn: bool,
}

/// Public evidence about a notice, never proof that earlier tools stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CancellationNoticeSummary {
    pub task_id: String,
    pub member_id: String,
    pub delivery_id: String,
    pub message_id: String,
    pub state: String,
}

#[cfg(any(test, feature = "test-fixtures"))]
std::thread_local! {
    static CANCELLATION_SUMMARY_PROJECTIONS: std::cell::Cell<Option<usize>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(any(test, feature = "test-fixtures"))]
pub fn begin_cancellation_summary_projection_count() {
    CANCELLATION_SUMMARY_PROJECTIONS.with(|count| count.set(Some(0)));
}

#[cfg(any(test, feature = "test-fixtures"))]
pub fn take_cancellation_summary_projection_count() -> usize {
    CANCELLATION_SUMMARY_PROJECTIONS
        .with(|count| count.take())
        .unwrap_or(0)
}

#[cfg(any(test, feature = "test-fixtures"))]
pub fn count_cancellation_summary_projections<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    begin_cancellation_summary_projection_count();
    let output = operation();
    (output, take_cancellation_summary_projection_count())
}

#[cfg(any(test, feature = "test-fixtures"))]
fn record_cancellation_summary_projection() {
    CANCELLATION_SUMMARY_PROJECTIONS.with(|count| {
        if let Some(current) = count.get() {
            count.set(Some(current + 1));
        }
    });
}

impl Run {
    pub fn is_cancellation_delivery(&self, delivery: &DeliveryId) -> bool {
        self.cancellation_notices.contains_key(delivery)
    }

    /// Return the Task and recipient of a recorded cancellation notice.
    pub fn cancellation_notice_target(
        &self,
        delivery: &DeliveryId,
    ) -> Option<(&TaskId, &MemberId)> {
        self.cancellation_notices
            .get(delivery)
            .map(|notice| (&notice.task, &notice.member))
    }

    fn summarize_cancellation_notice(
        &self,
        id: &DeliveryId,
        notice: &CancellationNotice,
    ) -> CancellationNoticeSummary {
        #[cfg(any(test, feature = "test-fixtures"))]
        record_cancellation_summary_projection();
        let state = match self.deliveries.get(id) {
            Some(state)
                if state
                    .receipts
                    .iter()
                    .any(|r| r.stage == DeliveryReceiptStage::TurnStarted) =>
            {
                "turn_started"
            }
            Some(state) if !state.receipts.is_empty() => "received",
            Some(state) if state.input_abandoned => "abandoned",
            Some(state) if state.input_unresolved() => "input_unknown",
            _ if notice.withdrawn => "binding_changed",
            _ if notice.destination.is_none() => "no_destination",
            Some(state)
                if state.deferred
                    == Some(DeliveryDeferralReason::WorkerCancellationUnsupported) =>
            {
                "worker_cancellation_unsupported"
            }
            Some(state) if state.deferred.is_some() => "deferred",
            _ if self.ended => "run_ended_not_sent",
            _ => "pending",
        };
        CancellationNoticeSummary {
            task_id: notice.task.0.clone(),
            member_id: notice.member.0.clone(),
            delivery_id: id.0.clone(),
            message_id: format!("message:{}", id.0),
            state: state.into(),
        }
    }

    /// Return the summary for one Task's recorded cancellation notice, if any.
    pub fn cancellation_notice_summary(&self, task: &TaskId) -> Option<CancellationNoticeSummary> {
        self.cancellation_notices
            .iter()
            .find(|(_, notice)| &notice.task == task)
            .map(|(id, notice)| self.summarize_cancellation_notice(id, notice))
    }

    pub fn cancellation_notice_summaries(&self) -> Vec<CancellationNoticeSummary> {
        let mut result: Vec<_> = self
            .cancellation_notices
            .iter()
            .map(|(id, notice)| self.summarize_cancellation_notice(id, notice))
            .collect();
        result.sort_by(|a, b| a.delivery_id.cmp(&b.delivery_id));
        result
    }

    pub(super) fn register_cancellation_notice(
        &mut self,
        delivery: &DeliveryId,
        task: &TaskId,
        member: &MemberId,
        destination: &Option<SeatBinding>,
    ) -> Result<(), TransitionError> {
        let work = self.tasks.get(task).ok_or(TransitionError::UnknownTask)?;
        let seat = self.seat_bindings.get(member);
        let matches_seat = match (seat, destination.as_ref()) {
            (Some(seat), Some(destination)) => seat.matches_notice_destination(destination),
            (None, None) => true,
            _ => false,
        };
        if !work.is_canceled() || &work.task.member != member || !matches_seat {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        if delivery.0.trim().is_empty()
            || self.deliveries.contains_key(delivery)
            || self.cancellation_notices.contains_key(delivery)
            || self
                .cancellation_notices
                .values()
                .any(|notice| &notice.task == task)
        {
            return Err(TransitionError::DuplicateDelivery);
        }
        let generation = work.generation;
        // The notice records only Node, pane and session. The placement owns
        // any window evidence used by later delivery checks.
        let destination = seat.cloned();
        if let Some(destination) = &destination {
            self.deliveries.insert(
                delivery.clone(),
                DeliveryState::new(Some(task.clone()), generation, destination.clone()),
            );
        }
        self.cancellation_notices.insert(
            delivery.clone(),
            CancellationNotice {
                task: task.clone(),
                member: member.clone(),
                destination,
                withdrawn: false,
            },
        );
        Ok(())
    }

    pub(super) fn eligible_delivery_task(
        &self,
        delivery: &DeliveryId,
    ) -> Result<&TaskState, TransitionError> {
        let state = self
            .deliveries
            .get(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        let task_id = state
            .task
            .as_ref()
            .ok_or(TransitionError::UnknownDelivery)?;
        let task = match self.cancellation_notices.get(delivery) {
            Some(notice) => {
                if notice.withdrawn
                    || self.ended
                    || notice.destination.as_ref() != Some(&state.destination)
                {
                    return Err(TransitionError::InvalidDeliveryDestination);
                }
                self.tasks
                    .get(task_id)
                    .filter(|task| task.is_canceled() && task.task.member == notice.member)
                    .ok_or(TransitionError::InvalidDeliveryDestination)?
            }
            None => self.open_task(task_id)?,
        };
        if state.retired
            || task.generation != state.task_generation
            || self.seat_bindings.get(&task.task.member) != Some(&state.destination)
        {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        Ok(task)
    }

    /// Some(None) is an eligible first reservation; Some(Some(generation)) is a reoffer.
    pub fn cancellation_offer_target(
        &self,
        delivery: &DeliveryId,
        generation: &str,
    ) -> Option<Option<String>> {
        if !self.is_cancellation_delivery(delivery) || self.ended {
            return None;
        }
        self.eligible_delivery_task(delivery).ok()?;
        let state = self.deliveries.get(delivery)?;
        if state.input.is_some()
            || state.deferred.is_some()
            || state.input_abandoned
            || !state.receipts.is_empty()
        {
            return None;
        }
        if state.offered_generation.is_none() {
            return state.bound.is_none().then_some(None);
        }
        self.delivery_reoffer_target_for(delivery, generation)
            .map(|(_, prior)| Some(prior.to_owned()))
    }

    /// Whether an earlier notice to this conversation still needs publication.
    pub fn has_earlier_pending_cancellation(
        &self,
        destination: &SeatBinding,
        before: Option<&DeliveryId>,
        precedes: impl Fn(&DeliveryId, Option<&str>) -> bool,
    ) -> bool {
        self.pending_cancellations_before(destination, before)
            .any(|(notice, prior)| precedes(notice, prior.as_deref()))
    }

    /// Return the oldest earlier cancellation that still needs publication.
    pub fn earliest_pending_cancellation<'a>(
        &'a self,
        destination: &'a SeatBinding,
        before: &DeliveryId,
        precedes: impl Fn(&DeliveryId, Option<&str>) -> bool,
    ) -> Option<&'a DeliveryId> {
        self.pending_cancellations_before(destination, Some(before))
            .filter(|(notice, prior)| precedes(notice, prior.as_deref()))
            .min_by_key(|(notice, _)| self.deliveries[*notice].registered_at)
            .map(|(notice, _)| notice)
    }

    fn pending_cancellations_before<'a>(
        &'a self,
        destination: &'a SeatBinding,
        before: Option<&DeliveryId>,
    ) -> impl Iterator<Item = (&'a DeliveryId, Option<String>)> + 'a {
        let before = before
            .and_then(|delivery| self.delivery_root(delivery))
            .map_or(usize::MAX, |root| self.deliveries[root].registered_at);
        self.cancellation_notices.keys().filter_map(move |notice| {
            let state = self.deliveries.get(notice)?;
            if state.registered_at < before
                && state.destination.session_id == destination.session_id
                && state.destination.same_delivery_window(destination)
            {
                self.cancellation_offer_target(notice, "")
                    .map(|generation| (notice, generation))
            } else {
                None
            }
        })
    }

    pub(super) fn unresolved_notice_input(
        &self,
        member: &MemberId,
    ) -> Option<(TaskId, DeliveryId)> {
        self.cancellation_notices
            .iter()
            .filter(|(_, notice)| &notice.member == member)
            .filter(|(id, _)| {
                self.deliveries
                    .get(*id)
                    .is_some_and(DeliveryState::input_unresolved)
            })
            .min_by(|(left_id, left), (right_id, right)| {
                (&left.task.0, &left_id.0).cmp(&(&right.task.0, &right_id.0))
            })
            .map(|(delivery, notice)| (notice.task.clone(), delivery.clone()))
    }

    pub(super) fn withdraw_notices(&mut self, member: &MemberId) {
        self.message_notices
            .retain(|_, recipient| recipient != member);
        for notice in self
            .cancellation_notices
            .values_mut()
            .filter(|notice| &notice.member == member)
        {
            notice.withdrawn = true;
        }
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

    fn fixture() -> (Run, DeliveryId, SeatBinding) {
        fixture_with_destination(true)
    }

    fn fixture_with_destination(has_destination: bool) -> (Run, DeliveryId, SeatBinding) {
        let definition = FormationDefinition::from_toml("version = 1\nid = 'notice'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'worker'\n[[roles]]\nid = 'spare'\n").unwrap();
        let mut run = Run::start(
            RunId("run".into()),
            RunStart {
                definition,
                definition_digest: "fixture".into(),
                azami_version: "test".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            },
        )
        .unwrap();
        for role in ["lead", "worker"] {
            apply(
                &mut run,
                RunTransition::SeatMember {
                    member: MemberId(role.into()),
                    role: RoleId(role.into()),
                },
            )
            .unwrap();
            run.seat_bindings.insert(
                MemberId(role.into()),
                SeatBinding {
                    window_id: None,
                    node_id: "node".into(),
                    pane_id: role.into(),
                    session_id: role.into(),
                },
            );
        }
        let binding = run
            .seat_binding(&MemberId("worker".into()))
            .unwrap()
            .clone();
        if !has_destination {
            // A historical SeatMember Event can have a Role and no binding.
            run.seat_bindings.remove(&MemberId("worker".into()));
        }
        apply(
            &mut run,
            RunTransition::IssueTask {
                by: MemberId("lead".into()),
                task: Task {
                    id: TaskId("task".into()),
                    member: MemberId("worker".into()),
                    summary: "work".into(),
                    touching: vec![],
                    acceptance: vec!["done".into()],
                },
            },
        )
        .unwrap();
        apply(
            &mut run,
            RunTransition::CancelTask {
                task: TaskId("task".into()),
                reason: "obsolete".into(),
            },
        )
        .unwrap();
        let id = DeliveryId("delivery:notice".into());
        apply(
            &mut run,
            RunTransition::RegisterCancellationNotice {
                delivery: id.clone(),
                task: TaskId("task".into()),
                member: MemberId("worker".into()),
                destination: has_destination.then(|| binding.clone()),
            },
        )
        .unwrap();
        (run, id, binding)
    }

    fn reserve(run: &mut Run, id: &DeliveryId) {
        apply(
            run,
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: id.clone(),
                generation: "g".into(),
                previous_generation: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn legacy_message_notice_replay_keeps_the_waiting_seat_unavailable_for_input() {
        let (mut run, _, mut seat) = fixture();
        let member = MemberId("worker".into());
        seat.session_id.clear();
        seat.window_id = Some("waiting-window".into());
        run.seat_bindings.insert(member.clone(), seat.clone());
        let delivery = DeliveryId("delivery:legacy-message".into());
        let mut recorded = SeatBinding {
            window_id: None,
            ..seat.clone()
        };

        recorded.window_id = Some("different-window".into());
        assert_eq!(
            run.register_message_notice(&delivery, &member, &recorded),
            Err(TransitionError::InvalidDeliveryDestination)
        );
        recorded.window_id = None;
        recorded.session_id = "different-session".into();
        assert_eq!(
            run.register_message_notice(&delivery, &member, &recorded),
            Err(TransitionError::InvalidDeliveryDestination)
        );
        recorded.session_id.clear();
        run.register_message_notice(&delivery, &member, &recorded)
            .unwrap();
        assert_eq!(run.message_notice_destination(&delivery), Some(&seat));
        assert_eq!(
            run.eligible_delivery(&delivery),
            Err(TransitionError::InvalidDeliveryDestination)
        );
    }

    fn bind(run: &mut Run, id: &DeliveryId) {
        apply(
            run,
            RunTransition::BindDeliverySession {
                delivery: id.clone(),
                evidence: DeliveryBindEvidence::NativeHook {
                    session_id: "worker".into(),
                    token_digest: [7; 32],
                    native_session_id: Some("native".into()),
                },
            },
        )
        .unwrap();
    }
    fn admit(run: &mut Run, id: &DeliveryId) -> Result<(), TransitionError> {
        apply(
            run,
            RunTransition::AdmitDeliveryInput {
                delivery: id.clone(),
                admission: DeliveryInputAdmission {
                    generation: "g".into(),
                    expected_session_id: "worker".into(),
                    bind_event_id: "bind".into(),
                    abandon_after_ms: 100,
                },
            },
        )
    }
    fn changes(binding: &SeatBinding) -> Vec<SeatingChange> {
        vec![
            SeatingChange::Vacate {
                role: RoleId("worker".into()),
                member: MemberId("worker".into()),
            },
            SeatingChange::Reseat {
                source: RoleId("worker".into()),
                destination: RoleId("spare".into()),
                member: MemberId("worker".into()),
                binding: binding.clone(),
            },
            SeatingChange::Transfer {
                role: RoleId("worker".into()),
                outgoing: MemberId("worker".into()),
                successor: MemberId("next".into()),
                binding: SeatBinding {
                    window_id: None,
                    node_id: binding.node_id.clone(),
                    pane_id: "next".into(),
                    session_id: "next".into(),
                },
                tasks: vec![],
            },
        ]
    }

    #[test]
    fn cancellation_does_not_reopen_work_and_registers_only_one_notice() {
        let (mut run, id, binding) = fixture();
        assert!(run.task(&TaskId("task".into())).unwrap().is_closed());
        assert!(
            apply(
                &mut run,
                RunTransition::RegisterDelivery {
                    delivery: DeliveryId("work-again".into()),
                    task: TaskId("task".into()),
                    destination: binding.clone()
                }
            )
            .is_err()
        );
        assert_eq!(run.cancellation_offer_target(&id, "g"), Some(None));
        assert!(
            apply(
                &mut run,
                RunTransition::RegisterCancellationNotice {
                    delivery: DeliveryId("duplicate".into()),
                    task: TaskId("task".into()),
                    member: MemberId("worker".into()),
                    destination: Some(binding)
                }
            )
            .is_err()
        );
        reserve(&mut run, &id);
        bind(&mut run, &id);
        admit(&mut run, &id).unwrap();
        assert_eq!(run.cancellation_offer_target(&id, "replacement"), None);
        assert_eq!(
            run.cancellation_notice_summaries()[0].state,
            "input_unknown"
        );
        assert!(matches!(
            apply(&mut run, RunTransition::End),
            Err(TransitionError::DeliveryInputUnresolved { .. })
        ));
    }

    #[test]
    fn notice_admission_fences_all_withdrawals_with_zero_open_tasks() {
        let (base, id, binding) = fixture();
        for change in changes(&binding) {
            let mut run = base.clone();
            reserve(&mut run, &id);
            bind(&mut run, &id);
            admit(&mut run, &id).unwrap();
            let before = run.clone();
            let error = run
                .apply_seating_plan(std::slice::from_ref(&change))
                .unwrap_err();
            assert_eq!(error.reason, SeatingError::DeliveryInputUnresolved);
            assert_eq!(run, before);
            // Expiry alone cannot release the fence; explicit abandonment can.
            apply(
                &mut run,
                RunTransition::AbandonDeliveryInput {
                    delivery: id.clone(),
                    reason: "unknown".into(),
                    checked_at_ms: 100,
                },
            )
            .unwrap();
            run.apply_seating_plan(&[change]).unwrap();
        }
    }

    #[test]
    fn seating_first_invalidates_even_same_session_notice() {
        let (base, id, binding) = fixture();
        for reserved in [false, true] {
            for mut change in changes(&binding) {
                let mut run = base.clone();
                if reserved {
                    reserve(&mut run, &id);
                    bind(&mut run, &id);
                }
                run.apply_seating_plan(std::slice::from_ref(&change))
                    .unwrap();
                if let SeatingChange::Reseat {
                    source,
                    destination,
                    ..
                } = &mut change
                {
                    std::mem::swap(source, destination);
                    run.apply_seating_plan(&[change]).unwrap();
                }
                assert_eq!(run.cancellation_offer_target(&id, "new"), None);
                assert_eq!(run.delivery_is_pending(&id), reserved);
                assert_eq!(run.delivery_retirement_ready("node", "g"), !reserved);
                assert!(admit(&mut run, &id).is_err());
                assert_eq!(
                    run.cancellation_notice_summaries()[0].state,
                    "binding_changed"
                );
            }
        }
    }

    #[test]
    fn a_reserved_cancellation_notice_cannot_bind_after_the_seat_is_vacated() {
        let (mut run, id, binding) = fixture();
        reserve(&mut run, &id);
        bind(&mut run.clone(), &id);

        run.apply_seating_plan(&[changes(&binding).remove(0)])
            .unwrap();
        let late_bind = apply(
            &mut run,
            RunTransition::BindDeliverySession {
                delivery: id.clone(),
                evidence: DeliveryBindEvidence::NativeHook {
                    session_id: "worker".into(),
                    token_digest: [7; 32],
                    native_session_id: Some("native".into()),
                },
            },
        );
        assert_eq!(late_bind, Err(TransitionError::InvalidDeliveryDestination));
        assert!(run.delivery_receipts(&id).is_empty());
    }

    #[test]
    fn cancellation_notice_rejects_unrelated_work_and_ended_team() {
        let (mut run, id, _) = fixture();
        for (task, member) in [("unrelated", "worker"), ("task", "lead")] {
            let recipient = MemberId(member.into());
            let destination = run.seat_binding(&recipient).cloned();
            assert!(
                run.register_cancellation_notice(
                    &DeliveryId("invalid-notice".into()),
                    &TaskId(task.into()),
                    &recipient,
                    &destination,
                )
                .is_err()
            );
        }
        apply(&mut run, RunTransition::End).unwrap();
        assert!(run.eligible_delivery(&id).is_err());

        let (unbound, id, _) = fixture_with_destination(false);
        assert_eq!(
            unbound.cancellation_notice_summaries()[0].state,
            "no_destination"
        );
        assert!(unbound.delivery_destination(&id).is_none());
        assert_eq!(unbound.cancellation_offer_target(&id, "g"), None);
    }

    #[test]
    fn notice_receipt_is_distinct_and_allows_seating_without_claiming_stopped_work() {
        let (mut run, id, binding) = fixture();
        reserve(&mut run, &id);
        bind(&mut run, &id);
        admit(&mut run, &id).unwrap();
        apply(
            &mut run,
            RunTransition::RecordDeliveryReceipt {
                delivery: id.clone(),
                receipt: DeliveryReceiptRecord {
                    event_id: "receipt".into(),
                    occurred_at: 1,
                    source_at: None,
                    stage: DeliveryReceiptStage::TurnStarted,
                    source: DeliveryReceiptSource::AgentHook,
                    after_run_end: false,
                },
                owned_evidence: None,
                hook_evidence: Some(DeliveryHookEvidence {
                    session_id: "native".into(),
                    token_digest: [7; 32],
                }),
            },
        )
        .unwrap();
        assert_eq!(run.cancellation_notice_summaries()[0].state, "turn_started");
        run.apply_seating_plan(&[changes(&binding).remove(0)])
            .unwrap();
        assert_eq!(run.delivery_receipts(&id).len(), 1);
    }

    #[test]
    fn single_cancellation_notice_lookup_matches_sorted_summaries_with_one_projection() {
        let (mut run, _, binding) = fixture();
        for index in 0..31usize {
            let task = TaskId(format!("task-{index}"));
            let notice = DeliveryId(format!("delivery:cancel:{index:02}"));
            apply(
                &mut run,
                RunTransition::IssueTask {
                    by: MemberId("lead".into()),
                    task: Task {
                        id: task.clone(),
                        member: MemberId("worker".into()),
                        summary: "work".into(),
                        touching: vec![],
                        acceptance: vec!["done".into()],
                    },
                },
            )
            .unwrap();
            apply(
                &mut run,
                RunTransition::CancelTask {
                    task: task.clone(),
                    reason: format!("reason-{index}"),
                },
            )
            .unwrap();
            apply(
                &mut run,
                RunTransition::RegisterCancellationNotice {
                    delivery: notice.clone(),
                    task,
                    member: MemberId("worker".into()),
                    destination: Some(binding.clone()),
                },
            )
            .unwrap();
            match index % 4 {
                1 => {
                    reserve(&mut run, &notice);
                    apply(
                        &mut run,
                        RunTransition::DeferDelivery {
                            delivery: notice,
                            generation: Some("g".into()),
                            reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
                        },
                    )
                    .unwrap();
                }
                2 => {
                    reserve(&mut run, &notice);
                    apply(
                        &mut run,
                        RunTransition::DeferDelivery {
                            delivery: notice,
                            generation: Some("g".into()),
                            reason: DeliveryDeferralReason::WorkerUnavailable,
                        },
                    )
                    .unwrap();
                }
                3 => {
                    reserve(&mut run, &notice);
                    bind(&mut run, &notice);
                    admit(&mut run, &notice).unwrap();
                    apply(
                        &mut run,
                        RunTransition::RecordDeliveryReceipt {
                            delivery: notice,
                            receipt: DeliveryReceiptRecord {
                                event_id: format!("receipt-{index}"),
                                occurred_at: 1,
                                source_at: None,
                                stage: DeliveryReceiptStage::TurnStarted,
                                source: DeliveryReceiptSource::AgentHook,
                                after_run_end: false,
                            },
                            owned_evidence: None,
                            hook_evidence: Some(DeliveryHookEvidence {
                                session_id: "native".into(),
                                token_digest: [7; 32],
                            }),
                        },
                    )
                    .unwrap();
                }
                _ => {}
            }
        }

        let (all, all_count) =
            count_cancellation_summary_projections(|| run.cancellation_notice_summaries());
        assert_eq!(all.len(), 32);
        assert_eq!(all_count, 32);

        for expected in &all {
            let task = TaskId(expected.task_id.clone());
            let (found, count) =
                count_cancellation_summary_projections(|| run.cancellation_notice_summary(&task));
            assert_eq!(found.as_ref(), Some(expected));
            assert_eq!(count, 1);
        }

        let (missing, missing_count) = count_cancellation_summary_projections(|| {
            run.cancellation_notice_summary(&TaskId("unknown-task".into()))
        });
        assert!(missing.is_none());
        assert_eq!(missing_count, 0);
    }
}
