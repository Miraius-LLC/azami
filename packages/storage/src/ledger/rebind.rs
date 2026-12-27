//! Same-Member placement changes under the shared Ledger writer.

use super::*;
use crate::MemberPlacement;
use azami_formation::{DeliveryRecoveryProof, PlainClaudeSession};
use sha2::{Digest, Sha256};

async fn set_rebind_window(
    connection: LedgerConnection<'_>,
    team: &str,
    member: &str,
    placement: &str,
    window: &str,
) -> Result<(), LedgerError> {
    const SQL: &str = "UPDATE azami_delivery_seats SET window_id = $1
                       WHERE team_id = $2 AND member_id = $3 AND placement_event_id = $4";
    macro_rules! update {
        ($conn:expr) => {
            sqlx::query(SQL)
                .bind(window)
                .bind(team)
                .bind(member)
                .bind(placement)
                .execute($conn)
                .await
                .map(|result| result.rows_affected())
        };
    }
    let marked = match connection {
        LedgerConnection::Sqlite(conn) => update!(conn),
        LedgerConnection::Postgres(conn) => update!(conn),
    }
    .map_err(|_| LedgerError::Write)?;
    if marked != 1 {
        return Err(LedgerError::SeatBindingChanged);
    }
    Ok(())
}

fn same_window_agent(old: &str, new: &str) -> bool {
    if let Some((old, new)) = PlainClaudeSession::parse(old).zip(PlainClaudeSession::parse(new)) {
        return new.continues(old);
    }

    let agent = |session: &str| {
        serde_json::from_str::<[String; 3]>(session)
            .ok()
            .map(|[_, agent, _]| agent)
    };
    let old = agent(old);
    old.as_ref().is_some_and(|agent| !agent.is_empty()) && old == agent(new)
}

pub struct MemberRebind<'a> {
    pub run: &'a RunId,
    pub member: &'a MemberId,
    pub previous_placement: &'a str,
    pub destination: &'a SeatBinding,
    pub binding_revision: &'a str,
    pub command_id: &'a str,
    pub occurred_at: i64,
}

pub enum RebindAuthority<'a> {
    Coordinator {
        placement: &'a MemberPlacement,
        admission: Option<MemberWriteAdmission<'a>>,
    },
    Owner(&'a str),
    EnrolledCoordinator {
        origin: &'a str,
        digest: &'a [u8; 32],
    },
}

impl RebindAuthority<'_> {
    pub fn requires_same_pane(&self) -> bool {
        matches!(self, Self::Owner(_))
    }

    pub fn relocates_coordinator(&self) -> bool {
        matches!(self, Self::EnrolledCoordinator { .. })
    }

    fn permits(&self, run: &Run, rows: HistoryEvents<'_>, target: &MemberId) -> bool {
        let role = &run.start_facts().definition.coordinator;
        let occupant = run.occupant(role);
        match self {
            Self::Owner(owner) => run.operator_id() == Some(*owner) && occupant == Some(target),
            Self::EnrolledCoordinator { .. } => occupant == Some(target),
            Self::Coordinator { placement, .. } => {
                placement.seat.run == *run.id()
                    && &placement.seat.role == role
                    && occupant == Some(&placement.seat.member)
                    && &placement.seat.member != target
                    && member_entry::placement_event_id_in(rows, &placement.seat.member)
                        == Some(placement.event_id.as_str())
            }
        }
    }

    fn confirm_live(&self) -> Result<(), LedgerError> {
        match self {
            Self::Coordinator {
                admission: Some(admission),
                ..
            } => (admission.confirm_live)(),
            Self::Coordinator {
                admission: None, ..
            } => Err(LedgerError::RunActorRequired),
            Self::Owner(_) | Self::EnrolledCoordinator { .. } => Ok(()),
        }
    }
}

pub struct RebindOutcome {
    pub projection: Run,
    pub continued: Vec<(TaskId, DeliveryId)>,
}

#[derive(Default)]
pub struct ObservedWindowRebind {
    pub moved: Vec<RebindOutcome>,
    pub notices: Vec<azami_formation::message::MessageEndpoint>,
}

