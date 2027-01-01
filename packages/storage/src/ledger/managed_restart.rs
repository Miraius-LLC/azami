//! Durable authorization for replacing a human-exited managed Claude child.

use super::*;

pub(super) const READER_CAPABILITY: &str = "managed_restart_holds";

macro_rules! in_ledger {
    ($connection:expr, |$db:ident| $query:expr) => {
        match $connection {
            LedgerConnection::Sqlite($db) => $query.await,
            LedgerConnection::Postgres($db) => $query.await,
        }
    };
}

/// Identifies the parent and the particular child it has already reaped.
#[derive(Clone)]
pub struct ExitedLaunch {
    pub parent: String,
    pub session: String,
}

/// The durable phase of a restart. A claimed reservation never allows another launch.
#[derive(Debug, Clone, FromRow)]
pub struct RestartReservation {
    pub command_id: String,
    pub run_id: String,
    pub coordinator_id: String,
    pub coordinator_placement: String,
    pub member_id: String,
    pub placement: String,
    pub role_id: String,
    pub node_id: String,
    pub pane_id: String,
    pub parent_id: String,
    pub exited_session: String,
    pub successor_session: String,
    pub successor_id: String,
    pub expires_at: i64,
    pub phase: String,
}

impl RestartReservation {
    fn old_binding(&self) -> SeatBinding {
        self.binding(self.exited_session.clone())
    }

    fn binding(&self, session_id: String) -> SeatBinding {
        SeatBinding {
            window_id: None,
            node_id: self.node_id.clone(),
            pane_id: self.pane_id.clone(),
            session_id,
        }
    }

    /// Whether the selector names the replaced Member, who may no longer hold a seat.
    fn replaces(&self, selector: &MemberId) -> bool {
        let (selector, exact) = azami_formation::split_member_selector(&selector.0);
        let role = if exact { "" } else { self.role_id.as_str() };
        azami_formation::select_member(selector, [(self.member_id.as_str(), role, ())]).is_some()
    }

    fn matches_placement(&self, projection: &Run, rows: &[LedgerEvent]) -> bool {
        let member = MemberId(self.member_id.clone());
        !projection.is_ended()
            && projection.seat_binding(&member) == Some(&self.old_binding())
            && placement_event_id(rows, &member) == Some(&self.placement)
    }

    fn matches_coordinator(&self, projection: &Run, rows: &[LedgerEvent]) -> bool {
        let coordinator = MemberId(self.coordinator_id.clone());
        projection.occupant(&projection.start_facts().definition.coordinator) == Some(&coordinator)
            && placement_event_id(rows, &coordinator) == Some(&self.coordinator_placement)
    }
}

use super::member_entry::placement_event_id;

async fn load_run(
    tx: &mut LedgerWriteTx,
    run: &RunId,
) -> Result<(Run, Vec<LedgerEvent>), LedgerError> {
    let rows = read_run_events_through(tx.connection(), run, i64::MAX).await?;
    let projection = Run::replay(
        &rows
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>(),
    )
    .map_err(|_| LedgerError::InvalidEvent)?;
    Ok((projection, rows))
}

async fn by_command(
    tx: &mut LedgerWriteTx,
    command: &str,
) -> Result<Option<RestartReservation>, LedgerError> {
    in_ledger!(tx.connection(), |db| {
        sqlx::query_as("SELECT * FROM azami_managed_restarts WHERE command_id = $1")
            .bind(command)
            .fetch_optional(db)
    })
    .map_err(|_| LedgerError::Read)
}

async fn set_phase(
    tx: &mut LedgerWriteTx,
    reservation: &mut RestartReservation,
    phase: &str,
) -> Result<(), LedgerError> {
    in_ledger!(tx.connection(), |db| {
        sqlx::query_scalar::<_, String>(
            "UPDATE azami_managed_restarts SET phase = $2, expires_at = $3 WHERE command_id = $1 RETURNING phase",
        )
        .bind(&reservation.command_id)
        .bind(phase)
        .bind(reservation.expires_at)
        .fetch_optional(db)
    })
    .map_err(|_| LedgerError::Write)?;
    phase.clone_into(&mut reservation.phase);
    Ok(())
}

/// The new identities are issued once by the Server. Inspection omits this intent.
pub struct RestartIntent<'a> {
    pub successor_session: &'a str,
    pub successor_member: &'a str,
    pub origin: &'a str,
}

