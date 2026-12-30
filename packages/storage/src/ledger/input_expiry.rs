//! Settlement of durable input admissions whose outcome is still unknown.

use super::*;
use azami_formation::message::MessageEndpoint;

pub(super) const REASON: &str = "Could not confirm input in the original conversation.";

fn event_id(delivery: &DeliveryId) -> String {
    format!("expired-input-unknown:{}", delivery.0)
}

pub(super) fn valid_facts(
    delivery: &DeliveryId,
    reason: &str,
    id: &str,
    cause: Option<&str>,
) -> bool {
    !delivery.0.is_empty()
        && id.strip_prefix("expired-input-unknown:") == Some(delivery.0.as_str())
        && cause.and_then(|cause| cause.strip_prefix("delivery-input:"))
            == Some(delivery.0.as_str())
        && reason == REASON
}

pub(super) fn validate_envelope(entry: &NewLedgerEvent) -> Result<(), LedgerError> {
    let RunTransition::AbandonDeliveryInput {
        delivery,
        reason,
        checked_at_ms,
    } = &entry.event.transition
    else {
        return Err(LedgerError::InvalidEvent);
    };
    if *checked_at_ms != entry.occurred_at
        || entry.actor != LedgerActor::default()
        || entry.node_id.is_some()
        || entry.source_at.is_some()
        || entry.command_id.is_some()
        || !valid_facts(
            delivery,
            reason,
            &entry.event_id,
            entry.causation_id.as_deref(),
        )
    {
        return Err(LedgerError::InvalidEvent);
    }
    Ok(())
}

/// The identity and persisted clock bounds of an input admission.
#[derive(Debug)]
pub struct DeliveryInputExpiry {
    run: RunId,
    delivery: DeliveryId,
    admitted_at: i64,
    deadline: i64,
}

impl DeliveryInputExpiry {
    /// The original Delivery, also used for its monotonic lease check.
    pub fn delivery(&self) -> &DeliveryId {
        &self.delivery
    }
}

/// Work left after checking the current state under the writer lock.
pub enum InputExpiryOutcome {
    Pending,
    Finished(Option<MessageEndpoint>),
}

impl Storage {
    /// Read a bounded page ahead of the caller's durable-history cursor.
    ///
    /// # Errors
    /// Returns a ledger error if the database snapshot cannot be read.
    pub async fn scan_delivery_input_expiries(
        &self,
        after: i64,
    ) -> Result<(i64, Vec<DeliveryInputExpiry>), LedgerError> {
        const LIMIT: i64 = 64;
        const HIGH: &str = "SELECT COALESCE(MAX(sequence), 0) FROM azami_ledger_events";
        const PAGE: &str =
            "SELECT sequence, run_id, event_id, occurred_at, schema_version, transition
            FROM azami_ledger_events WHERE sequence > $1 AND sequence <= $2
            AND event_type = 'delivery_input_admitted'
            ORDER BY sequence LIMIT $3";
        let mut read = self.begin_ledger_read().await?;
        let outcome = async {
            let high: i64 = match read.connection() {
                LedgerConnection::Sqlite(conn) => sqlx::query_scalar(HIGH).fetch_one(conn).await,
                LedgerConnection::Postgres(conn) => sqlx::query_scalar(HIGH).fetch_one(conn).await,
            }
            .map_err(|_| LedgerError::Read)?;
            let mut through = high.max(after);
            if high <= after {
                return Ok((through, Vec::new()));
            }
            type Admission = (i64, String, String, i64, i64, String);
            let rows: Vec<Admission> = match read.connection() {
                LedgerConnection::Sqlite(conn) => {
                    sqlx::query_as(PAGE)
                        .bind(after)
                        .bind(high)
                        .bind(LIMIT)
                        .fetch_all(conn)
                        .await
                }
                LedgerConnection::Postgres(conn) => {
                    sqlx::query_as(PAGE)
                        .bind(after)
                        .bind(high)
                        .bind(LIMIT)
                        .fetch_all(conn)
                        .await
                }
            }
            .map_err(|_| LedgerError::Read)?;
            if rows.len() == usize::try_from(LIMIT).expect("small page") {
                through = rows.last().expect("full page").0;
            }
            let mut admissions = Vec::with_capacity(rows.len());
            for (sequence, run, id, admitted_at, version, payload) in rows {
                let decoded = v1::decode_event(&payload, &id, admitted_at, None, version);
                let (delivery, admission) = match decoded {
                    Ok(RunTransition::AdmitDeliveryInput {
                        delivery,
                        admission,
                    }) if version == SCHEMA_VERSION
                        && id.strip_prefix("delivery-input:") == Some(delivery.0.as_str()) =>
                    {
                        (delivery, admission)
                    }
                    _ => {
                        tracing::warn!(sequence, "Skipping unreadable Delivery input admission");
                        continue;
                    }
                };
                admissions.push(DeliveryInputExpiry {
                    run: RunId(run),
                    delivery,
                    admitted_at,
                    deadline: admission.abandon_after_ms,
                });
            }
            Ok((through, admissions))
        }
        .await;
        read.finish(outcome).await
    }

