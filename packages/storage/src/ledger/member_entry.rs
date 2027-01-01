use super::*;
use std::borrow::Cow;

/// A matching seat and the committed Event that established its placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemberTaskSelection {
    None,
    One(TaskId),
    Ambiguous(Vec<TaskId>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberPlacement {
    pub seat: ActiveMemberSeat,
    pub event_id: String,
    pub ended: bool,
    pub inferred_task: Option<MemberTaskSelection>,
}

type MemberEntryPredicate<'a> = dyn Fn(&Run, &MemberId, &RoleId) -> bool + Sync + 'a;

/// Use operation authority to select from verified seats.
#[derive(Clone, Copy)]
pub enum MemberEntryAuthorization<'a> {
    Require(&'a MemberEntryPredicate<'a>),
    /// Prefer seats authorized for the whole batch. A uniquely identified
    /// Team still admits the batch so it can report per-target rejections.
    Prefer(&'a MemberEntryPredicate<'a>),
}

/// The acting seat selector and the limited ended-Team status exception.
#[derive(Clone, Copy)]
pub struct MemberEntryQuery<'a> {
    pub binding: &'a SeatBinding,
    pub team: Option<&'a RunId>,
    pub team_name: Option<&'a azami_formation::TeamName>,
    pub authorize: Option<MemberEntryAuthorization<'a>>,
    pub allow_ended_coordinator: bool,
    pub infer_task: bool,
}

/// Select how the placement snapshot is ordered against Ledger writes.
#[derive(Clone, Copy)]
pub enum MemberEntryAccess {
    ReadSnapshot,
    /// Read-only authority with the shared committed Team prefix.
    SharedReadSnapshot,
    /// Directory authority comes only from active seats.
    ActiveDirectory,
    WriterFence,
    /// Use the shared prefix while preserving writer ordering of the check.
    SharedWriterFence,
}

impl MemberEntryAccess {
    fn uses_writer(self) -> bool {
        matches!(self, Self::WriterFence | Self::SharedWriterFence)
    }

    fn uses_shared_history(self) -> bool {
        matches!(
            self,
            Self::SharedReadSnapshot | Self::ActiveDirectory | Self::SharedWriterFence
        )
    }
}

impl Storage {
    /// Verify the complete matching placement set under the ledger writer fence.
    ///
    /// The synchronous callback can verify live observation or prepare a scoped
    /// proof. It must not access storage or wait for another admission lock.
    ///
    /// # Errors
    /// Returns a storage, registration, or observation failure.
    pub async fn with_member_entry<T: Send>(
        &self,
        query: MemberEntryQuery<'_>,
        credential: (&str, &[u8; 32]),
        confirm: impl FnOnce(Vec<MemberPlacement>) -> Result<T, LedgerError> + Send,
    ) -> Result<T, LedgerError> {
        self.with_member_entry_presence(query, credential, false, |placements, _| {
            confirm(placements)
        })
        .await
    }

    /// Check for other active seats only when an explicit Team has no match.
    /// Both checks use the same verified binding and ledger writer fence.
    ///
    /// # Errors
    /// Returns a storage, registration, or observation failure.
    pub async fn with_member_entry_presence<T: Send>(
        &self,
        query: MemberEntryQuery<'_>,
        credential: (&str, &[u8; 32]),
        distinguish_unseated: bool,
        confirm: impl FnOnce(Vec<MemberPlacement>, bool) -> Result<T, LedgerError> + Send,
    ) -> Result<T, LedgerError> {
        self.with_member_entry_authority(
            query,
            credential,
            MemberEntryAccess::WriterFence,
            distinguish_unseated,
            |_, _| true,
            |placements, unseated, _| confirm(placements, unseated),
        )
        .await
    }

    /// Evaluate operation authority against the same Ledger view as the placements.
    ///
    /// # Errors
    /// Returns a storage or Worker registration failure.
    pub async fn with_member_entry_authority<T: Send>(
        &self,
        query: MemberEntryQuery<'_>,
        credential: (&str, &[u8; 32]),
        access: MemberEntryAccess,
        distinguish_unseated: bool,
        mut authorized: impl FnMut(&Run, &MemberPlacement) -> bool + Send,
        confirm: impl FnOnce(Vec<MemberPlacement>, bool, bool) -> Result<T, LedgerError> + Send,
    ) -> Result<T, LedgerError> {
        self.with_member_entry_task_targets(
            (query, &[]),
            credential,
            access,
            distinguish_unseated,
            |run, placement, _| authorized(run, placement),
            |placements, unseated, all_authorized, _| confirm(placements, unseated, all_authorized),
        )
        .await
    }

