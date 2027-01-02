//! Versioned recovery records and atomic successor reservation.

use super::*;
use azami_formation::{DeliveryRecoveryOutcome, WindowTaskOrder};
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
    },
    ReboundBeforeAdmission {
        delivery: String,
        predecessor: String,
        destination: v1::Binding,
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
        } => {
            let delivery = delivery.0.clone();
            let predecessor = predecessor.0.clone();
            let destination = destination.into();
            if *before_admission {
                RecoveryEvent::ReboundBeforeAdmission {
                    delivery,
                    predecessor,
                    destination,
                }
            } else {
                RecoveryEvent::Rebound {
                    delivery,
                    predecessor,
                    destination,
                }
            }
        }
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
        } => RunTransition::RegisterReboundDelivery {
            delivery: DeliveryId(delivery),
            predecessor: DeliveryId(predecessor),
            destination: destination.into(),
            before_admission: false,
        },
        RecoveryEvent::ReboundBeforeAdmission {
            delivery,
            predecessor,
            destination,
        } => RunTransition::RegisterReboundDelivery {
            delivery: DeliveryId(delivery),
            predecessor: DeliveryId(predecessor),
            destination: destination.into(),
            before_admission: true,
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
    pub registration_sequence: i64,
    pub waiting_for_earlier_work: bool,
    pub blocking_cancellation: Option<CancellationOffer>,
    pub has_fenced_offer: bool,
    pub deferral: Option<azami_formation::DeliveryDeferralReason>,
    pub run: RunId,
    pub team_name: Option<String>,
    pub delivery: DeliveryId,
    pub destination: SeatBinding,
    pub task: Task,
    pub root: DeliveryId,
    /// Earlier offers in the same recovery chain. Retries keep slowing down
    /// when each refused offer gets a new successor.
    pub prior_attempts: u32,
    pub last_outcome: Option<DeliveryRecoveryOutcome>,
}