pub enum ObservedRebindSource<'a> {
    Native {
        verified: bool,
        current_windows: Option<&'a HashSet<String>>,
    },
    Owned {
        ended_session: &'a str,
        delivery: RebindDelivery,
    },
}

impl Storage {
    /// Restore a verified conversation's placement or carry it to a replacement
    /// conversation in the same verified window.
    ///
    /// The observation guard is acquired after the writer and keeps the verified
    /// generation and revision current until the Ledger decides the transaction.
    ///
    /// # Errors
    /// Returns a rejected Worker credential or a Ledger error.
    pub async fn rebind_observed_window<G: Send + 'static, F: Future<Output = Option<G>> + Send>(
        &self,
        destination: &SeatBinding,
        (window, revision, source): (Option<&str>, &str, ObservedRebindSource<'_>),
        (origin, credential): (&str, &[u8; 32]),
        confirm: impl FnOnce(bool) -> F + Send,
    ) -> Result<ObservedWindowRebind, LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let current_windows = match source {
            ObservedRebindSource::Native {
                current_windows, ..
            } => current_windows,
            ObservedRebindSource::Owned { .. } => None,
        };
        let replacement_window = current_windows.and(window);
        // Plain Claude includes its process in the binding. A hosted conversation
        // keeps the full qualified session ID when it changes panes.
        let claude = matches!(source, ObservedRebindSource::Native { verified: true, .. })
            .then(|| PlainClaudeSession::parse(&destination.session_id))
            .flatten();
        let suffix = claude.map(|session| format!(":{}", session.conversation));
        let restores_window = |seat: &enrolled_seats::CurrentSeat| {
            current_windows.is_some_and(|windows| {
                seat.window_id.as_ref().is_some_and(|old| {
                    replacement_window.is_some_and(|new| new != old) && !windows.contains(old)
                })
            }) && (seat.session_id == destination.session_id
                || claude
                    .zip(PlainClaudeSession::parse(&seat.session_id))
                    .is_some_and(|(new, old)| new.conversation == old.conversation))
        };
        let seats = enrolled_seats::seats_before_window_change(
            &mut read.0,
            destination,
            replacement_window,
            suffix.as_deref(),
        )
        .await;
        if !read.finish(seats).await?.iter().any(|seat| {
            (seat.pane_id == destination.pane_id && seat.session_id != destination.session_id)
                || restores_window(seat)
        }) {
            return Ok(ObservedWindowRebind::default());
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let mut guard = None;
        let result = async {
            crate::workers::require_worker(&mut tx, &destination.node_id, origin, credential)
                .await?;
            let seats = enrolled_seats::seats_before_window_change(
                &mut tx.0,
                destination,
                replacement_window,
                suffix.as_deref(),
            )
            .await?;
            let now = database_time_ms(&mut tx).await?;
            let mut outcome = ObservedWindowRebind::default();
            let mut restored_window = false;
            for seat in seats {
                let resumed = restores_window(&seat);
                let same_pane = seat.pane_id == destination.pane_id;
                if same_pane && seat.session_id == destination.session_id {
                    if let Some(window) = replacement_window.filter(|_| resumed) {
                        // The existing placement and its delivery evidence still apply.
                        set_rebind_window(
                            tx.connection(),
                            &seat.team_id,
                            &seat.member_id,
                            &seat.placement_event_id,
                            window,
                        )
                        .await?;
                        outcome.notices.extend(
                            messages::direct::record_restored_window_notices(
                                &mut tx,
                                &RunId(seat.team_id),
                                &MemberId(seat.member_id),
                                window,
                            )
                            .await?,
                        );
                        restored_window = true;
                    }
                    continue;
                }
                if !same_pane && !resumed {
                    continue;
                }
                let (matches_launch, delivery) = match source {
                    ObservedRebindSource::Native { verified, .. } => (
                        verified && same_window_agent(&seat.session_id, &destination.session_id),
                        RebindDelivery::Native,
                    ),
                    ObservedRebindSource::Owned {
                        ended_session,
                        delivery,
                    } => {
                        if seat.session_id != ended_session || window != seat.window_id.as_deref() {
                            continue;
                        }
                        (true, delivery)
                    }
                };
                let team = RunId(seat.team_id.clone());
                let member = MemberId(seat.member_id.clone());
                let rows = read_run_events_through(tx.connection(), &team, i64::MAX).await?;
                let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
                let mut run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
                if run.is_ended()
                    || run.seat_binding(&member) != Some(&seat.binding())
                    || member_entry::placement_event_id(&rows, &member)
                        != Some(&seat.placement_event_id)
                {
                    continue;
                }
                if (!resumed && (!matches_launch || window != seat.window_id.as_deref()))
                    || window.is_none()
                    || !run.rebind_target_is_vacant(&member, destination)
                {
                    for task in &run.delivery_recovery_summaries() {
                        let id = TaskId(task.task_id.clone());
                        if task.state != "recovered"
                            && run.task(&id).is_some_and(|state| {
                                !state.is_closed() && state.task().member == member
                            })
                            && let Some(sender) = messages::direct::register_task_failure(
                                &mut tx,
                                &run,
                                &DeliveryId(task.current_delivery_id.clone()),
                                true,
                            )
                            .await?
                        {
                            outcome.notices.push(sender);
                        }
                    }
                    continue;
                }
                let command = format!(
                    "window-rebind-{}",
                    hex::encode(Sha256::digest(seat.placement_event_id.as_bytes()))
                );
                let request = MemberRebind {
                    run: &team,
                    member: &member,
                    previous_placement: &seat.placement_event_id,
                    destination,
                    binding_revision: revision,
                    command_id: &command,
                    occurred_at: now,
                };
                let entry = worker_rebind_event(&request, &run, &rows);
                let has_work = !run.open_tasks_for(&member).is_empty()
                    || messages::direct::has_waiting_message(&mut tx, &team, &member, now).await?;
                let continued = append_rebind(
                    &mut tx,
                    &request,
                    entry,
                    &SeatingActor::EnrolledWorker {
                        node_id: destination.node_id.clone(),
                    },
                    &mut run,
                    &rows,
                    (delivery, true, window),
                )
                .await?;
                restored_window |= resumed;
                messages::direct::record_moved_message_notices(
                    &mut tx,
                    &team,
                    Some(&member),
                    window,
                )
                .await?;
                if has_work {
                    message_notices::register_continuation(
                        &mut tx,
                        &format!("notice-{command}"),
                        &run,
                        (&member, true),
                        now,
                    )
                    .await?;
                }
                outcome.moved.push(RebindOutcome {
                    projection: run,
                    continued,
                });
            }
            guard = confirm(restored_window).await;
            if guard.is_none() {
                return Err(LedgerError::TargetSessionIneligible);
            }
            Ok(outcome)
        }
        .await;
        if let Some(guard) = guard {
            let commit = result.is_ok();
            let completion = finish_observed(guard, tx.0.complete(commit))
                .await
                .unwrap_or(Err(LedgerError::Write));
            prepared_completion(result.map(|outcome| (outcome, false)), completion).0
        } else {
            tx.finish(result).await
        }
    }