    /// Resolve shortened Task targets in the verified seat's Ledger snapshot.
    ///
    /// # Errors
    /// Returns an authority, storage, or unavailable reference failure.
    pub async fn with_member_entry_task_targets<T: Send>(
        &self,
        selection: (MemberEntryQuery<'_>, &[String]),
        credential: (&str, &[u8; 32]),
        access: MemberEntryAccess,
        distinguish_unseated: bool,
        mut authorized: impl FnMut(&Run, &MemberPlacement, Option<&[String]>) -> bool + Send,
        confirm: impl FnOnce(
            Vec<MemberPlacement>,
            bool,
            bool,
            Option<Vec<String>>,
        ) -> Result<T, LedgerError>
        + Send,
    ) -> Result<T, LedgerError> {
        let (query, targets) = selection;
        let check = async move |transaction: &mut LedgerTransaction| {
            let mut unauthorized = std::collections::HashSet::new();
            let mut short_target_run = None;
            let placements = read_placements(
                transaction,
                query,
                credential,
                matches!(access, MemberEntryAccess::ActiveDirectory),
                access.uses_shared_history(),
                None,
                |run, _, preferred, other| {
                    if !targets.is_empty() {
                        short_target_run.get_or_insert_with(|| run.into_owned());
                    } else {
                        for placement in preferred.iter().chain(other) {
                            if !authorized(&run, placement, None) {
                                unauthorized.insert((
                                    placement.seat.run.clone(),
                                    placement.seat.member.clone(),
                                ));
                            }
                        }
                    }
                },
            )
            .await?;
            let unseated = distinguish_unseated
                && placements.is_empty()
                && (matches!(access, MemberEntryAccess::ActiveDirectory)
                    || ((query.team.is_some() || query.team_name.is_some())
                        && enrolled_seats::current_seats_at(transaction, query.binding)
                            .await?
                            .into_iter()
                            .all(|seat| seat.binding() != *query.binding)));
            let all_authorized = placements.iter().all(|placement| {
                !unauthorized.contains(&(placement.seat.run.clone(), placement.seat.member.clone()))
            });
            let resolved = match placements.as_slice() {
                [placement] if !targets.is_empty() => {
                    let run = short_target_run
                        .as_ref()
                        .filter(|run| run.id() == &placement.seat.run)
                        .ok_or(LedgerError::TaskFullIdRequired)?;
                    let resolved =
                        resolve_task_targets(transaction, &placement.seat.run, targets).await?;
                    if !authorized(run, placement, Some(&resolved.abbreviated)) {
                        return Err(LedgerError::TaskFullIdRequired);
                    }
                    Some(resolved.targets)
                }
                _ => None,
            };
            confirm(placements, unseated, all_authorized, resolved)
        };
        if access.uses_writer() {
            let mut transaction = crate::ledger::ledger_write!(self).await?;
            let result = check(&mut transaction.0).await;
            transaction.finish(result).await
        } else {
            let mut transaction = if access.uses_shared_history() {
                self.begin_ledger_history_read().await?
            } else {
                self.begin_ledger_read().await?
            };
            let result = check(&mut transaction.0).await;
            transaction.finish(result).await
        }
    }
}

struct ResolvedTaskTargets {
    targets: Vec<String>,
    abbreviated: Vec<String>,
}

async fn resolve_task_targets(
    transaction: &mut LedgerTransaction,
    team: &RunId,
    targets: &[String],
) -> Result<ResolvedTaskTargets, LedgerError> {
    let mut resolved = Vec::with_capacity(targets.len());
    let mut abbreviated = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for target in targets {
        let target = if let Some(reference) = azami_formation::ShortReference::parse(target) {
            let candidates = task_reference_candidates(transaction, reference).await?;
            let [(id, run)] = candidates.as_slice() else {
                return Err(LedgerError::TaskFullIdRequired);
            };
            if run != &team.0 {
                return Err(LedgerError::TaskFullIdRequired);
            }
            abbreviated.push(id.clone());
            id.clone()
        } else {
            target.clone()
        };
        if seen.insert(target.clone()) {
            resolved.push(target);
        }
    }
    Ok(ResolvedTaskTargets {
        targets: resolved,
        abbreviated,
    })
}

pub(super) async fn read_member_placements(
    transaction: &mut LedgerWriteTx,
    query: MemberEntryQuery<'_>,
    credential: (&str, &[u8; 32]),
) -> Result<Vec<MemberPlacement>, LedgerError> {
    read_member_placements_inspecting(
        &mut transaction.0,
        query,
        credential,
        false,
        |_, _, _, _| {},
    )
    .await
}

pub(super) async fn read_member_placements_inspecting(
    transaction: &mut LedgerTransaction,
    query: MemberEntryQuery<'_>,
    credential: (&str, &[u8; 32]),
    active_only: bool,
    inspect: impl FnMut(Cow<'_, Run>, PlacementHistory<'_>, &[MemberPlacement], &[MemberPlacement])
    + Send,
) -> Result<Vec<MemberPlacement>, LedgerError> {
    read_placements(
        transaction,
        query,
        credential,
        active_only,
        false,
        None,
        inspect,
    )
    .await
}

pub(super) enum PlacementHistory<'a> {
    Streamed(&'a mut Vec<LedgerEvent>),
    Cached(HistoryEvents<'a>),
}

impl PlacementHistory<'_> {
    fn placement_event_id(&self, member: &MemberId) -> Option<&str> {
        match self {
            Self::Streamed(rows) => placement_event_id(rows, member),
            Self::Cached(rows) => placement_event_id_in(*rows, member),
        }
    }
}

pub(super) async fn read_directory_placements(
    transaction: &mut LedgerTransaction,
    binding: &SeatBinding,
    credential: (&str, &[u8; 32]),
    teams: &mut Vec<Run>,
) -> Result<Vec<MemberPlacement>, LedgerError> {
    let query = MemberEntryQuery {
        binding,
        team: None,
        team_name: None,
        authorize: None,
        allow_ended_coordinator: false,
        infer_task: false,
    };
    read_placements(
        transaction,
        query,
        credential,
        true,
        true,
        Some(teams),
        |_, _, _, _| {},
    )
    .await
}

async fn read_placements(
    transaction: &mut LedgerTransaction,
    mut query: MemberEntryQuery<'_>,
    (origin, digest): (&str, &[u8; 32]),
    active_only: bool,
    reuse_history: bool,
    mut directory: Option<&mut Vec<Run>>,
    mut inspect: impl FnMut(Cow<'_, Run>, PlacementHistory<'_>, &[MemberPlacement], &[MemberPlacement])
    + Send,
) -> Result<Vec<MemberPlacement>, LedgerError> {
    crate::workers::require_worker_on_connection(
        transaction.connection(),
        &query.binding.node_id,
        origin,
        digest,
    )
    .await?;
    let mut placements = Vec::new();
    let mut unpreferred = Vec::new();
    let all_active = directory.is_some();
    let short_team = query
        .team_name
        .filter(|name| azami_formation::ShortReference::parse(name.as_str()).is_some());
    if short_team.is_some() {
        query.team_name = None;
    }
    let mut project = |run: Cow<'_, Run>, history: PlacementHistory<'_>| {
        if short_team.is_some_and(|selector| !selector.matches_selector(run.id(), run.name())) {
            return Ok(());
        }
        let preferred_start = placements.len();
        let other_start = unpreferred.len();
        for role in run.effective_roles() {
            if run.is_ended()
                && !(query.allow_ended_coordinator
                    && role.id == run.start_facts().definition.coordinator)
            {
                continue;
            }
            if let Some(member) = run.occupant(&role.id)
                && run.seat_binding(member) == Some(query.binding)
            {
                let event_id = history
                    .placement_event_id(member)
                    .ok_or(LedgerError::InvalidEvent)?
                    .to_owned();
                let selected = match query.authorize {
                    Some(MemberEntryAuthorization::Require(authorize))
                        if !authorize(&run, member, &role.id) =>
                    {
                        continue;
                    }
                    Some(MemberEntryAuthorization::Prefer(authorize))
                        if !authorize(&run, member, &role.id) =>
                    {
                        &mut unpreferred
                    }
                    _ => &mut placements,
                };
                let placement = MemberPlacement {
                    seat: ActiveMemberSeat {
                        run: run.id().clone(),
                        team_name: run.name().cloned(),
                        member: member.clone(),
                        role: role.id.clone(),
                    },
                    event_id,
                    ended: run.is_ended(),
                    inferred_task: query.infer_task.then(|| {
                        match run.unique_open_task_for(member) {
                            Ok(Some(task)) => MemberTaskSelection::One(task.clone()),
                            Ok(None) => MemberTaskSelection::None,
                            Err(_) => MemberTaskSelection::Ambiguous(
                                run.open_tasks_for(member)
                                    .into_iter()
                                    .take(5)
                                    .cloned()
                                    .collect(),
                            ),
                        }
                    }),
                };
                selected.push(placement);
            }
        }
        let preferred = &placements[preferred_start..];
        let other = &unpreferred[other_start..];
        if let Some(teams) = directory.as_deref_mut() {
            teams.push(run.into_owned());
        } else if !preferred.is_empty() || !other.is_empty() {
            inspect(run, history, preferred, other);
        }
        Ok(())
    };
    if all_active || (active_only && query.team.is_none() && query.team_name.is_none()) {
        let cache = transaction.committed_histories.clone();
        let teams = directory_snapshots(
            transaction.connection(),
            (!all_active).then_some(query.binding),
        )
        .await?;
        for (team, through) in teams {
            cache
                .read_snapshot(transaction, &RunId(team), Some(through), |run, rows| {
                    project(Cow::Borrowed(run), PlacementHistory::Cached(rows))
                })
                .await?;
        }
    } else if !all_active
        && transaction.writer_history.is_some()
        && let Some(team) = query.team
        && query.team_name.is_none()
    {
        let history = transaction.current_writer_history(team).await?;
        if let Some(run) = history.run.as_deref()
            && !(active_only && run.is_ended())
        {
            project(
                Cow::Borrowed(run),
                PlacementHistory::Cached(history.events()),
            )?;
        }
    } else if reuse_history {
        let cache = transaction.committed_histories.clone();
        if let Some(team) = query.team
            && query.team_name.is_none()
        {
            cache
                .read_optional_snapshot(transaction, team, None, |run, rows| {
                    if active_only && run.is_ended() {
                        return Ok(());
                    }
                    project(Cow::Borrowed(run), PlacementHistory::Cached(rows))
                })
                .await?;
        } else {
            let teams = if query.team_name.is_some() {
                named_snapshot_candidates(transaction.connection(), query.team, query.team_name)
                    .await?
            } else if query.allow_ended_coordinator {
                super::enrolled_seats::binding_snapshot_candidates(
                    transaction.connection(),
                    query.binding,
                )
                .await?
            } else {
                directory_snapshots(transaction.connection(), Some(query.binding)).await?
            };
            for (team, through) in teams {
                cache
                    .read_snapshot(transaction, &RunId(team), Some(through), |run, rows| {
                        project(Cow::Borrowed(run), PlacementHistory::Cached(rows))
                    })
                    .await?;
            }
        }
    } else {
        let visit = |history: &mut Vec<LedgerEvent>| {
            let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
            #[cfg(test)]
            super::messages::tests::record_replay(history.len());
            let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
            project(Cow::Owned(run), PlacementHistory::Streamed(history))
        };
        let connection = transaction.connection();
        visit_member_histories(
            connection,
            query.binding,
            query.team,
            query.team_name,
            active_only
                || (query.team.is_none()
                    && query.team_name.is_none()
                    && !query.allow_ended_coordinator),
            visit,
        )
        .await?;
    }
    if placements.is_empty()
        || placements.first().is_some_and(|first| {
            placements
                .iter()
                .chain(&unpreferred)
                .all(|placement| placement.seat.run == first.seat.run)
        })
    {
        placements.append(&mut unpreferred);
    }
    placements
        .sort_by(|a, b| (&a.seat.run.0, &a.seat.member.0).cmp(&(&b.seat.run.0, &b.seat.member.0)));
    Ok(placements)
}

async fn named_snapshot_candidates(
    connection: LedgerConnection<'_>,
    team: Option<&RunId>,
    name: Option<&azami_formation::TeamName>,
) -> Result<Vec<(String, i64)>, LedgerError> {
    const SQL: &str = "SELECT active.run_id,
        (SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = active.run_id)
        FROM azami_active_team_names active
        WHERE ($1 IS NULL OR active.run_id = $1) AND active.name = $2
        ORDER BY active.run_id";
    macro_rules! fetch {
        ($conn:expr) => {
            sqlx::query_as(SQL)
                .bind(team.map(|id| id.0.as_str()))
                .bind(name.map(azami_formation::TeamName::as_str))
                .fetch_all($conn)
                .await
        };
    }
    match connection {
        LedgerConnection::Sqlite(connection) => fetch!(connection),
        LedgerConnection::Postgres(connection) => fetch!(connection),
    }
    .map_err(|_| LedgerError::Read)
}

pub(super) async fn directory_snapshots(
    connection: LedgerConnection<'_>,
    binding: Option<&SeatBinding>,
) -> Result<Vec<(String, i64)>, LedgerError> {
    const SEATED: &str = "SELECT seat.team_id,
        (SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = seat.team_id)
        FROM (SELECT DISTINCT team_id FROM azami_delivery_seats
            WHERE node_id = $1 AND pane_id = $2 AND session_id = $3) seat
        ORDER BY seat.team_id";
    const ACTIVE: &str = "SELECT run_id, MAX(sequence) FROM azami_ledger_events
        WHERE run_id NOT IN (SELECT run_id FROM azami_ledger_events WHERE event_type = 'run_ended')
        GROUP BY run_id ORDER BY run_id";
    macro_rules! fetch {
        ($conn:expr) => {
            if let Some(binding) = binding {
                sqlx::query_as(SEATED)
                    .bind(&binding.node_id)
                    .bind(&binding.pane_id)
                    .bind(&binding.session_id)
                    .fetch_all($conn)
                    .await
            } else {
                sqlx::query_as(ACTIVE).fetch_all($conn).await
            }
        };
    }
    match connection {
        LedgerConnection::Sqlite(connection) => fetch!(connection),
        LedgerConnection::Postgres(connection) => fetch!(connection),
    }
    .map_err(|_| LedgerError::Read)
}

/// Find the latest Event that placed a Member. Callers resolve current
/// occupancy separately through the validated Run replay.
pub fn placement_event_id<'a>(history: &'a [LedgerEvent], member: &MemberId) -> Option<&'a str> {
    placement_event_id_in(HistoryEvents::from_slice(history), member)
}

