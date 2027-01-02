//! Same-Member placement changes under the shared Ledger writer.

use super::*;
use crate::MemberPlacement;
use azami_formation::DeliveryRecoveryProof;
use sha2::{Digest, Sha256};

pub(super) async fn set_rebind_window(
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

pub struct MemberRebind<'a> {
    pub run: &'a RunId,
    pub member: &'a MemberId,
    pub previous_placement: &'a str,
    pub destination: &'a SeatBinding,
    pub binding_revision: &'a str,
    pub command_id: &'a str,
    pub occurred_at: i64,
}

impl MemberRebind<'_> {
    fn transition(
        &self,
        coordinator_placement: String,
        administrator_recovery: bool,
    ) -> RunTransition {
        RunTransition::MemberRebound {
            member: self.member.clone(),
            previous_placement: self.previous_placement.into(),
            coordinator_placement,
            destination: self.destination.clone(),
            binding_revision: self.binding_revision.into(),
            administrator_recovery,
        }
    }

    fn event(&self, transition: RunTransition) -> NewLedgerEvent {
        NewLedgerEvent {
            event_id: format!("member-rebind:{}", self.command_id),
            occurred_at: self.occurred_at,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(self.destination.node_id.clone()),
            command_id: Some(self.command_id.into()),
            causation_id: Some(self.previous_placement.into()),
            event: RunEvent {
                run: self.run.clone(),
                transition,
            },
        }
    }
}

pub(super) fn current_rebind_source<'a>(
    run: &'a Run,
    rows: HistoryEvents<'_>,
    member: &MemberId,
    previous: &str,
) -> Result<&'a SeatBinding, LedgerError> {
    run.seat_binding(member)
        .filter(|_| member_entry::placement_event_id_in(rows, member) == Some(previous))
        .ok_or(LedgerError::SeatBindingChanged)
}

async fn record_blocked_rebind_notices(
    tx: &mut LedgerWriteTx,
    run: &Run,
    member: &MemberId,
    outcome: &mut ObservedWindowRebind,
) -> Result<(), LedgerError> {
    for task in run.delivery_recovery_summaries() {
        if task.state != "recovered"
            && run
                .task(&TaskId(task.task_id))
                .is_some_and(|state| !state.is_closed() && &state.task().member == member)
            && let Some(sender) = messages::direct::register_task_failure(
                tx,
                run,
                &DeliveryId(task.current_delivery_id.clone()),
                true,
            )
            .await?
        {
            outcome.notices.push(sender);
        }
    }
    Ok(())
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
    /// False when the seat was already at the destination.
    pub moved: bool,
}

#[derive(Default)]
pub struct ObservedWindowRebind {
    pub retired_placements: HashSet<String>,
    pub notices: Vec<azami_formation::message::MessageEndpoint>,
}

impl ObservedWindowRebind {
    pub fn extend(&mut self, other: Self) {
        self.retired_placements.extend(other.retired_placements);
        self.notices.extend(other.notices);
    }
}

/// A conversation that verifiably ended in an observed window.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplacedSeat {
    pub binding: SeatBinding,
    /// Its process ended too, rather than continuing with another conversation.
    pub launch_ended: bool,
}

#[derive(Clone, Copy)]
pub enum ObservedRebindSource<'a> {
    /// The destination's conversation ended here and continues in its new window.
    Ended(&'a SeatBinding),
    Native {
        /// Whether one launch continues a seat's conversation. The last argument
        /// says that the seat belongs to the coordinator.
        continues: Option<fn(&str, &str, bool) -> bool>,
        /// Where the destination's conversation verifiably ended before. Its own
        /// seat there comes before any seat that waits in the new window.
        moved: Option<&'a SeatBinding>,
        /// The conversations that verifiably ended in the destination's window.
        replaced: &'a [ReplacedSeat],
        current_windows: Option<&'a HashSet<String>>,
        checked_snapshot: bool,
    },
    Owned {
        ended_session: &'a str,
        delivery: RebindDelivery,
    },
}

