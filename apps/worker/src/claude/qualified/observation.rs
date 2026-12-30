//! Reconcile raw pane facts against the Worker's native Claude process evidence.

use super::{
    ConversationBinding, ForegroundClaudePrompt, ReconnectDestination, ReconnectRejection,
    ReconnectSource, TerminalClaude,
};
use azami_plugin::{
    HostFuture, PaneObservation, SessionId, SessionObservation, TargetId,
    worker::{PaneQualification, PaneQualifier, TerminalPeer},
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Duration,
};
use tokio::time::Instant;

const CLEAR_PAIR_WINDOW: Duration = Duration::from_secs(2);

type Panes = BTreeMap<String, PaneObservation>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ClaudeLaunch {
    pub target: TargetId,
    pub binding: SessionId,
    pub process: (u32, std::num::NonZeroU64),
    pub transcript: Option<super::ClaudeTranscript>,
    pub terminal_peer: Option<TerminalPeer>,
}

#[derive(Default)]
struct LaunchHistory {
    launches: VecDeque<ClaudeLaunch>,
    incomplete: bool,
}

pub(super) struct ClaudeLaunches {
    binding: ConversationBinding,
    history: std::sync::Mutex<LaunchHistory>,
    clears: std::sync::Mutex<VecDeque<(ClaudeLaunch, ClaudeLaunch)>>,
    clear_ends: std::sync::Mutex<VecDeque<(ClaudeLaunch, std::time::Instant)>>,
    changed: tokio::sync::Notify,
    observed: std::sync::Mutex<BTreeMap<String, SessionId>>,
}

impl ClaudeLaunches {
    pub(super) fn new(binding: ConversationBinding) -> Self {
        Self {
            binding,
            history: Default::default(),
            clears: Default::default(),
            clear_ends: Default::default(),
            changed: Default::default(),
            observed: Default::default(),
        }
    }
    pub fn history(&self) -> Vec<ClaudeLaunch> {
        self.history
            .lock()
            .expect("Claude launches")
            .launches
            .iter()
            .cloned()
            .collect()
    }

    pub(crate) fn reconnect_sources(
        &self,
        destination: &ReconnectDestination,
    ) -> Result<Vec<(SessionId, ReconnectSource)>, ReconnectRejection> {
        use super::{LaunchState, launch_state};

        let history = self.history.lock().expect("Claude launches");
        if history.incomplete {
            return Err(ReconnectRejection::HistoryIncomplete);
        }
        let expected = Some(destination.terminal);
        let uid = destination.terminal.uid;
        let mut sources = BTreeMap::new();
        for launch in &history.launches {
            if launch.target != destination.identity.target
                || launch.binding == destination.identity.binding
            {
                continue;
            }
            let state = if launch.terminal_peer == expected {
                match launch_state(launch.process, uid) {
                    LaunchState::Alive => ReconnectSource::Alive,
                    LaunchState::Ended => ReconnectSource::Ended,
                    LaunchState::Unknown => ReconnectSource::Unknown,
                }
            } else if launch.terminal_peer.is_some() {
                ReconnectSource::DifferentTerminal
            } else {
                ReconnectSource::Unknown
            };
            let previous = sources.entry(launch.binding.0.clone()).or_insert(state);
            *previous = match (*previous, state) {
                (ReconnectSource::Alive, _) | (_, ReconnectSource::Alive) => ReconnectSource::Alive,
                (ReconnectSource::Unknown, _) | (_, ReconnectSource::Unknown) => {
                    ReconnectSource::Unknown
                }
                (ReconnectSource::DifferentTerminal, _)
                | (_, ReconnectSource::DifferentTerminal) => ReconnectSource::DifferentTerminal,
                _ => ReconnectSource::Ended,
            };
        }
        Ok(sources
            .into_iter()
            .map(|(binding, state)| (SessionId(binding), state))
            .collect())
    }