pub(super) fn placement_event_id_in<'a>(
    history: HistoryEvents<'a>,
    member: &MemberId,
) -> Option<&'a str> {
    history.iter().rev().find_map(|row| {
        let placed = match &row.entry.event.transition {
            RunTransition::ChangeSeat(
                SeatingChange::Add { member, .. } | SeatingChange::Reseat { member, .. },
            ) => member,
            RunTransition::ChangeSeat(SeatingChange::Transfer { successor, .. }) => successor,
            RunTransition::MemberRebound { member, .. } => member,
            _ => return None,
        };
        (placed == member).then_some(row.entry.event_id.as_str())
    })
}

/// Work the Server may perform synchronously under the existing writer fence.
#[derive(Clone)]
pub struct MemberWriteAdmission<'a> {
    pub query: MemberEntryQuery<'a>,
    pub credential: (&'a str, &'a [u8; 32]),
    pub consume: &'a (dyn Fn(&[MemberPlacement]) -> Result<(), LedgerError> + Sync),
    pub confirm_live: &'a (dyn Fn() -> Result<(), LedgerError> + Sync),
    /// Final authorization for a Result bound to an owned launch.
    pub commit_gate: Option<std::sync::Arc<tokio::sync::Mutex<()>>>,
    pub record_outcome: &'a (dyn Fn(MemberWriteOutcome) + Sync),
}

