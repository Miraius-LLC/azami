//! Version 1 recovery records and atomic successor reservation.

use super::*;
use azami_formation::DeliveryRecoveryOutcome;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

// This representation is a versioned contract, independent of old deferral codecs.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RecoveryEvent {
    Successor {
        delivery: String,
        predecessor: String,
    },
    Rebound {
        delivery: String,
        predecessor: String,
        destination: v1::Binding,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        before_admission: bool,
    },
    NoticeRebound {
        delivery: String,
        predecessor: String,
        destination: v1::Binding,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_pane: Option<String>,
    },
    Observed {
        delivery: String,
        outcome: DeliveryRecoveryOutcome,
    },
}

pub(super) fn encode(transition: &RunTransition) -> serde_json::Result<String> {
    let event = match transition {
        RunTransition::RegisterDeliverySuccessor {
            delivery,
            predecessor,
        } => RecoveryEvent::Successor {
            delivery: delivery.0.clone(),
            predecessor: predecessor.0.clone(),
        },
        RunTransition::RebindMessageNotice {
            delivery,
            predecessor,
            destination,
            source_pane,
        } => RecoveryEvent::NoticeRebound {
            delivery: delivery.0.clone(),
            predecessor: predecessor.0.clone(),
            destination: destination.into(),
            source_pane: source_pane.clone(),
        },
        RunTransition::RegisterReboundDelivery {
            delivery,
            predecessor,
            destination,
            before_admission,
        } => RecoveryEvent::Rebound {
            delivery: delivery.0.clone(),
            predecessor: predecessor.0.clone(),
            destination: destination.into(),
            before_admission: *before_admission,
        },
        RunTransition::RecordDeliveryRecovery { delivery, outcome } => RecoveryEvent::Observed {
            delivery: delivery.0.clone(),
            outcome: *outcome,
        },
        _ => return Err(serde::ser::Error::custom("Not a recovery Event")),
    };
    serde_json::to_string(&event)
}

pub(super) fn decode(text: &str) -> serde_json::Result<RunTransition> {
    Ok(match serde_json::from_str::<RecoveryEvent>(text)? {
        RecoveryEvent::Successor {
            delivery,
            predecessor,
        } => RunTransition::RegisterDeliverySuccessor {
            delivery: DeliveryId(delivery),
            predecessor: DeliveryId(predecessor),
        },
        RecoveryEvent::Rebound {
            delivery,
            predecessor,
            destination,
            before_admission,
        } => RunTransition::RegisterReboundDelivery {
            delivery: DeliveryId(delivery),
            predecessor: DeliveryId(predecessor),
            destination: destination.into(),
            before_admission,
        },
        RecoveryEvent::NoticeRebound {
            delivery,
            predecessor,
            destination,
            source_pane,
        } => RunTransition::RebindMessageNotice {
            delivery: DeliveryId(delivery),
            predecessor: DeliveryId(predecessor),
            destination: destination.into(),
            source_pane,
        },
        RecoveryEvent::Observed { delivery, outcome } => RunTransition::RecordDeliveryRecovery {
            delivery: DeliveryId(delivery),
            outcome,
        },
    })
}

#[derive(Debug, Clone)]
pub struct DeliveryRecoveryCandidate {
    pub run: RunId,
    pub team_name: Option<String>,
    pub delivery: DeliveryId,
    pub destination: SeatBinding,
    pub task: Task,
    pub root: DeliveryId,
    pub last_outcome: Option<DeliveryRecoveryOutcome>,
}

