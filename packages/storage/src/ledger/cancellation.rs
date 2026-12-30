//! Versioned cancellation notices and durable first-offer discovery.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct NoticeV1 {
    delivery: String,
    task: String,
    member: String,
    destination: Option<(String, String, String)>,
}

pub(super) fn encode(transition: &RunTransition) -> serde_json::Result<String> {
    let RunTransition::RegisterCancellationNotice {
        delivery,
        task,
        member,
        destination,
    } = transition
    else {
        return Err(serde::ser::Error::custom("Not a cancellation notice"));
    };
    serde_json::to_string(&NoticeV1 {
        delivery: delivery.0.clone(),
        task: task.0.clone(),
        member: member.0.clone(),
        destination: destination
            .as_ref()
            .map(|d| (d.node_id.clone(), d.pane_id.clone(), d.session_id.clone())),
    })
}

pub(super) fn decode(text: &str) -> serde_json::Result<RunTransition> {
    let notice: NoticeV1 = serde_json::from_str(text)?;
    Ok(RunTransition::RegisterCancellationNotice {
        delivery: DeliveryId(notice.delivery),
        task: TaskId(notice.task),
        member: MemberId(notice.member),
        destination: notice
            .destination
            .map(|(node_id, pane_id, session_id)| SeatBinding {
                window_id: None,
                node_id,
                pane_id,
                session_id,
            }),
    })
}

pub(super) fn registration(
    first: &NewLedgerEvent,
    command: &str,
    run: &Run,
) -> Result<NewLedgerEvent, LedgerError> {
    let RunTransition::CancelTask { task, .. } = &first.event.transition else {
        return Err(LedgerError::InvalidCommand);
    };
    let member = run
        .task(task)
        .ok_or(LedgerError::InvalidEvent)?
        .task()
        .member
        .clone();
    let destination = run.seat_binding(&member).map(|seat| SeatBinding {
        window_id: None,
        ..seat.clone()
    });
    let delivery = DeliveryId(format!("delivery:cancel:{command}"));
    Ok(NewLedgerEvent {
        event_id: delivery.0.clone(),
        node_id: destination.as_ref().map(|d| d.node_id.clone()),
        causation_id: Some(first.event_id.clone()),
        event: RunEvent {
            run: first.event.run.clone(),
            transition: RunTransition::RegisterCancellationNotice {
                delivery,
                task: task.clone(),
                member,
                destination,
            },
        },
        ..first.clone()
    })
}

#[derive(Debug, Clone)]
pub struct CancellationOffer {
    pub run: RunId,
    pub team_name: Option<String>,
    pub delivery: DeliveryId,
    pub destination: SeatBinding,
    pub task: TaskId,
    pub member: MemberId,
    pub reason: String,
    pub(super) following_task: Option<DeliveryId>,
}

pub(super) fn cancellation_offer(
    run: &Run,
    delivery: DeliveryId,
) -> Result<CancellationOffer, LedgerError> {
    let (task, destination) = run
        .delivery_binding(&delivery)
        .ok_or(LedgerError::InvalidEvent)?;
    let work = run.task(task).ok_or(LedgerError::InvalidEvent)?;
    Ok(CancellationOffer {
        run: run.id().clone(),
        team_name: run.name().map(|name| name.as_str().to_owned()),
        delivery,
        destination: destination.clone(),
        task: task.clone(),
        member: work.task().member.clone(),
        reason: work.cancellation_reason().unwrap_or_default().into(),
        following_task: None,
    })
}