/// The database result, independent of whether the proof was consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberWriteOutcome {
    Committed,
    Replayed,
    RolledBack,
    CommitUnknown,
    RollbackUnconfirmed,
}

pub(super) async fn admit_member_write_in_transaction(
    transaction: &mut LedgerWriteTx,
    admission: &MemberWriteAdmission<'_>,
) -> Result<(), LedgerError> {
    let placements =
        read_member_placements(transaction, admission.query, admission.credential).await?;
    (admission.consume)(&placements)
}

impl Storage {
    /// Record a prepared report after admitting its scope inside the write.
    ///
    /// # Errors
    /// Returns the same ledger errors as an ordinary report, or an admission
    /// failure if the Server cannot consume the proof for the current scope.
    pub async fn append_prepared_member_report(
        &self,
        entry: &NewLedgerEvent,
        body: &str,
        admission: MemberWriteAdmission<'_>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_member_report_with_notification(
            entry,
            admission.query.binding,
            body,
            Some(admission),
        )
        .await
        .map(|(result, _)| result)
    }

    /// Issue a Task and register its fenced offer after admitting the write.
    ///
    /// # Errors
    /// Returns a typed authority, replay, delivery or storage failure.
    pub async fn append_prepared_task_fenced_delivery(
        &self,
        entry: &NewLedgerEvent,
        checks: super::TaskOfferChecks<'_>,
        mut reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
        admission: MemberWriteAdmission<'_>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        if !matches!(entry.event.transition, RunTransition::IssueTask { .. }) {
            return Err(LedgerError::InvalidCommand);
        }
        append_command_with_admission(
            self,
            std::slice::from_ref(entry),
            CommandWrite::BoundMember {
                expected: admission.query.binding,
                content: None,
                reserve_delivery: Some(super::DeliveryReservation {
                    reserve: &mut reserve,
                    checks,
                }),
                close_lease: None,
            },
            || Ok(()),
            Some(admission),
            None,
        )
        .await
    }
}