impl Storage {
    /// Reserve the first offer of a committed rebind successor.
    ///
    /// The existing fenced reoffer path recovers a reservation whose send is interrupted.
    pub async fn reserve_rebound_first_offer(
        &self,
        run: &RunId,
        delivery: &DeliveryId,
        destination: &SeatBinding,
        generation: &str,
        confirm: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<bool, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let mut projection = load_reoffer_run(&mut tx, run).await?;
            if !projection.rebound_delivery_was_unadmitted(delivery)
                || projection.delivery_recovery_target(delivery) != Some(destination)
            {
                return Ok(false);
            }
            require_active(
                &mut tx,
                GatedEventKind::DeliveryFencedOfferReserved.name(),
                FENCED_OFFER_VERSION,
            )
            .await?;
            let entry = NewLedgerEvent {
                event_id: format!("recovery-offer:{}", delivery.0),
                occurred_at: database_time_ms(&mut tx).await?,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(destination.node_id.clone()),
                command_id: None,
                causation_id: Some(delivery.0.clone()),
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::ReserveFencedDeliveryOffer {
                        delivery: delivery.clone(),
                        generation: generation.to_owned(),
                        previous_generation: None,
                    },
                },
            };
            projection
                .apply(&entry.event)
                .map_err(LedgerError::DeliveryTransition)?;
            append_worker_event_in_write(&mut tx, &entry).await?;
            confirm()?;
            Ok(true)
        }
        .await;
        tx.finish(result).await
    }

    /// Read one bounded page of registration identities, retaining the cursor
    /// even when every identity in that page has already finished.
    pub async fn deferred_delivery_candidates(
        &self,
        node: &str,
        after: i64,
        skipped: &mut HashSet<RunId>,
    ) -> Result<(i64, Vec<DeliveryRecoveryCandidate>), LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            const SQL: &str = "SELECT sequence, run_id, event_id FROM azami_ledger_events WHERE node_id = $1 AND sequence > $2 AND event_type IN ('delivery_registered', 'delivery_successor_registered', 'delivery_rebound_registered') ORDER BY sequence LIMIT 32";
            let rows: Vec<(i64, String, String)> = match tx.connection() {
                LedgerConnection::Sqlite(c) => sqlx::query_as(SQL).bind(node).bind(after).fetch_all(c).await,
                LedgerConnection::Postgres(c) => sqlx::query_as(SQL).bind(node).bind(after).fetch_all(c).await,
            }.map_err(|_| LedgerError::Read)?;
            let cursor = rows.last().map_or(0, |row| row.0);
            let mut candidates = Vec::new();
            let mut teams = HashMap::new();
            for (_, run, delivery) in rows {
                let run = RunId(run);
                let Some(projection) =
                    restore_delivery_scan_team(&mut teams, &mut tx, &run, skipped).await?
                else { continue };
                let delivery = DeliveryId(delivery);
                if let Some(destination) = projection.delivery_recovery_target(&delivery) {
                    let (task, _) = projection.delivery_binding(&delivery).ok_or(LedgerError::InvalidEvent)?;
                    candidates.push(DeliveryRecoveryCandidate {
                        last_outcome: projection.delivery_recovery_outcome(&delivery),
                        team_name: projection.name().map(|name| name.as_str().to_owned()),
                        run, root: projection.delivery_root(&delivery).ok_or(LedgerError::InvalidEvent)?.clone(),
                        task: projection.task(task).ok_or(LedgerError::InvalidEvent)?.task().clone(),
                        destination: destination.clone(), delivery,
                    });
                }
            }
            Ok((cursor, candidates))
        }.await;
        tx.finish(result).await
    }

    /// Record only a changed readiness state, then atomically register and
    /// fence a single successor if the definitive evidence remains eligible.
    pub async fn recover_deferred_delivery(
        &self,
        candidate: &DeliveryRecoveryCandidate,
        outcome: DeliveryRecoveryOutcome,
        generation: &str,
        credential: (&str, &[u8; 32]),
        confirm_binding: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<DeliveryId>, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let node = &candidate.destination.node_id;
            crate::workers::require_worker(&mut tx, node, credential.0, credential.1).await?;
            for kind in [
                GatedEventKind::DeliveryRecoveryObserved,
                GatedEventKind::DeliverySuccessorRegistered,
            ] {
                require_active(&mut tx, kind.name(), SCHEMA_VERSION).await?;
            }
            require_active(
                &mut tx,
                GatedEventKind::DeliveryFencedOfferReserved.name(),
                FENCED_OFFER_VERSION,
            )
            .await?;
            let mut projection = load_reoffer_run(&mut tx, &candidate.run).await?;
            // A response retry must not redispatch a committed successor. The
            // existing fenced recovery path owns an offer lost after commit.
            if projection.delivery_recovery_target(&candidate.delivery)
                != Some(&candidate.destination)
            {
                return Ok(None);
            }
            confirm_binding()?;
            let now = database_time_ms(&mut tx).await?;
            if projection.delivery_recovery_outcome(&candidate.delivery) != Some(outcome) {
                let sequence: i64 = match tx.connection() {
                    LedgerConnection::Sqlite(c) => {
                        sqlx::query_scalar(
                            "SELECT COALESCE(MAX(sequence), 0) FROM azami_ledger_events",
                        )
                        .fetch_one(c)
                        .await
                    }
                    LedgerConnection::Postgres(c) => {
                        sqlx::query_scalar(
                            "SELECT COALESCE(MAX(sequence), 0) FROM azami_ledger_events",
                        )
                        .fetch_one(c)
                        .await
                    }
                }
                .map_err(|_| LedgerError::Read)?;
                let event = recovery_entry(
                    candidate,
                    format!("recovery-state:{}:{sequence}", candidate.delivery.0),
                    now,
                    RunTransition::RecordDeliveryRecovery {
                        delivery: candidate.delivery.clone(),
                        outcome,
                    },
                );
                projection
                    .apply(&event.event)
                    .map_err(LedgerError::DeliveryTransition)?;
                append_worker_event_in_write(&mut tx, &event).await?;
            }
            if outcome != DeliveryRecoveryOutcome::Ready {
                return Ok(None);
            }
            let delivery = if projection.rebound_delivery_awaits_first_offer(&candidate.delivery) {
                candidate.delivery.clone()
            } else {
                let hex = hex::encode(Sha256::digest(candidate.delivery.0.as_bytes()));
                let delivery = DeliveryId(format!("delivery:recovery-{hex}"));
                let event = recovery_entry(
                    candidate,
                    delivery.0.clone(),
                    now,
                    RunTransition::RegisterDeliverySuccessor {
                        delivery: delivery.clone(),
                        predecessor: candidate.delivery.clone(),
                    },
                );
                projection
                    .apply(&event.event)
                    .map_err(LedgerError::DeliveryTransition)?;
                append_worker_event_in_write(&mut tx, &event).await?;
                delivery
            };
            let event = recovery_entry(
                candidate,
                format!("recovery-offer:{}", delivery.0),
                now,
                RunTransition::ReserveFencedDeliveryOffer {
                    delivery: delivery.clone(),
                    generation: generation.to_owned(),
                    previous_generation: None,
                },
            );
            projection
                .apply(&event.event)
                .map_err(LedgerError::DeliveryTransition)?;
            append_worker_event_in_write(&mut tx, &event).await?;
            Ok(Some(delivery))
        }
        .await;
        tx.finish(result).await
    }
}

fn recovery_entry(
    candidate: &DeliveryRecoveryCandidate,
    event_id: String,
    occurred_at: i64,
    transition: RunTransition,
) -> NewLedgerEvent {
    NewLedgerEvent {
        event_id,
        occurred_at,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(candidate.destination.node_id.clone()),
        command_id: None,
        causation_id: Some(candidate.delivery.0.clone()),
        event: RunEvent {
            run: candidate.run.clone(),
            transition,
        },
    }
}
