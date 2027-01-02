//! Server state for the pane observations reported by one Node.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, LazyLock},
    time::SystemTime,
};

use azami_agent_runtime::{AgentCatalog, AgentDefinition, ReceiverQueue};
use azami_formation::SeatBinding;
use azami_protocol::azami::v1::ObservedTargetKind;
#[cfg(test)]
use azami_protocol::owned_session::NATIVE_LAUNCH_TARGET_PREFIX;
use tokio::time::Instant;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndedWindow {
    pub destination_alias: Option<String>,
    pub pane_id: String,
    pub session_id: String,
    pub window_id: String,
}

/// What the Worker proved about the windows behind one conversation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndedWindows {
    /// Where this conversation was before.
    pub predecessor: Option<EndedWindow>,
    /// Other conversations that ended in this window, oldest first.
    pub replaced: Vec<ReplacedConversation>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplacedConversation {
    pub window: EndedWindow,
    /// Its process ended too, rather than continuing with another conversation.
    pub launch_ended: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionObservation {
    pub ended_windows: Option<Box<EndedWindows>>,
    pub window_rebind_verified: bool,
    pub session_id: String,
    pub agent_runtime_id: Option<String>,
    pub activity: Option<String>,
    pub continuity_only: bool,
    pub foreground_launch: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaneObservation {
    pub alternate_target_id: Option<Arc<String>>,
    pub target_kind: ObservedTargetKind,
    pub pane_id: String,
    pub window_id: Option<String>,
    pub workspace_id: Option<Box<str>>,
    pub label: Option<String>,
    pub session: Option<SessionObservation>,
    pub window_seatable: bool,
    // Keep owned evidence out of legacy Member credentials and Delivery.
    pub owned_launch: Option<Box<OwnedLaunch>>,
}

pub(crate) use azami_protocol::owned_session::OwnedSessionProvider as OwnedProvider;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnedLaunch {
    pub(crate) id: String,
    pub(crate) provider: OwnedProvider,
    pub(crate) task_delivery_supported: bool,
    pub(crate) message_delivery_supported: bool,
    pub(crate) ended_launch_id: Option<String>,
}

impl OwnedLaunch {
    pub(crate) fn session(&self) -> String {
        self.provider.session_id(&self.id)
    }

    pub(crate) fn runtime(&self) -> &'static str {
        self.provider.runtime()
    }
}

impl PaneObservation {
    pub(crate) fn owned_codex(&self) -> Option<&OwnedLaunch> {
        self.owned_launch
            .as_deref()
            .filter(|launch| launch.provider == OwnedProvider::Codex)
    }

    pub(crate) fn can_seat_or_deliver(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| !session.continuity_only)
    }

    fn runtime(&self) -> Option<&'static AgentDefinition> {
        static AGENTS: LazyLock<Option<AgentCatalog>> =
            LazyLock::new(|| AgentCatalog::bundled().ok());
        AGENTS
            .as_ref()?
            .resolve(self.session.as_ref()?.agent_runtime_id.as_deref()?)
    }

    pub(crate) fn shared_receiver_busy(&self) -> bool {
        self.session.as_ref().is_some_and(|session| {
            !session.continuity_only && session.activity.as_deref() == Some("working")
        }) && self
            .runtime()
            .is_some_and(|runtime| runtime.shared_server_conversations)
    }

    /// The input limits of the agent in this window.
    pub(crate) fn receiver_queue(&self) -> Option<ReceiverQueue> {
        self.runtime()?.receiver_queue
    }

    /// Whether the terminal shows a question, so the agent reads no input.
    pub(crate) fn awaits_answer(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.activity.as_deref() == Some("blocked"))
    }

    fn is_independent_launch(&self) -> bool {
        self.target_kind == ObservedTargetKind::IndependentLaunch
    }

    // An independent launch is not a pane where a terminal window can reappear.
    pub(crate) fn may_hide_window(&self) -> bool {
        self.window_id.is_none() && !self.is_independent_launch()
    }

    pub(crate) fn session_id(&self) -> Option<&str> {
        self.session
            .as_ref()
            .map(|session| session.session_id.as_str())
    }

    pub(crate) fn reports_session(&self, session: &str) -> bool {
        self.session_id() == Some(session)
            || self
                .owned_codex()
                .is_some_and(|launch| launch.session() == session)
    }

    pub(crate) fn foreground_launch(&self) -> Option<&str> {
        self.session
            .as_ref()
            .and_then(|session| session.foreground_launch.as_deref())
    }

    fn is_valid(&self) -> bool {
        !self.pane_id.is_empty()
            && (!self.is_independent_launch()
                || (self.window_id.is_none() && self.owned_launch.is_some()))
            && self.window_id.as_ref().is_none_or(|id| id.len() <= 256)
            && self.session_id().is_none_or(|id| !id.is_empty())
            && self.foreground_launch().is_none_or(|launch| {
                launch.len() == 64 && launch.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationReport {
    Snapshot(Vec<PaneObservation>),
    PaneUpdated(PaneObservation),
    PaneRemoved(String),
    NativeWindowClosed(String),
    ContinuityLost,
}

impl ObservationReport {
    fn is_valid(&self) -> bool {
        match self {
            Self::Snapshot(panes) => {
                let mut ids = HashSet::with_capacity(panes.len());
                panes
                    .iter()
                    .all(|pane| pane.is_valid() && ids.insert(&pane.pane_id))
            }
            Self::PaneUpdated(pane) => pane.is_valid(),
            Self::PaneRemoved(pane_id) => !pane_id.is_empty(),
            Self::NativeWindowClosed(window) => !window.is_empty() && window.len() <= 256,
            Self::ContinuityLost => true,
        }
    }
}

/// Outcome of applying an observation report to a Node's view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReportOutcome {
    Accepted,
    SnapshotRequired,
    /// The report belongs to a different or inactive connection.
    WrongConnection,
    /// A newer sequence has already been processed.
    Superseded,
    /// The current sequence was retried with a different report.
    ConflictingSequence,
    InvalidReport,
}

/// Opaque revision scoped to a Node and pane. Compare for equality.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingRevision {
    generation: String,
    sequence: u64,
}

impl BindingRevision {
    /// Return an opaque value that can be compared with a confirmed observation.
    pub fn opaque_token(&self) -> String {
        use sha2::{Digest as _, Sha256};

        let mut digest = Sha256::new();
        digest.update(self.generation.as_bytes());
        digest.update(self.sequence.to_be_bytes());
        hex::encode(digest.finalize())
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct ProjectedPane {
    pub observation: PaneObservation,
    pub revision: BindingRevision,
    pub received_at: SystemTime,
    pub received_tick: Instant,
}

/// Whether this projection can supply current evidence for a pane.
#[derive(Debug, Eq, PartialEq)]
pub enum PaneView<'a> {
    Current(&'a ProjectedPane),
    Stale(&'a ProjectedPane),
    Unavailable,
}

struct LastReport {
    sequence: u64,
    report: ObservationReport,
    outcome: ReportOutcome,
    preserves_independent_revisions: bool,
    window_loss_reconciled: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum WindowLossSeatRead<'a> {
    Skipped,
    Unavailable,
    Read {
        revision: u64,
        windows: &'a HashSet<String>,
    },
}

/// A Node's observation state, owned by the server connection registry.
pub struct ObservationProjection {
    node_id: String,
    generation: String,
    active: bool,
    current: bool,
    last: Option<LastReport>,
    panes: HashMap<String, ProjectedPane>,
    snapshot_windows: HashSet<String>,
    window_notices: HashMap<String, (u64, bool)>,
    native_windows: HashSet<String>,
    native_loss_retries: HashSet<String>,
    window_loss_revision: u64,
    foreground_history: VecDeque<(SeatBinding, String)>,
}

impl ObservationProjection {
    /// Start a view using identities supplied by the server connection registry.
    pub fn new(node_id: &str, generation: &str) -> Self {
        Self {
            node_id: node_id.to_owned(),
            generation: generation.to_owned(),
            active: true,
            current: false,
            last: None,
            panes: HashMap::new(),
            snapshot_windows: HashSet::new(),
            window_notices: HashMap::new(),
            native_windows: HashSet::new(),
            native_loss_retries: HashSet::new(),
            window_loss_revision: 0,
            foreground_history: VecDeque::new(),
        }
    }

    /// Install a newly issued generation for this Node after authentication.
    pub fn reconnect(&mut self, generation: &str) {
        if generation != self.generation {
            self.generation = generation.to_owned();
            self.active = true;
            self.current = false;
            self.last = None;
            self.foreground_history.clear();
            self.clear_window_history();
        }
    }

    /// Fence the generation when its lease expires.
    pub fn expire(&mut self, generation: &str) {
        if generation == self.generation {
            self.active = false;
            self.current = false;
            self.clear_window_history();
        }
    }

    pub fn pane(&self, pane_id: &str) -> PaneView<'_> {
        match self.panes.get(pane_id) {
            Some(pane) if self.current => PaneView::Current(pane),
            Some(pane) => PaneView::Stale(pane),
            None => PaneView::Unavailable,
        }
    }

    pub(crate) fn panes(&self) -> impl Iterator<Item = &ProjectedPane> {
        self.panes.values()
    }

    pub(crate) fn is_current(&self) -> bool {
        self.current
    }

    fn clear_window_history(&mut self) {
        self.snapshot_windows.clear();
        self.window_notices.clear();
        self.native_windows.clear();
        self.native_loss_retries.clear();
    }

    /// Compare complete views. Keep the latest visible windows so a newly
    /// seated window can qualify at its next disappearance; retain older
    /// missing windows only while they still have a seat.
    pub(crate) fn snapshot_may_lose_window<'a>(
        &self,
        present: impl Iterator<Item = &'a str>,
    ) -> bool {
        if self.has_pending_native_loss() {
            return true;
        }
        if self.snapshot_windows.is_empty() {
            return false;
        }
        let present: HashSet<_> = present.collect();
        self.snapshot_windows
            .iter()
            .any(|window| !present.contains(window.as_str()))
    }

    pub(crate) fn has_pending_native_loss(&self) -> bool {
        !self.native_loss_retries.is_empty()
    }

    pub(crate) fn native_loss_retry_sequence(&self) -> Option<u64> {
        let sequence = self.last.as_ref()?.sequence;
        (self.current && self.has_pending_native_loss()).then_some(sequence)
    }

    pub(crate) fn window_loss_revision(&self) -> u64 {
        self.window_loss_revision
    }

    fn current_window_loss_seats<'a>(
        &self,
        seats: WindowLossSeatRead<'a>,
    ) -> Option<&'a HashSet<String>> {
        // A write can return a candidate without changing the observation sequence.
        match seats {
            WindowLossSeatRead::Read { revision, windows }
                if revision == self.window_loss_revision =>
            {
                Some(windows)
            }
            _ => None,
        }
    }

    pub(crate) fn retry_native_window_losses(
        &mut self,
        sequence: u64,
        seated: WindowLossSeatRead<'_>,
    ) -> Option<(u64, Vec<String>)> {
        // The seating read cannot account for closures from a newer view.
        if self.native_loss_retry_sequence() != Some(sequence) {
            return None;
        }
        let seated = self.current_window_loss_seats(seated)?;
        let present = self
            .panes()
            .filter_map(|pane| pane.observation.window_id.clone())
            .collect();
        let windows = self.reserve_native_window_losses(sequence, seated, &present);
        (!windows.is_empty()).then_some((sequence, windows))
    }

    fn reserve_native_window_losses(
        &mut self,
        sequence: u64,
        seated: &HashSet<String>,
        present: &HashSet<String>,
    ) -> Vec<String> {
        self.native_loss_retries
            .drain()
            .filter(|window| seated.contains(window) && !present.contains(window))
            .inspect(|window| {
                self.window_notices.insert(window.clone(), (sequence, true));
            })
            .collect()
    }

    /// Compare complete views, including any native closures that still need a seat check.
    pub(crate) fn reconcile_window_report(
        &mut self,
        sequence: u64,
        seat_read: WindowLossSeatRead<'_>,
    ) -> Vec<String> {
        let current_seats = self.current_window_loss_seats(seat_read);
        let Some(last) = self
            .last
            .as_mut()
            .filter(|last| last.sequence == sequence && !last.window_loss_reconciled)
        else {
            return Vec::new();
        };
        if let ObservationReport::NativeWindowClosed(window) = &last.report {
            // This read answers only the new closure, not earlier retries.
            let seated = match seat_read {
                WindowLossSeatRead::Read { windows, .. } => Some(windows),
                _ => None,
            };
            last.window_loss_reconciled = seated.is_some();
            let window = window.clone();
            if seated.is_some_and(|seats| seats.contains(&window))
                && self.window_still_absent(sequence, &window) == Some(true)
            {
                return vec![window];
            }
            self.finish_window_loss(sequence, &window, seated.is_none());
            return Vec::new();
        }
        if !matches!(last.report, ObservationReport::Snapshot(_)) {
            return Vec::new();
        }
        // A retransmitted snapshot can recover an unavailable or stale seat read.
        last.window_loss_reconciled = current_seats.is_some();
        let present: HashSet<_> = self
            .panes()
            .filter_map(|pane| pane.observation.window_id.clone())
            .collect();
        let Some(seated) = current_seats else {
            if !matches!(seat_read, WindowLossSeatRead::Unavailable) {
                self.snapshot_windows.extend(present);
            }
            return Vec::new();
        };
        // An in-flight notice owns its reservation until its writer finishes.
        // Keep its baseline as well so an adapter notice can retry on failure.
        self.snapshot_windows
            .retain(|window| seated.contains(window) || self.window_notices.contains_key(window));
        let mut absent = self.reserve_native_window_losses(sequence, seated, &present);
        if self.panes().all(|pane| !pane.observation.may_hide_window()) {
            absent.extend(
                self.snapshot_windows
                    .difference(&present)
                    .filter(|window| !self.native_windows.contains(*window))
                    .filter_map(|window| {
                        let std::collections::hash_map::Entry::Vacant(entry) =
                            self.window_notices.entry(window.clone())
                        else {
                            return None;
                        };
                        entry.insert((sequence, false));
                        Some(window.clone())
                    }),
            );
        }
        self.snapshot_windows.extend(present);
        absent
    }

    /// None means a pane still needs an identity within the same observation view.
    pub(crate) fn window_still_absent(&self, sequence: u64, window: &str) -> Option<bool> {
        let Some(&(reported, native)) = self.window_notices.get(window) else {
            return Some(false);
        };
        if !self.current
            || reported != sequence
            || self
                .panes()
                .any(|pane| pane.observation.window_id.as_deref() == Some(window))
        {
            return Some(false);
        }
        (native || self.panes().all(|pane| !pane.observation.may_hide_window())).then_some(true)
    }

    pub(crate) fn finish_window_loss(&mut self, sequence: u64, window: &str, keep_candidate: bool) {
        if let Some(&(reported, native)) = self.window_notices.get(window)
            && reported == sequence
        {
            self.window_notices.remove(window);
            if keep_candidate {
                self.window_loss_revision = self.window_loss_revision.wrapping_add(1);
            }
            if keep_candidate && native {
                self.native_loss_retries.insert(window.to_owned());
            } else if !keep_candidate {
                self.snapshot_windows.remove(window);
            }
        }
    }

    pub(crate) fn input_observation_pending(&self, pane_id: &str) -> bool {
        !matches!(self.pane(pane_id), PaneView::Current(pane)
            if pane.observation.owned_launch.is_some()
                || pane.observation.can_seat_or_deliver())
    }

    /// Whether the current layout positively identifies a different Task destination.
    pub(crate) fn task_destination_changed(&self, destination: &SeatBinding) -> bool {
        if !self.is_current() || self.node_id != destination.node_id {
            return false;
        }
        let pane = if let Some(window) = &destination.window_id {
            let mut matching = self
                .panes()
                .filter(|pane| pane.observation.window_id.as_ref() == Some(window));
            match (matching.next(), matching.next()) {
                (Some(pane), None) => pane,
                _ => return false,
            }
        } else {
            let PaneView::Current(pane) = self.pane(&destination.pane_id) else {
                return false;
            };
            pane
        };
        let observation = &pane.observation;
        let different_pane = observation.pane_id != destination.pane_id;
        if let Some(launch) = observation.owned_codex() {
            return different_pane || launch.session() != destination.session_id;
        }
        observation.can_seat_or_deliver()
            && observation.session.as_ref().is_some_and(|session| {
                different_pane || session.session_id != destination.session_id
            })
    }

    /// Resolve a fresh binding for the expected Node, pane and session.
    pub(crate) fn current_binding_revision(
        &self,
        node_id: &str,
        pane_id: &str,
        session_id: &str,
    ) -> Option<&BindingRevision> {
        if node_id != self.node_id || session_id.is_empty() {
            return None;
        }
        match self.pane(pane_id) {
            PaneView::Current(pane)
                if pane
                    .observation
                    .session
                    .as_ref()
                    .is_some_and(|session| session.session_id == session_id) =>
            {
                Some(&pane.revision)
            }
            _ => None,
        }
    }

    pub(crate) fn current_seating_binding_revision(
        &self,
        binding: &SeatBinding,
    ) -> Option<&BindingRevision> {
        if self.node_id != binding.node_id {
            return None;
        }
        if let PaneView::Current(pane) = self.pane(&binding.pane_id)
            && pane
                .observation
                .owned_codex()
                .is_some_and(|launch| launch.session() == binding.session_id)
        {
            return Some(&pane.revision);
        }
        self.current_input_binding_revision(&binding.node_id, &binding.pane_id, &binding.session_id)
    }

    pub(crate) fn current_input_binding_revision(
        &self,
        node_id: &str,
        pane_id: &str,
        session_id: &str,
    ) -> Option<&BindingRevision> {
        let PaneView::Current(pane) = self.pane(pane_id) else {
            return None;
        };
        pane.observation
            .can_seat_or_deliver()
            .then(|| self.current_binding_revision(node_id, pane_id, session_id))
            .flatten()
    }

    /// Apply an ordered report. The caller obtains the Node from authentication.
    pub fn report(
        &mut self,
        authenticated_node: &str,
        generation: &str,
        sequence: u64,
        report: ObservationReport,
    ) -> ReportOutcome {
        self.report_at(
            authenticated_node,
            generation,
            sequence,
            report,
            SystemTime::now(),
            Instant::now(),
        )
    }

    fn report_at(
        &mut self,
        authenticated_node: &str,
        generation: &str,
        sequence: u64,
        report: ObservationReport,
        received_at: SystemTime,
        received_tick: Instant,
    ) -> ReportOutcome {
        if !self.active || authenticated_node != self.node_id || generation != self.generation {
            return ReportOutcome::WrongConnection;
        }
        if let Some(last) = &self.last {
            if sequence < last.sequence {
                return ReportOutcome::Superseded;
            }
            if sequence == last.sequence {
                return if report == last.report {
                    last.outcome
                } else {
                    ReportOutcome::ConflictingSequence
                };
            }
        }
        if sequence == 0 || !report.is_valid() {
            return ReportOutcome::InvalidReport;
        }
        let is_snapshot = matches!(report, ObservationReport::Snapshot(_));
        if self.last.is_none() && (sequence != 1 || !is_snapshot) {
            return ReportOutcome::SnapshotRequired;
        }

        let has_sequence_gap = self.current
            && self
                .last
                .as_ref()
                .is_some_and(|last| last.sequence.checked_add(1) != Some(sequence));
        let preserves_independent_revisions = self.current
            && !has_sequence_gap
            && matches!(report, ObservationReport::ContinuityLost);
        let outcome = if has_sequence_gap {
            self.current = false;
            self.clear_window_history();
            ReportOutcome::SnapshotRequired
        } else {
            self.apply(sequence, &report, received_at, received_tick)
        };
        self.last = Some(LastReport {
            sequence,
            report,
            outcome,
            preserves_independent_revisions,
            window_loss_reconciled: false,
        });
        outcome
    }

    fn apply(
        &mut self,
        sequence: u64,
        report: &ObservationReport,
        received_at: SystemTime,
        received_tick: Instant,
    ) -> ReportOutcome {
        match report {
            ObservationReport::Snapshot(panes) => {
                if !self.current {
                    self.clear_window_history();
                }
                self.panes = panes
                    .iter()
                    .map(|pane| {
                        (
                            pane.pane_id.clone(),
                            self.project(pane, sequence, received_at, received_tick),
                        )
                    })
                    .collect();
                self.current = true;
            }
            ObservationReport::PaneUpdated(pane) if self.current => {
                self.panes.insert(
                    pane.pane_id.clone(),
                    self.project(pane, sequence, received_at, received_tick),
                );
            }
            ObservationReport::PaneRemoved(pane_id) if self.current => {
                self.panes.remove(pane_id);
            }
            ObservationReport::NativeWindowClosed(window) if self.current => {
                if self.native_windows.remove(window)
                    && self.panes.get(window).is_none_or(|pane| {
                        pane.observation.target_kind == ObservedTargetKind::NativeTerminal
                    })
                {
                    self.panes.remove(window);
                    self.snapshot_windows.remove(window);
                    self.window_notices.insert(window.clone(), (sequence, true));
                }
            }
            ObservationReport::ContinuityLost => {
                self.current = false;
                self.clear_window_history();
                return ReportOutcome::SnapshotRequired;
            }
            ObservationReport::PaneUpdated(_)
            | ObservationReport::PaneRemoved(_)
            | ObservationReport::NativeWindowClosed(_) => {
                return ReportOutcome::SnapshotRequired;
            }
        }
        let changed = match report {
            ObservationReport::Snapshot(panes) => panes.as_slice(),
            ObservationReport::PaneUpdated(pane) => std::slice::from_ref(pane),
            _ => &[],
        };
        for pane in changed {
            // A later sighting invalidates a queued notice, even if another
            // removal delta arrives before that notice gets the writer.
            if let Some(window) = &pane.window_id {
                self.window_notices.remove(window);
                self.native_loss_retries.remove(window);
                if pane.target_kind == ObservedTargetKind::NativeTerminal && pane.pane_id == *window
                {
                    self.native_windows.insert(window.clone());
                } else if pane.target_kind == ObservedTargetKind::Adapter {
                    self.native_windows.remove(window);
                }
            }
            if let Some(launch) = pane.foreground_launch()
                && let Some(session) = pane.session_id()
                && pane.can_seat_or_deliver()
            {
                let entry = (
                    SeatBinding {
                        window_id: None,
                        node_id: self.node_id.clone(),
                        pane_id: pane.pane_id.clone(),
                        session_id: session.into(),
                    },
                    launch.into(),
                );
                if let Some(index) = self
                    .foreground_history
                    .iter()
                    .position(|seen| seen == &entry)
                {
                    self.foreground_history.remove(index);
                } else if self.foreground_history.len() == 512 {
                    self.foreground_history.pop_front();
                }
                self.foreground_history.push_back(entry);
            }
        }
        ReportOutcome::Accepted
    }

    pub(crate) fn observed_foreground(
        &self,
        candidate: &SeatBinding,
        launch: &str,
    ) -> Option<&SeatBinding> {
        self.foreground_history
            .iter()
            .find_map(|(binding, observed_launch)| {
                (binding == candidate && observed_launch == launch).then_some(binding)
            })
    }

    fn project(
        &self,
        pane: &PaneObservation,
        sequence: u64,
        received_at: SystemTime,
        received_tick: Instant,
    ) -> ProjectedPane {
        // The fresh snapshot re-verifies independent launches after a terminal
        // gap. Keep their revision only when that verification still matches.
        let refreshing_terminal_gap = pane.is_independent_launch()
            && self.last.as_ref().is_some_and(|last| {
                last.preserves_independent_revisions
                    && last.sequence.checked_add(1) == Some(sequence)
            });
        let matching_binding = self.panes.get(&pane.pane_id).filter(|previous| {
            (self.current || refreshing_terminal_gap)
                && previous.revision.generation == self.generation
                && previous.observation.target_kind == pane.target_kind
                && previous.observation.session_id() == pane.session_id()
                && previous.observation.window_id == pane.window_id
                && previous.observation.foreground_launch() == pane.foreground_launch()
                && previous.observation.owned_launch == pane.owned_launch
        });
        let revision = matching_binding.map_or_else(
            || BindingRevision {
                generation: self.generation.clone(),
                sequence,
            },
            |previous| previous.revision.clone(),
        );
        ProjectedPane {
            observation: pane.clone(),
            revision,
            received_at,
            received_tick,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl ObservationProjection {
        fn reconcile_window_report_with_seats(
            &mut self,
            sequence: u64,
            seated: Option<&HashSet<String>>,
        ) -> Vec<String> {
            let read = seated.map_or(WindowLossSeatRead::Unavailable, |windows| {
                WindowLossSeatRead::Read {
                    revision: self.window_loss_revision(),
                    windows,
                }
            });
            self.reconcile_window_report(sequence, read)
        }
    }

    const NODE: &str = "node-a";
    const GENERATION: &str = "generation-a";
    const PANE: &str = "pane-a";
    const SESSION: &str = "session-a";

    fn observed_pane(session_id: &str) -> PaneObservation {
        PaneObservation {
            alternate_target_id: None,
            target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
            pane_id: PANE.into(),
            window_id: None,
            workspace_id: None,
            label: None,
            owned_launch: None,
            window_seatable: false,
            session: Some(SessionObservation {
                ended_windows: None,
                window_rebind_verified: false,
                continuity_only: false,
                foreground_launch: None,
                session_id: session_id.into(),
                agent_runtime_id: None,
                activity: None,
            }),
        }
    }

    fn current_projection() -> ObservationProjection {
        let mut projection = ObservationProjection::new(NODE, GENERATION);
        assert_eq!(
            projection.report(
                NODE,
                GENERATION,
                1,
                ObservationReport::Snapshot(vec![observed_pane(SESSION)]),
            ),
            ReportOutcome::Accepted
        );
        projection
    }

    #[test]
    fn task_destination_change_requires_positive_current_evidence() {
        let binding = SeatBinding {
            node_id: NODE.into(),
            pane_id: PANE.into(),
            session_id: SESSION.into(),
            window_id: Some("window".into()),
        };
        let mut projection = ObservationProjection::new(NODE, GENERATION);
        let mut pane = observed_pane(SESSION);
        pane.window_id = binding.window_id.clone();
        let mut missing = pane.clone();
        missing.session = None;
        let mut changed = observed_pane("new-session");
        changed.window_id = binding.window_id.clone();

        for (sequence, panes, displaced) in [
            (1, vec![pane], false),
            (2, vec![missing], false),
            (3, Vec::new(), false),
            (4, vec![changed], true),
        ] {
            assert_eq!(
                projection.report(
                    NODE,
                    GENERATION,
                    sequence,
                    ObservationReport::Snapshot(panes)
                ),
                ReportOutcome::Accepted
            );
            assert_eq!(projection.task_destination_changed(&binding), displaced);
        }
        assert_eq!(
            projection.report(NODE, GENERATION, 5, ObservationReport::ContinuityLost),
            ReportOutcome::SnapshotRequired
        );
        assert!(!projection.task_destination_changed(&binding));
    }

    #[test]
    fn independent_launch_keeps_its_revision_only_after_a_contiguous_terminal_gap() {
        let launch = OwnedLaunch {
            id: "a".repeat(32),
            provider: OwnedProvider::Codex,
            task_delivery_supported: true,
            message_delivery_supported: false,
            ended_launch_id: None,
        };
        let pane_id = format!("{NATIVE_LAUNCH_TARGET_PREFIX}{}", launch.id);
        let binding = SeatBinding {
            node_id: NODE.into(),
            pane_id: pane_id.clone(),
            session_id: launch.session(),
            window_id: None,
        };
        let pane = PaneObservation {
            alternate_target_id: None,
            target_kind: azami_protocol::azami::v1::ObservedTargetKind::IndependentLaunch,
            pane_id,
            session: None,
            owned_launch: Some(Box::new(launch)),
            ..observed_pane(SESSION)
        };

        for (losses, preserves_revision) in
            [(&[2][..], true), (&[3][..], false), (&[2, 3][..], false)]
        {
            let mut projection = ObservationProjection::new(NODE, GENERATION);
            let snapshot = ObservationReport::Snapshot(vec![pane.clone()]);
            assert_eq!(
                projection.report(NODE, GENERATION, 1, snapshot.clone()),
                ReportOutcome::Accepted
            );
            let original = projection
                .current_seating_binding_revision(&binding)
                .unwrap()
                .clone();

            for &sequence in losses {
                assert_eq!(
                    projection.report(
                        NODE,
                        GENERATION,
                        sequence,
                        ObservationReport::ContinuityLost
                    ),
                    ReportOutcome::SnapshotRequired
                );
                assert_eq!(projection.current_seating_binding_revision(&binding), None);
            }

            let restored_sequence = losses.last().unwrap() + 1;
            assert_eq!(
                projection.report(NODE, GENERATION, restored_sequence, snapshot),
                ReportOutcome::Accepted
            );
            let restored = projection
                .current_seating_binding_revision(&binding)
                .unwrap();
            assert_eq!(restored == &original, preserves_revision, "{losses:?}");
        }
    }

    #[test]
    fn a_missing_pane_is_pending_until_a_conversation_is_observed() {
        let mut projection = current_projection();
        assert!(!projection.input_observation_pending(PANE));
        projection.report(NODE, GENERATION, 2, ObservationReport::Snapshot(vec![]));
        assert!(projection.input_observation_pending(PANE));
        projection.report(
            NODE,
            GENERATION,
            3,
            ObservationReport::Snapshot(vec![observed_pane("another-session")]),
        );
        assert!(!projection.input_observation_pending(PANE));
        assert!(
            projection
                .current_input_binding_revision(NODE, PANE, SESSION)
                .is_none()
        );
    }

    #[test]
    fn only_current_native_hangup_qualifies_as_window_loss() {
        let mut projection = ObservationProjection::new(NODE, GENERATION);
        let window = "verified-native-window";
        let seated = HashSet::from([window.to_owned()]);
        let mut pane = observed_pane(SESSION);
        pane.target_kind = ObservedTargetKind::NativeTerminal;
        pane.pane_id = window.into();
        pane.window_id = Some(window.into());
        let mut push = |sequence, report| {
            let outcome = projection.report(NODE, GENERATION, sequence, report);
            (
                outcome,
                projection.reconcile_window_report_with_seats(sequence, Some(&seated)),
            )
        };
        assert_eq!(
            push(1, ObservationReport::Snapshot(vec![pane.clone()])),
            (ReportOutcome::Accepted, vec![])
        );
        // A conversation disappearing or a new layout is insufficient.
        assert_eq!(
            push(2, ObservationReport::PaneRemoved(window.into())),
            (ReportOutcome::Accepted, vec![])
        );
        assert_eq!(
            push(3, ObservationReport::Snapshot(vec![])),
            (ReportOutcome::Accepted, vec![])
        );
        assert_eq!(
            push(4, ObservationReport::ContinuityLost),
            (ReportOutcome::SnapshotRequired, vec![])
        );
        assert_eq!(
            push(5, ObservationReport::Snapshot(vec![])),
            (ReportOutcome::Accepted, vec![])
        );
        assert_eq!(
            push(6, ObservationReport::NativeWindowClosed(window.into())),
            (ReportOutcome::Accepted, vec![])
        );
        assert_eq!(
            push(7, ObservationReport::PaneUpdated(pane)),
            (ReportOutcome::Accepted, vec![])
        );
        assert_eq!(
            push(8, ObservationReport::NativeWindowClosed(window.into())),
            (ReportOutcome::Accepted, vec![window.into()])
        );
        assert_eq!(projection.window_still_absent(8, window), Some(true));
        projection.finish_window_loss(8, window, true);
        assert_eq!(
            projection.report(NODE, GENERATION, 9, ObservationReport::Snapshot(vec![])),
            ReportOutcome::Accepted,
        );
        assert_eq!(
            projection.reconcile_window_report_with_seats(9, Some(&seated)),
            vec![window]
        );
        assert_eq!(projection.window_still_absent(9, window), Some(true));
        projection.finish_window_loss(9, window, false);
        assert!(
            projection
                .reconcile_window_report_with_seats(9, Some(&seated))
                .is_empty()
        );
    }

    #[test]
    fn native_close_does_not_withdraw_an_adapter_target_with_a_native_looking_id() {
        let mut projection = ObservationProjection::new(NODE, GENERATION);
        let window = "tty:adapter-window";
        let mut pane = observed_pane(SESSION);
        pane.pane_id = window.into();
        pane.window_id = Some(window.into());
        let seated = HashSet::from([window.to_string()]);
        assert_eq!(
            projection.report(NODE, GENERATION, 1, ObservationReport::Snapshot(vec![pane])),
            ReportOutcome::Accepted
        );
        assert!(
            projection
                .reconcile_window_report_with_seats(1, Some(&seated))
                .is_empty()
        );
        assert_eq!(
            projection.report(
                NODE,
                GENERATION,
                2,
                ObservationReport::NativeWindowClosed(window.into())
            ),
            ReportOutcome::Accepted
        );
        assert!(matches!(projection.pane(window), PaneView::Current(_)));
        assert!(
            projection
                .reconcile_window_report_with_seats(2, Some(&seated))
                .is_empty()
        );
        assert_eq!(
            projection.report(NODE, GENERATION, 3, ObservationReport::Snapshot(vec![])),
            ReportOutcome::Accepted
        );
        assert_eq!(
            projection.reconcile_window_report_with_seats(3, Some(&seated)),
            [window]
        );
    }

    #[test]
    fn a_native_close_with_unavailable_seats_waits_for_a_snapshot_or_a_new_sighting() {
        let mut projection = ObservationProjection::new(NODE, GENERATION);
        let window = "tty:boot:8801:a:44";
        let other = "tty:boot:8802:b:55";
        let native = |window: &str| {
            let mut pane = observed_pane(SESSION);
            pane.target_kind = ObservedTargetKind::NativeTerminal;
            pane.pane_id = window.into();
            pane.window_id = Some(window.into());
            pane
        };
        let seated = HashSet::from([window.to_owned(), other.to_owned()]);
        let mut advance = |sequence, report, seats| {
            assert_eq!(
                projection.report(NODE, GENERATION, sequence, report),
                ReportOutcome::Accepted
            );
            projection.reconcile_window_report_with_seats(sequence, seats)
        };
        assert!(
            advance(
                1,
                ObservationReport::Snapshot(vec![native(window), native(other)]),
                Some(&seated)
            )
            .is_empty()
        );
        assert!(
            advance(
                2,
                ObservationReport::NativeWindowClosed(window.into()),
                None
            )
            .is_empty()
        );
        assert_eq!(
            advance(
                3,
                ObservationReport::NativeWindowClosed(other.into()),
                Some(&seated)
            ),
            [other]
        );
        assert!(
            advance(
                4,
                ObservationReport::PaneUpdated(native(window)),
                Some(&seated)
            )
            .is_empty()
        );
        assert!(
            advance(
                5,
                ObservationReport::PaneRemoved(window.into()),
                Some(&seated)
            )
            .is_empty()
        );
        assert!(advance(6, ObservationReport::Snapshot(vec![]), Some(&seated)).is_empty());
    }

    #[test]
    fn a_window_loss_stays_pending_if_a_pane_becomes_unidentified_before_the_write() {
        let mut projection = ObservationProjection::new(NODE, GENERATION);
        let mut lost = observed_pane(SESSION);
        lost.window_id = Some("lost-window".into());
        let mut other = observed_pane("other-session");
        other.pane_id = "other-pane".into();
        other.window_id = Some("other-window".into());
        let advance = |projection: &mut ObservationProjection, sequence, report| {
            assert_eq!(
                projection.report(NODE, GENERATION, sequence, report),
                ReportOutcome::Accepted
            );
        };
        advance(
            &mut projection,
            1,
            ObservationReport::Snapshot(vec![lost, other.clone()]),
        );
        let seated = HashSet::from(["lost-window".into()]);
        assert!(!projection.snapshot_may_lose_window(std::iter::empty()));
        assert!(
            projection
                .reconcile_window_report_with_seats(1, Some(&seated))
                .is_empty()
        );
        assert!(!projection.snapshot_may_lose_window(["lost-window", "other-window"].into_iter()));
        assert!(projection.snapshot_may_lose_window(["different-window"].into_iter()));
        advance(
            &mut projection,
            2,
            ObservationReport::Snapshot(vec![other.clone()]),
        );
        assert_eq!(
            projection.reconcile_window_report_with_seats(2, Some(&seated)),
            ["lost-window"]
        );

        let mut unidentified = other.clone();
        unidentified.window_id = None;
        advance(
            &mut projection,
            3,
            ObservationReport::PaneUpdated(unidentified),
        );
        assert_eq!(projection.window_still_absent(2, "lost-window"), None);
        projection.finish_window_loss(2, "lost-window", true);
        advance(
            &mut projection,
            4,
            ObservationReport::Snapshot(vec![other.clone()]),
        );
        assert_eq!(
            projection.reconcile_window_report_with_seats(4, Some(&seated)),
            ["lost-window"]
        );
        assert_eq!(projection.window_still_absent(4, "lost-window"), Some(true));

        // A later sighting invalidates the earlier decision even when a
        // removal arrives before the next complete snapshot.
        let mut seen_again = observed_pane(SESSION);
        seen_again.window_id = Some("lost-window".into());
        let pane = seen_again.pane_id.clone();
        advance(
            &mut projection,
            5,
            ObservationReport::PaneUpdated(seen_again),
        );
        advance(&mut projection, 6, ObservationReport::PaneRemoved(pane));
        assert_eq!(
            projection.window_still_absent(4, "lost-window"),
            Some(false)
        );
        advance(
            &mut projection,
            7,
            ObservationReport::Snapshot(vec![other.clone()]),
        );
        assert_eq!(
            projection.reconcile_window_report_with_seats(7, Some(&seated)),
            ["lost-window"]
        );
        projection.finish_window_loss(4, "lost-window", false);
        assert_eq!(projection.window_still_absent(7, "lost-window"), Some(true));
        projection.finish_window_loss(7, "lost-window", false);
        advance(&mut projection, 8, ObservationReport::Snapshot(vec![other]));
        assert!(
            projection
                .reconcile_window_report_with_seats(8, Some(&seated))
                .is_empty()
        );
    }

    #[test]
    fn a_window_loss_retry_waits_for_a_new_observation() {
        let mut projection = ObservationProjection::new(NODE, GENERATION);
        let window = "lost-window";
        let seated = HashSet::from([window.to_owned()]);
        let mut pane = observed_pane(SESSION);
        pane.window_id = Some(window.into());
        projection.report(NODE, GENERATION, 1, ObservationReport::Snapshot(vec![pane]));
        assert!(
            projection
                .reconcile_window_report_with_seats(1, Some(&seated))
                .is_empty()
        );

        for sequence in [2, 3, 4] {
            let report = ObservationReport::Snapshot(vec![]);
            assert_eq!(
                projection.report(NODE, GENERATION, sequence, report.clone()),
                ReportOutcome::Accepted
            );
            assert_eq!(
                projection.reconcile_window_report_with_seats(sequence, Some(&seated)),
                [window]
            );
            projection.finish_window_loss(sequence, window, sequence != 4);
            assert_eq!(
                projection.report(NODE, GENERATION, sequence, report),
                ReportOutcome::Accepted
            );
            assert!(
                projection
                    .reconcile_window_report_with_seats(sequence, Some(&seated))
                    .is_empty(),
                "repeating an accepted observation must not start another notice write"
            );
        }
        projection.report(NODE, GENERATION, 5, ObservationReport::Snapshot(vec![]));
        assert!(
            projection
                .reconcile_window_report_with_seats(5, Some(&seated))
                .is_empty()
        );
    }

    #[test]
    fn unidentified_panes_retain_only_seated_missing_windows() {
        let mut projection = current_projection();
        let mut seated_pane = observed_pane(SESSION);
        seated_pane.window_id = Some("seated".into());
        let mut unidentified = observed_pane("another");
        unidentified.pane_id = "unidentified".into();
        let seats = HashSet::from(["seated".into()]);
        let snapshot = |projection: &mut ObservationProjection, sequence, panes| {
            assert_eq!(
                projection.report(
                    NODE,
                    GENERATION,
                    sequence,
                    ObservationReport::Snapshot(panes)
                ),
                ReportOutcome::Accepted
            );
            projection.reconcile_window_report_with_seats(sequence, Some(&seats))
        };
        assert!(snapshot(&mut projection, 2, vec![seated_pane, unidentified.clone()]).is_empty());
        for index in 0..200 {
            let mut transient = observed_pane("transient");
            transient.window_id = Some(format!("unseated-{index}"));
            assert!(
                snapshot(
                    &mut projection,
                    3 + index,
                    vec![transient, unidentified.clone()]
                )
                .is_empty()
            );
        }
        assert_eq!(projection.snapshot_windows.len(), 2);
        unidentified.window_id = Some("known".into());
        assert_eq!(
            snapshot(&mut projection, 203, vec![unidentified]),
            ["seated"]
        );
    }

    #[test]
    fn continuation_anchor_requires_a_foreground_observation_of_the_exact_launch() {
        let mut projection = current_projection();
        let mut anchor = SeatBinding {
            window_id: None,
            node_id: NODE.into(),
            pane_id: PANE.into(),
            session_id: SESSION.into(),
        };
        let mut foreground = observed_pane(SESSION);
        foreground.session.as_mut().unwrap().foreground_launch = Some("a".repeat(64));
        projection.report(
            NODE,
            GENERATION,
            2,
            ObservationReport::PaneUpdated(foreground),
        );
        projection.report(
            NODE,
            GENERATION,
            3,
            ObservationReport::PaneUpdated(observed_pane("unrelated")),
        );
        assert_eq!(
            projection.observed_foreground(&anchor, &"a".repeat(64)),
            Some(&anchor)
        );
        assert_eq!(
            projection.observed_foreground(&anchor, &"b".repeat(64)),
            None
        );
        anchor.session_id = "unrelated".into();
        assert_eq!(
            projection.observed_foreground(&anchor, &"a".repeat(64)),
            None
        );
        anchor.session_id = SESSION.into();
        projection.reconnect("new-generation");
        assert_eq!(
            projection.observed_foreground(&anchor, &"a".repeat(64)),
            None
        );
    }

    #[test]
    fn activity_updates_publish_without_changing_the_binding_revision() {
        let mut projection = current_projection();
        let revision = projection
            .current_binding_revision(NODE, PANE, SESSION)
            .unwrap()
            .clone();
        for (sequence, activity) in [(2, Some("idle")), (3, Some("working")), (4, None)] {
            let mut observation = observed_pane(SESSION);
            observation.session.as_mut().unwrap().activity = activity.map(str::to_owned);
            assert_eq!(
                projection.report(
                    NODE,
                    GENERATION,
                    sequence,
                    ObservationReport::PaneUpdated(observation)
                ),
                ReportOutcome::Accepted
            );
            let PaneView::Current(current) = projection.pane(PANE) else {
                panic!("the activity update did not keep a current observation");
            };
            assert_eq!(current.revision, revision);
            assert_eq!(
                current
                    .observation
                    .session
                    .as_ref()
                    .unwrap()
                    .activity
                    .as_deref(),
                activity
            );
        }
    }

    #[test]
    fn alternate_address_does_not_change_the_binding_revision() {
        let mut projection = current_projection();
        let revisions =
            [(2, None), (3, Some("alternate")), (4, None)].map(|(sequence, address)| {
                let mut observation = observed_pane(SESSION);
                observation.window_id = Some("window".into());
                observation.alternate_target_id = address.map(|id| Arc::new(id.to_owned()));
                assert_eq!(
                    projection.report(
                        NODE,
                        GENERATION,
                        sequence,
                        ObservationReport::PaneUpdated(observation)
                    ),
                    ReportOutcome::Accepted
                );
                let PaneView::Current(pane) = projection.pane(PANE) else {
                    panic!("the address update did not keep a current observation");
                };
                assert_eq!(
                    pane.observation
                        .alternate_target_id
                        .as_deref()
                        .map(String::as_str),
                    address
                );
                pane.revision.clone()
            });
        assert_eq!(revisions, std::array::from_fn(|_| revisions[0].clone()));
    }

    #[test]
    fn another_node_cannot_claim_a_binding_or_advance_its_sequence() {
        let mut projection = current_projection();
        let revision = projection
            .current_binding_revision(NODE, PANE, SESSION)
            .unwrap()
            .clone();
        let replacement = ObservationReport::PaneUpdated(observed_pane("session-b"));

        assert_eq!(
            projection.report("node-b", GENERATION, 2, replacement),
            ReportOutcome::WrongConnection
        );
        assert_eq!(
            projection.current_binding_revision("node-b", PANE, SESSION),
            None
        );
        assert_eq!(
            projection.current_binding_revision(NODE, PANE, SESSION),
            Some(&revision)
        );
        assert_eq!(
            projection.report(
                NODE,
                GENERATION,
                2,
                ObservationReport::PaneUpdated(observed_pane(SESSION)),
            ),
            ReportOutcome::Accepted
        );
    }

    #[test]
    fn retrying_a_pane_update_does_not_apply_a_second_change() {
        let mut projection = current_projection();
        let mut pane = observed_pane("session-b");
        pane.label = Some("Test pane".into());
        let update = ObservationReport::PaneUpdated(pane.clone());

        assert_eq!(
            projection.report(NODE, GENERATION, 2, update.clone()),
            ReportOutcome::Accepted
        );
        let revision = projection
            .current_binding_revision(NODE, PANE, "session-b")
            .unwrap()
            .clone();
        assert_eq!(
            projection.report(NODE, GENERATION, 2, update),
            ReportOutcome::Accepted
        );
        assert_eq!(
            projection.report(
                NODE,
                GENERATION,
                2,
                ObservationReport::PaneUpdated(observed_pane(SESSION)),
            ),
            ReportOutcome::ConflictingSequence
        );
        let PaneView::Current(current) = projection.pane(PANE) else {
            panic!("expected the accepted update to remain current");
        };
        assert_eq!(current.observation, pane);
        assert_eq!(current.revision, revision);
        assert_eq!(
            projection.current_binding_revision(NODE, PANE, SESSION),
            None
        );
    }

    #[test]
    fn seating_requires_a_new_revision_after_snapshot_continuity_is_lost() {
        let mut projection = current_projection();
        let initial_snapshot = ObservationReport::Snapshot(vec![observed_pane(SESSION)]);
        let seating_revision = projection
            .current_binding_revision(NODE, PANE, SESSION)
            .unwrap()
            .clone();

        assert_eq!(
            projection.report(NODE, GENERATION, 2, initial_snapshot.clone()),
            ReportOutcome::Accepted
        );
        assert_eq!(
            projection.current_binding_revision(NODE, PANE, SESSION),
            Some(&seating_revision)
        );
        assert_eq!(
            projection.report(NODE, GENERATION, 4, initial_snapshot.clone()),
            ReportOutcome::SnapshotRequired
        );
        assert!(matches!(projection.pane(PANE), PaneView::Stale(_)));
        assert_eq!(
            projection.current_binding_revision(NODE, PANE, SESSION),
            None
        );
        assert_eq!(
            projection.report(NODE, GENERATION, 4, initial_snapshot.clone()),
            ReportOutcome::SnapshotRequired
        );
        assert_eq!(
            projection.report(NODE, GENERATION, 3, initial_snapshot.clone()),
            ReportOutcome::Superseded
        );
        assert_eq!(
            projection.current_binding_revision(NODE, PANE, SESSION),
            None
        );
        assert_eq!(
            projection.report(NODE, GENERATION, 5, initial_snapshot),
            ReportOutcome::Accepted
        );
        let refreshed = projection
            .current_binding_revision(NODE, PANE, SESSION)
            .unwrap();
        assert_ne!(refreshed, &seating_revision);
    }

    #[test]
    fn returning_to_an_observed_session_does_not_restore_its_old_binding_revision() {
        let mut projection = current_projection();
        let observed_before_seating = projection
            .current_binding_revision(NODE, PANE, SESSION)
            .unwrap()
            .clone();

        assert_eq!(
            projection.report(
                NODE,
                GENERATION,
                2,
                ObservationReport::PaneUpdated(observed_pane("session-b")),
            ),
            ReportOutcome::Accepted
        );
        assert_eq!(
            projection.current_binding_revision(NODE, PANE, SESSION),
            None
        );
        assert!(
            projection
                .current_binding_revision(NODE, PANE, "session-b")
                .is_some()
        );

        assert_eq!(
            projection.report(
                NODE,
                GENERATION,
                3,
                ObservationReport::PaneUpdated(observed_pane(SESSION)),
            ),
            ReportOutcome::Accepted
        );
        let returned = projection
            .current_binding_revision(NODE, PANE, SESSION)
            .unwrap();
        assert_ne!(returned, &observed_before_seating);
    }
}

#[cfg(test)]
mod receipt_time_tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn only_accepted_evidence_for_the_pane_refreshes_receipt_time() {
        let mut projection = ObservationProjection::new("node", "generation");
        let tick = Instant::now();
        let wall = UNIX_EPOCH + Duration::from_secs(100);
        let pane = |id: &str| PaneObservation {
            alternate_target_id: None,
            target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
            pane_id: id.into(),
            window_id: None,
            workspace_id: None,
            label: None,
            owned_launch: None,
            window_seatable: false,
            session: None,
        };
        let report = ObservationReport::Snapshot(vec![pane("a"), pane("b")]);
        assert_eq!(
            projection.report_at("node", "generation", 1, report.clone(), wall, tick),
            ReportOutcome::Accepted
        );
        assert_eq!(
            projection.report_at(
                "node",
                "generation",
                1,
                report,
                wall + Duration::from_secs(30),
                tick + Duration::from_secs(30)
            ),
            ReportOutcome::Accepted
        );
        assert_eq!(projection.panes.get("a").unwrap().received_tick, tick);
        assert_eq!(
            projection.report_at(
                "node",
                "generation",
                2,
                ObservationReport::PaneUpdated(pane("b")),
                wall + Duration::from_secs(40),
                tick + Duration::from_secs(40)
            ),
            ReportOutcome::Accepted
        );
        assert_eq!(projection.panes.get("a").unwrap().received_at, wall);
        assert_eq!(
            projection.panes.get("b").unwrap().received_tick,
            tick + Duration::from_secs(40)
        );
        assert_eq!(
            projection.report_at(
                "node",
                "generation",
                4,
                ObservationReport::PaneUpdated(pane("a")),
                wall,
                tick
            ),
            ReportOutcome::SnapshotRequired
        );
        assert!(matches!(projection.pane("a"), PaneView::Stale(_)));
        assert_eq!(projection.panes.get("a").unwrap().received_at, wall);
        let new_tick = tick + Duration::from_secs(50);
        assert_eq!(
            projection.report_at(
                "node",
                "generation",
                5,
                ObservationReport::Snapshot(vec![pane("a")]),
                wall,
                new_tick
            ),
            ReportOutcome::Accepted
        );
        assert_eq!(projection.panes.get("a").unwrap().received_tick, new_tick);
        projection.expire("generation");
        assert!(matches!(projection.pane("a"), PaneView::Stale(_)));
        assert!(matches!(
            ObservationProjection::new("node", "new").pane("a"),
            PaneView::Unavailable
        ));
    }
}