/// Scope checked again in the same read snapshot that supplies the data.
#[derive(Clone, Copy)]
pub struct MemberReadScope<'a> {
    pub placement: &'a MemberPlacement,
    pub binding: &'a SeatBinding,
    pub credential: (&'a str, &'a [u8; 32]),
    pub confirm_live: &'a (dyn Fn() -> Result<(), LedgerError> + Sync),
    /// For an explicitly selected Team, consume its proof in this read.
    pub proof_access: Option<MemberEntryAccess>,
}

#[cfg(test)]
async fn checked_member_read_history(
    transaction: &mut LedgerTransaction,
    run: &RunId,
    scope: MemberReadScope<'_>,
) -> Result<(Run, Vec<LedgerEvent>), LedgerError> {
    check_member_read_credential(transaction, run, scope).await?;
    let rows = read_run_events_through(transaction.connection(), run, i64::MAX)
        .await
        .map_err(|_| LedgerError::SeatBindingChanged)?;
    #[cfg(feature = "test-fixtures")]
    crate::test_fixtures::record_run_event_read(rows.len());
    let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
    let projection = Run::replay(&events).map_err(|_| LedgerError::SeatBindingChanged)?;
    check_member_read_placement(&projection, HistoryEvents::from_slice(&rows), scope)?;
    Ok((projection, rows))
}

async fn check_member_read_credential(
    transaction: &mut LedgerTransaction,
    run: &RunId,
    scope: MemberReadScope<'_>,
) -> Result<(), LedgerError> {
    let (origin, digest) = scope.credential;
    crate::workers::require_worker_on_connection(
        transaction.connection(),
        &scope.binding.node_id,
        origin,
        digest,
    )
    .await?;
    let seat = &scope.placement.seat;
    if run != &seat.run {
        return Err(LedgerError::SeatBindingChanged);
    }
    Ok(())
}

async fn inspect_member_read_history<T>(
    transaction: &mut LedgerTransaction,
    id: &RunId,
    scope: MemberReadScope<'_>,
    inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> T + Send,
) -> Result<T, LedgerError> {
    let history = member_read_snapshot(transaction, id, scope).await?;
    Ok(inspect(history.projection()?, history.events()))
}

async fn member_read_snapshot(
    transaction: &mut LedgerTransaction,
    id: &RunId,
    scope: MemberReadScope<'_>,
) -> Result<std::sync::Arc<super::writer_history::TeamHistory>, LedgerError> {
    #[cfg(feature = "test-fixtures")]
    crate::test_fixtures::record_member_read_snapshot();
    check_member_read_credential(transaction, id, scope).await?;
    let cache = transaction.committed_histories.clone();
    let history = cache
        .snapshot(transaction, id, None)
        .await
        .map_err(|error| match error {
            LedgerError::Read
            | LedgerError::InvalidEvent
            | LedgerError::UnsupportedSchemaVersion(_) => LedgerError::SeatBindingChanged,
            other => other,
        })?
        .ok_or(LedgerError::SeatBindingChanged)?;
    let run = history
        .projection()
        .map_err(|_| LedgerError::SeatBindingChanged)?;
    check_member_read_placement(run, history.events(), scope)?;
    Ok(history)
}

fn check_member_read_placement(
    projection: &Run,
    rows: HistoryEvents<'_>,
    scope: MemberReadScope<'_>,
) -> Result<(), LedgerError> {
    let seat = &scope.placement.seat;
    if projection.is_ended() != scope.placement.ended
        || projection.occupant(&seat.role) != Some(&seat.member)
        || projection.seat_binding(&seat.member) != Some(scope.binding)
        || placement_event_id_in(rows, &seat.member) != Some(scope.placement.event_id.as_str())
    {
        return Err(LedgerError::SeatBindingChanged);
    }
    if scope.proof_access.is_some()
        && if projection.is_ended() {
            seat.role != projection.start_facts().definition.coordinator
        } else {
            projection.effective_roles().any(|role| {
                role.id != seat.role
                    && projection
                        .occupant(&role.id)
                        .and_then(|member| projection.seat_binding(member))
                        == Some(scope.binding)
            })
        }
    {
        return Err(LedgerError::SeatBindingChanged);
    }
    Ok(())
}

impl Storage {
    /// Inspect a held wait's authority and committed Events in one read snapshot.
    /// # Errors
    /// Returns a read failure or rejects a changed credential, seat or observation.
    pub async fn with_member_wait_history<T: Send>(
        &self,
        id: &RunId,
        scope: MemberReadScope<'_>,
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> T + Send,
    ) -> Result<T, LedgerError> {
        let mut transaction = self.begin_ledger_history_read().await?;
        let result = inspect_member_read_history(&mut transaction.0, id, scope, |run, rows| {
            (scope.confirm_live)()?;
            Ok(inspect(run, rows))
        })
        .await
        .and_then(|result| result);
        transaction.finish(result).await
    }

    /// Inspect authorized Events using the committed prefix in the same Ledger view.
    /// # Errors
    /// Returns a storage or current authority failure.
    pub async fn with_member_read_history<T: Send>(
        &self,
        id: &RunId,
        scope: MemberReadScope<'_>,
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> T + Send,
    ) -> Result<T, LedgerError> {
        let mut transaction = if scope
            .proof_access
            .is_some_and(MemberEntryAccess::uses_writer)
        {
            crate::ledger::ledger_write!(self).await?.0
        } else {
            self.begin_ledger_history_read().await?.0
        };
        let result = member_read_snapshot(&mut transaction, id, scope)
            .await
            .and_then(|history| {
                (scope.confirm_live)()?;
                Ok(history)
            });
        let history = transaction
            .finish(result.map_err(|error| match error {
                LedgerError::SeatBindingChanged | LedgerError::WorkerCredentialRejected
                    if scope.proof_access.is_some() =>
                {
                    LedgerError::FormationPreparationRejected
                }
                error => error,
            }))
            .await?;
        // The proof is consumed under the fence. Project the immutable
        // snapshot only after releasing the writer and its connection.
        Ok(inspect(history.projection()?, history.events()))
    }