    /// Read the target's exact placement for the active coordinator.
    /// # Errors
    /// Returns an authorization, scope or ledger failure.
    pub async fn read_rebind_placement(
        &self,
        team: &RunId,
        authority: &RebindAuthority<'_>,
        target: &MemberId,
    ) -> Result<(Run, String), LedgerError> {
        self.with_run_history(team, |run, rows| {
            if run.is_ended() || !authority.permits(run, rows, target) {
                return Err(LedgerError::RunActorRequired);
            }
            if run.seat_binding(target).is_none() {
                return Err(LedgerError::TargetSessionIneligible);
            }
            let event_id = member_entry::placement_event_id_in(rows, target)
                .ok_or(LedgerError::InvalidEvent)?;
            Ok((run.clone(), event_id.to_owned()))
        })
        .await?
        .ok_or(LedgerError::RunActorRequired)?
    }

    /// Read the committed move for the same authenticated window and Member.
    pub async fn recorded_coordinator_move(
        &self,
        team: &RunId,
        member: &MemberId,
        credential: (&str, &[u8; 32]),
        destination: &SeatBinding,
        command: &str,
    ) -> Result<RebindOutcome, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            crate::workers::require_worker_on_connection(
                tx.connection(),
                &destination.node_id,
                credential.0,
                credential.1,
            )
            .await?;
            let range = recorded_range(tx.connection(), command)
                .await?
                .filter(|range| range.run_id == team.0)
                .ok_or(LedgerError::CommitUnknown)?;
            let rows = read_run_events_through(tx.connection(), team, range.last_sequence).await?;
            let actor = SeatingActor::EnrolledWorker {
                node_id: destination.node_id.clone(),
            };
            let outcome = recorded_rebind(&rows, &range, &actor, member, None)?;
            let binding = outcome.projection.seat_binding(member);
            if !binding.is_some_and(|saved| {
                saved.node_id == destination.node_id
                    && saved.pane_id == destination.pane_id
                    && saved.session_id == destination.session_id
            }) {
                return Err(LedgerError::RunActorRequired);
            }
            Ok(outcome)
        }
        .await;
        tx.finish(result).await
    }

    /// Look up a committed owner recovery without using the current placement.
    /// # Errors
    /// Rejects foreign Teams and Command IDs that did not record this recovery.
    pub async fn recorded_owner_rebind(
        &self,
        team: &RunId,
        member: &MemberId,
        owner: &str,
        command_id: &str,
    ) -> Result<RebindOutcome, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let rows = read_run_events_through(tx.connection(), team, i64::MAX).await?;
            let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
            if rows.is_empty() {
                return Err(LedgerError::RunActorRequired);
            }
            let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
            if run.operator_id() != Some(owner) {
                return Err(LedgerError::RunActorRequired);
            }
            if !rows
                .iter()
                .any(|row| row.entry.command_id.as_deref() == Some(command_id))
            {
                return Err(LedgerError::CommitUnknown);
            }
            let range = recorded_range(tx.connection(), command_id)
                .await?
                .filter(|range| range.run_id == team.0)
                .ok_or(LedgerError::CommitUnknown)?;
            recorded_rebind(
                &rows,
                &range,
                &SeatingActor::Operator {
                    operator_id: owner.into(),
                },
                member,
                None,
            )
        }
        .await;
        tx.finish(result).await
    }

    /// Replace the confirmed placement while retaining the Member's work.
    /// # Errors
    /// Rejects changed placements, ineligible observations, and conflicting commands.
    pub async fn rebind_member<G: Send + 'static>(
        &self,
        request: MemberRebind<'_>,
        authority: RebindAuthority<'_>,
        confirm: impl AsyncFnOnce(SeatBinding) -> Result<(G, Result<(), LedgerError>), LedgerError>,
    ) -> Result<RebindOutcome, LedgerError> {
        self.rebind_member_with_delivery(
            request,
            authority,
            RebindDelivery::Native,
            async |binding, _| {
                let (guard, checked) = confirm(binding).await?;
                Ok((guard, checked.map(|()| None)))
            },
        )
        .await
    }

    /// Apply the observed move and record its Command ID.
    /// # Errors
    /// Rejects changed placements and ineligible observations.
    pub async fn rebind_member_with_delivery<G: Send + 'static>(
        &self,
        request: MemberRebind<'_>,
        authority: RebindAuthority<'_>,
        delivery: RebindDelivery,
        confirm: impl AsyncFnOnce(
            SeatBinding,
            bool,
        )
            -> Result<(G, Result<Option<String>, LedgerError>), LedgerError>,
    ) -> Result<RebindOutcome, LedgerError> {
        if request.command_id.trim().is_empty() {
            return Err(LedgerError::InvalidCommand);
        }
        let (actor, coordinator_placement) = match &authority {
            RebindAuthority::Coordinator {
                placement,
                admission: Some(admission),
            } => (
                SeatingActor::Member {
                    member: placement.seat.member.clone(),
                    role: placement.seat.role.clone(),
                    session_id: admission.query.binding.session_id.clone(),
                },
                placement.event_id.clone(),
            ),
            RebindAuthority::Coordinator {
                admission: None, ..
            } => return Err(LedgerError::RunActorRequired),
            RebindAuthority::EnrolledCoordinator { .. } => (
                SeatingActor::EnrolledWorker {
                    node_id: request.destination.node_id.clone(),
                },
                request.previous_placement.into(),
            ),
            RebindAuthority::Owner(owner) => (
                SeatingActor::Operator {
                    operator_id: (*owner).into(),
                },
                request.previous_placement.into(),
            ),
        };
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            if let RebindAuthority::EnrolledCoordinator { origin, digest } = &authority {
                crate::workers::require_worker(
                    &mut tx,
                    &request.destination.node_id,
                    origin,
                    digest,
                )
                .await?;
            }
            if let RebindAuthority::Coordinator {
                admission: Some(admission),
                ..
            } = &authority
            {
                admit_member_write_in_transaction(&mut tx, admission).await?;
            }
            let rows = read_run_events_through(tx.connection(), request.run, i64::MAX).await?;
            if rows.is_empty() {
                return Err(LedgerError::RunActorRequired);
            }
            let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
            let mut run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
            if run.is_ended()
                || !authority.permits(&run, HistoryEvents::from_slice(&rows), request.member)
            {
                return Err(LedgerError::RunActorRequired);
            }
            if delivery != RebindDelivery::Native
                && !authority.relocates_coordinator()
                && run.member_role(request.member)
                    == Some(&run.start_facts().definition.coordinator)
            {
                return Err(LedgerError::TargetSessionIneligible);
            }
            let transition = RunTransition::MemberRebound {
                member: request.member.clone(),
                previous_placement: request.previous_placement.into(),
                coordinator_placement,
                destination: request.destination.clone(),
                binding_revision: request.binding_revision.into(),
                administrator_recovery: authority.relocates_coordinator(),
            };
            if let Some(range) = recorded_range(tx.connection(), request.command_id).await? {
                if range.run_id != request.run.0 {
                    return Err(LedgerError::CommandConflict);
                }
                let expected = (!matches!(authority, RebindAuthority::Coordinator { .. }))
                    .then_some(&transition);
                let outcome = recorded_rebind(&rows, &range, &actor, request.member, expected)?;
                if outcome.projection.seat_binding(request.member) != Some(request.destination) {
                    return Err(LedgerError::CommandConflict);
                }
                authority.confirm_live()?;
                return Ok((Ok((outcome, true)), None));
            }

            if member_entry::placement_event_id(&rows, request.member)
                != Some(request.previous_placement)
            {
                return Err(LedgerError::SeatBindingChanged);
            }
            let old = run
                .seat_binding(request.member)
                .cloned()
                .ok_or(LedgerError::SeatBindingChanged)?;
            if (authority.requires_same_pane() && old.pane_id != request.destination.pane_id)
                || (!authority.relocates_coordinator()
                    && old.node_id != request.destination.node_id)
                || !crate::workers::active_enrolled_node(
                    tx.connection(),
                    match authority {
                        RebindAuthority::EnrolledCoordinator { origin, .. } => Some(origin),
                        _ => None,
                    },
                    &request.destination.node_id,
                )
                .await?
            {
                return Err(LedgerError::TargetSessionIneligible);
            }
            let source_revoked =
                if let RebindAuthority::EnrolledCoordinator { origin, .. } = &authority {
                    crate::workers::explicitly_revoked_node(tx.connection(), origin, &old.node_id)
                        .await?
                } else {
                    false
                };
            let placement = format!("member-rebind:{}", request.command_id);
            let entry = NewLedgerEvent {
                event_id: placement.clone(),
                occurred_at: request.occurred_at,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(request.destination.node_id.clone()),
                command_id: Some(request.command_id.into()),
                causation_id: Some(request.previous_placement.into()),
                event: RunEvent {
                    run: request.run.clone(),
                    transition,
                },
            };
            let continued = append_rebind(
                &mut tx,
                &request,
                entry,
                &actor,
                &mut run,
                &rows,
                (
                    delivery,
                    matches!(
                        authority,
                        RebindAuthority::Owner(_) | RebindAuthority::EnrolledCoordinator { .. }
                    ) && old.node_id == request.destination.node_id,
                    None,
                ),
            )
            .await?;
            let (guard, checked) = confirm(old, source_revoked).await?;
            let finalize = async {
                let window = checked?;
                authority.confirm_live()?;
                if let Some(window) = &window {
                    messages::direct::record_seating_window(
                        &mut tx,
                        request.run,
                        request.member,
                        &placement,
                        window,
                    )
                    .await?;
                }
                messages::direct::record_moved_message_notices(
                    &mut tx,
                    request.run,
                    Some(request.member),
                    window
                        .as_deref()
                        .or(request.destination.window_id.as_deref()),
                )
                .await?;
                Ok(())
            }
            .await;
            if let Err(error) = finalize {
                return Ok((Err(error), Some(guard)));
            }
            Ok((
                Ok((
                    RebindOutcome {
                        projection: run,
                        continued,
                    },
                    false,
                )),
                Some(guard),
            ))
        }
        .await;
        let (outcome, guard) = result.unwrap_or_else(|error| (Err(error), None));
        let commit = outcome.is_ok();
        // Once the last observation has been confirmed, cancellation of the
        // request cannot release it ahead of the database's final decision.
        let completion = if let Some(guard) = guard {
            finish_observed(guard, tx.0.complete(commit))
                .await
                .unwrap_or(Err(LedgerError::Write))
        } else {
            tx.0.complete(commit).await
        };
        let (result, status) = prepared_completion(outcome, completion);
        if let RebindAuthority::Coordinator {
            admission: Some(admission),
            ..
        } = authority
        {
            (admission.record_outcome)(status);
        }
        result
    }
}