impl Storage {
    /// Bounded durable discovery; a zero cursor means start another sweep.
    pub async fn cancellation_offer_candidates(
        &self,
        node: &str,
        generation: &str,
        after: i64,
        skipped: &mut HashSet<RunId>,
    ) -> Result<(i64, Vec<CancellationOffer>), LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            const SQL: &str = "SELECT sequence, run_id, event_id FROM azami_ledger_events WHERE node_id = $1 AND sequence > $2 AND event_type = 'cancellation_notice_registered' ORDER BY sequence LIMIT 32";
            let rows: Vec<(i64,String,String)> = match tx.connection() {
                LedgerConnection::Sqlite(c) => sqlx::query_as(SQL).bind(node).bind(after).fetch_all(c).await,
                LedgerConnection::Postgres(c) => sqlx::query_as(SQL).bind(node).bind(after).fetch_all(c).await,
            }.map_err(|_| LedgerError::Read)?;
            let cursor = rows.last().map_or(0, |r| r.0);
            let mut candidates = Vec::new();
            let mut teams = HashMap::new();
            for (_, run, delivery) in rows {
                let run = RunId(run); let delivery = DeliveryId(delivery);
                let Some(projection) =
                    restore_delivery_scan_team(&mut teams, &mut tx.0, &run, skipped).await?
                else { continue };
                if projection.cancellation_offer_target(&delivery, generation).is_some() {
                    candidates.push(cancellation_offer(&projection, delivery)?);
                }
            }
            Ok((cursor,candidates))
        }.await;
        tx.finish(result).await
    }

    /// Conditional first reservation or fenced reoffer. No input precedes commit.
    pub async fn reserve_cancellation_offer(
        &self,
        candidate: &CancellationOffer,
        generation: &str,
        credential: (&str, &[u8; 32]),
        supported: bool,
        confirm_binding: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<bool, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let node = &candidate.destination.node_id;
            crate::workers::require_worker(&mut tx, node, credential.0, credential.1).await?;
            let mut run = load_reoffer_run(&mut tx, &candidate.run).await?;
            let Some(previous) = run.cancellation_offer_target(&candidate.delivery, generation)
            else {
                return Ok(false);
            };
            if run.delivery_binding(&candidate.delivery).map(|(_, d)| d)
                != Some(&candidate.destination)
            {
                return Ok(false);
            }
            if let Some(following) = &candidate.following_task
                && !run
                    .delivery_recovery_target(following)
                    .is_some_and(|window| {
                        window.same_delivery_window(&candidate.destination)
                            && run.has_earlier_pending_cancellation(
                                window,
                                Some(following),
                                |notice, _| notice == &candidate.delivery,
                            )
                    })
            {
                return Ok(false);
            }
            confirm_binding()?;
            let transition = if supported {
                require_active(
                    &mut tx,
                    GatedEventKind::DeliveryFencedOfferReserved.name(),
                    FENCED_OFFER_VERSION,
                )
                .await?;
                RunTransition::ReserveFencedDeliveryOffer {
                    delivery: candidate.delivery.clone(),
                    generation: generation.into(),
                    previous_generation: previous.clone(),
                }
            } else {
                require_active(
                    &mut tx,
                    GatedEventKind::CancellationNoticeUnsupported.name(),
                    SCHEMA_VERSION,
                )
                .await?;
                RunTransition::DeferDelivery {
                    delivery: candidate.delivery.clone(),
                    generation: previous.clone(),
                    reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
                }
            };
            let event = NewLedgerEvent {
                event_id: format!("cancel-offer:{}:{generation}", candidate.delivery.0),
                occurred_at: database_time_ms(&mut tx).await?,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(node.clone()),
                command_id: None,
                causation_id: Some(candidate.delivery.0.clone()),
                event: RunEvent {
                    run: candidate.run.clone(),
                    transition,
                },
            };
            run.apply(&event.event)
                .map_err(LedgerError::DeliveryTransition)?;
            append_worker_event_in_write(&mut tx, &event).await?;
            Ok(supported)
        }
        .await;
        tx.finish(result).await
    }
}

// Separate gated kind: historical delivery_deferred v1 payloads stay frozen.
#[derive(Serialize, Deserialize)]
struct UnsupportedV1 {
    delivery: String,
    generation: Option<String>,
}

pub(super) fn encode_unsupported(
    delivery: &DeliveryId,
    generation: &Option<String>,
) -> serde_json::Result<String> {
    serde_json::to_string(&UnsupportedV1 {
        delivery: delivery.0.clone(),
        generation: generation.clone(),
    })
}

pub(super) fn decode_unsupported(text: &str) -> serde_json::Result<RunTransition> {
    let facts: UnsupportedV1 = serde_json::from_str(text)?;
    Ok(RunTransition::DeferDelivery {
        delivery: DeliveryId(facts.delivery),
        generation: facts.generation,
        reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_notice_has_a_separate_versioned_codec() {
        let delivery = DeliveryId("notice".into());
        let generation = Some("worker".into());
        let transition = RunTransition::DeferDelivery {
            delivery: delivery.clone(),
            generation: generation.clone(),
            reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
        };
        let payload = encode_unsupported(&delivery, &generation).unwrap();
        assert_eq!(decode_unsupported(&payload).unwrap(), transition);
        assert_eq!(
            transition_fields(&transition).0,
            "cancellation_notice_unsupported"
        );
        assert_eq!(transition_schema_version(&transition), 1);
        assert!(v1::encode(&transition).is_err());
    }
}