impl Storage {
    /// Reserve a verified coordinator's request or inspect its original outcome.
    ///
    /// # Errors
    /// Returns a typed ledger rejection for stale authority, unsettled work, or
    /// unavailable launch evidence.
    pub async fn managed_restart_request(
        &self,
        (command, target): (&str, &MemberId),
        (team, coordinator, binding, credential): (
            &RunId,
            &MemberId,
            &SeatBinding,
            WorkerCredential<'_>,
        ),
        intent: Option<RestartIntent<'_>>,
        commit_gate: Option<&std::sync::Arc<tokio::sync::Mutex<()>>>,
        exited: impl FnOnce(&SeatBinding) -> Result<ExitedLaunch, LedgerError> + Send,
        confirm_actor: impl FnOnce(&str) -> Result<(), LedgerError> + Send,
    ) -> Result<Option<RestartReservation>, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker(&mut tx, &binding.node_id, credential.0, credential.1).await?;
            let (run, rows) = load_run(&mut tx, team).await?;
            let role = &run.start_facts().definition.coordinator;
            if run.is_ended()
                || run.occupant(role) != Some(coordinator)
                || run.seat_binding(coordinator) != Some(binding)
            {
                return Err(LedgerError::RunActorRequired);
            }
            let coordinator_placement = placement_event_id(&rows, coordinator).ok_or(LedgerError::InvalidEvent)?;
            if let Some(mut existing) = by_command(&mut tx, command).await? {
                if existing.run_id != team.0 || !existing.replaces(target) {
                    return Ok((None, coordinator_placement.to_owned()));
                }
                if existing.phase == "claimed" && database_time_ms(&mut tx).await? >= existing.expires_at {
                    set_phase(&mut tx, &mut existing, "unseated").await?;
                } else if existing.phase == "reserved"
                    && (!existing.matches_placement(&run, &rows)
                        || !existing.matches_coordinator(&run, &rows)
                        || database_time_ms(&mut tx).await? >= existing.expires_at
                        || !exited(&existing.old_binding()).is_ok_and(|launch| launch.parent == existing.parent_id))
                {
                    // Inspection is read-only. Claim persists this closure if
                    // a late parent report arrives.
                    "closed".clone_into(&mut existing.phase);
                }
                return Ok((Some(existing), coordinator_placement.to_owned()));
            }
            let Some(intent) = intent else {
                return Ok((None, coordinator_placement.to_owned()));
            };
            let target = run.select_seated_member(&target.0).unwrap_or(target);
            if recorded_range(tx.connection(), command).await?.is_some() || target == coordinator {
                return Err(LedgerError::InvalidCommand);
            }
            let target_binding = run.seat_binding(target).ok_or(LedgerError::SeatBindingChanged)?;
            let now = database_time_ms(&mut tx).await?;
            if !run.can_restart_member(target, target_binding)
                || messages::direct::has_waiting_message(&mut tx, team, target, now).await?
            {
                return Err(LedgerError::ManagedRestartWorkUnresolved);
            }
            let placement = placement_event_id(&rows, target).ok_or(LedgerError::InvalidEvent)?;
            let role = run.member_role(target).ok_or(LedgerError::InvalidEvent)?;
            if !crate::workers::active_enrolled_node(tx.connection(), Some(intent.origin), &target_binding.node_id).await? {
                return Err(LedgerError::WorkerCredentialRejected);
            }
            let launch = exited(target_binding)?;
            if launch.session != target_binding.session_id {
                return Err(LedgerError::ManagedParentUnavailable);
            }
            require_active(&mut tx, READER_CAPABILITY, SCHEMA_VERSION).await?;
            in_ledger!(tx.connection(), |db| async {
                sqlx::query("UPDATE azami_managed_restarts
                    SET phase = CASE WHEN phase = 'claimed' THEN 'unseated' ELSE 'closed' END
                    WHERE phase IN ('reserved', 'claimed')
                    AND ((run_id = $1 AND placement = $2)
                         OR (node_id = $3 AND parent_id = $4 AND exited_session = $5))
                    AND (expires_at <= $6
                         OR (phase = 'reserved' AND (placement != $2 OR coordinator_placement != $7)))")
                    .bind(&team.0).bind(placement).bind(&target_binding.node_id)
                    .bind(&launch.parent).bind(&launch.session).bind(now).bind(coordinator_placement)
                    .execute(db).await.map(|_| ())
            })
            .map_err(|_| LedgerError::Write)?;
            let expires = now.saturating_add(5_000);
            let saved = in_ledger!(tx.connection(), |db| {
                sqlx::query_as("INSERT INTO azami_managed_restarts
                    (command_id, run_id, coordinator_id, coordinator_placement, member_id, placement,
                     role_id, node_id, pane_id, parent_id, exited_session, successor_session,
                     successor_id, expires_at, phase)
                    VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,'reserved')
                    ON CONFLICT DO NOTHING RETURNING *")
                    .bind(command).bind(&team.0).bind(&coordinator.0)
                    .bind(coordinator_placement).bind(&target.0).bind(placement)
                    .bind(&role.0).bind(&target_binding.node_id).bind(&target_binding.pane_id)
                    .bind(&launch.parent).bind(&launch.session).bind(intent.successor_session)
                    .bind(intent.successor_member).bind(expires)
                    .fetch_optional(db)
            })
            .map_err(|_| LedgerError::Write)?
            .ok_or(LedgerError::CommandConflict)?;
            Ok((Some(saved), coordinator_placement.to_owned()))
        }
        .await;
        let (saved, placement) = match result {
            Ok(current) => current,
            Err(error) => return tx.finish(Err(error)).await,
        };
        if let Some(gate) = commit_gate {
            let guard = gate.clone().lock_owned().await;
            let outcome = confirm_actor(&placement);
            self.complete_with_guard(tx, guard, outcome.is_ok()).await?;
            outcome?;
            Ok(saved)
        } else {
            tx.finish(confirm_actor(&placement).map(|()| saved)).await
        }
    }

    /// Claim at most one launch for this exact reaped child.
    ///
    /// # Errors
    /// Rejects a stale Worker credential or failed ledger transaction.
    pub async fn claim_managed_restart<G: Send, F: Future<Output = Option<G>> + Send>(
        &self,
        (node, pane): (&str, &str),
        credential: WorkerCredential<'_>,
        launch: &ExitedLaunch,
        live_claim: impl FnOnce(String, SeatBinding) -> F + Send,
    ) -> Result<Option<RestartReservation>, LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let pending = in_ledger!(read.connection(), |db| {
            sqlx::query_scalar::<_, bool>("SELECT EXISTS (
                SELECT 1 FROM azami_managed_restarts
                WHERE node_id = $1 AND parent_id = $2 AND exited_session = $3 AND pane_id = $4 AND phase = 'reserved')")
                .bind(node).bind(&launch.parent).bind(&launch.session).bind(pane).fetch_one(db)
        })
        .map_err(|_| LedgerError::Read);
        if !read.finish(pending).await? {
            return Ok(None);
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker(&mut tx, node, credential.0, credential.1).await?;
            let Some(mut candidate) = in_ledger!(tx.connection(), |db| {
                sqlx::query_as::<_, RestartReservation>("SELECT * FROM azami_managed_restarts
                    WHERE node_id = $1 AND parent_id = $2 AND exited_session = $3 AND pane_id = $4 AND phase = 'reserved'")
                    .bind(node).bind(&launch.parent).bind(&launch.session).bind(pane).fetch_optional(db)
            }).map_err(|_| LedgerError::Read)? else {
                return Ok(None);
            };
            let (run, rows) = load_run(&mut tx, &RunId(candidate.run_id.clone())).await?;
            let coordinator = run.seat_binding(&MemberId(candidate.coordinator_id.clone()));
            let coordinator_enrolled = if let Some(binding) = coordinator {
                crate::workers::active_enrolled_node(tx.connection(), Some(credential.0), &binding.node_id).await?
            } else {
                false
            };
            let Some(binding) = coordinator.filter(|_| {
                coordinator_enrolled
                    && candidate.matches_placement(&run, &rows)
                    && candidate.matches_coordinator(&run, &rows)
                    && run.can_restart_member(&MemberId(candidate.member_id.clone()), &candidate.old_binding())
            }) else {
                set_phase(&mut tx, &mut candidate, "closed").await?;
                return Ok(None);
            };
            let now = database_time_ms(&mut tx).await?;
            if now >= candidate.expires_at
                || messages::direct::has_waiting_message(&mut tx, run.id(), &MemberId(candidate.member_id.clone()), now).await?
            {
                set_phase(&mut tx, &mut candidate, "closed").await?;
                return Ok(None);
            }
            // Leave time for the guardian's socket startup, registration, and final exchange.
            candidate.expires_at = now.saturating_add(40_000);
            set_phase(&mut tx, &mut candidate, "claimed").await?;
            let Some(guard) = live_claim(candidate.parent_id.clone(), binding.clone()).await else {
                set_phase(&mut tx, &mut candidate, "closed").await?;
                return Ok(None);
            };
            Ok(Some((candidate, guard)))
        }
        .await;
        tx.finish(result)
            .await
            .map(|saved| saved.map(|(saved, _guard)| saved))
    }

    /// Settle an authenticated claim with an ordinary Role Transfer.
    ///
    /// # Errors
    /// Rejects stale claims, failed registration checks or obsolete observations.
    pub async fn complete_managed_restart<
        G: Send,
        F: Future<Output = Result<G, LedgerError>> + Send,
    >(
        &self,
        node: &str,
        credential: WorkerCredential<'_>,
        (command, launch): (&str, &ExitedLaunch),
        (replacement, native_uuid): (&SeatBinding, &str),
        confirm: impl FnOnce(SeatBinding) -> F + Send,
    ) -> Result<RestartReservation, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker(&mut tx, node, credential.0, credential.1).await?;
            let mut saved = by_command(&mut tx, command)
                .await?
                .filter(|saved| {
                    saved.node_id == node
                        && saved.parent_id == launch.parent
                        && saved.exited_session == launch.session
                        && saved.node_id == replacement.node_id
                        && saved.pane_id == replacement.pane_id
                        && saved.exited_session != replacement.session_id
                        && saved.successor_session == native_uuid
                })
                .ok_or(LedgerError::InvalidCommand)?;
            if matches!(saved.phase.as_str(), "seated" | "unseated" | "no_start") {
                return Ok((saved, None));
            }
            if saved.phase != "claimed" {
                return Err(LedgerError::InvalidCommand);
            }
            let team = RunId(saved.run_id.clone());
            let (run, rows) = load_run(&mut tx, &team).await?;
            let coordinator_role = &run.start_facts().definition.coordinator;
            let coordinator = MemberId(saved.coordinator_id.clone());
            let old_member = MemberId(saved.member_id.clone());
            let valid = saved.matches_coordinator(&run, &rows)
                && saved.matches_placement(&run, &rows)
                && run.can_restart_member(&old_member, &saved.old_binding());
            let now = database_time_ms(&mut tx).await?;
            if now >= saved.expires_at
                || !valid
                || messages::direct::has_waiting_message(&mut tx, &team, &old_member, now).await?
            {
                set_phase(&mut tx, &mut saved, "unseated").await?;
                return Ok((saved, None));
            }
            let coordinator_binding = run
                .seat_binding(&coordinator)
                .ok_or(LedgerError::InvalidEvent)?;
            if !crate::workers::active_enrolled_node(
                tx.connection(),
                Some(credential.0),
                &coordinator_binding.node_id,
            )
            .await?
            {
                set_phase(&mut tx, &mut saved, "unseated").await?;
                return Ok((saved, None));
            }
            let actor = SeatingActor::Member {
                member: coordinator,
                role: coordinator_role.clone(),
                session_id: coordinator_binding.session_id.clone(),
            };
            let change = SeatingChange::Transfer {
                role: RoleId(saved.role_id.clone()),
                outgoing: old_member,
                successor: MemberId(saved.successor_id.clone()),
                binding: replacement.clone(),
                tasks: vec![],
            };
            let revision = run.seating_revision(std::slice::from_ref(&change));
            let entries = seating_entries(
                &SeatingCommand {
                    run: &team,
                    command_id: command,
                    occurred_at: now,
                    actor: &actor,
                },
                RunTransition::SeatingPlanApplied { entries: 1 },
                [RunTransition::ChangeSeat(change)],
            );
            let proposed = append_in_transaction(
                &mut tx,
                &entries,
                &entries[0],
                command,
                CommandWrite::Seating(SeatingPreconditions {
                    derived_team_credential: None,
                    notice: None,
                    actor: &actor,
                    expected_revision: Some(&revision),
                    intent_digest: None,
                    binding_window: Box::new(|_| Ok(None)),
                }),
                None,
            )
            .await?;
            if !matches!(
                proposed,
                CommandAppend::Recorded {
                    replayed: false,
                    ..
                }
            ) {
                return Err(LedgerError::CommandConflict);
            }
            set_phase(&mut tx, &mut saved, "seated").await?;
            let guard = confirm(coordinator_binding.clone()).await?;
            if database_time_ms(&mut tx).await? >= saved.expires_at {
                return Err(LedgerError::TargetSessionIneligible);
            }
            Ok((saved, Some(guard)))
        }
        .await;
        tx.finish(result).await.map(|(saved, _guard)| saved)
    }

    /// A matching parent can settle a claim it will never use to seat a child.
    ///
    /// # Errors
    /// Rejects a wrong Worker or mismatched original launch.
    pub async fn finish_managed_restart_unseated(
        &self,
        node: &str,
        credential: WorkerCredential<'_>,
        (command, launch, native_uuid): (&str, &ExitedLaunch, &str),
        known_no_start: bool,
        confirm_parent: impl FnOnce() -> bool + Send,
    ) -> Result<RestartReservation, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker(&mut tx, node, credential.0, credential.1).await?;
            let mut saved = by_command(&mut tx, command)
                .await?
                .filter(|saved| {
                    saved.node_id == node
                        && saved.parent_id == launch.parent
                        && saved.exited_session == launch.session
                        && saved.successor_session == native_uuid
                })
                .ok_or(LedgerError::InvalidCommand)?;
            if saved.phase == "claimed" {
                let phase = if known_no_start {
                    "no_start"
                } else {
                    "unseated"
                };
                set_phase(&mut tx, &mut saved, phase).await?;
                if !confirm_parent() {
                    return Err(LedgerError::ManagedParentUnavailable);
                }
            }
            Ok(saved)
        }
        .await;
        tx.finish(result).await
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct RestartHold {
    placement: String,
    coordinator_id: String,
    coordinator_placement: String,
    phase: String,
    expires_at: i64,
}