    /// Settle the original admission and register any Message sender notice atomically.
    ///
    /// # Errors
    /// Returns a reader gate, lease, or storage failure without changing the outcome.
    pub async fn expire_delivery_input(
        &self,
        candidate: &DeliveryInputExpiry,
        confirm_lease: impl FnOnce(i64, i64, i64) -> Result<(), LedgerError> + Send,
    ) -> Result<InputExpiryOutcome, LedgerError> {
        let DeliveryInputExpiry {
            run,
            delivery,
            admitted_at,
            deadline,
        } = candidate;
        // Checked again under the writer fence. Most admissions encountered
        // after restart already have an outcome. Unresolved admissions that
        // are still within their deadline also need only a reader.
        let mut read = self.begin_ledger_read().await?;
        let unresolved = self
            .writer_histories
            .snapshot_with_optional_replay_slot(&mut read.0, run, None)
            .await
            .and_then(|history| {
                let history = history.ok_or(LedgerError::InvalidEvent)?;
                let current = history.projection()?;
                Ok(!current.is_ended() && current.has_unresolved_delivery_input(delivery))
            });
        let early_outcome = match unresolved {
            Ok(false) => Ok(Some(InputExpiryOutcome::Finished(None))),
            Ok(true) => read
                .database_time_ms()
                .await
                .map(|now| (now < *deadline).then_some(InputExpiryOutcome::Pending)),
            Err(error) => Err(error),
        };
        if let Some(outcome) = read.finish(early_outcome).await? {
            return Ok(outcome);
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let outcome = async {
            let history = tx.0.current_writer_history(run).await?;
            let current = history.projection()?;
            if current.is_ended() || !current.has_unresolved_delivery_input(delivery) {
                return Ok(InputExpiryOutcome::Finished(None));
            }
            let now = database_time_ms(&mut tx).await?;
            if now < *deadline {
                return Ok(InputExpiryOutcome::Pending);
            }
            match confirm_lease(*admitted_at, *deadline, now) {
                Ok(()) => {}
                Err(LedgerError::DeliveryTransition(
                    TransitionError::DeliveryInputLeaseActive { .. },
                )) => {
                    return Ok(InputExpiryOutcome::Pending);
                }
                Err(error) => return Err(error),
            }
            let is_message_notice = current.is_message_notice(delivery);
            let entry = NewLedgerEvent {
                event_id: event_id(delivery),
                occurred_at: now,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: None,
                causation_id: Some(format!("delivery-input:{}", delivery.0)),
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::AbandonDeliveryInput {
                        delivery: delivery.clone(),
                        reason: REASON.into(),
                        checked_at_ms: now,
                    },
                },
            };
            let mut projection = current.clone();
            apply_command_event(&mut projection, &entry)?;
            require_active(
                &mut tx,
                GatedEventKind::DeliveryInputAbandoned.name(),
                SERVER_INPUT_ABANDONMENT_VERSION,
            )
            .await?;
            append_worker_event_in_write(&mut tx, &entry).await?;
            let notice = if is_message_notice {
                messages::direct::record_expired_message_input(&mut tx, delivery)
                    .await
                    .map_err(|_| LedgerError::Write)?
            } else {
                None
            };
            Ok(InputExpiryOutcome::Finished(notice))
        }
        .await;
        tx.finish(outcome).await
    }
}
