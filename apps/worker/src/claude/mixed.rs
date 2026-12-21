//! Merge the native terminal view with an optional terminal plugin.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    num::NonZeroU64,
    sync::{Arc, Mutex},
    time::Duration,
};

use azami_plugin::{
    HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot, ObservationSubscription,
    PaneObservation, TargetId, WorkerHost,
    worker::{ContinuityLost, ObservationUpdates},
};
use tokio::sync::mpsc;

use super::plain::PlainClaude;

type Process = (u32, NonZeroU64);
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
        ObservationChange::PaneRemoved(target) | ObservationChange::NativeWindowClosed(target) => {
            panes.remove(&target);
        }
        _ => return Err(ContinuityLost::Gap),
    }
    Ok(())
}

struct PluginView {
    panes: Panes,
    layout_changed: bool,
}

async fn track_plugin(
    mut subscription: Option<ObservationSubscription>,
    mut panes: Panes,
    sender: mpsc::Sender<Result<PluginView, ContinuityLost>>,
    terminal: Arc<dyn WorkerHost>,
) {
    while subscription.is_none() {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Ok(mut source) = terminal.observe().await {
            panes = initial(&mut source);
            let view = PluginView {
                panes: panes.clone(),
                layout_changed: false,
            };
            if sender.send(Ok(view)).await.is_err() {
                return;
            }
            subscription = Some(source);
        }
    }
    let Some(mut source) = subscription else {
        return;
    };
    let lost = loop {
        let change = match source.updates.next().await {
            Ok(change) => change,
            Err(reason) => break reason,
        };
        if let Err(reason) = apply(&mut panes, change, &*source.updates) {
            break reason;
        }
        // Merge a plugin refresh only after every delta in its view
        // has arrived. A move may remove the old target first.
        if source.updates.refresh_has_pending_changes() {
            continue;
        }
        let view = PluginView {
            panes: panes.clone(),
            layout_changed: source.updates.window_layout_changed(),
        };
        if sender.send(Ok(view)).await.is_err() {
            return;
        }
    };
    // A new subscription supplies the next baseline. A later layout must
    // not turn the plugin's period of absence into a disappearance.
    let _ = sender.send(Err(lost)).await;
}

#[derive(Clone, Default)]
pub(super) struct Windows(Arc<Mutex<Choices>>);

#[derive(Default)]
struct Choices {
    // keyed by the native terminal ID, which is stable across foreground replacements
    canonical: HashMap<TargetId, PaneObservation>,
    // aliases currently backed by the native terminal instead of the plugin
    fallback: HashMap<TargetId, TargetId>,
    hidden: HashSet<TargetId>,
}

impl Windows {
    pub(super) fn hidden(&self, target: &TargetId) -> bool {
        self.0
            .lock()
            .expect("window choices")
            .hidden
            .contains(target)
    }

    pub(super) fn alias(&self, target: &TargetId) -> Option<(TargetId, PaneObservation)> {
        let choices = self.0.lock().expect("window choices");
        let native = choices.fallback.get(target)?;
        let observation = choices.canonical.get(native)?;
        Some((native.clone(), observation.clone()))
    }

