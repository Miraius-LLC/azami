use super::*;

/// A matching seat and the committed Event that established its placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberPlacement {
    pub seat: ActiveMemberSeat,
    pub event_id: String,
    pub ended: bool,
    pub open_tasks: Vec<TaskId>,
}

/// The acting seat selector and the limited ended-Team status exception.
#[derive(Clone, Copy)]
pub struct MemberEntryQuery<'a> {
    pub binding: &'a SeatBinding,
    pub team: Option<&'a RunId>,
    pub allow_ended_coordinator: bool,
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
        let mut transaction = self.begin_ledger_write().await?;
        let result = read_member_placements(&mut transaction, query, credential)
            .await
            .and_then(confirm);
        transaction.finish(result).await
    }
}

pub(super) async fn read_member_placements(
    transaction: &mut LedgerWriteTx,
    query: MemberEntryQuery<'_>,
    (origin, digest): (&str, &[u8; 32]),
) -> Result<Vec<MemberPlacement>, LedgerError> {
    crate::workers::require_worker(transaction, &query.binding.node_id, origin, digest).await?;
    let mut placements = Vec::new();
    visit_discovery_histories(transaction.connection(), query.team, |history| {
        let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
        for role in run.effective_roles() {
            if run.is_ended()
                && !(query.allow_ended_coordinator
                    && run.has_late_delivery_receipts()
                    && role.id == run.start_facts().definition.coordinator)
            {
                continue;
            }
            if let Some(member) = run.occupant(&role.id)
                && run.seat_binding(member) == Some(query.binding)
            {
                let event_id = placement_event_id(history, member)
                    .ok_or(LedgerError::InvalidEvent)?
                    .to_owned();
                placements.push(MemberPlacement {
                    seat: ActiveMemberSeat {
                        run: run.id().clone(),
                        member: member.clone(),
                        role: role.id.clone(),
                    },
                    event_id,
                    ended: run.is_ended(),
                    open_tasks: run.open_tasks_for(member).into_iter().cloned().collect(),
                });
            }
        }
        Ok(())
    })
    .await?;
    placements
        .sort_by(|a, b| (&a.seat.run.0, &a.seat.member.0).cmp(&(&b.seat.run.0, &b.seat.member.0)));
    Ok(placements)
}

// Occupancy is resolved by the validated Run replay. For an effective
// occupant, walk back to the last Event that installed their binding.
fn placement_event_id<'a>(history: &'a [LedgerEvent], member: &MemberId) -> Option<&'a str> {
    history.iter().rev().find_map(|row| {
        let placed = match &row.entry.event.transition {
            RunTransition::ChangeSeat(
                SeatingChange::Add { member, .. } | SeatingChange::Reseat { member, .. },
            ) => member,
            RunTransition::ChangeSeat(SeatingChange::Transfer { successor, .. }) => successor,
            _ => return None,
        };
        (placed == member).then_some(row.entry.event_id.as_str())
    })
}

/// Work the Server may perform synchronously under the existing writer fence.
pub struct MemberWriteAdmission<'a> {
    pub query: MemberEntryQuery<'a>,
    pub credential: (&'a str, &'a [u8; 32]),
    pub consume: &'a (dyn Fn(&[MemberPlacement]) -> Result<(), LedgerError> + Sync),
    pub confirm_live: &'a (dyn Fn() -> Result<(), LedgerError> + Sync),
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
        if !matches!(entry.event.transition, RunTransition::RecordReport { .. }) {
            return Err(LedgerError::InvalidCommand);
        }
        let content = ReportContent::new(entry, body)?;
        append_command_with_admission(
            self,
            std::slice::from_ref(entry),
            CommandWrite::BoundMember {
                expected: admission.query.binding,
                content: Some(content),
                reserve_delivery: None,
            },
            || Ok(()),
            Some(admission),
        )
        .await
    }

    /// Issue a Task and register its fenced offer after admitting the write.
    ///
    /// # Errors
    /// Returns a typed authority, replay, delivery or storage failure.
    pub async fn append_prepared_task_fenced_delivery(
        &self,
        entry: &NewLedgerEvent,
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
                reserve_delivery: Some(&mut reserve),
            },
            || Ok(()),
            Some(admission),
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
}