pub(super) enum HoldSubject<'a> {
    Member(&'a MemberId),
    Session(&'a str),
}

macro_rules! hold_filter {
    ($member:literal, $session:literal) => {
        concat!(
            " FROM azami_managed_restarts AS restart
            JOIN azami_worker_registrations AS worker ON worker.node_id = restart.node_id
            WHERE restart.run_id = $1
            AND (restart.member_id = ",
            $member,
            " OR restart.exited_session = ",
            $session,
            ")
            AND restart.phase IN ('reserved', 'claimed') AND NOT worker.revoked"
        )
    };
}

pub(super) async fn read_holds(
    tx: &mut LedgerWriteTx,
    run: &RunId,
    subject: HoldSubject<'_>,
) -> Result<Vec<RestartHold>, LedgerError> {
    const HOLDS: &str = concat!(
        "SELECT restart.placement, restart.coordinator_id, restart.coordinator_placement,
         restart.phase, restart.expires_at",
        hold_filter!("$2", "$3")
    );
    let (member, session) = match subject {
        HoldSubject::Member(member) => (Some(member.0.as_str()), None),
        HoldSubject::Session(session) => (None, Some(session)),
    };
    in_ledger!(tx.connection(), |db| {
        sqlx::query_as(HOLDS)
            .bind(&run.0)
            .bind(member)
            .bind(session)
            .fetch_all(db)
    })
    .map_err(|_| LedgerError::Read)
}

pub(super) async fn reject_held_delivery(
    tx: &mut LedgerWriteTx,
    run: &Run,
    rows: HistoryEvents<'_>,
    delivery: &DeliveryId,
    holds: Vec<RestartHold>,
) -> Result<(), LedgerError> {
    if !holds.is_empty()
        && let Some(destination) = run.delivery_destination(delivery)
        && let Some(member) = run
            .effective_roles()
            .filter_map(|role| run.occupant(&role.id))
            .find(|member| run.seat_binding(member) == Some(destination))
    {
        reject_held_seat(tx, run, rows, member, holds).await?;
    }
    Ok(())
}

/// Fence new work and input at the same commit boundary as a restart claim.
pub(super) async fn reject_held_seat(
    tx: &mut LedgerWriteTx,
    run: &Run,
    rows: HistoryEvents<'_>,
    member: &MemberId,
    reservations: Vec<RestartHold>,
) -> Result<(), LedgerError> {
    if run.is_ended() || run.seat_binding(member).is_none() {
        return Ok(());
    }
    for reservation in reservations {
        if member_entry::placement_event_id_in(rows, member) == Some(reservation.placement.as_str())
            && database_time_ms(tx).await? < reservation.expires_at
            && (reservation.phase == "claimed"
                || run
                    .occupant(&run.start_facts().definition.coordinator)
                    .is_some_and(|coordinator| {
                        coordinator.0 == reservation.coordinator_id
                            && member_entry::placement_event_id_in(rows, coordinator)
                                == Some(reservation.coordinator_placement.as_str())
                    }))
        {
            return Err(LedgerError::ManagedRestartPending);
        }
    }
    Ok(())
}
