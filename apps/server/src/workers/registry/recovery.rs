//! Read-only deferred recovery checks on the existing Worker subscription.
use super::*;
use azami_formation::DeliveryRecoveryOutcome;
use azami_protocol::{WORKER_DELIVERY_RECOVERY_CAPABILITY, azami::v1::DeliveryAction};
use azami_storage::DeliveryRecoveryCandidate;
use core::mem::DropGuard;

#[derive(Clone)]
pub(super) struct RecoveryCheck {
    pub candidate: DeliveryRecoveryCandidate,
    pub generation: String,
    pub id: String,
    pub revision: BindingRevision,
    pub deadline: Instant,
    pub result: Option<Option<Delivery>>,
    pub processing: bool,
    pub capacity_triggered: bool,
}

#[derive(Default)]
pub(super) struct DeferredRecovery {
    cursor: i64,
    capacity_scan_after: Option<i64>,
    checks: u64,
    due: HashMap<DeliveryId, (Instant, u32)>,
}

impl DeferredRecovery {
    fn advance_cursor(&mut self, capacity_scan: bool, next: i64) {
        if capacity_scan {
            self.capacity_scan_after = (next != 0).then_some(next);
        } else {
            self.cursor = next;
        }
    }
}

impl WorkerConnections {
    pub(crate) fn recovery_supported(&self, node: &str) -> Option<bool> {
        let nodes = self.nodes();
        let node = nodes
            .get(node)
            .filter(|node| node.has_live_connection(Instant::now()))?;
        Some(
            node.connection
                .as_ref()?
                .capabilities
                .iter()
                .any(|cap| cap == WORKER_DELIVERY_RECOVERY_CAPABILITY),
        )
    }

    pub(super) fn recovery_check_pending(&self, node: &str, generation: &str) -> bool {
        self.recovery_checks
            .lock()
            .unwrap()
            .get(node)
            .is_some_and(|check| check.generation == generation)
    }

    pub(crate) fn recovery_is_gated(&self, delivery: &str) -> bool {
        self.recovery_unavailable
            .lock()
            .unwrap()
            .contains(&DeliveryId(delivery.into()))
    }

    pub(crate) fn recovery_next_retry(&self, delivery: &str) -> Option<i64> {
        self.recovery_schedule
            .lock()
            .unwrap()
            .get(&DeliveryId(delivery.into()))
            .copied()
    }

    pub(super) fn recovery_check(
        &self,
        node: &str,
        generation: &str,
        id: &str,
    ) -> Option<RecoveryCheck> {
        self.recovery_checks
            .lock()
            .unwrap()
            .get(node)
            .filter(|check| check.generation == generation && check.id == id)
            .cloned()
    }

    pub(crate) async fn complete_recovery_check(
        self: &Arc<Self>,
        storage: &Storage,
        node: &str,
        identity: (&str, &str, &str),
        outcome: DeliveryRecoveryOutcome,
        credential: (&str, &[u8; 32]),
    ) -> Result<Option<azami_formation::message::MessageEndpoint>, ConnectError> {
        let (generation, id, delivery) = identity;
        let check = {
            let mut checks = self.recovery_checks.lock().unwrap();
            let Some(check) = checks
                .get_mut(node)
                .filter(|check| check.generation == generation && check.id == id)
            else {
                return Ok(None);
            };
            if check.candidate.delivery.0 != delivery {
                return Err(super::super::delivery_receipt_error(
                    azami_application::DeliveryReceiptError::InvalidCommand,
                ));
            }
            if check.result.is_some() || check.processing {
                return Ok(None);
            }
            // Claim under the same lock used by expiry, before any database wait.
            check.processing = true;
            check.clone()
        };
        // An interrupted transaction may have committed without returning its result.
        // Retire that generation so durable fenced reoffer owns the uncertain reservation.
        let completion = DropGuard::new((), |()| self.request_disconnect(node, generation));
        let confirm = || {
            (self
                .recovery_binding(&check.candidate.destination, generation)
                .as_ref()
                == Some(&check.revision)
                && self.recovery_check(node, generation, id).is_some())
            .then_some(())
            .ok_or(LedgerError::WorkerDeliveryConnectionExpired)
        };
        let (successor, notice) = match storage
            .recover_deferred_delivery(&check.candidate, outcome, generation, credential, confirm)
            .await
        {
            Ok(successor) => {
                self.recovery_unavailable
                    .lock()
                    .unwrap()
                    .remove(&check.candidate.delivery);
                successor
            }
            Err(LedgerError::EventKindUnavailable) => {
                self.recovery_unavailable
                    .lock()
                    .unwrap()
                    .insert(check.candidate.delivery.clone());
                (None, None)
            }
            Err(error) => return Err(recovery_error(error)),
        };
        #[cfg(test)]
        self.pause_after_recovery_commit().await;
        let short_reference = if successor.is_some() {
            let candidate = &check.candidate;
            storage
                .task_delivery_reference(
                    &candidate.run,
                    &candidate.task.id,
                    &candidate.task.member,
                    &candidate.destination,
                )
                .await
                .unwrap_or_default()
                .map_or_else(String::new, |reference| reference.to_string())
        } else {
            String::new()
        };
        let capabilities = self.capabilities(node, generation)?;
        let offer = successor.map(|delivery| {
            let mut offer = recovery_offer(&check.candidate);
            offer.delivery_id = delivery.0;
            offer.short_reference = short_reference;
            offer.owned_binding_revision =
                owned_offer_revision(&check.candidate.destination, &check.revision);
            offer.action =
                handoff_action(&capabilities, offer.owned_binding_revision.is_some()).into();
            offer
        });
        if let Some(current) = self.recovery_checks.lock().unwrap().get_mut(node)
            && current.id == id
            && current.generation == generation
            && (offer.is_some() || current.result.is_none())
        {
            current.result = Some(offer);
            current.processing = false;
        }
        self.wake_delivery_recovery(node, Some(generation));
        DropGuard::dismiss(completion);
        Ok(notice)
    }
}

