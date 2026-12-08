//! Server state for the pane observations reported by one Node.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionObservation {
    pub session_id: String,
    pub agent_runtime_id: Option<String>,
    pub activity: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaneObservation {
    pub pane_id: String,
    pub label: Option<String>,
    pub session: Option<SessionObservation>,
}

impl PaneObservation {
    fn session_id(&self) -> Option<&str> {
        self.session
            .as_ref()
            .map(|session| session.session_id.as_str())
    }

    fn is_valid(&self) -> bool {
        !self.pane_id.is_empty() && self.session_id().is_none_or(|id| !id.is_empty())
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

#[derive(Debug, Eq, PartialEq)]
pub struct ProjectedPane {
    pub observation: PaneObservation,
    pub revision: BindingRevision,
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
    current: bool,
    last: Option<LastReport>,
    panes: HashMap<String, ProjectedPane>,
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
        }
    }

    /// Install a newly issued generation for this Node after authentication.
    pub fn reconnect(&mut self, generation: &str) {
        if generation != self.generation {
            self.generation = generation.to_owned();
            self.active = true;
            self.current = false;
            self.last = None;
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
            PaneView::Current(pane) if pane.observation.session_id() == Some(session_id) => {
                Some(&pane.revision)
            }
            _ => None,
        }
    }

    /// Apply an ordered report. The caller obtains the Node from authentication.
    pub fn report(
        &mut self,
        authenticated_node: &str,
        generation: &str,
        sequence: u64,
        report: ObservationReport,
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
            self.apply(sequence, &report)
        };
        self.last = Some(LastReport {
            sequence,
            report,
            outcome,
        });
        outcome
    }

    fn apply(&mut self, sequence: u64, report: &ObservationReport) -> ReportOutcome {
        match report {
            ObservationReport::Snapshot(panes) => {
                self.panes = panes
                    .iter()
                    .map(|pane| (pane.pane_id.clone(), self.project(pane, sequence)))
                    .collect();
                self.current = true;
            }
            ObservationReport::PaneUpdated(pane) if self.current => {
                self.panes
                    .insert(pane.pane_id.clone(), self.project(pane, sequence));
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
        ReportOutcome::Accepted
    }

    fn project(&self, pane: &PaneObservation, sequence: u64) -> ProjectedPane {
        let matching_binding = self.panes.get(&pane.pane_id).filter(|previous| {
            self.current && previous.observation.session_id() == pane.session_id()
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
        }
    }
}