/// The seats that an observed window can move, and the evidence that selects them.
struct ObservedSeats<'a> {
    source: ObservedRebindSource<'a>,
    /// The ended conversation in the same window whose seat waits.
    replaced: Option<&'a ReplacedSeat>,
    /// Several ended conversations hold seats, so none of them is the successor's.
    ambiguous: bool,
    seats: Vec<enrolled_seats::CurrentSeat>,
}

/// Whether a seat still waits in the window where its conversation ended.
fn waits_in(old: &SeatBinding, seat: &enrolled_seats::CurrentSeat) -> bool {
    old.window_id.as_deref() == Some(seat.window_id.as_deref().unwrap_or(&seat.pane_id))
}

async fn observed_seats<'a>(
    tx: &mut LedgerTransaction,
    destination: &SeatBinding,
    source: ObservedRebindSource<'a>,
    replacement_window: Option<&str>,
) -> Result<ObservedSeats<'a>, LedgerError> {
    let ended = match source {
        ObservedRebindSource::Ended(old) => Some(old),
        ObservedRebindSource::Native { moved, .. } => moved,
        ObservedRebindSource::Owned { .. } => None,
    };
    if let Some(old) = ended {
        let seats = enrolled_seats::current_seats_at(tx, old).await?;
        if matches!(source, ObservedRebindSource::Ended(_))
            || seats.iter().any(|seat| waits_in(old, seat))
        {
            return Ok(ObservedSeats {
                source: ObservedRebindSource::Ended(old),
                replaced: None,
                ambiguous: false,
                seats,
            });
        }
    }
    let mut waiting = Vec::new();
    if let ObservedRebindSource::Native { replaced, .. } = source {
        for old in replaced {
            let held = enrolled_seats::current_seats_at(tx, &old.binding).await?;
            if !held.is_empty() {
                waiting.push((old, held));
            }
        }
    }
    let replaced = waiting.last().map(|(old, _)| *old);
    let ambiguous = waiting.len() > 1;
    let mut seats = enrolled_seats::seats_before_window_change(
        tx,
        destination,
        replacement_window,
        replaced.map(|old| &old.binding),
    )
    .await?;
    // Seats at another address of the window wait too, and their Teams are told.
    for seat in waiting.into_iter().flat_map(|(_, held)| held) {
        if !seats
            .iter()
            .any(|known| known.team_id == seat.team_id && known.member_id == seat.member_id)
        {
            seats.push(seat);
        }
    }
    Ok(ObservedSeats {
        source,
        replaced,
        ambiguous,
        seats,
    })
}