/// Delivery continuation supported by the verified rebind destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RebindDelivery {
    Native,
    OwnedManual,
    OwnedTask,
}

pub(super) async fn append_rebind(
    tx: &mut LedgerWriteTx,
    request: &MemberRebind<'_>,
    entry: NewLedgerEvent,
    actor: &SeatingActor,
    run: &mut Run,
    rows: &[LedgerEvent],
    (delivery, handoff_notices, observed_window): (RebindDelivery, bool, Option<&str>),
) -> Result<Vec<(TaskId, DeliveryId)>, LedgerError> {
    let old = run
        .seat_binding(request.member)
        .cloned()
        .ok_or(LedgerError::SeatBindingChanged)?;
    let allow_before_admission = (delivery == RebindDelivery::Native
        || (delivery == RebindDelivery::OwnedTask && observed_window.is_some()))
        && ledger_event_is_active(
            tx.connection(),
            GatedEventKind::DeliveryReboundRegistered.name(),
            UNADMITTED_REBIND_VERSION,
        )
        .await?;
    let heads: Vec<_> = if delivery == RebindDelivery::OwnedManual {
        Vec::new()
    } else {
        run.rebind_delivery_heads(request.member)
            .into_iter()
            .filter_map(|id| match run.delivery_recovery_proof(&id) {
                Some(DeliveryRecoveryProof::BeforeAdmission) if allow_before_admission => {
                    Some((id, true))
                }
                Some(DeliveryRecoveryProof::ConfirmedNonSubmission)
                    if has_exact_non_submission(rows, &id, &old.node_id) =>
                {
                    Some((id, false))
                }
                _ => None,
            })
            .collect()
    };
    let notices = if handoff_notices && delivery == RebindDelivery::Native {
        message_notices::rebind_candidates(tx, run, request.member, &old).await?
    } else {
        Vec::new()
    };
    run.apply(&entry.event)
        .map_err(|_| LedgerError::TargetSessionIneligible)?;
    let worker_actor = matches!(actor, SeatingActor::EnrolledWorker { .. })
        .then_some("enrolled_worker_continuation");
    let version = event_envelope_version(&entry.event.transition, worker_actor);
    require_active(tx, GatedEventKind::MemberRebound.name(), version).await?;
    let mut sequences = vec![append(tx.connection(), &entry, Some(actor), None, None).await?];
    if let Some(window) = observed_window {
        set_rebind_window(
            tx.connection(),
            &request.run.0,
            &request.member.0,
            &entry.event_id,
            window,
        )
        .await?;
    }
    if run.occupant(&run.start_facts().definition.coordinator) == Some(request.member) {
        messages::direct::retarget_coordinator_deliveries(tx, run).await?;
    }
    if !heads.is_empty() {
        require_active(
            tx,
            GatedEventKind::DeliveryReboundRegistered.name(),
            SCHEMA_VERSION,
        )
        .await?;
    }
    let mut continued = Vec::new();
    for (predecessor, before_admission) in heads {
        let id = format!(
            "delivery:rebind-{}",
            hex::encode(Sha256::digest(predecessor.0.as_bytes()))
        );
        if before_admission
            && let Some(generation) = run.rebind_predecessor_without_deferral(&predecessor)
        {
            let deferred = NewLedgerEvent {
                event_id: format!("rebind-deferred:{id}"),
                occurred_at: request.occurred_at,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(old.node_id.clone()),
                command_id: Some(request.command_id.into()),
                causation_id: Some(predecessor.0.clone()),
                event: RunEvent {
                    run: request.run.clone(),
                    transition: RunTransition::DeferDelivery {
                        delivery: predecessor.clone(),
                        generation,
                        reason: DeliveryDeferralReason::BindingChanged,
                    },
                },
            };
            require_active(tx, GatedEventKind::DeliveryDeferred.name(), SCHEMA_VERSION).await?;
            run.apply(&deferred.event)
                .map_err(LedgerError::DeliveryTransition)?;
            sequences.push(append(tx.connection(), &deferred, None, None, None).await?);
        }
        let task = run
            .delivery_binding(&predecessor)
            .ok_or(LedgerError::InvalidEvent)?
            .0
            .clone();
        let successor = NewLedgerEvent {
            event_id: id.clone(),
            occurred_at: request.occurred_at,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(old.node_id.clone()),
            command_id: Some(request.command_id.into()),
            causation_id: Some(entry.event_id.clone()),
            event: RunEvent {
                run: request.run.clone(),
                transition: RunTransition::RegisterReboundDelivery {
                    delivery: DeliveryId(id.clone()),
                    predecessor,
                    destination: request.destination.clone(),
                    before_admission,
                },
            },
        };
        run.apply(&successor.event)
            .map_err(LedgerError::DeliveryTransition)?;
        sequences.push(append(tx.connection(), &successor, None, None, None).await?);
        continued.push((task, DeliveryId(id)));
    }
    let cross_pane = old.pane_id != request.destination.pane_id;
    if !notices.is_empty() {
        require_active(
            tx,
            GatedEventKind::MessageNoticeRebound.name(),
            if cross_pane {
                CROSS_PANE_NOTICE_VERSION
            } else {
                SCHEMA_VERSION
            },
        )
        .await?;
    }
    for (notice_command, predecessor) in notices {
        let delivery = DeliveryId(format!(
            "message-notice-rebound:{}",
            hex::encode(Sha256::digest(predecessor.0.as_bytes())),
        ));
        let successor = NewLedgerEvent {
            event_id: delivery.0.clone(),
            occurred_at: request.occurred_at,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(old.node_id.clone()),
            command_id: Some(request.command_id.into()),
            causation_id: Some(entry.event_id.clone()),
            event: RunEvent {
                run: request.run.clone(),
                transition: RunTransition::RebindMessageNotice {
                    delivery: delivery.clone(),
                    predecessor: predecessor.clone(),
                    source_pane: cross_pane.then(|| old.pane_id.clone()),
                    destination: request.destination.clone(),
                },
            },
        };
        run.apply(&successor.event)
            .map_err(LedgerError::DeliveryTransition)?;
        sequences.push(append(tx.connection(), &successor, None, None, None).await?);
        message_notices::advance_rebound_notice(tx, &notice_command, &predecessor, &delivery)
            .await?;
    }
    record_command_range(tx.connection(), request.command_id, request.run, &sequences).await?;
    Ok(continued)
}

