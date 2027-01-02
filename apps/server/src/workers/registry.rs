//! Worker generations, observation projections, and Delivery subscriptions.

mod cancellation;
mod direct;

pub(super) use direct::{DirectOfferExpiry, DirectWindow};
mod messages;
mod recovery;
use recovery::{DeferredRecovery, RecoveryCheck};

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use azami_application::{DeliveryCommand, DeliveryReceiptError, RunLifecycle};
use azami_formation::{
    DeliveryDeferralReason, DeliveryId, PlainClaudeSession, Run, RunId, SeatBinding,
};
use azami_protocol::owned_session::ExternalSession;
use azami_protocol::{
    WORKER_DELIVERY_RECEIPTS_CAPABILITY, WORKER_DELIVERY_REOFFER_CAPABILITY,
    WORKER_OBSERVATIONS_CAPABILITY, WORKER_OWNED_OBSERVATIONS_CAPABILITY,
    azami::v1::{
        Delivery, ObservationContinuityReason, ObservationFreshness, ObservedPane, ObservedSession,
        ObservedTargetKind, OwnedLaunchProvider, PickerPaneObservation, ReportObservationsRequest,
        ReportObservationsResponse, SeatingIssue, SeatingIssueReason, SeatingRecoveryAction,
        WorkerResources, report_observations_request, report_observations_response,
    },
};
use azami_storage::{
    DeliveryReoffer, DeliveryReofferReservation, LedgerError, SeatingCommitCheck, Storage,
};
use connectrpc::{ConnectError, ErrorDetail, ServiceStream};
use tokio::{
    sync::{broadcast, mpsc, watch},
    time::{Instant, sleep, sleep_until},
};

use crate::observations::{
    BindingRevision, ObservationProjection, ObservationReport, OwnedLaunch, OwnedProvider,
    PaneObservation, PaneView, ReportOutcome, SessionObservation, WindowLossSeatRead,
};

use super::{delivery_receipt_error, now_ms, receiver_queue::Input};

// Buffer one eight-seat Task burst while the subscription catches up.
const SUBSCRIPTION_OFFER_CAPACITY: usize = 8;

/// Keeps the active generation and its observation view together for each Node.
pub struct WorkerConnections {
    pub(crate) create_observations: Arc<tokio::sync::RwLock<()>>,
    nodes: Mutex<HashMap<String, Node>>,
    authorization: Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    direct_claims: Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    #[cfg(test)]
    seating_pause: Mutex<Option<SeatingPause>>,
    report_wakes: Mutex<HashMap<String, broadcast::Sender<String>>>,
    pub(super) report_wait_slots: tokio::sync::Semaphore,
    input_admissions: Mutex<HashMap<DeliveryId, Instant>>,
    recovery_checks: Mutex<HashMap<String, RecoveryCheck>>,
    #[cfg(test)]
    pub(super) task_recovery_reservation_pause:
        Mutex<Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>>,
    #[cfg(test)]
    pub(super) recovery_commit_pause:
        Mutex<Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>>,
    recovery_schedule: Mutex<HashMap<DeliveryId, i64>>,
    recovery_unavailable: Mutex<HashSet<DeliveryId>>,
    owned_delivery_events_active: AtomicBool,
    pub(super) lease_timeout: Duration,
    direct_lease_startup: Instant,
    #[cfg(test)]
    pub(super) recovery_clock: Mutex<Option<Instant>>,
    #[cfg(test)]
    pub(super) recovery_waiting_for_admission: tokio::sync::Notify,
    #[cfg(test)]
    pub(super) recovery_due_scan_finished: tokio::sync::Notify,
    #[cfg(test)]
    pub(super) deferred_page_reads: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub(super) recovery_scan_idle: tokio::sync::Notify,
    #[cfg(test)]
    pub(super) recovery_selection_pause:
        Mutex<Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>>,
    #[cfg(test)]
    pub(super) recovery_initial_scan_pause:
        Mutex<Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>>,
    #[cfg(test)]
    pub(super) deferred_page_pause:
        Mutex<Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>>,
    #[cfg(test)]
    pub(super) cancellation_reservation_pause:
        Mutex<Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>>,
}

enum InputBinding<'a> {
    TaskOffer { window: Option<&'a str> },
    TaskEvidence,
    NativeEvidence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SeatingBindingRejection {
    IdentityPending,
    NoUsableSeat,
    ObservationStale,
    SelectionChanged,
}

impl SeatingBindingRejection {
    pub(crate) fn into_rpc_error(self) -> ConnectError {
        let error = ConnectError::failed_precondition("target_session_ineligible");
        match self {
            Self::IdentityPending => error.with_detail(ErrorDetail::from_message(
                "azami.v1.SeatingIssue",
                &identity_pending_issue(),
            )),
            Self::NoUsableSeat => ConnectError::failed_precondition("target_seat_unavailable"),
            Self::ObservationStale => ConnectError::failed_precondition("target_observation_stale"),
            Self::SelectionChanged => ConnectError::failed_precondition("target_selection_changed"),
        }
    }
}

fn identity_pending_issue() -> SeatingIssue {
    SeatingIssue {
        reason: SeatingIssueReason::IdentityPending.into(),
        recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
        ..Default::default()
    }
}

pub(crate) struct TaskOfferReservation {
    pub(crate) generation: String,
    destination: SeatBinding,
    revision: BindingRevision,
    // Retire an interrupted publication before returning its queue permit.
    publication: Option<TaskPublication>,
    permit: mpsc::OwnedPermit<Delivery>,
}

/// Keeps the delivery in the subscription's ordering state until it is queued
/// or the reservation is dropped. It does not own a Ledger lock.
struct TaskPublication {
    connections: std::sync::Weak<WorkerConnections>,
    node: String,
    generation: String,
    delivery: Option<DeliveryId>,
    binding: Arc<SeatBinding>,
    fence_commit: Option<Arc<AtomicBool>>,
}

// A canceled attempt may still be unwinding after a new attempt claimed the slot.
impl Drop for TaskPublication {
    fn drop(&mut self) {
        let Some((delivery, connections)) = self.delivery.as_ref().zip(self.connections.upgrade())
        else {
            return;
        };
        if self
            .fence_commit
            .as_ref()
            .is_some_and(|fence| fence.load(Ordering::Acquire))
        {
            // A committed fence can only be recovered by another generation.
            connections.request_disconnect(&self.node, &self.generation);
            return;
        }
        if let Ok(connection) = current(&mut connections.nodes(), &self.node, &self.generation)
            && connection
                .queued_task_windows
                .get(delivery)
                .is_some_and(|binding| Arc::ptr_eq(binding, &self.binding))
        {
            connection.queued_task_windows.remove(delivery);
            connection.resume_observation_order(Some(&self.binding));
            connection.observations_changed.send_replace(());
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TaskOfferDispatch {
    Queued,
    Deferred(DeliveryDeferralReason),
    WorkerConnectionEnded,
    DeferralUnconfirmed(DeliveryDeferralReason),
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SeatingCommitPoint {
    BeforeCheck,
    AfterCheck,
}

#[cfg(test)]
struct SeatingPause {
    point: SeatingCommitPoint,
    reached: tokio::sync::oneshot::Sender<()>,
    resume: tokio::sync::oneshot::Receiver<()>,
}

struct Node {
    projection: ObservationProjection,
    connection: Option<Connection>,
    last_lease_deadline: Option<Instant>,
}

impl Node {
    fn disconnect(&mut self, generation: &str) {
        if let Some(connection) = self.connection.take() {
            self.last_lease_deadline = Some(*connection.deadline.borrow());
            self.projection.expire(generation);
        }
    }

    fn has_live_connection(&self, now: Instant) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|connection| connection.is_live(now))
    }
}

struct RetirementPause {
    transition: String,
    expires: Instant,
    sealed: bool,
}

impl RetirementPause {
    fn active(&self, now: Instant) -> bool {
        self.sealed || now < self.expires
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum WorkerCapacity {
    #[default]
    Idle,
    Waiting,
    Released,
    CheckingIdle,
    CheckingReleased,
}

struct Connection {
    disconnect_pending: bool,
    generation: String,
    credential: Option<(String, [u8; 32])>,
    deadline: watch::Sender<Instant>,
    observations_changed: watch::Sender<()>,
    capacity_reoffer: Option<(DeliveryId, SeatBinding)>,
    queued_task_windows: HashMap<DeliveryId, Arc<SeatBinding>>,
    queued_task_scan_after: Option<i64>,
    observation_task_waits: HashMap<SeatBinding, BTreeSet<i64>>,
    /// Tasks whose window already reads as ready. Only a turn that starts and
    /// ends, or the scheduled retry, gives them another attempt.
    turn_start_waits: HashMap<SeatBinding, BTreeSet<i64>>,
    turn_end_waits: HashMap<SeatBinding, BTreeSet<i64>>,
    finished_turn_positions: BTreeSet<i64>,
    observation_scan_positions: BTreeSet<i64>,
    observation_order_waits: HashMap<SeatBinding, BTreeSet<i64>>,
    observation_order_revision: u64,
    ordered_capacity_waiting: bool,
    cancellation_scan_requested: bool,
    worker_capacity: WorkerCapacity,
    resources: WorkerResources,
    capabilities: Vec<String>,
    deliveries: Option<mpsc::Sender<Delivery>>,
    direct: Option<direct::DirectSubscription>,
    retirement: Option<RetirementPause>,
}

impl Connection {
    fn resume_observation_order(&mut self, window: Option<&SeatBinding>) {
        self.observation_order_revision = self.observation_order_revision.wrapping_add(1);
        let ready = &mut self.observation_scan_positions;
        let before = ready.len();
        self.observation_order_waits.retain(|binding, positions| {
            if window.is_none_or(|window| binding.same_delivery_window(window)) {
                ready.append(positions);
                false
            } else {
                true
            }
        });
        if ready.len() != before {
            self.observations_changed.send_replace(());
        }
    }

    fn advance_turn_waits(&mut self, projection: &ObservationProjection) {
        let mut ends = std::mem::take(&mut self.turn_end_waits);
        ends.retain(|destination, positions| {
            if self.matching_task_observation(projection, destination) {
                self.finished_turn_positions.extend(positions.iter());
                self.observation_scan_positions.append(positions);
                false
            } else {
                true
            }
        });
        let mut starts = std::mem::take(&mut self.turn_start_waits);
        starts.retain(|destination, positions| {
            let ready = self.matching_task_observation(projection, destination);
            if !ready {
                ends.entry(destination.clone())
                    .or_default()
                    .append(positions);
            }
            ready
        });
        self.turn_start_waits = starts;
        self.turn_end_waits = ends;
    }

    fn finish_capacity_check(&mut self, observation_unavailable: bool) {
        self.worker_capacity = match self.worker_capacity {
            WorkerCapacity::CheckingIdle if observation_unavailable => WorkerCapacity::Idle,
            WorkerCapacity::CheckingReleased if observation_unavailable => WorkerCapacity::Released,
            WorkerCapacity::CheckingIdle | WorkerCapacity::CheckingReleased => {
                WorkerCapacity::Waiting
            }
            _ => return,
        };
    }

    fn scan_queued_tasks_after(&mut self, after: i64) {
        self.queued_task_scan_after = Some(
            self.queued_task_scan_after
                .map_or(after, |pending| pending.min(after)),
        );
    }

    fn matching_task_observation(
        &self,
        projection: &ObservationProjection,
        destination: &SeatBinding,
    ) -> bool {
        projection.is_current()
            && (!ExternalSession::classify(&destination.session_id).is_native()
                || !projection.input_observation_pending(&destination.pane_id))
            && destination.window_id.as_deref().is_none_or(|window| {
                unique_seating_window(projection, &destination.pane_id).as_deref() == Some(window)
            })
            && self.task_offer_binding(projection, destination).is_ok()
    }

    fn supports_owned_task_delivery(&self) -> bool {
        self.supports_native_input()
            && self
                .capabilities
                .iter()
                .any(|cap| cap == azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY)
    }

    fn task_offer_binding<'a>(
        &self,
        projection: &'a ObservationProjection,
        destination: &SeatBinding,
    ) -> Result<&'a BindingRevision, DeliveryDeferralReason> {
        let revision = self.task_binding(projection, destination)?;
        if matches!(projection.pane(&destination.pane_id), PaneView::Current(pane)
            if pane.observation.shared_receiver_busy())
        {
            return Err(DeliveryDeferralReason::ObservationUnavailable);
        }
        Ok(revision)
    }

    fn task_binding<'a>(
        &self,
        projection: &'a ObservationProjection,
        destination: &SeatBinding,
    ) -> Result<&'a BindingRevision, DeliveryDeferralReason> {
        let session = ExternalSession::classify(&destination.session_id);
        if session.is_owned_codex() {
            let PaneView::Current(pane) = projection.pane(&destination.pane_id) else {
                return Err(DeliveryDeferralReason::ObservationUnavailable);
            };
            let launch = pane
                .observation
                .owned_codex()
                .filter(|launch| launch.session() == destination.session_id)
                .ok_or(DeliveryDeferralReason::BindingChanged)?;
            if !self.supports_owned_task_delivery() || !launch.task_delivery_supported {
                return Err(DeliveryDeferralReason::WorkerUnavailable);
            }
            return Ok(&pane.revision);
        }
        if !session.is_native() {
            return Err(DeliveryDeferralReason::BindingChanged);
        }
        projection
            .current_input_binding_revision(
                &destination.node_id,
                &destination.pane_id,
                &destination.session_id,
            )
            .ok_or(DeliveryDeferralReason::BindingChanged)
    }

    fn generation_only(&self) -> bool {
        self.capabilities
            .iter()
            .any(|capability| capability == azami_protocol::WORKER_GENERATION_ONLY_CAPABILITY)
    }

    fn supports_native_input(&self) -> bool {
        azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
            .iter()
            .all(|capability| {
                self.capabilities
                    .iter()
                    .any(|offered| offered == capability)
            })
    }

    fn supports_delivery_recovery(&self) -> bool {
        self.supports_native_input()
            && self
                .capabilities
                .iter()
                .any(|offered| offered == WORKER_OBSERVATIONS_CAPABILITY)
    }

    fn is_live(&self, now: Instant) -> bool {
        !self.disconnect_pending && *self.deadline.borrow() > now
    }
}

fn require_retirement_capability(connection: &Connection) -> Result<(), ConnectError> {
    if [
        azami_protocol::WORKER_RETIREMENT_CAPABILITY,
        WORKER_DELIVERY_REOFFER_CAPABILITY,
    ]
    .iter()
    .all(|capability| {
        connection
            .capabilities
            .iter()
            .any(|offered| offered == capability)
    }) {
        Ok(())
    } else {
        Err(ConnectError::failed_precondition(
            "worker_retirement_unsupported",
        ))
    }
}

// Direct-delivery peers from the everyday line still use HandOff for
// native input. Their Bind and Begin must still pass the Ledger fence.
fn handoff_action(
    capabilities: &[String],
    owned: bool,
) -> azami_protocol::azami::v1::DeliveryAction {
    use azami_protocol::azami::v1::DeliveryAction;
    if !owned
        && capabilities
            .iter()
            .any(|cap| cap == azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY)
    {
        DeliveryAction::HandOff
    } else {
        DeliveryAction::FencedHandOff
    }
}

fn owned_offer_revision(binding: &SeatBinding, revision: &BindingRevision) -> Option<String> {
    use sha2::{Digest as _, Sha256};

    if !ExternalSession::classify(&binding.session_id).is_owned_codex() {
        return None;
    }
    let mut digest = Sha256::new();
    for part in [&binding.node_id, &binding.pane_id, &binding.session_id] {
        digest.update(part.len().to_be_bytes());
        digest.update(part.as_bytes());
    }
    digest.update(revision.opaque_token());
    Some(hex::encode(digest.finalize()))
}

fn current_window_ids(projection: &ObservationProjection) -> Option<HashSet<String>> {
    (projection.is_current()
        && !projection
            .panes()
            .any(|pane| pane.observation.may_hide_window()))
    .then(|| {
        projection
            .panes()
            .filter_map(|pane| pane.observation.window_id.clone())
            .collect()
    })
}

fn unique_seating_window(projection: &ObservationProjection, pane_id: &str) -> Option<String> {
    let PaneView::Current(pane) = projection.pane(pane_id) else {
        return None;
    };
    let window = pane.observation.window_id.as_ref()?;
    (projection
        .panes()
        .filter(|pane| pane.observation.window_id.as_ref() == Some(window))
        .take(2)
        .count()
        == 1)
        .then(|| window.clone())
}

fn claude_conversation(binding: &str) -> Option<std::borrow::Cow<'_, str>> {
    if let Some(native) = PlainClaudeSession::parse(binding) {
        return Some(native.conversation.into());
    }
    let [_, agent, conversation] = serde_json::from_str::<[String; 3]>(binding).ok()?;
    (agent == PlainClaudeSession::ADAPTER_AGENT).then(|| conversation.into())
}

/// Whether the bindings themselves show that a seat's launch continues.
///
/// Adapter bindings name only the agent. A coordinator keeps following that,
/// while a Member needs the Worker to name the conversation it replaced.
pub(super) fn same_window_continuation(old: &str, new: &str, coordinator: bool) -> bool {
    if let Some((old, new)) = PlainClaudeSession::parse(old).zip(PlainClaudeSession::parse(new)) {
        return new.continues(old);
    }
    if !coordinator {
        return false;
    }

    let agent = |session: &str| {
        serde_json::from_str::<[String; 3]>(session)
            .ok()
            .map(|[_, agent, _]| agent)
    };
    let old = agent(old);
    old.as_ref().is_some_and(|agent| !agent.is_empty()) && old == agent(new)
}

impl WorkerConnections {
    pub(crate) fn new(lease_timeout: Duration) -> Self {
        Self {
            create_observations: Arc::default(),
            authorization: Mutex::default(),
            direct_claims: Mutex::default(),
            #[cfg(test)]
            seating_pause: Mutex::default(),
            nodes: Mutex::default(),
            report_wakes: Mutex::default(),
            report_wait_slots: tokio::sync::Semaphore::new(64),
            recovery_checks: Mutex::default(),
            #[cfg(test)]
            recovery_commit_pause: Mutex::default(),
            #[cfg(test)]
            task_recovery_reservation_pause: Mutex::default(),
            recovery_schedule: Mutex::default(),
            recovery_unavailable: Mutex::default(),
            owned_delivery_events_active: AtomicBool::new(false),
            input_admissions: Mutex::default(),
            lease_timeout,
            direct_lease_startup: Instant::now() + lease_timeout,
            #[cfg(test)]
            recovery_clock: Mutex::default(),
            #[cfg(test)]
            recovery_waiting_for_admission: tokio::sync::Notify::new(),
            #[cfg(test)]
            recovery_due_scan_finished: tokio::sync::Notify::new(),
            #[cfg(test)]
            deferred_page_reads: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            recovery_scan_idle: tokio::sync::Notify::new(),
            #[cfg(test)]
            recovery_selection_pause: Mutex::default(),
            #[cfg(test)]
            recovery_initial_scan_pause: Mutex::default(),
            #[cfg(test)]
            deferred_page_pause: Mutex::default(),
            #[cfg(test)]
            cancellation_reservation_pause: Mutex::default(),
        }
    }

    pub(super) fn subscribe_reports(&self, team: &str) -> broadcast::Receiver<String> {
        let mut wakes = self.report_wakes.lock().unwrap();
        wakes.retain(|_, sender| sender.receiver_count() != 0);
        wakes
            .entry(team.to_owned())
            .or_insert_with(|| broadcast::channel(16).0)
            .subscribe()
    }

    pub(crate) fn report_committed(&self, team: &str, task: &str) {
        if let Some(sender) = self.report_wakes.lock().unwrap().get(team) {
            let _ = sender.send(task.to_owned());
        }
    }

