//! Body-free, durable discovery and reservation for optional Message notices.
use super::*;
use azami_formation::{DeliveryReceiptStage, message::MessageEndpoint};
use serde::{Deserialize, Serialize};

const DEADLINE_MS: i64 = 300_000;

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
            node_id: facts.node,
            pane_id: facts.pane,
            session_id: facts.session,
        },
    })
}

pub(super) async fn register(
    tx: &mut LedgerWriteTx,
    command: &str,
    message: &str,
    endpoint: &MessageEndpoint,
    destination: SeatBinding,
    now: i64,
) -> Result<&'static str, LedgerError> {
    let (global, recipient) = db!(
        tx,
        |c| sqlx::query_as::<_, (i64, i64)>(
            "SELECT COUNT(*), COUNT(CASE WHEN team_id = $1 AND member_id = $2 THEN 1 END)
         FROM azami_message_notices WHERE state = 'pending' AND deadline_ms > $3"
        )
        .bind(&endpoint.team.0)
        .bind(&endpoint.member.0)
        .bind(now)
        .fetch_one(c),
        LedgerError::Read
    )?;
    let delivery = DeliveryId(format!("delivery:{message}"));
    let disposition = if global < 256 && recipient < 8 {
        "pending"
    } else {
        "skipped_capacity"
    };
    if disposition == "pending" {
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
                causation_id: Some(message.into()),
                event: RunEvent {
                    run: endpoint.team.clone(),
                    transition: RunTransition::RegisterMessageNotice {
                        delivery: delivery.clone(),
                        member: endpoint.member.clone(),
                        destination: destination.clone(),
                    },
                },
            },
        )
        .await?;
    }
    write!(
        tx,
        |c| sqlx::query(
            "INSERT INTO azami_message_notices
         (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state)
         VALUES ($1, $2, $3, $4, $5, $6, $7)"
        )
        .bind(command)
        .bind(&delivery.0)
        .bind(&endpoint.team.0)
        .bind(&endpoint.member.0)
        .bind(&destination.node_id)
        .bind(now.saturating_add(DEADLINE_MS))
        .bind(disposition)
        .execute(c),
        LedgerError::Write
    )?;
    Ok(disposition)
}

pub(super) async fn state(
    tx: &mut LedgerWriteTx,
    command: &str,
) -> Result<&'static str, LedgerError> {
    let row = db!(
        tx,
        |c| sqlx::query_as::<_, (String, String, String, i64, String)>(
            "SELECT delivery_id, team_id, node_id, deadline_ms, state
         FROM azami_message_notices WHERE command_id = $1"
        )
        .bind(command)
        .fetch_optional(c),
        LedgerError::Read
    )?;
    let Some((delivery, team, node, deadline, status)) = row else {
        return Ok("not_registered");
    };
    match status.as_str() {
        "skipped_capacity" => return Ok("skipped_capacity"),
        "expired" => return Ok("expired"),
        "suppressed" => return Ok("suppressed"),
        _ => {}
    }
    let run = load_reoffer_run(tx, &RunId(team)).await?;
    let delivery = DeliveryId(delivery);
    if let Some(receipt) = run.delivery_receipts(&delivery).last() {
        return Ok(match receipt.stage {
            DeliveryReceiptStage::Received => "received",
            DeliveryReceiptStage::TurnStarted => "turn_started",
        });
    }
    if run.delivery_deferral_reason(&delivery).is_some() {
        return Ok("deferred");
    }
    if status == "admitted" {
        return Ok("input_unknown");
    }
    if deadline <= database_time_ms(tx).await? {
        return Ok("expired");
    }
    if run.message_notice_destination(&delivery).is_none() || !node_available(tx, &node).await? {
        return Ok("suppressed");
    }
    Ok("pending")
}

async fn node_available(tx: &mut LedgerWriteTx, node: &str) -> Result<bool, LedgerError> {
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

pub(super) async fn admit(
    tx: &mut LedgerWriteTx,
    delivery: &DeliveryId,
    now: i64,
) -> Result<(), LedgerError> {
    let changed = write!(
        tx,
        |c| sqlx::query(
            "UPDATE azami_message_notices SET state = 'admitted'
         WHERE delivery_id = $1 AND deadline_ms > $2 AND state = 'pending'"
        )
        .bind(&delivery.0)
        .bind(now)
        .execute(c),
        LedgerError::Write
    )?;
    if changed != 1 {
        return Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryOutcomeRecorded,
        ));
    }
    Ok(())
}

