//! Body-free, durable discovery and reservation for optional Message notices.
use super::*;
use azami_formation::{DeliveryReceiptStage, message::MessageEndpoint};
use serde::{Deserialize, Serialize};

/// A notice's durable status before live Worker observation is considered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageNotice {
    Pending {
        destination: SeatBinding,
        retrying: bool,
        codex_thread_missing: bool,
    },
    State(&'static str),
    Direct {
        compatibility: &'static str,
        stage: &'static str,
        detail: Option<&'static str>,
        unoffered_node: Option<String>,
        // Only a live, unresolved offer can turn this provisional unknown
        // into waiting. The pair identifies the Node and Delivery to check.
        awaiting_outcome: Option<(String, String)>,
    },
}

pub(super) const CODEX_RETRY_VERSION: i64 = 2;

pub(super) const DEADLINE_MS: i64 = 300_000;

/// Compatibility reason for expired legacy notices that can still be delivered directly.
pub const LEGACY_EXPIRED_WAITING: &str = "The Message is waiting for the recipient window.";
pub(super) const LEGACY_EXPIRED_UNCONFIRMED: &str =
    "The previous delivery route timed out before confirming input.";

/// A delivery issue selected from recorded delivery facts and legacy reasons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryIssue {
    Window,
    Checking,
    CodexAwaitingPickup,
    CodexHoldExpired,
    BodyExpired,
    LegacyTimeout,
    WaitingForWindow,
    TooLarge,
    Unconfirmed,
}

pub(super) const CODEX_PICKUP_UNCONFIRMED: &str =
    "Codex queued the delivery but its start is unconfirmed.";

impl DeliveryIssue {
    /// Interprets reasons persisted or returned by older senders.
    pub fn from_legacy_reason(reason: &str) -> Option<Self> {
        Some(match reason {
            "The recipient's seated window is no longer available."
            | "The recipient's seat changed before delivery was confirmed."
            | "The recipient's window changed before input."
            | "The Worker could not identify the recipient's current window."
            | "The previous delivery route found a different conversation."
            | "The previous delivery route could not verify the recipient's conversation."
            | "The previous delivery route could no longer verify the recipient's seat."
            | "The recipient's Codex conversation could not be verified." => Self::Window,
            "Codex is still working in the recipient's thread. The Worker will check again."
            | "Codex was idle and the Worker will check again before resending."
            | "Codex could not confirm delivery. The Worker will check after reconnecting."
            | "Could not confirm input while the Codex endpoint was unavailable."
            | "Delivery cannot be checked until the recipient's Worker is updated."
            | "legacy_pending"
            | "awaiting_first_turn" => Self::Checking,
            CODEX_PICKUP_UNCONFIRMED => Self::CodexAwaitingPickup,
            messages::CODEX_HOLD_EXPIRED => Self::CodexHoldExpired,
            messages::DELIVERY_BODY_EXPIRED => Self::BodyExpired,
            LEGACY_EXPIRED_UNCONFIRMED => Self::LegacyTimeout,
            LEGACY_EXPIRED_WAITING => Self::WaitingForWindow,
            "The previous delivery route could not accept the Message size." => Self::TooLarge,
            "Could not confirm delivery. The body may already be in the recipient's window."
            | "Codex did not confirm input."
            | "Could not confirm input in the original conversation."
            | azami_formation::message::CODEX_ENDPOINT_CONFIRMATION_EXPIRED
            | "The agent's native route did not confirm input."
            | "expired"
            | "unconfirmed" => Self::Unconfirmed,
            _ => return None,
        })
    }
}

// Older builds could reserve the legacy offer without setting offer_route.
pub(super) fn direct_waiting_after_legacy_expiry(postgres: bool, delivery: &str) -> String {
    // The Event ID range is defined by bytes, regardless of the database locale.
    let event_id = if postgres {
        r#"event_id COLLATE "C""#
    } else {
        "event_id"
    };
    format!(
        "{delivery}.state = 'waiting' AND {delivery}.offer_route IS NULL AND {delivery}.started_ms IS NULL
         AND {delivery}.input_unknown = 0
         AND NOT EXISTS (SELECT 1 FROM azami_ledger_events
             WHERE run_id = {delivery}.team_id AND causation_id = {delivery}.delivery_id
               AND {event_id} >= 'message-notice-offer:' || {delivery}.delivery_id || ':'
               AND {event_id} < 'message-notice-offer:' || {delivery}.delivery_id || ';')"
    )
}

macro_rules! db {
    ($tx:expr, |$connection:ident| $query:expr, $error:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($connection) => $query.await,
            LedgerConnection::Postgres($connection) => $query.await,
        }
        .map_err(|_| $error)
    };
}

macro_rules! write {
    ($tx:expr, |$connection:ident| $query:expr, $error:expr) => {
        match $tx.connection() {
            LedgerConnection::Sqlite($connection) => {
                $query.await.map(|result| result.rows_affected())
            }
            LedgerConnection::Postgres($connection) => {
                $query.await.map(|result| result.rows_affected())
            }
        }
        .map_err(|_| $error)
    };
}

#[derive(Serialize, Deserialize)]
struct NoticeV1 {
    delivery: String,
    member: String,
    node: String,
    pane: String,
    session: String,
}

pub(super) fn encode(transition: &RunTransition) -> serde_json::Result<String> {
    let RunTransition::RegisterMessageNotice {
        delivery,
        member,
        destination,
    } = transition
    else {
        return Err(serde::ser::Error::custom("Expected a Message notice"));
    };
    serde_json::to_string(&NoticeV1 {
        delivery: delivery.0.clone(),
        member: member.0.clone(),
        node: destination.node_id.clone(),
        pane: destination.pane_id.clone(),
        session: destination.session_id.clone(),
    })
}