async fn delivery_registration_sequence(
    connection: LedgerConnection<'_>,
    delivery: &DeliveryId,
) -> Result<Option<i64>, LedgerError> {
    const SQL: &str = "SELECT sequence FROM azami_ledger_events WHERE event_id = $1";
    match connection {
        LedgerConnection::Sqlite(c) => {
            sqlx::query_scalar(SQL)
                .bind(&delivery.0)
                .fetch_optional(c)
                .await
        }
        LedgerConnection::Postgres(c) => {
            sqlx::query_scalar(SQL)
                .bind(&delivery.0)
                .fetch_optional(c)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)
}

// Check the Message hold and only read histories of other Teams seated in this window.
pub(super) async fn window_has_earlier_delivery(
    transaction: &mut LedgerTransaction,
    run: &RunId,
    destination: &SeatBinding,
    before: Option<&DeliveryId>,
    check_registration: bool,
    order: WindowTaskOrder<'_>,
    histories: &mut HashMap<RunId, Option<Arc<Run>>>,
) -> Result<bool, LedgerError> {
    let clock = match transaction.connection() {
        LedgerConnection::Sqlite(_) => SQLITE_DATABASE_TIME,
        LedgerConnection::Postgres(_) => POSTGRES_DATABASE_TIME,
    };
    let hold = i64::from(messages::AGENT_UNAVAILABLE_RETRY_MS);
    let sql = format!("SELECT gate.active, EXISTS (
          SELECT 1 FROM azami_delivery_seats AS seat
          JOIN azami_direct_deliveries AS d USING (team_id, member_id)
          JOIN azami_messages AS m ON m.sequence = d.message_sequence
          WHERE seat.node_id = $1
            AND ((seat.window_id IS NOT NULL AND seat.window_id = $3)
              OR ((seat.window_id IS NULL OR $3 IS NULL) AND seat.pane_id = $4 AND seat.session_id = $5))
            AND d.kind = 'message' AND d.state = 'waiting' AND d.offer_route = 'direct'
            AND d.input_unknown = 2 AND d.started_ms IS NULL AND d.reason IN ($11, $12)
            AND m.body_swept = 0 AND m.expires_ms > ({clock})
            AND d.outcome_ms + {hold} > ({clock})
        ) AS held_message, peers.team_id
        FROM (SELECT NOT $6 OR EXISTS (
            SELECT 1 FROM azami_ledger_active_events WHERE event_type = $7 AND schema_version = $8
        ) AS active) AS gate
        LEFT JOIN (
            SELECT DISTINCT seat.team_id FROM azami_delivery_seats AS seat
            WHERE seat.node_id = $1 AND seat.team_id <> $2
              AND EXISTS (
                SELECT 1 FROM azami_ledger_events AS event
                WHERE event.run_id = seat.team_id
                  AND (
                      event.event_type IN ('delivery_capacity_deferred', 'delivery_deferred')
                      OR ($9 AND event.event_type = $10)
                  )
              )
              AND (
                (window_id IS NOT NULL AND window_id = $3)
                OR ((window_id IS NULL OR $3 IS NULL) AND pane_id = $4 AND session_id = $5)
            )
        ) AS peers ON TRUE");
    let rows: Vec<(bool, bool, Option<String>)> = match transaction.connection() {
        LedgerConnection::Sqlite(c) => {
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(&destination.node_id)
                .bind(&run.0)
                .bind(&destination.window_id)
                .bind(&destination.pane_id)
                .bind(&destination.session_id)
                .bind(check_registration)
                .bind(GatedEventKind::DeliveryRegistered.name())
                .bind(SCHEMA_VERSION)
                .bind(!matches!(order, WindowTaskOrder::Capacity))
                .bind(GatedEventKind::DeliveryFencedOfferReserved.name())
                .bind(messages::direct::reason::AGENT_UNAVAILABLE)
                .bind(messages::direct::reason::RECEIVER_BUSY)
                .fetch_all(c)
                .await
        }
        LedgerConnection::Postgres(c) => {
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(&destination.node_id)
                .bind(&run.0)
                .bind(&destination.window_id)
                .bind(&destination.pane_id)
                .bind(&destination.session_id)
                .bind(check_registration)
                .bind(GatedEventKind::DeliveryRegistered.name())
                .bind(SCHEMA_VERSION)
                .bind(!matches!(order, WindowTaskOrder::Capacity))
                .bind(GatedEventKind::DeliveryFencedOfferReserved.name())
                .bind(messages::direct::reason::AGENT_UNAVAILABLE)
                .bind(messages::direct::reason::RECEIVER_BUSY)
                .fetch_all(c)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)?;
    if !rows.first().is_some_and(|(active, _, _)| *active) {
        return Err(LedgerError::EventKindUnavailable);
    }
    if rows
        .first()
        .is_some_and(|(_, held_message, _)| *held_message)
    {
        return Ok(true);
    }
    let teams = rows.into_iter().filter_map(|(_, _, team)| team);
    let mut skipped = HashSet::new();
    let mut before_sequence = None;
    for team in teams {
        let Some(projection) =
            restore_delivery_scan_team(histories, transaction, &RunId(team), &mut skipped).await?
        else {
            continue;
        };
        let mut earlier = projection
            .pending_window_task_roots(destination, order)
            .peekable();
        let Some(before) = before else {
            if earlier.peek().is_some() {
                return Ok(true);
            }
            continue;
        };
        for root in earlier {
            let limit = match before_sequence {
                Some(sequence) => sequence,
                None => {
                    let sequence = delivery_registration_sequence(transaction.connection(), before)
                        .await?
                        .ok_or(LedgerError::InvalidEvent)?;
                    before_sequence = Some(sequence);
                    sequence
                }
            };
            if delivery_registration_sequence(transaction.connection(), root)
                .await?
                .is_some_and(|sequence| sequence < limit)
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

impl Storage {
    /// Look up the existing registration cursor after a Worker reports capacity.
    pub async fn delivery_registration_sequence(
        &self,
        delivery: &DeliveryId,
    ) -> Result<Option<i64>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = delivery_registration_sequence(tx.connection(), delivery).await;
        tx.finish(result).await
    }

    /// Return the registration sequence and current recovery destination of a
    /// committed Delivery's latest attempt, so post-admission deferrals can wake
    /// targeted scans even when the seat moved.
    pub async fn delivery_recovery_wake_target(
        &self,
        delivery: &DeliveryId,
    ) -> Result<Option<(i64, azami_formation::SeatBinding)>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            const SQL: &str =
                "SELECT sequence, run_id FROM azami_ledger_events WHERE event_id = $1";
            let row: Option<(i64, String)> = match tx.connection() {
                LedgerConnection::Sqlite(c) => {
                    sqlx::query_as(SQL)
                        .bind(&delivery.0)
                        .fetch_optional(c)
                        .await
                }
                LedgerConnection::Postgres(c) => {
                    sqlx::query_as(SQL)
                        .bind(&delivery.0)
                        .fetch_optional(c)
                        .await
                }
            }
            .map_err(|_| LedgerError::Read)?;
            let Some((sequence, run)) = row else {
                return Ok(None);
            };
            let mut teams = HashMap::new();
            let mut skipped = HashSet::new();
            let Some(projection) =
                restore_delivery_scan_team(&mut teams, &mut tx.0, &RunId(run), &mut skipped)
                    .await?
            else {
                return Ok(None);
            };
            let mut head = delivery;
            while let Some(next) = projection.delivery_successor(head) {
                head = next;
            }
            let Some(binding) = projection.delivery_recovery_target(head).cloned() else {
                return Ok(None);
            };
            let sequence = if head == delivery {
                sequence
            } else {
                delivery_registration_sequence(tx.connection(), head)
                    .await?
                    .ok_or(LedgerError::InvalidEvent)?
            };
            Ok(Some((sequence, binding)))
        }
        .await;
        tx.finish(result).await
    }

    /// Read one bounded page of registration identities, retaining the cursor
    /// even when every identity in that page has already finished.
    pub async fn deferred_delivery_candidates(
        &self,
        node: &str,
        generation: &str,
        order_probe: Option<azami_formation::WindowTaskProbe<'_>>,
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
            for (registration_sequence, run, delivery) in rows {
                #[cfg(test)]
                super::delivery_scan_tests::pause_candidate_page().await;
                let run = RunId(run);
                let Some(projection) =
                    restore_delivery_scan_team(&mut teams, &mut tx.0, &run, skipped).await?
                else { continue };
                let delivery = DeliveryId(delivery);
                if let Some(destination) = projection.delivery_recovery_target(&delivery) {
                    let (task, _) = projection.delivery_binding(&delivery).ok_or(LedgerError::InvalidEvent)?;
                    let root = projection.delivery_root(&delivery).ok_or(LedgerError::InvalidEvent)?.clone();
                    let mut candidate = DeliveryRecoveryCandidate {
                        registration_sequence,
                        waiting_for_earlier_work: projection.has_earlier_window_task(
                            destination, Some(&delivery), WindowTaskOrder::Recovery(generation, order_probe),
                        ),
                        blocking_cancellation: None,
                        has_fenced_offer: projection.fenced_delivery_generation(&delivery).is_some(),
                        deferral: projection.delivery_deferral_reason(&delivery),
                        // Ready allowed the offer that was then refused. It is not a failed check.
                        last_outcome: projection
                            .delivery_recovery_outcome(&delivery)
                            .filter(|outcome| *outcome != DeliveryRecoveryOutcome::Ready),
                        team_name: projection.name().map(|name| name.as_str().to_owned()),
                        prior_attempts: projection.delivery_prior_attempts(&delivery),
                        run, root,
                        task: projection.task(task).ok_or(LedgerError::InvalidEvent)?.task().clone(),
                        destination: destination.clone(), delivery,
                    };
                    if candidate.waiting_for_earlier_work
                        && !candidate.has_fenced_offer
                        && candidate.deferral == Some(DeliveryDeferralReason::ObservationUnavailable)
                        && let Some(probe) = order_probe
                        && let Some(notice) = projection.earliest_pending_cancellation(
                            destination, &candidate.delivery, |notice, prior| {
                                prior != Some(generation) && probe(
                                    generation, notice, destination,
                                    azami_formation::WindowTaskProbeKind::Cancellation { needs_reservation: true },
                                )
                            },
                        )
                    {
                        let mut offer = cancellation::cancellation_offer(projection, notice.clone())?;
                        offer.following_task = Some(candidate.delivery.clone());
                        candidate.blocking_cancellation = Some(offer);
                    }
                    if !candidate.waiting_for_earlier_work {
                        candidate.waiting_for_earlier_work = window_has_earlier_delivery(
                            &mut tx.0, &candidate.run, &candidate.destination,
                            Some(&candidate.root), false, WindowTaskOrder::Recovery(generation, order_probe), &mut teams,
                        ).await?;
                    }
                    candidates.push(candidate);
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
        order_probe: Option<azami_formation::WindowTaskProbe<'_>>,
        mut confirm_binding: impl FnMut(Option<&DeliveryId>) -> Result<(), LedgerError> + Send,
    ) -> Result<
        (
            Option<DeliveryId>,
            Option<azami_formation::message::MessageEndpoint>,
        ),
        LedgerError,
    > {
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
            // A first input may have reached the window before its receipt arrives.
            if super::messages::direct::first_input::reserved(&mut tx, &candidate.delivery)
                .await
                .map_err(|_| LedgerError::Read)?
            {
                return Ok((None, None));
            }
            let mut projection = load_reoffer_run(&mut tx, &candidate.run).await?;
            // A response retry must not redispatch a committed successor. The
            // existing fenced recovery path owns an offer lost after commit.
            if projection.delivery_recovery_target(&candidate.delivery)
                != Some(&candidate.destination)
                || projection.has_earlier_window_task(
                    &candidate.destination,
                    Some(&candidate.delivery),
                    WindowTaskOrder::Recovery(generation, order_probe),
                )
                || window_has_earlier_delivery(
                    &mut tx.0,
                    &candidate.run,
                    &candidate.destination,
                    Some(&candidate.root),
                    false,
                    WindowTaskOrder::Recovery(generation, order_probe),
                    &mut HashMap::new(),
                )
                .await?
            {
                return Ok((None, None));
            }
            confirm_binding(None)?;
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
                let notice = super::messages::direct::register_task_failure(
                    &mut tx,
                    &projection,
                    &candidate.delivery,
                    false,
                )
                .await?;
                return Ok((None, notice));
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
            confirm_binding(Some(&delivery))?;
            Ok((Some(delivery), None))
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
