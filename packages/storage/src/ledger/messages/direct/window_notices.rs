use super::*;

pub(super) const PREFIX: &str = "window-task-notice:";

pub type WindowTaskNoticeRenderer =
    fn(Option<&str>, &RunId, &MemberId, usize, &[&azami_formation::TaskId]) -> Option<String>;

/// Committed recipients and whether a later observation should retry the loss.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct WindowTaskNoticeBatch {
    pub recipients: Vec<MessageEndpoint>,
    pub retry_needed: bool,
}

enum NoticeAddress {
    Addressed(MessageEndpoint),
    AtCapacity,
    Skipped,
}

#[derive(Debug, PartialEq, Eq)]
pub struct WindowNoticeStatus {
    pub notice_id: String,
    pub member_id: Option<String>,
    pub task_count: Option<u64>,
    pub task_ids: Vec<String>,
    pub state: String,
    pub observed_ms: i64,
}

#[derive(sqlx::FromRow)]
struct PendingNotice {
    command_id: String,
    member_id: String,
    observed_ms: i64,
    task_count: i64,
    task_ids: String,
}

fn readable_history<T>(
    team: &RunId,
    history: Result<T, LedgerError>,
) -> Result<Option<T>, LedgerError> {
    match history {
        Ok(history) => Ok(Some(history)),
        Err(error @ (LedgerError::InvalidEvent | LedgerError::UnsupportedSchemaVersion(_))) => {
            tracing::debug!(team_id = %team.0, reason = error.code(), "Skipping unreadable Team during window notice delivery");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

async fn address(
    tx: &mut LedgerWriteTx,
    run: &Run,
    coordinator: &MemberId,
    notice: &PendingNotice,
    now: i64,
    render: WindowTaskNoticeRenderer,
) -> Result<NoticeAddress, MessageError> {
    let member = MemberId(notice.member_id.clone());
    let tasks: Vec<_> = serde_json::from_str::<Vec<String>>(&notice.task_ids)
        .map_err(|_| MessageError::InvalidRecord)?
        .into_iter()
        .map(azami_formation::TaskId)
        .collect();
    let task_count = usize::try_from(notice.task_count).map_err(|_| MessageError::InvalidRecord)?;
    let Some(owner) = run.operator_id() else {
        return Ok(NoticeAddress::Skipped);
    };
    let Some(body) = render(
        run.communication_tag(),
        run.id(),
        &member,
        task_count,
        &tasks.iter().collect::<Vec<_>>(),
    ) else {
        return Ok(NoticeAddress::Skipped);
    };
    validate_message_body(body.as_bytes())?;
    let command = &notice.command_id;
    let recipient = MessageEndpoint {
        team: run.id().clone(),
        member: coordinator.clone(),
    };
    let event = NewLedgerEvent {
        event_id: message_id(command),
        occurred_at: now,
        source_at: Some(notice.observed_ms),
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(command.clone()),
        causation_id: None,
        event: RunEvent {
            run: recipient.team.clone(),
            transition: RunTransition::RecordOperatorMessage {
                operator_id: owner.into(),
            },
        },
    };
    let actor = SeatingActor::Operator {
        operator_id: owner.into(),
    };
    message_savepoint(tx, "SAVEPOINT window_notice").await?;
    let recorded = record_message(
        tx,
        &event,
        Some(&actor),
        MessageRecord {
            command,
            now,
            sender: SenderColumns {
                team: "",
                member: "",
                operator: Some(owner),
            },
            recipient: &recipient,
            encoded: "{}",
            body: body.as_bytes(),
        },
    )
    .await;
    if recorded == Err(MessageError::Capacity) {
        // The shared body budget may have been charged before the mailbox filled.
        tx.0.rollback_to_savepoint("ROLLBACK TO SAVEPOINT window_notice")
            .await
            .map_err(|_| MessageError::CommitUnknown)?;
        message_savepoint(tx, "RELEASE SAVEPOINT window_notice").await?;
        return Ok(NoticeAddress::AtCapacity);
    }
    let sequence = recorded?;
    message_savepoint(tx, "RELEASE SAVEPOINT window_notice").await?;
    register(tx, sequence, command, &recipient).await?;
    if notice.observed_ms < now {
        execute!(tx, |conn| {
            sqlx::query("UPDATE azami_messages SET expires_ms = $1 WHERE sequence = $2")
                .bind(notice.observed_ms + BODY_MS)
                .bind(sequence)
                .execute(conn)
        })?;
    }
    Ok(NoticeAddress::Addressed(recipient))
}

impl Storage {
    /// Record one loss per current seating, keeping a pending fact if there is no recipient.
    ///
    /// # Errors
    /// Returns a storage or Message validation error.
    pub async fn record_window_task_notices<G: Send>(
        &self,
        node: &str,
        window: &str,
        confirm_absent: impl Future<Output = Option<G>> + Send,
        render: WindowTaskNoticeRenderer,
    ) -> Result<WindowTaskNoticeBatch, MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let mut observation = None;
        let result = async {
            let seats = query!(&mut tx, |conn| {
                sqlx::query_as::<_, (String, String, String)>(
                    "SELECT team_id, member_id, placement_event_id FROM azami_delivery_seats
                     WHERE node_id = $1 AND window_id = $2",
                )
                .bind(node)
                .bind(window)
                .fetch_all(conn)
            })?;
            if seats.is_empty() {
                return Ok(WindowTaskNoticeBatch::default());
            }
            observation = confirm_absent.await;
            if observation.is_none() {
                return Ok(WindowTaskNoticeBatch::default());
            }
            let mut batch = WindowTaskNoticeBatch::default();
            for (team, member, placement) in seats {
                let team = RunId(team);
                let member = MemberId(member);
                let Some(history) = readable_history(&team, tx.0.current_writer_history(&team).await)?
                else {
                    continue;
                };
                let Some(run) = history.run.as_deref() else {
                    continue;
                };
                let tasks = run.open_tasks_for(&member);
                if run.is_ended() || tasks.is_empty() {
                    continue;
                }
                let mut digest = Sha256::new();
                for part in [&team.0, &member.0, &placement, window] {
                    digest.update((part.len() as u64).to_be_bytes());
                    digest.update(part.as_bytes());
                }
                let command_id = format!("{PREFIX}{}", hex::encode(digest.finalize()));
                if recorded_range(tx.connection(), &command_id)
                    .await?
                    .is_some()
                {
                    let existing = query!(&mut tx, |conn| {
                        sqlx::query_scalar::<_, String>(
                            "SELECT member_id FROM azami_direct_deliveries
                             WHERE delivery_id = $1 AND state = 'waiting'",
                        )
                        .bind(format!("delivery:{}", message_id(&command_id)))
                        .fetch_optional(conn)
                    })?;
                    if let Some(existing) = existing {
                        batch.recipients.push(MessageEndpoint {
                            team,
                            member: MemberId(existing),
                        });
                    }
                    continue;
                }
                let pending = query!(&mut tx, |conn| {
                    sqlx::query_scalar::<_, String>(
                        "SELECT command_id FROM azami_pending_window_notices WHERE command_id = $1",
                    )
                    .bind(&command_id)
                    .fetch_optional(conn)
                })?;
                if pending.is_some() {
                    continue;
                }
                let now = database_time_ms(&mut tx).await?;
                let notice = PendingNotice {
                    command_id,
                    member_id: member.0,
                    observed_ms: now,
                    task_count: i64::try_from(tasks.len()).map_err(|_| MessageError::InvalidRecord)?,
                    task_ids: serde_json::to_string(
                        &tasks.iter().take(5).map(|task| &task.0).collect::<Vec<_>>(),
                    )
                    .map_err(|_| MessageError::InvalidRecord)?,
                };
                if let Some(coordinator) = seated_coordinator(run) {
                    match address(&mut tx, run, coordinator, &notice, now, render).await? {
                        NoticeAddress::Addressed(recipient) => batch.recipients.push(recipient),
                        NoticeAddress::AtCapacity => batch.retry_needed = true,
                        NoticeAddress::Skipped => {}
                    }
                } else {
                    let reason = if run.occupant(&run.start_facts().definition.coordinator).is_some() {
                        "waiting_for_placement"
                    } else {
                        "waiting_for_coordinator"
                    };
                    execute!(&mut tx, |conn| {
                        sqlx::query(
                            "INSERT INTO azami_pending_window_notices
                            (command_id, team_id, member_id, observed_ms, task_count, task_ids, reason)
                            VALUES ($1, $2, $3, $4, $5, $6, $7)",
                        )
                        .bind(&notice.command_id)
                        .bind(&team.0)
                        .bind(&notice.member_id)
                        .bind(notice.observed_ms)
                        .bind(notice.task_count)
                        .bind(&notice.task_ids)
                        .bind(reason)
                        .execute(conn)
                    })?;
                }
            }
            Ok(batch)
        }
        .await;
        let batch = finish(tx, result, true).await?;
        #[cfg(any(test, feature = "test-fixtures"))]
        if !batch.recipients.is_empty()
            && self
                .lose_prepared_commit_ack
                .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            return Err(MessageError::CommitUnknown);
        }
        Ok(batch)
    }

    /// Resume pending notices for Teams seated at this observed placement.
    ///
    /// # Errors
    /// Returns a storage or Message validation error.
    pub async fn address_pending_window_notices(
        &self,
        node: &str,
        pane: Option<&str>,
        render: WindowTaskNoticeRenderer,
    ) -> Result<Vec<MessageEndpoint>, MessageError> {
        let cutoff =
            crate::ledger::report_content::retention_cutoff().ok_or(MessageError::InvalidRecord)?;
        let mut read = self.begin_ledger_read().await?;
        let teams = query!(&mut read, |conn| {
            sqlx::query_scalar::<_, String>(
                "SELECT DISTINCT s.team_id FROM azami_delivery_seats s
                 WHERE s.node_id = $1 AND (CAST($2 AS TEXT) IS NULL OR s.pane_id = $2)
                   AND EXISTS (SELECT 1 FROM azami_pending_window_notices n
                        WHERE n.team_id = s.team_id AND n.observed_ms > $3)",
            )
            .bind(node)
            .bind(pane)
            .bind(cutoff)
            .fetch_all(conn)
        });
        let teams = read.finish(teams.map_err(|_| LedgerError::Read)).await?;
        // Warm only the committed histories for potential recipients before taking
        // the writer. Ordinary Member seats on this Node do not prove eligibility.
        let mut ready = Vec::new();
        for team in teams.into_iter().map(RunId) {
            let eligible = self
                .with_run_history(&team, |run, _| coordinator_at(run, node, pane).is_some())
                .await;
            if readable_history(&team, eligible)?.flatten() == Some(true) {
                ready.push(team);
            }
        }
        if ready.is_empty() {
            return Ok(Vec::new());
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let now = database_time_ms(&mut tx).await?;
            let mut recipients = Vec::new();
            for team in ready {
                let history = self.writer_histories.snapshot(&mut tx.0, &team, None).await;
                let Some(history) = readable_history(&team, history)?.flatten() else {
                    continue;
                };
                let Some(run) = readable_history(&team, history.projection())? else {
                    continue;
                };
                let Some(coordinator) = coordinator_at(run, node, pane) else {
                    continue;
                };
                let pending = query!(&mut tx, |conn| {
                    sqlx::query_as::<_, PendingNotice>(
                        "SELECT command_id, member_id, observed_ms, task_count, task_ids
                         FROM azami_pending_window_notices WHERE team_id = $1 AND observed_ms > $2
                         ORDER BY observed_ms, command_id",
                    )
                    .bind(&team.0)
                    .bind(now - BODY_MS)
                    .fetch_all(conn)
                })?;
                let mut addressed = None;
                for notice in pending {
                    if let NoticeAddress::Addressed(recipient) =
                        address(&mut tx, run, coordinator, &notice, now, render).await?
                    {
                        addressed = Some(recipient);
                        execute!(&mut tx, |conn| {
                            sqlx::query(
                                "DELETE FROM azami_pending_window_notices WHERE command_id = $1",
                            )
                            .bind(&notice.command_id)
                            .execute(conn)
                        })?;
                    }
                }
                recipients.extend(addressed);
            }
            Ok(recipients)
        }
        .await;
        match result {
            Ok(recipients) => match finish(tx, Ok(()), true).await {
                Ok(()) => Ok(recipients),
                Err(MessageError::CommitUnknown) => {
                    Err(MessageError::DeliveryCommitUnknown(recipients))
                }
                Err(error) => Err(error),
            },
            Err(error) => finish(tx, Err(error), false).await,
        }
    }
}

fn coordinator_at<'a>(run: &'a Run, node: &str, pane: Option<&str>) -> Option<&'a MemberId> {
    let coordinator = seated_coordinator(run)?;
    let binding = run.seat_binding(coordinator)?;
    (!run.is_ended() && binding.node_id == node && pane.is_none_or(|pane| pane == binding.pane_id))
        .then_some(coordinator)
}