pub(super) fn decode(text: &str) -> serde_json::Result<RunTransition> {
    let facts: NoticeV1 = serde_json::from_str(text)?;
    Ok(RunTransition::RegisterMessageNotice {
        delivery: DeliveryId(facts.delivery),
        member: MemberId(facts.member),
        destination: SeatBinding {
            window_id: None,
            node_id: facts.node,
            pane_id: facts.pane,
            session_id: facts.session,
        },
    })
}

#[derive(Serialize, Deserialize)]
struct RetryV1 {
    delivery: String,
    generation: String,
    attempt: u32,
    retry_at_ms: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    codex_thread_missing: bool,
}

pub(super) fn encode_retry(transition: &RunTransition) -> serde_json::Result<String> {
    let RunTransition::RetryMessageNotice {
        delivery,
        generation,
        attempt,
        retry_at_ms,
        codex_thread_missing,
    } = transition
    else {
        return Err(serde::ser::Error::custom("Expected a Message notice retry"));
    };
    serde_json::to_string(&RetryV1 {
        delivery: delivery.0.clone(),
        generation: generation.clone(),
        attempt: *attempt,
        retry_at_ms: *retry_at_ms,
        codex_thread_missing: *codex_thread_missing,
    })
}

pub(super) fn decode_retry(text: &str, version: i64) -> serde_json::Result<RunTransition> {
    let facts: RetryV1 = serde_json::from_str(text)?;
    if version
        != if facts.codex_thread_missing {
            CODEX_RETRY_VERSION
        } else {
            SCHEMA_VERSION
        }
    {
        return Err(serde::ser::Error::custom(
            "Invalid Message notice retry version",
        ));
    }
    Ok(RunTransition::RetryMessageNotice {
        delivery: DeliveryId(facts.delivery),
        generation: facts.generation,
        attempt: facts.attempt,
        retry_at_ms: facts.retry_at_ms,
        codex_thread_missing: facts.codex_thread_missing,
    })
}

pub(super) enum NoticeKind<'a> {
    Message(&'a str),
    CoordinatorGuide { id: &'a str, team_name: &'a str },
    Formation { id: &'a str, team_name: &'a str },
}

async fn register_coordinator_guide(
    tx: &mut LedgerWriteTx,
    command: &str,
    run: &Run,
) -> Result<(), LedgerError> {
    let (Some(name), Some(member)) = (
        run.name(),
        run.occupant(&run.start_facts().definition.coordinator),
    ) else {
        return Err(LedgerError::InvalidCommand);
    };
    let binding = run
        .seat_binding(member)
        .ok_or(LedgerError::InvalidCommand)?;
    if !run
        .start_facts()
        .enrolled_create
        .as_ref()
        .is_some_and(|source| {
            source.node_id == binding.node_id && source.pane_id == binding.pane_id
        })
    {
        return Err(LedgerError::InvalidCommand);
    }
    let id = format!("coordinator-guide:{}", run.id().0);
    let endpoint = MessageEndpoint {
        team: run.id().clone(),
        member: member.clone(),
    };
    let now = database_time_ms(tx).await?;
    register(
        tx,
        command,
        NoticeKind::CoordinatorGuide {
            id: &id,
            team_name: name.as_str(),
        },
        &endpoint,
        binding.clone(),
        now,
    )
    .await?;
    Ok(())
}

pub(super) async fn try_register_coordinator_guide(
    tx: &mut LedgerWriteTx,
    command: &str,
    run: &Run,
) -> Result<(), LedgerError> {
    write!(
        tx,
        |c| sqlx::query("SAVEPOINT coordinator_guide").execute(c),
        LedgerError::Write
    )?;
    if let Err(error) = register_coordinator_guide(tx, command, run).await {
        tracing::debug!(%error, "Coordinator guide registration failed");
        write!(
            tx,
            |c| sqlx::query("ROLLBACK TO SAVEPOINT coordinator_guide").execute(c),
            LedgerError::Write
        )?;
    }
    write!(
        tx,
        |c| sqlx::query("RELEASE SAVEPOINT coordinator_guide").execute(c),
        LedgerError::Write
    )?;
    Ok(())
}

pub(super) async fn register(
    tx: &mut LedgerWriteTx,
    command: &str,
    kind: NoticeKind<'_>,
    endpoint: &MessageEndpoint,
    destination: SeatBinding,
    now: i64,
) -> Result<MessageNotice, LedgerError> {
    let (notice, guide_team_name) = match kind {
        NoticeKind::Message(message) => (message, None),
        NoticeKind::CoordinatorGuide { id, team_name }
        | NoticeKind::Formation { id, team_name } => (id, Some(team_name)),
    };
    let delivery = DeliveryId(format!("delivery:{notice}"));
    register_notice_event(tx, notice, &delivery, endpoint, &destination, now).await?;
    write!(
        tx,
        |c| sqlx::query(
            "INSERT INTO azami_message_notices
         (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state, guide_team_name)
         VALUES ($1, $2, $3, $4, $5, $6, 'pending', $7)"
        )
        .bind(command)
        .bind(&delivery.0)
        .bind(&endpoint.team.0)
        .bind(&endpoint.member.0)
        .bind(&destination.node_id)
        .bind(now.saturating_add(DEADLINE_MS))
        .bind(guide_team_name)
        .execute(c),
        LedgerError::Write
    )?;
    Ok(MessageNotice::Pending {
        destination,
        retrying: false,
        codex_thread_missing: false,
    })
}