async fn checked_member_read_history(
    transaction: &mut LedgerReadTx,
    run: &RunId,
    scope: MemberReadScope<'_>,
) -> Result<(Run, Vec<LedgerEvent>), LedgerError> {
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
    let rows = read_run_events_through(transaction.connection(), run, i64::MAX).await?;
    let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
    let projection = Run::replay(&events).map_err(|_| LedgerError::SeatBindingChanged)?;
    if projection.is_ended() != scope.placement.ended
        || projection.occupant(&seat.role) != Some(&seat.member)
        || projection.seat_binding(&seat.member) != Some(scope.binding)
        || placement_event_id(&rows, &seat.member) != Some(scope.placement.event_id.as_str())
    {
        return Err(LedgerError::SeatBindingChanged);
    }
    Ok((projection, rows))
}

impl Storage {
    /// Read current authority and events from one storage snapshot.
    ///
    /// # Errors
    /// Returns a read failure or a rejected registration, seat or observation.
    pub async fn read_member_entry_history(
        &self,
        run: &RunId,
        scope: MemberReadScope<'_>,
    ) -> Result<(Run, Vec<LedgerEvent>), LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = checked_member_read_history(&mut transaction, run, scope)
            .await
            .and_then(|history| {
                (scope.confirm_live)()?;
                Ok(history)
            });
        transaction.finish(result).await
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
        let mut transaction = self.begin_ledger_read().await?;
        let result = async {
            let (current, _) = checked_member_read_history(&mut transaction, run, scope).await?;
            authorize(&current)?;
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
}

/// Facts retained for a Report even after the separately stored body expires.
pub struct RecordedMemberReport {
    pub report_id: azami_formation::ReportId,
    pub task: TaskId,
    pub kind: azami_formation::ReportKind,
    pub body_sha256: [u8; 32],
}

impl Storage {
    /// Recover a committed Report only for a current, matching seated author.
    ///
    /// # Errors
    /// Returns authority or ledger failure. Missing historical evidence
    /// returns no record and does not permit any append.
    pub async fn with_member_report_reconciliation<T: Send>(
        &self,
        query: MemberEntryQuery<'_>,
        credential: (&str, &[u8; 32]),
        command: &str,
        confirm: impl FnOnce(
            Vec<MemberPlacement>,
            Option<RecordedMemberReport>,
        ) -> Result<T, LedgerError>
        + Send,
    ) -> Result<T, LedgerError> {
        let mut transaction = self.begin_ledger_write().await?;
        let result = async {
            let placements = read_member_placements(&mut transaction, query, credential).await?;
            let report = if let [placement] = placements.as_slice() {
                committed_member_report(&mut transaction, placement, command).await?
            } else {
                None
            };
            confirm(placements, report)
        }
        .await;
        transaction.finish(result).await
    }
}

async fn committed_member_report(
    transaction: &mut LedgerWriteTx,
    placement: &MemberPlacement,
    command: &str,
) -> Result<Option<RecordedMemberReport>, LedgerError> {
    let Some(range) = recorded_range(transaction.connection(), command).await? else {
        return Ok(None);
    };
    let seat = &placement.seat;
    if range.run_id != seat.run.0 || range.first_sequence != range.last_sequence {
        return Ok(None);
    }
    let rows =
        read_run_events_through(transaction.connection(), &seat.run, range.last_sequence).await?;
    let Some(row) = rows
        .last()
        .filter(|row| row.sequence == range.first_sequence)
    else {
        return Ok(None);
    };
    let RunTransition::RecordReport { task, report } = &row.entry.event.transition else {
        return Ok(None);
    };
    if row.entry.command_id.as_deref() != Some(command)
        || row.entry.actor.member.as_ref() != Some(&seat.member)
        || row.entry.actor.role.as_ref() != Some(&seat.role)
        || report.by != seat.member
    {
        return Ok(None);
    }
    let Some(digest) = row.report_body_digest.as_ref() else {
        return Ok(None);
    };
    let mut body_sha256 = [0; 32];
    hex::decode_to_slice(digest, &mut body_sha256).map_err(|_| LedgerError::InvalidEvent)?;
    Ok(Some(RecordedMemberReport {
        report_id: report.id.clone(),
        task: task.clone(),
        kind: report.kind.clone(),
        body_sha256,
    }))
}
