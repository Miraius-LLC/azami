//! Push committed Message deliveries and store the Worker's outcome.
use super::*;
use azami_formation::{ShortReference, message::MessageEndpoint};
use azami_protocol::azami::v1::{
    DeliveryAction, DeliveryDeferralReason, DeliveryPurpose, DirectDeliveryOutcome,
    DirectDeliveryRoute, DirectDeliveryService, Message, ReportDirectDeliveryOutcomeRequest,
    ReportDirectDeliveryOutcomeResponse,
};
use azami_storage::messages::{
    AGENT_UNAVAILABLE_RETRY_MS, DirectMessage, DirectWindowKind, MessageError,
};
use azami_storage::{ObservedSeat, ObservedWindowRebind};
use sha2::{Digest as _, Sha256};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
};

use super::{
    receiver_queue::{Input, ReceiverRoom},
    registry::{DirectOfferExpiry, DirectWindow},
};

#[derive(Clone, Copy, Default)]
pub(super) struct ObservedWindowWork {
    mark: bool,
    attach: bool,
    pub(super) rebind: bool,
}

impl ObservedWindowWork {
    pub(super) fn for_window(seats: &[ObservedSeat], window: &DirectWindow) -> Self {
        let mut work = Self::default();
        let Some(session) = window.session.as_deref() else {
            return work;
        };
        // An ended predecessor can be on another pane. Owned rebind has its own
        // evidence; neither is excluded by this native placement snapshot.
        work.rebind = !window.follow.1.is_empty()
            || azami_protocol::owned_session::ExternalSession::classify(session).is_owned_codex();
        let observed_window = window.window_id.as_deref();
        for seat in seats {
            let same_session = seat.session_id == session;
            let same_window = seat.window_id.as_deref() == observed_window;
            let unmarked = same_session && seat.window_id.is_none();
            work.mark |= unmarked;
            work.attach |= (same_window || unmarked)
                && (seat.session_id.is_empty() || (same_session && seat.has_attachment));
            work.rebind |= !seat.session_id.is_empty()
                && (!same_session
                    || (seat.window_id.is_some() && observed_window.is_some() && !same_window));
        }
        work
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DirectOfferOutcome {
    HandedOff,
    Failed,
    AwaitingAvailableAgent,
    ReconcilingCodex,
}

impl WorkerTransport {
    pub(crate) async fn sweep_socket_starts(
        &self,
        after: &mut (String, String, String),
    ) -> Result<(), azami_storage::messages::MessageError> {
        let rows = self.storage.socket_start_page(after).await?;
        let last_page = rows.len() < 64;
        for (team, member, id, proof) in rows {
            *after = (team, member, id);
            if let Some((node, process)) = proof.split_once('/')
                && let Some((generation, _)) = self.connections.direct_gate(node)
            {
                self.connections.send_direct_check(
                    node,
                    &generation,
                    Delivery {
                        delivery_id: after.2
                            [azami_storage::messages::SOCKET_START_NOTICE_PREFIX.len()..]
                            .into(),
                        action: DeliveryAction::Reconcile.into(),
                        socket_process: Some(process.into()),
                        ..Default::default()
                    },
                );
            }
        }
        if last_page {
            *after = Default::default();
        }
        Ok(())
    }

    pub(crate) async fn sweep_disconnected_messages(&self, now: Instant) {
        let Some(protected) = self.connections.workers_with_direct_lease(now) else {
            return;
        };
        match self
            .storage
            .notice_disconnected_messages(
                &protected,
                i64::try_from(azami_config::DEFAULT_DELIVERY_DEADLINE_MS.get())
                    .expect("the default deadline fits in a database timestamp"),
                async {
                    // Keep generation publication outside the notice transaction.
                    let guard = self.connections.create_observations.read().await;
                    self.connections
                        .workers_with_direct_lease(now)
                        .map(|protected| (guard, protected))
                },
            )
            .await
        {
            Ok(senders) => {
                for sender in senders {
                    self.wake_direct(sender);
                }
            }
            Err(error) => {
                tracing::warn!(%error, "Could not settle disconnected Message confirmations")
            }
        }
    }

    pub(super) async fn notice_lost_windows(
        &self,
        node: &str,
        generation: &str,
        sequence: u64,
        windows: Vec<String>,
    ) {
        let Some(render) = self.window_task_notice_renderer else {
            return;
        };
        for window in &windows {
            let finish = |keep| {
                self.connections
                    .finish_window_loss(node, generation, sequence, window, keep);
            };
            let confirm = || async {
                let guard = self.connections.create_observations.read().await;
                let absent = self
                    .connections
                    .with_active_projection(node, |current_generation, projection| {
                        if generation == current_generation {
                            projection.window_still_absent(sequence, window)
                        } else {
                            Some(false)
                        }
                    })
                    .unwrap_or(Some(false));
                if absent == Some(true) {
                    return Some(guard);
                }
                // Release the claim before another snapshot can settle an
                // unidentified pane and make this window eligible again.
                finish(absent.is_none());
                None
            };
            if confirm().await.is_none() {
                continue;
            }
            #[cfg(test)]
            {
                let pause = self.before_window_notice_write.lock().unwrap().clone();
                if let Some(pause) = pause {
                    let (release, wait) = tokio::sync::oneshot::channel();
                    if pause.send((window.clone(), release)).is_ok() {
                        let _ = wait.await;
                    }
                }
            }
            let result = self
                .storage
                .record_window_task_notices(node, window, confirm(), render)
                .await;
            match result {
                Ok(batch) => {
                    finish(batch.retry_needed);
                    for recipient in batch.recipients {
                        self.push_direct_to(&recipient).await;
                    }
                }
                Err(error) => {
                    finish(true);
                    tracing::warn!(%error, "Could not record a window loss notice");
                }
            }
        }
    }

    pub(crate) fn wake_committed_close_notices(&self, nodes: HashSet<String>) {
        for node in nodes {
            let dispatcher = self.direct_dispatcher();
            tokio::spawn(async move {
                dispatcher.push_node(&node, None, None).await;
            });
        }
    }

    pub(crate) fn wake_committed_seating(&self, first_sequence: Option<&i64>) {
        if first_sequence.is_some() {
            self.wake_seat_changes(tokio::time::Instant::now() + FIRST_RETRY);
        }
    }

    /// Withdraw retired offers on each Node before its next dispatch. The
    /// caller never waits for a dispatch that is already running.
    pub(super) fn wake_seat_changes(&self, at: tokio::time::Instant) {
        self.connections.wake_observation_order(None);
        let dispatcher = self.direct_dispatcher();
        for (node, generation) in self.connections.live_direct_subscriptions() {
            if let Some(retry) = self.connections.direct_retry(&node, &generation) {
                // A finishing dispatch resets this state unless a request is pending,
                // so count the change and request its dispatch under one lock.
                dispatcher.request_retry(&node, &generation, &retry, at, |state| {
                    state.seating_changes += 1;
                    state.request_dispatch(None);
                });
                #[cfg(test)]
                self.direct_dispatch.pause_after_counting_seat_change();
            }
        }
    }

    pub(crate) async fn withdraw_moved_direct_offers(&self, team: &RunId) {
        self.connections.wake_observation_order(None);
        // Do not miss an offer that selected the old seat while its write
        // was committing. Dispatch and withdrawal use the same gates.
        let gates = self.connections.direct_dispatch_gates();
        let dispatch = Self::lock_direct_dispatch(gates).await;
        let (seats, coordinator_deliveries) = tokio::join!(
            self.storage.direct_seats_for_team(team),
            self.storage.waiting_coordinator_deliveries(team),
        );
        match (seats, coordinator_deliveries) {
            (Ok(seats), Ok(coordinator_deliveries)) => {
                self.connections.withdraw_direct_where(
                    false,
                    |id, node, run, member, pane, window| {
                        run == team.0
                            && !azami_storage::messages::is_closing_notice(id)
                            && (coordinator_deliveries.get(id).is_some_and(
                                |(recipient, offered)| recipient != member || !offered,
                            ) || !seats.get(member).is_some_and(
                                |(current_node, current_pane, current_window, _)| {
                                    current_node == node
                                        && current_pane == pane
                                        && current_window.as_deref() == window
                                },
                            ))
                    },
                );
            }
            (Err(error), _) | (_, Err(error)) => {
                tracing::warn!(%error, "Could not withdraw direct offers for changed seats")
            }
        }
        drop(dispatch);
        match self.storage.pending_moved_message_senders(team).await {
            Ok(recipients) => {
                for recipient in recipients {
                    self.push_direct_to(&recipient).await;
                }
            }
            Err(error) => {
                tracing::warn!(%error, "Could not read committed delivery notices for changed seats")
            }
        }
    }

    pub(super) async fn withdraw_confirmed_direct_offer(
        &self,
        delivery: &str,
        withdraw_original: bool,
    ) {
        let _dispatch = Self::lock_direct_dispatch(self.connections.direct_dispatch_gates()).await;
        self.connections
            .withdraw_direct_where(true, |id, _, _, _, _, _| {
                (withdraw_original && id == delivery)
                    || id.strip_prefix(azami_storage::messages::SOCKET_START_NOTICE_PREFIX)
                        == Some(delivery)
                    || ((delivery.starts_with("delivery:message:")
                        || delivery.starts_with("delivery:report:"))
                        && id.strip_prefix(azami_storage::messages::NON_DELIVERY_PREFIX)
                            == Some(delivery))
            });
    }

    async fn lock_direct_dispatch(
        gates: Vec<Arc<tokio::sync::Mutex<()>>>,
    ) -> Vec<tokio::sync::OwnedMutexGuard<()>> {
        let mut guards = Vec::with_capacity(gates.len());
        for gate in gates {
            guards.push(gate.lock_owned().await);
        }
        guards
    }

    pub(super) async fn maintain_direct_offers(&self, node: &str, generation: &str) {
        self.maintain_direct_offers_at(node, generation, Instant::now())
            .await;
    }

    pub(super) async fn maintain_direct_offers_at(
        &self,
        node: &str,
        generation: &str,
        now: Instant,
    ) {
        if self
            .connections
            .retry_unavailable_agents(node, generation, now)
        {
            self.direct_dispatcher().retry_node(node, generation, None);
        }
        let waiting = self.connections.codex_waits(node, generation, now);
        if waiting.is_empty() {
            return;
        }
        #[cfg(test)]
        self.codex_heartbeat_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let closure_offers = waiting
            .keys()
            .map(String::as_str)
            .filter(|id| azami_storage::messages::is_closing_notice(id))
            .collect::<Vec<_>>();
        let checks = match self
            .storage
            .codex_delivery_checks(node, &closure_offers)
            .await
        {
            Ok(checks) => checks,
            Err(error) => {
                tracing::debug!(%error, "Could not read waiting Codex checks");
                return;
            }
        };
        if checks.iter().any(|(id, _)| !waiting.contains_key(id))
            && waiting
                .keys()
                .any(|id| !checks.iter().any(|(eligible, _)| eligible == id))
        {
            // An expired head may have kept a later Message from being offered.
            self.direct_dispatcher().retry_node(node, generation, None);
        }
        let observed = self.connections.direct_windows(node).unwrap_or_default();
        let mut sent = std::collections::HashSet::new();
        for (delivery, _) in checks {
            let Some((pane, window, session)) = waiting.get(&delivery) else {
                continue;
            };
            if observed.get(pane).is_some_and(|active| {
                active.window_id.as_ref() == Some(window)
                    && active.session.as_ref() == Some(session)
            }) && sent.insert((pane, window, session))
            {
                self.connections.send_direct_check(
                    node,
                    generation,
                    Delivery {
                        recovery_check_id: delivery.clone(),
                        delivery_id: delivery,
                        action: DeliveryAction::CheckRecovery.into(),
                        purpose: DeliveryPurpose::TeamMessage.into(),
                        pane_id: pane.clone(),
                        window_id: Some(window.clone()),
                        expected_session_id: session.clone(),
                        ..Default::default()
                    },
                );
            }
        }
    }

    pub(super) async fn retry_window_sessions(
        &self,
        node: &str,
        generation: &str,
        credential: (&str, &[u8; 32]),
    ) -> (HashSet<String>, ObservedWindowRebind) {
        let Some(windows) = self.connections.direct_windows(node) else {
            return (HashSet::new(), ObservedWindowRebind::default());
        };
        if !windows
            .values()
            .any(|window| window.window_id.is_some() && window.session.is_some())
        {
            return (HashSet::new(), ObservedWindowRebind::default());
        }
        // A stable observation can outlive a failed write. Retry only when
        // the current placement still differs from the observed window.
        let current_windows = self.connections.observed_window_ids(node, generation);
        #[cfg(test)]
        self.window_seating_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pending = match self.storage.observed_window_seats(node).await {
            Ok(pending) => pending,
            Err(error) => {
                tracing::debug!(
                    code = error.code(),
                    "Could not read pending window sessions"
                );
                return (HashSet::new(), ObservedWindowRebind::default());
            }
        };
        let mut rebound = std::collections::HashSet::new();
        let mut redispatch = HashSet::new();
        let mut rebinds = ObservedWindowRebind::default();
        for (pane, window) in &windows {
            let ((true, ended), Some(session)) = (&window.follow, &window.session) else {
                continue;
            };
            if pending.iter().any(|(pane, window, session)| {
                ended.iter().any(|old| {
                    pane == &old.pane_id && window == &old.window_id && session == &old.session_id
                })
            }) && rebound.insert(pane.clone())
            {
                rebinds.extend(
                    self.rebind_observed_window(node, generation, pane, session, credential, false)
                        .await,
                );
                redispatch.insert(pane.clone());
            }
        }
        for (pane, window_id, saved_session) in pending {
            let Some(window) = windows.get(&pane) else {
                continue;
            };
            let Some(session) = window.session.as_deref() else {
                continue;
            };
            let Some(current_window) = window.window_id.as_deref() else {
                continue;
            };
            let changed_session = current_window == window_id && session != saved_session;
            let changed_window = current_window != window_id
                && session == saved_session
                && current_windows
                    .as_ref()
                    .is_some_and(|ids| !ids.contains(&window_id));
            if !changed_session && !changed_window {
                continue;
            }
            if saved_session.is_empty() {
                self.direct_dispatcher()
                    .complete_observed_window(node, generation, &pane, window, credential, None)
                    .await;
            } else if rebound.insert(pane.clone()) {
                rebinds.extend(
                    self.rebind_observed_window(
                        node, generation, &pane, session, credential, false,
                    )
                    .await,
                );
            }
            redispatch.insert(pane);
        }
        (redispatch, rebinds)
    }
}

impl DirectDispatcher {
    pub(super) async fn observation_seats(
        &self,
        node: &str,
    ) -> Option<HashMap<String, Vec<ObservedSeat>>> {
        match self.storage.observation_seats(node).await {
            Ok(seats) => {
                let mut by_pane = HashMap::<_, Vec<_>>::new();
                for seat in seats {
                    by_pane.entry(seat.pane_id.clone()).or_default().push(seat);
                }
                Some(by_pane)
            }
            Err(error) => {
                tracing::debug!(
                    code = error.code(),
                    "Could not read the initial observation seats"
                );
                None
            }
        }
    }

    pub(super) async fn complete_observed_window(
        &self,
        node: &str,
        generation: &str,
        pane: &str,
        window: &DirectWindow,
        credential: (&str, &[u8; 32]),
        work: Option<ObservedWindowWork>,
    ) {
        let (Some(window_id), Some(session)) = (&window.window_id, &window.session) else {
            return;
        };
        let binding = azami_formation::SeatBinding {
            node_id: node.to_owned(),
            pane_id: pane.to_owned(),
            session_id: String::new(),
            window_id: Some(window_id.clone()),
        };
        let confirm = || async {
            let guard = Arc::clone(&self.connections.create_observations)
                .read_owned()
                .await;
            self.connections
                .window_session_is_current(&binding, generation, session)
                .then_some(guard)
        };
        // Close can use the recorded window immediately after the observation reply.
        if work.is_none_or(|work| work.mark)
            && let Err(error) = self
                .storage
                .remember_verified_direct_window(
                    node,
                    pane,
                    session,
                    window_id,
                    work.is_some(),
                    Some(confirm()),
                )
                .await
        {
            tracing::debug!(%error, "Could not bind the direct delivery window");
        }
        if work.is_some_and(|work| !work.attach) {
            return;
        }
        let receiver_full = self
            .connections
            .receiver_hold(&self.storage, &binding, Input::Task)
            .await
            .is_some();
        let reserve = |destination: &azami_formation::SeatBinding| {
            if receiver_full {
                return None;
            }
            let offer = self
                .connections
                .reserve_task_offer(destination, None)
                .ok()?;
            Some((offer.generation.clone(), true, (destination.clone(), offer)))
        };
        let offers = match self
            .storage
            .attach_window_session(
                &binding,
                session,
                credential,
                work.is_some(),
                confirm(),
                reserve,
            )
            .await
        {
            Ok(offers) => offers,
            Err(error) => {
                tracing::debug!(
                    code = error.code(),
                    "Could not attach the session to a pending seat"
                );
                return;
            }
        };
        for (run, delivery, task, (destination, reservation)) in offers {
            let command = delivery.0.trim_prefix("delivery:");
            let mut offer = crate::run_commands::task_offer(
                &run,
                command,
                &task.id.0,
                &task.member.0,
                &destination,
                task.summary,
            );
            offer.short_reference = self
                .lifecycle
                .task_delivery_reference(&run, &task.id, &task.member, &destination)
                .await
                .map_or_else(String::new, |reference| reference.to_string());
            self.connections
                .dispatch_task_offer(&self.lifecycle, reservation, offer, |recipient| {
                    drop(self.wake_admitted_direct(recipient, None));
                })
                .await;
        }
    }

    fn wake_admitted_direct(
        &self,
        recipient: MessageEndpoint,
        mut admission: Option<crate::AdmittedRequest>,
    ) -> impl Future<Output = Option<String>> + use<> {
        let dispatcher = self.clone();
        let queued = tokio::spawn(async move {
            let seat = dispatcher.recipient_seat(&recipient).await;
            drop(admission.as_mut().and_then(|request| request._slot.take()));
            if let Err(error) = seat {
                tracing::debug!(%error, "Could not read the direct delivery seat");
                dispatcher.retry_recipient(&recipient, admission);
                return None;
            }
            let (node, pane) = seat.ok()??;
            let completion = dispatcher.queue_notice(&node, &pane, admission);
            Some((node, completion))
        });
        async move {
            let (node, completion) = queued.await.ok()??;
            if let Some(mut completion) = completion {
                let _ = completion.changed().await;
            }
            Some(node)
        }
    }
}

impl WorkerTransport {
    pub(crate) fn wake_direct(&self, recipient: MessageEndpoint) {
        drop(self.wake_admitted_direct(recipient, None));
    }

    pub(crate) fn wake_admitted_direct(
        &self,
        recipient: MessageEndpoint,
        admission: Option<crate::AdmittedRequest>,
    ) -> impl Future<Output = Option<String>> + use<> {
        self.direct_dispatcher()
            .wake_admitted_direct(recipient, admission)
    }

    pub(crate) async fn push_direct_to(&self, recipient: &MessageEndpoint) {
        self.push_admitted_direct_to(recipient, None).await;
    }

    pub(super) async fn push_admitted_direct_to(
        &self,
        recipient: &MessageEndpoint,
        admission: Option<crate::AdmittedRequest>,
    ) -> Option<String> {
        self.direct_dispatcher()
            .push_to(recipient, admission, None)
            .await
    }

    pub(crate) async fn push_direct_node(&self, node: &str, pane: Option<&str>) {
        let dispatcher = self.direct_dispatcher();
        let subscription = dispatcher.window_notice_renderer.and_then(|_| {
            let (generation, dispatch) = self.connections.direct_gate(node)?;
            let retry =
                self.connections
                    .direct_retry_for_dispatch(node, &generation, Some(&dispatch))?;
            Some((generation, retry))
        });
        dispatcher.push_node(node, pane, None).await;
        if let Some((generation, retry)) = subscription {
            dispatcher.wake_window_notices(node, &generation, retry, pane);
        }
    }

    pub(super) fn queue_observed_direct_dispatch(
        &self,
        node: &str,
        generation: &str,
        recover_node: bool,
        panes: &HashSet<String>,
        rebinds: ObservedWindowRebind,
    ) {
        let pane = match (recover_node, panes.len()) {
            (false, 0) if rebinds.retired_placements.is_empty() && rebinds.notices.is_empty() => {
                return;
            }
            (false, 1) => panes.iter().next().map(String::as_str),
            _ => None,
        };
        let Some(retry) = self.connections.direct_retry(node, generation) else {
            return;
        };
        let dispatcher = self.direct_dispatcher();
        dispatcher.request_retry(
            node,
            generation,
            &retry,
            tokio::time::Instant::now(),
            |state| {
                state.request_dispatch(pane);
                state.observed_rebind.extend(rebinds);
                state.wake_window_notices |= dispatcher.window_notice_renderer.is_some();
            },
        );
    }

    /// The recipient's seat, and why a new Task must wait for room in its window.
    pub(crate) async fn task_receiver_hold(
        &self,
        team: &azami_formation::RunId,
        recipient: &str,
    ) -> (
        Option<azami_formation::SeatBinding>,
        Option<DeliveryDeferralReason>,
    ) {
        // Authorization has just read this Team, so finding the seat needs no query.
        let run = match self.storage.last_read_team(team) {
            Some(run) => Some(run),
            None => self
                .lifecycle
                .load_run(team)
                .await
                .ok()
                .flatten()
                .map(Arc::new),
        };
        let seat = run.and_then(|run| {
            let member = run.select_seated_member(recipient)?;
            run.seat_binding(member).cloned()
        });
        let hold = match &seat {
            Some(seat) => self.hold_task(seat).await,
            None => None,
        };
        (seat, hold)
    }

    async fn hold_task(
        &self,
        destination: &azami_formation::SeatBinding,
    ) -> Option<DeliveryDeferralReason> {
        let hold = self
            .connections
            .receiver_hold(&self.storage, destination, Input::Task)
            .await?;
        if !hold.unread {
            return Some(DeliveryDeferralReason::WorkerAtCapacity);
        }
        self.connections.mark_receiver_full(
            &destination.node_id,
            (&destination.pane_id, true),
            None,
        );
        Some(DeliveryDeferralReason::ReceiverAtCapacity)
    }

    pub(super) fn direct_dispatcher(&self) -> DirectDispatcher {
        DirectDispatcher {
            storage: Arc::clone(&self.storage),
            lifecycle: Arc::clone(&self.lifecycle),
            connections: Arc::clone(&self.connections),
            report_header: self.report_header,
            notice_renderer: self.formation_notice_renderer,
            window_notice_renderer: self.window_task_notice_renderer,
            #[cfg(test)]
            fail_next_direct_claim: Arc::clone(&self.fail_next_direct_claim),
            state: Arc::clone(&self.direct_dispatch),
        }
    }
}

#[derive(Clone)]
pub(super) struct DirectDispatcher {
    storage: Arc<Storage>,
    lifecycle: Arc<RunLifecycle>,
    connections: Arc<WorkerConnections>,
    report_header: Option<crate::ReportHeaderRenderer>,
    notice_renderer: Option<crate::FormationNoticeRenderer>,
    window_notice_renderer: Option<crate::WindowTaskNoticeRenderer>,
    #[cfg(test)]
    fail_next_direct_claim: Arc<std::sync::atomic::AtomicBool>,
    state: Arc<DirectDispatchState>,
}

#[cfg(test)]
pub(super) struct PendingWindowNoticeAttempt {
    pub(super) resume: tokio::sync::oneshot::Sender<()>,
    pub(super) finished: tokio::sync::oneshot::Receiver<(tokio::time::Instant, bool)>,
}

#[cfg(test)]
type WaitingDirectRead = tokio::sync::oneshot::Sender<tokio::sync::oneshot::Sender<()>>;

#[derive(Default)]
pub(super) struct DirectDispatchState {
    pub(super) pending_recipients:
        Mutex<HashMap<(RunId, MemberId), Option<crate::AdmittedRequest>>>,
    pub(super) logged_malformed: AtomicBool,
    #[cfg(test)]
    pub(super) before_pending_window_notice:
        Mutex<Option<tokio::sync::oneshot::Sender<PendingWindowNoticeAttempt>>>,
    #[cfg(test)]
    pub(super) node_dispatches: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub(super) first_input_reservations: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub(super) before_waiting_direct_read: Mutex<Option<WaitingDirectRead>>,
    #[cfg(test)]
    pub(super) before_marking_direct_window: Mutex<Option<WaitingDirectRead>>,
    #[cfg(test)]
    pub(super) before_missing_window_notice: Mutex<Option<WaitingDirectRead>>,
    #[cfg(test)]
    pub(super) missing_window_writes: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub(super) after_first_input_claim: Mutex<Option<WaitingDirectRead>>,
    #[cfg(test)]
    pub(super) after_direct_claim: Mutex<Option<WaitingDirectRead>>,
    #[cfg(test)]
    pub(super) before_recipient_seat_read: Mutex<Option<WaitingDirectRead>>,
    #[cfg(test)]
    pub(super) after_counting_seat_change: Mutex<Option<WaitingDirectRead>>,
    #[cfg(test)]
    pub(super) direct_read_done: AtomicBool,
    #[cfg(test)]
    pub(super) agent_retry_as_of_ms: Mutex<Option<i64>>,
    #[cfg(test)]
    pub(super) fail_pending_window_notice: AtomicBool,
    #[cfg(test)]
    pub(super) fail_seat: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pub(super) fail_next_missing_window_notice: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pub(super) seat_retry_gate: tokio::sync::Mutex<()>,
}

#[cfg(test)]
impl DirectDispatchState {
    // The caller is synchronous, so only a blocking test thread may pause here.
    fn pause_after_counting_seat_change(&self) {
        let pause = self.after_counting_seat_change.lock().unwrap().take();
        if let Some(pause) = pause {
            let (resume, waiting) = tokio::sync::oneshot::channel();
            pause.send(resume).unwrap();
            waiting.blocking_recv().unwrap();
        }
    }
}

const FIRST_RETRY: Duration = Duration::from_millis(200);
const MAX_RETRY: Duration = Duration::from_secs(5);
#[derive(Default)]
pub(super) struct DirectRetry {
    pub(super) running: bool,
    requested: bool,
    pane: Option<String>,
    wake_window_notices: bool,
    window_notices: bool,
    addressing_window_notices: bool,
    // A pass clears this only when no change arrived during its withdrawal.
    seating_changes: u64,
    observed_rebind: ObservedWindowRebind,
    admission: Option<crate::AdmittedRequest>,
    completion: Option<watch::Sender<()>>,
    due: Option<tokio::time::Instant>,
    changed: Arc<tokio::sync::Notify>,
}

impl DirectRetry {
    fn request_dispatch(&mut self, pane: Option<&str>) {
        if !self.requested {
            self.pane = pane.map(str::to_owned);
        } else if self.pane.as_deref() != pane {
            self.pane = None;
        }
        self.requested = true;
    }

    fn schedule(&mut self, at: tokio::time::Instant) {
        if self.due.is_none_or(|due| at < due) {
            self.due = Some(at);
            self.changed.notify_one();
        }
    }
}

impl DirectDispatcher {
    // Failure notices can themselves wake another destination.
    fn push_to<'a>(
        &'a self,
        recipient: &'a MessageEndpoint,
        admission: Option<crate::AdmittedRequest>,
        source_node: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Option<String>> + Send + 'a>> {
        Box::pin(async move {
            match self.recipient_seat(recipient).await {
                Ok(Some((node, pane))) => {
                    if source_node.is_some_and(|source| source != node) {
                        self.queue_notice(&node, &pane, admission);
                    } else {
                        self.push_node(&node, Some(&pane), admission).await;
                    }
                    Some(node)
                }
                Ok(None) => None,
                Err(error) => {
                    tracing::debug!(%error, "Could not read the direct delivery seat");
                    self.retry_recipient(recipient, admission);
                    None
                }
            }
        })
    }

    fn queue_notice(
        &self,
        node: &str,
        pane: &str,
        admission: Option<crate::AdmittedRequest>,
    ) -> Option<watch::Receiver<()>> {
        let (generation, dispatch) = self.connections.direct_gate(node)?;
        let retry =
            self.connections
                .direct_retry_for_dispatch(node, &generation, Some(&dispatch))?;
        let mut completion = None;
        self.request_retry(
            node,
            &generation,
            &retry,
            tokio::time::Instant::now(),
            |state| {
                if state.admission.is_none() {
                    state.admission = admission;
                }
                state.request_dispatch(Some(pane));
                let signal = state.completion.get_or_insert_with(|| watch::channel(()).0);
                completion = Some(signal.subscribe());
            },
        );
        completion
    }

    async fn recipient_seat(
        &self,
        recipient: &MessageEndpoint,
    ) -> Result<Option<(String, String)>, azami_storage::messages::MessageError> {
        #[cfg(test)]
        {
            let pause = self.state.before_recipient_seat_read.lock().unwrap().take();
            if let Some(pause) = pause {
                let (resume, waiting) = tokio::sync::oneshot::channel();
                pause.send(resume).unwrap();
                waiting.await.unwrap();
            }
        }
        #[cfg(test)]
        if self.state.fail_seat.load(Ordering::Relaxed) {
            return Err(azami_storage::messages::MessageError::Storage);
        }
        self.storage.direct_message_seat(recipient).await
    }

    fn retry_recipient(
        &self,
        recipient: &MessageEndpoint,
        admission: Option<crate::AdmittedRequest>,
    ) {
        let key = (recipient.team.clone(), recipient.member.clone());
        {
            let mut pending = self
                .state
                .pending_recipients
                .lock()
                .expect("direct recipient retries");
            if let Some(current) = pending.get_mut(&key) {
                if current.is_none() {
                    *current = admission;
                }
                return;
            }
            pending.insert(key.clone(), admission);
        }

        let dispatcher = self.clone();
        let recipient = recipient.clone();
        tokio::spawn(async move {
            tokio::time::sleep(FIRST_RETRY).await;
            #[cfg(test)]
            let _test_gate = dispatcher.state.seat_retry_gate.lock().await;
            let admission = dispatcher
                .state
                .pending_recipients
                .lock()
                .expect("direct recipient retries")
                .remove(&key)
                .flatten();
            let seat = dispatcher.recipient_seat(&recipient).await;
            match seat {
                Ok(Some((node, pane))) => drop(dispatcher.queue_notice(&node, &pane, admission)),
                Ok(None) => {}
                Err(_) => {
                    // A failed seat read gives us no Node to associate with the
                    // recipient. Hand recovery to the active subscriptions once.
                    // Each subscription already retries only while it is live.
                    for (node, generation) in dispatcher.connections.live_direct_subscriptions() {
                        dispatcher.retry_node(&node, &generation, admission.clone());
                    }
                }
            }
        });
    }

    async fn push_node(
        &self,
        node: &str,
        pane: Option<&str>,
        admission: Option<crate::AdmittedRequest>,
    ) {
        let Some((generation, dispatch)) = self.connections.direct_gate(node) else {
            return;
        };
        let (failed, held_until) = self
            .push_node_once(node, pane, &generation, dispatch, admission.as_ref())
            .await;
        if let Some(at) = held_until
            .into_iter()
            .chain(failed.then(|| tokio::time::Instant::now() + FIRST_RETRY))
            .min()
        {
            self.retry_node_at(node, &generation, admission, at);
        }
    }

    /// A receiver started or ended, so held input may have room again.
    pub(super) fn wake_full_receiver(&self, node: &str) {
        if let Some((generation, task)) = self.connections.take_receiver_full(node) {
            if task.is_some() {
                self.connections.wake_queued_task_recovery(node, task);
            }
            self.retry_node(node, &generation, None);
        }
    }

    fn retry_node(&self, node: &str, generation: &str, admission: Option<crate::AdmittedRequest>) {
        self.retry_node_at(
            node,
            generation,
            admission,
            tokio::time::Instant::now() + FIRST_RETRY,
        );
    }

    fn retry_node_at(
        &self,
        node: &str,
        generation: &str,
        admission: Option<crate::AdmittedRequest>,
        at: tokio::time::Instant,
    ) {
        let Some(retry) = self.connections.direct_retry(node, generation) else {
            return;
        };
        self.request_retry(node, generation, &retry, at, |state| {
            if state.admission.is_none() {
                state.admission = admission;
            }
            state.request_dispatch(None);
        });
    }

    fn current_retry(&self, node: &str, generation: &str, retry: &Arc<Mutex<DirectRetry>>) -> bool {
        self.connections
            .direct_retry(node, generation)
            .is_some_and(|current| Arc::ptr_eq(&current, retry))
    }

    fn request_retry(
        &self,
        node: &str,
        generation: &str,
        retry: &Arc<Mutex<DirectRetry>>,
        at: tokio::time::Instant,
        request: impl FnOnce(&mut DirectRetry),
    ) {
        if !self.current_retry(node, generation, retry) {
            return;
        }
        // A single runner handles ordinary dispatch and pending notices.
        let changed = {
            let mut state = retry.lock().expect("direct subscription retry");
            request(&mut state);
            state.schedule(at);
            if state.running {
                return;
            }
            state.running = true;
            Arc::clone(&state.changed)
        };
        let retry = Arc::clone(retry);
        let dispatcher = self.clone();
        let node = node.to_owned();
        let generation = generation.to_owned();
        tokio::spawn(async move {
            let mut delay = FIRST_RETRY;
            loop {
                let due = retry
                    .lock()
                    .expect("direct subscription retry")
                    .due
                    .expect("scheduled retry");
                tokio::select! {
                    () = tokio::time::sleep_until(due) => {}
                    () = changed.notified() => continue,
                }
                let Some((current, dispatch)) = dispatcher.connections.direct_gate(&node) else {
                    break;
                };
                if current != generation || !dispatcher.current_retry(&node, &generation, &retry) {
                    break;
                }
                let (requested, pane, wake_notices, address, admission, completion) = {
                    let mut state = retry.lock().expect("direct subscription retry");
                    state.due = None;
                    (
                        std::mem::take(&mut state.requested),
                        state.pane.take(),
                        std::mem::take(&mut state.wake_window_notices),
                        state.window_notices,
                        state.admission.clone(),
                        state.completion.take(),
                    )
                };
                let (dispatch_failed, held_until) = if requested {
                    dispatcher
                        .push_node_once(
                            &node,
                            pane.as_deref(),
                            &generation,
                            dispatch,
                            admission.as_ref(),
                        )
                        .await
                } else {
                    (false, None)
                };
                drop(completion);
                if wake_notices && !address {
                    dispatcher.clone().wake_window_notices(
                        &node,
                        &generation,
                        Arc::clone(&retry),
                        pane.as_deref(),
                    );
                }
                if address {
                    let mut state = retry.lock().expect("direct subscription retry");
                    state.window_notices = false;
                    state.addressing_window_notices = true;
                }
                let notice_failed = address
                    && dispatcher
                        .address_window_notices(&node, &generation, &retry, None)
                        .await;
                let mut state = retry.lock().expect("direct subscription retry");
                if address {
                    state.addressing_window_notices = false;
                    state.window_notices |= notice_failed;
                }
                if dispatch_failed || held_until.is_some() {
                    state.request_dispatch(None);
                }
                if !state.requested && !state.window_notices {
                    *state = DirectRetry::default();
                    return;
                }
                delay = if dispatch_failed || notice_failed {
                    (delay * 2).min(MAX_RETRY)
                } else {
                    FIRST_RETRY
                };
                if let Some(at) = held_until {
                    state.schedule(at);
                }
                if dispatch_failed || notice_failed {
                    state.schedule(tokio::time::Instant::now() + delay);
                } else if state.due.is_none() {
                    state.schedule(tokio::time::Instant::now());
                }
            }
            *retry.lock().expect("direct subscription retry") = DirectRetry::default();
        });
    }

    async fn push_node_once(
        &self,
        node: &str,
        pane: Option<&str>,
        generation: &str,
        dispatch: Arc<tokio::sync::Mutex<()>>,
        admission: Option<&crate::AdmittedRequest>,
    ) -> (bool, Option<tokio::time::Instant>) {
        #[cfg(test)]
        self.state.node_dispatches.fetch_add(1, Ordering::Relaxed);
        let guard = dispatch.lock().await;
        let Some(retry) =
            self.connections
                .direct_retry_for_dispatch(node, generation, Some(&dispatch))
        else {
            return (false, None);
        };
        let seating_changes = retry
            .lock()
            .expect("direct subscription retry")
            .seating_changes;
        let pane = if seating_changes > 0 { None } else { pane };
        if seating_changes > 0 {
            let tracked = self.connections.tracked_direct_placements(node, generation);
            match self.storage.retired_direct_placements(&tracked).await {
                Ok(retired) => self
                    .connections
                    .withdraw_retired_direct_placements(node, generation, &dispatch, &retired),
                Err(error) => {
                    tracing::warn!(%error, "Could not withdraw retired direct placements");
                    return (true, None);
                }
            }
            let mut state = retry.lock().expect("direct subscription retry");
            if state.seating_changes == seating_changes {
                state.seating_changes = 0;
            }
        }
        let rebind = std::mem::take(
            &mut retry
                .lock()
                .expect("direct subscription retry")
                .observed_rebind,
        );
        if !rebind.retired_placements.is_empty() {
            self.connections.withdraw_retired_direct_placements(
                node,
                generation,
                &dispatch,
                &rebind.retired_placements,
            );
        }

        // A committed rebind retires placements on this Node. Offer its notices
        // locally before redispatch, and wake remote recipients on their own Node.
        let mut notice_panes = HashSet::new();
        for recipient in rebind.notices {
            match self.recipient_seat(&recipient).await {
                Ok(Some((target, pane))) if target == node => {
                    notice_panes.insert(pane);
                }
                Ok(Some((target, pane))) => {
                    drop(self.queue_notice(&target, &pane, admission.cloned()))
                }
                Ok(None) => {}
                Err(_) => self.retry_recipient(&recipient, admission.cloned()),
            }
        }
        let mut failed = false;
        let mut held_until = None;
        let mut notices = Vec::new();
        for scope in notice_panes.iter().map(|pane| Some(pane.as_str())).chain(
            std::iter::once(pane)
                .filter(|pane| pane.is_none_or(|pane| !notice_panes.contains(pane))),
        ) {
            let (pass_failed, pass_held_until, generated) =
                self.push_waiting_deliveries(node, scope, generation).await;
            failed |= pass_failed;
            held_until = held_until.into_iter().chain(pass_held_until).min();
            notices.extend(generated);
        }
        drop(guard);
        for recipient in notices {
            self.push_to(&recipient, admission.cloned(), Some(node))
                .await;
        }
        if seating_changes > 0 {
            self.try_window_notices(node, generation, &retry, None)
                .await;
        }
        (failed, held_until)
    }

    fn wake_window_notices(
        self,
        node: &str,
        generation: &str,
        retry: Arc<Mutex<DirectRetry>>,
        pane: Option<&str>,
    ) {
        let node = node.to_owned();
        let generation = generation.to_owned();
        let pane = pane.map(str::to_owned);
        tokio::spawn(async move {
            self.try_window_notices(&node, &generation, &retry, pane.as_deref())
                .await;
        });
    }

    async fn try_window_notices(
        &self,
        node: &str,
        generation: &str,
        retry: &Arc<Mutex<DirectRetry>>,
        pane: Option<&str>,
    ) {
        {
            let mut state = retry.lock().expect("direct subscription retry");
            if state.addressing_window_notices {
                state.window_notices = true;
                return;
            }
            if state.window_notices {
                return;
            }
        }
        if self
            .address_window_notices(node, generation, retry, pane)
            .await
        {
            self.request_retry(
                node,
                generation,
                retry,
                tokio::time::Instant::now() + FIRST_RETRY,
                |state| state.window_notices = true,
            );
        }
    }

    async fn address_window_notices(
        &self,
        node: &str,
        generation: &str,
        retry: &Arc<Mutex<DirectRetry>>,
        pane: Option<&str>,
    ) -> bool {
        let Some(render) = self.window_notice_renderer else {
            return false;
        };
        if !self.current_retry(node, generation, retry) {
            return false;
        }
        #[cfg(test)]
        let finished = {
            let gate = self
                .state
                .before_pending_window_notice
                .lock()
                .unwrap()
                .take();
            if let Some(gate) = gate {
                let (resume, wait) = tokio::sync::oneshot::channel();
                let (finished, result) = tokio::sync::oneshot::channel();
                if gate
                    .send(PendingWindowNoticeAttempt {
                        resume,
                        finished: result,
                    })
                    .is_ok()
                {
                    let _ = wait.await;
                }
                Some(finished)
            } else {
                None
            }
        };
        #[cfg(test)]
        let started = tokio::time::Instant::now();
        let result = async {
            #[cfg(test)]
            if self
                .state
                .fail_pending_window_notice
                .load(Ordering::Relaxed)
            {
                return Err(MessageError::Storage);
            }
            self.storage
                .address_pending_window_notices(node, pane, render)
                .await
        }
        .await;
        #[cfg(test)]
        if let Some(finished) = finished {
            let _ = finished.send((started, result.is_ok()));
        }
        match result {
            Ok(recipients) => {
                for recipient in recipients {
                    self.push_to(&recipient, None, Some(node)).await;
                }
                false
            }
            Err(MessageError::DeliveryCommitUnknown(recipients)) => {
                tracing::warn!("Could not confirm the pending window loss notice commit");
                for recipient in recipients {
                    self.push_to(&recipient, None, Some(node)).await;
                }
                true
            }
            Err(error) => {
                tracing::warn!(%error, "Could not address pending window loss notices");
                error == MessageError::Storage
            }
        }
    }

    async fn push_waiting_deliveries(
        &self,
        node: &str,
        pane: Option<&str>,
        generation: &str,
    ) -> (bool, Option<tokio::time::Instant>, Vec<MessageEndpoint>) {
        let Some(windows) = self.connections.direct_windows(node) else {
            // The first current observation after reconnect will wake dispatch.
            return (false, None, Vec::new());
        };
        let windows_by_id = index_windows(&windows);
        #[cfg(test)]
        {
            let pause = self
                .state
                .before_marking_direct_window
                .lock()
                .unwrap()
                .take();
            if let Some(pause) = pause {
                let (resume, waiting) = tokio::sync::oneshot::channel();
                pause.send(resume).unwrap();
                waiting.await.unwrap();
            }
        }
        let mut failed = false;
        for (window, candidate) in &windows_by_id {
            if let Some((target, observation)) = *candidate
                && pane.is_none_or(|pane| pane == target)
                && let Some(session) = &observation.session
            {
                // The dispatch snapshot can predate a seat change. Keep the live
                // window check valid through the optional marker write.
                let confirm = async {
                    let guard = Arc::clone(&self.connections.create_observations)
                        .try_read_owned()
                        .ok()?;
                    let binding = azami_formation::SeatBinding {
                        node_id: node.to_owned(),
                        pane_id: target.clone(),
                        session_id: String::new(),
                        window_id: Some((*window).to_owned()),
                    };
                    self.connections
                        .window_session_is_current(&binding, generation, session)
                        .then_some(guard)
                };
                if let Err(error) = self
                    .storage
                    .remember_verified_direct_window(
                        node,
                        target,
                        session,
                        window,
                        false,
                        Some(confirm),
                    )
                    .await
                {
                    tracing::debug!(%error, "Could not bind the direct delivery window");
                    failed = true;
                }
            }
        }
        let observed_window = pane
            .and_then(|pane| windows.get(pane))
            .and_then(|window| window.window_id.as_deref());
        #[cfg(test)]
        {
            let pause = self.state.before_waiting_direct_read.lock().unwrap().take();
            if let Some(pause) = pause {
                let (resume, waiting) = tokio::sync::oneshot::channel();
                pause.send(resume).unwrap();
                waiting.await.unwrap();
            }
        }
        let waiting = match self
            .storage
            .waiting_direct_messages_for_window(node, pane, observed_window)
            .await
        {
            Ok(messages) => messages,
            Err(error) => {
                tracing::debug!(%error, "Could not read waiting direct deliveries");
                return (true, None, Vec::new());
            }
        };
        #[cfg(test)]
        self.state.direct_read_done.store(true, Ordering::Relaxed);
        // Start the remaining time after the read so query time cannot shorten it.
        let sampled_at = Instant::now();
        let retry_sample = tokio::time::Instant::now();
        if self.connections.supports_first_input(node, generation) {
            for (&window, candidate) in &windows_by_id {
                if let Some((target, observation)) = *candidate
                    && observation.permits_first_input
                    && pane.is_none_or(|pane| pane == target)
                    && let Err(error) = self
                        .offer_first_input(
                            node,
                            generation,
                            target,
                            window,
                            (waiting.as_of_ms, sampled_at),
                        )
                        .await
                {
                    tracing::debug!(%error, "Could not reserve first input");
                    failed = true;
                }
            }
        }
        if let Some(row) = waiting.malformed.first()
            && !self.state.logged_malformed.swap(true, Ordering::Relaxed)
        {
            tracing::warn!(delivery_id = row.delivery_id, error = %row.error, "Skipping malformed direct delivery");
        }
        let waiting_ids = waiting
            .ready
            .iter()
            .map(|item| item.delivery_id.as_str())
            .chain(waiting.malformed.iter().map(|row| row.delivery_id.as_str()))
            .collect();
        self.connections.forget_completed_direct(
            node,
            generation,
            pane,
            &waiting_ids,
            waiting.as_of_ms,
        );
        if waiting.ready.is_empty() {
            return (failed, None, Vec::new());
        }
        // An attachment can commit while reading the waiting rows.
        let Some(windows) = self.connections.direct_windows(node) else {
            return (failed, None, Vec::new());
        };
        let windows_by_id = index_windows(&windows);
        let mut notices = Vec::new();
        let mut held_windows = std::collections::HashSet::new();
        let mut rooms = HashMap::new();
        let mut held_until = None;
        let retry_as_of_ms = waiting.as_of_ms;
        #[cfg(test)]
        let retry_as_of_ms = self
            .state
            .agent_retry_as_of_ms
            .lock()
            .unwrap()
            .unwrap_or(retry_as_of_ms);
        let codex_in_flight = self.connections.codex_retries_in_flight(node, generation);
        for mut message in waiting.ready {
            let Some(window) = message.window_id.as_deref() else {
                continue;
            };
            let blocked =
                message.message_id.starts_with("message:") && held_windows.contains(window);
            if message.require_loaded_codex || codex_in_flight.contains(&message.delivery_id) {
                held_windows.insert(window.to_owned());
            }
            let candidate = match windows_by_id.get(window) {
                Some(None) => continue,
                Some(Some(candidate)) => Some(*candidate),
                None => None,
            };
            if let Some((pane, observation)) = candidate {
                let Some(session) = observation.session.as_deref() else {
                    continue;
                };
                let window_kind = delivery_window_kind(observation);
                let owned = observation.owned_message_revision.as_ref();
                if owned.is_some()
                    && !message.delivery_id.starts_with("delivery:message:")
                    && message.socket_start_notice.is_none()
                {
                    continue;
                }
                let expiry = message
                    .expires_ms
                    .map(|deadline| DirectOfferExpiry::new(deadline, waiting.as_of_ms, sampled_at));
                if message.require_loaded_codex
                    && (!self
                        .connections
                        .supports_codex_delivery_checks(node, generation)
                        || (message.waiting_for_codex_load
                            && !self.connections.codex_ready_to_claim(
                                (node, generation),
                                &message,
                                (pane, window, session),
                                expiry,
                            )))
                {
                    continue;
                }
                // New input waits for idle. An unresolved Message can still be
                // checked against the same conversation while it is working.
                let reconciliation_only = observation.shared_receiver_busy;
                if blocked
                    || (reconciliation_only
                        && (!message.message_needs_reconciliation
                            || !self
                                .connections
                                .supports_direct_reconciliation(node, generation)))
                {
                    continue;
                }
                let released = self.connections.direct_offer_released(
                    node,
                    generation,
                    &message.delivery_id,
                    pane,
                    window,
                    &message.placement_event_id,
                );
                if released != Some(true)
                    && let Some(remaining_ms) = message
                        .agent_unavailable_ms
                        .and_then(|refused_at| {
                            refused_at
                                .saturating_add(i64::from(AGENT_UNAVAILABLE_RETRY_MS))
                                .checked_sub(retry_as_of_ms)
                        })
                        .filter(|&remaining_ms| remaining_ms > 0)
                {
                    held_windows.insert(window.to_owned());
                    let at = retry_sample + Duration::from_millis(remaining_ms.unsigned_abs());
                    held_until = Some(held_until.map_or(at, |previous| at.min(previous)));
                    continue;
                }
                if released.is_none() {
                    continue;
                }
                if !message.offered {
                    if !rooms.contains_key(window) {
                        match ReceiverRoom::read(&self.storage, node, observation).await {
                            Ok(room) => {
                                rooms.insert(window.to_owned(), room);
                            }
                            Err(error) => {
                                tracing::debug!(%error, "Could not read the receiver's backlog");
                                failed = true;
                                continue;
                            }
                        }
                    }
                    if let Some(hold) = rooms[window]
                        .as_ref()
                        .and_then(|room| room.hold(input_kind(&message)))
                    {
                        if hold.unread {
                            self.connections
                                .mark_receiver_full(node, (pane, false), None);
                        }
                        let at = retry_sample + hold.wait;
                        held_until = Some(held_until.map_or(at, |previous| at.min(previous)));
                        continue;
                    }
                }
                let reference = preferred_reference(&message);
                let can_record_unsent = message.delivery_id.starts_with("delivery:message:")
                    || message.delivery_id.starts_with("delivery:report:")
                    || message.socket_start_notice.is_some()
                    || message.first_input_notice;
                let claim_guard = if can_record_unsent {
                    let Some(guard) = self.connections.try_direct_claim(node) else {
                        failed = true;
                        continue;
                    };
                    Some(guard)
                } else {
                    None
                };
                let claim = async {
                    #[cfg(test)]
                    if self
                        .fail_next_direct_claim
                        .swap(false, std::sync::atomic::Ordering::Relaxed)
                    {
                        return Err(azami_storage::messages::MessageError::Storage);
                    }
                    self.storage
                        .claim_direct_offer_with_body(
                            &message.delivery_id,
                            node,
                            (Some(pane), window, session),
                            (&message.recipient.member, window_kind),
                            &reference,
                            reconciliation_only,
                        )
                        .await
                }
                .await;
                let held = matches!(&claim, Ok(Some((_, true, _, _))))
                    && !self
                        .connections
                        .supports_direct_reconciliation(node, generation);
                let (reference, retransmission, task_body, placement) = match claim {
                    Ok(Some(claim)) if !held => claim,
                    Ok(_) if reconciliation_only => continue,
                    Ok(_) => {
                        drop(claim_guard);
                        let (unknown_only, observed_session, reason) = if held {
                            (
                                true,
                                None,
                                "Delivery cannot be checked until the recipient's Worker is updated.",
                            )
                        } else if observation.native_claude
                            || window_kind == DirectWindowKind::NativeTerminal
                            || message.report.is_some()
                        {
                            (
                                false,
                                Some((session.to_owned(), window_kind)),
                                "The seated conversation could not be verified. Check the seat and rebind it to the intended target if needed.",
                            )
                        } else {
                            (
                                true,
                                None,
                                "The previous delivery route could not verify the recipient's conversation.",
                            )
                        };
                        match self
                            .storage
                            .record_direct_unavailable(
                                &message.delivery_id,
                                node,
                                &message.pane_id,
                                window,
                                (unknown_only, || observed_session),
                                reason,
                            )
                            .await
                        {
                            Ok(Some(sender)) => notices.push(sender),
                            Ok(None) => {}
                            Err(error) => {
                                tracing::debug!(%error, "Could not record an unconfirmed delivery");
                                failed = true;
                            }
                        }
                        continue;
                    }
                    Err(error) => {
                        tracing::debug!(%error, "Could not commit the direct delivery offer");
                        failed = true;
                        continue;
                    }
                };
                if !message.offered
                    && let Some(Some(room)) = rooms.get_mut(window)
                {
                    room.hand_off();
                }
                let unscoped_report = message.pane_id == *pane
                    && message
                        .report
                        .as_ref()
                        .is_some_and(|report| report.unscoped_session.as_deref() == Some(session));
                message.pane_id.clone_from(pane);
                let action = if retransmission
                    && (task_body.is_some()
                        || message.socket_start_notice.is_some()
                        || message.first_input_notice)
                {
                    DeliveryAction::Reconcile
                } else {
                    DeliveryAction::DirectHandOff
                };
                if let Some(body) = task_body {
                    message.body = body;
                } else if let Some(report) = &message.report {
                    let language = report.language.as_deref().unwrap_or("en");
                    let short = ShortReference::from_task_id(&report.task)
                        .map(|reference| reference.to_string());
                    let team = if unscoped_report {
                        ""
                    } else {
                        &message.recipient.team.0
                    };
                    let task = short.as_deref().unwrap_or(&report.task);
                    let short_member = ShortReference::from_member_id(&message.source_member)
                        .map(|reference| reference.to_string());
                    let member = short_member.as_deref().unwrap_or(&message.source_member);
                    let header = self
                        .report_header
                        .and_then(|render| render(language, team, task, member, report.kind))
                        .unwrap_or_else(|| default_report_header(team, task, member, report.kind));
                    message.body = format!("{header}\n\n{}", message.body);
                } else if let Some(render) = self.notice_renderer {
                    let copy = if let Some((language, _, _)) = &message.socket_start_notice {
                        Some((language, crate::FormationNoticeCopy::SocketStart(&message)))
                    } else {
                        message.notice.as_ref().map(|notice| {
                            (
                                &notice.language,
                                crate::FormationNoticeCopy::NonDelivery(notice),
                            )
                        })
                    };
                    if let Some((language, copy)) = copy
                        && let Some(body) = render(language.as_deref().unwrap_or("en"), copy)
                    {
                        message.body = body;
                    }
                }
                // For a Claude offer, Report, or notice, the claim matched
                // this session against the committed placement.
                let unsent_claim = (!retransmission && can_record_unsent).then(|| {
                    (
                        message.delivery_id.clone(),
                        reference.clone(),
                        placement.clone(),
                        window.to_owned(),
                    )
                });
                let mut offer = wire_offer(message, session, reference, retransmission, action);
                if let Some(revision) = owned {
                    offer.owned_binding_revision = Some(revision.clone());
                    offer.owned_message_placement = Some(placement.clone());
                }
                #[cfg(test)]
                {
                    let pause = self.state.after_direct_claim.lock().unwrap().take();
                    if let Some(pause) = pause {
                        let (resume, waiting) = tokio::sync::oneshot::channel();
                        pause.send(resume).unwrap();
                        waiting.await.unwrap();
                    }
                }
                if !self
                    .connections
                    .send_direct(node, generation, placement, offer, expiry)
                    && let Some((delivery, reference, placement, window)) = unsent_claim
                    && let Err(error) = self
                        .storage
                        .record_unsent_direct_claim(
                            (&delivery, &reference),
                            (node, &window, session, &placement),
                        )
                        .await
                {
                    tracing::debug!(%error, "Could not record an unsent direct claim");
                    failed = true;
                }
            } else if !blocked
                && (message.delivery_id.starts_with("delivery:message:")
                    || message.delivery_id.starts_with("delivery:report:"))
            {
                #[cfg(test)]
                {
                    let pause = self
                        .state
                        .before_missing_window_notice
                        .lock()
                        .unwrap()
                        .take();
                    if let Some(pause) = pause {
                        let (resume, waiting) = tokio::sync::oneshot::channel();
                        pause.send(resume).unwrap();
                        waiting.await.unwrap();
                    }
                }
                let notice = async {
                    #[cfg(test)]
                    if self
                        .state
                        .fail_next_missing_window_notice
                        .swap(false, Ordering::Relaxed)
                    {
                        return Err(azami_storage::messages::MessageError::Storage);
                    }
                    self.storage
                        .record_direct_unavailable(
                            &message.delivery_id,
                            node,
                            &message.pane_id,
                            window,
                            (false, || {
                                #[cfg(test)]
                                self.state
                                    .missing_window_writes
                                    .fetch_add(1, Ordering::Relaxed);
                                let current = self.connections.direct_window(node, window)?;
                                let kind = delivery_window_kind(&current);
                                current.session.map(|session| (session, kind))
                            }),
                            azami_storage::messages::DIRECT_WINDOW_MISSING,
                        )
                        .await
                }
                .await;
                match notice {
                    Ok(Some(recipient)) => notices.push(recipient),
                    Ok(None) => {}
                    Err(error) => {
                        tracing::debug!(%error, "Could not record a missing delivery window");
                        failed = true;
                    }
                }
            }
        }
        (failed, held_until, notices)
    }

    async fn offer_first_input(
        &self,
        node: &str,
        generation: &str,
        pane: &str,
        window: &str,
        (as_of_ms, sampled_at): (i64, Instant),
    ) -> Result<(), MessageError> {
        let Some(first) = self.storage.claim_first_input(node, pane, window).await? else {
            return Ok(());
        };
        #[cfg(test)]
        {
            self.state
                .first_input_reservations
                .fetch_add(1, Ordering::Relaxed);
            let pause = self.state.after_first_input_claim.lock().unwrap().take();
            if let Some(pause) = pause {
                let (resume, waiting) = tokio::sync::oneshot::channel();
                pause.send(resume).unwrap();
                waiting.await.unwrap();
            }
        }
        let operator_sender = first.source_team.is_empty() && first.task.is_none();
        let purpose = if first.task.is_some() {
            DeliveryPurpose::Work
        } else {
            DeliveryPurpose::TeamMessage
        };
        let offer = Delivery {
            delivery_id: first.delivery,
            run_id: first.recipient.team.0,
            member_id: first.recipient.member.0,
            assignment_id: first.task.map_or_else(String::new, |task| task.0),
            pane_id: pane.to_owned(),
            window_id: Some(window.to_owned()),
            purpose: purpose.into(),
            action: DeliveryAction::FirstInput.into(),
            body_expires_at_unix_ms: first.expires_ms,
            short_reference: first.reference,
            message: Message {
                message_id: "first-input".into(),
                body: first.body,
                source_team_id: first.source_team,
                source_member_id: first.source_member,
                operator_sender,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let delivery = offer.delivery_id.clone();
        let expiry = first
            .expires_ms
            .map(|deadline| DirectOfferExpiry::new(deadline, as_of_ms, sampled_at));
        if !self
            .connections
            .send_direct(node, generation, first.placement, offer, expiry)
        {
            self.release_first_input(node, &delivery, pane, window)
                .await?;
        }
        Ok(())
    }

    async fn release_first_input(
        &self,
        node: &str,
        delivery: &str,
        pane: &str,
        window: &str,
    ) -> Result<(), MessageError> {
        self.storage
            .release_first_input(delivery, node, window)
            .await?;
        // The observation may have attached the seat on a replacement connection.
        if let Some((generation, _)) = self.connections.direct_gate(node)
            && let Some(observed) = self
                .connections
                .direct_windows(node)
                .and_then(|mut windows| windows.remove(pane))
            && observed.window_id.as_deref() == Some(window)
            && observed.session.is_some()
            && let Some((origin, digest)) =
                self.connections.connection_credential(node, &generation)
        {
            self.complete_observed_window(
                node,
                &generation,
                pane,
                &observed,
                (&origin, &digest),
                None,
            )
            .await;
            self.retry_node(node, &generation, None);
        }
        Ok(())
    }
}

fn delivery_window_kind(window: &DirectWindow) -> DirectWindowKind {
    if window.target_kind == azami_protocol::azami::v1::ObservedTargetKind::NativeTerminal {
        DirectWindowKind::NativeTerminal
    } else {
        DirectWindowKind::Adapter
    }
}

pub(super) fn index_windows(
    windows: &HashMap<String, DirectWindow>,
) -> HashMap<&str, Option<(&String, &DirectWindow)>> {
    let mut indexed = HashMap::new();
    for (pane, observation) in windows {
        if let Some(window) = observation.window_id.as_deref() {
            indexed
                .entry(window)
                .and_modify(|target| *target = None)
                .or_insert(Some((pane, observation)));
        }
    }
    indexed
}

fn default_report_header(
    team: &str,
    task: &str,
    member: &str,
    kind: azami_formation::ReportKind,
) -> String {
    use azami_formation::ReportKind;
    match kind {
        ReportKind::Progress => format!("Task {task} | {member} | Progress"),
        ReportKind::Result => {
            let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
            let mut result = format!(
                "Task {task} | {member} | Result | azami task close {}",
                quote(task)
            );
            if !team.is_empty() {
                result.push_str(&format!(" --team={}", quote(team)));
            }
            result
        }
    }
}

/// An unread Message or Report notifies its sender when the process ends.
fn input_kind(item: &DirectMessage) -> Input {
    let sent = ["delivery:message:", "delivery:report:"]
        .iter()
        .any(|prefix| item.delivery_id.starts_with(prefix));
    if sent && !item.source_member.is_empty() {
        Input::Message
    } else {
        Input::Notice
    }
}

fn preferred_reference(item: &DirectMessage) -> String {
    ShortReference::from_message_id(&item.message_id).map_or_else(
        || hex::encode(&Sha256::digest(item.delivery_id.as_bytes())[..4]),
        |reference| reference.to_string(),
    )
}

fn wire_offer(
    item: DirectMessage,
    session: &str,
    short_reference: String,
    retransmission: bool,
    action: DeliveryAction,
) -> Delivery {
    let operator_sender = item.source_team.is_empty() && item.message_id.starts_with("message:");
    Delivery {
        delivery_id: item.delivery_id,
        assignment_id: item
            .report
            .as_ref()
            .map_or_else(String::new, |report| report.task.clone()),
        run_id: item.recipient.team.0,
        member_id: item.recipient.member.0,
        pane_id: item.pane_id,
        expected_session_id: session.into(),
        window_id: item.window_id,
        purpose: DeliveryPurpose::TeamMessage.into(),
        action: action.into(),
        recovery_check_id: if item.require_loaded_codex {
            short_reference.clone()
        } else {
            String::new()
        },
        short_reference,
        retransmission,
        message: Message {
            message_id: item.message_id,
            body: item.body,
            source_team_id: item.source_team,
            source_member_id: item.source_member,
            operator_sender,
            announcement: item.announcement,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

impl WorkerTransport {
    async fn notice_unloaded_codex(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        window: &str,
        session: &str,
        credential: (&str, &[u8; 32]),
    ) -> Result<(), ConnectError> {
        use azami_storage::messages::DirectMessageOutcome;
        let Some((current, gate)) = self.connections.direct_gate(node) else {
            return Ok(());
        };
        let held = gate.lock_owned().await;
        if current != generation
            || !self
                .connections
                .is_waiting_codex(node, generation, delivery, window, session)
        {
            return Ok(());
        }
        let mut senders = Vec::new();
        for (id, needs_notice) in self
            .storage
            // Closing notices have no sender to notify.
            .codex_delivery_checks(node, &[])
            .await
            .map_err(team_messages::message_error)?
        {
            if needs_notice
                && self
                    .connections
                    .is_waiting_codex(node, generation, &id, window, session)
            {
                let (_, sender, _) = self
                    .storage
                    .record_direct_message_outcome(
                        &id,
                        node,
                        (window, None),
                        credential,
                        DirectMessageOutcome::CodexStillNotLoaded,
                    )
                    .await
                    .map_err(team_messages::message_error)?;
                if let Some(sender) = sender
                    && !senders.contains(&sender)
                {
                    senders.push(sender);
                }
            }
        }
        drop(held);
        for sender in senders {
            self.push_direct_to(&sender).await;
        }
        Ok(())
    }
}

impl DirectDeliveryService for WorkerTransport {
    async fn report_direct_delivery_outcome<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, ReportDirectDeliveryOutcomeRequest>,
    ) -> ServiceResult<impl Encodable<ReportDirectDeliveryOutcomeResponse> + Send + use<'a>> {
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        if request.socket_process_ended
            && let Some(process) = request.socket_process.clone()
        {
            self.connections
                .confirm_delivery_generation(&node, &request.connection_generation)
                .map_err(|error| delivery_receipt_error(DeliveryReceiptError::Ledger(error)))?;
            let dispatcher = self.direct_dispatcher();
            let origin = origin.to_owned();
            crate::run_delivery_write(async move {
                let dispatch = |recipient| dispatcher.retry_recipient(&recipient, None);
                dispatcher
                    .storage
                    .confirm_socket_exit(
                        &request.delivery_id,
                        &node,
                        &process,
                        (&origin, &digest),
                        dispatch,
                    )
                    .await
                    .map_err(team_messages::message_error)?;
                dispatcher.wake_full_receiver(&node);
                Ok::<_, ConnectError>(())
            })
            .await?;
            return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
        }
        use azami_storage::messages::DirectMessageOutcome;
        let reported_route = request.route.as_known();
        let message = request.delivery_id.starts_with("delivery:message:");
        let report = request.delivery_id.starts_with("delivery:report:");
        use azami_protocol::azami::v1::codex_delivery_check::State;
        let check = request.codex_check.as_option();
        let state = check.and_then(|check| check.state.as_known());
        if check.is_some()
            && (!message
                || (state == Some(State::HeldBeforeInput)
                    && request.direct_offer_reference.is_none())
                || reported_route != Some(DirectDeliveryRoute::SessionQueue)
                || !self
                    .connections
                    .supports_codex_delivery_checks(&node, &request.connection_generation))
        {
            return Err(ConnectError::invalid_argument(
                "direct_delivery_outcome_invalid",
            ));
        }
        let window = request
            .window_id
            .as_deref()
            .filter(|window| !window.is_empty() && window.len() <= 256)
            .ok_or_else(|| ConnectError::invalid_argument("direct_delivery_window_unavailable"))?;
        let generation = &request.connection_generation;
        let delivery = &request.delivery_id;
        if reported_route == Some(DirectDeliveryRoute::FirstInput) {
            let Some((_, gate)) = self.connections.direct_gate(&node) else {
                return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
            };
            let _dispatch = gate.lock().await;
            if let Some(pane) = self.connections.first_input_offer_pane(
                &node,
                generation,
                delivery,
                window,
                request.direct_offer_reference.as_deref(),
            ) {
                if request.outcome.as_known() == Some(DirectDeliveryOutcome::NotHandedOff) {
                    self.direct_dispatcher()
                        .release_first_input(&node, delivery, &pane, window)
                        .await
                        .map_err(team_messages::message_error)?;
                }
                self.connections
                    .forget_first_input(&node, generation, delivery);
            }
            return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
        }
        if let Some(check) = check {
            match state {
                Some(State::Loaded) => {
                    if self.connections.retry_loaded_codex(
                        &node,
                        generation,
                        delivery,
                        window,
                        &check.session_id,
                    ) {
                        self.direct_dispatcher().retry_node(&node, generation, None);
                    }
                    return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
                }
                Some(State::StillUnloaded) => {
                    self.notice_unloaded_codex(
                        &node,
                        generation,
                        delivery,
                        window,
                        &check.session_id,
                        (origin, &digest),
                    )
                    .await?;
                    return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
                }
                Some(State::HeldBeforeInput)
                    if request.outcome.as_known() == Some(DirectDeliveryOutcome::NotHandedOff) => {}
                _ => {
                    return Err(ConnectError::invalid_argument(
                        "direct_delivery_outcome_invalid",
                    ));
                }
            }
        }
        let codex_waiting = state == Some(State::HeldBeforeInput);
        let outcome = match request.outcome.as_known() {
            Some(DirectDeliveryOutcome::OwnedMessageReceived)
                if (message
                    || delivery
                        .starts_with(azami_storage::messages::SOCKET_START_NOTICE_PREFIX))
                    && request.reason.is_empty()
                    && reported_route == Some(DirectDeliveryRoute::SessionSocket)
                    && request.direct_offer_reference.is_some() =>
            {
                DirectMessageOutcome::OwnedMessageReceived
            }
            Some(DirectDeliveryOutcome::NotHandedOff) if codex_waiting => {
                DirectMessageOutcome::BeforeInput(None)
            }
            Some(DirectDeliveryOutcome::HandedOff)
                if request.reason.is_empty()
                    && reported_route == Some(DirectDeliveryRoute::CodexQueued) =>
            {
                DirectMessageOutcome::CodexQueued
            }
            Some(DirectDeliveryOutcome::HandedOff) if request.reason.is_empty() => {
                DirectMessageOutcome::HandedOff
            }
            Some(DirectDeliveryOutcome::NotHandedOff)
                if report
                    && request.reconciliation_pending == Some(false)
                    && request.direct_offer_reference.is_some()
                    && !request.reason.trim().is_empty() =>
            {
                DirectMessageOutcome::ReportNotSubmitted(&request.reason)
            }
            Some(DirectDeliveryOutcome::NotHandedOff) if !request.reason.trim().is_empty() => {
                if message
                    && !self
                        .connections
                        .supports_direct_final_refusal(&node, &request.connection_generation)
                {
                    DirectMessageOutcome::InputUnknown(&request.reason)
                } else {
                    DirectMessageOutcome::NotHandedOff(&request.reason)
                }
            }
            Some(DirectDeliveryOutcome::CodexAwaitingPickup)
                if message
                    && request.reason.is_empty()
                    && reported_route == Some(DirectDeliveryRoute::CodexQueued) =>
            {
                DirectMessageOutcome::CodexAwaitingPickup
            }
            Some(DirectDeliveryOutcome::InputUnknown) if !request.reason.trim().is_empty() => {
                DirectMessageOutcome::InputUnknown(&request.reason)
            }
            _ => {
                return Err(ConnectError::invalid_argument(
                    "direct_delivery_outcome_invalid",
                ));
            }
        };
        let failed = !matches!(
            outcome,
            DirectMessageOutcome::HandedOff
                | DirectMessageOutcome::CodexQueued
                | DirectMessageOutcome::OwnedMessageReceived
        );
        let queued = matches!(outcome, DirectMessageOutcome::CodexAwaitingPickup);
        let refused = message
            && matches!(
                outcome,
                DirectMessageOutcome::NotHandedOff(_) | DirectMessageOutcome::BeforeInput(_)
            );
        let (outcome, offer_outcome) = match outcome {
            DirectMessageOutcome::InputUnknown(_)
                if (message || report)
                    && request.reconciliation_pending == Some(true)
                    && matches!(
                        reported_route,
                        Some(DirectDeliveryRoute::SessionQueue | DirectDeliveryRoute::CodexQueued)
                    ) =>
            {
                (
                    DirectMessageOutcome::ReconcilingCodex,
                    DirectOfferOutcome::ReconcilingCodex,
                )
            }
            _ if !failed => (outcome, DirectOfferOutcome::HandedOff),
            _ => (outcome, DirectOfferOutcome::Failed),
        };
        let Some((_, gate)) = self.connections.direct_gate(&node) else {
            return Err(ConnectError::failed_precondition(
                "direct_delivery_offer_unavailable",
            ));
        };
        let dispatch = gate.lock().await;
        if matches!(outcome, DirectMessageOutcome::OwnedMessageReceived)
            && !self.connections.is_owned_message_offer(
                &node,
                generation,
                delivery,
                request
                    .direct_offer_reference
                    .as_deref()
                    .unwrap_or_default(),
            )
        {
            return Err(ConnectError::failed_precondition(
                "direct_delivery_offer_unavailable",
            ));
        }
        let final_refusal = refused
            && !matches!(outcome, DirectMessageOutcome::NotHandedOff(reason)
            if reason == azami_formation::PlainClaudeSession::ADVANCED_BEFORE_INPUT);
        let placement = self.connections.direct_offer_placement(
            &node,
            generation,
            delivery,
            window,
            (request.direct_offer_reference.as_deref(), final_refusal),
        );
        let (placement, plain_claude, input_offer) = match placement {
            Ok(Some(offer)) => offer,
            Ok(None) => return Response::ok(ReportDirectDeliveryOutcomeResponse::default()),
            Err(error)
                if request.reconciliation_pending == Some(false)
                    && error.message.as_deref() == Some("direct_delivery_offer_unavailable") =>
            {
                // A concurrent withdrawal or cleanup may already have ended
                // this offer. A repeated end report has no Ledger effect.
                return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
            }
            Err(error) => return Err(error),
        };
        if codex_waiting && !input_offer {
            return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
        }
        let claude_advanced = message
            && matches!(outcome, DirectMessageOutcome::NotHandedOff(reason)
                if reason == azami_formation::PlainClaudeSession::ADVANCED_BEFORE_INPUT)
            && reported_route == Some(DirectDeliveryRoute::SessionSocket)
            && request.direct_offer_reference.is_some()
            && plain_claude;
        // The live reference was checked under the dispatch gate. The seat
        // may already have advanced in the same window when this refusal arrives.
        let outcome = if claude_advanced {
            DirectMessageOutcome::BeforeClaudeRebind
        } else if message
            && input_offer
            && request.direct_offer_reference.is_some()
            && let DirectMessageOutcome::NotHandedOff(reason) = outcome
        {
            DirectMessageOutcome::BeforeInput(Some(reason))
        } else {
            outcome
        };

        // A notice takes a place in the receiver like any other input.
        let offered_handoff = matches!(outcome, DirectMessageOutcome::HandedOff)
            && request.direct_offer_reference.is_some();
        let original_handoff = (message || report) && offered_handoff;
        let outcome = if offered_handoff {
            request
                .socket_process
                .as_deref()
                .filter(|process| {
                    reported_route == Some(DirectDeliveryRoute::SessionSocket)
                        && azami_storage::messages::valid_socket_process(process)
                })
                .map_or(
                    if message {
                        DirectMessageOutcome::HandedOffWithOfferReference
                    } else {
                        outcome
                    },
                    DirectMessageOutcome::SocketHandoff,
                )
        } else {
            outcome
        };
        // Both refusals hold the delivery for a short retry. Only the busy one
        // stays out of the sender's list.
        let agent_unavailable = matches!(
            outcome,
            DirectMessageOutcome::BeforeInput(Some(
                azami_formation::message::DIRECT_AGENT_UNAVAILABLE
                    | azami_formation::message::DIRECT_RECEIVER_BUSY
            )) | DirectMessageOutcome::ReportNotSubmitted(
                azami_formation::message::DIRECT_AGENT_UNAVAILABLE
                    | azami_formation::message::DIRECT_RECEIVER_BUSY
            )
        );
        let outcome = self
            .storage
            .record_direct_message_outcome(
                delivery,
                &node,
                (window, (!claude_advanced).then_some(placement.as_str())),
                (origin, &digest),
                outcome,
            )
            .await;
        let (recorded, pending, withdraw_notice) = match outcome {
            Ok((false, None, false))
            | Err(azami_storage::messages::MessageError::CommitUnknown)
                if (message || report) && !failed =>
            {
                // The Worker may leave after an unknown commit. Check while
                // the original offer is still under this dispatch gate.
                if let Ok(Some(withdraw_notice)) = self
                    .storage
                    .confirmed_direct_message_offer(
                        delivery,
                        &node,
                        window,
                        &placement,
                        original_handoff,
                    )
                    .await
                {
                    if outcome.is_err() {
                        tracing::info!(
                            event = "direct_delivery_commit_recovered",
                            delivery_id = %delivery
                        );
                    }
                    (true, None, withdraw_notice)
                } else {
                    outcome.map_err(team_messages::message_error)?
                }
            }
            outcome => outcome.map_err(team_messages::message_error)?,
        };
        if queued {
            return Response::ok(ReportDirectDeliveryOutcomeResponse::default());
        }
        if recorded {
            let route = match reported_route {
                Some(DirectDeliveryRoute::SessionQueue | DirectDeliveryRoute::CodexQueued) => {
                    "session_queue"
                }
                Some(DirectDeliveryRoute::SessionSocket) => "session_socket",
                Some(DirectDeliveryRoute::Terminal) => "terminal",
                _ => "unknown",
            };
            let codex_queued = !failed && reported_route == Some(DirectDeliveryRoute::CodexQueued);
            tracing::info!(event = "direct_delivery_outcome", delivery_id = %delivery, route, handed_off = !failed, codex_queued, "Direct delivery outcome recorded");
            let observed = refused
                .then(|| self.connections.direct_window_session(&node, window))
                .flatten();
            if self.connections.finish_direct_offer(
                &node,
                generation,
                delivery,
                window,
                (
                    offer_outcome,
                    observed.as_deref(),
                    codex_waiting,
                    agent_unavailable,
                ),
            ) {
                let dispatcher = self.direct_dispatcher();
                if agent_unavailable {
                    dispatcher.retry_node_at(
                        &node,
                        generation,
                        None,
                        tokio::time::Instant::now()
                            + Duration::from_millis(u64::from(AGENT_UNAVAILABLE_RETRY_MS)),
                    );
                } else {
                    dispatcher.retry_node(&node, generation, None);
                }
            }
        }
        drop(dispatch);
        if withdraw_notice {
            self.withdraw_confirmed_direct_offer(delivery, false).await;
        }
        if let Some(recipient) = pending {
            self.push_direct_to(&recipient).await;
        }
        Response::ok(ReportDirectDeliveryOutcomeResponse::default())
    }
}