async fn register_notice_event(
    tx: &mut LedgerWriteTx,
    causation: &str,
    delivery: &DeliveryId,
    recipient: &MessageEndpoint,
    destination: &SeatBinding,
    now: i64,
) -> Result<(), LedgerError> {
    require_active(
        tx,
        GatedEventKind::MessageNoticeRegistered.name(),
        SCHEMA_VERSION,
    )
    .await?;
    append_worker_event_in_write(
        tx,
        &NewLedgerEvent {
            event_id: delivery.0.clone(),
            occurred_at: now,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(destination.node_id.clone()),
            command_id: None,
            causation_id: Some(causation.into()),
            event: RunEvent {
                run: recipient.team.clone(),
                transition: RunTransition::RegisterMessageNotice {
                    delivery: delivery.clone(),
                    member: recipient.member.clone(),
                    destination: destination.clone(),
                },
            },
        },
    )
    .await?;
    Ok(())
}

/// Store a fixed-content coordinator notice using the ordinary notice admission.
pub(super) async fn register_continuation(
    tx: &mut LedgerWriteTx,
    identity: &str,
    run: &Run,
    (affected, moved): (&MemberId, bool),
    now: i64,
) -> Result<(), LedgerError> {
    let Some(coordinator) = run.occupant(&run.start_facts().definition.coordinator) else {
        return Ok(());
    };
    let Some(destination) = run.seat_binding(coordinator) else {
        return Ok(());
    };
    let endpoint = MessageEndpoint {
        team: run.id().clone(),
        member: coordinator.clone(),
    };
    let delivery = DeliveryId(format!("delivery:{identity}"));
    register_notice_event(tx, identity, &delivery, &endpoint, destination, now).await?;
    write!(
        tx,
        |db| {
            sqlx::query(
            "INSERT INTO azami_continuation_notices
             (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state, affected_member, moved)
             VALUES ($1, $2, $3, $4, $5, $6, 'pending', $7, $8)",
        )
        .bind(identity)
        .bind(&delivery.0)
        .bind(&endpoint.team.0)
        .bind(&endpoint.member.0)
        .bind(&destination.node_id)
        .bind(now.saturating_add(DEADLINE_MS))
        .bind(&affected.0)
        .bind(moved)
        .execute(db)
        },
        LedgerError::Write
    )?;
    Ok(())
}

pub(super) async fn state(
    tx: &mut LedgerTransaction,
    command: &str,
) -> Result<MessageNotice, LedgerError> {
    if let Some(direct) = messages::direct::state(tx, command)
        .await
        .map_err(|_| LedgerError::Read)?
    {
        return Ok(direct);
    }
    let row = db!(
        tx,
        |c| sqlx::query_as::<_, (String, String, String, i64, String)>(
            "SELECT n.delivery_id, n.team_id, n.node_id, n.deadline_ms, n.state
             FROM azami_message_notices n
             WHERE n.command_id = $1"
        )
        .bind(command)
        .fetch_optional(c),
        LedgerError::Read
    )?;
    let Some((delivery, team, node, deadline, status)) = row else {
        return Ok(MessageNotice::State("not_registered"));
    };
    match status.as_str() {
        "skipped_capacity" => return Ok(MessageNotice::State("skipped_capacity")),
        "suppressed" => return Ok(MessageNotice::State("suppressed")),
        _ => {}
    }
    let team = RunId(team);
    let history;
    let replay;
    let run = if tx.writer_history.is_some() {
        history = tx.current_writer_history(&team).await?;
        history.projection()?
    } else {
        replay = load_reoffer_run_from(tx.connection(), &team).await?;
        &replay
    };
    let delivery = DeliveryId(delivery);
    let codex_thread_missing = run.message_notice_codex_thread_missing(&delivery);
    if status == "expired" {
        return Ok(MessageNotice::State(if codex_thread_missing {
            "expired_codex_thread_missing"
        } else {
            "expired"
        }));
    }
    if let Some(receipt) = run.delivery_receipts(&delivery).last() {
        return Ok(MessageNotice::State(match receipt.stage {
            DeliveryReceiptStage::Received => "received",
            DeliveryReceiptStage::TurnStarted => "turn_started",
        }));
    }
    if run.delivery_deferral_reason(&delivery).is_some() {
        return Ok(MessageNotice::State(
            if run.delivery_deferral_reason(&delivery)
                == Some(DeliveryDeferralReason::CodexThreadMissing)
            {
                "deferred_codex_thread_missing"
            } else {
                "deferred"
            },
        ));
    }
    if status == "admitted" {
        return Ok(MessageNotice::State("input_unknown"));
    }
    if deadline <= transaction_time_ms(tx).await? {
        return Ok(MessageNotice::State(if codex_thread_missing {
            "expired_codex_thread_missing"
        } else {
            "expired"
        }));
    }
    let Some(destination) = run.message_notice_destination(&delivery) else {
        return Ok(MessageNotice::State("suppressed"));
    };
    if !node_available(tx, &node).await? {
        return Ok(MessageNotice::State("suppressed"));
    }
    Ok(MessageNotice::Pending {
        destination: destination.clone(),
        codex_thread_missing,
        retrying: run.fenced_delivery_generation(&delivery).is_none()
            && run
                .message_notice_attempt(&delivery)
                .is_some_and(|(attempt, _)| attempt > 1),
    })
}

async fn node_available(tx: &mut LedgerTransaction, node: &str) -> Result<bool, LedgerError> {
    db!(
        tx,
        |c| sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM azami_worker_registrations WHERE node_id = $1
                        AND worker_digest IS NOT NULL AND NOT revoked)"
        )
        .bind(node)
        .fetch_one(c),
        LedgerError::Read
    )
}

