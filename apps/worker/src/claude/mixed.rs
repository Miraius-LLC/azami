//! Merge the native terminal view with an optional terminal plugin.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use azami_plugin::{
    HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot, ObservationSubscription,
    PaneObservation, SessionId, TargetId, WorkerHost,
    claude_process::ProcessConversation,
    worker::{ContinuityLost, ObservationUpdates},
};
use tokio::sync::mpsc;

use super::{
    plain::PlainClaude,
    window_pins::{Alias, Leader, Process, WindowPins},
};

type Panes = HashMap<TargetId, Pane>;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Pane {
    observation: PaneObservation,
    process: Option<Process>,
    continuity_only: bool,
    owned: Option<azami_plugin::worker::OwnedLaunch>,
}

impl Pane {
    fn read(observation: PaneObservation, updates: &dyn ObservationUpdates) -> Self {
        let target = &observation.target;
        Self {
            process: updates.qualified_foreground_process(target),
            continuity_only: updates.continuity_only(target),
            owned: updates.owned_launch(target),
            observation,
        }
    }
}

fn initial(subscription: &mut ObservationSubscription) -> Panes {
    std::mem::take(&mut subscription.initial.panes)
        .into_iter()
        .map(|pane| {
            (
                pane.target.clone(),
                Pane::read(pane, &*subscription.updates),
            )
        })
        .collect()
}

fn apply(
    panes: &mut Panes,
    change: ObservationChange,
    source: &dyn ObservationUpdates,
) -> Result<(), ContinuityLost> {
    match change {
        ObservationChange::PaneUpdated(pane) => {
            panes.insert(pane.target.clone(), Pane::read(pane, source));
        }
        ObservationChange::PaneRemoved(target) => {
            panes.remove(&target);
        }
        _ => return Err(ContinuityLost::Gap),
    }
    Ok(())
}