    fn recovery_now(&self) -> Instant {
        #[cfg(test)]
        if let Some(now) = *self.recovery_clock.lock().unwrap() {
            return now;
        }
        Instant::now()
    }

    #[cfg(test)]
    pub(super) async fn wait_for_scheduled_recovery(
        &self,
        stream: &mut ServiceStream<Delivery>,
        delivery: &str,
        budget: Duration,
    ) {
        use futures_util::StreamExt as _;

        tokio::time::timeout(budget, async {
            loop {
                tokio::select! {
                    biased;
                    () = self.recovery_scan_idle.notified() => {
                        if self.recovery_next_retry(delivery).is_some() {
                            return;
                        }
                    }
                    offer = stream.next() => panic!("offer before {delivery} was due: {offer:?}"),
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{delivery}: scheduled recovery did not finish its scan"));
    }

    #[cfg(test)]
    pub(crate) fn connect(
        &self,
        node_id: &str,
        generation: &str,
        resources: WorkerResources,
        capabilities: Vec<String>,
    ) {
        self.connect_generation(node_id, generation, None, resources, capabilities);
    }

    pub(super) fn validate_worker_capabilities(
        capabilities: &[String],
    ) -> Result<(), ConnectError> {
        let has = |capability: &str| capabilities.iter().any(|value| value == capability);
        let generation_only = has(azami_protocol::WORKER_GENERATION_ONLY_CAPABILITY);
        if generation_only
            && capabilities.iter().any(|value| {
                value != azami_protocol::WORKER_GENERATION_ONLY_CAPABILITY
                    && value != azami_protocol::WORKER_CONNECTION_CAPABILITY
            })
        {
            return Err(ConnectError::invalid_argument(
                "worker_generation_only_conflict",
            ));
        }
        Ok(())
    }

    pub(super) fn connect_generation(
        &self,
        node_id: &str,
        generation: &str,
        credential: Option<(String, [u8; 32])>,
        resources: WorkerResources,
        capabilities: Vec<String>,
    ) {
        let mut nodes = self.nodes();
        let node = nodes.entry(node_id.to_owned()).or_insert_with(|| Node {
            projection: ObservationProjection::new(node_id, generation),
            connection: None,
            last_lease_deadline: None,
        });
        node.projection.reconnect(generation);
        node.connection = Some(Connection {
            disconnect_pending: false,
            generation: generation.to_owned(),
            credential,
            deadline: watch::Sender::new(Instant::now() + self.lease_timeout),
            observations_changed: watch::Sender::new(()),
            capacity_reoffer: None,
            queued_task_windows: HashMap::new(),
            queued_task_scan_after: None,
            observation_task_waits: HashMap::new(),
            turn_start_waits: HashMap::new(),
            turn_end_waits: HashMap::new(),
            finished_turn_positions: BTreeSet::new(),
            observation_scan_positions: BTreeSet::new(),
            observation_order_waits: HashMap::new(),
            observation_order_revision: 0,
            ordered_capacity_waiting: false,
            cancellation_scan_requested: false,
            worker_capacity: WorkerCapacity::default(),
            resources,
            capabilities,
            deliveries: None,
            direct: None,
            retirement: None,
        });
    }

    pub(crate) fn renew(&self, node_id: &str, generation: &str) -> Result<(), ConnectError> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node_id, generation)?;
        let now = Instant::now();
        if connection
            .retirement
            .as_ref()
            .is_some_and(|pause| !pause.active(now))
        {
            connection.retirement = None;
            connection.observations_changed.send_replace(());
        }
        connection.deadline.send_replace(now + self.lease_timeout);
        Ok(())
    }

    pub(super) fn require_retirement_capability(
        &self,
        node: &str,
        generation: &str,
    ) -> Result<(), ConnectError> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node, generation)?;
        require_retirement_capability(connection)
    }

