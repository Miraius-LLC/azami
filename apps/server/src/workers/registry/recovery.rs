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
}

#[derive(Default)]
pub(super) struct DeferredRecovery {
    cursor: i64,
    checks: u64,
    due: HashMap<DeliveryId, (Instant, u32)>,
    first_checks: VecDeque<FirstRecoveryCheck>,
}

struct FirstRecoveryCheck {
    due: Instant,
    run: RunId,
    delivery: DeliveryId,
}

impl DeferredRecovery {
    pub(super) fn next_first_check(&self) -> Option<Instant> {
        self.first_checks.iter().map(|check| check.due).min()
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
    ) -> Result<(), ConnectError> {
        let (generation, id, delivery) = identity;
        let check = {
            let mut checks = self.recovery_checks.lock().unwrap();
            let Some(check) = checks
                .get_mut(node)
                .filter(|check| check.generation == generation && check.id == id)
            else {
                return Ok(());
            };
            if check.candidate.delivery.0 != delivery {
                return Err(super::super::delivery_receipt_error(
                    azami_application::DeliveryReceiptError::InvalidCommand,
                ));
            }
            if check.result.is_some() || check.processing {
                return Ok(());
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
        let successor = match storage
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
                None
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
        let offer = successor.map(|delivery| {
            let mut offer = recovery_offer(&check.candidate);
            offer.delivery_id = delivery.0;
            offer.short_reference = short_reference;
            offer.action = DeliveryAction::FencedHandOff.into();
            offer.owned_binding_revision =
                owned_offer_revision(&check.candidate.destination, &check.revision);
            offer
        });
        let published = {
            let mut checks = self.recovery_checks.lock().unwrap();
            if let Some(current) = checks.get_mut(node)
                && current.id == id
                && current.generation == generation
                && (offer.is_some() || current.result.is_none())
            {
                current.result = Some(offer);
                current.processing = false;
                true
            } else {
                false
            }
        };
        if published && let Ok(connection) = current(&mut self.nodes(), node, generation) {
            connection.observations_changed.send_modify(|_| {});
        }
        DropGuard::dismiss(completion);
        Ok(())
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
        let completed = {
            let mut checks = self.connections.recovery_checks.lock().unwrap();
            match checks.get(&self.node) {
                Some(check) if check.generation == self.generation && check.result.is_some() => {
                    checks.remove(&self.node)
                }
                Some(check)
                    if check.generation == self.generation
                        && (check.processing || now < check.deadline) =>
                {
                    return Ok(None);
                }
                // Losing a read-only response does not prove anything about
                // input. Retry only this non-submitting check.
                Some(_) => {
                    checks.remove(&self.node);
                    None
                }
                None => None,
            }
        };
        if let Some(check) = completed
            && let Some(Some(offer)) = check.result
        {
            // The successor is committed. A replaced route must recover it
            // through the Ledger instead of publishing it on this stream.
            if self
                .connections
                .recovery_binding(&check.candidate.destination, &self.generation)
                .as_ref()
                != Some(&check.revision)
            {
                return Err(recovery_error(LedgerError::WorkerDeliveryConnectionExpired));
            }
            self.connections
                .recovery_schedule
                .lock()
                .unwrap()
                .remove(&check.candidate.delivery);
            self.deferred.due.remove(&check.candidate.delivery);
            self.in_flight = Some(InFlightReoffer {
                run: RunId(offer.run_id.clone()),
                delivery: DeliveryId(offer.delivery_id.clone()),
                deadline: now + self.admission_wait,
                retry: RECOVERY_RETRY_INITIAL,
                waiting_at_sequence: None,
            });
            return Ok(Some(offer));
        }
        // The regular cursor may have advanced past this page. Re-read only
        // the scheduled Delivery before publishing its first check.
        // When several deadlines have passed, retain the scan's discovery
        // order even if an older Delivery had a longer reconstructed delay.
        while let Some(index) = self
            .deferred
            .first_checks
            .iter()
            .position(|check| check.due <= now)
        {
            let check = self
                .deferred
                .first_checks
                .remove(index)
                .expect("due first check");
            if self
                .deferred
                .due
                .get(&check.delivery)
                .is_none_or(|(_, checks)| *checks != 0)
            {
                continue;
            }
            if let Some(candidate) = self
                .storage
                .deferred_delivery_candidate(check.run, check.delivery, &mut self.unreadable_teams)
                .await
                .map_err(recovery_error)?
                && let Some(offer) = self.check_deferred_candidate(candidate, now).await?
            {
                return Ok(Some(offer));
            }
        }
        let (cursor, candidates) = self
            .storage
            .deferred_delivery_candidates(
                &self.node,
                self.deferred.cursor,
                &mut self.unreadable_teams,
            )
            .await
            .map_err(recovery_error)?;
        self.deferred.cursor = cursor;
        for candidate in candidates {
            if let Some(offer) = self.check_deferred_candidate(candidate, now).await? {
                return Ok(Some(offer));
            }
        }
        Ok(None)
    }

    async fn check_deferred_candidate(
        &mut self,
        candidate: DeliveryRecoveryCandidate,
        now: Instant,
    ) -> Result<Option<Delivery>, ConnectError> {
        let due = self
            .deferred
            .due
            .entry(candidate.delivery.clone())
            .or_insert_with(|| {
                let due = now
                    + Duration::from_secs(if candidate.last_outcome.is_some() {
                        60
                    } else {
                        1
                    });
                self.deferred.first_checks.push_back(FirstRecoveryCheck {
                    due,
                    run: candidate.run.clone(),
                    delivery: candidate.delivery.clone(),
                });
                (due, 0)
            });
        self.connections.recovery_schedule.lock().unwrap().insert(
            candidate.delivery.clone(),
            now_ms()?
                + i64::try_from(due.0.saturating_duration_since(now).as_millis())
                    .unwrap_or(i64::MAX),
        );
        if now < due.0 {
            return Ok(None);
        }
        let Some(revision) = self
            .connections
            .recovery_binding(&candidate.destination, &self.generation)
        else {
            return Ok(None);
        };
        if ExternalSession::classify(&candidate.destination.session_id).is_owned_codex()
            && !self
                .connections
                .refresh_owned_delivery_events(&self.storage)
                .await
                .map_err(recovery_error)?
        {
            due.0 = now + RECOVERY_RETRY_MAX;
            return Ok(None);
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
            },
        );
        Ok(Some(offer))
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