pub(super) async fn rebind_candidates(
    tx: &mut LedgerWriteTx,
    run: &Run,
    recipient: &MemberId,
    old: &SeatBinding,
) -> Result<Vec<(String, DeliveryId)>, LedgerError> {
    let now = database_time_ms(tx).await?;
    let rows = db!(
        tx,
        |c| sqlx::query_as::<_, (String, String)>(
            "SELECT n.command_id, n.delivery_id
             FROM azami_message_notices n JOIN azami_messages m USING (command_id)
             JOIN azami_message_bodies b ON b.sequence = m.sequence
             WHERE n.team_id = $1 AND n.member_id = $2 AND n.node_id = $3
               AND n.state = 'pending' AND n.deadline_ms > $4
               AND m.body_swept = 0 AND m.expires_ms > $4
             UNION ALL
             SELECT command_id, delivery_id FROM azami_continuation_notices
             WHERE team_id = $1 AND member_id = $2 AND node_id = $3
               AND state = 'pending' AND deadline_ms > $4
             ORDER BY command_id"
        )
        .bind(&run.id().0)
        .bind(&recipient.0)
        .bind(&old.node_id)
        .bind(now)
        .fetch_all(c),
        LedgerError::Read
    )?;
    Ok(rows
        .into_iter()
        .filter_map(|(command, id)| {
            let delivery = DeliveryId(id);
            run.can_rebind_message_notice(&delivery, old)
                .then_some((command, delivery))
        })
        .collect())
}

pub(super) async fn advance_rebound_notice(
    tx: &mut LedgerWriteTx,
    command: &str,
    previous: &DeliveryId,
    next: &DeliveryId,
) -> Result<(), LedgerError> {
    let changed = write!(
        tx,
        |c| sqlx::query(
            "UPDATE azami_message_notices SET delivery_id = $1
             WHERE command_id = $2 AND delivery_id = $3 AND state = 'pending'"
        )
        .bind(&next.0)
        .bind(command)
        .bind(&previous.0)
        .execute(c),
        LedgerError::Write
    )?;
    let changed = if changed == 0 {
        write!(
            tx,
            |db| {
                sqlx::query(
                    "UPDATE azami_continuation_notices SET delivery_id = $1
                 WHERE command_id = $2 AND delivery_id = $3 AND state = 'pending'",
                )
                .bind(&next.0)
                .bind(command)
                .bind(&previous.0)
                .execute(db)
            },
            LedgerError::Write
        )?
    } else {
        changed
    };
    if changed != 1 {
        return Err(LedgerError::InvalidEvent);
    }
    Ok(())
}

pub(super) async fn admit(
    tx: &mut LedgerWriteTx,
    delivery: &DeliveryId,
    now: i64,
) -> Result<i64, LedgerError> {
    let deadline = db!(
        tx,
        |c| sqlx::query_scalar::<_, i64>(
            "UPDATE azami_message_notices SET state = 'admitted'
         WHERE delivery_id = $1 AND deadline_ms > $2 AND state = 'pending'
         RETURNING deadline_ms"
        )
        .bind(&delivery.0)
        .bind(now)
        .fetch_optional(c),
        LedgerError::Write
    )?;
    if let Some(deadline) = deadline {
        return Ok(deadline);
    }
    db!(
        tx,
        |c| sqlx::query_scalar::<_, i64>(
            "UPDATE azami_continuation_notices SET state = 'admitted'
         WHERE delivery_id = $1 AND deadline_ms > $2 AND state = 'pending'
         RETURNING deadline_ms"
        )
        .bind(&delivery.0)
        .bind(now)
        .fetch_optional(c),
        LedgerError::Write
    )?
    .ok_or(LedgerError::DeliveryTransition(
        TransitionError::DeliveryOutcomeRecorded,
    ))
}

// Keep only facts derived from an exact committed Team sequence. The pending
// tables, clock and Worker registration are read in each caller's transaction.
#[derive(Default)]
pub(crate) struct NoticeHistory {
    facts: std::sync::Mutex<HashMap<DeliveryId, CachedNotice>>,
    sweep_after: std::sync::Mutex<(String, String)>,
}

const NOTICE_HISTORY_LIMIT: usize = 512;

struct CachedNotice {
    team: RunId,
    sequence: i64,
    facts: NoticeFacts,
}

#[derive(Clone)]
struct NoticeFacts {
    current_destination: bool,
    outcome_recorded: bool,
    deferral: Option<DeliveryDeferralReason>,
    scan: Option<NoticeScan>,
}

#[derive(Clone)]
struct NoticeScan {
    generation: String,
    eligible: Option<NoticeTarget>,
}

#[derive(Clone)]
struct NoticeTarget {
    destination: SeatBinding,
    attempt: u32,
    team_name: Option<String>,
}

impl NoticeFacts {
    fn read(run: &Run, delivery: &DeliveryId) -> Self {
        let deferral = run.delivery_deferral_reason(delivery);
        Self {
            current_destination: run.message_notice_destination(delivery).is_some(),
            outcome_recorded: deferral.is_some() || !run.delivery_receipts(delivery).is_empty(),
            deferral,
            scan: None,
        }
    }
}

impl NoticeHistory {
    fn get(
        &self,
        delivery: &DeliveryId,
        team: &RunId,
        sequence: Option<i64>,
    ) -> Option<NoticeFacts> {
        let history = self.facts.lock().expect("Message notice history");
        let entry = history.get(delivery)?;
        (&entry.team == team && Some(entry.sequence) == sequence).then(|| entry.facts.clone())
    }

    fn remember(
        &self,
        delivery: &DeliveryId,
        team: &RunId,
        sequence: Option<i64>,
        facts: NoticeFacts,
    ) {
        let Some(sequence) = sequence else {
            return;
        };
        let mut history = self.facts.lock().expect("Message notice history");
        // An older snapshot may finish after a newer one. Prefer the newer result.
        if let Some(existing) = history.get(delivery)
            && &existing.team == team
            && (existing.sequence > sequence
                || (existing.sequence == sequence && facts.scan.is_none()))
        {
            return;
        }
        if history.len() == NOTICE_HISTORY_LIMIT && !history.contains_key(delivery) {
            history.clear();
        }
        history.insert(
            delivery.clone(),
            CachedNotice {
                team: team.clone(),
                sequence,
                facts,
            },
        );
    }
}

