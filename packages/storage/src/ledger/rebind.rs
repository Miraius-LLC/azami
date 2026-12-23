//! Same-Member placement changes under the shared Ledger writer.

use std::collections::HashMap;

use super::*;
use crate::MemberPlacement;
use azami_formation::{DeliveryRecoveryProof, ShortReference};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

fn same_window_agent(old: &str, new: &str) -> bool {
    let agent = |session: &str| {
        serde_json::from_str::<[String; 3]>(session)
            .ok()
            .map(|[_, agent, _]| agent)
    };
    let old = agent(old);
    old.as_ref().is_some_and(|agent| !agent.is_empty()) && old == agent(new)
}

const REBIND_REFERENCE_MS: i64 = 5 * 60 * 1000;

#[derive(sqlx::FromRow)]
pub struct RebindPreviewSeat {
    pub team_id: String,
    pub team_name: Option<String>,
    pub member_id: String,
    pub pane_id: String,
    pub session_id: String,
    pub window_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct RebindReferenceTarget {
    pub previous: String,
    pub node: String,
    pub pane: String,
    pub session: String,
    pub revision: String,
    pub server_epoch: String,
}

impl RebindReferenceTarget {
    pub fn binding(&self) -> SeatBinding {
        SeatBinding {
            window_id: None,
            node_id: self.node.clone(),
            pane_id: self.pane.clone(),
            session_id: self.session.clone(),
        }
    }
}

macro_rules! reference_query {
    (execute $tx:expr, |$conn:ident| $query:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($conn) => $query.await.map(|result| result.rows_affected()),
            LedgerConnection::Postgres($conn) => $query.await.map(|result| result.rows_affected()),
        }
        .map_err(|_| LedgerError::Write)
    };
    ($tx:expr, |$conn:ident| $query:expr, $error:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($conn) => $query.await,
            LedgerConnection::Postgres($conn) => $query.await,
        }
        .map_err(|_| $error)
    };
}

pub(super) async fn committed_reference(
    tx: &mut LedgerTransaction,
    command: &str,
) -> Result<Option<String>, LedgerError> {
    reference_query!(
        tx,
        |conn| sqlx::query_scalar(
            "SELECT reference FROM azami_rebind_references WHERE command_id = $1"
        )
        .bind(command)
        .fetch_optional(conn),
        LedgerError::Read
    )
}

async fn live_rebind_reference(
    tx: &mut LedgerTransaction,
    team: &RunId,
    member: &MemberId,
    authority: &RebindAuthority<'_>,
    reference: ShortReference,
) -> Result<RebindReferenceTarget, LedgerError> {
    let now = transaction_time_ms(tx).await?;
    let payload = reference_query!(
        tx,
        |conn| sqlx::query_scalar::<_, String>(
            "SELECT target FROM azami_rebind_references
         WHERE reference = $1 AND run_id = $2 AND member_id = $3
           AND authority = $4 AND expires_ms > $5 AND target IS NOT NULL"
        )
        .bind(reference.to_string())
        .bind(&team.0)
        .bind(&member.0)
        .bind(authority.reference_authority())
        .bind(now)
        .fetch_optional(conn),
        LedgerError::Read
    )?
    .ok_or(LedgerError::TargetSessionIneligible)?;
    serde_json::from_str(&payload).map_err(|_| LedgerError::Read)
}

pub(crate) async fn sweep_rebind_references(
    tx: &mut LedgerWriteTx,
    now: i64,
) -> Result<(), LedgerError> {
    reference_query!(execute tx, |conn| sqlx::query(
        "UPDATE azami_rebind_references SET target = NULL WHERE reference IN (
            SELECT reference FROM azami_rebind_references WHERE expires_ms <= $1
            AND target IS NOT NULL ORDER BY expires_ms, reference LIMIT 128)"
    ).bind(now).execute(conn))?;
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

pub enum RebindAuthority<'a> {
    Coordinator {
        placement: &'a MemberPlacement,
        admission: Option<MemberWriteAdmission<'a>>,
    },
    Owner(&'a str),
    LocalRecovery {
        origin: &'a str,
        bootstrap: &'a [u8; 32],
        relocate: bool,
    },
}