    pub(super) fn update_retirement(
        &self,
        node: &str,
        generation: &str,
        transition: &str,
        action: azami_protocol::azami::v1::worker_retirement::Action,
    ) -> Result<(), ConnectError> {
        use azami_protocol::azami::v1::worker_retirement::Action;
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node, generation)?;
        require_retirement_capability(connection)?;
        let now = Instant::now();
        if connection
            .retirement
            .as_ref()
            .is_some_and(|pause| !pause.active(now))
        {
            connection.retirement = None;
        }
        match (action, &mut connection.retirement) {
            (Action::Pause, slot @ None) => {
                *slot = Some(RetirementPause {
                    transition: transition.to_owned(),
                    expires: now + Duration::from_secs(30),
                    sealed: false,
                });
            }
            (Action::Pause, Some(pause)) if pause.transition == transition && !pause.sealed => {}
            (Action::Release, slot @ Some(_))
                if slot
                    .as_ref()
                    .is_some_and(|pause| pause.transition == transition && !pause.sealed) =>
            {
                *slot = None;
            }
            (Action::Release, None) => {}
            (Action::Seal, Some(pause)) if pause.transition == transition => {
                pause.sealed = true;
            }
            _ => return Err(ConnectError::failed_precondition("worker_retirement_stale")),
        }
        connection.observations_changed.send_replace(());
        Ok(())
    }

    pub(super) fn check_retirement_pause(
        &self,
        node: &str,
        generation: &str,
        transition: &str,
    ) -> Result<(), LedgerError> {
        current(&mut self.nodes(), node, generation)
            .ok()
            .and_then(|connection| connection.retirement.as_ref())
            .filter(|pause| pause.transition == transition && pause.active(Instant::now()))
            .map(|_| ())
            .ok_or(LedgerError::WorkerDeliveryConnectionExpired)
    }

    pub(crate) fn subscribe(
        self: &Arc<Self>,
        node_id: &str,
        generation: &str,
    ) -> Result<ServiceStream<Delivery>, ConnectError> {
        let subscription = {
            let mut nodes = self.nodes();
            let connection = current(&mut nodes, node_id, generation)?;
            if connection.generation_only() {
                return Err(ConnectError::failed_precondition(
                    "worker_delivery_disabled",
                ));
            }
            if connection.deliveries.is_some() {
                return Err(ConnectError::already_exists("Worker is already subscribed"));
            }
            let (deliveries, receiver) = mpsc::channel(SUBSCRIPTION_OFFER_CAPACITY);
            connection.deliveries = Some(deliveries);
            let direct = connection.subscribe_direct();
            Subscription {
                owner: Arc::clone(self),
                node_id: node_id.to_owned(),
                generation: generation.to_owned(),
                deadline: connection.deadline.subscribe(),
                receiver,
                direct,
            }
        };
        Ok(Box::pin(futures_util::stream::unfold(
            subscription,
            |mut subscription| async move {
                let delivery = subscription.receive().await?;
                Some((Ok(delivery), subscription))
            },
        )))
    }

    pub(super) fn recover_deliveries(
        self: &Arc<Self>,
        storage: Arc<Storage>,
        lifecycle: Arc<RunLifecycle>,
        node: String,
        generation: String,
        credential: (String, [u8; 32]),
        admission_wait: Duration,
    ) -> ServiceStream<Delivery> {
        let Some(observations_changed) = self.recovery_observations(&node, &generation) else {
            return Box::pin(futures_util::stream::empty());
        };
        let recovery = DeliveryRecovery {
            connections: Arc::clone(self),
            storage,
            lifecycle,
            node,
            generation,
            credential,
            observations_changed,
            admission_wait,
            gate_retry: None,
            candidates: VecDeque::new(),
            scanned_through: 0,
            unreadable_teams: HashSet::new(),
            next_scan: Instant::now(),
            in_flight: None,
            publication: None,
            deferred: DeferredRecovery::default(),
            cancellation_cursor: 0,
            pending_cancellations: Vec::new(),
            next_cancellation_scan: Instant::now(),
            next_message_scan: Instant::now(),
        };
        Box::pin(futures_util::stream::try_unfold(
            recovery,
            |mut recovery| async move {
                let next = recovery.next_offer().await.inspect_err(|error| {
                    warn_recovery_failure(&recovery.node, error);
                })?;
                Ok(next.map(|item| (item, recovery)))
            },
        ))
    }

    #[cfg(test)]
    pub(super) fn step_deferred_recovery(
        self: &Arc<Self>,
        storage: Arc<Storage>,
        lifecycle: Arc<RunLifecycle>,
        generation: &str,
    ) -> impl AsyncFnMut() -> Result<Option<Delivery>, ConnectError> + use<> {
        let now = Instant::now();
        let mut recovery = DeliveryRecovery {
            connections: Arc::clone(self),
            storage,
            lifecycle,
            node: "node".into(),
            generation: generation.into(),
            credential: (String::new(), [0; 32]),
            observations_changed: self.recovery_observations("node", generation).unwrap(),
            admission_wait: Duration::from_secs(5),
            gate_retry: None,
            candidates: VecDeque::new(),
            scanned_through: 0,
            unreadable_teams: HashSet::new(),
            next_scan: now,
            in_flight: None,
            publication: None,
            deferred: DeferredRecovery::default(),
            cancellation_cursor: 0,
            pending_cancellations: Vec::new(),
            next_cancellation_scan: now,
            next_message_scan: now,
        };
        async move || recovery.next_deferred_offer().await
    }

    pub(crate) fn wake_delivery_recovery(&self, node: &str, generation: Option<&str>) {
        if let Some(connection) = self
            .nodes()
            .get(node)
            .and_then(|node| node.connection.as_ref())
            && generation.is_none_or(|generation| connection.generation == generation)
        {
            connection.observations_changed.send_replace(());
        }
    }

    pub(crate) fn wake_queued_task_recovery(&self, node: &str, first_sequence: Option<i64>) {
        if let Some(connection) = self
            .nodes()
            .get_mut(node)
            .and_then(|node| node.connection.as_mut())
        {
            connection.ordered_capacity_waiting = true;
            connection.scan_queued_tasks_after(
                first_sequence.map_or(0, |sequence| sequence.saturating_sub(1)),
            );
            connection.observations_changed.send_replace(());
        }
    }

    pub(crate) fn wake_observation_task_recovery(&self, destination: &SeatBinding, sequence: i64) {
        self.remember_observation_task_wait(destination, sequence, None);
    }

    pub(crate) fn wake_observation_order(&self, window: Option<&SeatBinding>) {
        let mut nodes = self.nodes();
        for (node_id, node) in nodes.iter_mut() {
            if window.is_none_or(|window| window.node_id == *node_id)
                && let Some(connection) = &mut node.connection
            {
                connection.resume_observation_order(window);
            }
        }
    }

    fn remember_observation_task_wait(
        &self,
        destination: &SeatBinding,
        sequence: i64,
        scan_generation: Option<&str>,
    ) {
        let mut nodes = self.nodes();
        let Some(node) = nodes.get_mut(&destination.node_id) else {
            return;
        };
        let Some(connection) = node.connection.as_mut().filter(|connection| {
            connection.is_live(Instant::now())
                && connection.supports_delivery_recovery()
                && scan_generation.is_none_or(|generation| connection.generation == generation)
        }) else {
            return;
        };
        let after = sequence.saturating_sub(1);
        let ready = connection.matching_task_observation(&node.projection, destination);
        let paused = connection
            .retirement
            .as_ref()
            .is_some_and(|pause| pause.active(Instant::now()));
        if !ready {
            connection
                .observation_task_waits
                .entry(destination.clone())
                .or_default()
                .insert(after);
        }
        // A Snapshot can arrive before the initial deferral is committed, or
        // between a failed scan and recording its hint. In both cases recheck.
        if scan_generation.is_none() || ready {
            connection.observation_scan_positions.insert(after);
            if !(scan_generation.is_some() && paused) {
                connection.observations_changed.send_replace(());
            }
        }
    }

    /// Wait for the destination's next turn to end after a ready window gave
    /// the Task no new reason to retry.
    fn remember_task_turn_wait(&self, destination: &SeatBinding, sequence: i64, generation: &str) {
        let mut nodes = self.nodes();
        let Some(node) = nodes.get_mut(&destination.node_id) else {
            return;
        };
        let Some(connection) = node
            .connection
            .as_mut()
            .filter(|connection| connection.generation == generation)
        else {
            return;
        };
        let waits = if connection.matching_task_observation(&node.projection, destination) {
            &mut connection.turn_start_waits
        } else {
            &mut connection.turn_end_waits
        };
        waits
            .entry(destination.clone())
            .or_default()
            .insert(sequence.saturating_sub(1));
    }

    #[cfg(test)]
    pub(super) fn observation_recovery_waits_at(
        &self,
        node: &str,
        generation: &str,
        sequence: i64,
    ) -> bool {
        current(&mut self.nodes(), node, generation).is_ok_and(|connection| {
            connection
                .observation_task_waits
                .values()
                .any(|positions| positions.contains(&sequence.saturating_sub(1)))
        })
    }

    fn release_capacity_offer(&self, node: &str, generation: &str, delivery: &DeliveryId) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && connection
                .capacity_reoffer
                .as_ref()
                .is_some_and(|(id, _)| id == delivery)
        {
            connection.capacity_reoffer = None;
            connection.finish_capacity_check(false);
        }
    }

    pub(super) fn remember_worker_capacity_waiter(
        &self,
        node: &str,
        generation: &str,
        first_sequence: Option<i64>,
    ) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation) {
            connection.ordered_capacity_waiting = true;
            connection.scan_queued_tasks_after(
                first_sequence.map_or(0, |sequence| sequence.saturating_sub(1)),
            );
        }
    }

    pub(super) fn delivery_capacity_progress(
        &self,
        node: &str,
        generation: &str,
        delivery: &DeliveryId,
        worker_queue_busy: bool,
    ) {
        let mut nodes = self.nodes();
        let Ok(connection) = current(&mut nodes, node, generation) else {
            return;
        };
        let recovered = connection
            .capacity_reoffer
            .as_ref()
            .is_some_and(|(id, _)| id == delivery);
        if recovered {
            connection.capacity_reoffer = None;
        }
        let checking = matches!(
            connection.worker_capacity,
            WorkerCapacity::CheckingIdle | WorkerCapacity::CheckingReleased
        );
        let released = !worker_queue_busy
            && (checking || connection.worker_capacity == WorkerCapacity::Waiting);
        if released {
            connection.worker_capacity = WorkerCapacity::Released;
        } else if worker_queue_busy
            && (checking || connection.worker_capacity == WorkerCapacity::Idle)
        {
            connection.worker_capacity = WorkerCapacity::Waiting;
        }
        if recovered || released || connection.ordered_capacity_waiting {
            connection.observations_changed.send_replace(());
        }
    }

    pub(super) fn recovery_observations(
        &self,
        node: &str,
        generation: &str,
    ) -> Option<watch::Receiver<()>> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node, generation).ok()?;
        if !connection.supports_delivery_recovery() {
            return None;
        }
        Some(connection.observations_changed.subscribe())
    }

    fn recovery_ready(&self, node: &str, generation: &str) -> Option<bool> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node, generation).ok()?;
        if !connection.supports_delivery_recovery() {
            return None;
        }
        if connection
            .retirement
            .as_ref()
            .is_some_and(|pause| pause.active(Instant::now()))
        {
            return Some(false);
        }
        Some(nodes.get(node)?.projection.is_current())
    }

    pub(super) fn confirm_input_binding(
        &self,
        destination: &SeatBinding,
        generation: &str,
    ) -> Result<(), LedgerError> {
        self.input_binding(
            destination,
            generation,
            InputBinding::TaskOffer { window: None },
        )
        .map(|_| ())
    }

    pub(super) fn verify_delivery_route(
        &self,
        binding: &SeatBinding,
        generation: &str,
    ) -> Result<azami_formation::DeliveryRoute, LedgerError> {
        let session = ExternalSession::classify(&binding.session_id);
        if session.is_native() {
            return Ok(azami_formation::DeliveryRoute::Native);
        }
        if session.is_owned_codex() {
            self.confirm_input_binding(binding, generation)?;
            return Ok(azami_formation::DeliveryRoute::Owned);
        }
        Err(LedgerError::DeliveryTransition(
            azami_formation::TransitionError::InvalidReceiptEvidence,
        ))
    }

    pub(super) fn confirm_owned_bind(
        &self,
        node_id: &str,
        generation: &str,
        session: &str,
        revision: &str,
    ) -> Result<(), LedgerError> {
        let nodes = self.nodes();
        let node = nodes
            .get(node_id)
            .filter(|node| node.has_live_connection(Instant::now()))
            .ok_or(LedgerError::WorkerDeliveryConnectionExpired)?;
        let connection = node
            .connection
            .as_ref()
            .filter(|connection| connection.generation == generation)
            .ok_or(LedgerError::WorkerDeliveryConnectionExpired)?;
        if node.projection.panes().any(|pane| {
            let binding = SeatBinding {
                window_id: None,
                node_id: node_id.into(),
                pane_id: pane.observation.pane_id.clone(),
                session_id: session.into(),
            };
            connection
                .task_offer_binding(&node.projection, &binding)
                .ok()
                .and_then(|candidate| owned_offer_revision(&binding, candidate))
                .is_some_and(|candidate| candidate == revision)
        }) {
            return Ok(());
        }
        Err(LedgerError::TargetSessionIneligible)
    }

    pub(super) fn confirm_owned_input_binding(
        &self,
        destination: &SeatBinding,
        generation: &str,
        bind_revision_digest: [u8; 32],
    ) -> Result<(), LedgerError> {
        use sha2::{Digest as _, Sha256};

        let revision = self.input_binding(destination, generation, InputBinding::TaskEvidence)?;
        let token = owned_offer_revision(destination, &revision)
            .ok_or(LedgerError::TargetSessionIneligible)?;
        let digest: [u8; 32] = Sha256::digest(token).into();
        if digest != bind_revision_digest {
            return Err(LedgerError::DeliveryTransition(
                azami_formation::TransitionError::InvalidDeliveryDestination,
            ));
        }
        Ok(())
    }

    fn recovery_binding(
        &self,
        destination: &SeatBinding,
        generation: &str,
    ) -> Option<BindingRevision> {
        self.input_binding(destination, generation, InputBinding::TaskEvidence)
            .ok()
    }

    #[cfg(test)]
    pub(crate) fn owned_task_offer_revision(
        &self,
        destination: &SeatBinding,
        generation: &str,
    ) -> Option<String> {
        let revision = self.recovery_binding(destination, generation)?;
        owned_offer_revision(destination, &revision)
    }

    fn native_recovery_binding(
        &self,
        destination: &SeatBinding,
        generation: &str,
    ) -> Option<BindingRevision> {
        self.input_binding(destination, generation, InputBinding::NativeEvidence)
            .ok()
    }

    fn input_binding(
        &self,
        destination: &SeatBinding,
        generation: &str,
        purpose: InputBinding<'_>,
    ) -> Result<BindingRevision, LedgerError> {
        let changed = || {
            LedgerError::DeliveryTransition(
                azami_formation::TransitionError::InvalidDeliveryDestination,
            )
        };
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, &destination.node_id, generation)
            .map_err(|_| LedgerError::WorkerDeliveryConnectionExpired)?;
        let paused = connection
            .retirement
            .as_ref()
            .is_some_and(|pause| pause.active(Instant::now()));
        let node = nodes.get(&destination.node_id).ok_or_else(changed)?;
        let projection = &node.projection;
        if let InputBinding::TaskOffer {
            window: Some(window),
        } = purpose
            && unique_seating_window(projection, &destination.pane_id).as_deref() != Some(window)
        {
            return Err(changed());
        }
        if !projection.is_current()
            || (ExternalSession::classify(&destination.session_id).is_native()
                && projection.input_observation_pending(&destination.pane_id))
        {
            return Err(LedgerError::DeliveryObservationUnavailable);
        }
        let revision = match purpose {
            InputBinding::TaskOffer { .. } => match node
                .connection
                .as_ref()
                .ok_or_else(changed)?
                .task_offer_binding(projection, destination)
            {
                Ok(revision) => Some(revision),
                Err(DeliveryDeferralReason::ObservationUnavailable) => {
                    return Err(LedgerError::DeliveryObservationUnavailable);
                }
                Err(_) => None,
            },
            InputBinding::TaskEvidence => node
                .connection
                .as_ref()
                .and_then(|connection| connection.task_binding(projection, destination).ok()),
            InputBinding::NativeEvidence
                if ExternalSession::classify(&destination.session_id).is_native() =>
            {
                projection.current_input_binding_revision(
                    &destination.node_id,
                    &destination.pane_id,
                    &destination.session_id,
                )
            }
            InputBinding::NativeEvidence => None,
        }
        .ok_or_else(changed)?;
        if paused {
            return Err(LedgerError::DeliveryWorkerMaintenance);
        }
        Ok(revision.clone())
    }

    #[cfg(test)]
    pub(crate) async fn pause_after_recovery_commit(&self) {
        let pause = self.recovery_commit_pause.lock().unwrap().take();
        if let Some((committed, resume)) = pause {
            committed.notify_one();
            resume.notified().await;
        }
    }

    #[cfg(test)]
    async fn pause_before_task_recovery_reservation(&self) {
        let pause = self.task_recovery_reservation_pause.lock().unwrap().take();
        if let Some((selected, resume)) = pause {
            selected.notify_one();
            resume.notified().await;
        }
    }

    // Exercise the underlying stream in tests without an Assignment.
    #[cfg(test)]
    pub(super) fn send_test_delivery(
        &self,
        node_id: &str,
        generation: &str,
        delivery: Delivery,
    ) -> bool {
        current(&mut self.nodes(), node_id, generation)
            .ok()
            .and_then(|connection| connection.deliveries.as_ref())
            .is_some_and(|stream| stream.try_send(delivery).is_ok())
    }

    pub(super) async fn refresh_owned_delivery_events(
        &self,
        storage: &Storage,
    ) -> Result<bool, LedgerError> {
        if self.owned_delivery_events_active.load(Ordering::Relaxed) {
            return Ok(true);
        }
        let active = storage.owned_delivery_events_active().await?;
        if active {
            // Activated Event versions never disappear within this Ledger.
            self.owned_delivery_events_active
                .store(true, Ordering::Relaxed);
        }
        Ok(active)
    }

    pub(crate) fn reserve_tracked_task_offer(
        self: &Arc<Self>,
        delivery: &DeliveryId,
        destination: &SeatBinding,
        previous: Option<&str>,
        fence_commit: Option<Arc<AtomicBool>>,
    ) -> Result<TaskOfferReservation, DeliveryDeferralReason> {
        let mut reservation = self.reserve_task_offer(destination, previous)?;
        let mut publication = self
            .track_task_publication(delivery, destination, &reservation.generation)
            .ok_or(DeliveryDeferralReason::WorkerUnavailable)?;
        publication.fence_commit = fence_commit;
        reservation.publication = Some(publication);
        Ok(reservation)
    }

    fn track_task_publication(
        self: &Arc<Self>,
        delivery: &DeliveryId,
        destination: &SeatBinding,
        generation: &str,
    ) -> Option<TaskPublication> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, &destination.node_id, generation).ok()?;
        let binding = Arc::new(destination.clone());
        connection
            .queued_task_windows
            .insert(delivery.clone(), Arc::clone(&binding));
        Some(TaskPublication {
            connections: Arc::downgrade(self),
            node: destination.node_id.clone(),
            generation: generation.to_owned(),
            delivery: Some(delivery.clone()),
            binding,
            fence_commit: None,
        })
    }

    pub(super) fn finish_task_publication(
        &self,
        node: &str,
        generation: &str,
        delivery: &DeliveryId,
    ) {
        if let Ok(connection) = current(&mut self.nodes(), node, generation)
            && let Some(binding) = connection.queued_task_windows.remove(delivery)
        {
            connection.resume_observation_order(Some(&binding));
            connection.observations_changed.send_replace(());
        }
    }

    pub(crate) fn task_order_probe(
        &self,
    ) -> impl Fn(&str, &DeliveryId, &SeatBinding, azami_formation::WindowTaskProbeKind) -> bool
    + Send
    + Sync
    + '_ {
        use azami_formation::WindowTaskProbeKind;
        |generation, delivery, destination, kind| {
            if let WindowTaskProbeKind::Cancellation { needs_reservation } = kind {
                return self.can_order_cancellation(
                    destination,
                    generation,
                    (!needs_reservation).then_some(delivery),
                );
            }
            self.task_precedes_in_window(
                generation,
                delivery,
                destination,
                matches!(kind, WindowTaskProbeKind::NeedsReservation),
            )
        }
    }

    pub(crate) async fn await_earlier_cancellations(
        &self,
        lifecycle: &RunLifecycle,
        run: &Run,
        delivery: &DeliveryId,
        reservation: &TaskOfferReservation,
    ) -> bool {
        let TaskOfferReservation {
            destination,
            generation,
            ..
        } = reservation;
        let pending = |run: &Run| {
            run.has_earlier_pending_cancellation(destination, Some(delivery), |notice, offered| {
                self.can_order_cancellation(
                    destination,
                    generation,
                    (offered == Some(generation.as_str())).then_some(notice),
                )
            })
        };
        if !pending(run) {
            return true;
        }
        let mut changed = {
            let mut nodes = self.nodes();
            let Ok(connection) = current(&mut nodes, &destination.node_id, generation) else {
                return false;
            };
            connection.cancellation_scan_requested = true;
            connection.observations_changed.send_replace(());
            connection.observations_changed.subscribe()
        };
        tokio::time::timeout(RECOVERY_SCAN_INTERVAL * 2, async {
            loop {
                changed.borrow_and_update();
                let Ok(Some(current)) = lifecycle.load_run(run.id()).await else {
                    return false;
                };
                if !pending(&current) {
                    return true;
                }
                if changed.changed().await.is_err() {
                    return false;
                }
            }
        })
        .await
        .unwrap_or(false)
    }

    fn can_order_cancellation(
        &self,
        destination: &SeatBinding,
        generation: &str,
        publishing: Option<&DeliveryId>,
    ) -> bool {
        if let Some(notice) = publishing {
            return self.task_precedes_in_window(generation, notice, destination, false);
        }
        self.capabilities(&destination.node_id, generation)
            .is_ok_and(|capabilities| {
                [
                    azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY,
                    azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
                ]
                .iter()
                .all(|required| capabilities.iter().any(|capability| capability == required))
            })
            && self
                .native_recovery_binding(destination, generation)
                .is_some()
    }

    fn task_precedes_in_window(
        &self,
        generation: &str,
        delivery: &DeliveryId,
        destination: &SeatBinding,
        needs_reservation: bool,
    ) -> bool {
        let mut nodes = self.nodes();
        let Ok(connection) = current(&mut nodes, &destination.node_id, generation) else {
            return false;
        };
        if !needs_reservation && !connection.queued_task_windows.contains_key(delivery) {
            return false;
        }
        !nodes[&destination.node_id]
            .projection
            .task_destination_changed(destination)
    }

    pub(crate) fn reserve_task_offer(
        &self,
        destination: &SeatBinding,
        previous_generation: Option<&str>,
    ) -> Result<TaskOfferReservation, DeliveryDeferralReason> {
        if destination.awaiting_session() {
            return Err(DeliveryDeferralReason::AwaitingFirstTurn);
        }
        let nodes = self.nodes();
        let now = Instant::now();
        let node = nodes
            .get(&destination.node_id)
            .filter(|node| node.has_live_connection(now))
            .ok_or(DeliveryDeferralReason::WorkerOffline)?;
        let connection = node
            .connection
            .as_ref()
            .filter(|connection| connection.supports_native_input())
            .ok_or(
                if ExternalSession::classify(&destination.session_id).is_owned_codex() {
                    DeliveryDeferralReason::WorkerUnavailable
                } else {
                    DeliveryDeferralReason::WorkerIncompatible
                },
            )?;
        if connection
            .retirement
            .as_ref()
            .is_some_and(|pause| pause.active(now))
        {
            return Err(DeliveryDeferralReason::WorkerMaintenance);
        }
        if previous_generation.is_some_and(|previous| previous == connection.generation) {
            return Err(DeliveryDeferralReason::WorkerUnavailable);
        }
        if previous_generation.is_some()
            && !connection
                .capabilities
                .iter()
                .any(|cap| cap == azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY)
        {
            return Err(DeliveryDeferralReason::WorkerIncompatible);
        }
        if !node.projection.is_current()
            || (ExternalSession::classify(&destination.session_id).is_native()
                && node
                    .projection
                    .input_observation_pending(&destination.pane_id))
        {
            return Err(DeliveryDeferralReason::ObservationUnavailable);
        }
        let revision = connection
            .task_offer_binding(&node.projection, destination)?
            .clone();
        if ExternalSession::classify(&destination.session_id).is_owned_codex()
            && !self.owned_delivery_events_active.load(Ordering::Relaxed)
        {
            return Err(DeliveryDeferralReason::WorkerUnavailable);
        }
        if connection
            .capacity_reoffer
            .as_ref()
            .is_some_and(|(_, waiting)| {
                waiting.same_delivery_window(destination)
                    && !node.projection.task_destination_changed(waiting)
            })
        {
            return Err(DeliveryDeferralReason::WorkerQueueFull);
        }
        let sender = connection
            .deliveries
            .as_ref()
            .ok_or(DeliveryDeferralReason::WorkerUnavailable)?;
        let permit = sender
            .clone()
            .try_reserve_owned()
            .map_err(|error| match error {
                tokio::sync::mpsc::error::TrySendError::Full(_) => {
                    DeliveryDeferralReason::WorkerQueueFull
                }
                tokio::sync::mpsc::error::TrySendError::Closed(_) => {
                    DeliveryDeferralReason::WorkerUnavailable
                }
            })?;
        Ok(TaskOfferReservation {
            generation: connection.generation.clone(),
            destination: destination.clone(),
            revision,
            permit,
            publication: None,
        })
    }

    pub(crate) async fn dispatch_task_offer(
        &self,
        lifecycle: &RunLifecycle,
        reservation: TaskOfferReservation,
        mut offer: Delivery,
        wake: impl FnOnce(azami_formation::message::MessageEndpoint),
    ) -> TaskOfferDispatch {
        let TaskOfferReservation {
            destination,
            generation,
            revision,
            permit,
            mut publication,
        } = reservation;
        let delivery = DeliveryId(offer.delivery_id.clone());
        let reason = {
            let mut nodes = self.nodes();
            let Some(node) = nodes.get_mut(&destination.node_id).filter(|node| {
                node.has_live_connection(Instant::now())
                    && node
                        .connection
                        .as_ref()
                        .is_some_and(|connection| connection.generation == generation)
            }) else {
                // The reserved generation disappeared. Leave the committed offer pending.
                return TaskOfferDispatch::WorkerConnectionEnded;
            };
            if !node.projection.is_current()
                || (ExternalSession::classify(&destination.session_id).is_native()
                    && node
                        .projection
                        .input_observation_pending(&destination.pane_id))
            {
                DeliveryDeferralReason::ObservationUnavailable
            } else {
                match node
                    .connection
                    .as_ref()
                    .expect("live Worker connection")
                    .task_offer_binding(&node.projection, &destination)
                {
                    Ok(current) if current == &revision => {
                        offer.owned_binding_revision =
                            owned_offer_revision(&destination, &revision);
                        let connection = node.connection.as_mut().expect("live Worker connection");
                        offer.action = handoff_action(
                            &connection.capabilities,
                            offer.owned_binding_revision.is_some(),
                        )
                        .into();
                        if permit.send(offer).is_closed() {
                            return TaskOfferDispatch::WorkerConnectionEnded;
                        }
                        connection
                            .queued_task_windows
                            .insert(delivery, Arc::new(destination));
                        if let Some(publication) = &mut publication {
                            publication.delivery = None;
                        }
                        return TaskOfferDispatch::Queued;
                    }
                    Ok(_) if ExternalSession::classify(&destination.session_id).is_native() => {
                        DeliveryDeferralReason::ObservationUnavailable
                    }
                    Ok(_) => DeliveryDeferralReason::BindingChanged,
                    Err(reason) => reason,
                }
            }
        };
        drop(permit);
        self.defer_task_offer(
            lifecycle,
            (&destination.node_id, &generation),
            &delivery,
            reason,
            publication.as_mut(),
            wake,
        )
        .await
    }

    pub(crate) async fn recover_task_after_publication_wait(
        &self,
        lifecycle: &RunLifecycle,
        reservation: TaskOfferReservation,
        delivery: &DeliveryId,
        first_sequence: Option<i64>,
    ) -> Option<TaskOfferDispatch> {
        let TaskOfferReservation {
            destination,
            generation,
            permit,
            mut publication,
            ..
        } = reservation;
        drop(permit);
        // The ordered publication slot is unavailable. Use the recovery path
        // that rechecks the window as soon as the queue can accept more work.
        match self
            .defer_task_offer(
                lifecycle,
                (&destination.node_id, &generation),
                delivery,
                DeliveryDeferralReason::WorkerQueueFull,
                publication.as_mut(),
                |_| {},
            )
            .await
        {
            TaskOfferDispatch::Deferred(_) => {
                drop(publication);
                self.wake_queued_task_recovery(&destination.node_id, first_sequence);
                // The caller has confirmed a recorded Task, but its offer has
                // not reached the Worker's queue yet.
                None
            }
            outcome => Some(outcome),
        }
    }

    async fn defer_task_offer(
        &self,
        lifecycle: &RunLifecycle,
        (node, generation): (&str, &str),
        delivery: &DeliveryId,
        reason: DeliveryDeferralReason,
        publication: Option<&mut TaskPublication>,
        wake: impl FnOnce(azami_formation::message::MessageEndpoint),
    ) -> TaskOfferDispatch {
        let occurred_at = match now_ms() {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(code = ?error.code, "Unable to time Task Delivery deferral");
                return TaskOfferDispatch::DeferralUnconfirmed(reason);
            }
        };
        match lifecycle
            .defer_delivery_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery,
                    // The deferred Event is keyed by Delivery, independently of this request ID.
                    command_id: "server-binding-check",
                    occurred_at,
                },
                generation,
                reason,
                (None, None, None),
                || self.confirm_delivery_generation(node, generation),
            )
            .await
        {
            Ok((_, recipient)) => {
                if let Some(publication) = publication {
                    publication.fence_commit = None;
                }
                if let Some(recipient) = recipient {
                    wake(recipient);
                }
                TaskOfferDispatch::Deferred(reason)
            }
            Err(DeliveryReceiptError::Ledger(LedgerError::WorkerDeliveryConnectionExpired)) => {
                TaskOfferDispatch::WorkerConnectionEnded
            }
            Err(error) => {
                let error = delivery_receipt_error(error);
                tracing::warn!(code = ?error.code, "Unable to confirm Task Delivery deferral");
                TaskOfferDispatch::DeferralUnconfirmed(reason)
            }
        }
    }

    /// Return the resource report for a current Worker generation.
    pub fn resources(
        &self,
        node_id: &str,
        generation: &str,
    ) -> Result<WorkerResources, ConnectError> {
        Ok(current(&mut self.nodes(), node_id, generation)?
            .resources
            .clone())
    }

    /// Return the capabilities advertised by this Worker generation.
    pub fn capabilities(
        &self,
        node_id: &str,
        generation: &str,
    ) -> Result<Vec<String>, ConnectError> {
        Ok(current(&mut self.nodes(), node_id, generation)?
            .capabilities
            .clone())
    }

    /// Check native recovery support while the caller holds the create observation guard.
    pub(crate) fn supports_native_recovery(&self, node_id: &str) -> bool {
        self.nodes()
            .get(node_id)
            .and_then(|node| node.connection.as_ref())
            .is_some_and(|connection| {
                connection.is_live(Instant::now()) && connection.supports_delivery_recovery()
            })
    }

    pub(super) fn check_last_caller_observation(
        &self,
        binding: &SeatBinding,
    ) -> Result<(), ConnectError> {
        self.nodes().get(&binding.node_id).map_or(Ok(()), |node| {
            match node.projection.pane(&binding.pane_id) {
                PaneView::Current(pane) | PaneView::Stale(pane) => super::caller_seating_proof(
                    &binding.session_id,
                    pane.observation.session_id(),
                    false,
                )
                .map(|_| ()),
                PaneView::Unavailable if node.projection.is_current() => Err(
                    ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE),
                ),
                PaneView::Unavailable => Ok(()),
            }
        })
    }

    pub(super) fn authorization_gate(&self, node_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut gates = self.authorization.lock().expect("Node authorization mutex");
        let gate = gates.entry(node_id.to_owned()).or_default();
        if let Some(gate) = gate.upgrade() {
            return gate;
        }
        let active = Arc::new(tokio::sync::Mutex::new(()));
        *gate = Arc::downgrade(&active);
        active
    }

    pub(crate) fn seating_commit<'a>(
        &'a self,
        targets: &[(SeatBinding, String)],
        source: Option<azami_storage::MemberWriteAdmission<'a>>,
    ) -> Option<SeatingCommitCheck<'a>> {
        if targets.is_empty() && source.is_none() {
            return None;
        }
        let targets = targets.to_vec();
        Some(Box::pin(async move {
            #[cfg(test)]
            self.wait_at_seating_point(SeatingCommitPoint::BeforeCheck)
                .await;

            // Keep every reviewed destination stable until the seating write commits.
            let nodes = targets
                .iter()
                .map(|(binding, _)| binding.node_id.as_str())
                .chain(
                    source
                        .as_ref()
                        .map(|admission| admission.query.binding.node_id.as_str()),
                )
                .collect::<std::collections::BTreeSet<_>>();
            let mut guards = Vec::with_capacity(nodes.len());
            for node in nodes {
                guards.push(self.authorization_gate(node).lock_owned().await);
            }
            self.check_seating_bindings(&targets)
                .map_err(|_| LedgerError::TargetSessionIneligible)?;
            if let Some(source) = source {
                (source.confirm_live)()?;
            }

            #[cfg(test)]
            self.wait_at_seating_point(SeatingCommitPoint::AfterCheck)
                .await;

            Ok(guards)
        }))
    }

    #[cfg(test)]
    pub(super) fn pause_seating_at(
        &self,
        point: SeatingCommitPoint,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        let (reached, wait_reached) = tokio::sync::oneshot::channel();
        let (resume, wait_resume) = tokio::sync::oneshot::channel();
        *self.seating_pause.lock().unwrap() = Some(SeatingPause {
            point,
            reached,
            resume: wait_resume,
        });
        (wait_reached, resume)
    }

    #[cfg(test)]
    async fn wait_at_seating_point(&self, point: SeatingCommitPoint) {
        let pause = {
            let mut pause = self.seating_pause.lock().unwrap();
            pause.take_if(|pause| pause.point == point)
        };
        if let Some(pause) = pause {
            let _ = pause.reached.send(());
            let _ = pause.resume.await;
        }
    }

    pub(crate) fn owned_revision(&self, binding: &SeatBinding) -> Option<(String, String)> {
        self.with_active_projection(&binding.node_id, |generation, projection| {
            let PaneView::Current(pane) = projection.pane(&binding.pane_id) else {
                return None;
            };
            let launch = pane.observation.owned_codex()?;
            (binding.session_id == launch.session())
                .then(|| (generation.to_owned(), pane.revision.opaque_token()))
        })
        .flatten()
    }

    pub(crate) fn is_native_target(&self, binding: &SeatBinding) -> bool {
        self.with_active_projection(&binding.node_id, |_, projection| {
            let PaneView::Current(pane) = projection.pane(&binding.pane_id) else {
                return false;
            };
            pane.observation.target_kind
                == azami_protocol::azami::v1::ObservedTargetKind::NativeTerminal
        })
        .unwrap_or(false)
    }

    pub(super) fn owned_window_rebind(
        &self,
        binding: &SeatBinding,
    ) -> Option<(String, String, String, String)> {
        self.with_active_projection(&binding.node_id, |generation, projection| {
            let PaneView::Current(pane) = projection.pane(&binding.pane_id) else {
                return None;
            };
            let launch = pane.observation.owned_codex()?;
            if launch.session() != binding.session_id {
                return None;
            }
            let ended = launch
                .provider
                .session_id(launch.ended_launch_id.as_deref()?);
            Some((
                generation.to_owned(),
                pane.revision.opaque_token(),
                unique_seating_window(projection, &binding.pane_id)?,
                ended,
            ))
        })
        .flatten()
    }

    pub(super) fn with_active_projection<T>(
        &self,
        node_id: &str,
        read: impl FnOnce(&str, &ObservationProjection) -> T,
    ) -> Option<T> {
        let nodes = self.nodes();
        let node = nodes.get(node_id)?;
        let connection = node.connection.as_ref()?;
        connection
            .is_live(Instant::now())
            .then(|| read(&connection.generation, &node.projection))
    }

    /// Whether the recorded conversation is visible and busy in a shared agent server.
    pub(crate) fn shared_agent_working(&self, destination: &SeatBinding) -> bool {
        self.with_active_projection(&destination.node_id, |_, projection| {
            matches!(projection.pane(&destination.pane_id), PaneView::Current(pane)
            if pane.observation.shared_receiver_busy()
                && pane.observation.session.as_ref().is_some_and(|session| {
                    session.session_id == destination.session_id
                }))
        })
        .unwrap_or_default()
    }

    pub(crate) fn member_observation(
        &self,
        binding: Option<&SeatBinding>,
        ended: bool,
    ) -> azami_protocol::azami::v1::MemberStatusObservation {
        use azami_protocol::azami::v1::MemberStatusObservation;
        let unavailable = |reason: &str| MemberStatusObservation {
            continuity: "unknown".into(),
            reason: Some(reason.into()),
            ..Default::default()
        };
        if ended {
            return unavailable("run_ended");
        }
        let Some(binding) = binding.filter(|binding| !binding.session_id.is_empty()) else {
            return unavailable("not_observed");
        };
        let nodes = self.nodes();
        let Some(node) = nodes.get(&binding.node_id) else {
            return unavailable("not_observed");
        };
        let pane = match node.projection.pane(&binding.pane_id) {
            PaneView::Current(pane) | PaneView::Stale(pane) => pane,
            PaneView::Unavailable => return unavailable("not_observed"),
        };
        let (activity, retained) = if let Some(launch) = pane.observation.owned_codex() {
            if launch.session() != binding.session_id {
                return unavailable("session_mismatch");
            }
            (None, false)
        } else {
            let Some(session) = pane.observation.session.as_ref() else {
                return unavailable("not_observed");
            };
            if session.session_id != binding.session_id {
                return unavailable("session_mismatch");
            }
            let activity = if session.continuity_only {
                None
            } else {
                session.activity.clone()
            };
            (activity, session.continuity_only)
        };
        let now = Instant::now();
        let received = pane
            .received_at
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|age| i64::try_from(age.as_millis()).ok());
        let age = now
            .checked_duration_since(pane.received_tick)
            .and_then(|age| u64::try_from(age.as_millis()).ok());
        MemberStatusObservation {
            available: true,
            continuity: if !retained
                && node.projection.is_current()
                && node.has_live_connection(now)
            {
                "current"
            } else {
                "stale"
            }
            .into(),
            activity,
            label: pane.observation.label.clone(),
            received_at_unix_ms: received.filter(|_| age.is_some()),
            age_ms: age.filter(|_| received.is_some()),
            ..Default::default()
        }
    }

    pub(crate) fn picker_observations(&self) -> Vec<PickerPaneObservation> {
        self.picker_panes_for(None)
    }

    pub(super) fn current_move_target(
        &self,
        node: &str,
        pane: &str,
    ) -> Result<(SeatBinding, String), ConnectError> {
        let ineligible =
            || ConnectError::failed_precondition(LedgerError::TargetSessionIneligible.code());
        self.with_active_projection(node, |_, projection| {
            let current = match projection.pane(pane) {
                PaneView::Current(current) => current,
                PaneView::Unavailable if !pane.is_empty() => {
                    let names = projection
                        .panes()
                        .map(|row| (row, row.observation.label.as_deref(), false));
                    azami_formation::unique_window(pane, names)
                        .ok_or_else(|| ConnectError::invalid_argument("invalid_window_selection"))?
                }
                _ => return Err(ineligible()),
            };
            let observation = &current.observation;
            let session = if let Some(owned) = observation.owned_codex() {
                owned.session()
            } else {
                observation
                    .session
                    .as_ref()
                    .ok_or_else(ineligible)?
                    .session_id
                    .clone()
            };
            let binding = SeatBinding {
                node_id: node.into(),
                pane_id: observation.pane_id.clone(),
                session_id: session,
                window_id: None,
            };
            let revision = projection
                .current_seating_binding_revision(&binding)
                .ok_or_else(ineligible)?;
            Ok((binding, revision.opaque_token()))
        })
        .ok_or_else(ineligible)?
    }

    pub(crate) fn picker_panes_for(&self, caller: Option<&str>) -> Vec<PickerPaneObservation> {
        let nodes = self.nodes();
        let now = Instant::now();
        let mut observations = Vec::new();
        for (node_id, node) in nodes.iter() {
            let current = node.projection.is_current() && node.has_live_connection(now);
            let freshness = if current {
                ObservationFreshness::Current
            } else {
                ObservationFreshness::Stale
            };
            let mut window_counts = HashMap::new();
            if current {
                for id in node
                    .projection
                    .panes()
                    .filter_map(|pane| pane.observation.window_id.as_deref())
                {
                    *window_counts.entry(id).or_insert(0) += 1;
                }
            }
            observations.extend(node.projection.panes().filter_map(|pane| {
                let observation = &pane.observation;
                if observation.owned_launch.is_some() {
                    let launch = observation.owned_codex().filter(|_| current)?;
                    return Some(PickerPaneObservation {
                        node_id: node_id.clone(),
                        pane: ObservedPane {
                            target_kind: observation.target_kind.into(),
                            pane_id: observation.pane_id.clone(),
                            label: observation.label.clone(),
                            session: ObservedSession {
                                session_id: launch.session(),
                                agent_runtime_id: Some(launch.runtime().into()),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }
                        .into(),
                        freshness: freshness.into(),
                        binding_revision: Some(pane.revision.opaque_token()),
                        ..Default::default()
                    });
                }
                let window_only = observation.window_seatable
                    && observation.session.is_none()
                    && observation
                        .window_id
                        .as_deref()
                        .is_some_and(|id| window_counts.get(id) == Some(&1));
                let eligible = observation.can_seat_or_deliver() || window_only;
                Some(PickerPaneObservation {
                    node_id: node_id.clone(),
                    pane: ObservedPane {
                        target_kind: observation.target_kind.into(),
                        pane_id: observation.pane_id.clone(),
                        window_id: observation.window_id.clone(),
                        alternate_target_id: (current && caller == Some(node_id.as_str()))
                            .then(|| observation.alternate_target_id.as_deref().cloned())
                            .flatten(),
                        label: observation.label.clone(),
                        session: observation
                            .session
                            .as_ref()
                            .map(|session| ObservedSession {
                                session_id: session.session_id.clone(),
                                agent_runtime_id: session.agent_runtime_id.clone(),
                                activity: session.activity.clone(),
                                ..Default::default()
                            })
                            .into(),
                        ..Default::default()
                    }
                    .into(),
                    freshness: freshness.into(),
                    binding_revision: (current && eligible).then(|| pane.revision.opaque_token()),
                    seating_issue: (current && !eligible)
                        .then(|| {
                            if observation.target_kind
                                == ObservedTargetKind::DisconnectedSharedTerminal
                            {
                                SeatingIssue {
                                    reason: SeatingIssueReason::SharedServerDisconnected.into(),
                                    ..Default::default()
                                }
                            } else {
                                identity_pending_issue()
                            }
                        })
                        .into(),
                    ..Default::default()
                })
            }));
        }
        observations.sort_unstable_by(|left, right| {
            (&left.node_id, &left.pane.pane_id).cmp(&(&right.node_id, &right.pane.pane_id))
        });
        observations
    }

    pub(crate) fn check_seating_bindings(
        &self,
        targets: &[(SeatBinding, String)],
    ) -> Result<(), SeatingBindingRejection> {
        self.validate_seating_bindings(targets, |_, _| {})
    }

    pub(crate) fn check_seating_windows(
        &self,
        targets: &[(SeatBinding, String)],
    ) -> Result<Vec<Option<azami_storage::ObservedSeatingWindow>>, SeatingBindingRejection> {
        let mut windows = Vec::with_capacity(targets.len());
        self.validate_seating_bindings(targets, |projection, binding| {
            let id = match projection.pane(&binding.pane_id) {
                PaneView::Current(pane) => pane.observation.window_id.clone(),
                _ => None,
            };
            windows.push(id.map(|id| azami_storage::ObservedSeatingWindow {
                unique: unique_seating_window(projection, &binding.pane_id).is_some(),
                id,
            }));
        })?;
        Ok(windows)
    }

    fn validate_seating_bindings(
        &self,
        targets: &[(SeatBinding, String)],
        mut observe: impl FnMut(&ObservationProjection, &SeatBinding),
    ) -> Result<(), SeatingBindingRejection> {
        let nodes = self.nodes();
        let now = Instant::now();
        for (binding, expected) in targets {
            if binding.window_id.is_some() && !binding.awaiting_session() {
                return Err(SeatingBindingRejection::SelectionChanged);
            }
            let node = nodes
                .get(&binding.node_id)
                .ok_or(SeatingBindingRejection::NoUsableSeat)?;
            match node.projection.pane(&binding.pane_id) {
                PaneView::Current(_) if !node.has_live_connection(now) => {
                    return Err(SeatingBindingRejection::ObservationStale);
                }
                PaneView::Current(pane) if binding.awaiting_session() => {
                    if !pane.observation.window_seatable
                        || unique_seating_window(&node.projection, &binding.pane_id)
                            != binding.window_id
                    {
                        return Err(SeatingBindingRejection::SelectionChanged);
                    }
                }
                PaneView::Current(pane) if pane.observation.owned_launch.is_some() => {
                    if !pane.observation.owned_codex().is_some_and(|launch| {
                        binding.session_id == launch.session()
                            && pane.revision.opaque_token() == *expected
                    }) {
                        return Err(SeatingBindingRejection::SelectionChanged);
                    }
                }
                PaneView::Current(pane) if !pane.observation.can_seat_or_deliver() => {
                    return Err(SeatingBindingRejection::IdentityPending);
                }
                PaneView::Current(_)
                    if node
                        .projection
                        .current_input_binding_revision(
                            &binding.node_id,
                            &binding.pane_id,
                            &binding.session_id,
                        )
                        .is_some_and(|revision| revision.opaque_token() == *expected) => {}
                PaneView::Current(_) => return Err(SeatingBindingRejection::SelectionChanged),
                PaneView::Stale(_) => return Err(SeatingBindingRejection::ObservationStale),
                PaneView::Unavailable => return Err(SeatingBindingRejection::NoUsableSeat),
            }
            observe(&node.projection, binding);
        }
        Ok(())
    }

    /// How a seat can continue a Delivery, now or after a late unsent report.
    pub(super) fn rebind_delivery(
        &self,
        destination: &SeatBinding,
        relocated: bool,
    ) -> Option<azami_storage::RebindDelivery> {
        use azami_storage::RebindDelivery;

        match ExternalSession::classify(&destination.session_id) {
            ExternalSession::Native => Some(RebindDelivery::Native),
            ExternalSession::Owned { .. }
                if !relocated && self.owned_rebind_delivery_ready(destination) =>
            {
                Some(RebindDelivery::OwnedTask)
            }
            ExternalSession::Owned { .. } => Some(RebindDelivery::OwnedManual),
            ExternalSession::InvalidOwned => None,
        }
    }

    pub(super) fn owned_rebind_delivery_ready(&self, destination: &SeatBinding) -> bool {
        if !self.owned_delivery_events_active.load(Ordering::Relaxed) {
            return false;
        }
        let nodes = self.nodes();
        nodes.get(&destination.node_id).is_some_and(|node| {
            node.has_live_connection(Instant::now())
                && node.connection.as_ref().is_some_and(|connection| {
                    connection
                        .task_offer_binding(&node.projection, destination)
                        .is_ok()
                })
        })
    }

    pub(crate) fn observed_seat_window(
        &self,
        binding: &SeatBinding,
        revision: &str,
    ) -> Option<String> {
        let (_, observed_revision, window) = self.observed_seat_identity(binding)?;
        (observed_revision == revision).then_some(window).flatten()
    }

    pub(super) fn observed_window_rebind_verified(&self, binding: &SeatBinding) -> bool {
        self.with_active_projection(&binding.node_id, |_, projection| {
            let PaneView::Current(pane) = projection.pane(&binding.pane_id) else {
                return false;
            };
            pane.observation.session.as_ref().is_some_and(|session| {
                session.session_id == binding.session_id && session.window_rebind_verified
            })
        })
        .unwrap_or(false)
    }

    pub(crate) fn observed_create_source(
        &self,
        node: &str,
        pane: &str,
        session: &str,
    ) -> Option<azami_storage::ObservedCreateSource> {
        self.with_active_projection(node, |_, projection| {
            if !projection.is_current() {
                return None;
            }
            let PaneView::Current(current) = projection.pane(pane) else {
                return None;
            };
            current.observation.foreground_launch()?;
            projection.current_input_binding_revision(node, pane, session)?;
            let window = unique_seating_window(projection, pane)?;
            let current_windows = current_window_ids(projection)?;
            Some(azami_storage::ObservedCreateSource {
                binding: SeatBinding {
                    node_id: node.into(),
                    pane_id: pane.into(),
                    session_id: session.into(),
                    window_id: Some(window),
                },
                current_windows,
            })
        })
        .flatten()
    }

    pub(super) fn observed_window_ids(
        &self,
        node: &str,
        generation: &str,
    ) -> Option<HashSet<String>> {
        self.with_active_projection(node, |current, projection| {
            (current == generation)
                .then(|| current_window_ids(projection))
                .flatten()
        })
        .flatten()
    }

    pub(super) fn observed_seat_identity(
        &self,
        binding: &SeatBinding,
    ) -> Option<(String, String, Option<String>)> {
        self.with_active_projection(&binding.node_id, |generation, projection| {
            let revision = projection.current_input_binding_revision(
                &binding.node_id,
                &binding.pane_id,
                &binding.session_id,
            )?;
            let window = unique_seating_window(projection, &binding.pane_id);
            Some((generation.to_owned(), revision.opaque_token(), window))
        })
        .flatten()
    }

    pub(crate) fn enrolled_directory_binding(
        &self,
        binding: &SeatBinding,
    ) -> Option<(String, String)> {
        self.with_active_projection(&binding.node_id, |generation, projection| {
            let revision = projection.current_seating_binding_revision(binding)?;
            Some((generation.to_owned(), revision.opaque_token()))
        })
        .flatten()
    }

    pub(super) fn check_recovery_target(
        &self,
        old: &SeatBinding,
        replacement: &SeatBinding,
        revision: &str,
        source_revoked: bool,
    ) -> Result<Option<String>, LedgerError> {
        let same_conversation =
            old.node_id == replacement.node_id && old.session_id == replacement.session_id;
        let source_clear = (!same_conversation && source_revoked)
            || self.with_active_projection(&old.node_id, |_, projection| {
                projection.is_current()
                    && !projection.panes().any(|pane| {
                        let observed = &pane.observation;
                        let at_old_address = observed.pane_id == old.pane_id
                            || old
                                .window_id
                                .as_ref()
                                .is_some_and(|window| observed.window_id.as_ref() == Some(window));
                        let reports_source = observed.reports_session(&old.session_id);
                        if same_conversation {
                            at_old_address
                                || (reports_source && observed.pane_id != replacement.pane_id)
                        } else {
                            reports_source
                                || (at_old_address
                                    && observed.owned_codex().is_none()
                                    && !observed.can_seat_or_deliver())
                        }
                    })
            }) == Some(true);
        if !source_clear {
            return Err(LedgerError::TargetSessionIneligible);
        }
        self.with_active_projection(&replacement.node_id, |_, projection| {
            projection
                .current_seating_binding_revision(replacement)
                .filter(|current| current.opaque_token() == revision)?;
            Some(unique_seating_window(projection, &replacement.pane_id))
        })
        .flatten()
        .ok_or(LedgerError::TargetSessionIneligible)
    }

    /// The conversations that ended in this one's window, oldest first.
    ///
    /// The Worker proved that each earlier agent ended, or changed conversations
    /// within one launch. Neither conversation may be visible anywhere else.
    pub(super) fn replaced_conversations(
        &self,
        destination: &SeatBinding,
    ) -> Vec<azami_storage::ReplacedSeat> {
        self.with_active_projection(&destination.node_id, |_, view| {
            if !view.is_current() {
                return None;
            }
            let PaneView::Current(pane) = view.pane(&destination.pane_id) else {
                return None;
            };
            let window = pane.observation.window_id.as_ref()?;
            let session = pane.observation.session.as_ref()?;
            let same = |left: &str, right: &str| {
                left == right
                    || claude_conversation(left)
                        .is_some_and(|id| claude_conversation(right).as_ref() == Some(&id))
            };
            // A terminal host can list an agent for a while after it ended. That
            // row, in the agent's own window, is no sign that it still runs.
            let ended_row = |other: &PaneObservation, old: &crate::observations::EndedWindow| {
                other.pane_id == old.pane_id
                    && other.window_id.as_ref() == Some(&old.window_id)
                    && other.session.as_ref().is_some_and(|seen| {
                        seen.session_id == old.session_id && !seen.window_rebind_verified
                    })
            };
            let others = || {
                view.panes()
                    .map(|other| &other.observation)
                    .filter(|other| other.pane_id != destination.pane_id)
            };
            let seen_as = |other: &PaneObservation, conversation: &str| {
                other
                    .session
                    .as_ref()
                    .is_some_and(|seen| same(&seen.session_id, conversation))
            };
            if session.session_id != destination.session_id
                || !session.window_rebind_verified
                || others().any(|other| {
                    other.window_id.as_ref() == Some(window)
                        || seen_as(other, &destination.session_id)
                })
            {
                return None;
            }
            let replaced = session
                .ended_windows
                .as_deref()?
                .replaced
                .iter()
                .filter(|old| {
                    let old = &old.window;
                    old.session_id != destination.session_id
                        && !others()
                            .any(|other| seen_as(other, &old.session_id) && !ended_row(other, old))
                });
            Some(
                replaced
                    .map(|old| azami_storage::ReplacedSeat {
                        binding: SeatBinding {
                            node_id: destination.node_id.clone(),
                            pane_id: old.window.pane_id.clone(),
                            session_id: old.window.session_id.clone(),
                            window_id: Some(old.window.window_id.clone()),
                        },
                        launch_ended: old.launch_ended,
                    })
                    .collect(),
            )
        })
        .flatten()
        .unwrap_or_default()
    }

    pub(super) fn ended_predecessor(&self, destination: &SeatBinding) -> Option<SeatBinding> {
        self.with_active_projection(&destination.node_id, |_, view| {
            let PaneView::Current(pane) = view.pane(&destination.pane_id) else {
                return None;
            };
            let session = pane.observation.session.as_ref()?;
            let ended = session.ended_windows.as_deref()?.predecessor.as_ref()?;
            let alias = ended.destination_alias.as_ref();
            let binding = alias.unwrap_or(&destination.session_id);
            let from_native = PlainClaudeSession::parse(&ended.session_id).is_some();
            let to_native = PlainClaudeSession::parse(&destination.session_id).is_some();
            let identity = claude_conversation(&destination.session_id);
            let same_claude = |seen: &str| {
                identity
                    .as_ref()
                    .is_some_and(|id| claude_conversation(seen).as_ref() == Some(id))
            };
            let same_conversation = if alias.is_some() {
                to_native && !from_native && &ended.session_id == binding && same_claude(binding)
            } else {
                &ended.session_id == binding || from_native && same_claude(&ended.session_id)
            };
            let native_pair = alias.is_none()
                && from_native
                && to_native
                && pane.observation.target_kind
                    == azami_protocol::azami::v1::ObservedTargetKind::NativeTerminal;
            let adapter_pair = !from_native
                && !to_native
                && pane.observation.target_kind
                    == azami_protocol::azami::v1::ObservedTargetKind::Adapter;
            let window = pane.observation.window_id.as_deref()?;
            let same_pane = ended.pane_id == destination.pane_id;
            let same_window = ended.window_id == window;
            // A fresh process can continue the same Claude conversation in the same terminal.
            let continued_terminal =
                native_pair && same_pane && same_window && &ended.session_id != binding;
            let moved_window = !same_pane && !same_window;
            let unique = !view.panes().any(|candidate| {
                let old = &candidate.observation;
                let window = old.window_id.as_ref();
                let unreadable_source = !native_pair
                    && !adapter_pair
                    && !old.can_seat_or_deliver()
                    && (window == Some(&ended.window_id)
                        || window.is_none() && old.pane_id == ended.pane_id);
                candidate.observation.pane_id != destination.pane_id
                    && candidate.observation.session.as_ref().is_some_and(|seen| {
                        &seen.session_id == binding || same_claude(&seen.session_id)
                    })
                    || unreadable_source
            });
            (session.window_rebind_verified
                && (continued_terminal || moved_window)
                && same_conversation
                && unique)
                .then(|| SeatBinding {
                    node_id: destination.node_id.clone(),
                    pane_id: ended.pane_id.clone(),
                    session_id: ended.session_id.clone(),
                    window_id: Some(ended.window_id.clone()),
                })
        })?
    }

    pub(super) fn check_rebind(
        &self,
        old: &SeatBinding,
        new: &SeatBinding,
        revision: &str,
    ) -> Result<Option<String>, LedgerError> {
        if old.node_id != new.node_id {
            return Err(LedgerError::TargetSessionIneligible);
        }
        self.with_active_projection(&old.node_id, |_, projection| {
            let old_is_gone = match projection.pane(&old.pane_id) {
                PaneView::Unavailable => projection.is_current(),
                PaneView::Current(pane) => {
                    let native = pane.observation.session.as_ref();
                    if native.is_some_and(|session| session.continuity_only) {
                        return None;
                    }
                    let native = native.map(|session| session.session_id.as_str());
                    let owned = pane
                        .observation
                        .owned_codex()
                        .map(|launch| launch.session());
                    let stock_recovery = ExternalSession::classify(&new.session_id)
                        .is_owned_codex()
                        && old.session_id.starts_with('[')
                        && serde_json::from_str::<[String; 3]>(&old.session_id)
                            .is_ok_and(|[_, agent, _]| agent == "codex")
                        && (native.is_none() && owned.is_none());
                    (stock_recovery || native.is_some() || owned.is_some())
                        && native != Some(old.session_id.as_str())
                        && owned.as_deref() != Some(old.session_id.as_str())
                }
                PaneView::Stale(_) => false,
            };
            let already_seated = old.pane_id == new.pane_id && old.session_id == new.session_id;
            if already_seated
                && projection.panes().any(|pane| {
                    pane.observation.pane_id != new.pane_id
                        && pane.observation.window_id.is_some()
                        && pane.observation.window_id == old.window_id
                })
            {
                return None;
            }
            // An address can disappear before the same live conversation is reseated.
            let source_still_observed = old.session_id != new.session_id
                && projection
                    .panes()
                    .any(|pane| pane.observation.reports_session(&old.session_id));
            ((old_is_gone || already_seated)
                && !source_still_observed
                && projection
                    .current_seating_binding_revision(new)
                    .is_some_and(|current| current.opaque_token() == revision))
            .then(|| unique_seating_window(projection, &new.pane_id))
        })
        .flatten()
        .ok_or(LedgerError::TargetSessionIneligible)
    }

    pub(super) fn note_input_admission(&self, delivery: &DeliveryId, now: Instant) {
        self.input_admissions
            .lock()
            .expect("Delivery lease mutex")
            .insert(delivery.clone(), now);
    }

    pub(crate) fn forget_input_admission(&self, delivery: &DeliveryId) {
        self.input_admissions
            .lock()
            .expect("Delivery lease mutex")
            .remove(delivery);
    }

    #[cfg(test)]
    pub(super) fn input_admission_observed_at(&self, delivery: &DeliveryId) -> Option<Instant> {
        self.input_admissions
            .lock()
            .expect("Delivery lease mutex")
            .get(delivery)
            .copied()
    }

    pub(crate) fn confirm_input_lease(
        &self,
        delivery: &DeliveryId,
        admitted_at: i64,
        wall_deadline: i64,
        wall_now: i64,
        monotonic_now: Instant,
    ) -> Result<(), LedgerError> {
        let wait_ms = wall_deadline
            .checked_sub(admitted_at)
            .and_then(|ms| u64::try_from(ms).ok())
            .filter(|ms| *ms > 0)
            .ok_or(LedgerError::InvalidEvent)?;
        let observed = *self
            .input_admissions
            .lock()
            .expect("Delivery lease mutex")
            .entry(delivery.clone())
            .or_insert(monotonic_now);
        // After restart, the first observation follows durable admission, so
        // waiting a complete period is conservative for any original Worker.
        let remaining = Duration::from_millis(wait_ms)
            .saturating_sub(monotonic_now.saturating_duration_since(observed));
        if remaining.is_zero() {
            return Ok(());
        }
        let remaining_ms = i64::try_from(remaining.as_millis())
            .ok()
            .and_then(|ms| ms.checked_add(1))
            .ok_or(LedgerError::InvalidEvent)?;
        let abandon_after_ms = wall_now
            .checked_add(remaining_ms)
            .ok_or(LedgerError::InvalidEvent)?
            .max(wall_deadline);
        Err(LedgerError::DeliveryTransition(
            azami_formation::TransitionError::DeliveryInputLeaseActive { abandon_after_ms },
        ))
    }

    pub(super) fn confirm_delivery_generation(
        &self,
        node: &str,
        generation: &str,
    ) -> Result<(), LedgerError> {
        current(&mut self.nodes(), node, generation)
            .map(|_| ())
            .map_err(|_| LedgerError::WorkerDeliveryConnectionExpired)
    }

    pub(super) fn confirm_input_subscription(
        &self,
        node: &str,
        generation: &str,
    ) -> Result<(), LedgerError> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node, generation)
            .map_err(|_| LedgerError::WorkerDeliveryConnectionExpired)?;
        if connection
            .retirement
            .as_ref()
            .is_some_and(|pause| pause.sealed)
            || connection
                .deliveries
                .as_ref()
                .is_none_or(mpsc::Sender::is_closed)
        {
            return Err(LedgerError::WorkerDeliveryConnectionExpired);
        }
        Ok(())
    }

    pub(super) fn require_native_input_connection(
        &self,
        node: &str,
        generation: &str,
    ) -> Result<(), ConnectError> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node, generation).map_err(|_| {
            delivery_receipt_error(LedgerError::WorkerDeliveryConnectionExpired.into())
        })?;
        if !connection.supports_native_input() {
            return Err(ConnectError::failed_precondition(
                "Worker Delivery input capability required",
            ));
        }
        Ok(())
    }

    pub(super) fn require_receipt_connection(
        &self,
        node: &str,
        generation: &str,
        requires_hook_support: bool,
    ) -> Result<(), ConnectError> {
        let mut nodes = self.nodes();
        let connection = current(&mut nodes, node, generation).map_err(|_| {
            delivery_receipt_error(LedgerError::WorkerDeliveryConnectionExpired.into())
        })?;
        if connection.generation_only()
            || (requires_hook_support
                && !connection
                    .capabilities
                    .iter()
                    .any(|capability| capability == WORKER_DELIVERY_RECEIPTS_CAPABILITY))
        {
            return Err(ConnectError::failed_precondition(
                "worker_delivery_receipts_unsupported",
            ));
        }
        Ok(())
    }

    pub(super) fn window_session_is_current(
        &self,
        binding: &SeatBinding,
        generation: &str,
        session: &str,
    ) -> bool {
        let nodes = self.nodes();
        let Some(node) = nodes.get(&binding.node_id) else {
            return false;
        };
        let PaneView::Current(pane) = node.projection.pane(&binding.pane_id) else {
            return false;
        };
        let observation = &pane.observation;
        node.connection.as_ref().is_some_and(|connection| {
            connection.generation == generation && connection.is_live(Instant::now())
        }) && observation.window_id == binding.window_id
            && observation.owned_codex().map_or_else(
                || {
                    observation.can_seat_or_deliver()
                        && observation
                            .session
                            .as_ref()
                            .is_some_and(|current| current.session_id == session)
                },
                |launch| launch.session() == session,
            )
            && node
                .projection
                .panes()
                .filter(|pane| pane.observation.window_id == binding.window_id)
                .count()
                == 1
    }

    pub(super) fn report_observations(
        &self,
        node_id: &str,
        request: ReportObservationsRequest,
    ) -> Result<ReportObservationsResponse, ConnectError> {
        let mut nodes = self.nodes();
        let generation = &request.connection_generation;
        let connection = current(&mut nodes, node_id, generation)?;
        if !connection
            .capabilities
            .iter()
            .any(|capability| capability == WORKER_OBSERVATIONS_CAPABILITY)
        {
            return Err(ConnectError::failed_precondition(
                "worker_observations_unsupported",
            ));
        }

        let owned_observations = connection
            .capabilities
            .iter()
            .any(|capability| capability == WORKER_OWNED_OBSERVATIONS_CAPABILITY);
        let project = |pane| projectable_pane(pane, owned_observations);
        use report_observations_request::Report;
        if request.native_window_closed && !matches!(request.report, Some(Report::PaneRemovedId(_)))
        {
            return Err(ConnectError::invalid_argument(
                "Invalid Worker observation report",
            ));
        }
        let report = match request.report {
            Some(Report::Snapshot(snapshot)) => ObservationReport::Snapshot(
                snapshot
                    .panes
                    .into_iter()
                    .map(project)
                    .collect::<Result<_, _>>()?,
            ),
            Some(Report::PaneUpdated(pane)) => ObservationReport::PaneUpdated(project(*pane)?),
            Some(Report::PaneRemovedId(id)) if request.native_window_closed => {
                ObservationReport::NativeWindowClosed(id)
            }
            Some(Report::PaneRemovedId(id)) => ObservationReport::PaneRemoved(id),
            Some(Report::ContinuityLost(lost))
                if matches!(
                    lost.reason.as_known(),
                    Some(
                        ObservationContinuityReason::Gap
                            | ObservationContinuityReason::Disconnected
                    )
                ) =>
            {
                ObservationReport::ContinuityLost
            }
            _ => {
                return Err(ConnectError::invalid_argument(
                    "Invalid Worker observation report",
                ));
            }
        };

        use report_observations_response::Outcome;
        let node = nodes.get_mut(node_id).ok_or_else(|| {
            ConnectError::failed_precondition(LedgerError::WorkerDeliveryConnectionExpired.code())
        })?;
        let outcome = match node
            .projection
            .report(node_id, generation, request.sequence, report)
        {
            ReportOutcome::Accepted => Outcome::AcceptedSequence(request.sequence),
            ReportOutcome::SnapshotRequired => Outcome::SnapshotRequired(Box::default()),
            ReportOutcome::WrongConnection => {
                return Err(ConnectError::failed_precondition(
                    LedgerError::WorkerDeliveryConnectionExpired.code(),
                ));
            }
            ReportOutcome::Superseded | ReportOutcome::ConflictingSequence => {
                return Err(ConnectError::aborted(
                    "Worker observation sequence is no longer current",
                ));
            }
            ReportOutcome::InvalidReport => {
                return Err(ConnectError::invalid_argument(
                    "Invalid Worker observation report",
                ));
            }
        };
        if let Some(connection) = &mut node.connection {
            if !connection.observation_task_waits.is_empty() {
                let mut waits = std::mem::take(&mut connection.observation_task_waits);
                waits.retain(|destination, positions| {
                    if connection.matching_task_observation(&node.projection, destination) {
                        connection.observation_scan_positions.append(positions);
                        false
                    } else {
                        true
                    }
                });
                connection.observation_task_waits = waits;
            }
            connection.advance_turn_waits(&node.projection);
            connection.observations_changed.send_replace(());
        }
        Ok(ReportObservationsResponse {
            outcome: Some(outcome),
            ..Default::default()
        })
    }

    pub(super) fn retry_native_window_losses(
        &self,
        node: &str,
        generation: &str,
        sequence: u64,
        seated: WindowLossSeatRead<'_>,
    ) -> Option<(u64, Vec<String>)> {
        let mut nodes = self.nodes();
        current(&mut nodes, node, generation).ok()?;
        nodes
            .get_mut(node)?
            .projection
            .retry_native_window_losses(sequence, seated)
    }

    pub(super) fn reconcile_window_report(
        &self,
        node: &str,
        generation: &str,
        sequence: u64,
        seated: WindowLossSeatRead<'_>,
    ) -> Option<Vec<String>> {
        let mut nodes = self.nodes();
        current(&mut nodes, node, generation).ok()?;
        let projection = &mut nodes.get_mut(node)?.projection;
        projection
            .is_current()
            .then(|| projection.reconcile_window_report(sequence, seated))
    }

    pub(super) fn finish_window_loss(
        &self,
        node: &str,
        generation: &str,
        sequence: u64,
        window: &str,
        keep_candidate: bool,
    ) {
        let mut nodes = self.nodes();
        if current(&mut nodes, node, generation).is_ok()
            && let Some(node) = nodes.get_mut(node)
        {
            node.projection
                .finish_window_loss(sequence, window, keep_candidate);
        }
    }

    pub(crate) fn request_disconnect(self: &Arc<Self>, node_id: &str, generation: &str) {
        {
            let mut nodes = self.nodes();
            let Some(connection) = nodes
                .get_mut(node_id)
                .and_then(|node| node.connection.as_mut())
                .filter(|connection| connection.generation == generation)
            else {
                return;
            };
            if connection.disconnect_pending {
                return;
            }
            // Stop new admissions while a Result that already owns the gate completes.
            connection.disconnect_pending = true;
        }
        let gate = self.authorization_gate(node_id);
        if let Ok(_observations) = self.create_observations.try_write()
            && let Ok(_gate) = gate.try_lock()
        {
            self.finish_disconnect(node_id, generation);
            return;
        }
        let owner = Arc::clone(self);
        let node = node_id.to_owned();
        let generation = generation.to_owned();
        tokio::spawn(async move {
            let _observations = owner.create_observations.write().await;
            let _gate = gate.lock().await;
            owner.finish_disconnect(&node, &generation);
        });
    }

    fn finish_disconnect(&self, node_id: &str, generation: &str) {
        if let Some(node) = self.nodes().get_mut(node_id)
            && node
                .connection
                .as_ref()
                .is_some_and(|connection| connection.generation == generation)
        {
            node.disconnect(generation);
        }
    }

    pub(super) fn workers_with_direct_lease(&self, now: Instant) -> Option<Vec<String>> {
        // A fresh Server has no previous generation deadlines. Give the
        // existing Worker lease a full period to reconnect.
        if now < self.direct_lease_startup {
            return None;
        }
        Some(
            self.nodes()
                .iter()
                .filter(|(_, node)| {
                    node.connection.as_ref().map_or_else(
                        || {
                            node.last_lease_deadline
                                .is_some_and(|deadline| deadline > now)
                        },
                        |connection| {
                            connection.disconnect_pending || *connection.deadline.borrow() > now
                        },
                    )
                })
                .map(|(node, _)| node.clone())
                .collect(),
        )
    }

    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    pub(crate) fn revoke(&self, node_id: &str) {
        self.nodes().remove(node_id);
    }

    pub(super) fn revoke_credential(&self, node_id: &str, credential: &[u8; 32]) {
        let mut nodes = self.nodes();
        if nodes
            .get(node_id)
            .and_then(|node| node.connection.as_ref())
            .and_then(|connection| connection.credential.as_ref().map(|(_, digest)| digest))
            == Some(credential)
        {
            nodes.remove(node_id);
        }
    }

    fn nodes(&self) -> MutexGuard<'_, HashMap<String, Node>> {
        self.nodes.lock().expect("Worker connections mutex")
    }
}