#[cfg(test)]
tokio::task_local! {
    pub(in crate::ledger) static NOTICE_TEST_CLOCK: i64;
    pub(in crate::ledger) static FAIL_NOTICE_SWEEP: ();
}

async fn notice_time(tx: &mut LedgerTransaction) -> Result<i64, LedgerError> {
    #[cfg(test)]
    if let Ok(now) = NOTICE_TEST_CLOCK.try_with(|now| *now) {
        return Ok(now);
    }
    transaction_time_ms(tx).await
}

/// Expire a bounded number of pending notices independently of history replay.
pub(super) async fn expire(
    tx: &mut LedgerWriteTx,
    now: i64,
    limit: i64,
) -> Result<Vec<MessageEndpoint>, LedgerError> {
    let expired = db!(
        tx,
        |c| sqlx::query_scalar::<_, String>(
            "UPDATE azami_message_notices SET state = 'expired'
             WHERE delivery_id IN (SELECT delivery_id FROM azami_message_notices
                 WHERE state = 'pending' AND deadline_ms <= $1
                 ORDER BY deadline_ms, delivery_id LIMIT $2)
             RETURNING delivery_id"
        )
        .bind(now)
        .bind(limit)
        .fetch_all(c),
        LedgerError::Write
    )?;
    let mut senders = Vec::new();
    for delivery in expired {
        if let Some(sender) = messages::direct::register_legacy_failure(
            tx,
            &DeliveryId(delivery),
            LEGACY_EXPIRED_UNCONFIRMED,
        )
        .await
        .map_err(|_| LedgerError::Write)?
        {
            senders.push(sender);
        }
    }
    write!(
        tx,
        |db| {
            sqlx::query(
                "UPDATE azami_continuation_notices SET state = 'expired'
                 WHERE delivery_id IN (SELECT delivery_id FROM azami_continuation_notices
                     WHERE state = 'pending' AND deadline_ms <= $1
                     ORDER BY deadline_ms, delivery_id LIMIT $2)",
            )
            .bind(now)
            .bind(limit)
            .execute(db)
        },
        LedgerError::Write
    )?;
    Ok(senders)
}

const NOTICE_SWEEP_BATCH: i64 = 16;

#[derive(FromRow)]
struct SweepCandidate {
    delivery_id: String,
    team_id: String,
    continuation: bool,
    sequence: Option<i64>,
    node_available: bool,
}

/// Reconcile the rest of one pass. If the caller's deadline interrupts a
/// page, resume after that page and revisit it on the next pass.
pub(super) async fn sweep(
    storage: &Storage,
    dispatch: &mut (impl FnMut(Vec<MessageEndpoint>) + Send),
) -> Result<(), LedgerError> {
    #[cfg(test)]
    if FAIL_NOTICE_SWEEP.try_with(|()| ()).is_ok() {
        return Err(LedgerError::Read);
    }
    let cursor = &storage.notice_history.sweep_after;
    loop {
        let after = cursor.lock().expect("Notice sweep cursor").clone();
        let (end, notices) = sweep_page(storage, &after).await?;
        dispatch(notices);
        if end {
            *cursor.lock().expect("Notice sweep cursor") = Default::default();
            return Ok(());
        }
    }
}

