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
    retry_after_observation_change: bool,
    pub capacity_destination: Option<SeatBinding>,
    observation_position: Option<i64>,
    pub(super) publication: Option<Arc<TaskPublication>>,
}

#[derive(Default)]
pub(super) struct DeferredRecovery {
    cursor: i64,
    queued_scan_after: Option<i64>,
    observation_scan_positions: BTreeSet<i64>,
    checks: u64,
    due: HashMap<DeliveryId, CheckSchedule>,
    next_first_check: Option<Instant>,
    next_observation_retry: Option<Instant>,
}

struct CheckSchedule {
    at: Instant,
    attempts: u32,
    early_revision: Option<BindingRevision>,
    require_original_window: bool,
    observation_after_retry: Option<i64>,
}

/// Double the wait from one second to one minute.
fn retry_seconds(attempts: u32) -> u64 {
    (1_u64 << attempts.min(6)).min(60)
}

impl DeferredRecovery {
    pub(super) fn next_first_check(&self) -> Option<Instant> {
        self.next_first_check
            .into_iter()
            .chain(self.next_observation_retry)
            .min()
    }

    fn ready_observation_retries(&mut self, now: Instant) -> Vec<i64> {
        let mut ready = Vec::new();
        if self.next_observation_retry.is_some_and(|due| due <= now) {
            self.next_observation_retry = None;
            for schedule in self.due.values_mut() {
                if let Some(after) = schedule.observation_after_retry {
                    if schedule.at <= now {
                        schedule.observation_after_retry = None;
                        schedule.require_original_window = true;
                        ready.push(after);
                    } else {
                        let next = self.next_observation_retry;
                        self.next_observation_retry =
                            Some(next.map_or(schedule.at, |due| due.min(schedule.at)));
                    }
                }
            }
        }
        ready
    }
}