impl RebindAuthority<'_> {
    pub fn requires_same_pane(&self) -> bool {
        matches!(
            self,
            Self::Owner(_)
                | Self::LocalRecovery {
                    relocate: false,
                    ..
                }
        )
    }

    pub fn relocates_coordinator(&self) -> bool {
        matches!(self, Self::LocalRecovery { relocate: true, .. })
    }

    fn permits(&self, run: &Run, rows: HistoryEvents<'_>, target: &MemberId) -> bool {
        let role = &run.start_facts().definition.coordinator;
        let occupant = run.occupant(role);
        match self {
            Self::Owner(owner) => run.operator_id() == Some(*owner) && occupant == Some(target),
            Self::LocalRecovery { .. } => occupant == Some(target),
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

    fn reference_authority(&self) -> String {
        match self {
            Self::Owner(owner) => format!("owner:{owner}"),
            Self::LocalRecovery {
                origin,
                relocate: true,
                ..
            } => format!("server-admin-relocate:{origin}"),
            Self::LocalRecovery { origin, .. } => format!("server-admin:{origin}"),
            Self::Coordinator { placement, .. } => format!("coordinator:{}", placement.event_id),
        }
    }

    async fn confirm_administrator(&self, tx: &mut LedgerWriteTx) -> Result<(), LedgerError> {
        if let Self::LocalRecovery { bootstrap, .. } = self {
            crate::workers::require_bootstrap_worker_authority(tx, bootstrap).await?;
        }
        Ok(())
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
            Self::Owner(_) | Self::LocalRecovery { .. } => Ok(()),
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

impl Storage {
    /// Read display context on the Node after the rebind authority has been verified.
    /// The owner comes from the authorized Team, never from the preview request.
    ///
    /// # Errors
    /// Returns a Ledger error if the seat projection cannot be read.
    pub async fn read_rebind_preview_seats(
        &self,
        team: &RunId,
        node: &str,
        owner: Option<&str>,
    ) -> Result<Vec<RebindPreviewSeat>, LedgerError> {
        const SQL: &str =
            "SELECT s.team_id, n.name AS team_name, s.member_id, s.pane_id, s.session_id, s.window_id
             FROM azami_delivery_seats s LEFT JOIN azami_active_team_names n ON n.run_id = s.team_id
             WHERE s.node_id = $1 AND (s.team_id = $2 OR n.operator_id = $3 OR n.run_id IS NULL)
             ORDER BY s.team_id, s.member_id";
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let seats = reference_query!(
                tx.0,
                |conn| sqlx::query_as::<_, RebindPreviewSeat>(SQL)
                    .bind(node)
                    .bind(&team.0)
                    .bind(owner)
                    .fetch_all(conn),
                LedgerError::Read
            )?;
            let mut visible = Vec::new();
            let mut unnamed_teams = HashMap::new();
            for seat in seats {
                if seat.team_id == team.0 || seat.team_name.is_some() {
                    visible.push(seat);
                } else if let Some(owner) = owner {
                    // Older, unnamed Teams have no row in the active name projection.
                    if let std::collections::hash_map::Entry::Vacant(entry) =
                        unnamed_teams.entry(seat.team_id.clone())
                    {
                        let start = reference_query!(
                            tx.0,
                            |conn| sqlx::query_as::<_, EventRow>(READ_MESSAGE_TEAM_START)
                                .bind(&seat.team_id)
                                .fetch_optional(conn),
                            LedgerError::Read
                        )?;
                        let owned = start.map(EventRow::decode).transpose()?.is_some_and(|row| {
                            matches!(
                                row.entry.event.transition,
                                RunTransition::StartWithSeating { operator_id, .. }
                                    if operator_id == owner
                            )
                        });
                        entry.insert(owned);
                    }
                    if unnamed_teams[&seat.team_id] {
                        visible.push(seat);
                    }
                }
            }
            Ok(visible)
        }
        .await;
        tx.finish(result).await
    }

    /// Carry existing placements to the current conversation of a verified window.
    ///
    /// The observation guard is acquired after the writer and keeps the verified
    /// generation and revision current until the Ledger decides the transaction.
    ///
    /// # Errors
    /// Returns a rejected Worker credential or a Ledger error.
    pub async fn rebind_observed_window<G: Send + 'static>(
        &self,
        destination: &SeatBinding,
        (window, revision, verified): (Option<&str>, &str, bool),
        (origin, credential): (&str, &[u8; 32]),
        confirm: impl Future<Output = Option<G>> + Send,
    ) -> Result<ObservedWindowRebind, LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let seats = enrolled_seats::seats_before_window_change(&mut read.0, destination).await;
        if read.finish(seats).await?.is_empty() {
            return Ok(ObservedWindowRebind::default());
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let mut guard = None;
        let result = async {
            crate::workers::require_worker(&mut tx, &destination.node_id, origin, credential)
                .await?;
            let seats = enrolled_seats::seats_before_window_change(&mut tx.0, destination).await?;
            let now = database_time_ms(&mut tx).await?;
            let mut outcome = ObservedWindowRebind::default();
            for seat in seats {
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
                if !verified
                    || !same_window_agent(&seat.session_id, &destination.session_id)
                    || window.is_none()
                    || window != seat.window_id.as_deref()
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
                    (RebindDelivery::Native, true, window),
                )
                .await?;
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
            guard = confirm.await;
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

    /// Reserve Ledger-wide unique references for one verified preview.
    /// # Errors
    /// Returns a Ledger write error when reservation fails.
    pub async fn save_rebind_references(
        &self,
        team: &RunId,
        member: &MemberId,
        authority: &RebindAuthority<'_>,
        targets: &[RebindReferenceTarget],
    ) -> Result<Vec<ShortReference>, LedgerError> {
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            authority.confirm_administrator(&mut tx).await?;
            let now = database_time_ms(&mut tx).await?;
            let expires = now
                .checked_add(REBIND_REFERENCE_MS)
                .ok_or(LedgerError::Write)?;
            sweep_rebind_references(&mut tx, now).await?;
            let actor = authority.reference_authority();
            let mut references = Vec::with_capacity(targets.len());
            for target in targets {
                let payload = serde_json::to_string(target).map_err(|_| LedgerError::Write)?;
                let mut reserved = None;
                for _ in 0..8 {
                    let mut bytes = [0_u8; 4];
                    getrandom::fill(&mut bytes).map_err(|_| LedgerError::Write)?;
                    let reference = ShortReference::from_bytes(bytes);
                    let inserted = reference_query!(execute &mut tx,
                        |conn| sqlx::query(
                            "INSERT INTO azami_rebind_references
                            (reference, run_id, member_id, authority, target, expires_ms)
                         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (reference) DO NOTHING"
                        )
                        .bind(reference.to_string())
                        .bind(&team.0)
                        .bind(&member.0)
                        .bind(&actor)
                        .bind(&payload)
                        .bind(expires)
                        .execute(conn)
                    )?;
                    if inserted == 1 {
                        reserved = Some(reference);
                        break;
                    }
                }
                references.push(reserved.ok_or(LedgerError::Write)?);
            }
            Ok(references)
        }
        .await;
        tx.finish(result).await
    }

    /// Read a live reference for its original authority and target.
    /// # Errors
    /// Returns a typed ineligibility or Ledger read error.
    pub async fn read_rebind_reference(
        &self,
        team: &RunId,
        member: &MemberId,
        authority: &RebindAuthority<'_>,
        reference: ShortReference,
    ) -> Result<RebindReferenceTarget, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = live_rebind_reference(&mut tx.0, team, member, authority, reference).await;
        tx.finish(result).await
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

    /// Resolve the current coordinator by immutable Team ID for the local admin endpoint.
    pub async fn local_recovery_coordinator(&self, team: &RunId) -> Result<MemberId, LedgerError> {
        self.with_run_history(team, |run, _| {
            if run.is_ended() {
                return Err(LedgerError::RunActorRequired);
            }
            run.occupant(&run.start_facts().definition.coordinator)
                .cloned()
                .ok_or(LedgerError::RunActorRequired)
        })
        .await?
        .ok_or(LedgerError::RunActorRequired)?
    }

    /// Find the committed local recovery without requiring a live placement or writing to the Ledger.
    pub async fn recorded_local_recovery(
        &self,
        team: &RunId,
        origin: &str,
        command: &str,
    ) -> Result<(MemberId, RebindOutcome), LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let member = reference_query!(
                &mut tx,
                |conn| sqlx::query_scalar::<_, String>(
                    "SELECT member_id FROM azami_rebind_references
                     WHERE command_id = $1 AND run_id = $2 AND authority IN ($3, $4)"
                )
                .bind(command)
                .bind(&team.0)
                .bind(format!("server-admin:{origin}"))
                .bind(format!("server-admin-relocate:{origin}"))
                .fetch_optional(conn),
                LedgerError::Read
            )?
            .map(MemberId)
            .ok_or(LedgerError::CommitUnknown)?;
            let range = recorded_range(tx.connection(), command)
                .await?
                .filter(|range| range.run_id == team.0)
                .ok_or(LedgerError::CommitUnknown)?;
            let rows = read_run_events_through(tx.connection(), team, i64::MAX).await?;
            let actor = rows
                .iter()
                .find(|row| row.sequence == range.first_sequence)
                .and_then(|row| row.seating_actor.as_ref())
                .filter(|actor| matches!(actor, SeatingActor::EnrolledWorker { .. }))
                .ok_or(LedgerError::CommandConflict)?;
            let outcome = recorded_rebind(&rows, &range, actor, &member, None)?;
            Ok((member, outcome))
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
        self.rebind_member_with_reference(
            request,
            authority,
            None,
            RebindDelivery::Native,
            async |binding| {
                let (guard, checked) = confirm(binding).await?;
                Ok((guard, checked.map(|()| None)))
            },
        )
        .await
    }

    /// Apply the confirmed reference and record its Command ID with the rebind.
    /// # Errors
    /// Rejects expired references and any ineligible rebind.
    pub async fn rebind_member_with_reference<G: Send + 'static>(
        &self,
        request: MemberRebind<'_>,
        authority: RebindAuthority<'_>,
        reference: Option<ShortReference>,
        delivery: RebindDelivery,
        confirm: impl AsyncFnOnce(
            SeatBinding,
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
            RebindAuthority::LocalRecovery { .. } => {
                if reference.is_none() {
                    return Err(LedgerError::TargetSessionIneligible);
                }
                (
                    SeatingActor::EnrolledWorker {
                        node_id: request.destination.node_id.clone(),
                    },
                    request.previous_placement.into(),
                )
            }
            RebindAuthority::Owner(owner) => (
                SeatingActor::Operator {
                    operator_id: (*owner).into(),
                },
                request.previous_placement.into(),
            ),
        };
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            authority.confirm_administrator(&mut tx).await?;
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
                let outcome =
                    recorded_rebind(&rows, &range, &actor, request.member, Some(&transition))?;
                if let Some(reference) = reference
                    && committed_reference(&mut tx.0, request.command_id)
                        .await?
                        .as_deref()
                        != Some(reference.to_string().as_str())
                {
                    return Err(LedgerError::CommandConflict);
                }
                authority.confirm_live()?;
                return Ok((Ok((outcome, true)), None));
            }

            if let Some(reference) = reference {
                let saved = live_rebind_reference(
                    &mut tx.0,
                    request.run,
                    request.member,
                    &authority,
                    reference,
                )
                .await?;
                if saved.previous != request.previous_placement
                    || &saved.binding() != request.destination
                {
                    return Err(LedgerError::TargetSessionIneligible);
                }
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
                        RebindAuthority::LocalRecovery { origin, .. } => Some(origin),
                        _ => None,
                    },
                    &request.destination.node_id,
                )
                .await?
            {
                return Err(LedgerError::TargetSessionIneligible);
            }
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
                        RebindAuthority::Owner(_) | RebindAuthority::LocalRecovery { .. }
                    ) && old.node_id == request.destination.node_id,
                    None,
                ),
            )
            .await?;
            let old_window = old.window_id.clone();
            let (guard, checked) = confirm(old).await?;
            let finalize = async {
                let window = checked?;
                if matches!(
                    authority,
                    RebindAuthority::LocalRecovery {
                        relocate: false,
                        ..
                    }
                ) && old_window
                    .as_ref()
                    .is_some_and(|old| window.as_ref() != Some(old))
                {
                    return Err(LedgerError::TargetSessionIneligible);
                }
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
                if let Some(reference) = reference {
                    let now = database_time_ms(&mut tx).await?;
                    let recorded = reference_query!(execute &mut tx,
                        |conn| sqlx::query(
                            "UPDATE azami_rebind_references SET command_id = $1
                         WHERE reference = $2 AND authority = $3 AND run_id = $4 AND member_id = $5
                           AND expires_ms > $6 AND target IS NOT NULL AND command_id IS NULL"
                        )
                        .bind(request.command_id)
                        .bind(reference.to_string())
                        .bind(authority.reference_authority())
                        .bind(&request.run.0)
                        .bind(&request.member.0)
                        .bind(now)
                        .execute(conn)
                    )?;
                    if recorded != 1 {
                        return Err(LedgerError::TargetSessionIneligible);
                    }
                }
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
    let allow_before_admission = delivery == RebindDelivery::Native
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
        let marked = reference_query!(execute tx, |conn| sqlx::query(
            "UPDATE azami_delivery_seats SET window_id = $1
             WHERE team_id = $2 AND member_id = $3 AND placement_event_id = $4"
        ).bind(window).bind(&request.run.0).bind(&request.member.0).bind(&entry.event_id).execute(conn))?;
        if marked != 1 {
            return Err(LedgerError::SeatBindingChanged);
        }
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