    fn record(&self, panes: &Panes, evidence: &BTreeMap<String, ClaudeEvidence>) {
        {
            let mut observed = self.observed.lock().expect("observed Claude sessions");
            observed.retain(|target, _| {
                evidence
                    .get(target)
                    .is_some_and(|stamp| !stamp.continuity_only)
                    && panes.get(target).is_some_and(|pane| pane.session.is_some())
            });
            for (target, stamp) in evidence {
                if !stamp.continuity_only
                    && let Some(session) = panes.get(target).and_then(|pane| pane.session.as_ref())
                    && observed.get(target) != Some(&session.id)
                {
                    observed.insert(target.clone(), session.id.clone());
                }
            }
        }
        const MAX_LAUNCHES: usize = 512;
        let mut history = self.history.lock().expect("Claude launches");
        for (pane, stamp) in evidence {
            if stamp.continuity_only {
                continue;
            }
            if let Some(session) = panes.get(pane).and_then(|pane| pane.session.as_ref()) {
                let seen = history.launches.iter().position(|seen| {
                    seen.target.0 == *pane
                        && seen.binding == session.id
                        && seen.process == stamp.process
                        && seen.terminal_peer == stamp.terminal_peer
                });
                let previous = seen.and_then(|index| history.launches.remove(index));
                let transcript = previous.and_then(|launch| launch.transcript).or_else(|| {
                    let id = (self.binding.decode)(&session.id)?;
                    super::observed_claude_transcript(stamp.process, &id)
                });
                if history.launches.len() == MAX_LAUNCHES
                    && let Some(old) = history.launches.pop_front()
                    && !history.incomplete
                    && old.terminal_peer.is_none_or(|peer| {
                        super::launch_state(old.process, peer.uid) != super::LaunchState::Ended
                    })
                {
                    history.incomplete = true;
                }
                history.launches.push_back(ClaudeLaunch {
                    target: TargetId(pane.clone()),
                    binding: session.id.clone(),
                    process: stamp.process,
                    transcript,
                    terminal_peer: stamp.terminal_peer,
                });
            }
        }
    }

    pub fn end_for_clear(&self, session: &str, ancestry: &[(u32, std::num::NonZeroU64)]) {
        let history = self.history();
        let mut ends = self.clear_ends.lock().expect("Claude clear endings");
        ends.retain(|(known, at)| {
            at.elapsed() < CLEAR_PAIR_WINDOW && !ancestry.contains(&known.process)
        });
        if let Some(previous) = history.iter().rev().find(|known| {
            ancestry.contains(&known.process) && self.binding.matches(&known.binding, session)
        }) {
            if ends.len() == 512 {
                ends.pop_front();
            }
            ends.push_back((previous.clone(), std::time::Instant::now()));
        }
    }

    pub fn record_clear(&self, destination: ClaudeLaunch) {
        let history = self.history();
        if history.iter().any(|known| {
            known.binding == destination.binding && known.process != destination.process
        }) {
            return;
        }
        let previous = {
            let mut ends = self.clear_ends.lock().expect("Claude clear endings");
            let end = ends
                .iter()
                .position(|(known, _)| {
                    known.target == destination.target && known.process == destination.process
                })
                .and_then(|index| ends.remove(index));
            let Some((previous, at)) = end else {
                return;
            };
            if at.elapsed() >= CLEAR_PAIR_WINDOW || previous.binding == destination.binding {
                return;
            }
            previous
        };
        let mut clears = self.clears.lock().expect("Claude clear transitions");
        if clears.iter().any(|(known, _)| known == &destination) {
            return;
        }
        let anchor = clears
            .iter()
            .find(|(known, _)| {
                known.target == previous.target
                    && known.binding == previous.binding
                    && known.process == previous.process
            })
            .map_or_else(|| previous.clone(), |(_, anchor)| anchor.clone());
        if clears.len() == 512 {
            clears.pop_front();
        }
        clears.push_back((destination, anchor));
    }

    pub fn clear_anchor(&self, destination: &ForegroundClaudePrompt) -> Option<ClaudeLaunch> {
        self.clears
            .lock()
            .expect("Claude clear transitions")
            .iter()
            .find(|(known, _)| {
                known.target == destination.identity.target
                    && known.binding == destination.identity.binding
                    && known.process == (destination.process_id, destination.process_generation)
            })
            .map(|(_, anchor)| anchor.clone())
    }

    pub fn observes(&self, target: &TargetId, session: &str) -> bool {
        self.observed
            .lock()
            .expect("observed Claude sessions")
            .get(&target.0)
            .is_some_and(|binding| self.binding.matches(binding, session))
    }

    pub(super) async fn refresh_session_start<F: std::future::Future<Output = bool>>(
        &self,
        target: &TargetId,
        session: &str,
        wait_for_session: impl FnOnce() -> F,
    ) {
        // Seeing the successor conversation does not establish its predecessor.
        if self.observes(target, session) || wait_for_session().await {
            self.refresh();
        }
    }

    pub fn refresh(&self) {
        self.changed.notify_one();
    }
}

#[derive(Clone, Copy)]
pub(super) struct ClaudeEvidence {
    process: (u32, std::num::NonZeroU64),
    terminal_peer: Option<TerminalPeer>,
    pub(super) continuity_only: bool,
}

#[derive(Default)]
pub(super) struct PendingClaudeProbe {
    current: Option<(SessionId, ClaudeEvidence)>,
    pub(super) recheck_deadline: Option<Instant>,
}