fn seated_coordinator(run: &Run) -> Option<&MemberId> {
    let coordinator = run.occupant(&run.start_facts().definition.coordinator)?;
    let binding = run.seat_binding(coordinator)?;
    (!binding.awaiting_session()).then_some(coordinator)
}

/// Read notice facts using the transaction that supplied the authorized Team.
pub(in crate::ledger) async fn read_window_notice_status(
    tx: &mut LedgerTransaction,
    team: &RunId,
    ended: bool,
) -> Result<Vec<WindowNoticeStatus>, LedgerError> {
    type Row = (
        String,
        Option<String>,
        Option<i64>,
        Option<String>,
        String,
        i64,
    );
    let postgres = matches!(tx.connection(), LedgerConnection::Postgres(_));
    let legacy_evidence = super::super::sent::legacy_message_evidence_joins(postgres);
    let legacy_admitted = super::super::sent::LEGACY_INPUT_ADMITTED;
    let cutoff = crate::ledger::report_content::retention_cutoff().ok_or(LedgerError::Read)?;
    let sql = format!(
        "WITH notices AS (
            SELECT n.command_id AS id, n.member_id, n.task_count, n.task_ids,
                CASE WHEN $2 THEN 'team_ended'
                     WHEN n.observed_ms <= $3 THEN 'expired_before_address'
                     ELSE n.reason END AS state,
                n.observed_ms AS observed
            FROM azami_pending_window_notices n WHERE n.team_id = $1
            UNION ALL
            SELECT m.command_id, NULL, NULL, NULL,
                CASE WHEN d.started_ms IS NOT NULL OR d.state = 'handed_off'
                           OR e.occurred_at IS NOT NULL THEN 'handed_off'
                     WHEN {legacy_admitted}
                           OR d.input_unknown = 1
                           OR (d.offer_route = 'direct' AND d.input_unknown = 0
                               AND (d.outcome_ms IS NOT NULL OR m.expires_ms <= $4))
                           THEN 'input_outcome_unknown'
                     WHEN m.expires_ms <= $4 THEN 'expired_before_input'
                     WHEN d.offer_route = 'direct' AND d.input_unknown = 0 AND d.outcome_ms IS NULL THEN 'in_flight'
                     WHEN d.reason IS NOT NULL THEN 'unavailable'
                     ELSE 'waiting_for_route' END,
                COALESCE(incident.source_at, m.accepted_ms)
            FROM azami_messages m
            JOIN azami_ledger_events incident ON incident.sequence = m.sequence
            JOIN azami_direct_deliveries d ON d.message_sequence = m.sequence
            {legacy_evidence}
            WHERE m.recipient_team = $1 AND m.command_id LIKE 'window-task-notice:%'
                AND d.kind = 'message'
        )
        SELECT id, member_id, task_count, task_ids, state, observed FROM notices
        ORDER BY observed DESC, id LIMIT 50"
    );
    let rows = query!(tx, |conn| {
        sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(&team.0)
            .bind(ended)
            .bind(cutoff)
            .bind(cutoff + BODY_MS)
            .fetch_all(conn)
    })
    .map_err(|_| LedgerError::Read)?;
    rows.into_iter()
        .map(
            |(notice_id, member_id, count, task_ids, state, observed_ms)| {
                let task_ids = task_ids
                    .map(|ids| serde_json::from_str(&ids))
                    .transpose()
                    .map_err(|_| LedgerError::InvalidEvent)?
                    .unwrap_or_default();
                Ok(WindowNoticeStatus {
                    notice_id,
                    member_id,
                    task_count: count
                        .map(u64::try_from)
                        .transpose()
                        .map_err(|_| LedgerError::InvalidEvent)?,
                    task_ids,
                    state,
                    observed_ms,
                })
            },
        )
        .collect()
}