async fn track_plugin(
    mut subscription: Option<ObservationSubscription>,
    mut panes: Panes,
    sender: mpsc::Sender<Panes>,
    terminal: Arc<dyn WorkerHost>,
) {
    loop {
        if let Some(mut source) = subscription.take() {
            while let Ok(change) = source.updates.next().await {
                if apply(&mut panes, change, &*source.updates).is_err() {
                    break;
                }
                if sender.send(panes.clone()).await.is_err() {
                    return;
                }
            }
            if !panes.is_empty() {
                panes.clear();
                if sender.send(Panes::new()).await.is_err() {
                    return;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Ok(mut source) = terminal.observe().await {
            panes = initial(&mut source);
            if sender.send(panes.clone()).await.is_err() {
                return;
            }
            subscription = Some(source);
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Windows {
    choices: Arc<Mutex<Choices>>,
    pins: Option<Arc<WindowPins>>,
    publishes_observations: bool,
}

#[derive(Clone)]
struct Choice {
    observation: PaneObservation,
    alias: Option<Alias>,
    process: Option<Process>,
}

impl Alias {
    fn matches(&self, conversation: &ProcessConversation) -> bool {
        self.process == (conversation.pid, conversation.generation)
            && self.conversation == conversation.session_id
    }
}

#[derive(Default)]
struct Choices {
    // keyed by the native terminal ID, which is stable across foreground replacements
    canonical: HashMap<TargetId, Choice>,
    // aliases currently backed by the native terminal instead of the plugin
    fallback: HashMap<TargetId, TargetId>,
    hidden: HashSet<TargetId>,
    native_pins: HashMap<Process, TargetId>,
}

impl Windows {
    pub(super) fn persistent(directory: PathBuf, publishes_observations: bool) -> Self {
        Self {
            pins: Some(Arc::new(WindowPins(directory))),
            publishes_observations,
            ..Self::default()
        }
    }

    pub(super) fn hidden(&self, target: &TargetId) -> bool {
        self.choices
            .lock()
            .expect("window choices")
            .hidden
            .contains(target)
    }

    pub(super) fn alias(
        &self,
        target: &TargetId,
    ) -> Option<(TargetId, PaneObservation, Option<Alias>)> {
        let choices = self.choices.lock().expect("window choices");
        let native = choices.fallback.get(target)?;
        let choice = choices.canonical.get(native)?;
        Some((
            native.clone(),
            choice.observation.clone(),
            choice.alias.clone(),
        ))
    }

    pub(super) fn project_native(
        &self,
        identities: Vec<azami_plugin::worker::NativeSessionIdentity>,
    ) -> Vec<azami_plugin::worker::NativeSessionIdentity> {
        let choices = self.choices.lock().expect("window choices");
        identities
            .into_iter()
            .filter_map(|identity| {
                let Some(choice) = choices.canonical.get(&identity.target) else {
                    return Some(identity);
                };
                let observation = &choice.observation;
                if choice
                    .alias
                    .as_ref()
                    .is_some_and(|alias| alias.conversation != identity.id)
                {
                    return None;
                }
                if observation.target == identity.target {
                    return Some(identity);
                }
                let binding = observation.session.as_ref()?.id.clone();
                choices.fallback.contains_key(&observation.target).then(|| {
                    azami_plugin::worker::NativeSessionIdentity {
                        target: observation.target.clone(),
                        binding,
                        ..identity
                    }
                })
            })
            .collect()
    }

    fn merge(
        &self,
        native: &Panes,
        plugin: &Panes,
        evidence: impl Fn(&TargetId) -> Option<(Leader, ProcessConversation)>,
    ) -> io::Result<Panes> {
        let mut choices = self.choices.lock().expect("window choices");
        choices.canonical.retain(|target, choice| {
            let observation = &choice.observation;
            native.contains_key(target)
                || plugin
                    .get(&observation.target)
                    .is_some_and(|pane| pane.observation.window_id == observation.window_id)
        });
        choices.native_pins.retain(|process, terminal| {
            native.contains_key(terminal)
                || plugin.values().any(|pane| pane.process == Some(*process))
        });
        choices.fallback.clear();
        choices.hidden.clear();
        let mut current: Panes = plugin
            .iter()
            .filter(|(target, _)| !target.0.starts_with("tty:"))
            .map(|(target, pane)| (target.clone(), pane.clone()))
            .collect();
        // An adapter-only view cannot make the old native window look gone.
        // Keep its address pending until the native route supplies its proof.
        for (target, pane) in plugin
            .iter()
            .filter(|(target, _)| !target.0.starts_with("tty:"))
        {
            let Some(terminal) = pane
                .process
                .and_then(|process| choices.native_pins.get(&process))
            else {
                continue;
            };
            if !native.contains_key(terminal)
                && plugin
                    .values()
                    .filter(|other| other.process == pane.process)
                    .take(2)
                    .count()
                    == 1
            {
                current.remove(target);
                let mut pending = pane.clone();
                pending.observation.target = terminal.clone();
                pending.observation.window_id = Some(terminal.0.clone());
                pending.observation.session = None;
                current.insert(terminal.clone(), pending);
                choices.hidden.insert(target.clone());
            }
        }
        for (target, local) in native {
            let counterpart = local.process.and_then(|process| {
                let mut same = plugin.values().filter(|pane| {
                    !pane.observation.target.0.starts_with("tty:") && pane.process == Some(process)
                });
                same.next().filter(|_| same.next().is_none())
            });
            let evidence = evidence(target)
                .filter(|(_, owner)| local.process == Some((owner.pid, owner.generation)));
            if self.pins.is_some() && evidence.is_none() {
                continue;
            }
            let fresh_alias = counterpart
                .zip(evidence.as_ref())
                .and_then(|(other, (_, owner))| {
                    Some(Alias {
                        target: other.observation.target.0.clone(),
                        window: other.observation.window_id.clone()?,
                        binding: other.observation.session.as_ref()?.id.0.clone(),
                        process: (owner.pid, owner.generation),
                        conversation: owner.session_id.clone(),
                    })
                });

            let choice = match choices.canonical.entry(target.clone()) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let mut chosen = Choice {
                        observation: counterpart.unwrap_or(local).observation.clone(),
                        alias: fresh_alias.clone(),
                        process: local.process,
                    };
                    if let Some((pins, (leader, owner))) = self.pins.as_ref().zip(evidence.as_ref())
                    {
                        match pins.load(&target.0, *leader)? {
                            Some((process, None)) => {
                                chosen.process = Some(process);
                                chosen.observation = local.observation.clone();
                                chosen.alias = None;
                            }
                            Some((_, Some(saved))) => {
                                chosen.observation = local.observation.clone();
                                chosen.observation.target = TargetId(saved.target.clone());
                                chosen.observation.window_id = Some(saved.window.clone());
                                chosen.observation.session =
                                    chosen.observation.session.filter(|_| saved.matches(owner));
                                if let Some(session) = &mut chosen.observation.session {
                                    session.id = SessionId(saved.binding.clone());
                                }
                                chosen.alias = Some(saved);
                            }
                            None if self.publishes_observations => {
                                if chosen.alias.is_none() {
                                    chosen.observation = local.observation.clone();
                                }
                                pins.save(
                                    &target.0,
                                    *leader,
                                    (owner.pid, owner.generation),
                                    chosen.alias.as_ref(),
                                )?;
                            }
                            None => {}
                        }
                    }
                    entry.insert(chosen)
                }
            };
            if choice.observation.target == *target && choice.process != local.process {
                if let Some((pins, (leader, owner))) = self.pins.as_ref().zip(evidence.as_ref())
                    && self.publishes_observations
                {
                    pins.save(&target.0, *leader, (owner.pid, owner.generation), None)?;
                }
                choice.process = local.process;
            }
            // The same verified plugin window can report a new conversation.
            // Preserve the window choice and refresh the fallback proof.
            if let Some(other) = counterpart
                && other.observation.target == choice.observation.target
                && other.observation.window_id == choice.observation.window_id
            {
                if fresh_alias != choice.alias
                    && let Some((pins, (leader, owner))) = self.pins.as_ref().zip(evidence.as_ref())
                    && self.publishes_observations
                    && fresh_alias.is_some()
                {
                    pins.save(
                        &target.0,
                        *leader,
                        (owner.pid, owner.generation),
                        fresh_alias.as_ref(),
                    )?;
                }
                choice.observation = other.observation.clone();
                choice.alias = fresh_alias.or_else(|| choice.alias.take());
            }
            let canonical = choice.observation.clone();
            let fallback_matches = choice.alias.as_ref().is_none_or(|alias| {
                evidence
                    .as_ref()
                    .is_some_and(|(_, owner)| alias.matches(owner))
            });

            if &canonical.target == target {
                if let Some(process) = local.process {
                    choices
                        .native_pins
                        .retain(|known, terminal| terminal != target || *known == process);
                    choices.native_pins.insert(process, target.clone());
                }
                if let Some(other) = counterpart {
                    current.remove(&other.observation.target);
                    choices.hidden.insert(other.observation.target.clone());
                }
                current.insert(target.clone(), local.clone());
            } else if counterpart.is_none_or(|other| {
                other.observation.target != canonical.target
                    || other.observation.window_id != canonical.window_id
            }) {
                // Do not send via a reused plugin target. The former target is
                // only usable as a local alias while its ID has no other owner.
                if current.contains_key(&canonical.target)
                    && counterpart.is_none_or(|other| other.observation.target != canonical.target)
                {
                    continue;
                }
                if let Some(other) = counterpart
                    && other.observation.target != canonical.target
                {
                    current.remove(&other.observation.target);
                    choices.hidden.insert(other.observation.target.clone());
                }
                let mut local = local.clone();
                local.observation.target.clone_from(&canonical.target);
                local.observation.window_id.clone_from(&canonical.window_id);
                local.observation.session = local.observation.session.filter(|_| fallback_matches);
                if let (Some(session), Some(previous)) =
                    (&mut local.observation.session, &canonical.session)
                {
                    session.id.clone_from(&previous.id);
                    choices
                        .fallback
                        .insert(canonical.target.clone(), target.clone());
                } else {
                    local.observation.session = None;
                }
                current.insert(canonical.target, local);
            }
        }
        Ok(current)
    }

    pub(super) async fn observe(
        &self,
        plain: &PlainClaude,
        terminal: Arc<dyn WorkerHost>,
    ) -> Result<ObservationSubscription, HostUnavailable> {
        if let Some(pins) = self.pins.clone() {
            let known = tokio::task::spawn_blocking(move || pins.prepare())
                .await
                .map_err(|_| HostUnavailable)?
                .map_err(window_store_error)?;
            self.choices.lock().expect("window choices").native_pins = known;
        }
        let (native, plugin) = tokio::join!(plain.observe(), terminal.observe());
        let mut native = native?;
        let mut plugin = plugin.ok();
        let native_panes = initial(&mut native);
        let plugin_panes = plugin.as_mut().map_or_else(Panes::new, initial);
        let current = self
            .merge(&native_panes, &plugin_panes, |target| {
                plain.window_evidence(target)
            })
            .map_err(window_store_error)?;
        let (sender, receiver) = mpsc::channel(8);
        let task = tokio::spawn(track_plugin(plugin, plugin_panes.clone(), sender, terminal));
        Ok(ObservationSubscription {
            initial: ObservationSnapshot {
                panes: current
                    .values()
                    .map(|pane| pane.observation.clone())
                    .collect(),
            },
            updates: Box::new(Updates {
                windows: self.clone(),
                plain: plain.clone(),
                native: native.updates,
                native_panes,
                plugin: receiver,
                plugin_panes,
                task,
                current,
                pending: VecDeque::new(),
            }),
        })
    }
}

fn window_store_error(error: io::Error) -> HostUnavailable {
    crate::diagnostics::emit(
        crate::diagnostics::Priority::Cause,
        format_args!("Claude window choice is unavailable: {}", error.kind()),
    );
    HostUnavailable
}

struct Updates {
    windows: Windows,
    plain: PlainClaude,
    native: Box<dyn ObservationUpdates>,
    native_panes: Panes,
    plugin: mpsc::Receiver<Panes>,
    plugin_panes: Panes,
    task: tokio::task::JoinHandle<()>,
    current: Panes,
    pending: VecDeque<ObservationChange>,
}

impl Drop for Updates {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl ObservationUpdates for Updates {
    fn qualified_foreground_process(&self, target: &TargetId) -> Option<Process> {
        self.current.get(target)?.process
    }

    fn owned_launch(&self, target: &TargetId) -> Option<azami_plugin::worker::OwnedLaunch> {
        self.current.get(target)?.owned.clone()
    }

    fn continuity_only(&self, target: &TargetId) -> bool {
        self.current
            .get(target)
            .is_some_and(|pane| pane.continuity_only)
    }

    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async move {
            loop {
                if let Some(change) = self.pending.pop_front() {
                    return Ok(change);
                }
                tokio::select! {
                    change = self.native.next() => apply(&mut self.native_panes, change?, &*self.native)?,
                    panes = self.plugin.recv() => self.plugin_panes = panes.ok_or(ContinuityLost::Disconnected)?,
                }
                let view = self
                    .windows
                    .merge(&self.native_panes, &self.plugin_panes, |target| {
                        self.plain.window_evidence(target)
                    })
                    .map_err(|error| {
                        window_store_error(error);
                        ContinuityLost::Gap
                    })?;
                self.pending.extend(
                    self.current
                        .keys()
                        .filter(|id| !view.contains_key(*id))
                        .cloned()
                        .map(ObservationChange::PaneRemoved),
                );
                self.pending.extend(
                    view.iter()
                        .filter(|(id, pane)| self.current.get(*id) != Some(pane))
                        .map(|(_, pane)| ObservationChange::PaneUpdated(pane.observation.clone())),
                );
                self.current = view;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use azami_plugin::{SessionId, SessionObservation};

    use super::*;

    fn pane(target: &str, window_id: &str, pid: u32) -> (TargetId, Pane) {
        let target = TargetId(target.into());
        let observation = PaneObservation {
            target: target.clone(),
            window_id: Some(window_id.into()),
            label: None,
            session: Some(SessionObservation {
                window_rebind_verified: false,
                id: SessionId(format!("session-{pid}")),
                agent_label: Some("claude".into()),
                activity: None,
            }),
        };
        (
            target,
            Pane {
                observation,
                process: Some((pid, NonZeroU64::MIN)),
                continuity_only: false,
                owned: None,
            },
        )
    }

    #[test]
    fn keeps_the_published_window_after_replacing_the_worker() {
        use azami_plugin::claude_process::{process_stamp, worker_effective_uid};

        let native = Panes::from([pane("tty:plain", "tty:plain", 1)]);
        let plugin = Panes::from([pane("pane", "plugin-id", 1)]);
        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let leader = Leader(pid, process_stamp(pid, uid).unwrap().0);
        let evidence = |_: &TargetId| {
            Some((
                leader,
                ProcessConversation {
                    pid: 1,
                    generation: NonZeroU64::MIN,
                    session_id: "conversation".into(),
                },
            ))
        };
        let root = tempfile::tempdir().unwrap();

        for (original_plugin, first_plugin, expected) in [
            (&plugin, &Panes::new(), "pane"),
            (&Panes::new(), &plugin, "tty:plain"),
        ] {
            let directory = root.path().join(expected);
            let original = Windows::persistent(directory.clone(), true);
            original.pins.as_ref().unwrap().prepare().unwrap();
            let before = original.merge(&native, original_plugin, evidence).unwrap();
            assert_eq!(before.len(), 1);
            let target = TargetId(expected.into());
            assert!(before.contains_key(&target));
            drop(original);

            let replacement = Windows::persistent(directory, true);
            replacement.choices.lock().unwrap().native_pins =
                replacement.pins.as_ref().unwrap().prepare().unwrap();
            if expected == "tty:plain" {
                let partial = replacement.merge(&Panes::new(), &plugin, evidence).unwrap();
                assert_eq!(partial.len(), 1);
                assert_eq!(
                    partial[&target].observation.window_id,
                    before[&target].observation.window_id
                );
                assert!(partial[&target].observation.session.is_none());
            }
            let first = replacement.merge(&native, first_plugin, evidence).unwrap();
            assert_eq!(first.len(), 1);
            assert_eq!(first[&target].observation, before[&target].observation);
            let current = replacement.merge(&native, &plugin, evidence).unwrap();
            assert_eq!(current.len(), 1);
            assert_eq!(current[&target].observation, before[&target].observation);
        }

        let replacement = Windows::persistent(root.path().join("pane"), true);
        let different_conversation = |target: &TargetId| {
            let (leader, mut owner) = evidence(target).unwrap();
            owner.session_id = "new-conversation".into();
            Some((leader, owner))
        };
        let view = replacement
            .merge(&native, &Panes::new(), different_conversation)
            .unwrap();
        assert!(view[&TargetId("pane".into())].observation.session.is_none());
        assert!(replacement.alias(&TargetId("pane".into())).is_none());
    }

    #[test]
    fn preserves_native_window_across_plugin_start_and_stop() {
        let windows = Windows::default();
        let plain = TargetId("tty:plain".into());
        let native = Panes::from([pane("tty:plain", "tty:plain", 1)]);
        let plugin = Panes::from([pane("pane", "plugin-id", 1), pane("other", "other-id", 2)]);
        let initial = windows.merge(&native, &Panes::new(), |_| None).unwrap();
        let running = windows.merge(&native, &plugin, |_| None).unwrap();
        assert_eq!(running.len(), 2);
        assert_eq!(running[&plain], initial[&plain]);
        assert!(windows.hidden(&TargetId("pane".into())));
        assert_eq!(
            windows.merge(&native, &Panes::new(), |_| None).unwrap(),
            initial
        );
    }

    #[test]
    fn preserves_plugin_window_while_its_native_terminal_remains_live() {
        let windows = Windows::default();
        let native = Panes::from([pane("tty:plain", "tty:plain", 1)]);
        let first = Panes::from([pane("pane", "plugin-id", 1)]);
        let replacement = Panes::from([pane("pane", "restarted-plugin-id", 1)]);
        let initial = windows.merge(&native, &first, |_| None).unwrap();
        assert_eq!(
            windows.merge(&native, &Panes::new(), |_| None).unwrap(),
            initial
        );
        let pane = TargetId("pane".into());
        assert_eq!(windows.alias(&pane).unwrap().0.0, "tty:plain");
        assert_eq!(
            windows.merge(&native, &replacement, |_| None).unwrap(),
            initial
        );
        assert_eq!(
            windows.alias(&pane).unwrap().1.window_id.as_deref(),
            Some("plugin-id")
        );
    }
}