impl PendingClaudeProbe {
    pub(super) fn record(
        &mut self,
        binding: SessionId,
        process: (u32, std::num::NonZeroU64),
        terminal_peer: Option<TerminalPeer>,
    ) {
        self.current = Some((
            binding,
            ClaudeEvidence {
                process,
                terminal_peer,
                continuity_only: true,
            },
        ));
    }

    fn retain(
        self,
        pane: &mut PaneObservation,
        prior: &PaneObservation,
        previous: ClaudeEvidence,
    ) -> Option<ClaudeEvidence> {
        let (binding, evidence) = self.current?;
        let session = prior.session.as_ref()?;
        if evidence.process != previous.process
            || evidence.terminal_peer != previous.terminal_peer
            || pane.window_id.is_none()
            || pane.window_id != prior.window_id
            || binding != session.id
            || pane
                .session
                .as_ref()
                .is_some_and(|reported| reported.id != binding)
            || !super::worker_effective_uid().is_some_and(|uid| {
                super::process_info(evidence.process.0).is_some_and(|process| {
                    process.uid == uid
                        && process.generation == evidence.process.1
                        && !process.exited
                })
            })
        {
            return None;
        }
        pane.session = Some(SessionObservation {
            ended_predecessor: None,
            window_rebind_verified: false,
            id: binding,
            agent_label: session.agent_label.clone(),
            activity: pane
                .session
                .as_mut()
                .and_then(|reported| reported.activity.take()),
        });
        Some(evidence)
    }
}

#[derive(Clone)]
struct KnownPaneStart {
    pane_id: String,
    retry_interrupted: bool,
}

#[derive(Clone, Default)]
struct ClaudeReconciliation {
    selecting: bool,
    known_cursor: Option<KnownPaneStart>,
    discovery_cursor: Option<String>,
    evidence: BTreeMap<String, ClaudeEvidence>,
    provider_sessions: BTreeMap<String, Option<SessionId>>,
}

impl ClaudeReconciliation {
    #[cfg(test)]
    fn continuity_only(&self) -> std::collections::BTreeSet<String> {
        self.evidence
            .iter()
            .filter(|(_, evidence)| evidence.continuity_only)
            .map(|(id, _)| id.clone())
            .collect()
    }

    async fn refresh(
        &mut self,
        terminal: &TerminalClaude,
        panes: &mut Panes,
        previous: &Panes,
        deadline: Instant,
    ) {
        self.reconcile(
            terminal,
            panes,
            previous,
            deadline,
            |terminal, pane, prior, pending| {
                Box::pin(resolve_claude_pane(terminal, pane, prior, Some(pending)))
            },
        )
        .await;
    }

