//! Server state for the pane observations reported by one Node.

use std::collections::{HashMap, HashSet, VecDeque};

use azami_formation::SeatBinding;
use std::time::SystemTime;
use tokio::time::Instant;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionObservation {
    pub session_id: String,
    pub agent_runtime_id: Option<String>,
    pub activity: Option<String>,
    pub continuity_only: bool,
    pub foreground_launch: Option<String>,
}

impl SessionObservation {
    pub(crate) fn is_stock_codex(&self) -> bool {
        self.agent_runtime_id.as_deref() == Some("codex")
            || azami_storage::is_stock_codex_session(&self.session_id)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaneObservation {
    pub pane_id: String,
    pub label: Option<String>,
    pub session: Option<SessionObservation>,
    // Keep owned evidence out of legacy Member credentials and Delivery.
    pub owned_launch: Option<OwnedLaunch>,
}

pub(crate) use azami_protocol::owned_session::OwnedSessionProvider as OwnedProvider;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnedLaunch {
    pub(crate) id: String,
    pub(crate) provider: OwnedProvider,
    pub(crate) task_delivery_supported: bool,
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
            .as_ref()
            .filter(|launch| launch.provider == OwnedProvider::Codex)
    }

    pub(crate) fn can_seat_or_deliver(&self, stock_codex_retired: bool) -> bool {
        self.session.as_ref().is_some_and(|session| {
            !session.continuity_only && (!stock_codex_retired || !session.is_stock_codex())
        })
    }

    fn session_id(&self) -> Option<&str> {
        self.session
            .as_ref()
            .map(|session| session.session_id.as_str())
    }

    pub(crate) fn foreground_launch(&self) -> Option<&str> {
        self.session
            .as_ref()
            .and_then(|session| session.foreground_launch.as_deref())
    }

    fn is_valid(&self) -> bool {
        !self.pane_id.is_empty()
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
}

/// A Node's observation state, owned by the server connection registry.
pub struct ObservationProjection {
    node_id: String,
    generation: String,
    active: bool,
    stock_codex_retired: bool,
    current: bool,
    last: Option<LastReport>,
    panes: HashMap<String, ProjectedPane>,
    foreground_history: VecDeque<(SeatBinding, String)>,
}

impl ObservationProjection {
    /// Start a view using identities supplied by the server connection registry.
    pub fn new(node_id: &str, generation: &str) -> Self {
        Self {
            node_id: node_id.to_owned(),
            generation: generation.to_owned(),
            active: true,
            stock_codex_retired: false,
            current: false,
            last: None,
            panes: HashMap::new(),
            foreground_history: VecDeque::new(),
        }
    }

    pub(crate) fn retire_stock_codex(&mut self) {
        self.stock_codex_retired = true;
    }

    /// Install a newly issued generation for this Node after authentication.
    pub fn reconnect(&mut self, generation: &str) {
        if generation != self.generation {
            self.generation = generation.to_owned();
            self.active = true;
            self.current = false;
            self.last = None;
            self.foreground_history.clear();
        }
    }

    /// Fence the generation when its lease expires.
    pub fn expire(&mut self, generation: &str) {
        if generation == self.generation {
            self.active = false;
            self.current = false;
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

    pub(crate) fn input_observation_pending(&self, pane_id: &str) -> bool {
        !self.current
            || matches!(self.pane(pane_id), PaneView::Current(pane)
            if pane.observation.owned_launch.is_none()
                && pane.observation.session.as_ref().is_none_or(|session| session.continuity_only))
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
                if pane.observation.session.as_ref().is_some_and(|session| {
                    session.session_id == session_id
                        && (!self.stock_codex_retired || !session.is_stock_codex())
                }) =>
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
            .can_seat_or_deliver(self.stock_codex_retired)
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

        let outcome = if self.current
            && self
                .last
                .as_ref()
                .is_some_and(|last| last.sequence.checked_add(1) != Some(sequence))
        {
            self.current = false;
            ReportOutcome::SnapshotRequired
        } else {
            self.apply(sequence, &report, received_at, received_tick)
        };
        self.last = Some(LastReport {
            sequence,
            report,
            outcome,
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
            ObservationReport::ContinuityLost => {
                self.current = false;
                return ReportOutcome::SnapshotRequired;
            }
            ObservationReport::PaneUpdated(_) | ObservationReport::PaneRemoved(_) => {
                return ReportOutcome::SnapshotRequired;
            }
        }
        let changed = match report {
            ObservationReport::Snapshot(panes) => panes.as_slice(),
            ObservationReport::PaneUpdated(pane) => std::slice::from_ref(pane),
            _ => &[],
        };
        for pane in changed {
            if let Some(launch) = pane.foreground_launch()
                && let Some(session) = pane.session_id()
                && pane.can_seat_or_deliver(self.stock_codex_retired)
            {
                let entry = (
                    SeatBinding {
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
        let matching_binding = self.panes.get(&pane.pane_id).filter(|previous| {
            self.current
                && previous.observation.session_id() == pane.session_id()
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

    const NODE: &str = "node-a";
    const GENERATION: &str = "generation-a";
    const PANE: &str = "pane-a";
    const SESSION: &str = "session-a";

    fn observed_pane(session_id: &str) -> PaneObservation {
        PaneObservation {
            pane_id: PANE.into(),
            label: None,
            owned_launch: None,
            session: Some(SessionObservation {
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
    fn continuation_anchor_requires_a_foreground_observation_of_the_exact_launch() {
        let mut projection = current_projection();
        let mut anchor = SeatBinding {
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
            pane_id: id.into(),
            label: None,
            owned_launch: None,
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