    /// Inspect the visible Team projection and Events without copying retained Events.
    /// # Errors
    /// Returns a storage or Event validation failure.
    pub async fn with_run_history<T: Send>(
        &self,
        id: &RunId,
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> T + Send,
    ) -> Result<Option<T>, LedgerError> {
        let mut transaction = self.begin_ledger_history_read().await?;
        let result = self
            .writer_histories
            .read_optional_snapshot(&mut transaction.0, id, None, |run, rows| {
                Ok(inspect(run, rows))
            })
            .await;
        transaction.finish(result).await
    }

    /// Read a Member placement and the Team history used to validate it.
    ///
    /// # Errors
    /// Returns an error if the Team history cannot be read or replayed.
    pub async fn read_member_placement_snapshot(
        &self,
        run: &RunId,
        member: &MemberId,
    ) -> Result<Option<(Run, i64, String)>, LedgerError> {
        Ok(self
            .with_run_history(run, |run, events| {
                Some((
                    run.clone(),
                    events.iter().next_back()?.sequence,
                    placement_event_id_in(events, member)?.to_owned(),
                ))
            })
            .await?
            .flatten())
    }

    /// Read current authority and events from one storage snapshot.
    ///
    /// # Errors
    /// Returns a read failure or a rejected registration, seat or observation.
    #[cfg(test)]
    pub async fn read_member_entry_history(
        &self,
        run: &RunId,
        scope: MemberReadScope<'_>,
    ) -> Result<(Run, Vec<LedgerEvent>), LedgerError> {
        let mut transaction = if scope
            .proof_access
            .is_some_and(MemberEntryAccess::uses_writer)
        {
            crate::ledger::ledger_write!(self).await?.0
        } else {
            self.begin_ledger_read().await?.0
        };
        let result = checked_member_read_history(&mut transaction, run, scope)
            .await
            .and_then(|history| {
                (scope.confirm_live)()?;
                Ok(history)
            });
        transaction
            .finish(result.map_err(|error| match error {
                LedgerError::SeatBindingChanged | LedgerError::WorkerCredentialRejected
                    if scope.proof_access.is_some() =>
                {
                    LedgerError::FormationPreparationRejected
                }
                error => error,
            }))
            .await
    }

    /// Fetch retained Report bodies only while the current view still permits the read.
    ///
    /// # Errors
    /// Returns a read or authority failure without exposing any body.
    pub async fn read_member_entry_report_bodies(
        &self,
        run: &RunId,
        sequences: &[i64],
        scope: MemberReadScope<'_>,
        authorize: impl FnOnce(&Run) -> Result<(), LedgerError> + Send,
    ) -> Result<std::collections::BTreeMap<i64, String>, LedgerError> {
        if sequences.is_empty() {
            return Ok(std::collections::BTreeMap::new());
        }
        let mut transaction = self.begin_ledger_history_read().await?;
        let result = async {
            inspect_member_read_history(&mut transaction.0, run, scope, |current, _| {
                authorize(current)
            })
            .await??;
            let cutoff = report_content::retention_cutoff().ok_or(LedgerError::Read)?;
            let bodies =
                report_content::read_bodies(transaction.connection(), run, sequences, cutoff)
                    .await?;
            (scope.confirm_live)()?;
            Ok(bodies)
        }
        .await;
        transaction.finish(result).await
    }

    /// Select authorized Report metadata and read retained bodies in one Ledger view.
    ///
    /// # Errors
    /// Returns a Ledger or placement error, or the caller's selection error.
    pub async fn with_report_bodies_history<T: Send, E: Send>(
        &self,
        id: &RunId,
        scope: Option<MemberReadScope<'_>>,
        select: impl FnOnce(&Run, HistoryEvents<'_>) -> Result<(T, Vec<i64>), E> + Send,
    ) -> Result<Option<Result<(T, std::collections::BTreeMap<i64, String>), E>>, LedgerError> {
        let mut tx = if scope
            .and_then(|scope| scope.proof_access)
            .is_some_and(MemberEntryAccess::uses_writer)
        {
            crate::ledger::ledger_write!(self).await?.0
        } else {
            self.begin_ledger_history_read().await?.0
        };
        let result = async {
            let history = if let Some(scope) = scope {
                member_read_snapshot(&mut tx, id, scope).await?
            } else {
                let Some(history) = self.writer_histories.snapshot(&mut tx, id, None).await? else {
                    return Ok(None);
                };
                history
            };
            let selected = select(history.projection()?, history.events());
            let outcome = match selected {
                Ok((page, sequences)) => {
                    let bodies = if sequences.is_empty() {
                        std::collections::BTreeMap::new()
                    } else {
                        let cutoff = report_content::retention_cutoff().ok_or(LedgerError::Read)?;
                        report_content::read_bodies(tx.connection(), id, &sequences, cutoff).await?
                    };
                    if let Some(scope) = scope {
                        (scope.confirm_live)()?;
                    }
                    Ok((page, bodies))
                }
                Err(error) => {
                    if let Some(scope) = scope {
                        (scope.confirm_live)()?;
                    }
                    Err(error)
                }
            };
            Ok(Some(outcome))
        }
        .await;
        tx.finish(result.map_err(|error| match error {
            LedgerError::SeatBindingChanged | LedgerError::WorkerCredentialRejected
                if scope.is_some_and(|scope| scope.proof_access.is_some()) =>
            {
                LedgerError::FormationPreparationRejected
            }
            error => error,
        }))
        .await
    }
}

/// Resolve Team status by ID or by name in an Operator namespace.
pub enum StatusHistoryTarget<'a> {
    Team(&'a RunId, Option<MemberReadScope<'a>>),
    OperatorName(&'a str, &'a azami_formation::TeamName),
}