pub(super) fn worker_rebind_event(
    request: &MemberRebind<'_>,
    run: &Run,
    rows: &[LedgerEvent],
) -> NewLedgerEvent {
    let coordinator = &run.start_facts().definition.coordinator;
    NewLedgerEvent {
        event_id: format!("member-rebind:{}", request.command_id),
        occurred_at: request.occurred_at,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(request.destination.node_id.clone()),
        command_id: Some(request.command_id.into()),
        causation_id: Some(request.previous_placement.into()),
        event: RunEvent {
            run: request.run.clone(),
            transition: RunTransition::MemberRebound {
                member: request.member.clone(),
                previous_placement: request.previous_placement.into(),
                coordinator_placement: run
                    .occupant(coordinator)
                    .and_then(|member| member_entry::placement_event_id(rows, member))
                    .unwrap_or_default()
                    .into(),
                destination: request.destination.clone(),
                binding_revision: request.binding_revision.into(),
                administrator_recovery: false,
            },
        },
    }
}

fn recorded_rebind(
    rows: &[LedgerEvent],
    range: &CommandRange,
    actor: &SeatingActor,
    member: &MemberId,
    expected: Option<&RunTransition>,
) -> Result<RebindOutcome, LedgerError> {
    let index = rows
        .iter()
        .position(|row| row.sequence == range.first_sequence)
        .ok_or(LedgerError::InvalidEvent)?;
    let row = &rows[index];
    if !matches!(&row.entry.event.transition, RunTransition::MemberRebound { member: recorded, .. } if recorded == member)
        || expected.is_some_and(|expected| &row.entry.event.transition != expected)
        || !same_seating_actor(row.seating_actor.as_ref(), Some(actor))
    {
        return Err(LedgerError::CommandConflict);
    }
    rebind_outcome(rows, index, range.last_sequence)
}