fn projectable_pane(
    pane: ObservedPane,
    owned_observations: bool,
) -> Result<PaneObservation, ConnectError> {
    let target_kind = pane
        .target_kind
        .as_known()
        .ok_or_else(|| ConnectError::invalid_argument("Invalid Worker target kind"))?;
    if target_kind == ObservedTargetKind::DisconnectedSharedTerminal
        && (pane.session.is_set() || pane.window_seatable)
    {
        return Err(ConnectError::invalid_argument(
            "Disconnected shared terminal cannot attest a session or seat",
        ));
    }
    let window_id = pane.window_id.filter(|id| !id.is_empty());
    let alternate = pane.alternate_target_id.filter(|id| {
        id != &pane.pane_id
            && !id.is_empty()
            && id.len() <= 512
            && !id.chars().any(char::is_control)
    });
    let mut projection = PaneObservation {
        alternate_target_id: window_id.as_ref().and(alternate).map(Arc::new),
        target_kind,
        window_seatable: pane.window_seatable,
        window_id,
        workspace_id: pane
            .workspace_id
            .filter(|id| !id.is_empty() && id.len() <= 256)
            .map(String::into_boxed_str),
        pane_id: pane.pane_id,
        label: pane.label,
        session: None,
        owned_launch: None,
    };
    let Some(session) = pane.session.into_option() else {
        return Ok(projection);
    };
    let invalid = || ConnectError::invalid_argument("Invalid owned launch observation");
    if let Some(launch) = session.owned_launch.into_option() {
        if !owned_observations {
            return Err(ConnectError::failed_precondition(
                "worker_owned_observations_unsupported",
            ));
        }
        let provider = match launch.provider.as_known() {
            Some(OwnedLaunchProvider::Codex) => OwnedProvider::Codex,
            Some(OwnedLaunchProvider::Antigravity) => OwnedProvider::Antigravity,
            _ => return Err(invalid()),
        };
        if ExternalSession::classify(&session.session_id)
            != (ExternalSession::Owned {
                provider,
                launch_id: &launch.launch_id,
            })
            || session.agent_runtime_id.as_deref() != Some(provider.runtime())
            || session.foreground_launch.is_some()
            || session.continuity_only
            || session.window_rebind_verified
            || launch.ended_launch_id.as_deref().is_some_and(|ended| {
                ended == launch.launch_id
                    || ExternalSession::classify(&provider.session_id(ended))
                        != (ExternalSession::Owned {
                            provider,
                            launch_id: ended,
                        })
            })
        {
            return Err(invalid());
        }
        projection.owned_launch = Some(Box::new(OwnedLaunch {
            id: launch.launch_id,
            provider,
            task_delivery_supported: launch.task_delivery_supported,
            message_delivery_supported: launch.message_delivery_supported,
            ended_launch_id: launch.ended_launch_id,
        }));
    } else {
        if !ExternalSession::classify(&session.session_id).is_native() {
            return Err(invalid());
        }
        let ended = |old: azami_protocol::azami::v1::ContinuationBinding| {
            (!old.window_id.is_empty()).then_some(crate::observations::EndedWindow {
                pane_id: old.pane_id,
                session_id: old.session_id,
                window_id: old.window_id,
                destination_alias: old.destination_alias,
            })
        };
        let predecessor = session.ended_predecessor.into_option().and_then(ended);
        let replaced: Vec<_> = session
            .replaced_conversations
            .into_iter()
            .filter_map(|old| {
                Some(crate::observations::ReplacedConversation {
                    window: old.window.into_option().and_then(ended)?,
                    launch_ended: old.launch_ended,
                })
            })
            .collect();
        projection.session = Some(SessionObservation {
            ended_windows: (predecessor.is_some() || !replaced.is_empty()).then(|| {
                Box::new(crate::observations::EndedWindows {
                    predecessor,
                    replaced,
                })
            }),
            window_rebind_verified: session.window_rebind_verified,
            session_id: session.session_id,
            agent_runtime_id: session.agent_runtime_id,
            activity: session.activity,
            continuity_only: session.continuity_only,
            foreground_launch: session.foreground_launch,
        });
    }
    Ok(projection)
}