    pub(super) fn project_native(
        &self,
        identities: Vec<azami_plugin::worker::NativeSessionIdentity>,
    ) -> Vec<azami_plugin::worker::NativeSessionIdentity> {
        let choices = self.0.lock().expect("window choices");
        identities
            .into_iter()
            .filter_map(|identity| {
                let Some(observation) = choices.canonical.get(&identity.target) else {
                    return Some(identity);
                };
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

    fn merge(&self, native: &Panes, plugin: &Panes) -> Panes {
        let mut choices = self.0.lock().expect("window choices");
        choices.canonical.retain(|target, observation| {
            native.contains_key(target)
                || plugin
                    .get(&observation.target)
                    .is_some_and(|pane| pane.observation.window_id == observation.window_id)
        });
        choices.fallback.clear();
        choices.hidden.clear();
        let mut current: Panes = plugin
            .iter()
            .filter(|(target, _)| !target.0.starts_with("tty:"))
            .map(|(target, pane)| (target.clone(), pane.clone()))
            .collect();
        for (target, local) in native {
            let counterpart = local.process.and_then(|process| {
                let mut same = plugin.values().filter(|pane| {
                    !pane.observation.target.0.starts_with("tty:") && pane.process == Some(process)
                });
                same.next().filter(|_| same.next().is_none())
            });
            let canonical = choices
                .canonical
                .entry(target.clone())
                .or_insert_with(|| counterpart.unwrap_or(local).observation.clone())
                .clone();

            if &canonical.target == target {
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
                if let (Some(session), Some(previous)) =
                    (&mut local.observation.session, &canonical.session)
                {
                    session.id.clone_from(&previous.id);
                }
                choices
                    .fallback
                    .insert(canonical.target.clone(), target.clone());
                current.insert(canonical.target, local);
            } else if let Some(other) = counterpart {
                // Keep the canonical slot but follow its current session.
                choices
                    .canonical
                    .insert(target.clone(), other.observation.clone());
            }
        }
        current
    }

    pub(super) async fn observe(
        &self,
        plain: &PlainClaude,
        terminal: Arc<dyn WorkerHost>,
    ) -> Result<ObservationSubscription, HostUnavailable> {
        let (native, plugin) = tokio::join!(plain.observe(), terminal.observe());
        let mut native = native?;
        let mut plugin = plugin.ok();
        let native_panes = initial(&mut native);
        let plugin_panes = plugin.as_mut().map_or_else(Panes::new, initial);
        let current = self.merge(&native_panes, &plugin_panes);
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
                native: native.updates,
                native_panes,
                plugin: receiver,
                plugin_panes,
                task,
                current,
                pending: VecDeque::new(),
                window_layout_changed: false,
            }),
        })
    }
}

struct Updates {
    windows: Windows,
    native: Box<dyn ObservationUpdates>,
    native_panes: Panes,
    plugin: mpsc::Receiver<Result<PluginView, ContinuityLost>>,
    plugin_panes: Panes,
    task: tokio::task::JoinHandle<()>,
    current: Panes,
    pending: VecDeque<ObservationChange>,
    window_layout_changed: bool,
}

impl Drop for Updates {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl ObservationUpdates for Updates {
    fn window_layout_changed(&self) -> bool {
        self.window_layout_changed && self.pending.is_empty()
    }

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
                self.window_layout_changed = tokio::select! {
                    change = self.native.next() => {
                        let change = change?;
                        if let ObservationChange::NativeWindowClosed(target) = &change {
                            self.pending.push_back(ObservationChange::NativeWindowClosed(target.clone()));
                        }
                        apply(&mut self.native_panes, change, &*self.native)?;
                        false
                    }
                    view = self.plugin.recv() => {
                        let view = view.ok_or(ContinuityLost::Disconnected)??;
                        self.plugin_panes = view.panes;
                        view.layout_changed
                    }
                };
                let view = self.windows.merge(&self.native_panes, &self.plugin_panes);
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
    fn preserves_native_window_across_plugin_start_and_stop() {
        let windows = Windows::default();
        let plain = TargetId("tty:plain".into());
        let native = Panes::from([pane("tty:plain", "tty:plain", 1)]);
        let plugin = Panes::from([pane("pane", "plugin-id", 1), pane("other", "other-id", 2)]);
        let initial = windows.merge(&native, &Panes::new());
        let running = windows.merge(&native, &plugin);
        assert_eq!(running.len(), 2);
        assert_eq!(running[&plain], initial[&plain]);
        assert!(windows.hidden(&TargetId("pane".into())));
        assert_eq!(windows.merge(&native, &Panes::new()), initial);
    }

    #[test]
    fn preserves_plugin_window_while_its_native_terminal_remains_live() {
        let windows = Windows::default();
        let native = Panes::from([pane("tty:plain", "tty:plain", 1)]);
        let first = Panes::from([pane("pane", "plugin-id", 1)]);
        let replacement = Panes::from([pane("pane", "restarted-plugin-id", 1)]);
        let initial = windows.merge(&native, &first);
        assert_eq!(windows.merge(&native, &Panes::new()), initial);
        let pane = TargetId("pane".into());
        assert_eq!(windows.alias(&pane).unwrap().0.0, "tty:plain");
        assert_eq!(windows.merge(&native, &replacement), initial);
        assert_eq!(
            windows.alias(&pane).unwrap().1.window_id.as_deref(),
            Some("plugin-id")
        );
    }
}