impl DeliveryRecovery {
    pub(super) async fn next_deferred_offer(&mut self) -> Result<Option<Delivery>, ConnectError> {
        if !self
            .connections
            .capabilities(&self.node, &self.generation)?
            .iter()
            .any(|cap| cap == WORKER_DELIVERY_RECOVERY_CAPABILITY)
        {
            return Ok(None);
        }
        let now = self.connections.recovery_now();
        {
            let mut checks = self.connections.recovery_checks.lock().unwrap();
            if let Some(check) = checks.get(&self.node) {
                if check.generation == self.generation {
                    if let Some(result) = &check.result {
                        let offer = result.clone();
                        let predecessor = check.candidate.delivery.clone();
                        let capacity_triggered = check.capacity_triggered;
                        checks.remove(&self.node);
                        if let Some(offer) = offer {
                            self.connections
                                .recovery_schedule
                                .lock()
                                .unwrap()
                                .remove(&predecessor);
                            self.deferred.due.remove(&predecessor);
                            if capacity_triggered
                                && let Ok(connection) = current(
                                    &mut self.connections.nodes(),
                                    &self.node,
                                    &self.generation,
                                )
                            {
                                connection.capacity_reoffer =
                                    Some(DeliveryId(offer.delivery_id.clone()));
                            }
                            self.in_flight = Some(InFlightReoffer {
                                run: azami_formation::RunId(offer.run_id.clone()),
                                delivery: DeliveryId(offer.delivery_id.clone()),
                                deadline: now + self.admission_wait,
                                retry: RECOVERY_RETRY_INITIAL,
                                waiting_at_sequence: None,
                            });
                            return Ok(Some(offer));
                        }
                    } else if check.processing || now < check.deadline {
                        return Ok(None);
                    } else {
                        // Losing a read-only response does not prove anything
                        // about input. Retry only this non-submitting check.
                        checks.remove(&self.node);
                    }
                } else {
                    checks.remove(&self.node);
                }
            }
        }
        let (subscription_has_room, worker_released, queued_task_scan_after) = {
            let mut nodes = self.connections.nodes();
            let connection = current(&mut nodes, &self.node, &self.generation)?;
            let room = connection
                .deliveries
                .as_ref()
                .is_some_and(|sender| sender.capacity() > 0);
            let after = if room {
                connection.queued_task_scan_after.take()
            } else {
                None
            };
            (
                room,
                connection.worker_capacity == WorkerCapacity::Released,
                after,
            )
        };
        if let Some(after) = queued_task_scan_after {
            // Begin near the committed overflow rather than replaying historical pages.
            self.deferred.capacity_scan_after = Some(
                self.deferred
                    .capacity_scan_after
                    .map_or(after, |pending| pending.min(after)),
            );
        }
        let scanning_capacity = self.deferred.capacity_scan_after.is_some();
        let (cursor, candidates) = self
            .storage
            .deferred_delivery_candidates(
                &self.node,
                self.deferred
                    .capacity_scan_after
                    .unwrap_or(self.deferred.cursor),
                &mut self.unreadable_teams,
            )
            .await
            .map_err(recovery_error)?;
        let mut next_cursor = cursor;
        for candidate in candidates {
            let first_check = candidate.last_outcome.is_none()
                && self
                    .deferred
                    .due
                    .get(&candidate.delivery)
                    .is_none_or(|(_, attempts)| *attempts == 0);
            let subscription_full =
                first_check && candidate.deferral == Some(DeliveryDeferralReason::WorkerQueueFull);
            let released_worker_slot = first_check
                && worker_released
                && candidate.deferral == Some(DeliveryDeferralReason::WorkerAtCapacity);
            let capacity_triggered =
                (subscription_full && subscription_has_room) || released_worker_slot;
            if subscription_full && !subscription_has_room {
                // Revisit this page on the next stream-slot or post-commit wake.
                next_cursor = next_cursor.min(candidate.registration_sequence - 1);
                continue;
            }
            let due = self
                .deferred
                .due
                .entry(candidate.delivery.clone())
                .or_insert((
                    if capacity_triggered {
                        now
                    } else {
                        now + Duration::from_secs(if candidate.last_outcome.is_some() {
                            60
                        } else {
                            1
                        })
                    },
                    0,
                ));
            if capacity_triggered {
                self.connections
                    .recovery_schedule
                    .lock()
                    .unwrap()
                    .remove(&candidate.delivery);
            } else {
                self.connections.recovery_schedule.lock().unwrap().insert(
                    candidate.delivery.clone(),
                    now_ms()?
                        + i64::try_from(due.0.saturating_duration_since(now).as_millis())
                            .unwrap_or(i64::MAX),
                );
            }
            if !capacity_triggered && now < due.0 {
                continue;
            }
            let Some(revision) = self
                .connections
                .recovery_binding(&candidate.destination, &self.generation)
            else {
                continue;
            };
            if ExternalSession::classify(&candidate.destination.session_id).is_owned_codex()
                && !self
                    .connections
                    .refresh_owned_delivery_events(&self.storage)
                    .await
                    .map_err(recovery_error)?
            {
                due.0 = now + RECOVERY_RETRY_MAX;
                continue;
            }
            if released_worker_slot {
                current(&mut self.connections.nodes(), &self.node, &self.generation)?
                    .worker_capacity = WorkerCapacity::Waiting;
            }
            if capacity_triggered {
                next_cursor = next_cursor.min(candidate.registration_sequence);
            }
            self.deferred.checks += 1;
            let id = format!("{}:{}", self.generation, self.deferred.checks);
            let mut offer = recovery_offer(&candidate);
            offer.owned_binding_revision = owned_offer_revision(&candidate.destination, &revision);
            offer.short_reference = self
                .lifecycle
                .task_delivery_reference(
                    &candidate.run,
                    &candidate.task.id,
                    &candidate.task.member,
                    &candidate.destination,
                )
                .await
                .map_or_else(String::new, |reference| reference.to_string());
            offer.action = DeliveryAction::CheckRecovery.into();
            offer.recovery_check_id = id.clone();
            due.1 = due.1.saturating_add(1);
            due.0 = now + Duration::from_secs(1_u64 << due.1.min(6)).min(Duration::from_secs(60));
            self.connections.recovery_checks.lock().unwrap().insert(
                self.node.clone(),
                RecoveryCheck {
                    candidate,
                    generation: self.generation.clone(),
                    id,
                    revision,
                    deadline: now + self.admission_wait,
                    result: None,
                    processing: false,
                    capacity_triggered,
                },
            );
            self.deferred.advance_cursor(scanning_capacity, next_cursor);
            return Ok(Some(offer));
        }
        self.deferred.advance_cursor(scanning_capacity, next_cursor);
        Ok(None)
    }
}

fn recovery_offer(candidate: &DeliveryRecoveryCandidate) -> Delivery {
    let command = candidate.root.0.trim_prefix("delivery:");
    let mut offer = crate::run_commands::task_offer(
        &candidate.run,
        command,
        &candidate.task.id.0,
        &candidate.task.member.0,
        &candidate.destination,
        candidate.task.summary.clone(),
    );
    offer.delivery_id.clone_from(&candidate.delivery.0);
    offer.destination_team_name = candidate.team_name.clone().unwrap_or_default();
    offer
}