fn current<'a>(
    nodes: &'a mut HashMap<String, Node>,
    node_id: &str,
    generation: &str,
) -> Result<&'a mut Connection, ConnectError> {
    let fenced =
        || ConnectError::failed_precondition(LedgerError::WorkerDeliveryConnectionExpired.code());
    let node = nodes.get_mut(node_id).ok_or_else(fenced)?;
    let connection = node.connection.as_ref().ok_or_else(fenced)?;
    if connection.generation != generation || connection.disconnect_pending {
        return Err(fenced());
    }
    if *connection.deadline.borrow() <= Instant::now() {
        node.disconnect(generation);
        return Err(fenced());
    }
    node.connection.as_mut().ok_or_else(fenced)
}

const RECOVERY_RETRY_INITIAL: Duration = Duration::from_millis(100);
const RECOVERY_RETRY_MAX: Duration = Duration::from_secs(1);
const RECOVERY_SCAN_INTERVAL: Duration = Duration::from_secs(1);

struct InFlightReoffer {
    run: azami_formation::RunId,
    delivery: DeliveryId,
    deadline: Instant,
    retry: Duration,
    waiting_at_sequence: Option<i64>,
}

impl InFlightReoffer {
    async fn waiting(
        &mut self,
        storage: &Storage,
        lifecycle: &RunLifecycle,
        generation: &str,
    ) -> Result<bool, ConnectError> {
        // A sequence is kept only for a positive decision from the same committed history.
        if let Some(sequence) = self.waiting_at_sequence
            && storage
                .read_run_latest_sequence(&self.run)
                .await
                .map_err(recovery_error)?
                == Some(sequence)
        {
            return Ok(true);
        }

        let snapshot = lifecycle
            .load_run_snapshot(&self.run)
            .await
            .map_err(|_| ConnectError::unavailable("Could not read pending Delivery"))?;
        let waiting_at = snapshot.and_then(|(run, sequence)| {
            run.delivery_reoffer_target(&self.delivery)
                .is_some_and(|(_, offered)| offered == generation)
                .then_some(sequence)
        });
        if self.waiting_at_sequence.is_some() {
            self.waiting_at_sequence = waiting_at;
        }
        Ok(waiting_at.is_some())
    }
}