impl DeferredRecovery {
    fn advance_cursor(&mut self, scan: DeferredScan, cursor: i64, through: i64) {
        match scan {
            DeferredScan::Regular => self.cursor = cursor,
            DeferredScan::Capacity => self.queued_scan_after = (cursor != 0).then_some(cursor),
            DeferredScan::Observation(_) => {
                while self
                    .observation_scan_positions
                    .first()
                    .is_some_and(|after| through == 0 || *after < through)
                {
                    self.observation_scan_positions.pop_first();
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum DeferredScan {
    Regular,
    Capacity,
    Observation(i64),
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

    #[cfg(test)]
    pub(crate) fn backdate_scheduled_recovery(&self, delivery: &str, retry_ms: i64) {
        *self
            .recovery_schedule
            .lock()
            .unwrap()
            .get_mut(&DeliveryId(delivery.into()))
            .expect("scheduled recovery") = retry_ms;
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
        let mut publication = None;
        // An interrupted transaction may have committed without returning its result.
        // Retire that generation before releasing its publication slot on cancellation.
        let completion = DropGuard::new((), |()| self.request_disconnect(node, generation));
        let confirm = || {
            if self.recovery_check(node, generation, id).is_none() {
                return Err(LedgerError::WorkerDeliveryConnectionExpired);
            }
            // A failed observation cannot authorize input. It can still settle
            // the read-only check while the destination is unobservable.
            if outcome == DeliveryRecoveryOutcome::ObservationUnavailable {
                return self.confirm_delivery_generation(node, generation);
            }
            let expected = if outcome == DeliveryRecoveryOutcome::Ready {
                self.input_binding(
                    &check.candidate.destination,
                    generation,
                    super::InputBinding::TaskOffer { window: None },
                )
                .ok()
            } else {
                self.recovery_binding(&check.candidate.destination, generation)
            };
            if expected.as_ref() == Some(&check.revision) {
                return Ok(());
            }
            self.confirm_delivery_generation(node, generation)?;
            Err(LedgerError::DeliveryObservationUnavailable)
        };
        let probe = self.task_order_probe();
        let (successor, notice) = match storage
            .recover_deferred_delivery(
                &check.candidate,
                outcome,
                generation,
                credential,
                Some(&probe),
                |delivery| {
                    confirm()?;
                    if let Some(delivery) = delivery {
                        publication = Some(Arc::new(
                            self.track_task_publication(
                                delivery,
                                &check.candidate.destination,
                                generation,
                            )
                            .ok_or(LedgerError::WorkerDeliveryConnectionExpired)?,
                        ));
                    }
                    Ok(())
                },
            )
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
            Err(LedgerError::DeliveryObservationUnavailable) => {
                // The Ledger has rolled back. Retire the read-only check on the
                // stream, leaving its claim set so late replies cannot settle it.
                self.confirm_delivery_generation(node, generation)
                    .map_err(|error| recovery_error_at("recovery_reply_reservation", error))?;
                self.recovery_checks
                    .lock()
                    .unwrap()
                    .get_mut(node)
                    .filter(|current| current.generation == generation && current.id == id)
                    .ok_or_else(|| {
                        recovery_error_at(
                            "recovery_reply_reservation",
                            LedgerError::WorkerDeliveryConnectionExpired,
                        )
                    })?
                    .retry_after_observation_change = true;
                self.wake_delivery_recovery(node, Some(generation));
                DropGuard::dismiss(completion);
                return Ok(None);
            }
            Err(error) => return Err(recovery_error_at("recovery_reply_reservation", error)),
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
        let capabilities = self.capabilities(node, generation).map_err(|_| {
            recovery_error_at(
                "recovery_reply_after_commit",
                LedgerError::WorkerDeliveryConnectionExpired,
            )
        })?;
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
        if check.capacity_destination.is_some()
            && let Ok(connection) = current(&mut self.nodes(), node, generation)
            && connection
                .capacity_reoffer
                .as_ref()
                .is_some_and(|(delivery, _)| delivery == &check.candidate.delivery)
        {
            // A check can return the wake it used only while it still owns that
            // capacity state. Any newer queue report already replaced the state.
            connection
                .finish_capacity_check(outcome == DeliveryRecoveryOutcome::ObservationUnavailable);
        }
        if outcome == DeliveryRecoveryOutcome::AtCapacity {
            // A refused check still waits for Worker capacity at its original
            // position, even though the scan already passed its registration.
            self.remember_worker_capacity_waiter(
                node,
                generation,
                Some(check.candidate.registration_sequence),
            );
            self.delivery_capacity_progress(node, generation, &check.candidate.delivery, true);
        }
        let ready = {
            let mut checks = self.recovery_checks.lock().unwrap();
            if let Some(current) = checks.get_mut(node)
                && current.id == id
                && current.generation == generation
                && (offer.is_some() || current.result.is_none())
            {
                let ready = offer.is_some();
                current.result = Some(offer);
                current.publication = publication;
                current.processing = false;
                ready
            } else {
                false
            }
        };
        if ready && let Ok(connection) = current(&mut self.nodes(), node, generation) {
            connection.observations_changed.send_replace(());
        }
        if !ready && outcome != DeliveryRecoveryOutcome::AtCapacity {
            self.wake_observation_order(Some(&check.candidate.destination));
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
        let completed = {
            let mut checks = self.connections.recovery_checks.lock().unwrap();
            match checks.get(&self.node) {
                Some(check) if check.generation == self.generation && check.result.is_some() => {
                    checks.remove(&self.node)
                }
                Some(check)
                    if check.generation == self.generation
                        && !check.retry_after_observation_change
                        && (check.processing || now < check.deadline) =>
                {
                    return Ok(None);
                }
                // A lost or stale read-only reply cannot prove input.
                // Retry only the check.
                Some(_) => checks.remove(&self.node),
                None => None,
            }
        };
        let completed = completed.filter(|check| check.generation == self.generation);
        let stale_check = completed
            .as_ref()
            .is_some_and(|check| check.retry_after_observation_change);
        let mut retry_observation_after = None;
        if let Some(check) = &completed
            && !matches!(check.result, Some(Some(_)))
        {
            if check.result.is_none() {
                if stale_check {
                    retry_observation_after =
                        Some(check.candidate.registration_sequence.saturating_sub(1));
                    self.connections.remember_observation_task_wait(
                        &check.candidate.destination,
                        check.candidate.registration_sequence,
                        Some(&self.generation),
                    );
                    if let Some(due) = self.deferred.due.get_mut(&check.candidate.delivery) {
                        due.at = now;
                        due.require_original_window = true;
                        if check.candidate.last_outcome.is_none()
                            || check.capacity_destination.is_some()
                        {
                            due.attempts = 0;
                        }
                    }
                }
                if let Some(after) = check.observation_position {
                    if !stale_check
                        && check.candidate.deferral
                            == Some(DeliveryDeferralReason::ObservationUnavailable)
                        && !check.candidate.has_fenced_offer
                        && check.candidate.last_outcome.is_none()
                    {
                        // This read-only check supplied no outcome. The next
                        // matching observation still earns an initial check.
                        self.deferred.due.remove(&check.candidate.delivery);
                    }
                    retry_observation_after = Some(after);
                }
                // An unsettled read-only check does not consume the capacity wake.
                if check.capacity_destination.is_some()
                    && let Ok(connection) =
                        current(&mut self.connections.nodes(), &self.node, &self.generation)
                    && connection
                        .capacity_reoffer
                        .as_ref()
                        .is_some_and(|(id, _)| id == &check.candidate.delivery)
                {
                    connection.finish_capacity_check(true);
                }
            } else if check.capacity_destination.is_none()
                && let Some(due) = self.deferred.due.get_mut(&check.candidate.delivery)
            {
                let after = check.candidate.registration_sequence.saturating_sub(1);
                due.observation_after_retry = Some(after);
                let next = self.deferred.next_observation_retry;
                self.deferred.next_observation_retry =
                    Some(next.map_or(due.at, |retry| retry.min(due.at)));
                if let Ok(as_of) = now_ms() {
                    let mut schedule = self.connections.recovery_schedule.lock().unwrap();
                    schedule.retain(|_, retry| *retry >= as_of.saturating_sub(120_000));
                    schedule.insert(
                        check.candidate.delivery.clone(),
                        as_of.saturating_add(
                            i64::try_from(due.at.saturating_duration_since(now).as_millis())
                                .unwrap_or(i64::MAX),
                        ),
                    );
                }
                self.connections.remember_task_turn_wait(
                    &check.candidate.destination,
                    check.candidate.registration_sequence,
                    &self.generation,
                );
            }
            self.connections.release_capacity_offer(
                &self.node,
                &self.generation,
                &check.candidate.delivery,
            );
        }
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
                self.connections.release_capacity_offer(
                    &self.node,
                    &self.generation,
                    &check.candidate.delivery,
                );
                return Err(recovery_error_at(
                    "successor_after_commit",
                    LedgerError::WorkerDeliveryConnectionExpired,
                ));
            }
            self.connections
                .recovery_schedule
                .lock()
                .unwrap()
                .remove(&check.candidate.delivery);
            self.deferred.due.remove(&check.candidate.delivery);
            if let Some(destination) = check.capacity_destination
                && let Ok(connection) =
                    current(&mut self.connections.nodes(), &self.node, &self.generation)
            {
                connection.capacity_reoffer =
                    Some((DeliveryId(offer.delivery_id.clone()), destination));
            }
            self.publication = check.publication;
            self.in_flight = Some(InFlightReoffer {
                run: RunId(offer.run_id.clone()),
                delivery: DeliveryId(offer.delivery_id.clone()),
                deadline: now + self.admission_wait,
                retry: RECOVERY_RETRY_INITIAL,
                waiting_at_sequence: None,
            });
            return Ok(Some(offer));
        }
        let due_observations = self.deferred.ready_observation_retries(now);
        let (subscription_has_room, worker_capacity, queued_task_scan_after) = {
            let mut nodes = self.connections.nodes();
            let connection = current(&mut nodes, &self.node, &self.generation)?;
            connection
                .observation_scan_positions
                .extend(due_observations);
            if let Some(after) = retry_observation_after
                && !stale_check
            {
                // Let this batch and the ordinary scan advance before retrying.
                connection.observation_scan_positions.insert(after);
                connection.observations_changed.send_replace(());
            }
            if connection
                .retirement
                .as_ref()
                .is_some_and(|pause| pause.active(Instant::now()))
            {
                connection
                    .observation_scan_positions
                    .append(&mut self.deferred.observation_scan_positions);
                return Ok(None);
            }
            let room = connection
                .deliveries
                .as_ref()
                .is_some_and(|sender| sender.capacity() > 0);
            let after = if room {
                // Finish this batch before admitting newer observation wakes.
                if self.deferred.observation_scan_positions.is_empty()
                    && retry_observation_after.is_none()
                {
                    self.deferred.observation_scan_positions =
                        std::mem::take(&mut connection.observation_scan_positions);
                }
                connection.queued_task_scan_after.take()
            } else {
                None
            };
            (room, connection.worker_capacity, after)
        };
        if let Some(after) = queued_task_scan_after {
            // Begin near the committed wait rather than replaying historical pages.
            self.deferred.queued_scan_after = Some(
                self.deferred
                    .queued_scan_after
                    .map_or(after, |pending| pending.min(after)),
            );
        }
        if subscription_has_room {
            while let Some(&after) = self.deferred.observation_scan_positions.first() {
                if let Some(offer) = self
                    .scan_deferred_page(
                        now,
                        true,
                        worker_capacity,
                        DeferredScan::Observation(after),
                        retry_observation_after,
                    )
                    .await?
                {
                    return Ok(Some(offer));
                }
                if self.restore_paused_observation_scans() {
                    return Ok(None);
                }
            }
        }
        let scan = if self.deferred.queued_scan_after.is_some() {
            DeferredScan::Capacity
        } else {
            DeferredScan::Regular
        };
        self.scan_deferred_page(
            now,
            subscription_has_room,
            worker_capacity,
            scan,
            retry_observation_after,
        )
        .await
    }

    async fn scan_deferred_page(
        &mut self,
        now: Instant,
        subscription_has_room: bool,
        worker_capacity: WorkerCapacity,
        scan: DeferredScan,
        retry_observation_after: Option<i64>,
    ) -> Result<Option<Delivery>, ConnectError> {
        let first_check_due = !matches!(scan, DeferredScan::Observation(_))
            && self
                .deferred
                .next_first_check
                .take_if(|deadline| *deadline <= now)
                .is_some();
        let start = match scan {
            DeferredScan::Regular => self.deferred.cursor,
            DeferredScan::Capacity => self.deferred.queued_scan_after.unwrap_or(0),
            DeferredScan::Observation(after) => after,
        };
        let order_revision = if matches!(scan, DeferredScan::Observation(_)) {
            Some(
                current(&mut self.connections.nodes(), &self.node, &self.generation)?
                    .observation_order_revision,
            )
        } else {
            None
        };
        let (cursor, candidates) = {
            let probe = self.connections.task_order_probe();
            #[cfg(test)]
            self.connections
                .deferred_page_reads
                .fetch_add(1, Ordering::Relaxed);
            let (mut cursor, mut candidates) = self
                .storage
                .deferred_delivery_candidates(
                    &self.node,
                    &self.generation,
                    Some(&probe),
                    start,
                    &mut self.unreadable_teams,
                )
                .await
                .map_err(recovery_error)?;
            if (first_check_due || self.deferred.next_first_check.is_some())
                && cursor == 0
                && start != 0
                && matches!(scan, DeferredScan::Regular)
            {
                // A pending first check may now have a usable observation. Finish
                // wrapping the scan on this wake when there are no later pages.
                #[cfg(test)]
                self.connections
                    .deferred_page_reads
                    .fetch_add(1, Ordering::Relaxed);
                (cursor, candidates) = self
                    .storage
                    .deferred_delivery_candidates(
                        &self.node,
                        &self.generation,
                        Some(&probe),
                        0,
                        &mut self.unreadable_teams,
                    )
                    .await
                    .map_err(recovery_error)?;
            }
            (cursor, candidates)
        };
        #[cfg(test)]
        if matches!(scan, DeferredScan::Observation(_)) {
            let pause = self.connections.deferred_page_pause.lock().unwrap().take();
            if let Some((scanned, resume)) = pause {
                scanned.notify_one();
                resume.notified().await;
            }
        }
        if self.restore_paused_observation_scans() {
            return Ok(None);
        }
        let mut next_cursor = cursor;
        for mut candidate in candidates {
            let after = candidate.registration_sequence.saturating_sub(1);
            if retry_observation_after == Some(after) {
                continue;
            }
            if matches!(scan, DeferredScan::Observation(_))
                && let Some(notice) = candidate.blocking_cancellation.take()
            {
                let capabilities = self
                    .connections
                    .capabilities(&self.node, &self.generation)?;
                match self.offer_cancellation(notice, &capabilities, true).await {
                    Ok(Some(offer)) => {
                        // The parked Task still needs this scan position after the
                        // cancellation is published. The ordinary scan can stay put.
                        return Ok(Some(offer));
                    }
                    Ok(None) | Err((_, LedgerError::EventKindUnavailable)) => {}
                    Err((_, LedgerError::DeliveryObservationUnavailable)) => {
                        self.connections.remember_observation_task_wait(
                            &candidate.destination,
                            candidate.registration_sequence,
                            Some(&self.generation),
                        );
                        continue;
                    }
                    Err((phase, error)) => return Err(recovery_error_at(phase, error)),
                }
            }
            let unchecked_on_connection = self
                .deferred
                .due
                .get(&candidate.delivery)
                .is_none_or(|schedule| schedule.attempts == 0);
            let first_check = candidate.last_outcome.is_none() && unchecked_on_connection;
            let subscription_full =
                first_check && candidate.deferral == Some(DeliveryDeferralReason::WorkerQueueFull);
            let still_at_capacity =
                candidate.last_outcome == Some(DeliveryRecoveryOutcome::AtCapacity);
            let worker_full = still_at_capacity
                || (first_check
                    && candidate.deferral == Some(DeliveryDeferralReason::WorkerAtCapacity));
            // A new connection cannot receive a capacity release from its
            // predecessor. Check a persisted capacity wait once on this stream.
            let check_worker_capacity = (worker_full
                && worker_capacity == WorkerCapacity::Released)
                || (still_at_capacity
                    && unchecked_on_connection
                    && worker_capacity == WorkerCapacity::Idle);
            if worker_full && !check_worker_capacity && !candidate.waiting_for_earlier_work {
                // Do not skip an earlier Worker wait while scanning newer Server overflow.
                next_cursor = next_cursor.min(candidate.registration_sequence - 1);
            }
            let capacity_triggered =
                (subscription_full && subscription_has_room) || check_worker_capacity;
            let is_capacity_wait = still_at_capacity
                || matches!(
                    candidate.deferral,
                    Some(
                        DeliveryDeferralReason::WorkerQueueFull
                            | DeliveryDeferralReason::WorkerAtCapacity
                    )
                );
            let queued_before = is_capacity_wait && {
                let mut nodes = self.connections.nodes();
                current(&mut nodes, &self.node, &self.generation)?;
                let node = &nodes[&self.node];
                node.connection
                    .as_ref()
                    .expect("live Worker connection")
                    .queued_task_windows
                    .values()
                    .any(|destination| {
                        destination.same_delivery_window(&candidate.destination)
                            && !node.projection.task_destination_changed(destination)
                    })
            };
            let waits_for_order = candidate.waiting_for_earlier_work || queued_before;
            if queued_before || (subscription_full && !subscription_has_room && !waits_for_order) {
                // Revisit this page on the next stream-slot or post-commit wake.
                next_cursor = next_cursor.min(candidate.registration_sequence - 1);
            }
            if subscription_full && !subscription_has_room {
                continue;
            }
            let recoverable_observation_wait = !is_capacity_wait
                && matches!(
                    candidate.deferral,
                    Some(
                        DeliveryDeferralReason::ObservationUnavailable
                            | DeliveryDeferralReason::NoEligibleNativeRoute
                            | DeliveryDeferralReason::NativeSocketMissing
                            | DeliveryDeferralReason::CodexThreadMissing
                    )
                );
            let had_due = self.deferred.due.contains_key(&candidate.delivery);
            let first_observed_retry = candidate.last_outcome
                == Some(DeliveryRecoveryOutcome::ObservationUnavailable)
                && !is_capacity_wait
                && !had_due
                && matches!(scan, DeferredScan::Observation(_))
                && self.deferred.observation_scan_positions.contains(&after);
            let due = self
                .deferred
                .due
                .entry(candidate.delivery.clone())
                .or_insert(CheckSchedule {
                    at: if capacity_triggered {
                        now
                    } else {
                        now + Duration::from_secs(if candidate.last_outcome.is_some() {
                            60
                        } else {
                            // A refused offer gets a new successor. Continue its
                            // predecessors' delay.
                            retry_seconds(candidate.prior_attempts)
                        })
                    },
                    attempts: 0,
                    early_revision: None,
                    require_original_window: false,
                    observation_after_retry: None,
                });
            if capacity_triggered {
                self.connections
                    .recovery_schedule
                    .lock()
                    .unwrap()
                    .remove(&candidate.delivery);
            } else {
                let as_of = now_ms()?;
                let mut schedule = self.connections.recovery_schedule.lock().unwrap();
                schedule.retain(|_, retry| *retry >= as_of.saturating_sub(120_000));
                schedule.insert(
                    candidate.delivery.clone(),
                    as_of.saturating_add(
                        i64::try_from(due.at.saturating_duration_since(now).as_millis())
                            .unwrap_or(i64::MAX),
                    ),
                );
            }
            let initial_observation_wait = first_check
                && !candidate.has_fenced_offer
                && candidate.deferral == Some(DeliveryDeferralReason::ObservationUnavailable);
            let before_retry = !capacity_triggered && now < due.at;
            if !had_due
                && before_retry
                && recoverable_observation_wait
                && !initial_observation_wait
                && !first_observed_retry
                && !waits_for_order
            {
                match self.connections.input_binding(
                    &candidate.destination,
                    &self.generation,
                    super::InputBinding::TaskOffer {
                        window: candidate.destination.window_id.as_deref(),
                    },
                ) {
                    Ok(current_revision) => {
                        due.early_revision = Some(current_revision);
                    }
                    Err(LedgerError::DeliveryWorkerMaintenance) => {
                        self.deferred.due.remove(&candidate.delivery);
                        self.connections
                            .recovery_schedule
                            .lock()
                            .unwrap()
                            .remove(&candidate.delivery);
                        self.restore_paused_observation_scans();
                        return Ok(None);
                    }
                    Err(_) => {
                        due.require_original_window = true;
                    }
                }
            }
            if current(&mut self.connections.nodes(), &self.node, &self.generation)?
                .finished_turn_positions
                .remove(&after)
                && before_retry
                && due.early_revision.take().is_some()
            {
                // Spend the one early opportunity before the scheduled check.
                due.require_original_window = true;
            }
            let early = before_retry && !initial_observation_wait;
            let watch_observation = initial_observation_wait || due.require_original_window;
            if (watch_observation || recoverable_observation_wait)
                && waits_for_order
                && let Some(revision) = order_revision
            {
                let mut nodes = self.connections.nodes();
                let connection = current(&mut nodes, &self.node, &self.generation)?;
                if connection.observation_order_revision == revision {
                    // Park outside this batch. Timer and observation wakes do not
                    // retry the position until earlier work makes progress.
                    connection
                        .observation_order_waits
                        .entry(candidate.destination.clone())
                        .or_default()
                        .insert(after);
                } else {
                    // The earlier work changed while the page was being read.
                    connection.observation_scan_positions.insert(after);
                    connection.observations_changed.send_replace(());
                }
            }
            let binding = &candidate.destination;
            // A seat can name no window. Its pane and conversation are still compared.
            let may_check = watch_observation
                || first_observed_retry
                || (early
                    && due.early_revision.is_some()
                    && (recoverable_observation_wait
                        || candidate.last_outcome
                            == Some(DeliveryRecoveryOutcome::ObservationUnavailable)));
            let window = binding.window_id.as_deref().filter(|_| may_check);
            let revision = if waits_for_order || (early && !may_check) {
                None
            } else {
                match self.connections.input_binding(
                    binding,
                    &self.generation,
                    super::InputBinding::TaskOffer { window },
                ) {
                    Ok(revision) if !early || Some(&revision) != due.early_revision.as_ref() => {
                        Some(revision)
                    }
                    Ok(_) => None,
                    Err(LedgerError::DeliveryWorkerMaintenance) => {
                        if !had_due {
                            self.deferred.due.remove(&candidate.delivery);
                            self.connections
                                .recovery_schedule
                                .lock()
                                .unwrap()
                                .remove(&candidate.delivery);
                        }
                        self.restore_paused_observation_scans();
                        return Ok(None);
                    }
                    Err(_) => None,
                }
            };
            let Some(revision) = revision else {
                if before_retry
                    && (recoverable_observation_wait
                        || (candidate.last_outcome.is_some()
                            && matches!(scan, DeferredScan::Observation(_))
                            && self.deferred.observation_scan_positions.contains(&after)))
                {
                    // Rejoin the observation retry queue at the existing deadline
                    // without crawling earlier historical registration pages.
                    due.observation_after_retry = Some(after);
                    let next = self.deferred.next_observation_retry;
                    self.deferred.next_observation_retry =
                        Some(next.map_or(due.at, |retry| retry.min(due.at)));
                } else if !before_retry && !capacity_triggered {
                    // The next attempt waits for the window, not for a time.
                    self.connections
                        .recovery_schedule
                        .lock()
                        .unwrap()
                        .remove(&candidate.delivery);
                }
                if (watch_observation || (recoverable_observation_wait && !before_retry))
                    && !waits_for_order
                {
                    self.connections.remember_observation_task_wait(
                        binding,
                        candidate.registration_sequence,
                        Some(&self.generation),
                    );
                } else if recoverable_observation_wait && !waits_for_order {
                    self.connections.remember_task_turn_wait(
                        binding,
                        candidate.registration_sequence,
                        &self.generation,
                    );
                }
                if first_check && before_retry {
                    let wake = self.deferred.next_first_check;
                    self.deferred.next_first_check =
                        Some(wake.map_or(due.at, |wake| wake.min(due.at)));
                }
                continue;
            };
            #[cfg(test)]
            if early {
                let pause = self
                    .connections
                    .recovery_selection_pause
                    .lock()
                    .unwrap()
                    .take();
                if let Some((selected, resume)) = pause {
                    selected.notify_one();
                    resume.notified().await;
                }
            }
            if ExternalSession::classify(&candidate.destination.session_id).is_owned_codex()
                && !self
                    .connections
                    .refresh_owned_delivery_events(&self.storage)
                    .await
                    .map_err(recovery_error)?
            {
                due.at = now + RECOVERY_RETRY_MAX;
                continue;
            }
            if let Some(hold) = self
                .connections
                .receiver_hold(&self.storage, &candidate.destination, Input::Task)
                .await
            {
                // A full receiver returns here on its next start. A place in the pace opens
                // within seconds, so that wait keeps the scan position.
                due.at = now + RECOVERY_RETRY_MAX;
                if hold.unread {
                    self.connections.mark_receiver_full(
                        &self.node,
                        (&candidate.destination.pane_id, true),
                        Some(candidate.registration_sequence),
                    );
                } else {
                    next_cursor = next_cursor.min(candidate.registration_sequence - 1);
                }
                continue;
            }
            // The response settles one registration. Resume with the remaining page.
            next_cursor = next_cursor.min(candidate.registration_sequence);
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
            if !early {
                due.attempts = due.attempts.saturating_add(1);
                due.at = now
                    + Duration::from_secs(retry_seconds(
                        candidate.prior_attempts.saturating_add(due.attempts),
                    ));
            }
            // An early check cannot renew its opportunity before the scheduled check.
            due.early_revision = (!early).then(|| revision.clone());
            due.require_original_window = false;
            due.observation_after_retry = None;
            let capacity_destination = is_capacity_wait.then(|| candidate.destination.clone());
            if let Some(destination) = &capacity_destination {
                let mut nodes = self.connections.nodes();
                let connection = current(&mut nodes, &self.node, &self.generation)?;
                if check_worker_capacity {
                    match connection.worker_capacity {
                        WorkerCapacity::Idle => {
                            connection.worker_capacity = WorkerCapacity::CheckingIdle
                        }
                        WorkerCapacity::Released => {
                            connection.worker_capacity = WorkerCapacity::CheckingReleased;
                        }
                        _ => {}
                    }
                }
                connection.capacity_reoffer =
                    Some((candidate.delivery.clone(), destination.clone()));
            }
            self.deferred
                .advance_cursor(scan, next_cursor, candidate.registration_sequence);
            let observation_position = (initial_observation_wait
                || matches!(scan, DeferredScan::Observation(_)))
            .then(|| candidate.registration_sequence.saturating_sub(1));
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
                    retry_after_observation_change: false,
                    capacity_destination,
                    observation_position,
                    publication: None,
                },
            );
            return Ok(Some(offer));
        }
        self.deferred.advance_cursor(scan, next_cursor, cursor);
        if matches!(scan, DeferredScan::Capacity)
            && next_cursor == 0
            && let Ok(connection) =
                current(&mut self.connections.nodes(), &self.node, &self.generation)
            && connection.queued_task_scan_after.is_none()
        {
            connection.ordered_capacity_waiting = false;
        }
        #[cfg(test)]
        if first_check_due {
            self.connections.recovery_due_scan_finished.notify_one();
        }
        Ok(None)
    }

    fn restore_paused_observation_scans(&mut self) -> bool {
        let mut nodes = self.connections.nodes();
        let Ok(connection) = current(&mut nodes, &self.node, &self.generation) else {
            return false;
        };
        let paused = connection
            .retirement
            .as_ref()
            .is_some_and(|pause| pause.active(Instant::now()));
        if paused {
            connection
                .observation_scan_positions
                .append(&mut self.deferred.observation_scan_positions);
        }
        paused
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
