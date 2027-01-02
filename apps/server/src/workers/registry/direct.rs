//! Direct delivery uses the existing subscription without the legacy reservation queue.
use super::*;
use crate::workers::direct_delivery::{DirectOfferOutcome, DirectRetry};
use azami_protocol::{WORKER_DIRECT_DELIVERY_CAPABILITY, azami::v1::DeliveryAction};

#[cfg(test)]
thread_local! {
    static DIRECT_WINDOW_PROJECTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) struct DirectSubscription {
    sender: mpsc::UnboundedSender<Delivery>,
    // Each entry identifies an offer the current connection actually received.
    offered: HashMap<String, DirectOffer>,
    dispatch: Arc<tokio::sync::Mutex<()>>,
    retry: Arc<Mutex<DirectRetry>>,
    /// Panes with too much unread input for Messages, or for Tasks when true.
    /// Their next start must wake dispatch.
    receiver_full: HashSet<(String, bool)>,
    /// The first registration among the Tasks that wait for such a receiver.
    receiver_full_task: Option<i64>,
}

#[derive(Default)]
struct DirectOffer {
    team: String,
    member: String,
    pane: String,
    session: String,
    window_id: Option<String>,
    reference: Option<String>,
    placement: String,
    window_reused: bool,
    retransmission: bool,
    outcome: Option<DirectOfferOutcome>,
    retry_ready: bool,
    retried_unavailable: bool,
    codex_waiting: bool,
    owned_message: bool,
    expiry: Option<DirectOfferExpiry>,
    withdrawn: bool,
    superseded_windows: HashSet<String>,
}

#[derive(Clone, Copy)]
pub(in crate::workers) struct DirectOfferExpiry {
    deadline_ms: i64,
    remaining: Duration,
    sampled_at: Instant,
}

impl DirectOfferExpiry {
    pub(in crate::workers) fn new(deadline_ms: i64, as_of_ms: i64, sampled_at: Instant) -> Self {
        let remaining =
            Duration::from_millis(deadline_ms.saturating_sub(as_of_ms).max(0).unsigned_abs());
        Self {
            deadline_ms,
            remaining,
            sampled_at,
        }
    }
}

impl DirectOffer {
    fn heartbeat_retry_due(&self, now: Instant) -> bool {
        self.outcome == Some(DirectOfferOutcome::AwaitingAvailableAgent)
            && !self.withdrawn
            && self.expiry.is_some_and(|expiry| {
                now.saturating_duration_since(expiry.sampled_at) < expiry.remaining
            })
    }

    fn withdraw(&mut self, delivery: &str, sender: &mpsc::UnboundedSender<Delivery>) {
        if !self.withdrawn && self.outcome != Some(DirectOfferOutcome::HandedOff) {
            let _ = sender.send(Delivery {
                delivery_id: delivery.to_owned(),
                pane_id: self.pane.clone(),
                window_id: self.window_id.clone(),
                expected_session_id: self.session.clone(),
                direct_offer_reference: self.reference.clone(),
                action: azami_protocol::azami::v1::DeliveryAction::WithdrawDirect.into(),
                ..Default::default()
            });
            self.withdrawn = true;
        }
    }

    /// Withdraw an offer that the Worker received for another seat or window. A dispatch can read
    /// a moved seat before it learns of the move, so call this before recording the new one.
    fn withdraw_superseded(
        &mut self,
        delivery: &str,
        sender: &mpsc::UnboundedSender<Delivery>,
        placement: &str,
        window: Option<&str>,
    ) {
        if self.reference.is_some()
            && (self.placement != placement || self.window_id.as_deref() != window)
        {
            self.withdraw(delivery, sender);
        }
    }

    fn waits_for_codex(&self, window: &str, session: &str) -> bool {
        self.codex_waiting
            && self.outcome == Some(DirectOfferOutcome::Failed)
            && !self.withdrawn
            && self.window_id.as_deref() == Some(window)
            && self.session == session
    }
}

#[derive(Eq, PartialEq)]
pub(in crate::workers) struct DirectWindow {
    pub(in crate::workers) follow: (bool, Vec<crate::observations::EndedWindow>),
    pub(in crate::workers) target_kind: azami_protocol::azami::v1::ObservedTargetKind,
    pub(in crate::workers) window_id: Option<String>,
    pub(in crate::workers) session: Option<String>,
    pub(in crate::workers) permits_first_input: bool,
    pub(in crate::workers) native_claude: bool,
    pub(in crate::workers) shared_receiver_busy: bool,
    pub(in crate::workers) owned_message_revision: Option<String>,
    pub(in crate::workers) receiver_queue: Option<azami_agent_runtime::ReceiverQueue>,
    pub(in crate::workers) awaits_answer: bool,
    pub(in crate::workers) foreground_launch: Option<String>,
}

fn permits_first_input(target: &crate::observations::PaneObservation) -> bool {
    target.window_seatable
        && target.target_kind == azami_protocol::azami::v1::ObservedTargetKind::Adapter
        && target.session.is_none()
        && target.owned_launch.is_none()
}

impl Connection {
    fn supports_direct_reconciliation(&self) -> bool {
        self.capabilities
            .iter()
            .any(|capability| capability == azami_protocol::WORKER_DIRECT_RECONCILIATION_CAPABILITY)
    }

    fn supports_direct(&self) -> bool {
        self.capabilities
            .iter()
            .any(|cap| cap == WORKER_DIRECT_DELIVERY_CAPABILITY)
    }