#[cfg(test)]
pub(super) async fn measure_reoffer_wait(
    storage: &Storage,
    lifecycle: &RunLifecycle,
    run: &RunId,
    delivery: &DeliveryId,
    generation: &str,
) {
    let sequence = storage
        .read_run_latest_sequence(run)
        .await
        .unwrap()
        .unwrap();
    let event_rows = storage.read_run_events(run).await.unwrap().len();
    let duration = Duration::from_secs(60);
    for (phase, arms) in [
        ("warm", [false, true]),
        ("AA", [false, false]),
        ("AB-1", [false, true]),
        ("AB-2", [true, false]),
    ] {
        for (position, candidate) in arms.into_iter().enumerate() {
            let mut prior = InFlightReoffer {
                run: run.clone(),
                delivery: delivery.clone(),
                deadline: Instant::now() + duration,
                retry: RECOVERY_RETRY_INITIAL,
                waiting_at_sequence: candidate.then_some(sequence),
            };
            let (polls, (reads, rows)) =
                azami_storage::test_fixtures::count_run_event_reads(async {
                    let mut elapsed = Duration::ZERO;
                    let mut polls = 0;
                    while elapsed < duration {
                        assert!(prior.waiting(storage, lifecycle, generation).await.unwrap());
                        polls += 1;
                        elapsed += prior.retry;
                        prior.retry = (prior.retry * 2).min(RECOVERY_RETRY_MAX);
                    }
                    polls
                })
                .await;
            assert_eq!(polls, 63);
            assert_eq!(
                (reads, rows),
                if candidate {
                    (0, 0)
                } else {
                    (polls, polls * event_rows)
                }
            );
            let arm = if candidate { "B" } else { "A" };
            println!("reoffer_wait {phase} {position} {arm} {polls} {reads} {rows} {event_rows}");
        }
    }
}

struct DeliveryRecovery {
    connections: Arc<WorkerConnections>,
    storage: Arc<Storage>,
    lifecycle: Arc<RunLifecycle>,
    node: String,
    generation: String,
    credential: (String, [u8; 32]),
    observations_changed: watch::Receiver<()>,
    admission_wait: Duration,
    gate_retry: Option<Duration>,
    candidates: VecDeque<DeliveryReoffer>,
    scanned_through: i64,
    unreadable_teams: HashSet<RunId>,
    next_scan: Instant,
    in_flight: Option<InFlightReoffer>,
    publication: Option<Arc<TaskPublication>>,
    deferred: DeferredRecovery,
    cancellation_cursor: i64,
    pending_cancellations: Vec<azami_storage::CancellationOffer>,
    next_cancellation_scan: Instant,
    next_message_scan: Instant,
}

impl DeliveryRecovery {
    async fn next_offer(&mut self) -> Result<Option<Delivery>, ConnectError> {
        if self.in_flight.is_none() {
            // The previous cancellation has left this stream's queue.
            self.publication = None;
        }
        // A Worker subscribes before sending observations. Keep the ordinary
        // stream responsive while waiting for its new generation to settle.
        loop {
            self.observations_changed.borrow_and_update();
            match self
                .connections
                .recovery_ready(&self.node, &self.generation)
            {
                None => return Ok(None),
                Some(false) => {
                    if self.observations_changed.changed().await.is_err() {
                        return Ok(None);
                    }
                    continue;
                }
                Some(true) => {}
            }

            // Offer cancellations even while a recovered Task in another
            // window is still waiting for input admission.
            if let Some(offer) = self.next_cancellation_offer().await? {
                return Ok(Some(offer));
            }

            let supports_task_recovery = self
                .connections
                .capabilities(&self.node, &self.generation)?
                .iter()
                .any(|cap| cap == azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY);
            if Instant::now() >= self.next_scan {
                if supports_task_recovery {
                    let scan = self
                        .storage
                        .scan_delivery_recovery(
                            &self.node,
                            &self.generation,
                            self.scanned_through,
                            &mut self.unreadable_teams,
                        )
                        .await
                        .map_err(recovery_error)?;
                    self.scanned_through = scan.through;
                    if !scan.initial_observation_positions.is_empty() {
                        #[cfg(test)]
                        {
                            let pause = self
                                .connections
                                .recovery_initial_scan_pause
                                .lock()
                                .unwrap()
                                .take();
                            if let Some((scanned, resume)) = pause {
                                scanned.notify_one();
                                resume.notified().await;
                            }
                        }
                        current(&mut self.connections.nodes(), &self.node, &self.generation)?
                            .observation_scan_positions
                            .extend(scan.initial_observation_positions);
                    }
                    let candidates = scan.reoffers;
                    if !candidates.is_empty() {
                        let refreshed: HashSet<_> = candidates
                            .iter()
                            .map(|candidate| (&candidate.run, &candidate.delivery))
                            .collect();
                        self.candidates.retain(|candidate| {
                            !refreshed.contains(&(&candidate.run, &candidate.delivery))
                        });
                        self.candidates.extend(candidates);
                    }
                }
                self.next_scan = Instant::now() + RECOVERY_SCAN_INTERVAL;
            }
            // A Worker can finish without recording admission or an outcome.
            // Bound how long that Delivery can hold up others on this stream.
            if let Some(prior) = &mut self.in_flight
                && self.connections.recovery_now() < prior.deadline
                && prior
                    .waiting(&self.storage, &self.lifecycle, &self.generation)
                    .await?
            {
                #[cfg(test)]
                self.connections.recovery_waiting_for_admission.notify_one();
                let remaining = prior
                    .deadline
                    .saturating_duration_since(self.connections.recovery_now());
                tokio::select! {
                    () = sleep(prior.retry.min(remaining)) => {}
                    changed = self.observations_changed.changed() => {
                        if changed.is_err() {
                            return Ok(None);
                        }
                    }
                }
                prior.retry = (prior.retry * 2).min(RECOVERY_RETRY_MAX);
                continue;
            }
            if let Some(prior) = self.in_flight.take() {
                self.publication = None;
                self.connections.release_capacity_offer(
                    &self.node,
                    &self.generation,
                    &prior.delivery,
                );
            }
            if let Some(offer) = self.next_deferred_offer().await? {
                return Ok(Some(offer));
            }
            if !supports_task_recovery
                || self
                    .connections
                    .recovery_check_pending(&self.node, &self.generation)
                || self.candidates.is_empty()
            {
                if let Some(offer) = self.next_message_notice().await? {
                    return Ok(Some(offer));
                }
                if !self.wait_for_scan_or_observation().await {
                    return Ok(None);
                }
                continue;
            }

            // An inactive Event version is shared by all candidates. Wait for
            // activation with a read snapshot before attempting another write.
            if let Some(retry) = self.gate_retry {
                sleep(retry).await;
                if !self
                    .storage
                    .delivery_reoffer_event_active()
                    .await
                    .map_err(recovery_error)?
                {
                    self.gate_retry = Some((retry * 2).min(RECOVERY_RETRY_MAX));
                    continue;
                }
                self.gate_retry = None;
                continue;
            }

            for _ in 0..self.candidates.len() {
                let candidate = self
                    .candidates
                    .pop_front()
                    .expect("remaining recovery candidate");
                let destination = &candidate.destination;
                let Some(revision) = self
                    .connections
                    .input_binding(
                        destination,
                        &self.generation,
                        InputBinding::TaskOffer { window: None },
                    )
                    .ok()
                else {
                    self.candidates.push_back(candidate);
                    continue;
                };
                if ExternalSession::classify(&destination.session_id).is_owned_codex()
                    && !self
                        .connections
                        .refresh_owned_delivery_events(&self.storage)
                        .await
                        .map_err(recovery_error)?
                {
                    self.candidates.push_back(candidate);
                    continue;
                }
                if self
                    .connections
                    .receiver_hold(&self.storage, destination, Input::Task)
                    .await
                    .is_some()
                {
                    self.candidates.push_back(candidate);
                    continue;
                }
                let confirm = || {
                    (self
                        .connections
                        .recovery_binding(destination, &self.generation)
                        .as_ref()
                        == Some(&revision))
                    .then_some(())
                    .ok_or(LedgerError::WorkerDeliveryConnectionExpired)
                };
                let probe = self.connections.task_order_probe();
                let mut publication = None;
                #[cfg(test)]
                self.connections
                    .pause_before_task_recovery_reservation()
                    .await;
                let result = self
                    .storage
                    .reserve_delivery_reoffer(
                        &candidate,
                        &self.generation,
                        (&self.credential.0, &self.credential.1),
                        Some(&probe),
                        || {
                            if confirm().is_err() {
                                self.connections
                                    .confirm_delivery_generation(&self.node, &self.generation)?;
                                return Err(LedgerError::DeliveryObservationUnavailable);
                            }
                            publication = self.connections.track_task_publication(
                                &candidate.delivery,
                                destination,
                                &self.generation,
                            );
                            publication
                                .as_ref()
                                .map(|_| ())
                                .ok_or(LedgerError::WorkerDeliveryConnectionExpired)
                        },
                    )
                    .await;
                match result {
                    Ok(DeliveryReofferReservation::Reserved(task)) => {
                        self.publication = publication.map(Arc::new);
                        let short_reference = self
                            .lifecycle
                            .task_delivery_reference(
                                &candidate.run,
                                &task.id,
                                &task.member,
                                destination,
                            )
                            .await
                            .map_or_else(String::new, |reference| reference.to_string());
                        // The write has committed. If the binding changed in
                        // the meantime, close this stream so the replacement
                        // generation can recover again from the ledger.
                        confirm().map_err(|error| {
                            recovery_error_at("task_reoffer_after_commit", error)
                        })?;
                        let command_id = candidate
                            .delivery
                            .0
                            .strip_prefix("delivery:")
                            .expect("candidate has a recorded Assignment command");
                        let mut offer = crate::run_commands::task_offer(
                            &candidate.run,
                            command_id,
                            &task.id.0,
                            &task.member.0,
                            destination,
                            task.summary,
                        );
                        offer.short_reference = short_reference;
                        offer.owned_binding_revision = owned_offer_revision(destination, &revision);
                        offer.action = handoff_action(
                            &self
                                .connections
                                .capabilities(&self.node, &self.generation)?,
                            offer.owned_binding_revision.is_some(),
                        )
                        .into();
                        let mut waiting_at_sequence = None;
                        if let Some((run, sequence)) = self
                            .lifecycle
                            .load_run_snapshot(&candidate.run)
                            .await
                            .map_err(|_| {
                                ConnectError::unavailable("Could not read original Message")
                            })?
                        {
                            if run
                                .delivery_reoffer_target(&candidate.delivery)
                                .is_some_and(|(_, generation)| generation == self.generation)
                            {
                                waiting_at_sequence = Some(sequence);
                            }
                            offer.destination_team_name = run
                                .name()
                                .map_or_else(String::new, |name| name.as_str().to_owned());
                            if let Some(root) = run.delivery_root(&candidate.delivery)
                                && let Some(command) = root.0.strip_prefix("delivery:")
                            {
                                offer.message.get_or_insert_default().message_id =
                                    format!("message:{command}");
                            }
                        }
                        self.in_flight = Some(InFlightReoffer {
                            run: candidate.run.clone(),
                            delivery: candidate.delivery.clone(),
                            deadline: self.connections.recovery_now() + self.admission_wait,
                            retry: RECOVERY_RETRY_INITIAL,
                            waiting_at_sequence,
                        });
                        return Ok(Some(offer));
                    }
                    Ok(DeliveryReofferReservation::WaitingForEarlierTask)
                    | Err(LedgerError::DeliveryObservationUnavailable) => {
                        self.candidates.push_back(candidate);
                    }
                    Ok(DeliveryReofferReservation::Obsolete) => {}
                    Err(LedgerError::EventKindUnavailable) => {
                        self.candidates.push_front(candidate);
                        self.gate_retry = Some(RECOVERY_RETRY_INITIAL);
                        break;
                    }
                    Err(error) => return Err(recovery_error_at("task_reoffer_reservation", error)),
                }
            }
            if let Some(offer) = self.next_message_notice().await? {
                return Ok(Some(offer));
            }
            if self.gate_retry.is_none() && !self.wait_for_scan_or_observation().await {
                return Ok(None);
            }
        }
    }