    async fn reconcile<C: ?Sized + Sync>(
        &mut self,
        context: &C,
        panes: &mut Panes,
        previous: &Panes,
        deadline: Instant,
        mut resolve: impl for<'a> FnMut(
            &'a C,
            &'a mut PaneObservation,
            Option<&'a SessionId>,
            &'a mut PendingClaudeProbe,
        ) -> HostFuture<'a, Option<ClaudeEvidence>>
        + Send,
    ) {
        const DISCOVERY_BATCH: usize = 8;
        const PANE_BUDGET: Duration = Duration::from_millis(225);
        let single_selection = self.selecting && panes.len() == 1;
        let provider_sessions: BTreeMap<_, _> = panes
            .iter()
            .filter(|(_, pane)| claude_candidate(pane))
            .map(|(id, pane)| {
                (
                    id.clone(),
                    pane.session.as_ref().map(|session| session.id.clone()),
                )
            })
            .collect();
        let cold = previous.is_empty();
        let earlier = std::mem::take(&mut self.evidence);
        let (mut known, unknown): (Vec<_>, Vec<_>) = provider_sessions.keys().partition(|id| {
            provider_sessions.get(*id).is_some_and(Option::is_some)
                || earlier.contains_key(*id)
                || self
                    .provider_sessions
                    .get(*id)
                    .is_some_and(|prior| Some(prior) != provider_sessions.get(*id))
        });
        // Resume after a budget cutoff. On a fresh pass, check changed provider
        // facts first. Unchecked panes lose their input evidence in either order.
        let resume = self.known_cursor.take();
        if let Some(start) = &resume {
            let first = known.partition_point(|id| **id < start.pane_id);
            known.rotate_left(first);
        } else {
            known.sort_by_key(|id| self.provider_sessions.get(*id) == provider_sessions.get(*id));
        }
        let first = unknown.partition_point(|id| {
            self.discovery_cursor
                .as_ref()
                .is_some_and(|cursor| *id <= cursor)
        });
        let discover = unknown
            .iter()
            .cycle()
            .skip(first)
            .take(DISCOVERY_BATCH.min(unknown.len()))
            .copied();
        let known_deadline = if unknown.is_empty() {
            deadline
        } else {
            deadline - PANE_BUDGET.min(deadline.saturating_duration_since(Instant::now()) / 2)
        };
        let known = known.into_iter().map(|id| (id, known_deadline, false));
        let discover = discover.map(|id| (id, deadline, true));
        let mut recheck_deadline = None;
        for (id, deadline, discovering) in known.chain(discover) {
            let retry_interrupted = resume
                .as_ref()
                .is_some_and(|start| start.retry_interrupted && start.pane_id == *id);
            if Instant::now() >= deadline {
                if discovering {
                    break;
                }
                self.known_cursor.get_or_insert_with(|| KnownPaneStart {
                    pane_id: id.clone(),
                    retry_interrupted,
                });
                continue;
            }
            if discovering {
                self.discovery_cursor = Some(id.clone());
            }
            let pane = panes.get_mut(id).expect("candidate came from panes");
            let prior_pane = previous.get(id);
            let prior = prior_pane
                .and_then(|pane| pane.session.as_ref())
                .map(|session| &session.id);
            // A targeted lookup has no other pane to leave time for.
            let pane_deadline = if single_selection {
                deadline
            } else {
                Instant::now() + PANE_BUDGET
            };
            let mut pending = PendingClaudeProbe {
                recheck_deadline,
                ..Default::default()
            };
            let evidence = tokio::time::timeout_at(
                deadline.min(pane_deadline),
                resolve(context, pane, prior, &mut pending),
            )
            .await;
            recheck_deadline = pending.recheck_deadline;
            if !discovering && !retry_interrupted && evidence.is_err() && deadline < pane_deadline {
                self.known_cursor = Some(KnownPaneStart {
                    pane_id: id.clone(),
                    retry_interrupted: true,
                });
            }
            let evidence = match evidence {
                Ok(evidence) => evidence,
                Err(_) => {
                    let retained = prior_pane
                        .zip(earlier.get(id))
                        .and_then(|(prior, evidence)| pending.retain(pane, prior, *evidence));
                    if let Some(evidence) = retained {
                        self.evidence.insert(id.clone(), evidence);
                    }
                    continue;
                }
            };
            if let Some(evidence) = evidence
                && (!evidence.continuity_only
                    || cold
                    || (earlier
                        .get(id)
                        .is_some_and(|old| old.process == evidence.process)
                        && pane
                            .session
                            .as_ref()
                            .is_some_and(|session| prior == Some(&session.id))))
            {
                self.evidence.insert(id.clone(), evidence);
            }
        }
        // A reported Claude identity requires fresh evidence in this refresh.
        for id in provider_sessions
            .keys()
            .filter(|id| !self.evidence.contains_key(*id))
        {
            panes
                .get_mut(id)
                .expect("candidate came from panes")
                .session = None;
        }
        self.provider_sessions = provider_sessions;
    }
}

fn claude_candidate(pane: &PaneObservation) -> bool {
    pane.session.as_ref().is_none_or(|session| {
        session
            .agent_label
            .as_deref()
            .is_none_or(|label| label == "claude-code")
    })
}

pub(super) async fn resolve_claude_pane(
    terminal: &TerminalClaude,
    pane: &mut PaneObservation,
    prior: Option<&SessionId>,
    pending: Option<&mut PendingClaudeProbe>,
) -> Option<ClaudeEvidence> {
    if !claude_candidate(pane) {
        return None;
    }
    let mut process = None;
    pane.session = match terminal
        .resolve_for_observation(&pane.target, pending)
        .await
    {
        Ok(observed)
            if !observed.continuity_only
                || prior == Some(&observed.identity.binding)
                || pane
                    .session
                    .as_ref()
                    .is_some_and(|session| session.id == observed.identity.binding) =>
        {
            process = Some(ClaudeEvidence {
                process: observed.generation(),
                terminal_peer: observed.terminal_peer(),
                continuity_only: observed.continuity_only,
            });
            Some(SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: false,
                id: observed.identity.binding,
                agent_label: Some(observed.identity.agent_label),
                activity: pane
                    .session
                    .as_ref()
                    .and_then(|session| session.activity.clone()),
            })
        }
        _ => None,
    };
    process
}

pub(super) struct Qualification {
    terminal: Arc<TerminalClaude>,
    launches: Option<Arc<ClaudeLaunches>>,
    state: ClaudeReconciliation,
}

impl Qualification {
    pub(super) fn new(
        terminal: Arc<TerminalClaude>,
        launches: Option<Arc<ClaudeLaunches>>,
    ) -> Self {
        Self {
            terminal,
            state: ClaudeReconciliation {
                selecting: launches.is_none(),
                ..Default::default()
            },
            launches,
        }
    }
}