#[cfg(test)]
tokio::task_local! {
    pub(super) static STATUS_NOTICE_READ: std::cell::RefCell<Option<(
        tokio::sync::oneshot::Sender<()>,
        tokio::sync::oneshot::Receiver<()>,
    )>>;
}

impl Storage {
    /// Build authorized Team status and read its notice facts in the same Ledger view.
    ///
    /// # Errors
    /// Returns a Ledger or placement error, or the caller's inspection error.
    pub async fn with_status_history<T: Send, E: Send>(
        &self,
        target: StatusHistoryTarget<'_>,
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> Result<(T, bool), E> + Send,
    ) -> Result<Option<Result<(T, Vec<messages::WindowNoticeStatus>), E>>, LedgerError> {
        let scope = match target {
            StatusHistoryTarget::Team(_, scope) => scope,
            StatusHistoryTarget::OperatorName(..) => None,
        };
        let mut tx = if scope
            .and_then(|scope| scope.proof_access)
            .is_some_and(MemberEntryAccess::uses_writer)
        {
            crate::ledger::ledger_write!(self).await?.0
        } else {
            self.begin_ledger_history_read().await?.0
        };
        let result = async {
            let (run_id, ended, inspected) = match target {
                StatusHistoryTarget::Team(id, scope) => {
                    let history = if let Some(scope) = scope {
                        let history = member_read_snapshot(&mut tx, id, scope).await?;
                        (scope.confirm_live)()?;
                        history
                    } else {
                        let Some(history) =
                            self.writer_histories.snapshot(&mut tx, id, None).await?
                        else {
                            return Ok(None);
                        };
                        history
                    };
                    let run = history.projection()?;
                    (id.clone(), run.is_ended(), inspect(run, history.events()))
                }
                StatusHistoryTarget::OperatorName(operator, name) => {
                    let Some((_, rows)) =
                        team_names::active_team_by_name(tx.connection(), operator, name).await?
                    else {
                        return Ok(None);
                    };
                    let run = team_names::projection(&rows)?;
                    if run.is_ended()
                        || run.operator_id() != Some(operator)
                        || run.name() != Some(name)
                    {
                        return Ok(None);
                    }
                    (
                        run.id().clone(),
                        false,
                        inspect(&run, HistoryEvents::from_slice(&rows)),
                    )
                }
            };
            let (output, show_notices) = match inspected {
                Ok(value) => value,
                Err(error) => return Ok(Some(Err(error))),
            };
            let notices = if show_notices {
                #[cfg(test)]
                if let Ok(Some((ready, resume))) =
                    STATUS_NOTICE_READ.try_with(|gate| gate.borrow_mut().take())
                {
                    let _ = ready.send(());
                    let _ = resume.await;
                }
                messages::direct::read_window_notice_status(&mut tx, &run_id, ended).await?
            } else {
                Vec::new()
            };
            Ok(Some(Ok((output, notices))))
        }
        .await;
        tx.finish(result.map_err(|error| match error {
            LedgerError::SeatBindingChanged | LedgerError::WorkerCredentialRejected
                if scope.is_some_and(|scope| scope.proof_access.is_some()) =>
            {
                LedgerError::FormationPreparationRejected
            }
            error => error,
        }))
        .await
    }
}

/// A committed command whose author has a current eligible seat.
pub enum RecordedMemberCommand {
    Create {
        task: azami_formation::Task,
        role_alias: Option<RoleId>,
    },
    Rebind {
        member: MemberId,
        destination: SeatBinding,
        outcome: Box<super::rebind::RebindOutcome>,
    },
    Report {
        report_id: azami_formation::ReportId,
        task: TaskId,
        kind: azami_formation::ReportKind,
        body_sha256: [u8; 32],
    },
    TeamClose,
    TaskClose {
        task: TaskId,
    },
}

impl Storage {
    /// Recover a committed command for its current seated author without inferring a target.
    ///
    /// # Errors
    /// Returns a durable authority or ledger failure. A failed lookup before
    /// the author can be verified returns `LedgerError::CommitUnknown`.
    pub async fn with_member_command_reconciliation<T: Send>(
        &self,
        query: MemberEntryQuery<'_>,
        (origin, digest): (&str, &[u8; 32]),
        command: &str,
        task_recipient: Option<&str>,
        confirm: impl FnOnce(Option<(MemberPlacement, RecordedMemberCommand)>) -> Result<T, LedgerError>
        + Send,
    ) -> Result<T, LedgerError> {
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker(
                &mut transaction,
                &query.binding.node_id,
                origin,
                digest,
            )
            .await?;
            // The lookup can encounter unreadable history before checking the seat.
            let recorded =
                committed_member_command(&mut transaction, query, command, task_recipient)
                    .await
                    .map_err(|_| LedgerError::CommitUnknown)?;
            confirm(recorded)
        }
        .await;
        transaction.finish(result).await
    }
}