    async fn wait_for_scan_or_observation(&mut self) -> bool {
        #[cfg(test)]
        self.connections.recovery_scan_idle.notify_waiters();
        let deadline = if self
            .connections
            .recovery_check_pending(&self.node, &self.generation)
        {
            self.next_scan
        } else {
            self.deferred
                .next_first_check()
                .map_or(self.next_scan, |due| {
                    let remaining = due.saturating_duration_since(self.connections.recovery_now());
                    self.next_scan.min(Instant::now() + remaining)
                })
        };
        tokio::select! {
            () = sleep_until(deadline.min(self.next_message_scan).min(self.next_cancellation_scan)) => true,
            changed = self.observations_changed.changed() => changed.is_ok(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{phase}: {error}")]
struct RecoveryFailure {
    phase: &'static str,
    #[source]
    error: LedgerError,
}

fn recovery_error(error: LedgerError) -> ConnectError {
    recovery_error_at("scan", error)
}

fn recovery_error_at(phase: &'static str, error: LedgerError) -> ConnectError {
    let response = match error {
        LedgerError::WorkerCredentialRejected => delivery_receipt_error(
            DeliveryReceiptError::Ledger(LedgerError::WorkerCredentialRejected),
        ),
        _ => ConnectError::unavailable("Could not recover pending Deliveries"),
    };
    response.with_source(RecoveryFailure { phase, error })
}

pub(super) fn recovery_failure_details(error: &ConnectError) -> (&'static str, &'static str) {
    error
        .source_arc()
        .and_then(|source| {
            source
                .downcast_ref::<RecoveryFailure>()
                .map(|failure| (failure.phase, failure.error.code()))
        })
        .unwrap_or_else(|| ("stream", error.code.as_str()))
}

pub(super) fn warn_recovery_failure(node: &str, error: &ConnectError) {
    let (phase, kind) = recovery_failure_details(error);
    tracing::warn!(%node, phase, error_kind = kind, "Delivery recovery subscription ended");
}

struct Subscription {
    owner: Arc<WorkerConnections>,
    node_id: String,
    generation: String,
    deadline: watch::Receiver<Instant>,
    receiver: mpsc::Receiver<Delivery>,
    direct: Option<mpsc::UnboundedReceiver<Delivery>>,
}

impl Subscription {
    async fn receive(&mut self) -> Option<Delivery> {
        loop {
            let deadline = *self.deadline.borrow_and_update();
            tokio::select! {
                biased;
                changed = self.deadline.changed() => changed.ok()?,
                () = sleep_until(deadline) => return None,
                offer = direct::receive(&mut self.direct) => return offer,
                offer = self.receiver.recv() => {
                    if let Some(offer) = &offer
                        && let Ok(connection) = current(&mut self.owner.nodes(), &self.node_id, &self.generation)
                    {
                        let queued = connection.queued_task_windows.remove(&DeliveryId(offer.delivery_id.clone()));
                        if let Some(binding) = &queued {
                            connection.resume_observation_order(Some(binding));
                        }
                        if self.receiver.capacity() == 1 || (queued.is_some() && connection.ordered_capacity_waiting) {
                            connection.observations_changed.send_replace(());
                        }
                    }
                    return offer;
                }
            }
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.owner
            .request_disconnect(&self.node_id, &self.generation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_protocol::{
        WORKER_CONNECTION_CAPABILITY, WORKER_DELIVERY_INPUT_CAPABILITY,
        WORKER_DELIVERY_OFFERS_CAPABILITY,
    };
    use futures_util::StreamExt as _;

    #[tokio::test]
    async fn an_idle_recovery_stream_wakes_at_the_message_scan_deadline() {
        let directory = tempfile::tempdir().unwrap();
        let url = format!(
            "sqlite://{}?mode=rwc",
            directory.path().join("ledger.db").display()
        );
        let storage = Arc::new(
            Storage::open_ledger(&url, azami_storage::MigrationMode::Explicit)
                .await
                .unwrap(),
        );
        let (_observations, observations_changed) = watch::channel(());
        tokio::time::pause();
        let now = Instant::now();
        let mut recovery = DeliveryRecovery {
            connections: Arc::new(WorkerConnections::new(Duration::from_secs(10))),
            lifecycle: Arc::new(RunLifecycle::new(Arc::clone(&storage))),
            storage,
            node: "node".into(),
            generation: "generation".into(),
            credential: (String::new(), [0; 32]),
            observations_changed,
            admission_wait: Duration::from_secs(1),
            gate_retry: None,
            candidates: VecDeque::new(),
            scanned_through: 0,
            unreadable_teams: HashSet::new(),
            next_scan: now + Duration::from_secs(2),
            in_flight: None,
            publication: None,
            deferred: DeferredRecovery::default(),
            cancellation_cursor: 0,
            pending_cancellations: Vec::new(),
            next_cancellation_scan: now + Duration::from_secs(2),
            next_message_scan: now + Duration::from_secs(1),
        };
        let woke = tokio::time::timeout_at(
            now + Duration::from_millis(1_010),
            recovery.wait_for_scan_or_observation(),
        )
        .await;
        assert_eq!(
            woke,
            Ok(true),
            "an eligible Message scan must wake the stream"
        );
        assert!(Instant::now() >= recovery.next_message_scan);
    }

    #[tokio::test]
    async fn cold_seating_requires_a_current_agent_window_even_across_nodes() {
        let connections = WorkerConnections::new(Duration::from_secs(30));
        connections.connect("node", "generation", WorkerResources::default(), vec![]);
        let pane = |id: &str, window_seatable| {
            projectable_pane(
                ObservedPane {
                    pane_id: id.into(),
                    window_id: Some(format!("window-{id}")),
                    window_seatable,
                    ..Default::default()
                },
                false,
            )
            .unwrap()
        };
        let mut panes = vec![pane("cold", true), pane("shell", false)];
        let report = |sequence, panes| {
            connections
                .nodes()
                .get_mut("node")
                .unwrap()
                .projection
                .report(
                    "node",
                    "generation",
                    sequence,
                    ObservationReport::Snapshot(panes),
                )
        };
        assert_eq!(report(1, panes.clone()), ReportOutcome::Accepted);
        let inventory = crate::run_commands::member_pane_inventory(&connections);
        assert!(inventory.panes[0].eligible);
        assert!(!inventory.panes[0].seating_issue.is_set());
        assert!(!inventory.panes[1].eligible);

        let view = connections.picker_observations();
        let revision = view[0].binding_revision.clone().unwrap();
        assert!(view[1].binding_revision.is_none());
        let target = |id: &str| {
            (
                SeatBinding {
                    node_id: "node".into(),
                    pane_id: id.into(),
                    session_id: String::new(),
                    window_id: Some(format!("window-{id}")),
                },
                revision.clone(),
            )
        };
        let cold = [target("cold")];
        connections.connect(
            "another-node",
            "another-generation",
            WorkerResources::default(),
            vec![],
        );
        let caller = SeatBinding {
            node_id: "another-node".into(),
            pane_id: "coordinator".into(),
            session_id: "coordinator-session".into(),
            window_id: None,
        };
        let admission = azami_storage::MemberWriteAdmission {
            query: azami_storage::MemberEntryQuery {
                binding: &caller,
                team: None,
                team_name: None,
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: false,
            },
            credential: ("fixture", &[0; 32]),
            consume: &|_| Ok(()),
            confirm_live: &|| Ok(()),
            commit_gate: None,
            record_outcome: &|_| {},
        };
        assert!(
            connections
                .seating_commit(&cold, Some(admission))
                .unwrap()
                .await
                .is_ok()
        );
        assert!(
            connections
                .check_seating_bindings(&[target("shell")])
                .is_err()
        );
        panes[0].window_seatable = false;
        assert_eq!(report(2, panes), ReportOutcome::Accepted);
        assert!(connections.check_seating_bindings(&cold).is_err());
    }

    #[test]
    fn busy_shared_receiver_defers_task_input_without_invalidating_recovery_evidence() {
        let connections = WorkerConnections::new(Duration::from_secs(30));
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            session_id: "conversation".into(),
        };
        connections.connect("node", "generation", WorkerResources::default(), vec![]);
        let report = |sequence, activity: Option<&str>| {
            let pane = PaneObservation {
                pane_id: binding.pane_id.clone(),
                window_id: binding.window_id.clone(),
                target_kind: azami_protocol::azami::v1::ObservedTargetKind::NativeTerminal,
                window_seatable: true,
                alternate_target_id: None,
                label: None,
                workspace_id: None,
                owned_launch: None,
                session: Some(SessionObservation {
                    session_id: binding.session_id.clone(),
                    agent_runtime_id: Some("agy".into()),
                    activity: activity.map(str::to_owned),
                    foreground_launch: None,
                    window_rebind_verified: false,
                    ended_windows: None,
                    continuity_only: false,
                }),
            };
            let mut nodes = connections.nodes();
            let projection = &mut nodes.get_mut("node").unwrap().projection;
            assert_eq!(
                projection.report(
                    "node",
                    "generation",
                    sequence,
                    ObservationReport::Snapshot(vec![pane])
                ),
                ReportOutcome::Accepted
            );
        };
        report(1, None);
        connections
            .confirm_input_binding(&binding, "generation")
            .unwrap();
        let revision = connections
            .recovery_binding(&binding, "generation")
            .unwrap();
        report(2, Some("working"));
        assert!(matches!(
            connections.confirm_input_binding(&binding, "generation"),
            Err(LedgerError::DeliveryObservationUnavailable)
        ));
        assert_eq!(
            connections.recovery_binding(&binding, "generation"),
            Some(revision)
        );
        report(3, Some("idle"));
        connections
            .confirm_input_binding(&binding, "generation")
            .unwrap();
        report(4, Some("working"));
        report(5, Some("quota_exhausted"));
        connections
            .confirm_input_binding(&binding, "generation")
            .unwrap();
    }

    #[test]
    fn continuity_preserves_existing_access_and_rejects_a_previous_picker_reference() {
        let connections = WorkerConnections::new(Duration::from_secs(30));
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        connections.connect("node", "generation", WorkerResources::default(), vec![]);
        let observe = |sequence, session| {
            connections
                .nodes()
                .get_mut("node")
                .unwrap()
                .projection
                .report(
                    "node",
                    "generation",
                    sequence,
                    ObservationReport::Snapshot(vec![PaneObservation {
                        alternate_target_id: None,
                        target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
                        pane_id: binding.pane_id.clone(),
                        window_id: None,
                        workspace_id: None,
                        label: None,
                        owned_launch: None,
                        window_seatable: false,
                        session,
                    }]),
                )
        };
        let session = |continuity_only| {
            Some(SessionObservation {
                ended_windows: None,
                window_rebind_verified: false,
                session_id: binding.session_id.clone(),
                agent_runtime_id: None,
                activity: None,
                foreground_launch: None,
                continuity_only,
            })
        };
        assert_eq!(observe(1, session(false)), ReportOutcome::Accepted);
        let revision = connections.picker_observations()[0]
            .binding_revision
            .clone()
            .unwrap();
        let selection = [(binding.clone(), revision.clone())];
        assert_eq!(connections.check_seating_bindings(&selection), Ok(()));
        assert!(
            connections
                .confirm_input_binding(&binding, "generation")
                .is_ok()
        );

        assert_eq!(observe(2, session(true)), ReportOutcome::Accepted);
        assert!(
            connections
                .member_observation(Some(&binding), false)
                .available
        );
        let accepted = connections.with_active_projection("node", |_, projection| {
            projection
                .current_binding_revision("node", "pane", "session")
                .map(BindingRevision::opaque_token)
        });
        assert_eq!(accepted.flatten(), Some(revision));
        assert!(
            connections.picker_observations()[0]
                .binding_revision
                .is_none()
        );
        assert_eq!(
            connections.check_seating_bindings(&selection),
            Err(SeatingBindingRejection::IdentityPending)
        );
        assert!(
            connections
                .recovery_binding(&binding, "generation")
                .is_none()
        );
        assert!(
            connections
                .confirm_input_binding(&binding, "generation")
                .is_err()
        );

        assert_eq!(observe(3, None), ReportOutcome::Accepted);
        let missing = connections.member_observation(Some(&binding), false);
        assert_eq!(missing.reason.as_deref(), Some("not_observed"));
        assert!(
            connections
                .confirm_input_binding(&binding, "generation")
                .is_err()
        );
    }

    #[test]
    fn message_confirmation_respects_the_disconnected_workers_remaining_lease() {
        let lease = Duration::from_secs(20);
        let mut connections = WorkerConnections::new(lease);
        assert!(
            connections
                .workers_with_direct_lease(Instant::now())
                .is_none()
        );
        connections.direct_lease_startup = Instant::now();
        let connections = Arc::new(connections);
        connections.connect("node", "generation", WorkerResources::default(), vec![]);
        let deadline = *connections.nodes()["node"]
            .connection
            .as_ref()
            .unwrap()
            .deadline
            .borrow();

        connections.request_disconnect("node", "generation");
        assert!(connections.nodes()["node"].connection.is_none());
        assert_eq!(
            connections.workers_with_direct_lease(deadline - Duration::from_secs(1)),
            Some(vec!["node".into()])
        );
        assert_eq!(
            connections.workers_with_direct_lease(deadline),
            Some(Vec::new())
        );
    }

    #[test]
    fn no_binding_revision_is_returned_after_the_worker_lease_expires() {
        use azami_formation::SeatBinding;

        use crate::observations::{ObservationReport, PaneObservation, SessionObservation};

        let lifetime = Duration::from_secs(1);
        let connections = WorkerConnections::new(lifetime);
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        connections.connect("node", "generation", WorkerResources::default(), vec![]);
        let report = ObservationReport::Snapshot(vec![PaneObservation {
            alternate_target_id: Some(Arc::new("alternate".into())),
            target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
            pane_id: binding.pane_id.clone(),
            window_id: None,
            workspace_id: None,
            label: None,
            owned_launch: None,
            window_seatable: false,
            session: Some(SessionObservation {
                ended_windows: None,
                window_rebind_verified: false,
                continuity_only: false,
                session_id: binding.session_id.clone(),
                agent_runtime_id: None,
                activity: None,
                foreground_launch: None,
            }),
        }]);
        connections
            .nodes()
            .get_mut("node")
            .unwrap()
            .projection
            .report("node", "generation", 1, report);

        assert_eq!(
            connections.picker_panes_for(Some("node"))[0]
                .pane
                .alternate_target_id
                .as_deref(),
            Some("alternate"),
        );
        assert_eq!(
            connections.picker_panes_for(Some("different-node"))[0]
                .pane
                .alternate_target_id,
            None
        );
        let revision = connections.picker_observations()[0]
            .binding_revision
            .clone()
            .unwrap();
        let targets = [(binding, revision)];
        assert_eq!(connections.check_seating_bindings(&targets), Ok(()));
        connections.nodes()["node"]
            .connection
            .as_ref()
            .unwrap()
            .deadline
            .send_replace(Instant::now());
        assert_eq!(
            connections.check_seating_bindings(&targets),
            Err(SeatingBindingRejection::ObservationStale)
        );
        let retained = connections.picker_panes_for(Some("node"));
        assert_eq!(
            retained[0].freshness.as_known(),
            Some(ObservationFreshness::Stale)
        );
        assert_eq!(retained[0].binding_revision, None);
        assert_eq!(retained[0].pane.alternate_target_id, None);
    }

    #[tokio::test]
    async fn move_target_accepts_unique_names_on_the_members_node() {
        let connections = WorkerConnections::new(Duration::from_secs(30));
        for (node, targets) in [
            ("caller", vec![("local", "Review"), ("local-only", "Local")]),
            (
                "member",
                vec![
                    ("remote", "Review"),
                    ("first", "Shared"),
                    ("second", "Shared"),
                ],
            ),
        ] {
            connections.connect(node, "generation", WorkerResources::default(), vec![]);
            connections
                .nodes()
                .get_mut(node)
                .unwrap()
                .projection
                .report(
                    node,
                    "generation",
                    1,
                    ObservationReport::Snapshot(
                        targets
                            .into_iter()
                            .map(|(id, name)| PaneObservation {
                                alternate_target_id: None,
                                target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
                                pane_id: id.into(),
                                window_id: None,
                                workspace_id: None,
                                label: Some(name.into()),
                                session: Some(SessionObservation {
                                    ended_windows: None,
                                    window_rebind_verified: false,
                                    session_id: format!("session-{id}"),
                                    agent_runtime_id: None,
                                    activity: None,
                                    continuity_only: false,
                                    foreground_launch: None,
                                }),
                                window_seatable: false,
                                owned_launch: None,
                            })
                            .collect(),
                    ),
                );
        }
        for (node, id) in [("caller", "local"), ("member", "remote")] {
            let exact = connections.current_move_target(node, id).unwrap();
            assert_eq!(
                connections.current_move_target(node, "Review").unwrap(),
                exact
            );
        }
        for selection in ["Shared", "missing", "Local", "local-only"] {
            let error = connections
                .current_move_target("member", selection)
                .unwrap_err();
            assert_eq!(error.message.as_deref(), Some("invalid_window_selection"));
        }
    }

    #[tokio::test]
    async fn dropped_subscription_invalidates_observations_before_guarded_cleanup() {
        let connections = Arc::new(WorkerConnections::new(Duration::from_secs(30)));
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "target".into(),
            session_id: "session".into(),
        };
        let publish = |generation: &str| {
            connections.connect("node", generation, WorkerResources::default(), vec![]);
            connections
                .nodes()
                .get_mut("node")
                .unwrap()
                .projection
                .report(
                    "node",
                    generation,
                    1,
                    ObservationReport::Snapshot(vec![PaneObservation {
                        alternate_target_id: None,
                        target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
                        owned_launch: None,
                        window_seatable: false,
                        pane_id: binding.pane_id.clone(),
                        window_id: None,
                        workspace_id: None,
                        label: None,
                        session: Some(SessionObservation {
                            ended_windows: None,
                            window_rebind_verified: false,
                            session_id: binding.session_id.clone(),
                            agent_runtime_id: None,
                            activity: None,
                            continuity_only: false,
                            foreground_launch: None,
                        }),
                    }]),
                );
            connections.picker_observations()[0]
                .binding_revision
                .clone()
                .unwrap()
        };

        let revision = publish("first");
        let subscription = connections.subscribe("node", "first").unwrap();
        let guard = connections.create_observations.read().await;
        let targets = [(binding.clone(), revision)];
        let old = SeatBinding {
            window_id: None,
            pane_id: "old-target".into(),
            session_id: "old-session".into(),
            ..binding.clone()
        };
        let check_rebind = || connections.check_rebind(&old, &binding, &targets[0].1);
        assert_eq!(connections.check_seating_bindings(&targets), Ok(()));
        assert!(check_rebind().is_ok());
        for (sequence, report) in [
            (
                2,
                ObservationReport::PaneUpdated(PaneObservation {
                    alternate_target_id: None,
                    target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
                    owned_launch: None,
                    window_seatable: false,
                    pane_id: old.pane_id.clone(),
                    window_id: None,
                    workspace_id: None,
                    label: None,
                    session: None,
                }),
            ),
            (3, ObservationReport::PaneRemoved(old.pane_id.clone())),
        ] {
            connections
                .nodes()
                .get_mut("node")
                .unwrap()
                .projection
                .report("node", "first", sequence, report);
            assert_eq!(check_rebind().is_ok(), sequence == 3);
        }
        drop(subscription);
        assert!(connections.nodes()["node"].projection.is_current());
        assert!(matches!(
            check_rebind(),
            Err(LedgerError::TargetSessionIneligible)
        ));
        assert_eq!(
            connections.check_seating_bindings(&targets),
            Err(SeatingBindingRejection::ObservationStale)
        );
        drop(guard);

        let revision = {
            let _guard = connections.create_observations.write().await;
            publish("replacement")
        };
        assert_eq!(
            connections.check_seating_bindings(&[(binding, revision)]),
            Ok(())
        );
    }

    #[tokio::test]
    async fn a_subscribed_worker_missing_any_native_capability_cannot_reserve_input() {
        let destination = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        for missing in azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES {
            let connections = Arc::new(WorkerConnections::new(Duration::from_secs(30)));
            let capabilities = azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
                .into_iter()
                .chain([WORKER_OBSERVATIONS_CAPABILITY])
                .filter(|capability| *capability != missing)
                .map(str::to_owned)
                .collect();
            connections.connect(
                "node",
                "generation",
                WorkerResources::default(),
                capabilities,
            );
            let _subscription = connections.subscribe("node", "generation").unwrap();
            assert!(
                matches!(
                    connections.reserve_task_offer(&destination, None),
                    Err(DeliveryDeferralReason::WorkerIncompatible)
                ),
                "{missing}"
            );
            assert!(
                connections
                    .recovery_observations("node", "generation")
                    .is_none(),
                "{missing}"
            );
            let error = connections
                .require_native_input_connection("node", "generation")
                .unwrap_err();
            assert_eq!(
                error.code,
                connectrpc::ErrorCode::FailedPrecondition,
                "{missing}"
            );
        }
    }

    #[tokio::test]
    async fn a_full_queue_paused_worker_and_disconnected_worker_have_distinct_reasons() {
        use crate::observations::{ObservationReport, PaneObservation, SessionObservation};
        use azami_protocol::{WORKER_RETIREMENT_CAPABILITY, azami::v1::worker_retirement::Action};

        let connections = Arc::new(WorkerConnections::new(Duration::from_secs(30)));
        let destination = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        let reserve = || connections.reserve_task_offer(&destination, None);
        assert!(matches!(
            reserve(),
            Err(DeliveryDeferralReason::WorkerOffline)
        ));

        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_DELIVERY_INPUT_CAPABILITY.into(),
                WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
                WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
                WORKER_RETIREMENT_CAPABILITY.into(),
            ],
        );
        let subscription = connections.subscribe("node", "generation").unwrap();
        connections
            .nodes()
            .get_mut("node")
            .unwrap()
            .projection
            .report(
                "node",
                "generation",
                1,
                ObservationReport::Snapshot(vec![PaneObservation {
                    alternate_target_id: None,
                    target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
                    window_id: None,
                    workspace_id: None,
                    pane_id: destination.pane_id.clone(),
                    label: None,
                    owned_launch: None,
                    window_seatable: false,
                    session: Some(SessionObservation {
                        ended_windows: None,
                        window_rebind_verified: false,
                        continuity_only: false,
                        session_id: destination.session_id.clone(),
                        agent_runtime_id: None,
                        activity: None,
                        foreground_launch: None,
                    }),
                }]),
            );
        let reservations: Vec<_> = (0..SUBSCRIPTION_OFFER_CAPACITY)
            .map(|_| reserve().unwrap())
            .collect();
        assert!(matches!(
            reserve(),
            Err(DeliveryDeferralReason::WorkerQueueFull)
        ));
        connections
            .update_retirement("node", "generation", "switch", Action::Pause)
            .unwrap();
        drop(reservations);
        assert!(matches!(
            reserve(),
            Err(DeliveryDeferralReason::WorkerMaintenance)
        ));
        connections
            .update_retirement("node", "generation", "switch", Action::Release)
            .unwrap();
        assert!(reserve().is_ok());
        drop(subscription);
        assert!(matches!(
            reserve(),
            Err(DeliveryDeferralReason::WorkerOffline)
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn a_heartbeat_cannot_revive_a_subscription_that_seat_changes_skip() {
        let lease = Duration::from_secs(10);
        let connections = Arc::new(WorkerConnections::new(lease));
        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.into()],
        );
        let mut deliveries = connections.subscribe("node", "generation").unwrap();
        assert_eq!(connections.live_direct_subscriptions().len(), 1);

        tokio::time::advance(lease).await;
        assert!(connections.live_direct_subscriptions().is_empty());
        assert!(connections.renew("node", "generation").is_err());
        assert!(deliveries.next().await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn retirement_pause_is_scoped_to_transition_and_generation() {
        use azami_protocol::{WORKER_RETIREMENT_CAPABILITY, azami::v1::worker_retirement::Action};
        let connections = WorkerConnections::new(Duration::from_secs(120));
        let capabilities = vec![
            WORKER_RETIREMENT_CAPABILITY.into(),
            WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
        ];
        connections.connect(
            "node",
            "first",
            WorkerResources::default(),
            capabilities.clone(),
        );
        assert!(
            connections
                .update_retirement("node", "first", "first-switch", Action::Pause)
                .is_ok()
        );
        assert!(
            connections
                .update_retirement("node", "first", "other-switch", Action::Seal)
                .is_err()
        );
        tokio::time::advance(Duration::from_secs(30)).await;
        assert!(
            connections
                .update_retirement("node", "first", "first-switch", Action::Seal)
                .is_err()
        );
        assert!(
            connections
                .update_retirement("node", "first", "second-switch", Action::Pause)
                .is_ok()
        );
        assert!(
            connections
                .update_retirement("node", "first", "second-switch", Action::Seal)
                .is_ok()
        );
        assert!(
            connections
                .update_retirement("node", "first", "second-switch", Action::Release)
                .is_err()
        );
        tokio::time::advance(Duration::from_secs(30)).await;
        assert!(
            connections
                .check_retirement_pause("node", "first", "second-switch")
                .is_ok()
        );
        connections.connect(
            "node",
            "replacement",
            WorkerResources::default(),
            capabilities,
        );
        assert!(
            connections
                .check_retirement_pause("node", "first", "second-switch")
                .is_err()
        );
        assert!(
            connections
                .check_retirement_pause("node", "replacement", "second-switch")
                .is_err()
        );
    }

    #[test]
    fn a_new_admission_does_not_inherit_an_earlier_observation() {
        let connections = WorkerConnections::new(Duration::from_secs(5));
        let delivery = DeliveryId("delivery".into());
        let earlier = Instant::now();
        let committed_at = earlier + Duration::from_secs(10);
        connections.note_input_admission(&delivery, earlier);
        connections.note_input_admission(&delivery, committed_at);

        let wall_clock_after_jump = 30_000;
        let check = |now| {
            connections.confirm_input_lease(&delivery, 10_000, 16_001, wall_clock_after_jump, now)
        };
        assert!(matches!(
            check(committed_at + Duration::from_secs(1)),
            Err(LedgerError::DeliveryTransition(
                azami_formation::TransitionError::DeliveryInputLeaseActive { .. }
            ))
        ));
        assert_eq!(check(committed_at + Duration::from_millis(6001)), Ok(()));
    }

    #[test]
    fn wall_clock_jump_cannot_expire_a_live_or_rediscovered_input_permit() {
        let issued = Instant::now();
        let delivery = DeliveryId("delivery".into());
        let original = WorkerConnections::new(Duration::from_secs(5));
        original.note_input_admission(&delivery, issued);
        let restarted = WorkerConnections::new(Duration::from_secs(5));
        let rediscovered = issued + Duration::from_millis(800);
        let wall_jump = 20_000;
        for (connections, observed) in [(&original, issued), (&restarted, rediscovered)] {
            let check = |now| connections.confirm_input_lease(&delivery, 100, 6101, wall_jump, now);
            assert!(
                matches!(check(observed), Err(LedgerError::DeliveryTransition(
                azami_formation::TransitionError::DeliveryInputLeaseActive { abandon_after_ms }
            )) if abandon_after_ms > wall_jump)
            );
            assert!(check(observed + Duration::from_millis(6000)).is_err());
            assert_eq!(check(observed + Duration::from_millis(6001)), Ok(()));
        }
    }

    #[tokio::test]
    async fn only_the_current_subscribed_worker_receives_offers() {
        let connections = Arc::new(WorkerConnections::new(Duration::from_secs(1)));
        let resources = WorkerResources {
            logical_cpus: Some(2),
            ..WorkerResources::default()
        };
        connections.connect(
            "node",
            "before",
            resources.clone(),
            vec![WORKER_CONNECTION_CAPABILITY.into()],
        );
        assert_eq!(
            connections.capabilities("node", "before").unwrap(),
            [WORKER_CONNECTION_CAPABILITY]
        );
        assert_eq!(connections.resources("node", "before").unwrap(), resources);
        assert!(!connections.send_test_delivery("node", "before", Delivery::default()));
        let mut before = connections.subscribe("node", "before").unwrap();
        assert!(connections.send_test_delivery("node", "before", Delivery::default()));
        connections.connect("node", "after", resources, Vec::new());
        assert!(connections.capabilities("node", "before").is_err());
        assert!(
            connections
                .capabilities("node", "after")
                .unwrap()
                .is_empty()
        );
        assert!(before.next().await.is_none());
        assert!(!connections.send_test_delivery("node", "before", Delivery::default()));

        let mut after = connections.subscribe("node", "after").unwrap();
        assert!(connections.send_test_delivery("node", "after", Delivery::default()));
        assert!(after.next().await.unwrap().is_ok());
        drop(after);
        assert!(!connections.send_test_delivery("node", "after", Delivery::default()));
        assert!(connections.renew("node", "after").is_err());
    }
    #[tokio::test]
    async fn worker_observation_transport_reuses_projection_and_fences_old_generations() {
        use crate::observations::PaneView;
        use azami_protocol::azami::v1::{ObservationContinuityLost, ObservationSnapshot};

        let connections = WorkerConnections::new(Duration::from_secs(10));
        let connect = |generation: &str| {
            connections.connect(
                "node",
                generation,
                WorkerResources::default(),
                vec![
                    WORKER_CONNECTION_CAPABILITY.into(),
                    WORKER_OBSERVATIONS_CAPABILITY.into(),
                ],
            );
        };
        use report_observations_request::Report;
        use report_observations_response::Outcome;
        let report = |generation: &str, sequence: u64, report: Report| {
            connections.report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report),
                    ..Default::default()
                },
            )
        };
        let snapshot = |label: &str| {
            Report::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: "pane".into(),
                    label: Some(label.into()),
                    ..Default::default()
                }],
                ..Default::default()
            }))
        };
        connections.connect(
            "node",
            "legacy",
            WorkerResources::default(),
            vec![WORKER_CONNECTION_CAPABILITY.into()],
        );
        assert_eq!(
            report("legacy", 1, snapshot("legacy")).unwrap_err().code,
            connectrpc::ErrorCode::FailedPrecondition,
        );
        connect("first");
        assert!(matches!(
            connections.nodes()["node"].projection.pane("pane"),
            PaneView::Unavailable,
        ));
        assert!(matches!(
            report("first", 1, snapshot("initial")).unwrap().outcome,
            Some(Outcome::AcceptedSequence(1)),
        ));
        let loss = Report::ContinuityLost(Box::new(ObservationContinuityLost {
            reason: ObservationContinuityReason::Gap.into(),
            ..Default::default()
        }));
        assert!(matches!(
            report("first", 2, loss).unwrap().outcome,
            Some(Outcome::SnapshotRequired(_)),
        ));
        assert!(matches!(
            connections.nodes()["node"].projection.pane("pane"),
            PaneView::Stale(_),
        ));
        assert!(matches!(
            report("first", 3, snapshot("resynced")).unwrap().outcome,
            Some(Outcome::AcceptedSequence(3)),
        ));
        assert!(matches!(
            connections.nodes()["node"].projection.pane("pane"),
            PaneView::Current(pane) if pane.observation.label.as_deref() == Some("resynced"),
        ));
        connect("second");
        assert!(matches!(
            connections.nodes()["node"].projection.pane("pane"),
            PaneView::Stale(_),
        ));
        assert!(
            report("first", 4, snapshot("fenced")).is_err(),
            "A report from a superseded generation must be rejected",
        );
        assert!(matches!(
            report("second", 1, snapshot("reconnected"))
                .unwrap()
                .outcome,
            Some(Outcome::AcceptedSequence(1)),
        ));
    }

    #[tokio::test]
    async fn owned_task_route_requires_both_capabilities_for_the_current_launch() {
        use azami_protocol::azami::v1::{ObservationSnapshot, OwnedLaunchObservation};
        use report_observations_request::Report;

        let connections = Arc::new(WorkerConnections::new(Duration::from_secs(10)));
        let launch_id = "c7ae21c8151f46fd8d32b24ee253bd29";
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: format!("owned:codex:{launch_id}"),
        };
        for (generation, worker_supported, owner_supported) in [
            ("old-worker", false, true),
            ("manual-owner", true, false),
            ("qualified", true, true),
        ] {
            let mut capabilities: Vec<String> = azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
                .into_iter()
                .chain([
                    WORKER_OBSERVATIONS_CAPABILITY,
                    WORKER_OWNED_OBSERVATIONS_CAPABILITY,
                ])
                .map(str::to_owned)
                .collect();
            if worker_supported {
                capabilities.push(azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY.into());
            }
            connections.connect("node", generation, WorkerResources::default(), capabilities);
            let _subscription = connections.subscribe("node", generation).unwrap();
            let report = ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 1,
                report: Some(Report::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![ObservedPane {
                        pane_id: "pane".into(),
                        session: ObservedSession {
                            session_id: binding.session_id.clone(),
                            agent_runtime_id: Some("codex".into()),
                            owned_launch: OwnedLaunchObservation {
                                launch_id: launch_id.into(),
                                provider: OwnedLaunchProvider::Codex.into(),
                                task_delivery_supported: owner_supported,
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }))),
                ..Default::default()
            };
            connections.report_observations("node", report).unwrap();
            let eligible = worker_supported && owner_supported;
            if eligible {
                assert!(matches!(
                    connections.reserve_task_offer(&binding, None),
                    Err(DeliveryDeferralReason::WorkerUnavailable)
                ));
                connections
                    .owned_delivery_events_active
                    .store(true, Ordering::Relaxed);
            }
            assert_eq!(
                connections.reserve_task_offer(&binding, None).is_ok(),
                eligible
            );
            if !eligible {
                assert!(matches!(
                    connections.reserve_task_offer(&binding, None),
                    Err(DeliveryDeferralReason::WorkerUnavailable)
                ));
            }
            assert_eq!(
                connections.recovery_binding(&binding, generation).is_some(),
                eligible
            );
            assert_eq!(
                connections
                    .confirm_input_binding(&binding, generation)
                    .is_ok(),
                eligible
            );
            if let Some(revision) = connections.recovery_binding(&binding, generation) {
                let adjacent = SeatBinding {
                    pane_id: "adjacent".into(),
                    ..binding.clone()
                };
                let adjacent_token = owned_offer_revision(&adjacent, &revision).unwrap();
                assert!(matches!(
                    connections.confirm_owned_bind(
                        &binding.node_id,
                        generation,
                        &binding.session_id,
                        &adjacent_token,
                    ),
                    Err(LedgerError::TargetSessionIneligible)
                ));
                connections
                    .report_observations(
                        "node",
                        ReportObservationsRequest {
                            connection_generation: generation.into(),
                            sequence: 2,
                            report: Some(Report::Snapshot(Box::default())),
                            ..Default::default()
                        },
                    )
                    .unwrap();
                let original_token = owned_offer_revision(&binding, &revision).unwrap();
                assert!(matches!(
                    connections.confirm_owned_bind(
                        &binding.node_id,
                        generation,
                        &binding.session_id,
                        &original_token,
                    ),
                    Err(LedgerError::TargetSessionIneligible)
                ));
                assert!(connections.reserve_task_offer(&binding, None).is_err());
            }
        }
    }

    #[tokio::test]
    async fn owned_observation_requires_current_negotiated_worker_and_excludes_legacy_authority() {
        use azami_protocol::azami::v1::{ObservationSnapshot, OwnedLaunchObservation};
        use connectrpc::ErrorCode;
        use report_observations_request::Report;

        let connections = WorkerConnections::new(Duration::from_secs(10));
        let connect = |generation: &str, owned: bool| {
            let mut capabilities = vec![WORKER_OBSERVATIONS_CAPABILITY.into()];
            if owned {
                capabilities.push(WORKER_OWNED_OBSERVATIONS_CAPABILITY.into());
            }
            connections.connect("node", generation, WorkerResources::default(), capabilities);
        };
        let send = |generation: &str, sequence, report| {
            connections.report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report),
                    ..Default::default()
                },
            )
        };
        let launch_id = "c7ae21c8151f46fd8d32b24ee253bd29";
        let session_id = format!("owned:codex:{launch_id}");
        let owned = ObservedSession {
            session_id: session_id.clone(),
            agent_runtime_id: Some("codex".into()),
            owned_launch: OwnedLaunchObservation {
                launch_id: launch_id.into(),
                provider: OwnedLaunchProvider::Codex.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let snapshot = |session: ObservedSession| {
            Report::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: "pane".into(),
                    session: session.into(),
                    ..Default::default()
                }],
                ..Default::default()
            }))
        };
        connect("legacy", false);
        assert_eq!(
            send("legacy", 1, snapshot(owned.clone())).unwrap_err().code,
            ErrorCode::FailedPrecondition,
        );
        connect("current", true);
        assert_eq!(
            send("legacy", 1, snapshot(owned.clone())).unwrap_err().code,
            ErrorCode::FailedPrecondition,
        );
        for invalid in [
            ObservedSession {
                owned_launch: Default::default(),
                ..owned.clone()
            },
            ObservedSession {
                agent_runtime_id: Some("claude".into()),
                ..owned.clone()
            },
        ] {
            assert_eq!(
                send("current", 1, snapshot(invalid)).unwrap_err().code,
                ErrorCode::InvalidArgument,
            );
        }
        send("current", 1, snapshot(owned.clone())).unwrap();
        {
            let nodes = connections.nodes();
            let projection = &nodes["node"].projection;
            let PaneView::Current(pane) = projection.pane("pane") else {
                panic!("expected current launch observation");
            };
            assert_eq!(
                pane.observation.owned_launch,
                Some(Box::new(OwnedLaunch {
                    id: launch_id.into(),
                    provider: OwnedProvider::Codex,
                    task_delivery_supported: false,
                    message_delivery_supported: false,
                    ended_launch_id: None,
                })),
            );
            assert!(pane.observation.session.is_none());
            assert!(!pane.observation.can_seat_or_deliver());
            assert!(
                projection
                    .current_binding_revision("node", "pane", &session_id)
                    .is_none()
            );
        }
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id,
        };
        let old = connections.owned_revision(&binding).unwrap().1;
        assert_eq!(
            connections.check_seating_bindings(&[(binding.clone(), old.clone())]),
            Ok(())
        );
        send("current", 2, Report::PaneRemovedId("pane".into())).unwrap();
        assert_eq!(
            send("current", 1, snapshot(owned)).unwrap_err().code,
            ErrorCode::Aborted,
        );
        assert!(connections.picker_observations().is_empty());
        assert!(connections.owned_revision(&binding).is_none());
        assert!(
            connections
                .check_seating_bindings(&[(binding.clone(), old.clone())])
                .is_err()
        );

        let replacement_id = "5c87d0b41f0a4b4ab14f319034f03a1f";
        let replacement = SeatBinding {
            session_id: format!("owned:codex:{replacement_id}"),
            ..binding.clone()
        };
        let replacement_observation = snapshot(ObservedSession {
            session_id: replacement.session_id.clone(),
            agent_runtime_id: Some("codex".into()),
            owned_launch: OwnedLaunchObservation {
                launch_id: replacement_id.into(),
                provider: OwnedLaunchProvider::Codex.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
        let mut replacement_with_shell = replacement_observation.clone();
        let Report::Snapshot(snapshot) = &mut replacement_with_shell else {
            unreachable!();
        };
        snapshot.panes.push(ObservedPane {
            pane_id: "shell".into(),
            ..Default::default()
        });
        send("current", 3, replacement_with_shell).unwrap();
        let fresh = connections.owned_revision(&replacement).unwrap().1;
        assert_ne!(fresh, old);
        assert!(
            connections
                .check_seating_bindings(&[(binding, fresh.clone())])
                .is_err()
        );
        assert!(
            connections
                .check_seating_bindings(&[(replacement.clone(), old)])
                .is_err()
        );
        assert_eq!(
            connections.check_seating_bindings(&[(replacement.clone(), fresh.clone())]),
            Ok(())
        );
        let stock = SeatBinding {
            pane_id: "shell".into(),
            session_id: r#"["terminal","codex","old-thread"]"#.into(),
            ..replacement.clone()
        };
        let ordinary = SeatBinding {
            session_id: "ordinary-session".into(),
            ..stock.clone()
        };
        assert!(
            connections
                .check_rebind(&ordinary, &replacement, &fresh)
                .is_err()
        );
        assert!(
            connections
                .check_rebind(&stock, &replacement, "stale")
                .is_err()
        );
        let other_node = SeatBinding {
            node_id: "another-node".into(),
            ..stock.clone()
        };
        assert!(
            connections
                .check_rebind(&other_node, &replacement, &fresh)
                .is_err()
        );
        assert!(
            connections
                .check_rebind(&stock, &replacement, &fresh)
                .is_ok()
        );
        send("current", 4, Report::PaneRemovedId("shell".into())).unwrap();
        connect("next", true);
        assert!(connections.picker_observations().is_empty());
        assert!(
            connections
                .check_seating_bindings(&[(replacement, fresh)])
                .is_err()
        );
        assert_eq!(
            send("current", 4, replacement_observation)
                .unwrap_err()
                .code,
            ErrorCode::FailedPrecondition
        );
    }

    #[tokio::test]
    async fn an_expired_lease_cannot_be_renewed_or_receive_an_offer() {
        let connections = Arc::new(WorkerConnections::new(Duration::ZERO));
        connections.connect("node", "expired", WorkerResources::default(), Vec::new());
        assert!(connections.renew("node", "expired").is_err());
        assert!(connections.subscribe("node", "expired").is_err());
        assert!(!connections.send_test_delivery("node", "expired", Delivery::default()));
    }
}

#[cfg(test)]
mod member_status_tests {
    use super::*;

    #[test]
    fn observation_matches_the_seat_and_preserves_stale_and_unknown_evidence() {
        let connections = WorkerConnections::new(Duration::from_secs(20));
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        assert_eq!(
            connections
                .member_observation(Some(&binding), false)
                .reason
                .as_deref(),
            Some("not_observed")
        );
        connections.connect("node", "generation", WorkerResources::default(), vec![]);
        {
            let mut nodes = connections.nodes();
            nodes.get_mut("node").unwrap().projection.report(
                "node",
                "generation",
                1,
                ObservationReport::Snapshot(vec![PaneObservation {
                    alternate_target_id: None,
                    target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
                    pane_id: "pane".into(),
                    window_id: None,
                    workspace_id: None,
                    label: Some("Review".into()),
                    owned_launch: None,
                    window_seatable: false,
                    session: Some(SessionObservation {
                        ended_windows: None,
                        window_rebind_verified: false,
                        continuity_only: false,
                        session_id: "session".into(),
                        agent_runtime_id: None,
                        activity: None,
                        foreground_launch: None,
                    }),
                }]),
            );
        }
        let observed = connections.member_observation(Some(&binding), false);
        assert!(observed.available);
        assert_eq!(observed.continuity, "current");
        assert!(observed.activity.is_none());
        assert!(observed.received_at_unix_ms.is_some() && observed.age_ms.is_some());
        let window_only = SeatBinding {
            session_id: String::new(),
            ..binding.clone()
        };
        assert_eq!(
            connections
                .member_observation(Some(&window_only), false)
                .reason
                .as_deref(),
            Some("not_observed")
        );
        let changed = SeatBinding {
            window_id: None,
            session_id: "replacement".into(),
            ..binding.clone()
        };
        assert_eq!(
            connections
                .member_observation(Some(&changed), false)
                .reason
                .as_deref(),
            Some("session_mismatch")
        );
        {
            let mut nodes = connections.nodes();
            let node = nodes.get_mut("node").unwrap();
            node.connection
                .as_ref()
                .unwrap()
                .deadline
                .send_replace(Instant::now() - Duration::from_secs(1));
        }
        let stale = connections.member_observation(Some(&binding), false);
        assert!(stale.available);
        assert_eq!(stale.continuity, "stale");
        assert_eq!(stale.received_at_unix_ms, observed.received_at_unix_ms);
        assert_eq!(
            connections
                .member_observation(Some(&binding), true)
                .reason
                .as_deref(),
            Some("run_ended")
        );
    }
}