pub(super) fn finish_observed<G: Send + 'static>(
    guard: G,
    complete: impl Future<Output = Result<(), LedgerError>> + Send + 'static,
) -> tokio::task::JoinHandle<Result<(), LedgerError>> {
    tokio::spawn(async move {
        let result = complete.await;
        drop(guard);
        result
    })
}

pub(super) fn rebind_outcome(
    rows: &[LedgerEvent],
    first: usize,
    last: i64,
) -> Result<RebindOutcome, LedgerError> {
    let events: Vec<_> = rows
        .iter()
        .take_while(|row| row.sequence <= last)
        .map(|row| row.entry.event.clone())
        .collect();
    let projection = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
    let mut continued = Vec::new();
    for event in &events[first + 1..] {
        match &event.transition {
            RunTransition::RegisterReboundDelivery { delivery, .. } => {
                let (task, _) = projection
                    .delivery_binding(delivery)
                    .ok_or(LedgerError::InvalidEvent)?;
                continued.push((task.clone(), delivery.clone()));
            }
            RunTransition::RebindMessageNotice { .. } => {}
            _ => return Err(LedgerError::InvalidEvent),
        }
    }
    Ok(RebindOutcome {
        projection,
        continued,
    })
}

fn has_exact_non_submission(rows: &[LedgerEvent], head: &DeliveryId, node: &str) -> bool {
    rows.iter().any(|row| matches!(
        &row.entry.event.transition,
        RunTransition::ConfirmDeliveryNoInput { delivery, generation, admission_event_id: Some(id), .. }
            if delivery == head
                && exact_delivery_admission(
                    HistoryEvents::from_slice(rows),
                    head,
                    node,
                    generation,
                    id,
                )
    ))
}