impl PaneQualifier for Qualification {
    fn reconcile<'a>(
        &'a mut self,
        panes: &'a mut Panes,
        previous: &'a Panes,
        deadline: std::time::Instant,
    ) -> HostFuture<'a, BTreeMap<String, PaneQualification>> {
        Box::pin(async move {
            self.state
                .refresh(self.terminal.as_ref(), panes, previous, deadline.into())
                .await;
            if let Some(launches) = &self.launches {
                launches.record(panes, &self.state.evidence);
            }
            crate::antigravity::qualify_adapter_panes(
                self.terminal.terminal.as_ref(),
                panes,
                deadline.into(),
            )
            .await;
            self.state
                .evidence
                .iter()
                .map(|(id, evidence)| {
                    (
                        id.clone(),
                        PaneQualification {
                            process: evidence.process,
                            continuity_only: evidence.continuity_only,
                        },
                    )
                })
                .collect()
        })
    }

    fn changed(&self) -> HostFuture<'_, ()> {
        match &self.launches {
            Some(launches) => Box::pin(launches.changed.notified()),
            None => Box::pin(std::future::pending()),
        }
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_qualified_session_start_wakes_recovery_without_another_probe() {
        let launches = ClaudeLaunches::new(super::super::TEST_BINDING);
        let target = TargetId("fixture-pane".into());
        let name = target.0.clone();
        let proof = ClaudeEvidence {
            process: (std::process::id(), std::num::NonZeroU64::MIN),
            terminal_peer: None,
            continuity_only: false,
        };
        let pane = |session: &str| PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: target.clone(),
            label: None,
            workspace_id: None,
            window_id: None,
            session: Some(SessionObservation {
                ended_predecessor: None,
                id: claude_identity(super::super::TEST_BINDING, &target, session.into()).binding,
                agent_label: Some("claude-code".into()),
                activity: None,
                window_rebind_verified: false,
            }),
        };
        launches.record(
            &Panes::from([(name.clone(), pane("first"))]),
            &BTreeMap::from([(name.clone(), proof)]),
        );
        assert!(launches.observes(&target, "first"));
        assert!(!launches.observes(&TargetId("other".into()), "first"));
        // The new conversation is visible, but the prior launch was not yet
        // proven ended. Its hook must still wake a new observation.
        launches
            .refresh_session_start(&target, "first", || async {
                panic!("the observed conversation does not need another provider probe")
            })
            .await;
        let mut refreshed = std::pin::pin!(launches.changed.notified());
        assert!(
            futures_util::poll!(&mut refreshed).is_ready(),
            "the SessionStart hook must wake a fresh observation of the predecessor"
        );
        let other = TargetId("other".into());
        launches
            .refresh_session_start(&other, "first", || async { false })
            .await;
        let mut refreshed = std::pin::pin!(launches.changed.notified());
        assert!(futures_util::poll!(&mut refreshed).is_pending());
        launches.record(
            &Panes::from([(name.clone(), pane("next"))]),
            &BTreeMap::from([(name.clone(), proof)]),
        );
        assert!(!launches.observes(&target, "first"));
        assert!(launches.observes(&target, "next"));
        let retained = ClaudeEvidence {
            continuity_only: true,
            ..proof
        };
        launches.record(
            &Panes::from([(name.clone(), pane("next"))]),
            &BTreeMap::from([(name, retained)]),
        );
        assert!(!launches.observes(&target, "next"));
        launches.record(&Panes::new(), &BTreeMap::new());
        assert!(!launches.observes(&target, "next"));
    }

    use super::super::{claude_identity, process_stamp, worker_effective_uid};
    use super::*;
    use azami_plugin::ObservationChange;
    use std::collections::BTreeSet;
    const OBSERVATION_SNAPSHOT_BUDGET: Duration = Duration::from_secs(2);
    fn differences(previous: &Panes, current: &Panes) -> VecDeque<ObservationChange> {
        let removed = previous
            .iter()
            .filter(|(id, _)| !current.contains_key(*id))
            .map(|(_, pane)| ObservationChange::PaneRemoved(pane.target.clone()));
        let updated = current
            .iter()
            .filter(|(id, pane)| previous.get(*id) != Some(*pane))
            .map(|(_, pane)| ObservationChange::PaneUpdated(pane.clone()));
        removed.chain(updated).collect()
    }

    #[test]
    fn an_evicted_live_launch_leaves_reconnect_history_incomplete() {
        let target = TargetId("pane".into());
        let uid = worker_effective_uid().unwrap();
        let pid = std::process::id();
        let (start, _) = process_stamp(pid, uid).unwrap();
        let terminal_peer = Some(TerminalPeer { uid, pid, start });
        let launches = ClaudeLaunches::new(super::super::TEST_BINDING);
        let old = claude_identity(super::super::TEST_BINDING, &target, "old".into()).binding;
        let reused = std::num::NonZeroU64::new(start.get().checked_add(1).unwrap()).unwrap();
        {
            let mut history = launches.history.lock().unwrap();
            for (index, stamp) in std::iter::once(start)
                .chain(std::iter::repeat_n(reused, 511))
                .enumerate()
            {
                let binding = if index < 2 {
                    old.clone()
                } else {
                    SessionId(index.to_string())
                };
                history.launches.push_back(ClaudeLaunch {
                    target: target.clone(),
                    binding,
                    process: (pid, stamp),
                    terminal_peer,
                    transcript: None,
                });
            }
        }
        let identity = claude_identity(super::super::TEST_BINDING, &target, "replacement".into());
        let old_destination = ReconnectDestination {
            identity: identity.clone(),
            claude: (pid, start),
            terminal: TerminalPeer { uid, pid, start },
        };
        assert_eq!(
            launches
                .reconnect_sources(&old_destination)
                .unwrap()
                .into_iter()
                .find(|(binding, _)| binding == &old),
            Some((old, ReconnectSource::Alive))
        );
        let pane = PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            window_id: None,
            workspace_id: None,
            target: target.clone(),
            label: None,
            session: Some(SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: false,
                id: identity.binding,
                agent_label: Some("claude-code".into()),
                activity: None,
            }),
        };
        launches.record(
            &BTreeMap::from([(target.0.clone(), pane)]),
            &BTreeMap::from([(
                target.0,
                ClaudeEvidence {
                    process: (pid, start),
                    terminal_peer,
                    continuity_only: false,
                },
            )]),
        );
        assert_eq!(
            launches.reconnect_sources(&old_destination),
            Err(ReconnectRejection::HistoryIncomplete)
        );
    }

    #[test]
    fn a_clear_requires_matching_end_and_start_from_the_observed_launch() {
        let launches = ClaudeLaunches::new(super::super::TEST_BINDING);
        let target = TargetId("pane".into());
        let process = (42, std::num::NonZeroU64::MIN);
        let launch = |session: &str| ClaudeLaunch {
            target: target.clone(),
            binding: claude_identity(super::super::TEST_BINDING, &target, session.into()).binding,
            process,
            transcript: None,
            terminal_peer: None,
        };
        let original = launch("old");
        launches
            .history
            .lock()
            .unwrap()
            .launches
            .push_back(original.clone());
        let cleared = launch("after-clear");
        let prompt = ForegroundClaudePrompt {
            identity: claude_identity(super::super::TEST_BINDING, &target, "after-clear".into()),
            anchor_target: target.clone(),
            anchor_binding: cleared.binding.clone(),
            anchor_process: process,
            anchor_transcript: None,
            transcript: None,
            process_id: process.0,
            process_generation: process.1,
        };
        launches.record_clear(cleared.clone());
        assert_eq!(launches.clear_anchor(&prompt), None);
        launches.end_for_clear("unobserved-resume", &[process]);
        launches.record_clear(cleared.clone());
        assert_eq!(launches.clear_anchor(&prompt), None);
        launches.end_for_clear("old", &[process]);
        launches.record_clear(cleared);
        assert_eq!(launches.clear_anchor(&prompt), Some(original));
        launches.record_clear(launch("second-session"));
        assert_eq!(launches.clears.lock().unwrap().len(), 1);
    }

    fn claude_panes(total: u32) -> Panes {
        (0..total)
            .map(|index| {
                let name = format!("pane-{index}");
                (
                    name.clone(),
                    PaneObservation {
                        alternate_target_id: None,
                        kind: azami_plugin::worker::TargetKind::Adapter,
                        window_id: None,
                        workspace_id: None,
                        target: TargetId(name),
                        label: None,
                        session: Some(SessionObservation {
                            ended_predecessor: None,
                            window_rebind_verified: false,
                            id: SessionId("A".into()),
                            agent_label: Some("claude-code".into()),
                            activity: None,
                        }),
                    },
                )
            })
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn one_refresh_bounds_thirty_panes_and_publishes_the_last() {
        use azami_plugin::worker::NativeRouteRejection;

        let previous = claude_panes(30);
        let mut elapsed = Vec::new();
        for retries in [false, true] {
            let mut refreshed = previous.clone();
            let start = Instant::now();
            ClaudeReconciliation::default()
                .reconcile(
                    &retries,
                    &mut refreshed,
                    &previous,
                    start + Duration::from_secs(2),
                    |retries, pane, _, pending| {
                        Box::pin(async move {
                            tokio::time::sleep(Duration::from_millis(1)).await;
                            // The last known pane has an unambiguous foreground.
                            if pane.target.0 == "pane-9" {
                                return Some(ClaudeEvidence {
                                    process: (1, std::num::NonZeroU64::MIN),
                                    terminal_peer: None,
                                    continuity_only: false,
                                });
                            }
                            if *retries {
                                let result = super::super::recheck_foreground(
                                    &mut pending.recheck_deadline,
                                    || async { Err(NativeRouteRejection::ForegroundMultiple) },
                                )
                                .await;
                                assert!(matches!(
                                    result,
                                    Err(NativeRouteRejection::ForegroundMultiple)
                                ));
                            }
                            None
                        })
                    },
                )
                .await;
            assert_eq!(
                refreshed
                    .values()
                    .filter(|pane| pane.session.is_some())
                    .count(),
                1
            );
            assert!(refreshed["pane-9"].session.is_some());
            elapsed.push(Instant::now() - start);
        }
        let added = elapsed[1] - elapsed[0];
        assert!(
            added > Duration::ZERO && added <= Duration::from_millis(25),
            "added {added:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_probe_preserves_a_corroborated_seat_without_input_authority() {
        let mut previous = claude_panes(1);
        previous.get_mut("pane-0").unwrap().window_id = Some("window".into());
        let pid = std::process::id();
        let info = azami_plugin::unix_process::process_info(pid).unwrap();
        let proof = ClaudeEvidence {
            process: (pid, info.generation),
            terminal_peer: None,
            continuity_only: false,
        };
        for (window, reported, staged, stamp, budget, expected) in [
            ("window", "A", Some("A"), proof.process, 2000, true),
            ("window", "A", Some("A"), proof.process, 100, true),
            ("other", "A", Some("A"), proof.process, 2000, false),
            ("window", "B", Some("A"), proof.process, 2000, false),
            ("window", "A", Some("B"), proof.process, 2000, false),
            ("window", "A", None, proof.process, 2000, false),
            (
                "window",
                "A",
                Some("A"),
                (pid, info.generation.checked_add(1).unwrap()),
                2000,
                false,
            ),
        ] {
            let mut state = ClaudeReconciliation::default();
            state.evidence.insert("pane-0".into(), proof);
            let mut refreshed = previous.clone();
            let pane = refreshed.get_mut("pane-0").unwrap();
            pane.window_id = Some(window.into());
            pane.session.as_mut().unwrap().id = SessionId(reported.into());
            let started = tokio::sync::Notify::new();
            let start = Instant::now();
            let reconcile = state.reconcile(
                &started,
                &mut refreshed,
                &previous,
                start + Duration::from_millis(budget),
                move |started, _, _, pending| {
                    Box::pin(async move {
                        if let Some(staged) = staged {
                            pending.record(SessionId(staged.into()), stamp, proof.terminal_peer);
                        }
                        started.notify_one();
                        std::future::pending().await
                    })
                },
            );
            tokio::join!(reconcile, async {
                started.notified().await;
                tokio::time::advance(Duration::from_millis(budget.min(225))).await;
            });
            assert_eq!(
                Instant::now(),
                start + Duration::from_millis(budget.min(225))
            );
            assert_eq!(
                refreshed["pane-0"].session.as_ref(),
                expected.then(|| previous["pane-0"].session.as_ref().unwrap()),
            );
            assert_eq!(
                state
                    .evidence
                    .get("pane-0")
                    .map(|evidence| evidence.continuity_only),
                expected.then_some(true)
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn snapshot_keeps_finished_checks_and_resumes_at_the_first_unchecked_pane() {
        let raw = claude_panes(9);
        let mut previous = Panes::new();
        let mut state = ClaudeReconciliation::default();
        let proof = ClaudeEvidence {
            process: (1, std::num::NonZeroU64::MIN),
            terminal_peer: None,
            continuity_only: false,
        };

        for expected in [
            Some("pane-1"),
            Some("pane-3"),
            Some("pane-5"),
            None,
            Some("pane-8"),
        ] {
            let mut refreshed = raw.clone();
            let deadline = Instant::now() + OBSERVATION_SNAPSHOT_BUDGET;
            // Charge snapshot collection to the same clock as the pane checks.
            tokio::time::sleep(Duration::from_millis(1725)).await;
            state
                .reconcile(&(), &mut refreshed, &previous, deadline, |_, pane, _, _| {
                    let fast = matches!(
                        pane.target.0.as_str(),
                        "pane-1" | "pane-3" | "pane-5" | "pane-8"
                    );
                    Box::pin(async move {
                        if !fast {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                        Some(proof)
                    })
                })
                .await;
            assert_eq!(Instant::now(), deadline);
            assert!(refreshed["pane-0"].session.is_none());
            let observed: Vec<_> = refreshed
                .iter()
                .filter(|(_, pane)| pane.session.is_some())
                .map(|(id, _)| id.as_str())
                .collect();
            assert_eq!(observed, expected.into_iter().collect::<Vec<_>>());
            previous = refreshed;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_pane_interrupted_by_the_refresh_deadline_starts_next() {
        let raw = claude_panes(2);
        let mut previous = Panes::new();
        let mut state = ClaudeReconciliation::default();
        for expected in ["pane-0", "pane-1"] {
            let mut refreshed = raw.clone();
            state
                .reconcile(
                    &(),
                    &mut refreshed,
                    &previous,
                    Instant::now() + Duration::from_millis(250),
                    |_, pane, _, _| {
                        let delay = if pane.target.0 == "pane-0" { 100 } else { 200 };
                        Box::pin(async move {
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                            Some(ClaudeEvidence {
                                process: (1, std::num::NonZeroU64::MIN),
                                terminal_peer: None,
                                continuity_only: false,
                            })
                        })
                    },
                )
                .await;
            assert!(refreshed[expected].session.is_some());
            previous = refreshed;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_pane_interrupted_twice_yields_to_the_next_pane() {
        let raw = claude_panes(2);
        let mut previous = Panes::new();
        let mut state = ClaudeReconciliation::default();
        for fast_is_seen in [false, false, true] {
            let mut refreshed = raw.clone();
            state
                .reconcile(
                    &(),
                    &mut refreshed,
                    &previous,
                    Instant::now() + Duration::from_millis(100),
                    |_, pane, _, _| {
                        let delay = if pane.target.0 == "pane-0" { 150 } else { 10 };
                        Box::pin(async move {
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                            Some(ClaudeEvidence {
                                process: (1, std::num::NonZeroU64::MIN),
                                terminal_peer: None,
                                continuity_only: false,
                            })
                        })
                    },
                )
                .await;
            assert!(refreshed["pane-0"].session.is_none());
            assert_eq!(refreshed["pane-1"].session.is_some(), fast_is_seen);
            previous = refreshed;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn changed_ninth_pane_is_checked_first_and_its_old_identity_is_withdrawn() {
        let raw = claude_panes(9);
        let mut previous = raw.clone();
        let mut state = ClaudeReconciliation::default();
        let proof = ClaudeEvidence {
            process: (1, std::num::NonZeroU64::MIN),
            terminal_peer: None,
            continuity_only: false,
        };
        state
            .reconcile(
                &(),
                &mut previous,
                &Panes::new(),
                Instant::now() + OBSERVATION_SNAPSHOT_BUDGET,
                |_, _, _, _| Box::pin(std::future::ready(Some(proof))),
            )
            .await;
        assert_eq!(state.evidence.len(), 9);

        for replacement in [Some(SessionId("B".into())), None] {
            let mut refreshed = raw.clone();
            refreshed.get_mut("pane-8").unwrap().session =
                replacement.map(|id| SessionObservation {
                    ended_predecessor: None,
                    window_rebind_verified: false,
                    id,
                    agent_label: Some("claude-code".into()),
                    activity: None,
                });
            let mut checked = Vec::new();
            state
                .reconcile(
                    &(),
                    &mut refreshed,
                    &previous,
                    Instant::now() + OBSERVATION_SNAPSHOT_BUDGET,
                    |_, pane, _, _| {
                        checked.push(pane.target.clone());
                        let changed = pane.target.0 == "pane-8";
                        Box::pin(async move {
                            if changed {
                                tokio::time::sleep(OBSERVATION_SNAPSHOT_BUDGET).await;
                            }
                            Some(proof)
                        })
                    },
                )
                .await;
            assert_eq!(checked[0].0, "pane-8");
            assert!(refreshed["pane-8"].session.is_none());
            assert!(differences(&previous, &refreshed).iter().any(
                |change| matches!(change, ObservationChange::PaneUpdated(pane)
                    if pane.target.0 == "pane-8" && pane.session.is_none())
            ));
        }
    }

    #[tokio::test]
    async fn cold_snapshot_reports_a_corroborated_seat_without_a_listening_socket() {
        let mut panes = claude_panes(1);
        let mut state = ClaudeReconciliation::default();
        state
            .reconcile(
                &(),
                &mut panes,
                &Panes::new(),
                Instant::now() + OBSERVATION_SNAPSHOT_BUDGET,
                |_, pane, prior, _| {
                    assert!(prior.is_none());
                    assert_eq!(pane.session.as_ref().unwrap().id.0, "A");
                    Box::pin(std::future::ready(Some(ClaudeEvidence {
                        process: (1, std::num::NonZeroU64::MIN),
                        terminal_peer: None,
                        continuity_only: true,
                    })))
                },
            )
            .await;
        assert_eq!(panes["pane-0"].session.as_ref().unwrap().id.0, "A");
        assert_eq!(state.continuity_only(), BTreeSet::from(["pane-0".into()]));
    }
}