pub(super) async fn sweep(tx: &mut LedgerWriteTx, now: i64) -> Result<(), LedgerError> {
    write!(
        tx,
        |c| sqlx::query(
            "UPDATE azami_message_notices SET state = 'expired'
         WHERE state = 'pending' AND deadline_ms <= $1"
        )
        .bind(now)
        .execute(c),
        LedgerError::Write
    )?;
    let pending = db!(
        tx,
        |c| sqlx::query_as::<_, (String, String, String)>(
            "SELECT delivery_id, team_id, node_id FROM azami_message_notices
         WHERE state = 'pending' ORDER BY team_id"
        )
        .fetch_all(c),
        LedgerError::Read
    )?;
    let mut current = None::<Run>;
    for (delivery, team, node) in pending {
        let delivery = DeliveryId(delivery);
        if current.as_ref().is_none_or(|run| run.id().0 != team) {
            current = Some(load_reoffer_run(tx, &RunId(team)).await?);
        }
        let run = current.as_ref().expect("loaded notice Team");
        if run.message_notice_destination(&delivery).is_none() || !node_available(tx, &node).await?
        {
            set_disposition(tx, &delivery, "suppressed").await?;
        } else if run.delivery_deferral_reason(&delivery).is_some()
            || !run.delivery_receipts(&delivery).is_empty()
        {
            set_disposition(tx, &delivery, "admitted").await?;
        }
    }
    Ok(())
}

async fn set_disposition(
    tx: &mut LedgerWriteTx,
    delivery: &DeliveryId,
    state: &str,
) -> Result<(), LedgerError> {
    write!(
        tx,
        |c| {
            sqlx::query(
        "UPDATE azami_message_notices SET state = $1 WHERE delivery_id = $2 AND state = 'pending'"
    ).bind(state).bind(&delivery.0).execute(c)
        },
        LedgerError::Write
    )?;
    Ok(())
}

/// An eligible, body-free notice for a worker generation.
pub struct MessageNoticeOffer {
    pub delivery: DeliveryId,
    pub team: RunId,
    pub member: MemberId,
    pub message_id: String,
    pub destination: SeatBinding,
}

impl Storage {
    /// Find pending notices for the authenticated Node.
    pub async fn message_notice_candidates(
        &self,
        node: &str,
        generation: &str,
    ) -> Result<Vec<MessageNoticeOffer>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let rows = db!(
                &mut tx,
                |c| sqlx::query_as::<_, (String, String, String, String)>(
                    "SELECT command_id, delivery_id, team_id, member_id FROM azami_message_notices
                 WHERE node_id = $1 AND state = 'pending' ORDER BY deadline_ms, delivery_id"
                )
                .bind(node)
                .fetch_all(c),
                LedgerError::Read
            )?;
            let mut candidates = Vec::new();
            for (command, delivery, team, member) in rows {
                let team = RunId(team);
                let delivery = DeliveryId(delivery);
                let events = read_run_events_through(tx.connection(), &team, i64::MAX).await?;
                let run = Run::replay(
                    &events
                        .into_iter()
                        .map(|row| row.entry.event)
                        .collect::<Vec<_>>(),
                )
                .map_err(|_| LedgerError::InvalidEvent)?;
                if let Some((destination, _)) =
                    run.message_notice_offer_target(&delivery, generation)
                {
                    candidates.push(MessageNoticeOffer {
                        message_id: messages::message_id(&command),
                        delivery,
                        team,
                        member: MemberId(member),
                        destination: destination.clone(),
                    });
                }
            }
            Ok(candidates)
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
        let mut tx = self.begin_ledger_write().await?;
        let result = async {
            let node = &offer.destination.node_id;
            crate::workers::require_worker(&mut tx, node, credential.0, credential.1).await?;
            let mut run = load_reoffer_run(&mut tx, &offer.team).await?;
            let Some((destination, previous_generation)) =
                run.message_notice_offer_target(&offer.delivery, generation)
            else {
                return Ok(false);
            };
            if destination != &offer.destination {
                return Ok(false);
            }
            let now = database_time_ms(&mut tx).await?;
            let pending = db!(
                &mut tx,
                |c| sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM azami_message_notices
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
            require_active(
                &mut tx,
                GatedEventKind::DeliveryFencedOfferReserved.name(),
                FENCED_OFFER_VERSION,
            )
            .await?;
            let event = NewLedgerEvent {
                event_id: format!("message-notice-offer:{}:{generation}", offer.delivery.0),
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