    pub(super) fn subscribe_direct(&mut self) -> Option<mpsc::UnboundedReceiver<Delivery>> {
        if !self.supports_direct() {
            return None;
        }
        let (sender, receiver) = mpsc::unbounded_channel();
        self.direct = Some(DirectSubscription {
            sender,
            offered: HashMap::new(),
            dispatch: Arc::new(tokio::sync::Mutex::new(())),
            retry: Arc::default(),
            receiver_full: HashSet::new(),
            receiver_full_task: None,
        });
        Some(receiver)
    }
}

impl WorkerConnections {
    pub(in crate::workers) fn live_direct_stage(
        &self,
        node: &str,
        delivery: &str,
    ) -> Option<&'static str> {
        self.nodes()
            .get(node)
            .and_then(|entry| entry.connection.as_ref())
            .filter(|connection| connection.is_live(Instant::now()))
            .and_then(|connection| connection.direct.as_ref())
            .filter(|direct| !direct.sender.is_closed())
            .and_then(|direct| direct.offered.get(delivery))
            .filter(|offer| !offer.withdrawn)
            .and_then(|offer| match offer.outcome {
                None if !offer.retransmission => Some("waiting"),
                None | Some(DirectOfferOutcome::ReconcilingCodex) => Some("awaiting_confirmation"),
                _ => None,
            })
    }

    pub(in crate::workers) fn direct_windows(
        &self,
        node_id: &str,
    ) -> Option<HashMap<String, DirectWindow>> {
        let nodes = self.nodes();
        Self::observed_direct_windows(node_id, nodes.get(node_id)?)
    }

    fn observed_direct_windows(
        node_id: &str,
        node: &Node,
    ) -> Option<HashMap<String, DirectWindow>> {
        let (panes, owned_messages) = Self::observed_direct_panes(node)?;
        Some(
            panes
                .map(|pane| {
                    (
                        pane.observation.pane_id.clone(),
                        Self::project_direct_window(node_id, pane, owned_messages),
                    )
                })
                .collect(),
        )
    }

    fn observed_direct_panes(
        node: &Node,
    ) -> Option<(
        impl Iterator<Item = &crate::observations::ProjectedPane>,
        bool,
    )> {
        let connection = node.connection.as_ref()?;
        if !connection.supports_direct() || !node.projection.is_current() {
            return None;
        }
        let owned_messages = connection
            .capabilities
            .iter()
            .any(|capability| capability == azami_protocol::WORKER_OWNED_MESSAGE_CAPABILITY);
        Some((node.projection.panes(), owned_messages))
    }

    fn project_direct_window(
        node_id: &str,
        pane: &crate::observations::ProjectedPane,
        owned_messages: bool,
    ) -> DirectWindow {
        #[cfg(test)]
        DIRECT_WINDOW_PROJECTIONS.set(DIRECT_WINDOW_PROJECTIONS.get() + 1);
        let observation = &pane.observation;
        let session = observation
            .session
            .as_ref()
            .filter(|session| !session.continuity_only);
        let owned = observation
            .owned_codex()
            .filter(|launch| owned_messages && launch.message_delivery_supported)
            .and_then(|launch| {
                let binding = SeatBinding {
                    node_id: node_id.to_owned(),
                    pane_id: observation.pane_id.clone(),
                    session_id: launch.session(),
                    window_id: observation.window_id.clone(),
                };
                let revision = super::owned_offer_revision(&binding, &pane.revision)?;
                Some((binding.session_id, revision))
            });
        let (session_id, owned_message_revision) = match owned {
            Some((session, revision)) => (Some(session), Some(revision)),
            None => (session.map(|session| session.session_id.clone()), None),
        };
        DirectWindow {
            follow: session
                .map(|seen| {
                    (
                        seen.window_rebind_verified,
                        seen.ended_windows
                            .iter()
                            .flat_map(|ended| {
                                ended
                                    .predecessor
                                    .iter()
                                    .chain(ended.replaced.iter().map(|old| &old.window))
                            })
                            .cloned()
                            .collect(),
                    )
                })
                .unwrap_or_default(),
            target_kind: observation.target_kind,
            window_id: observation.window_id.clone(),
            session: session_id,
            permits_first_input: permits_first_input(observation),
            owned_message_revision,
            native_claude: session
                .is_some_and(|session| session.agent_runtime_id.as_deref() == Some("claude-code")),
            shared_receiver_busy: observation.shared_receiver_busy(),
            receiver_queue: observation.receiver_queue(),
            awaits_answer: observation.awaits_answer(),
            foreground_launch: session.and_then(|session| session.foreground_launch.clone()),
        }
    }

    /// Remember that Messages, or Tasks from this registration on, wait for the
    /// receiver in this pane to read.
    pub(in crate::workers) fn mark_receiver_full(
        &self,
        node: &str,
        (pane, tasks): (&str, bool),
        registration: Option<i64>,
    ) {
        if let Some(direct) = self
            .nodes()
            .get_mut(node)
            .and_then(|node| node.connection.as_mut()?.direct.as_mut())
        {
            direct.receiver_full.insert((pane.to_owned(), tasks));
            direct.receiver_full_task = direct
                .receiver_full_task
                .into_iter()
                .chain(registration)
                .min();
        }
    }

    /// Whether Messages, or Tasks, wait for the receiver in this pane to read.
    pub(crate) fn waits_for_receiver(&self, node: &str, pane: &str, tasks: bool) -> bool {
        self.nodes()
            .get(node)
            .and_then(|node| node.connection.as_ref()?.direct.as_ref())
            .is_some_and(|direct| {
                direct
                    .receiver_full
                    .iter()
                    .any(|(full, kind)| full == pane && *kind == tasks)
            })
    }

    /// Whether a start can release held input. The next pass marks it again.
    pub(in crate::workers) fn take_receiver_full(
        &self,
        node: &str,
    ) -> Option<(String, Option<i64>)> {
        let mut nodes = self.nodes();
        let connection = nodes.get_mut(node)?.connection.as_mut()?;
        let direct = connection.direct.as_mut()?;
        let task = direct.receiver_full_task.take();
        let full = std::mem::take(&mut direct.receiver_full);
        (!full.is_empty()).then(|| (connection.generation.clone(), task))
    }

    pub(in crate::workers) fn direct_gate(
        &self,
        node: &str,
    ) -> Option<(String, Arc<tokio::sync::Mutex<()>>)> {
        let nodes = self.nodes();
        let connection = nodes.get(node)?.connection.as_ref()?;
        let direct = connection.direct.as_ref()?;
        Some((connection.generation.clone(), Arc::clone(&direct.dispatch)))
    }

    // The caller holds its subscription's dispatch gate. Never wait for an
    // older subscription while holding the replacement's dispatch gate.
    pub(in crate::workers) fn try_direct_claim(
        &self,
        node: &str,
    ) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        self.nodes().get(node)?;
        // Revoking a Node must not create a second lock while its old claim is
        // still being settled.
        let mut gates = self.direct_claims.lock().expect("direct claim registry");
        let gate = gates
            .get(node)
            .and_then(std::sync::Weak::upgrade)
            .unwrap_or_else(|| {
                gates.retain(|_, gate| gate.strong_count() != 0);
                let gate = Arc::default();
                gates.insert(node.to_owned(), Arc::downgrade(&gate));
                gate
            });
        gate.try_lock_owned().ok()
    }

    pub(in crate::workers) fn supports_first_input(&self, node: &str, generation: &str) -> bool {
        current(&mut self.nodes(), node, generation).is_ok_and(|connection| {
            connection.direct.is_some()
                && connection
                    .capabilities
                    .iter()
                    .any(|value| value == azami_protocol::WORKER_FIRST_INPUT_CAPABILITY)
        })
    }

    pub(in crate::workers) fn first_input_offer_pane(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        window: &str,
        reference: Option<&str>,
    ) -> Option<String> {
        let mut nodes = self.nodes();
        let direct = current(&mut nodes, node, generation)
            .ok()?
            .direct
            .as_ref()?;
        let offer = direct.offered.get(delivery)?;
        (offer.session.is_empty()
            && offer.window_id.as_deref() == Some(window)
            && reference.is_some()
            && offer.reference.as_deref() == reference)
            .then(|| offer.pane.clone())
    }

    pub(in crate::workers) fn connection_credential(
        &self,
        node: &str,
        generation: &str,
    ) -> Option<(String, [u8; 32])> {
        let mut nodes = self.nodes();
        current(&mut nodes, node, generation)
            .ok()?
            .credential
            .clone()
    }

    pub(in crate::workers) fn forget_first_input(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
    ) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(direct) = &mut connection.direct
        {
            direct.offered.remove(delivery);
        }
    }

    pub(in crate::workers) fn direct_retry(
        &self,
        node: &str,
        generation: &str,
    ) -> Option<Arc<Mutex<DirectRetry>>> {
        self.direct_retry_for_dispatch(node, generation, None)
    }

    pub(in crate::workers) fn direct_retry_for_dispatch(
        &self,
        node: &str,
        generation: &str,
        dispatch: Option<&Arc<tokio::sync::Mutex<()>>>,
    ) -> Option<Arc<Mutex<DirectRetry>>> {
        let mut nodes = self.nodes();
        let direct = current(&mut nodes, node, generation)
            .ok()?
            .direct
            .as_ref()?;
        (!direct.sender.is_closed()
            && dispatch.is_none_or(|dispatch| Arc::ptr_eq(dispatch, &direct.dispatch)))
        .then(|| Arc::clone(&direct.retry))
    }

    pub(in crate::workers) fn live_direct_subscriptions(&self) -> Vec<(String, String)> {
        let now = Instant::now();
        self.nodes()
            .iter()
            .filter_map(|(node, entry)| {
                let connection = entry.connection.as_ref()?;
                let direct = connection.direct.as_ref()?;
                (connection.is_live(now) && !direct.sender.is_closed())
                    .then(|| (node.clone(), connection.generation.clone()))
            })
            .collect()
    }

    pub(in crate::workers) fn direct_dispatch_gates(&self) -> Vec<Arc<tokio::sync::Mutex<()>>> {
        let nodes = self.nodes();
        let mut gates: Vec<_> = nodes
            .iter()
            .filter_map(|(node, entry)| {
                let direct = entry.connection.as_ref()?.direct.as_ref()?;
                Some((node, Arc::clone(&direct.dispatch)))
            })
            .collect();
        gates.sort_unstable_by_key(|(node, _)| *node);
        gates.into_iter().map(|(_, gate)| gate).collect()
    }

    pub(in crate::workers) fn direct_window_session(
        &self,
        node: &str,
        window: &str,
    ) -> Option<String> {
        self.direct_window(node, window)?.session
    }

    pub(in crate::workers) fn observed_direct_window_missing(
        &self,
        node: &str,
        window: &str,
    ) -> bool {
        let nodes = self.nodes();
        let Some(node) = nodes.get(node) else {
            return false;
        };
        if !node
            .connection
            .as_ref()
            .is_some_and(|connection| connection.is_live(Instant::now()))
        {
            return false;
        }
        Self::observed_direct_panes(node).is_some_and(|(mut panes, _)| {
            !panes.any(|pane| pane.observation.window_id.as_deref() == Some(window))
        })
    }

    pub(in crate::workers) fn direct_window(
        &self,
        node: &str,
        window: &str,
    ) -> Option<DirectWindow> {
        let nodes = self.nodes();
        let (panes, owned_messages) = Self::observed_direct_panes(nodes.get(node)?)?;
        // Prove the window is unique before building its owned projection.
        let mut matching =
            panes.filter(|pane| pane.observation.window_id.as_deref() == Some(window));
        let pane = matching.next()?;
        matching
            .next()
            .is_none()
            .then(|| Self::project_direct_window(node, pane, owned_messages))
    }

    pub(in crate::workers) fn retry_direct_window(&self, node: &str, generation: &str, pane: &str) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(direct) = &mut connection.direct
        {
            for (delivery, offer) in &mut direct.offered {
                if !offer.codex_waiting
                    && offer.pane == pane
                    && (matches!(
                        offer.outcome,
                        Some(
                            DirectOfferOutcome::Failed
                                | DirectOfferOutcome::AwaitingAvailableAgent
                                | DirectOfferOutcome::ReconcilingCodex
                        )
                    ) || (offer.outcome.is_none()
                        && !offer.retransmission
                        && delivery.starts_with("delivery:message:")))
                {
                    offer.retry_ready = true;
                }
            }
        }
    }

    pub(in crate::workers) fn supports_direct_reconciliation(
        &self,
        node: &str,
        generation: &str,
    ) -> bool {
        current(&mut self.nodes(), node, generation)
            .is_ok_and(|connection| connection.supports_direct_reconciliation())
    }

    pub(in crate::workers) fn supports_codex_delivery_checks(
        &self,
        node: &str,
        generation: &str,
    ) -> bool {
        current(&mut self.nodes(), node, generation).is_ok_and(|connection| {
            connection.capabilities.iter().any(|capability| {
                capability == azami_protocol::WORKER_CODEX_DELIVERY_CHECKS_CAPABILITY
            })
        })
    }

    pub(in crate::workers) fn supports_direct_final_refusal(
        &self,
        node: &str,
        generation: &str,
    ) -> bool {
        current(&mut self.nodes(), node, generation).is_ok_and(|connection| {
            connection
                .capabilities
                .iter()
                .any(|cap| cap == azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY)
        })
    }

    pub(in crate::workers) fn send_direct(
        &self,
        node_id: &str,
        generation: &str,
        placement: String,
        mut offer: Delivery,
        expiry: Option<DirectOfferExpiry>,
    ) -> bool {
        let mut nodes = self.nodes();
        // Check the projection and enqueue under the same lock as observation reports.
        if offer.action == DeliveryAction::FirstInput
            && !nodes.get(node_id).is_some_and(|node| {
                let PaneView::Current(pane) = node.projection.pane(&offer.pane_id) else {
                    return false;
                };
                let target = &pane.observation;
                offer.window_id.is_some()
                    && target.window_id == offer.window_id
                    && permits_first_input(target)
                    && !node.projection.panes().any(|pane| {
                        let other = &pane.observation;
                        other.pane_id != offer.pane_id && other.window_id == offer.window_id
                    })
            })
        {
            return false;
        }
        if let Ok(connection) = current(&mut nodes, node_id, generation)
            && (!offer.retransmission || connection.supports_direct_reconciliation())
            && let Some(direct) = &mut connection.direct
            && direct.can_send(
                &offer.delivery_id,
                &offer.pane_id,
                offer.window_id.as_deref(),
                &placement,
            )
        {
            let delivery_id = offer.delivery_id.clone();
            let team = offer.run_id.clone();
            let member = offer.member_id.clone();
            let pane = offer.pane_id.clone();
            let session = offer.expected_session_id.clone();
            let window_id = offer.window_id.clone();
            let owned_message = offer.owned_message_placement.is_some();
            if owned_message
                && offer
                    .delivery_id
                    .starts_with(azami_storage::messages::SOCKET_START_NOTICE_PREFIX)
            {
                offer.body_expires_at_unix_ms = expiry.map(|expiry| expiry.deadline_ms);
            }
            let retransmission = offer.retransmission;
            let codex_retry = !offer.recovery_check_id.is_empty();
            let reference = uuid::Uuid::new_v4().to_string();
            offer.direct_offer_reference = Some(reference.clone());
            if let Some(previous) = direct.offered.get_mut(&delivery_id) {
                previous.withdraw_superseded(
                    &delivery_id,
                    &direct.sender,
                    &placement,
                    window_id.as_deref(),
                );
            }
            if direct.sender.send(offer).is_ok() {
                let current = direct.offered.entry(delivery_id).or_default();
                current.window_reused = window_id.as_ref().is_some_and(|window| {
                    current.window_id.as_ref() == Some(window)
                        || current.superseded_windows.contains(window)
                });
                current.reference = Some(reference);
                if current.placement != placement
                    || current.window_id != window_id
                    || current.session != session
                {
                    current.retried_unavailable = false;
                }
                current.placement = placement;
                if current.window_id != window_id
                    && let Some(previous) = current.window_id.take()
                {
                    current.superseded_windows.insert(previous);
                }
                current.pane = pane;
                current.session = session;
                current.team = team;
                current.member = member;
                current.window_id = window_id;
                current.outcome = None;
                current.retransmission = retransmission;
                current.retry_ready = false;
                current.codex_waiting = codex_retry;
                current.owned_message = owned_message;
                current.expiry = expiry;
                current.withdrawn = false;
                return true;
            }
        }
        false
    }

    pub(in crate::workers) fn tracked_direct_placements(
        &self,
        node: &str,
        generation: &str,
    ) -> HashSet<String> {
        current(&mut self.nodes(), node, generation)
            .ok()
            .and_then(|connection| connection.direct.as_ref())
            .map(|direct| {
                direct
                    .offered
                    .values()
                    .filter(|offer| {
                        !offer.withdrawn && offer.outcome != Some(DirectOfferOutcome::HandedOff)
                    })
                    .map(|offer| offer.placement.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(in crate::workers) fn withdraw_retired_direct_placements(
        &self,
        node: &str,
        generation: &str,
        dispatch: &Arc<tokio::sync::Mutex<()>>,
        placements: &HashSet<String>,
    ) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(direct) = &mut connection.direct
            && Arc::ptr_eq(dispatch, &direct.dispatch)
        {
            for (id, offer) in &mut direct.offered {
                if placements.contains(&offer.placement)
                    && !azami_storage::messages::is_closing_notice(id)
                {
                    offer.withdraw(id, &direct.sender);
                }
            }
        }
    }

    pub(in crate::workers) fn withdraw_direct_where(
        &self,
        terminal: bool,
        mut should_withdraw: impl FnMut(&str, &str, &str, &str, &str, Option<&str>) -> bool,
    ) {
        for (node, entry) in self.nodes().iter_mut() {
            let Some(direct) = entry
                .connection
                .as_mut()
                .and_then(|connection| connection.direct.as_mut())
            else {
                continue;
            };
            for (delivery, offer) in &mut direct.offered {
                if offer.outcome != Some(DirectOfferOutcome::HandedOff)
                    && (!offer.withdrawn || terminal)
                    && should_withdraw(
                        delivery,
                        node,
                        &offer.team,
                        &offer.member,
                        &offer.pane,
                        offer.window_id.as_deref(),
                    )
                {
                    offer.withdraw(delivery, &direct.sender);
                    if terminal {
                        offer.outcome = Some(DirectOfferOutcome::HandedOff);
                    }
                }
            }
        }
    }

    /// An eligible offer reports whether a held retry was already released.
    pub(in crate::workers) fn direct_offer_released(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        pane: &str,
        window: &str,
        placement: &str,
    ) -> Option<bool> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node, generation).ok()?;
        let direct = connection.direct.as_ref()?;
        let ready = direct.can_send(delivery, pane, Some(window), placement);
        let held = Some(DirectOfferOutcome::AwaitingAvailableAgent);
        let offer = direct.offered.get(delivery);
        let released = offer.is_some_and(|offer| offer.retry_ready && offer.outcome == held);
        ready.then_some(released)
    }

    /// Return the placement, whether it targets plain Claude, and whether it is for input.
    pub(in crate::workers) fn direct_offer_placement(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        window: &str,
        (reference, final_refusal): (Option<&str>, bool),
    ) -> Result<Option<(String, bool, bool)>, ConnectError> {
        let mut nodes = self.nodes();
        let offer = current(&mut nodes, node, generation)?
            .direct
            .as_ref()
            .and_then(|direct| direct.offered.get(delivery))
            .ok_or_else(|| {
                ConnectError::failed_precondition("direct_delivery_offer_unavailable")
            })?;
        if offer.window_id.as_deref() == Some(window) {
            // A window used for only one offer also identifies it for older Workers.
            let matches = reference.map_or(!offer.window_reused, |reference| {
                offer.reference.as_deref() == Some(reference)
            });
            let late_refusal = final_refusal
                && reference.is_some()
                && !offer.retransmission
                && offer.outcome.is_none();
            return Ok((matches && (!offer.withdrawn || late_refusal)).then(|| {
                (
                    offer.placement.clone(),
                    azami_formation::PlainClaudeSession::parse(&offer.session).is_some(),
                    !offer.retransmission,
                )
            }));
        }
        if offer.superseded_windows.contains(window) {
            return Ok(None);
        }
        Err(ConnectError::failed_precondition(
            "direct_delivery_offer_unavailable",
        ))
    }

    pub(in crate::workers) fn is_owned_message_offer(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        reference: &str,
    ) -> bool {
        current(&mut self.nodes(), node, generation)
            .ok()
            .and_then(|connection| connection.direct.as_ref()?.offered.get(delivery))
            .is_some_and(|offer| {
                offer.owned_message && offer.reference.as_deref() == Some(reference)
            })
    }

    pub(in crate::workers) fn finish_direct_offer(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        window: &str,
        (outcome, observed_session, codex_waiting, agent_unavailable): (
            DirectOfferOutcome,
            Option<&str>,
            bool,
            bool,
        ),
    ) -> bool {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(direct) = &mut connection.direct
            && let Some(offer) = direct.offered.get_mut(delivery)
            && offer.window_id.as_deref() == Some(window)
            && offer.outcome != Some(DirectOfferOutcome::HandedOff)
        {
            let resume_following = offer.codex_waiting && !codex_waiting;
            offer.codex_waiting = codex_waiting;
            // A transient input probe can fail without changing the published view.
            let retry_unavailable = agent_unavailable && !offer.retried_unavailable;
            offer.retried_unavailable |= retry_unavailable;
            offer.outcome = Some(if agent_unavailable && !retry_unavailable {
                DirectOfferOutcome::AwaitingAvailableAgent
            } else {
                outcome
            });
            if retry_unavailable
                || observed_session.is_some_and(|observed| {
                    observed != offer.session || (agent_unavailable && offer.retry_ready)
                })
            {
                offer.retry_ready = !codex_waiting;
                return true;
            }
            return resume_following;
        }
        false
    }

    pub(in crate::workers) fn retry_unavailable_agents(
        &self,
        node: &str,
        generation: &str,
        now: Instant,
    ) -> bool {
        let mut nodes = self.nodes();
        if !current(&mut nodes, node, generation).is_ok_and(|connection| {
            connection.direct.as_ref().is_some_and(|direct| {
                direct
                    .offered
                    .values()
                    .any(|offer| offer.heartbeat_retry_due(now))
            })
        }) {
            return false;
        }
        let Some(windows) = nodes
            .get(node)
            .and_then(|entry| Self::observed_direct_windows(node, entry))
        else {
            return false;
        };
        let Some(direct) = nodes
            .get_mut(node)
            .and_then(|entry| entry.connection.as_mut())
            .and_then(|connection| connection.direct.as_mut())
        else {
            return false;
        };
        let mut ready = false;
        for offer in direct.offered.values_mut() {
            if offer.heartbeat_retry_due(now)
                && windows.get(&offer.pane).is_some_and(|observed| {
                    observed.window_id == offer.window_id
                        && observed.session.as_deref() == Some(offer.session.as_str())
                })
            {
                offer.retry_ready = true;
                ready = true;
            }
        }
        ready
    }

    /// A new subscription starts a read-only check before claiming a held body.
    pub(in crate::workers) fn codex_ready_to_claim(
        &self,
        (node, generation): (&str, &str),
        item: &azami_storage::messages::DirectMessage,
        (pane, window, session): (&str, &str, &str),
        expiry: Option<DirectOfferExpiry>,
    ) -> bool {
        let mut nodes = self.nodes();
        let Some(direct) = current(&mut nodes, node, generation)
            .ok()
            .and_then(|connection| connection.direct.as_mut())
        else {
            return false;
        };
        let offer = direct.offered.entry(item.delivery_id.clone()).or_default();
        if offer.waits_for_codex(window, session) && offer.pane == pane {
            return offer.retry_ready;
        }
        if !offer.withdrawn && offer.outcome.is_none() && offer.window_id.is_some() {
            return false;
        }
        offer.withdraw_superseded(
            &item.delivery_id,
            &direct.sender,
            &item.placement_event_id,
            Some(window),
        );
        offer.reference = None;
        offer.placement.clone_from(&item.placement_event_id);
        if let Some(previous) = offer.window_id.replace(window.to_owned())
            && previous != window
        {
            offer.superseded_windows.insert(previous);
        }
        offer.team.clone_from(&item.recipient.team.0);
        offer.member.clone_from(&item.recipient.member.0);
        offer.pane = pane.to_owned();
        offer.session = session.to_owned();
        offer.outcome = Some(DirectOfferOutcome::Failed);
        offer.retry_ready = false;
        offer.codex_waiting = true;
        offer.expiry = expiry;
        offer.withdrawn = false;
        false
    }

    pub(in crate::workers) fn codex_waits(
        &self,
        node: &str,
        generation: &str,
        now: Instant,
    ) -> HashMap<String, (String, String, String)> {
        // A heartbeat can start a reconciliation near the end of a lease.
        let grace = self.lease_timeout.saturating_add(Duration::from_millis(
            azami_config::DEFAULT_DELIVERY_DEADLINE_MS.get(),
        ));
        current(&mut self.nodes(), node, generation)
            .ok()
            .and_then(|connection| connection.direct.as_mut())
            .map(|direct| {
                let before = direct.offered.len();
                direct.offered.retain(|_, offer| {
                    offer.expiry.is_none_or(|expiry| {
                        now.saturating_duration_since(expiry.sampled_at)
                            <= expiry.remaining.saturating_add(grace)
                    })
                });
                let removed = before - direct.offered.len();
                if removed != 0 {
                    tracing::info!(node_id = %node, count = removed, "Discarded stale direct offers");
                }
                direct
                    .offered
                    .iter()
                    .filter_map(|(id, offer)| {
                        if !offer.codex_waiting
                            || offer.outcome != Some(DirectOfferOutcome::Failed)
                            || offer.withdrawn
                            || offer.expiry.is_some_and(|expiry| {
                                now.saturating_duration_since(expiry.sampled_at) >= expiry.remaining
                            })
                        {
                            return None;
                        }
                        Some((
                            id.clone(),
                            (
                                offer.pane.clone(),
                                offer.window_id.clone()?,
                                offer.session.clone(),
                            ),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(in crate::workers) fn send_direct_check(
        &self,
        node: &str,
        generation: &str,
        offer: Delivery,
    ) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && (offer.socket_process.is_none()
                || connection
                    .capabilities
                    .iter()
                    .any(|cap| cap == azami_protocol::WORKER_SOCKET_EXIT_CAPABILITY))
            && let Some(direct) = &connection.direct
        {
            let _ = direct.sender.send(offer);
        }
    }

    pub(in crate::workers) fn codex_retries_in_flight(
        &self,
        node: &str,
        generation: &str,
    ) -> HashSet<String> {
        current(&mut self.nodes(), node, generation)
            .ok()
            .and_then(|connection| connection.direct.as_ref())
            .map(|direct| {
                direct
                    .offered
                    .iter()
                    .filter(|(_, offer)| {
                        offer.codex_waiting && !offer.withdrawn && offer.outcome.is_none()
                    })
                    .map(|(id, _)| id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(in crate::workers) fn is_waiting_codex(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        window: &str,
        session: &str,
    ) -> bool {
        current(&mut self.nodes(), node, generation)
            .ok()
            .and_then(|connection| connection.direct.as_ref())
            .and_then(|direct| direct.offered.get(delivery))
            .is_some_and(|offer| offer.waits_for_codex(window, session))
    }

    pub(in crate::workers) fn retry_loaded_codex(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        window: &str,
        session: &str,
    ) -> bool {
        let mut nodes = self.nodes();
        let Some(direct) = current(&mut nodes, node, generation)
            .ok()
            .and_then(|connection| connection.direct.as_mut())
        else {
            return false;
        };
        let Some(offer) = direct
            .offered
            .get(delivery)
            .filter(|offer| offer.waits_for_codex(window, session))
        else {
            return false;
        };
        let pane = offer.pane.clone();
        for item in direct
            .offered
            .values_mut()
            .filter(|item| item.waits_for_codex(window, session) && item.pane == pane)
        {
            item.retry_ready = true;
        }
        true
    }

    #[cfg(test)]
    pub(in crate::workers) fn direct_offer_count(&self, node: &str, generation: &str) -> usize {
        current(&mut self.nodes(), node, generation)
            .unwrap()
            .direct
            .as_ref()
            .unwrap()
            .offered
            .len()
    }

    pub(in crate::workers) fn forget_completed_direct(
        &self,
        node: &str,
        generation: &str,
        pane: Option<&str>,
        waiting: &HashSet<&str>,
        as_of_ms: i64,
    ) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(direct) = &mut connection.direct
        {
            direct.offered.retain(|id, offer| {
                if pane.is_some_and(|pane| pane != offer.pane) || waiting.contains(id.as_str()) {
                    return true;
                }
                // Expiry rules out a new offer, but an active attempt may still
                // report a handoff for input submitted before the deadline.
                if id.starts_with("delivery:message:")
                    && offer
                        .expiry
                        .is_some_and(|expiry| expiry.deadline_ms <= as_of_ms)
                    && (offer.withdrawn
                        || matches!(
                            offer.outcome,
                            Some(
                                DirectOfferOutcome::Failed
                                    | DirectOfferOutcome::AwaitingAvailableAgent
                                    | DirectOfferOutcome::HandedOff
                            )
                        ))
                {
                    offer.withdraw(id, &direct.sender);
                    return false;
                }
                offer.outcome != Some(DirectOfferOutcome::HandedOff)
                    || !offer.superseded_windows.is_empty()
            });
        }
    }
}

impl DirectSubscription {
    fn can_send(&self, delivery: &str, pane: &str, window: Option<&str>, placement: &str) -> bool {
        self.offered.get(delivery).is_none_or(|prior| {
            (prior.withdrawn
                || (prior.retry_ready && prior.outcome.is_some())
                || prior.pane != pane
                || prior.placement != placement
                || prior.window_id.as_deref() != window)
                && prior.outcome != Some(DirectOfferOutcome::HandedOff)
        })
    }
}

pub(super) async fn receive(
    receiver: &mut Option<mpsc::UnboundedReceiver<Delivery>>,
) -> Option<Delivery> {
    match receiver {
        Some(receiver) => receiver.recv().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod selected_window_tests {
    use super::*;
    use azami_protocol::azami::v1::{ObservationSnapshot, ObservedSession};

    fn observed_windows(count: usize, duplicate: bool) -> WorkerConnections {
        let connections = WorkerConnections::new(Duration::from_secs(10));
        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
        );
        let panes = (0..count)
            .map(|index| {
                let window = if index == 1 && duplicate { 0 } else { index };
                ObservedPane {
                    pane_id: format!("pane-{index}"),
                    window_id: Some(format!("window-{window}")),
                    session: ObservedSession {
                        session_id: format!("session-{index}"),
                        agent_runtime_id: Some("claude-code".into()),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }
            })
            .collect();
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes,
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
        connections
    }

    #[test]
    fn missing_message_window_requires_current_unambiguous_observation() {
        let registry = observed_windows(2, true);
        assert!(registry.observed_direct_window_missing("node", "gone"));
        assert!(!registry.observed_direct_window_missing("node", "window-0"));
        assert!(!registry.observed_direct_window_missing("other-node", "gone"));
        registry.connect(
            "node",
            "new-generation",
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
        );
        assert!(!registry.observed_direct_window_missing("node", "gone"));
    }

    #[test]
    fn selected_direct_window_projects_only_the_unique_match() {
        let connections = observed_windows(32, false);
        let bulk = connections.direct_windows("node").unwrap();
        DIRECT_WINDOW_PROJECTIONS.set(0);
        let selected = connections.direct_window("node", "window-0");
        assert!(selected.as_ref() == bulk.get("pane-0"));
        assert_eq!(
            DIRECT_WINDOW_PROJECTIONS.get(),
            1,
            "only the selected window should be projected"
        );

        DIRECT_WINDOW_PROJECTIONS.set(0);
        assert!(connections.direct_window("node", "missing").is_none());
        assert!(
            observed_windows(2, true)
                .direct_window("node", "window-0")
                .is_none()
        );
        assert_eq!(DIRECT_WINDOW_PROJECTIONS.get(), 0);

        connections.connect(
            "node",
            "new-generation",
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
        );
        assert!(connections.direct_window("node", "window-0").is_none());
    }

    const HELD: &str = "delivery:message:held";

    fn subscribed_windows(count: usize) -> (WorkerConnections, mpsc::UnboundedReceiver<Delivery>) {
        let connections = observed_windows(count, false);
        let offers = connections
            .nodes()
            .get_mut("node")
            .unwrap()
            .connection
            .as_mut()
            .unwrap()
            .subscribe_direct()
            .unwrap();
        (connections, offers)
    }

    fn offer(pane: &str, window: &str, session: &str) -> Delivery {
        Delivery {
            delivery_id: HELD.into(),
            pane_id: pane.into(),
            window_id: Some(window.into()),
            expected_session_id: session.into(),
            action: DeliveryAction::DirectHandOff.into(),
            ..Default::default()
        }
    }

    fn send(connections: &WorkerConnections, placement: &str, offer: Delivery) {
        assert!(connections.send_direct("node", "generation", placement.into(), offer, None));
    }

    fn finish(connections: &WorkerConnections, window: &str, outcome: DirectOfferOutcome) {
        connections.finish_direct_offer(
            "node",
            "generation",
            HELD,
            window,
            (outcome, None, false, false),
        );
    }

    fn assert_withdraws(withdrawn: &Delivery, sent: &Delivery) {
        assert_eq!(withdrawn.action, DeliveryAction::WithdrawDirect);
        assert_eq!(withdrawn.delivery_id, sent.delivery_id);
        assert_eq!(withdrawn.window_id, sent.window_id);
        assert_eq!(withdrawn.expected_session_id, sent.expected_session_id);
        assert_eq!(
            withdrawn.direct_offer_reference,
            sent.direct_offer_reference
        );
    }

    /// Hold the Message until Codex loads the conversation in this window.
    fn hold(connections: &WorkerConnections, index: usize) -> bool {
        let held = azami_storage::messages::DirectMessage {
            delivery_id: HELD.into(),
            recipient: azami_formation::message::MessageEndpoint {
                team: RunId("run:team".into()),
                member: azami_formation::MemberId("leader".into()),
            },
            pane_id: format!("pane-{index}"),
            window_id: Some(format!("window-{index}")),
            placement_event_id: format!("seat-{index}"),
            message_id: "message:held".into(),
            source_team: String::new(),
            source_member: String::new(),
            announcement: false,
            body: String::new(),
            report: None,
            notice: None,
            socket_start_notice: None,
            first_input_notice: false,
            require_loaded_codex: true,
            waiting_for_codex_load: true,
            message_needs_reconciliation: false,
            offered: false,
            agent_unavailable_ms: None,
            expires_ms: None,
        };
        connections.codex_ready_to_claim(
            ("node", "generation"),
            &held,
            (
                &held.pane_id,
                held.window_id.as_deref().unwrap(),
                &format!("session-{index}"),
            ),
            None,
        )
    }

    #[test]
    fn holding_a_moved_codex_message_withdraws_only_the_offer_its_worker_received() {
        let (connections, mut offers) = subscribed_windows(3);
        send(
            &connections,
            "seat-0",
            offer("pane-0", "window-0", "session-0"),
        );
        let sent = offers.try_recv().unwrap();
        finish(&connections, "window-0", DirectOfferOutcome::Failed);

        assert!(!hold(&connections, 1));
        assert_withdraws(&offers.try_recv().unwrap(), &sent);
        // The Worker never received an offer for the second seat.
        assert!(!hold(&connections, 2));
        assert!(offers.try_recv().is_err());

        connections.retry_loaded_codex("node", "generation", HELD, "window-2", "session-2");
        assert!(hold(&connections, 2));
        send(
            &connections,
            "seat-2",
            offer("pane-2", "window-2", "session-2"),
        );
        let moved = offers.try_recv().unwrap();
        assert_eq!(moved.action, DeliveryAction::DirectHandOff);
        assert_eq!(moved.window_id.as_deref(), Some("window-2"));
        assert!(offers.try_recv().is_err());
    }

    #[test]
    fn a_new_seat_in_the_same_window_withdraws_the_old_offer_first() {
        let (connections, mut offers) = subscribed_windows(1);
        send(
            &connections,
            "seat-0",
            offer("pane-0", "window-0", "session-0"),
        );
        let sent = offers.try_recv().unwrap();
        finish(&connections, "window-0", DirectOfferOutcome::Failed);

        send(
            &connections,
            "seat-1",
            offer("pane-0", "window-0", "session-1"),
        );
        assert_withdraws(&offers.try_recv().unwrap(), &sent);
        let moved = offers.try_recv().unwrap();
        assert_eq!(moved.action, DeliveryAction::DirectHandOff);
        assert_eq!(moved.expected_session_id, "session-1");
        assert!(offers.try_recv().is_err());
    }
}