async fn committed_member_command(
    transaction: &mut LedgerWriteTx,
    query: MemberEntryQuery<'_>,
    command: &str,
    task_recipient: Option<&str>,
) -> Result<Option<(MemberPlacement, RecordedMemberCommand)>, LedgerError> {
    let Some(range) = recorded_range(transaction.connection(), command).await? else {
        return Ok(None);
    };
    let team = RunId(range.run_id);
    if query.team.is_some_and(|requested| requested != &team) {
        return Ok(None);
    }
    let rows = read_run_events_through(transaction.connection(), &team, i64::MAX).await?;
    let Ok(index) = rows.binary_search_by_key(&range.first_sequence, |row| row.sequence) else {
        return Ok(None);
    };
    let projection = Run::replay(
        &rows
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>(),
    )
    .map_err(|_| LedgerError::InvalidEvent)?;
    if query
        .team_name
        .is_some_and(|name| !name.matches_selector(&team, projection.name()))
    {
        return Ok(None);
    }
    let row = &rows[index];
    let (Some(member), Some(role)) = (&row.entry.actor.member, &row.entry.actor.role) else {
        return Ok(None);
    };
    let closed_here = projection.is_ended()
        && matches!(row.entry.event.transition, RunTransition::End)
        && (query.team == Some(&team) || query.team_name.is_some())
        && role == &projection.start_facts().definition.coordinator;
    if (projection.is_ended() && !closed_here)
        || projection.occupant(role) != Some(member)
        || projection.seat_binding(member) != Some(query.binding)
        || row.entry.command_id.as_deref() != Some(command)
    {
        return Ok(None);
    }
    let placement = MemberPlacement {
        seat: ActiveMemberSeat {
            run: team,
            team_name: projection.name().cloned(),
            member: member.clone(),
            role: role.clone(),
        },
        event_id: placement_event_id(&rows, member)
            .ok_or(LedgerError::InvalidEvent)?
            .to_owned(),
        ended: closed_here,
        inferred_task: None,
    };
    let record = match &row.entry.event.transition {
        RunTransition::End if closed_here => RecordedMemberCommand::TeamClose,
        RunTransition::CloseTask { by, task } if by == &placement.seat.member => {
            RecordedMemberCommand::TaskClose { task: task.clone() }
        }
        RunTransition::IssueTask { by, task } if by == &placement.seat.member => {
            let expected_delivery = DeliveryId(format!("delivery:{command}"));
            // A legacy issue-only command can leave a Task without the Delivery
            // required by create. Verify the original command's registration.
            let registered = rows.get(index + 1).is_some_and(|registration| {
                registration.sequence <= range.last_sequence
                    && registration.entry.command_id.as_deref() == Some(command)
                    && registration.entry.causation_id.as_deref()
                        == Some(row.entry.event_id.as_str())
                    && matches!(
                        &registration.entry.event.transition,
                        RunTransition::RegisterDelivery { delivery, task: delivered, .. }
                            if delivery == &expected_delivery && delivered == &task.id
                    )
            });
            if !registered {
                return Ok(None);
            }
            let role_alias = if let Some(selector) = task_recipient.filter(|selector| {
                let (value, exact) = azami_formation::split_member_selector(selector);
                !exact && value != task.member.0
            }) {
                let original = Run::replay(
                    &rows[..index]
                        .iter()
                        .map(|row| row.entry.event.clone())
                        .collect::<Vec<_>>(),
                )
                .map_err(|_| LedgerError::InvalidEvent)?;
                (original.select_seated_member(selector) == Some(&task.member))
                    .then(|| RoleId(selector.to_owned()))
            } else {
                None
            };
            RecordedMemberCommand::Create {
                task: task.clone(),
                role_alias,
            }
        }
        RunTransition::RecordReport { task, report }
            if report.by == placement.seat.member
                && range.first_sequence == range.last_sequence =>
        {
            let Some(digest) = &row.report_body_digest else {
                return Ok(None);
            };
            let mut body_sha256 = [0; 32];
            hex::decode_to_slice(digest, &mut body_sha256)
                .map_err(|_| LedgerError::InvalidEvent)?;
            RecordedMemberCommand::Report {
                task: task.clone(),
                report_id: report.id.clone(),
                kind: report.kind,
                body_sha256,
            }
        }
        RunTransition::MemberRebound {
            member,
            coordinator_placement,
            destination,
            administrator_recovery: false,
            ..
        } if coordinator_placement == &placement.event_id
            && role == &projection.start_facts().definition.coordinator =>
        {
            RecordedMemberCommand::Rebind {
                member: member.clone(),
                destination: destination.clone(),
                outcome: Box::new(super::rebind::rebind_outcome(
                    &rows,
                    index,
                    range.last_sequence,
                )?),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some((placement, record)))
}

pub(super) async fn task_reference_candidates(
    transaction: &mut LedgerTransaction,
    reference: azami_formation::ShortReference,
) -> Result<Vec<(String, String)>, LedgerError> {
    let low = format!("task:assign-{reference}");
    let high = format!("{low}g");
    let connection = transaction.connection();
    let (key, suffix_filter) = match &connection {
        LedgerConnection::Sqlite(_) => (
            "assignment_id COLLATE BINARY",
            "substr(assignment_id, 13) NOT GLOB '*[^0-9a-f]*'",
        ),
        LedgerConnection::Postgres(_) => (
            "assignment_id COLLATE \"C\"",
            "substring(assignment_id from 13) !~ '[^0-9a-f]'",
        ),
    };
    let sql = format!(
        "SELECT DISTINCT {key} AS task_id, run_id FROM azami_ledger_events
         WHERE event_type = 'assignment_issued' AND assignment_id IS NOT NULL
           AND {key} >= $1 AND {key} < $2 AND length(assignment_id) = 44 AND {suffix_filter}
         ORDER BY task_id, run_id LIMIT 2"
    );
    match connection {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(&low)
                .bind(&high)
                .fetch_all(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(&low)
                .bind(&high)
                .fetch_all(conn)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)
}