async fn sweep_page(
    storage: &Storage,
    (after_team, after_delivery): &(String, String),
) -> Result<(bool, Vec<MessageEndpoint>), LedgerError> {
    let history = &storage.notice_history;
    let mut read = storage.begin_ledger_read().await?;
    let plan = async {
        let now = notice_time(&mut read.0).await?;
        let rows = db!(
            read,
            |conn| sqlx::query_as::<_, SweepCandidate>(
                "WITH pending AS (
                    SELECT delivery_id, team_id, node_id, FALSE AS continuation
                    FROM azami_message_notices WHERE state = 'pending' AND deadline_ms > $1
                    UNION ALL
                    SELECT delivery_id, team_id, node_id, TRUE AS continuation
                    FROM azami_continuation_notices WHERE state = 'pending' AND deadline_ms > $1
                ), page AS (
                    SELECT * FROM pending WHERE (team_id, delivery_id) > ($2, $3)
                    ORDER BY team_id, delivery_id LIMIT $4
                )
                SELECT delivery_id, team_id, continuation,
                    (SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = page.team_id) AS sequence,
                    EXISTS (SELECT 1 FROM azami_worker_registrations w WHERE w.node_id = page.node_id
                            AND w.worker_digest IS NOT NULL AND NOT w.revoked) AS node_available
                FROM page ORDER BY team_id, delivery_id"
            )
            .bind(now)
            .bind(after_team)
            .bind(after_delivery)
            .bind(NOTICE_SWEEP_BATCH)
            .fetch_all(conn),
            LedgerError::Read
        )?;
        let end_of_pass = rows.len() < NOTICE_SWEEP_BATCH as usize;
        // Checkpoint before history replay or a writer wait can exhaust the budget.
        if let Some(row) = rows.last() {
            *history.sweep_after.lock().expect("Notice sweep cursor") =
                (row.team_id.clone(), row.delivery_id.clone());
        }
        let mut current = None::<(RunId, Option<Run>)>;
        let mut changes = Vec::new();
        for row in rows {
            let delivery = DeliveryId(row.delivery_id.clone());
            let team = RunId(row.team_id.clone());
            let facts = match history.get(&delivery, &team, row.sequence) {
                Some(facts) => facts,
                None => {
                    if current.as_ref().is_none_or(|(loaded, _)| loaded != &team) {
                        let projection = match load_reoffer_run_from(read.connection(), &team).await {
                            Ok(run) => Some(run),
                            Err(error @ (LedgerError::InvalidEvent | LedgerError::UnsupportedSchemaVersion(_))) => {
                                tracing::warn!(team_id = %team.0, reason = error.code(), "Skipping unreadable Team during Message cleanup");
                                None
                            }
                            Err(error) => return Err(error),
                        };
                        current = Some((team.clone(), projection));
                    }
                    let Some((_, Some(run))) = &current else {
                        continue;
                    };
                    let facts = NoticeFacts::read(run, &delivery);
                    history.remember(&delivery, &team, row.sequence, facts.clone());
                    facts
                }
            };
            if !facts.current_destination || !row.node_available || facts.outcome_recorded {
                changes.push((row, facts));
            }
        }
        Ok((end_of_pass, changes))
    }
    .await;
    let (end_of_pass, changes) = read.finish(plan).await?;
    if changes.is_empty() {
        return Ok((end_of_pass, Vec::new()));
    }

    let mut writer = crate::ledger::ledger_write!(storage).await?;
    let result = async {
        let now = database_time_ms(&mut writer).await?;
        let mut senders = Vec::new();
        for (row, facts) in changes {
            let table = if row.continuation {
                "azami_continuation_notices"
            } else {
                "azami_message_notices"
            };
            let deferral = facts.deferral.and_then(messages::direct::legacy_deferral_explanation);
            let sql = format!(
                "UPDATE {table} AS notice SET state = CASE
                    WHEN NOT $1 OR NOT EXISTS (
                        SELECT 1 FROM azami_worker_registrations w WHERE w.node_id = notice.node_id
                        AND w.worker_digest IS NOT NULL AND NOT w.revoked
                    ) OR $7 THEN 'suppressed'
                    WHEN $2 THEN 'admitted'
                    ELSE state END
                WHERE delivery_id = $3 AND team_id = $4 AND state = 'pending'
                  AND deadline_ms > $5
                  AND $6 = (SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = notice.team_id)
                RETURNING state"
            );
            let state = db!(
                writer,
                |conn| sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql.as_str()))
                    .bind(facts.current_destination)
                    .bind(facts.outcome_recorded)
                    .bind(&row.delivery_id)
                    .bind(row.team_id)
                    .bind(now)
                    .bind(row.sequence)
                    .bind(!row.continuation && deferral.is_some())
                    .fetch_optional(conn),
                LedgerError::Write
            )?;
            if !row.continuation
                && state.as_deref() == Some("suppressed")
                && let Some(sender) = messages::direct::register_legacy_failure(
                    &mut writer,
                    &DeliveryId(row.delivery_id),
                    deferral.unwrap_or("The previous delivery route could no longer verify the recipient's seat."),
                )
                .await
                .map_err(|_| LedgerError::Write)?
            {
                senders.push(sender);
            }
        }
        Ok(senders)
    }
    .await;
    Ok((end_of_pass, writer.finish(result).await?))
}

/// An eligible, body-free notice for a worker generation.
pub struct MessageNoticeOffer {
    pub delivery: DeliveryId,
    pub team: RunId,
    pub member: MemberId,
    pub message_id: String,
    pub coordinator_guide: bool,
    pub source_team_id: String,
    pub source_team_name: Option<String>,
    pub destination_team_name: Option<String>,
    pub source_member_id: String,
    pub operator_sender: bool,
    pub announcement: bool,
    pub continuation: Option<(String, bool)>,
    pub attempt: u32,
    pub destination: SeatBinding,
}

#[derive(FromRow)]
struct MessageNoticeCandidate {
    command_id: String,
    delivery_id: String,
    team_id: String,
    member_id: String,
    source_team: String,
    source_member: String,
    operator_sender: bool,
    announcement: i32,
    source_name: Option<String>,
    coordinator_guide: bool,
    affected_member: Option<String>,
    moved: Option<bool>,
    deadline_ms: i64,
    team_sequence: Option<i64>,
}

impl Storage {
    #[cfg(any(test, feature = "test-fixtures"))]
    pub async fn message_notice_candidates(
        &self,
        node: &str,
        generation: &str,
    ) -> Result<Vec<MessageNoticeOffer>, LedgerError> {
        self.scan_message_notice_candidates(node, generation, false, &mut HashSet::new())
            .await
    }