impl Storage {
    /// Restore the window marker of a verified conversation or carry a placement
    /// to a replacement conversation in the same verified window.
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
        let current_windows = match source {
            ObservedRebindSource::Native {
                current_windows, ..
            } => current_windows,
            ObservedRebindSource::Owned { .. } | ObservedRebindSource::Ended(_) => None,
        };
        let replacement_window = current_windows.and(window);
        let restores_window = |seat: &enrolled_seats::CurrentSeat| {
            current_windows.is_some_and(|windows| {
                seat.window_id.as_ref().is_some_and(|old| {
                    replacement_window.is_some_and(|new| new != old) && !windows.contains(old)
                })
            })
        };
        if !matches!(
            source,
            ObservedRebindSource::Ended(_)
                | ObservedRebindSource::Native {
                    checked_snapshot: true,
                    ..
                }
        ) {
            let mut read = self.begin_ledger_read().await?;
            let observed =
                observed_seats(&mut read.0, destination, source, replacement_window).await;
            let observed = read.finish(observed).await?;
            if !matches!(observed.source, ObservedRebindSource::Ended(_))
                && !observed
                    .seats
                    .iter()
                    .any(|seat| seat.session_id != destination.session_id || restores_window(seat))
            {
                return Ok(ObservedWindowRebind::default());
            }
        }
        // The window marker of an unchanged conversation needs no Team history.
        let may_move =
            |source: &ObservedRebindSource<'_>, seat: &enrolled_seats::CurrentSeat| match *source {
                // An ordinary terminal can use its exact window identity as the pane ID.
                ObservedRebindSource::Ended(old) => waits_in(old, seat),
                ObservedRebindSource::Native { .. } => seat.session_id != destination.session_id,
                ObservedRebindSource::Owned { ended_session, .. } => {
                    seat.session_id == ended_session && window == seat.window_id.as_deref()
                }
            };
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let select = async |tx: &mut LedgerWriteTx| {
            crate::workers::require_worker(tx, &destination.node_id, origin, credential).await?;
            observed_seats(&mut tx.0, destination, source, replacement_window).await
        };
        let mut observed = select(&mut tx).await;
        let unread: Vec<_> = observed
            .iter()
            .flat_map(|observed| {
                let movable =
                    |seat: &&enrolled_seats::CurrentSeat| may_move(&observed.source, seat);
                observed.seats.iter().filter(movable)
            })
            .map(|seat| RunId(seat.team_id.clone()))
            .filter(|team| self.must_replay(team))
            .collect();
        if !unread.is_empty() {
            tx.finish(Ok(())).await?;
            self.replay_before_writer(&unread).await;
            // The seats can change meanwhile, so the new writer selects them again.
            tx = crate::ledger::ledger_write!(self).await?;
            observed = select(&mut tx).await;
        }
        let mut guard = None;
        let result = async {
            let ObservedSeats {
                source,
                replaced,
                ambiguous,
                seats,
            } = observed?;
            // A Member's seat follows a new agent only if nothing else competes:
            // the window holds no other seat, and the new conversation has none.
            let replaced = match replaced {
                Some(old)
                    if !ambiguous && !enrolled_seats::takeover_has_competing_seat(
                        &mut tx.0,
                        destination,
                        window,
                        &old.binding,
                    )
                    .await? =>
                {
                    Some(old)
                }
                _ => None,
            };
            let now = database_time_ms(&mut tx).await?;
            let mut outcome = ObservedWindowRebind::default();
            let mut moved_teams = HashSet::new();
            let mut restored_window = false;
            for seat in seats {
                if seat.session_id == destination.session_id
                    && !matches!(source, ObservedRebindSource::Ended(_))
                {
                    if let Some(window) = replacement_window.filter(|_| restores_window(&seat)) {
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
                if !may_move(&source, &seat) {
                    continue;
                }
                let team = RunId(seat.team_id.clone());
                let member = MemberId(seat.member_id.clone());
                let old = seat.binding();
                // An unreadable Team keeps its seat here and must not stop the others.
                let history = match tx.0.current_writer_history(&team).await {
                    Ok(history) => history,
                    Err(
                        error @ (LedgerError::InvalidEvent
                        | LedgerError::UnsupportedSchemaVersion(_)),
                    ) => {
                        // The heartbeat repeats this while the seat waits.
                        if tx.0.report_unreadable(&team) {
                            tracing::warn!(team_id = %team.0, reason = error.code(), "Skipping unreadable Team during a window update");
                        }
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                let run = history.projection()?;
                let mut reopened = matches!(source, ObservedRebindSource::Ended(old)
                    if old.window_id.as_deref() == window);
                let mut window_matches = window == seat.window_id.as_deref();
                let (matches_launch, delivery) = match source {
                    ObservedRebindSource::Ended(_) => (true, RebindDelivery::Native),
                    ObservedRebindSource::Native { continues, .. } => {
                        let coordinator = run.occupant(&run.start_facts().definition.coordinator)
                            == Some(&member);
                        let continued = |coordinator| {
                            continues.is_some_and(|verify| {
                                verify(&seat.session_id, &destination.session_id, coordinator)
                            })
                        };
                        let replaced = replaced.filter(|old| {
                            old.binding.pane_id == seat.pane_id && waits_in(&old.binding, &seat)
                        });
                        reopened = replaced.is_some_and(|old| old.launch_ended);
                        let takes_over = !coordinator && replaced.is_some();
                        window_matches |= takes_over;
                        (takes_over || continued(coordinator), RebindDelivery::Native)
                    }
                    ObservedRebindSource::Owned { delivery, .. } => (true, delivery),
                };
                if !matches_launch
                    || window.is_none()
                    || (!matches!(source, ObservedRebindSource::Ended(_)) && !window_matches)
                {
                    // A rejected rebind can still leave a notice for the coordinator.
                    if !run.is_ended()
                        && run.seat_binding(&member) == Some(&old)
                        && member_entry::placement_event_id_in(history.events(), &member)
                            == Some(seat.placement_event_id.as_str())
                    {
                        record_blocked_rebind_notices(&mut tx, run, &member, &mut outcome).await?;
                    }
                    continue;
                }
                if run.is_ended()
                    || current_rebind_source(
                        run,
                        history.events(),
                        &member,
                        &seat.placement_event_id,
                    )
                    .ok()
                        != Some(&old)
                {
                    continue;
                }
                if replaced.is_some() {
                    // A reserved restart seats its own new agent under a new Member.
                    let holds = super::managed_restart::read_holds(
                        &mut tx,
                        &team,
                        super::managed_restart::HoldSubject::Member(&member),
                    )
                    .await?;
                    match super::managed_restart::reject_held_seat(
                        &mut tx,
                        run,
                        history.events(),
                        &member,
                        holds,
                    )
                    .await
                    {
                        Err(LedgerError::ManagedRestartPending) => continue,
                        held => held?,
                    }
                }
                if !run.rebind_target_is_vacant(&member, destination) {
                    record_blocked_rebind_notices(&mut tx, run, &member, &mut outcome).await?;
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
                let entry = worker_rebind_event(&request, run, history.events());
                let has_work = !run.open_tasks_for(&member).is_empty()
                    || messages::direct::has_waiting_message(&mut tx, &team, &member, now).await?;
                let mut run = run.clone();
                append_rebind(
                    &mut tx,
                    &request,
                    (&old, entry),
                    &SeatingActor::EnrolledWorker {
                        node_id: destination.node_id.clone(),
                    },
                    &mut run,
                    history.events(),
                    (delivery, true, window),
                )
                .await?;
                messages::direct::record_moved_message_outcomes(
                    &mut tx,
                    &team,
                    Some(&member),
                    window,
                    false,
                    reopened,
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
                outcome.retired_placements.insert(seat.placement_event_id);
                moved_teams.insert(team);
            }
            // Include older waiting notices and withheld Reports in the committed wake.
            for team in moved_teams {
                outcome.notices.extend(
                    messages::direct::moved_message_senders(&mut tx.0, &team)
                        .await
                        .map_err(|_| LedgerError::Read)?,
                );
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
            let target = run.select_seated_member(&target.0).unwrap_or(target);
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
            let history = tx.0.recorded_history(team, range.last_sequence).await?;
            let actor = SeatingActor::EnrolledWorker {
                node_id: destination.node_id.clone(),
            };
            let recorded = history
                .events()
                .iter()
                .find(|row| row.sequence == range.first_sequence)
                .and_then(|row| match &row.entry.event.transition {
                    RunTransition::MemberRebound { member, .. } => Some(member),
                    _ => None,
                })
                .ok_or(LedgerError::CommandConflict)?;
            let outcome = recorded_rebind(&history, &range, &actor, recorded, None)?;
            if outcome.projection.select_seated_member(&member.0) != Some(recorded) {
                return Err(LedgerError::CommandConflict);
            }
            let binding = outcome.projection.seat_binding(recorded);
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
        let mut tx = self.begin_team_history_read(Some(team), None).await?;
        let result = async {
            let history =
                tx.0.team_history(team)
                    .await?
                    .ok_or(LedgerError::RunActorRequired)?;
            if history.projection()?.operator_id() != Some(owner) {
                return Err(LedgerError::RunActorRequired);
            }
            if !history
                .events()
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
                &history,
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
            let history =
                tx.0.team_history(request.run)
                    .await?
                    .ok_or(LedgerError::RunActorRequired)?;
            let rows = history.events();
            let mut run = history.projection()?.clone();
            if run.is_ended() || !authority.permits(&run, rows, request.member) {
                return Err(LedgerError::RunActorRequired);
            }
            if delivery != RebindDelivery::Native
                && !authority.relocates_coordinator()
                && run.member_role(request.member)
                    == Some(&run.start_facts().definition.coordinator)
            {
                return Err(LedgerError::TargetSessionIneligible);
            }
            let transition =
                request.transition(coordinator_placement, authority.relocates_coordinator());
            if let Some(range) = recorded_range(tx.connection(), request.command_id).await? {
                if range.run_id != request.run.0 {
                    return Err(LedgerError::CommandConflict);
                }
                let expected = (!matches!(authority, RebindAuthority::Coordinator { .. }))
                    .then_some(&transition);
                let outcome = recorded_rebind(&history, &range, &actor, request.member, expected)?;
                if outcome.projection.seat_binding(request.member) != Some(request.destination) {
                    return Err(LedgerError::CommandConflict);
                }
                authority.confirm_live()?;
                return Ok((Ok((outcome, true)), None));
            }

            let old =
                current_rebind_source(&run, rows, request.member, request.previous_placement)?
                    .clone();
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
            // A recorded move cannot repeat the current seat. Only its window marker can be stale.
            if !authority.relocates_coordinator() && &old == request.destination {
                let recorded = enrolled_seats::current_seats_at(&mut tx.0, &old)
                    .await?
                    .into_iter()
                    .find(|seat| {
                        seat.team_id == request.run.0 && seat.member_id == request.member.0
                    })
                    .ok_or(LedgerError::SeatBindingChanged)?;
                let old = SeatBinding {
                    window_id: recorded.window_id.clone(),
                    ..old
                };
                let (guard, checked) = confirm(old, false).await?;
                let finalize = async {
                    let window = checked?.ok_or(LedgerError::TargetSessionIneligible)?;
                    authority.confirm_live()?;
                    let current = recorded.window_id.as_ref() == Some(&window);
                    if !current {
                        // The existing placement and its delivery evidence still apply.
                        set_rebind_window(
                            tx.connection(),
                            &request.run.0,
                            &request.member.0,
                            &recorded.placement_event_id,
                            &window,
                        )
                        .await?;
                        messages::direct::record_restored_window_notices(
                            &mut tx,
                            request.run,
                            request.member,
                            &window,
                        )
                        .await?;
                    }
                    let outcome = RebindOutcome {
                        projection: run,
                        continued: Vec::new(),
                        moved: false,
                    };
                    Ok((outcome, current))
                }
                .await;
                return Ok((finalize, Some(guard)));
            }
            let source_revoked =
                if let RebindAuthority::EnrolledCoordinator { origin, .. } = &authority {
                    crate::workers::explicitly_revoked_node(tx.connection(), origin, &old.node_id)
                        .await?
                } else {
                    false
                };
            let entry = request.event(transition);
            let placement = entry.event_id.clone();
            let continued = append_rebind(
                &mut tx,
                &request,
                (&old, entry),
                &actor,
                &mut run,
                rows,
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
                        moved: true,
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

/// How a seat can continue a Delivery, given whether an administrator relocated it.
pub type ReboundSeatSupport<'a> = &'a (dyn Fn(&SeatBinding, bool) -> RebindDelivery + Sync);

/// Append a move from a placement pinned under this writer transaction.
pub(super) async fn append_rebind(
    tx: &mut LedgerWriteTx,
    request: &MemberRebind<'_>,
    (old, entry): (&SeatBinding, NewLedgerEvent),
    actor: &SeatingActor,
    run: &mut Run,
    rows: HistoryEvents<'_>,
    (delivery, handoff_notices, observed_window): (RebindDelivery, bool, Option<&str>),
) -> Result<Vec<(TaskId, DeliveryId)>, LedgerError> {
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
        message_notices::rebind_candidates(tx, run, request.member, old).await?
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
    let mut continued = Vec::new();
    for (predecessor, before_admission) in heads {
        if before_admission
            && let Some(generation) = run.rebind_predecessor_without_deferral(&predecessor)
        {
            let deferred = NewLedgerEvent {
                event_id: format!("rebind-deferred:{}", rebound_delivery_id(&predecessor).0),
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
        let (sequence, task, delivery) = append_rebound_delivery(
            tx,
            run,
            predecessor,
            request.destination,
            before_admission,
            (
                request.occurred_at,
                Some(request.command_id),
                &entry.event_id,
            ),
        )
        .await?;
        sequences.push(sequence);
        continued.push((task, delivery));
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

/// One identity per predecessor keeps a Task on a single chain of attempts.
fn rebound_delivery_id(predecessor: &DeliveryId) -> DeliveryId {
    DeliveryId(format!(
        "delivery:rebind-{}",
        hex::encode(Sha256::digest(predecessor.0.as_bytes()))
    ))
}

/// Continue a retired Delivery at its Member's current seat.
async fn append_rebound_delivery(
    tx: &mut LedgerWriteTx,
    run: &mut Run,
    predecessor: DeliveryId,
    destination: &SeatBinding,
    before_admission: bool,
    (occurred_at, command, cause): (i64, Option<&str>, &str),
) -> Result<(i64, TaskId, DeliveryId), LedgerError> {
    require_active(
        tx,
        GatedEventKind::DeliveryReboundRegistered.name(),
        SCHEMA_VERSION,
    )
    .await?;
    let delivery = rebound_delivery_id(&predecessor);
    let task = run
        .delivery_binding(&predecessor)
        .ok_or(LedgerError::InvalidEvent)?
        .0
        .clone();
    let successor = NewLedgerEvent {
        event_id: delivery.0.clone(),
        occurred_at,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(destination.node_id.clone()),
        command_id: command.map(str::to_owned),
        causation_id: Some(cause.to_owned()),
        event: RunEvent {
            run: run.id().clone(),
            transition: RunTransition::RegisterReboundDelivery {
                delivery: delivery.clone(),
                predecessor,
                destination: destination.clone(),
                before_admission,
            },
        },
    };
    run.apply(&successor.event)
        .map_err(LedgerError::DeliveryTransition)?;
    let sequence = append(tx.connection(), &successor, None, None, None).await?;
    Ok((sequence, task, delivery))
}

/// Continue an input proven unsent only after its seat moved. The move could not
/// do so itself, and no other path offers a retired Delivery again.
pub(super) async fn continue_unsent_delivery(
    tx: &mut LedgerWriteTx,
    run: &mut Run,
    events: HistoryEvents<'_>,
    (delivery, report): (&DeliveryId, &NewLedgerEvent),
    seat_support: Option<ReboundSeatSupport<'_>>,
) -> Result<(), LedgerError> {
    let Some((member, destination)) = run.unsent_delivery_moved_seat(delivery) else {
        return Ok(());
    };
    let relocated = events
        .iter()
        .rev()
        .find_map(|row| match &row.entry.event.transition {
            RunTransition::MemberRebound {
                member: moved,
                administrator_recovery,
                ..
            } if moved == member => Some(*administrator_recovery),
            _ => None,
        })
        .unwrap_or(false);
    if seat_support
        .is_some_and(|support| support(destination, relocated) == RebindDelivery::OwnedManual)
    {
        return Ok(());
    }
    let destination = destination.clone();
    append_rebound_delivery(
        tx,
        run,
        delivery.clone(),
        &destination,
        false,
        (report.occurred_at, None, &report.event_id),
    )
    .await?;
    Ok(())
}

pub(super) fn worker_rebind_event(
    request: &MemberRebind<'_>,
    run: &Run,
    rows: HistoryEvents<'_>,
) -> NewLedgerEvent {
    request.event(
        request.transition(
            run.occupant(&run.start_facts().definition.coordinator)
                .and_then(|member| member_entry::placement_event_id_in(rows, member))
                .unwrap_or_default()
                .into(),
            false,
        ),
    )
}

fn recorded_rebind(
    history: &TeamHistory,
    range: &CommandRange,
    actor: &SeatingActor,
    member: &MemberId,
    expected: Option<&RunTransition>,
) -> Result<RebindOutcome, LedgerError> {
    let (index, row) = history
        .events()
        .iter()
        .enumerate()
        .find(|(_, row)| row.sequence == range.first_sequence)
        .ok_or(LedgerError::InvalidEvent)?;
    if !matches!(&row.entry.event.transition, RunTransition::MemberRebound { member: recorded, .. } if recorded == member)
        || expected.is_some_and(|expected| &row.entry.event.transition != expected)
        || !same_seating_actor(row.seating_actor.as_ref(), Some(actor))
    {
        return Err(LedgerError::CommandConflict);
    }
    rebind_outcome(history, index, range.last_sequence)
}

pub(super) fn finish_observed<G: Send + 'static, T: Send + 'static>(
    guard: G,
    complete: impl Future<Output = T> + Send + 'static,
) -> tokio::task::JoinHandle<T> {
    tokio::spawn(async move {
        let result = complete.await;
        drop(guard);
        result
    })
}

pub(super) fn rebind_outcome(
    history: &TeamHistory,
    first: usize,
    last: i64,
) -> Result<RebindOutcome, LedgerError> {
    let (projection, rows) = history.through(last)?;
    let mut continued = Vec::new();
    let command = rows[first].entry.command_id.as_deref();
    let suffix = &rows[first + 1..];
    for (index, row) in suffix.iter().enumerate() {
        match &row.entry.event.transition {
            RunTransition::RegisterReboundDelivery { delivery, .. } => {
                let (task, _) = projection
                    .delivery_binding(delivery)
                    .ok_or(LedgerError::InvalidEvent)?;
                continued.push((task.clone(), delivery.clone()));
            }
            RunTransition::RebindMessageNotice { .. } => {}
            RunTransition::DeferDelivery {
                delivery,
                reason: DeliveryDeferralReason::BindingChanged,
                ..
            } if command.is_some()
                && row.entry.command_id.as_deref() == command
                && suffix.get(index + 1).is_some_and(|next| {
                    next.entry.command_id.as_deref() == command
                        && matches!(&next.entry.event.transition,
                            RunTransition::RegisterReboundDelivery {
                                predecessor,
                                before_admission: true,
                                ..
                            } if predecessor == delivery)
                }) => {}
            _ => return Err(LedgerError::InvalidEvent),
        }
    }
    Ok(RebindOutcome {
        projection,
        continued,
        moved: true,
    })
}

fn has_exact_non_submission(rows: HistoryEvents<'_>, head: &DeliveryId, node: &str) -> bool {
    rows.iter().any(|row| matches!(
        &row.entry.event.transition,
        RunTransition::ConfirmDeliveryNoInput { delivery, generation, admission_event_id: Some(id), .. }
            if delivery == head
                && exact_delivery_admission(
                    rows,
                    head,
                    node,
                    generation,
                    id,
                )
    ))
}
