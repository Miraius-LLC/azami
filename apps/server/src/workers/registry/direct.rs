//! Direct delivery uses the existing subscription without the legacy reservation queue.
use super::*;
use azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY;

pub(super) struct DirectSubscription {
    sender: mpsc::UnboundedSender<Delivery>,
    // Each entry identifies an offer the current connection actually received.
    offered: HashMap<String, DirectOffer>,
    dispatch: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Default)]
struct DirectOffer {
    pane: String,
    window_id: Option<String>,
    handed_off: Option<bool>,
    retry_ready: bool,
    superseded_windows: HashSet<String>,
}

#[derive(Eq, PartialEq)]
pub(in crate::workers) struct DirectWindow {
    pub(in crate::workers) window_id: Option<String>,
    pub(in crate::workers) session: Option<String>,
    foreground_launch: Option<String>,
}

impl Connection {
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
        });
        Some(receiver)
    }
}

impl WorkerConnections {
    pub(crate) fn send_seating_notice(&self, node_id: &str, offer: Delivery) {
        let nodes = self.nodes();
        let Some(node) = nodes.get(node_id) else {
            return;
        };
        let Some(connection) = node.connection.as_ref().filter(|connection| {
            connection.is_live(Instant::now())
                && connection
                    .capabilities
                    .iter()
                    .any(|cap| cap == azami_protocol::WORKER_SEATING_NOTICE_CAPABILITY)
        }) else {
            return;
        };
        let Some(direct) = &connection.direct else {
            return;
        };
        if matches!(node.projection.pane(&offer.pane_id), PaneView::Current(pane)
            if pane.observation.window_id == offer.window_id && pane.observation.session.is_none())
        {
            // The original seating commit is the single opportunity to send
            // this notice. It is never added to the direct delivery retry set.
            let _ = direct.sender.send(offer);
        }
    }

    pub(in crate::workers) fn uses_legacy_message_notice(&self, node: &str) -> bool {
        self.nodes()
            .get(node)
            .and_then(|node| node.connection.as_ref())
            .is_some_and(|connection| {
                connection.is_live(Instant::now()) && !connection.supports_direct()
            })
    }

    pub(in crate::workers) fn direct_windows(
        &self,
        node_id: &str,
    ) -> Option<HashMap<String, DirectWindow>> {
        let nodes = self.nodes();
        let node = nodes.get(node_id)?;
        if !node
            .connection
            .as_ref()
            .is_some_and(Connection::supports_direct)
            || !node.projection.is_current()
        {
            return None;
        }
        Some(
            node.projection
                .panes()
                .map(|pane| {
                    let observation = &pane.observation;
                    let session = observation
                        .session
                        .as_ref()
                        .filter(|session| !session.continuity_only);
                    (
                        observation.pane_id.clone(),
                        DirectWindow {
                            window_id: observation.window_id.clone(),
                            session: session.map(|session| session.session_id.clone()),
                            foreground_launch: session
                                .and_then(|session| session.foreground_launch.clone()),
                        },
                    )
                })
                .collect(),
        )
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

    pub(in crate::workers) fn retry_direct_window(&self, node: &str, generation: &str, pane: &str) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(direct) = &mut connection.direct
        {
            for offer in direct.offered.values_mut() {
                if offer.handed_off == Some(false) && offer.pane == pane {
                    offer.retry_ready = true;
                }
            }
        }
    }

    pub(in crate::workers) fn send_direct(&self, node_id: &str, generation: &str, offer: Delivery) {
        let mut nodes = self.nodes();
        if let Ok(connection) = current(&mut nodes, node_id, generation)
            && let Some(direct) = &mut connection.direct
            && direct.offered.get(&offer.delivery_id).is_none_or(|prior| {
                (prior.retry_ready
                    || prior.pane != offer.pane_id
                    || prior.window_id != offer.window_id)
                    && prior.handed_off != Some(true)
            })
        {
            let delivery_id = offer.delivery_id.clone();
            let pane = offer.pane_id.clone();
            let window_id = offer.window_id.clone();
            if direct.sender.send(offer).is_ok() {
                let current = direct.offered.entry(delivery_id).or_default();
                if current.window_id != window_id
                    && let Some(previous) = current.window_id.take()
                {
                    current.superseded_windows.insert(previous);
                }
                current.pane = pane;
                current.window_id = window_id;
                current.handed_off = None;
                current.retry_ready = false;
            }
        }
    }

    /// True for the live offer, false for a window previously offered on this connection.
    pub(in crate::workers) fn is_current_direct_offer(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        window: &str,
    ) -> Result<bool, ConnectError> {
        let mut nodes = self.nodes();
        let offer = current(&mut nodes, node, generation)?
            .direct
            .as_ref()
            .and_then(|direct| direct.offered.get(delivery))
            .ok_or_else(|| {
                ConnectError::failed_precondition("direct_delivery_offer_unavailable")
            })?;
        if offer.window_id.as_deref() == Some(window) {
            return Ok(true);
        }
        if offer.superseded_windows.contains(window) {
            return Ok(false);
        }
        Err(ConnectError::failed_precondition(
            "direct_delivery_offer_unavailable",
        ))
    }

    pub(in crate::workers) fn finish_direct_offer(
        &self,
        node: &str,
        generation: &str,
        delivery: &str,
        window: &str,
        failed: bool,
    ) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(direct) = &mut connection.direct
            && let Some(offer) = direct.offered.get_mut(delivery)
            && offer.window_id.as_deref() == Some(window)
            && offer.handed_off != Some(true)
        {
            offer.handed_off = Some(!failed);
        }
    }

    pub(in crate::workers) fn forget_completed_direct(
        &self,
        node: &str,
        generation: &str,
        pane: Option<&str>,
        waiting: &HashSet<&str>,
    ) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(direct) = &mut connection.direct
        {
            direct.offered.retain(|id, offer| {
                offer.handed_off != Some(true)
                    || !offer.superseded_windows.is_empty()
                    || pane.is_some_and(|pane| pane != offer.pane)
                    || waiting.contains(id.as_str())
            });
        }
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