    /// Find pending notices for the authenticated Node.
    pub async fn scan_message_notice_candidates(
        &self,
        node: &str,
        generation: &str,
        direct_supported: bool,
        skipped: &mut HashSet<RunId>,
    ) -> Result<Vec<MessageNoticeOffer>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let rows = db!(
                &mut tx,
                |c| sqlx::query_as::<_, MessageNoticeCandidate>(
                    "WITH pending AS (
                     SELECT n.command_id, n.delivery_id, n.team_id, n.member_id,
                        COALESCE(m.source_team, '') AS source_team,
                        COALESCE(m.source_member, '') AS source_member,
                        m.source_operator IS NOT NULL AS operator_sender,
                        COALESCE(m.announcement, 0) AS announcement, source.name AS source_name,
                        (n.guide_team_name IS NOT NULL AND m.sequence IS NULL) AS coordinator_guide,
                        NULL AS affected_member, NULL AS moved, n.deadline_ms
                     FROM azami_message_notices n LEFT JOIN azami_messages m USING (command_id)
                     LEFT JOIN azami_active_team_names source ON m.source_team = source.run_id
                     LEFT JOIN azami_direct_deliveries d ON d.delivery_id = n.delivery_id
                     LEFT JOIN azami_delivery_seats s ON s.team_id = n.team_id AND s.member_id = n.member_id
                     WHERE n.node_id = $1 AND n.state = 'pending'
                       AND (m.command_id IS NULL OR m.command_id NOT LIKE 'team-close-notice:%')
                       AND (d.delivery_id IS NULL OR (d.state = 'waiting'
                           AND (d.offer_route = 'legacy'
                               OR (d.offer_route IS NULL AND (NOT $2 OR s.window_id IS NULL)))))
                     UNION ALL
                     SELECT command_id, delivery_id, team_id, member_id, '', '', FALSE, 0, NULL, FALSE,
                            affected_member, moved, deadline_ms FROM azami_continuation_notices
                     WHERE node_id = $1 AND state = 'pending'
                    )
                    SELECT pending.*,
                        (SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = pending.team_id)
                            AS team_sequence
                    FROM pending ORDER BY deadline_ms, delivery_id"
                )
                .bind(node)
                .bind(direct_supported)
                .fetch_all(c),
                LedgerError::Read
            )?;
            if rows.is_empty() || !node_available(&mut tx.0, node).await? {
                return Ok(Vec::new());
            }
            let now = notice_time(&mut tx.0).await?;
            let mut candidates = Vec::new();
            let mut teams = HashMap::new();
            for row in rows.into_iter().filter(|row| row.deadline_ms > now) {
                let team = RunId(row.team_id);
                let delivery = DeliveryId(row.delivery_id);
                let scan = self.notice_history.get(&delivery, &team, row.team_sequence)
                    .and_then(|facts| facts.scan)
                    .filter(|scan| scan.generation == generation);
                let scan = match scan {
                    Some(scan) => scan,
                    None => {
                        let Some(run) =
                            restore_delivery_scan_team(&mut teams, &mut tx.0, &team, skipped).await?
                        else {
                            continue;
                        };
                        let eligible = run.message_notice_offer_target(&delivery, generation)
                            .zip(run.message_notice_attempt(&delivery))
                            .map(|((destination, _), (attempt, _))| NoticeTarget {
                                destination: destination.clone(),
                                attempt,
                                team_name: run.name().map(|name| name.as_str().to_owned()),
                            });
                        let scan = NoticeScan { generation: generation.into(), eligible };
                        let mut facts = NoticeFacts::read(run, &delivery);
                        facts.scan = Some(scan.clone());
                        self.notice_history.remember(&delivery, &team, row.team_sequence, facts);
                        scan
                    }
                };
                // Reservation checks the retry time on the writer's clock.
                if let Some(target) = scan.eligible {
                    candidates.push(MessageNoticeOffer {
                        message_id: if row.coordinator_guide {
                            String::new()
                        } else {
                            messages::message_id(&row.command_id)
                        },
                        coordinator_guide: row.coordinator_guide,
                        source_team_id: row.source_team,
                        source_team_name: row.source_name,
                        destination_team_name: target.team_name,
                        source_member_id: row.source_member,
                        operator_sender: row.operator_sender,
                        announcement: row.announcement != 0,
                        continuation: row.affected_member.zip(row.moved),
                        attempt: target.attempt,
                        delivery,
                        team,
                        member: MemberId(row.member_id),
                        destination: target.destination,
                    });
                }
            }
            Ok(candidates)
        }
        .await;
        tx.finish(result).await
    }

    /// Read a live Message for the private route of an admitted Delivery.
    ///
    /// # Errors
    /// Returns a Ledger read failure.
    pub async fn admitted_message_notice_body(
        &self,
        delivery: &DeliveryId,
        node: &str,
    ) -> Result<Option<(String, u64)>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let now = transaction_time_ms(&mut tx.0).await?;
            let sql = "SELECT body, n.deadline_ms, m.expires_ms FROM azami_message_notices n
                JOIN azami_messages m USING (command_id)
                JOIN azami_message_bodies b ON b.sequence = m.sequence
                WHERE n.delivery_id = $1 AND n.node_id = $2 AND n.state = 'admitted'
                  AND n.deadline_ms > $3 AND m.expires_ms > $3";
            let body = db!(
                &mut tx,
                |c| sqlx::query_as::<_, (Vec<u8>, i64, i64)>(sql)
                    .bind(&delivery.0)
                    .bind(node)
                    .bind(now)
                    .fetch_optional(c),
                LedgerError::Read
            )?;
            body.map(|(body, notice_deadline, body_deadline)| {
                let remaining =
                    u64::try_from(notice_deadline.min(body_deadline).saturating_sub(now))
                        .map_err(|_| LedgerError::Read)?;
                let text = String::from_utf8(body).map_err(|_| LedgerError::Read)?;
                Ok((text, remaining))
            })
            .transpose()
        }
        .await;
        tx.finish(result).await
    }

    /// Check whether an offered Message can use a short read command.
    ///
    /// # Errors
    /// Returns a storage failure. The caller can still use the full command.
    pub async fn message_notice_reference(
        &self,
        offer: &MessageNoticeOffer,
    ) -> Result<Option<azami_formation::ShortReference>, LedgerError> {
        let Some(reference) = azami_formation::ShortReference::from_message_id(&offer.message_id)
        else {
            return Ok(None);
        };
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            if !messages::message_reference_matches(&mut tx.0, reference, &offer.message_id).await?
            {
                return Ok(None);
            }
            recipient_has_unique_team(&mut tx.0, &offer.destination, &offer.team, &offer.member)
                .await
                .map(|unique| unique.then_some(reference))
        }
        .await;
        tx.finish(result).await
    }

    /// Recheck the pinned seat and reserve the original Delivery inside the writer.
    pub async fn reserve_message_notice(
        &self,
        offer: &MessageNoticeOffer,
        generation: &str,
        credential: (&str, &[u8; 32]),
        confirm_live: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<bool, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let node = &offer.destination.node_id;
            crate::workers::require_worker(&mut tx, node, credential.0, credential.1).await?;
            // The enrolled-seat projection omits the window from an established
            // session's binding. Check the complete offer against the replay below.
            let mut session_binding = offer.destination.clone();
            if !session_binding.session_id.is_empty() {
                session_binding.window_id = None;
            }
            if !enrolled_seats::current_member_seat(&mut tx.0, &offer.team, &offer.member)
                .await?
                .is_some_and(|seat| seat.binding() == session_binding)
            {
                return Ok(false);
            }
            let history = tx.0.current_writer_history(&offer.team).await?;
            let mut run = history.projection()?.clone();
            let Some((destination, previous_generation)) =
                run.message_notice_offer_target(&offer.delivery, generation)
            else {
                return Ok(false);
            };
            if destination != &offer.destination {
                return Ok(false);
            }
            let now = notice_time(&mut tx.0).await?;
            if !run
                .message_notice_attempt(&offer.delivery)
                .is_some_and(|(attempt, retry_at)| attempt == offer.attempt && retry_at <= now)
            {
                return Ok(false);
            }
            let pending = db!(
                &mut tx,
                |c| sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM azami_message_notices n
                                WHERE delivery_id = $1 AND deadline_ms > $2 AND state = 'pending'
                                  AND NOT EXISTS (SELECT 1 FROM azami_direct_deliveries d
                                      JOIN azami_messages m ON m.sequence = d.message_sequence
                                      WHERE m.command_id = n.command_id AND d.offer_route IN ('direct', 'retired'))
                        UNION ALL SELECT 1 FROM azami_continuation_notices
                                WHERE delivery_id = $1 AND deadline_ms > $2 AND state = 'pending')"
                )
                .bind(&offer.delivery.0)
                .bind(now)
                .fetch_one(c),
                LedgerError::Read
            )?;
            if !pending {
                return Ok(false);
            }
            write!(
                tx,
                |conn| sqlx::query(
                    "UPDATE azami_direct_deliveries SET offer_route = 'legacy'
                     WHERE offer_route IS NULL AND message_sequence IN (
                         SELECT m.sequence FROM azami_messages m
                         JOIN azami_message_notices n USING (command_id) WHERE n.delivery_id = $1)"
                )
                .bind(&offer.delivery.0)
                .execute(conn),
                LedgerError::Write
            )?;
            require_active(
                &mut tx,
                GatedEventKind::DeliveryFencedOfferReserved.name(),
                FENCED_OFFER_VERSION,
            )
            .await?;
            let event = NewLedgerEvent {
                event_id: format!(
                    "message-notice-offer:{}:{generation}:{}",
                    offer.delivery.0, offer.attempt
                ),
                occurred_at: now,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(node.clone()),
                command_id: None,
                causation_id: Some(offer.delivery.0.clone()),
                event: RunEvent {
                    run: offer.team.clone(),
                    transition: RunTransition::ReserveFencedDeliveryOffer {
                        delivery: offer.delivery.clone(),
                        generation: generation.into(),
                        previous_generation,
                    },
                },
            };
            run.apply(&event.event)
                .map_err(LedgerError::DeliveryTransition)?;
            append_worker_event_in_write(&mut tx, &event).await?;
            confirm_live()?;
            Ok(true)
        }
        .await;
        tx.finish(result).await
    }
}

impl Storage {
    /// Release a verified pre-bind attempt for the original notice, with bounded backoff.
    pub async fn retry_message_notice(
        &self,
        delivery: &DeliveryId,
        worker: (&str, &str),
        attempt: u32,
        codex_thread_missing: bool,
        credential: (&str, &[u8; 32]),
        confirm_live: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<String>, LedgerError> {
        let (node, generation) = worker;
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker(&mut tx, node, credential.0, credential.1).await?;
            let Some(team) = delivery_run_for_node(tx.connection(), delivery, node).await? else {
                return Ok(None);
            };
            let history = tx.0.current_writer_history(&team).await?;
            let event_id = format!("message-notice-retry:{}:{generation}:{attempt}", delivery.0);
            if history
                .events()
                .iter()
                .any(|event| event.entry.event_id == event_id)
            {
                confirm_live()?;
                return Ok(Some(event_id));
            }
            let mut run = history.projection()?.clone();
            let kind = GatedEventKind::MessageNoticeRetryScheduled.name();
            require_active(&mut tx, kind, SCHEMA_VERSION).await?;
            let codex_thread_missing = if codex_thread_missing {
                match require_active(&mut tx, kind, CODEX_RETRY_VERSION).await {
                    Ok(()) => true,
                    Err(LedgerError::EventKindUnavailable) => false,
                    Err(error) => return Err(error),
                }
            } else {
                false
            };
            let now = database_time_ms(&mut tx).await?;
            let backoff_ms = (1000_i64 << attempt.saturating_sub(1).min(5)).min(30_000);
            let event = NewLedgerEvent {
                event_id: event_id.clone(),
                occurred_at: now,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(node.into()),
                command_id: None,
                causation_id: Some(delivery.0.clone()),
                event: RunEvent {
                    run: team,
                    transition: RunTransition::RetryMessageNotice {
                        delivery: delivery.clone(),
                        generation: generation.into(),
                        attempt,
                        retry_at_ms: now.saturating_add(backoff_ms),
                        codex_thread_missing,
                    },
                },
            };
            run.apply(&event.event)
                .map_err(LedgerError::DeliveryTransition)?;
            append_worker_event_in_write(&mut tx, &event).await?;
            confirm_live()?;
            Ok(Some(event_id))
        }
        .await;
        tx.finish(result).await
    }
}
