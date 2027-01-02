//! Merge the native terminal view with an optional terminal plugin.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use azami_formation::PlainClaudeSession;
use azami_plugin::{
    HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot, ObservationSubscription,
    PaneObservation, SessionId, TargetId, WorkerHost,
    claude_process::{ProcessConversation, process_stamp, worker_effective_uid},
    worker::{ContinuityLost, EndedWindow, ObservationUpdates},
};
use tokio::sync::mpsc;

use crate::target_resolution::{Request, Target};

use super::{
    plain::PlainClaude,
    window_pins::{Alias, Leader, Pin, Process, WindowPins},
};

type Panes = HashMap<TargetId, Pane>;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Pane {
    observation: PaneObservation,
    process: Option<Process>,
    conversation_process: Option<Process>,
    conversation: Option<String>,
    terminal: Option<(TargetId, Leader)>,
    continuity_only: bool,
    owned: Option<azami_plugin::worker::OwnedLaunch>,
}

impl Pane {
    fn conversation(&self) -> Option<&str> {
        self.conversation.as_deref().or_else(|| {
            Some(PlainClaudeSession::parse(&self.observation.session.as_ref()?.id.0)?.conversation)
        })
    }

    fn read(mut observation: PaneObservation, updates: &dyn ObservationUpdates) -> Self {
        if !observation.kind.is_shared_terminal() {
            observation.alternate_target_id = None;
        }
        let target = &observation.target;
        let process = updates.qualified_foreground_process(target);
        let conversation = updates
            .foreground_claude_conversation(target)
            .map(str::to_owned);
        let terminal = process
            .filter(|_| {
                matches!(
                    observation.kind,
                    azami_plugin::worker::TargetKind::Adapter
                        | azami_plugin::worker::TargetKind::AdapterWithWindowSeating
                ) && conversation.is_some()
            })
            .and_then(|(pid, start)| {
                let (terminal, foreground) = super::native_foreground(pid)?;
                let same_process = process_stamp(pid, worker_effective_uid()?)?.0 == start;
                same_process.then_some((
                    terminal,
                    Leader(foreground.instance.0, foreground.instance.1),
                ))
            });
        Self {
            process,
            conversation_process: updates.conversation_process(target),
            conversation,
            terminal,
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
    sender: mpsc::Sender<PluginView>,
    terminal: Arc<dyn WorkerHost>,
) {
    loop {
        let view = if let Some(source) = &mut subscription {
            let change = source.updates.next().await;
            if change
                .and_then(|change| apply(&mut panes, change, &*source.updates))
                .is_ok()
            {
                // A move may remove the old target first. Merge only the whole refresh.
                if source.updates.refresh_has_pending_changes() {
                    continue;
                }
                PluginView {
                    panes: panes.clone(),
                    layout_changed: source.updates.window_layout_changed(),
                }
            } else {
                // Loss withdraws the plugin evidence without declaring its windows closed.
                subscription = None;
                panes.clear();
                PluginView {
                    panes: Panes::new(),
                    layout_changed: false,
                }
            }
        } else {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let Ok(mut source) = terminal.observe().await else {
                continue;
            };
            panes = initial(&mut source);
            subscription = Some(source);
            PluginView {
                panes: panes.clone(),
                layout_changed: true,
            }
        };
        if sender.send(view).await.is_err() {
            return;
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Windows {
    choices: Arc<Mutex<Choices>>,
    pins: Option<Arc<WindowPins>>,
    publishes_observations: bool,
    plain: Option<PlainClaude>,
}

#[derive(Clone)]
struct Choice {
    observation: PaneObservation,
    alias: Option<Alias>,
    process: Option<Process>,
    leader: Option<Leader>,
}

impl Choice {
    fn pending(&self) -> Pane {
        let mut observation = self.observation.clone();
        observation.alternate_target_id = None;
        observation.session = None;
        Pane {
            observation,
            process: self.process,
            conversation_process: None,
            conversation: None,
            terminal: None,
            continuity_only: true,
            owned: None,
        }
    }
}

impl Alias {
    fn matches(&self, conversation: &ProcessConversation) -> bool {
        self.process == (conversation.pid, conversation.generation)
            && self.verified_conversation.as_deref() == Some(conversation.session_id.as_str())
    }
}

#[derive(Default)]
struct Choices {
    // keyed by the native terminal ID, which is stable across foreground replacements
    canonical: HashMap<TargetId, Choice>,
    // aliases currently backed by the native terminal instead of the plugin
    fallback: HashMap<TargetId, TargetId>,
    hidden: HashSet<TargetId>,
    resolved_adapters: HashMap<TargetId, Target>,
}

impl Windows {
    pub(super) fn persistent(directory: PathBuf, publishes_observations: bool) -> Self {
        Self {
            pins: Some(Arc::new(WindowPins(directory))),
            publishes_observations,
            ..Self::default()
        }
    }

    fn restore_pins(&self, pins: Vec<Pin>) {
        use azami_plugin::worker::TargetKind;

        let mut choices = self.choices.lock().expect("window choices");
        for Pin {
            terminal,
            leader,
            process,
            alias,
        } in pins
        {
            choices
                .canonical
                .entry(TargetId(terminal.clone()))
                .or_insert_with(|| {
                    let (target, window_id, kind) = alias.as_ref().map_or_else(
                        || {
                            (
                                terminal.clone(),
                                terminal.clone(),
                                TargetKind::NativeTerminal,
                            )
                        },
                        |alias| {
                            (
                                alias.target.clone(),
                                alias.window.clone(),
                                TargetKind::Adapter,
                            )
                        },
                    );
                    Choice {
                        observation: PaneObservation {
                            alternate_target_id: None,
                            kind,
                            target: TargetId(target),
                            label: None,
                            workspace_id: None,
                            window_id: Some(window_id),
                            session: None,
                        },
                        alias,
                        process: Some(process),
                        leader: Some(leader),
                    }
                });
        }
    }

    fn forget_closed_terminal(&self, terminal: &TargetId) {
        self.choices
            .lock()
            .expect("window choices")
            .canonical
            .remove(terminal);
    }

    pub(super) fn resolve(&self, request: &Request) -> Vec<Target> {
        let choices = self.choices.lock().expect("window choices");
        if request.sources.is_empty() {
            return choices.resolved_adapters.values().cloned().collect();
        }
        request
            .sources
            .iter()
            .filter_map(|source| {
                choices
                    .resolved_adapters
                    .get(&TargetId(source.clone()))
                    .cloned()
            })
            .collect()
    }

    /// The published address of each requested terminal that this Worker has settled.
    pub(super) fn resolve_terminals(&self, request: &Request) -> Vec<Target> {
        let choices = self.choices.lock().expect("window choices");
        request
            .sources
            .iter()
            .filter_map(|source| {
                let published = &choices
                    .canonical
                    .get(&TargetId(source.clone()))?
                    .observation;
                Some(Target {
                    source: source.clone(),
                    source_session: None,
                    source_window: None,
                    target: published.target.0.clone(),
                    session: None,
                    window: published.window_id.clone(),
                    shared_terminal: false,
                })
            })
            .collect()
    }

    pub(super) fn hidden(&self, target: &TargetId) -> bool {
        self.choices
            .lock()
            .expect("window choices")
            .hidden
            .contains(target)
    }

    pub(super) fn alias(&self, target: &TargetId) -> Option<(TargetId, Alias)> {
        let choices = self.choices.lock().expect("window choices");
        let native = choices.fallback.get(target)?;
        let proof = choices.canonical.get(native)?.alias.as_ref()?;
        Some((native.clone(), proof.clone()))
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
                if observation.target == identity.target {
                    return Some(identity);
                }
                let proof = choice.alias.as_ref().filter(|alias| {
                    alias.verified_conversation.as_deref() == Some(identity.id.as_str())
                })?;
                let binding = SessionId(proof.binding.clone());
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
        pins: Option<&WindowPins>,
        evidence: impl Fn(&TargetId) -> Option<(Leader, ProcessConversation)>,
    ) -> Panes {
        let mut choices = self.choices.lock().expect("window choices");
        choices.fallback.clear();
        let mut resolved = HashMap::new();
        let mut unverified = HashSet::new();
        choices.hidden.clear();
        let mut current: Panes = plugin
            .iter()
            .filter(|(target, pane)| {
                !target.0.starts_with("tty:") && !pane.observation.kind.is_shared_terminal()
            })
            .map(|(target, pane)| (target.clone(), pane.clone()))
            .collect();
        let mut shared_aliases = HashMap::new();
        for pane in plugin
            .values()
            .filter(|pane| pane.observation.kind.is_shared_terminal())
        {
            if let Some(target) = pane.observation.alternate_target_id.as_deref() {
                shared_aliases
                    .entry(target)
                    .and_modify(|unique| *unique = None)
                    .or_insert(Some(&pane.observation));
            }
        }
        let mut counterparts = HashMap::new();
        for (_, pane) in plugin
            .iter()
            .filter(|(target, _)| current.contains_key(*target))
        {
            if let Some(process) = pane.process {
                counterparts
                    .entry(process)
                    .and_modify(|unique| *unique = None)
                    .or_insert(Some(pane));
            }
        }
        let ambiguous = |process: Option<Process>| {
            process.is_some_and(|process| matches!(counterparts.get(&process), Some(None)))
        };
        current.retain(|target, pane| {
            if ambiguous(pane.process) {
                choices.hidden.insert(target.clone());
                false
            } else {
                true
            }
        });
        let alias_may_still_own_target = |target: &TargetId, process| {
            plugin
                .get(target)
                .and_then(|pane| pane.process)
                .is_none_or(|current| Some(current) == process)
        };
        let Choices {
            canonical, hidden, ..
        } = &mut *choices;
        canonical.retain(|target, choice| {
            let observation = &choice.observation;
            if let Some(alias) = &choice.alias
                && ambiguous(Some(alias.process))
            {
                if alias_may_still_own_target(&observation.target, Some(alias.process)) {
                    current.remove(&observation.target);
                    hidden.insert(observation.target.clone());
                }
                return true;
            }
            native.contains_key(target)
                || plugin
                    .get(&observation.target)
                    .is_some_and(|pane| pane.observation.window_id == observation.window_id)
                || choice.leader.is_some_and(|leader| !leader.ended())
        });

        // A qualified adapter can establish the initial address before the
        // native socket is discovered. The OS terminal identity records which
        // native view must later agree with that choice.
        for pane in counterparts.values().flatten() {
            let Some((terminal, leader)) = pane.terminal.as_ref() else {
                continue;
            };
            if native.contains_key(terminal) || choices.canonical.contains_key(terminal) {
                continue;
            }
            let (Some(process), Some(conversation), Some(window), Some(session)) = (
                pane.process,
                pane.conversation.as_ref(),
                pane.observation.window_id.as_ref(),
                pane.observation.session.as_ref(),
            ) else {
                continue;
            };
            let alias = Alias {
                target: pane.observation.target.0.clone(),
                window: window.clone(),
                binding: session.id.0.clone(),
                process,
                verified_conversation: Some(conversation.clone()),
            };
            if let Some(pins) = pins
                && self.publishes_observations
                && let Err(error) = pins.save(&terminal.0, *leader, process, Some(&alias))
            {
                window_store_error(error);
            }
            choices.canonical.insert(
                terminal.clone(),
                Choice {
                    observation: pane.observation.clone(),
                    alias: Some(alias),
                    process: Some(process),
                    leader: Some(*leader),
                },
            );
        }

        // The saved address survives incomplete observation of either source.
        // A matching adapter can use the original address directly. Other
        // addresses remain hidden until the native route proves continuity.
        let Choices {
            canonical,
            hidden,
            resolved_adapters,
            ..
        } = &mut *choices;
        let resolved_at_adapter_address = |pane: &Pane| {
            resolved_adapters
                .get(&pane.observation.target)
                .is_some_and(|prior| {
                    prior.source == prior.target
                        && prior.source_window.is_some()
                        && prior.source_window == prior.window
                        && prior.source_session == prior.session
                        && prior.source_window == pane.observation.window_id
                        && pane.observation.session.as_ref().is_some_and(|session| {
                            prior.source_session.as_ref() == Some(&session.id.0)
                        })
                })
        };
        for (terminal, choice) in canonical {
            let address = &choice.observation;
            if let Some(held) = current.get_mut(&address.target)
                && held.continuity_only
                && held.observation.window_id != address.window_id
                && !resolved_at_adapter_address(held)
            {
                // An incomplete read cannot transfer the pinned pane to a different window.
                *held = choice.pending();
                hidden.insert(address.target.clone());
            }
            if let Some(alternate) = address
                .alternate_target_id
                .as_ref()
                .map(|id| TargetId(id.clone()))
                && current
                    .get(&alternate)
                    .is_some_and(|pane| pane.continuity_only && !resolved_at_adapter_address(pane))
            {
                // The last verified counterpart does not become a separate window in a gap.
                current.remove(&alternate);
                hidden.insert(alternate);
            }
            if native.contains_key(terminal) {
                continue;
            }
            if let Some(other) = choice
                .process
                .and_then(|process| counterparts.get(&process).copied().flatten())
                .or_else(|| {
                    counterparts.values().flatten().copied().find(|pane| {
                        pane.terminal
                            .as_ref()
                            .is_some_and(|(seen, _)| seen == terminal)
                    })
                })
            {
                if address.target == other.observation.target
                    && address.window_id == other.observation.window_id
                {
                    continue;
                }
                current.remove(&other.observation.target);
                hidden.insert(other.observation.target.clone());
                if address.target == *terminal {
                    choice.observation.alternate_target_id =
                        Some(other.observation.target.0.clone());
                }
            }
            current
                .entry(choice.observation.target.clone())
                .or_insert_with(|| choice.pending());
        }
        for (target, local) in native {
            if local.observation.kind.is_shared_terminal() {
                let mut local = local.clone();
                if let Some(alias) = shared_aliases.get(target.0.as_str()).copied().flatten()
                    && alias.kind == local.observation.kind
                    // Both sources read the same receiver. The native poll can
                    // see its new activity before the adapter refreshes, and it
                    // alone follows the conversation from an ended window.
                    && match (&alias.session, &local.observation.session) {
                        (Some(adapter), Some(native)) => {
                            adapter.id == native.id && adapter.agent_label == native.agent_label
                        }
                        (None, None) => true,
                        _ => false,
                    }
                {
                    local.observation.alternate_target_id = Some(alias.target.0.clone());
                    local.observation.label.clone_from(&alias.label);
                    resolved.insert(alias.target.clone(), resolution(alias, &local.observation));
                }
                current.insert(target.clone(), local);
                continue;
            }
            if local
                .observation
                .session
                .as_ref()
                .is_some_and(|session| session.agent_label.as_deref() == Some("codex"))
            {
                // Native Codex already has a stable terminal address and its own launch proof.
                current.insert(target.clone(), local.clone());
                continue;
            }
            let counterpart = local
                .process
                .and_then(|process| counterparts.get(&process).copied().flatten());
            let evidence = evidence(target)
                .filter(|(_, owner)| local.process == Some((owner.pid, owner.generation)));
            if self.pins.is_some() && evidence.is_none() {
                if let Some(other) = counterpart {
                    unverified.insert(other.observation.target.clone());
                }
                if let Some(choice) = choices.canonical.get(target) {
                    if let Some(other) = counterpart {
                        current.remove(&other.observation.target);
                    }
                    current
                        .entry(choice.observation.target.clone())
                        .or_insert_with(|| choice.pending());
                }
                continue;
            }
            let fresh_alias = counterpart
                .zip(evidence.as_ref())
                .and_then(|(other, (_, owner))| {
                    if other.conversation.as_deref() != Some(owner.session_id.as_str()) {
                        return None;
                    }
                    Some(Alias {
                        target: other.observation.target.0.clone(),
                        window: other.observation.window_id.clone()?,
                        binding: other.observation.session.as_ref()?.id.0.clone(),
                        process: (owner.pid, owner.generation),
                        verified_conversation: Some(owner.session_id.clone()),
                    })
                });
            let choice = match choices.canonical.entry(target.clone()) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let persistent = pins.zip(evidence.as_ref());
                    let saved = persistent.map(|(pins, (leader, _))| pins.load(&target.0, *leader));
                    if matches!(saved, None | Some(Ok(None)))
                        && fresh_alias.is_none()
                        && counterpart.is_some_and(|other| other.observation.window_id.is_some())
                        && !ambiguous(local.process)
                    {
                        if let Some(other) = counterpart
                            && let Some(pending) = current.get_mut(&other.observation.target)
                        {
                            pending.observation.session = None;
                        }
                        continue;
                    }
                    let first = if self.pins.is_some()
                        && self.publishes_observations
                        && fresh_alias.is_none()
                    {
                        local
                    } else {
                        counterpart.unwrap_or(local)
                    };
                    let mut chosen = Choice {
                        observation: first.observation.clone(),
                        alias: fresh_alias.clone(),
                        process: local.process,
                        leader: evidence.as_ref().map(|(leader, _)| *leader),
                    };
                    if let Some(((pins, (leader, owner)), saved)) = persistent.zip(saved) {
                        match saved {
                            Ok(Some((process, None))) => {
                                chosen.process = Some(process);
                                chosen.observation = local.observation.clone();
                                chosen.alias = None;
                            }
                            Ok(Some((_, Some(saved)))) => {
                                chosen.observation = local.observation.clone();
                                chosen.observation.target = TargetId(saved.target.clone());
                                chosen.observation.window_id = Some(saved.window.clone());
                                chosen.observation.session =
                                    chosen.observation.session.filter(|_| saved.matches(owner));
                                if let Some(session) = &mut chosen.observation.session {
                                    session.id = SessionId(saved.binding.clone());
                                    session.ended_predecessor = None;
                                }
                                chosen.alias = Some(saved);
                            }
                            Ok(None) if self.publishes_observations => {
                                if let Err(error) = pins.save(
                                    &target.0,
                                    *leader,
                                    (owner.pid, owner.generation),
                                    chosen.alias.as_ref(),
                                ) {
                                    window_store_error(error);
                                }
                            }
                            Ok(None) => {}
                            Err(error) => {
                                // Keep the same live choice as on a first observation.
                                window_store_error(error);
                            }
                        }
                    }
                    entry.insert(chosen)
                }
            };
            if ambiguous(local.process)
                || choice
                    .alias
                    .as_ref()
                    .is_some_and(|alias| ambiguous(Some(alias.process)))
            {
                // The independently qualified native route can stay usable
                // only when it already owns this address.
                let alias_target = choice.observation.target.clone();
                let alias_process = choice
                    .alias
                    .as_ref()
                    .map(|alias| alias.process)
                    .or(choice.process);
                if alias_target != *target {
                    let pending = choice.pending();
                    choices.fallback.remove(&alias_target);
                    if alias_may_still_own_target(&alias_target, alias_process) {
                        choices.hidden.insert(alias_target.clone());
                        current.insert(alias_target, pending);
                    }
                } else if evidence.is_some() {
                    current.insert(target.clone(), local.clone());
                } else {
                    current.insert(target.clone(), choice.pending());
                }
                continue;
            }
            if choice.observation.target == *target && choice.process != local.process {
                if let Some((pins, (leader, owner))) = pins.zip(evidence.as_ref())
                    && self.publishes_observations
                    && let Err(error) =
                        pins.save(&target.0, *leader, (owner.pid, owner.generation), None)
                {
                    window_store_error(error);
                }
                choice.process = local.process;
                choice.observation.alternate_target_id = None;
            }
            // Refresh conversation evidence at the adopted address. A restarted
            // adapter can confirm the same foreground without changing that address.
            let same_adapter_window = counterpart.filter(|other| {
                other.observation.target == choice.observation.target
                    && other.observation.window_id == choice.observation.window_id
            });
            let refreshed = fresh_alias.clone().and_then(|mut proof| {
                if same_adapter_window.is_none() {
                    let previous = choice
                        .alias
                        .as_ref()
                        .filter(|old| old.process == proof.process)?;
                    proof.target.clone_from(&previous.target);
                    proof.window.clone_from(&previous.window);
                }
                Some(proof)
            });
            let mut conflicting_conversation = false;
            if let Some(alias) = refreshed {
                if choice.alias.as_ref() != Some(&alias)
                    && let Some((pins, (leader, owner))) = pins.zip(evidence.as_ref())
                    && self.publishes_observations
                    && let Err(error) = pins.save(
                        &target.0,
                        *leader,
                        (owner.pid, owner.generation),
                        Some(&alias),
                    )
                {
                    window_store_error(error);
                }
                if let Some(other) = same_adapter_window {
                    choice.observation = other.observation.clone();
                }
                choice.process = Some(alias.process);
                choice.alias = Some(alias);
            } else if let Some(other) = same_adapter_window
                && let Some(pane) = current.get_mut(&other.observation.target)
            {
                // Both sources see the process and disagree about its conversation.
                pane.observation.session = None;
                conflicting_conversation = true;
            }
            if &choice.observation.target == target
                && let Some(other) = counterpart.filter(|_| fresh_alias.is_some())
            {
                choice.observation.alternate_target_id = Some(other.observation.target.0.clone());
            }
            let canonical = choice.observation.clone();
            let fallback_binding = choice
                .alias
                .as_ref()
                .filter(|alias| {
                    evidence
                        .as_ref()
                        .is_some_and(|(_, owner)| alias.matches(owner))
                })
                .map(|alias| alias.binding.clone());
            // A saved alias cannot make an ambiguous plugin target usable.
            if choices.hidden.contains(&canonical.target) {
                continue;
            }
            if conflicting_conversation {
                choices.hidden.insert(canonical.target.clone());
            }

            if &canonical.target == target {
                let mut local = local.clone();
                if let Some(other) = counterpart {
                    current.remove(&other.observation.target);
                    choices.hidden.insert(other.observation.target.clone());
                    if fresh_alias.is_some() {
                        local.observation.alternate_target_id = canonical.alternate_target_id;
                        local.observation.label.clone_from(&other.observation.label);
                        if let (Some(local_session), Some(adapter_session)) =
                            (&mut local.observation.session, &other.observation.session)
                        {
                            local_session.activity.clone_from(&adapter_session.activity);
                        }
                        resolved.insert(
                            other.observation.target.clone(),
                            resolution(&other.observation, &local.observation),
                        );
                    }
                }
                current.insert(target.clone(), local);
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
                if let (Some(session), Some(binding)) =
                    (&mut local.observation.session, fallback_binding)
                {
                    session.id = SessionId(binding);
                    session.ended_predecessor = None;
                    choices
                        .fallback
                        .insert(canonical.target.clone(), target.clone());
                    if let Some(other) = counterpart
                        && fresh_alias.is_some()
                    {
                        local.observation.label.clone_from(&other.observation.label);
                        resolved.insert(
                            other.observation.target.clone(),
                            resolution(&other.observation, &local.observation),
                        );
                    }
                } else {
                    local.observation.session = None;
                }
                current.insert(canonical.target, local);
            }
        }
        for (source, pane) in plugin {
            // A native alias cannot refresh an adapter window that was not read.
            if pane.continuity_only
                && let Some(published) = current.get_mut(source)
                && published.observation.window_id == pane.observation.window_id
            {
                published.continuity_only = true;
                if let Some(session) = &mut published.observation.session {
                    session.window_rebind_verified = false;
                    session.ended_predecessor = None;
                }
            }
            if let Some(published) = current.get(source)
                && !choices.hidden.contains(source)
                && !unverified.contains(source)
                && (pane.process.is_none() || pane.observation.session.is_some())
                && published.observation.session == pane.observation.session
                && published.observation.window_id == pane.observation.window_id
            {
                resolved.insert(
                    source.clone(),
                    resolution(&pane.observation, &published.observation),
                );
            }
        }
        choices.resolved_adapters = resolved;
        // Remember the address that was published, regardless of which source saw it first.
        if let Some(plain) = &self.plain {
            let mut blocked = plain.rebind_blocks.borrow().clone();
            let mut seen = HashSet::new();
            blocked.extend(
                current
                    .values()
                    .filter_map(Pane::conversation)
                    .filter(|conversation| !seen.insert(*conversation))
                    .map(str::to_owned),
            );
            blocked.extend(plugin.values().filter_map(|pane| {
                let session = pane.observation.session.as_ref()?;
                (!session.window_rebind_verified)
                    .then_some(pane.conversation()?)
                    .map(str::to_owned)
            }));
            for pane in current.values_mut() {
                let (Some(conversation), Some(process), Some(window), Some(session)) = (
                    pane.conversation().map(str::to_owned),
                    pane.process,
                    pane.observation.window_id.as_ref(),
                    pane.observation.session.as_mut(),
                ) else {
                    continue;
                };
                if !session.window_rebind_verified || blocked.contains(&conversation) {
                    session.window_rebind_verified = false;
                    session.ended_predecessor = None;
                    pane.conversation_process = None;
                    continue;
                }
                let ended = plain.follow_published(&conversation, process, || EndedWindow {
                    destination_alias: None,
                    pane_id: pane.observation.target.0.clone(),
                    session_id: session.id.0.clone(),
                    window_id: window.clone(),
                });
                // Same-format adapter recovery needs the observer's own source proof.
                if PlainClaudeSession::parse(&session.id.0).is_some()
                    || ended
                        .as_ref()
                        .is_some_and(|old| PlainClaudeSession::parse(&old.session_id).is_some())
                {
                    session.ended_predecessor = ended;
                }
                // The history matched the conversation, so the adapter need not list the new window.
                if PlainClaudeSession::parse(&session.id.0).is_some()
                    && let Some(ended) = session.ended_predecessor.as_deref_mut()
                    && PlainClaudeSession::parse(&ended.session_id).is_none()
                    && !plugin
                        .values()
                        .any(|pane| pane.observation.window_id.as_ref() == Some(&ended.window_id))
                {
                    ended.destination_alias = Some(ended.session_id.clone());
                }
            }
        }
        current
    }

    pub(super) async fn observe(
        &self,
        plain: &PlainClaude,
        terminal: Arc<dyn WorkerHost>,
    ) -> Result<ObservationSubscription, HostUnavailable> {
        let pins = if let Some(pins) = self.pins.clone() {
            match tokio::task::spawn_blocking(move || pins.prepare().map(|known| (pins, known)))
                .await
                .map_err(io::Error::other)
                .and_then(|result| result)
            {
                Ok((pins, known)) => {
                    self.restore_pins(known);
                    Some(pins)
                }
                Err(error) => {
                    window_store_error(error);
                    None
                }
            }
        } else {
            None
        };
        let (native, plugin) = tokio::join!(plain.observe(true), terminal.observe());
        let mut native = native?;
        let mut plugin = plugin.ok();
        let native_panes = initial(&mut native);
        let plugin_panes = plugin.as_mut().map_or_else(Panes::new, initial);
        let mut windows = self.clone();
        windows.plain = Some(plain.clone());
        let current = windows.merge(&native_panes, &plugin_panes, pins.as_deref(), |target| {
            plain.window_evidence(target)
        });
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
                windows,
                pins,
                plain: plain.clone(),
                native_blocks: plain.rebind_blocks.subscribe(),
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

fn resolution(source: &PaneObservation, adopted: &PaneObservation) -> Target {
    let session =
        |observation: &PaneObservation| observation.session.as_ref().map(|s| s.id.0.clone());
    Target {
        source: source.target.0.clone(),
        source_session: session(source),
        source_window: source.window_id.clone(),
        target: adopted.target.0.clone(),
        session: session(adopted),
        window: adopted.window_id.clone(),
        shared_terminal: adopted.kind.is_shared_terminal(),
    }
}

fn window_store_error(error: io::Error) {
    crate::diagnostics::emit(
        crate::diagnostics::Priority::Cause,
        format_args!("Claude window choice is unavailable: {}", error.kind()),
    );
}

struct Updates {
    windows: Windows,
    pins: Option<Arc<WindowPins>>,
    plain: PlainClaude,
    native_blocks: tokio::sync::watch::Receiver<HashSet<String>>,
    native: Box<dyn ObservationUpdates>,
    native_panes: Panes,
    plugin: mpsc::Receiver<PluginView>,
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

    fn foreground_claude_conversation(&self, target: &TargetId) -> Option<&str> {
        self.current.get(target)?.conversation()
    }

    fn conversation_process(&self, target: &TargetId) -> Option<Process> {
        self.current.get(target)?.conversation_process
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
                    biased;
                    change = self.native.next() => {
                        let change = change?;
                        if let ObservationChange::NativeWindowClosed(target) = &change {
                            self.windows.forget_closed_terminal(target);
                            self.pending.push_back(ObservationChange::NativeWindowClosed(target.clone()));
                        }
                        apply(&mut self.native_panes, change, &*self.native)?;
                        if self.native.refresh_has_pending_changes() {
                            continue;
                        }
                        false
                    }
                    _ = self.native_blocks.changed() => false,
                    view = self.plugin.recv() => {
                        let view = view.ok_or(ContinuityLost::Disconnected)?;
                        self.plugin_panes = view.panes;
                        view.layout_changed
                    }
                };
                let view = self.windows.merge(
                    &self.native_panes,
                    &self.plugin_panes,
                    self.pins.as_deref(),
                    |target| self.plain.window_evidence(target),
                );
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
    use crate::SYNTHETIC_PID;

    const OTHER_SYNTHETIC_PID: u32 = SYNTHETIC_PID + 1;

    fn pane(target: &str, window_id: &str, pid: u32) -> (TargetId, Pane) {
        let target = TargetId(target.into());
        let observation = PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: target.clone(),
            window_id: Some(window_id.into()),
            workspace_id: None,
            label: None,
            session: Some(SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: false,
                id: SessionId(format!("session-{pid}")),
                agent_label: Some("claude-code".into()),
                activity: None,
            }),
        };
        (
            target,
            Pane {
                observation,
                process: Some((pid, NonZeroU64::MIN)),
                conversation_process: None,
                conversation: Some("conversation".into()),
                terminal: None,
                continuity_only: false,
                owned: None,
            },
        )
    }

    #[tokio::test]
    async fn a_canceled_native_refresh_cannot_strand_a_live_adapter_seat() {
        use super::super::plain::BEFORE_NATIVE_OBSERVATION_PUBLICATION;
        use std::{fs, time::Duration};

        let root = tempfile::tempdir_in("/tmp").unwrap();
        let sessions = root.path().join("sessions");
        fs::create_dir(&sessions).unwrap();
        let socket = root.path().join("claude.sock");
        let mut peer = crate::test_terminal::TerminalPeer::spawn_with_config(
            "accept",
            Some(&socket),
            Some(root.path()),
        );
        let pid = peer.ready()[0];
        let registration = sessions.join(format!("{pid}.json"));
        let conversation = "5181e7a3-b2e9-4b9c-bded-360f158dbaaa";
        fs::write(
            &registration,
            serde_json::json!({"pid": pid, "sessionId": conversation, "messagingSocketPath": socket})
                .to_string(),
        )
        .unwrap();

        let plain = PlainClaude::from_test_config(root.path().into());
        let mut native = plain.observe(true).await.unwrap();
        let native_panes = initial(&mut native);
        let (tty, local) = native_panes.iter().next().unwrap();
        let tty = tty.clone();
        let (leader, _) = plain.window_evidence(&tty).unwrap();
        let (target, mut adapter) = pane("claude-pane", "claude-window", pid);
        adapter.process = local.process;
        adapter.conversation = Some(conversation.into());
        adapter.terminal = Some((tty.clone(), leader));
        let binding = adapter.observation.session.clone().unwrap().id;
        let (codex_id, mut codex) = pane("codex-pane", "codex-window", OTHER_SYNTHETIC_PID);
        codex.observation.session.as_mut().unwrap().agent_label = Some("codex".into());
        codex.conversation = None;
        let plugin_panes = Panes::from([
            (target.clone(), adapter.clone()),
            (codex_id.clone(), codex.clone()),
        ]);
        let mut windows = Windows::persistent(root.path().join("pins"), true);
        windows.plain = Some(plain.clone());
        let pins = windows.pins.clone();
        pins.as_ref().unwrap().prepare().unwrap();
        let view = windows.merge(&native_panes, &plugin_panes, pins.as_deref(), |target| {
            plain.window_evidence(target)
        });
        assert_eq!(
            view[&target].observation.session.as_ref().unwrap().id,
            binding
        );

        let (sender, plugin) = mpsc::channel(1);
        let mut updates = Updates {
            windows,
            pins,
            plain: plain.clone(),
            native_blocks: plain.rebind_blocks.subscribe(),
            native: native.updates,
            native_panes,
            plugin,
            plugin_panes,
            task: tokio::spawn(std::future::pending()),
            current: view,
            pending: VecDeque::new(),
            window_layout_changed: false,
        };
        let gate = Arc::new((tokio::sync::Notify::new(), tokio::sync::Notify::new()));
        let hidden_registration = root.path().join("registration-in-flight");
        fs::rename(&registration, &hidden_registration).unwrap();
        adapter.observation.label = Some("Updated pane".into());
        tokio::time::timeout(Duration::from_secs(5), async {
            let (change, ()) = tokio::join!(
                BEFORE_NATIVE_OBSERVATION_PUBLICATION.scope(gate.clone(), updates.next()),
                async {
                    gate.0.notified().await;
                    sender.send(PluginView {
                        panes: Panes::from([(target.clone(), adapter.clone()), (codex_id.clone(), codex.clone())]),
                        layout_changed: false,
                    }).await.ok().unwrap();
                },
            );
            assert!(matches!(change.unwrap(), ObservationChange::PaneUpdated(pane) if pane.target == target));
            fs::rename(&hidden_registration, &registration).unwrap();
            // Finish the first recovered native scan, then stop the following scan
            // before publication. Neither changes the last published native pane.
            tokio::select! {
                change = BEFORE_NATIVE_OBSERVATION_PUBLICATION.scope(gate.clone(), updates.next()) =>
                    panic!("unexpected native change while restoring the same evidence: {change:?}"),
                () = async {
                    gate.0.notified().await;
                    gate.1.notify_one();
                    gate.0.notified().await;
                } => {}
            }
        }).await.unwrap();

        assert!(plain.window_evidence(&tty).is_some());
        assert_eq!(updates.current[&codex_id], codex);
        assert_eq!(
            updates.current[&target]
                .observation
                .session
                .as_ref()
                .map(|session| &session.id),
            Some(&binding),
            "a canceled scan must not strand the same seat after the evidence returns",
        );

        // Repeated cancellation keeps the previous view while local caller
        // qualification must still use the actual conversation and process.
        let old_native = plain.identities().pop().unwrap().binding;
        let caller = super::super::ClaudeHost {
            plain: plain.clone(),
            ..super::super::ClaudeHost::new(None)
        };
        let cancel_scan = async |native: &mut dyn ObservationUpdates| {
            tokio::time::timeout(Duration::from_secs(5), async {
                tokio::select! {
                    change = BEFORE_NATIVE_OBSERVATION_PUBLICATION.scope(gate.clone(), native.next()) =>
                        panic!("native scan published before the test canceled it: {change:?}"),
                    () = gate.0.notified() => {}
                }
            }).await.unwrap();
        };
        let mut replacement: serde_json::Value =
            serde_json::from_slice(&fs::read(&registration).unwrap()).unwrap();
        replacement["sessionId"] = "28f03794-4d97-44fa-b09d-fb955f72b204".into();
        fs::write(&registration, replacement.to_string()).unwrap();
        for _ in 0..2 {
            cancel_scan(updates.native.as_mut()).await;
            assert_eq!(plain.identities()[0].binding, old_native);
            assert!(
                caller
                    .member_binding_at(&tty, Some(&old_native))
                    .await
                    .unwrap()
                    .is_none()
            );
            assert_ne!(
                caller.member_binding_at(&tty, None).await.unwrap().unwrap(),
                old_native
            );
        }
        drop(peer);
        for _ in 0..2 {
            cancel_scan(updates.native.as_mut()).await;
            assert_eq!(plain.identities()[0].binding, old_native);
            assert!(
                caller
                    .member_binding_at(&tty, None)
                    .await
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[tokio::test]
    async fn an_unverified_native_peer_still_blocks_mixed_recovery() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir_in("/tmp").unwrap();
        let sessions = root.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        let conversation = "5181e7a3-b2e9-4b9c-bded-360f158dbaaa";
        let register = |name, mode| {
            let socket = root.path().join(name);
            let mut terminal = crate::test_terminal::TerminalPeer::spawn_with_config(
                mode,
                Some(&socket),
                Some(root.path()),
            );
            let pid = terminal.ready()[0];
            let peer = (mode == "idle").then(|| {
                let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
                std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
                listener
            });
            std::fs::write(
                sessions.join(format!("{pid}.json")),
                serde_json::json!({"pid": pid, "sessionId": conversation, "messagingSocketPath": socket})
                    .to_string(),
            ).unwrap();
            (terminal, peer)
        };
        let (old, _) = register("old.sock", "accept");
        let plain = PlainClaude::from_test_config(root.path().into());
        let windows = Windows {
            plain: Some(plain.clone()),
            ..Windows::default()
        };
        let mut before = plain.observe(true).await.unwrap();
        let before = windows.merge(&initial(&mut before), &Panes::new(), None, |id| {
            plain.window_evidence(id)
        });
        let source = before.values().next().unwrap().observation.target.clone();
        drop(old);
        let (_replacement, _) = register("new.sock", "accept");
        let (competing, _unqualified_endpoint) = register("unverified.sock", "idle");
        let mut with_competitor = plain.observe(true).await.unwrap();
        let native = initial(&mut with_competitor);
        assert_eq!(native.len(), 1, "competing peer must stay unpublished");
        let current = native.values().next().unwrap();
        let id = &current.observation.target;
        let (leader, owner) = plain.window_evidence(id).unwrap();
        let (adapter_id, mut adapter) = pane("B", "window-B", owner.pid);
        adapter.process = current.process;
        adapter.conversation = Some(conversation.into());
        adapter.terminal = Some((id.clone(), leader));
        adapter
            .observation
            .session
            .as_mut()
            .unwrap()
            .window_rebind_verified = true;
        let adapter = Panes::from([(adapter_id, adapter)]);
        let merged = windows.merge(&native, &adapter, None, |id| plain.window_evidence(id));
        let session = merged
            .values()
            .next()
            .unwrap()
            .observation
            .session
            .as_ref()
            .unwrap();
        assert!(
            session.ended_predecessor.is_none(),
            "an unpublished competitor must veto the move"
        );

        drop(competing);
        let mut clear = plain.observe(true).await.unwrap();
        let merged = windows.merge(&initial(&mut clear), &adapter, None, |id| {
            plain.window_evidence(id)
        });
        let ended = merged
            .values()
            .next()
            .unwrap()
            .observation
            .session
            .as_ref()
            .unwrap()
            .ended_predecessor
            .as_ref()
            .unwrap();
        assert_eq!(ended.pane_id, source.0);
    }

    #[test]
    fn reopened_claude_follows_the_published_address_in_either_order() {
        use azami_formation::PlainClaudeSession;
        use azami_plugin::worker::TargetKind;

        let uid = worker_effective_uid().unwrap();
        let pid = std::process::id();
        let stamp = process_stamp(pid, uid).unwrap().0;
        let leader = Leader(pid, stamp);
        let empty = Panes::new();
        for starts_native in [false, true] {
            for returns_native in [false, true] {
                for first_gap_native in [false, true] {
                    for (other_conversation, duplicate, old_alive, replace_worker) in [
                        (false, false, false, false),
                        (true, false, false, false),
                        (false, true, false, false),
                        (false, false, true, false),
                        (false, false, false, true),
                    ] {
                        let mut windows = Windows {
                            plain: Some(PlainClaude::default()),
                            ..Windows::default()
                        };
                        let mut expected: Option<(String, String, String)> = None;
                        for (generation, native_first) in
                            [starts_native, !starts_native, returns_native]
                                .into_iter()
                                .enumerate()
                        {
                            let conversation = if generation == 2 && other_conversation {
                                "other"
                            } else {
                                "conversation"
                            };
                            let start = if old_alive && generation == 1 {
                                stamp
                            } else {
                                NonZeroU64::new(generation as u64 + 1).unwrap()
                            };
                            let process = Some((pid, start));
                            let tty = format!("tty:{generation}");
                            let window = format!("adapter-window-{generation}");
                            let (tty_id, mut native) = pane(&tty, &tty, pid);
                            let (adapter_id, mut adapter) =
                                pane(&format!("pane-{generation}"), &window, pid);
                            native.process = process;
                            native.conversation = None;
                            native.observation.kind = TargetKind::NativeTerminal;
                            adapter.process = process;
                            adapter.conversation = Some(conversation.into());
                            adapter.terminal = Some((tty_id.clone(), leader));
                            let native_session = native.observation.session.as_mut().unwrap();
                            native_session.id = SessionId(
                                PlainClaudeSession::binding(pid, start, conversation).unwrap(),
                            );
                            native_session.window_rebind_verified = true;
                            let adapter_session = adapter.observation.session.as_mut().unwrap();
                            adapter_session.id =
                                SessionId(format!(r#"["fixture","claude","{conversation}"]"#));
                            adapter_session.window_rebind_verified =
                                !(generation == 2 && duplicate);
                            let can_follow = generation != 2
                                || !(other_conversation
                                    || duplicate
                                    || old_alive
                                    || (replace_worker && starts_native));
                            if can_follow
                                && !native_first
                                && let Some((pane_id, session_id, window_id)) = &expected
                                && session_id == &adapter_session.id.0
                            {
                                adapter_session.ended_predecessor = Some(Box::new(EndedWindow {
                                    destination_alias: None,
                                    pane_id: pane_id.clone(),
                                    session_id: session_id.clone(),
                                    window_id: window_id.clone(),
                                }));
                            }
                            let native = Panes::from([(tty_id.clone(), native)]);
                            let mut adapter = Panes::from([(adapter_id.clone(), adapter)]);
                            if generation == 2 && duplicate {
                                let (target, mut sibling) = pane("sibling", "sibling", pid + 10);
                                sibling.observation.session = None;
                                adapter.insert(target, sibling);
                            }
                            if generation == 2 && replace_worker {
                                let (pane_id, session_id, window_id): (String, String, String) =
                                    expected.clone().unwrap();
                                windows = Windows {
                                    plain: Some(PlainClaude::default()),
                                    ..Windows::default()
                                };
                                if session_id.starts_with(PlainClaudeSession::PREFIX) {
                                    let conversation = PlainClaudeSession::parse(&session_id)
                                        .unwrap()
                                        .conversation
                                        .to_owned();
                                    windows.plain.as_ref().unwrap().seed(vec![
                                        azami_plugin::worker::RecordedWindow {
                                            conversation: Some(conversation),
                                            process: azami_plugin::worker::RecordedProcess::Ended,
                                            window: azami_plugin::worker::EndedWindow {
                                                destination_alias: None,
                                                pane_id,
                                                session_id,
                                                window_id,
                                            },
                                        },
                                    ]);
                                }
                            }
                            let evidence = |_: &TargetId| {
                                Some((
                                    leader,
                                    ProcessConversation {
                                        pid,
                                        generation: start,
                                        session_id: conversation.into(),
                                    },
                                ))
                            };
                            let (first, preferred) = if native_first {
                                (windows.merge(&native, &empty, None, evidence), &tty_id)
                            } else {
                                (windows.merge(&empty, &adapter, None, evidence), &adapter_id)
                            };
                            assert!(first.contains_key(preferred));
                            let combined = windows.merge(&native, &adapter, None, evidence);
                            let (gap_native, gap_adapter) = if first_gap_native {
                                (&empty, &adapter)
                            } else {
                                (&native, &empty)
                            };
                            windows.merge(gap_native, gap_adapter, None, evidence);
                            windows.merge(&native, &adapter, None, evidence);
                            windows.merge(
                                if first_gap_native { &native } else { &empty },
                                if first_gap_native { &empty } else { &adapter },
                                None,
                                evidence,
                            );
                            let observation = &windows.merge(&native, &adapter, None, evidence)
                                [preferred]
                                .observation;
                            assert_eq!(combined[preferred].observation, *observation);
                            let session = observation.session.as_ref().unwrap();
                            let previous = session.ended_predecessor.as_ref().filter(|ended| {
                                !native_first
                                    || ended.session_id.starts_with(PlainClaudeSession::PREFIX)
                                    || ended.destination_alias.is_some()
                            });
                            let source = previous.map(|ended| {
                                (
                                    ended.pane_id.clone(),
                                    ended.session_id.clone(),
                                    ended.window_id.clone(),
                                )
                            });
                            assert_eq!(
                                source,
                                if can_follow { expected } else { None },
                                "generation {generation}, native first {native_first}, first gap native {first_gap_native}, other {other_conversation}, duplicate {duplicate}, old alive {old_alive}, replace Worker {replace_worker}"
                            );
                            expected = Some((
                                preferred.0.clone(),
                                session.id.0.clone(),
                                observation.window_id.clone().unwrap(),
                            ));
                            windows.forget_closed_terminal(&tty_id);
                        }
                    }
                }
            }
        }
    }

    /// Publish a conversation at its terminal after every window and the Worker ended.
    ///
    /// Each view says whether the adapter lists the reopened window by then.
    fn reopened_from_adapter_seat(views: &[bool]) -> Option<Box<EndedWindow>> {
        use azami_formation::PlainClaudeSession;
        use azami_plugin::worker::{RecordedProcess, RecordedWindow, TargetKind};

        let pid = std::process::id();
        let start = process_stamp(pid, worker_effective_uid().unwrap())
            .unwrap()
            .0;
        let binding = r#"["fixture","claude","conversation"]"#;
        let plain = PlainClaude::default();
        plain.seed(vec![RecordedWindow {
            conversation: Some("conversation".into()),
            process: RecordedProcess::Ended,
            window: EndedWindow {
                destination_alias: None,
                pane_id: "pane-before".into(),
                session_id: binding.into(),
                window_id: "window-before".into(),
            },
        }]);
        let windows = Windows {
            plain: Some(plain),
            ..Windows::default()
        };
        let (native_id, mut native) = pane("tty:new", "tty:new", pid);
        native.process = Some((pid, start));
        native.conversation = None;
        native.observation.kind = TargetKind::NativeTerminal;
        let session = native.observation.session.as_mut().unwrap();
        session.id = SessionId(PlainClaudeSession::binding(pid, start, "conversation").unwrap());
        session.window_rebind_verified = true;
        let (adapter_id, mut adapter) = pane("pane-before", "window-after", pid);
        adapter.process = Some((pid, start));
        adapter.terminal = Some((native_id.clone(), Leader(pid, start)));
        let session = adapter.observation.session.as_mut().unwrap();
        session.id = SessionId(binding.into());
        session.window_rebind_verified = true;
        let native = Panes::from([(native_id.clone(), native)]);
        let mut published = None;
        for listed in views {
            let adapter = if *listed {
                Panes::from([(adapter_id.clone(), adapter.clone())])
            } else {
                Panes::new()
            };
            let current = windows.merge(&native, &adapter, None, |_| {
                Some((
                    Leader(pid, start),
                    ProcessConversation {
                        pid,
                        generation: start,
                        session_id: "conversation".into(),
                    },
                ))
            });
            assert_eq!(current.len(), 1, "the first published address stays");
            published = current[&native_id]
                .observation
                .session
                .clone()
                .unwrap()
                .ended_predecessor;
        }
        published
    }

    #[test]
    fn a_reopened_terminal_follows_its_adapter_seat_when_the_adapter_returns_later() {
        let ended = reopened_from_adapter_seat(&[false, true]).unwrap();
        assert_eq!(ended.pane_id, "pane-before");
        assert_eq!(
            ended.destination_alias.as_deref(),
            Some(ended.session_id.as_str())
        );
    }

    #[test]
    fn a_reopened_terminal_follows_its_adapter_seat_without_the_adapter() {
        let ended = reopened_from_adapter_seat(&[false, false]).unwrap();
        assert_eq!(ended.pane_id, "pane-before");
        assert_eq!(
            ended.destination_alias.as_deref(),
            Some(ended.session_id.as_str())
        );
    }

    #[test]
    fn a_reopened_terminal_follows_the_terminal_that_its_adapter_outlasted() {
        use azami_formation::PlainClaudeSession;
        use azami_plugin::worker::TargetKind;

        let pid = std::process::id();
        let live = process_stamp(pid, worker_effective_uid().unwrap())
            .unwrap()
            .0;
        let windows = Windows {
            plain: Some(PlainClaude::default()),
            ..Windows::default()
        };
        let terminal = |id: &str, start| {
            let (target, mut pane) = pane(id, id, pid);
            pane.process = Some((pid, start));
            pane.conversation = None;
            pane.observation.kind = TargetKind::NativeTerminal;
            let session = pane.observation.session.as_mut().unwrap();
            session.id =
                SessionId(PlainClaudeSession::binding(pid, start, "conversation").unwrap());
            session.window_rebind_verified = true;
            Panes::from([(target, pane)])
        };
        let (adapter_id, mut adapter) = pane("pane-a", "window-a", pid);
        adapter.process = Some((pid, NonZeroU64::MIN));
        let session = adapter.observation.session.as_mut().unwrap();
        session.id = SessionId(r#"["fixture","claude","conversation"]"#.into());
        session.window_rebind_verified = true;
        let adapter = Panes::from([(adapter_id.clone(), adapter)]);
        let merge = |native: &Panes, adapter: &Panes, start| {
            windows.merge(native, adapter, None, |_| {
                Some((
                    Leader(pid, start),
                    ProcessConversation {
                        pid,
                        generation: start,
                        session_id: "conversation".into(),
                    },
                ))
            })
        };

        let ended = NonZeroU64::MIN;
        merge(&terminal("tty:old", ended), &Panes::new(), ended);
        // The host is closing. It still lists the agent after the terminal is gone.
        let closing = merge(&Panes::new(), &adapter, ended);
        assert!(closing.contains_key(&adapter_id));
        let reopened = merge(&terminal("tty:new", live), &Panes::new(), live);
        let session = reopened[&TargetId("tty:new".into())]
            .observation
            .session
            .as_ref()
            .unwrap();
        let ended = session.ended_predecessor.as_ref().unwrap();
        assert_eq!(ended.pane_id, "tty:old", "the seat never left the terminal");
    }

    #[test]
    fn a_reopened_agent_follows_the_window_number_that_was_published() {
        use azami_plugin::worker::{WindowFollow, follow_window};

        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let live = process_stamp(pid, uid).unwrap().0;
        let windows = Windows {
            plain: Some(PlainClaude::default()),
            ..Windows::default()
        };
        let binding = r#"["fixture","claude","conversation"]"#;
        // The adapter keeps its own history of the windows it lists.
        let mut history = HashMap::<&str, WindowFollow>::new();
        let mut listed = |id: &str, window: &str, tty: &str, start| {
            let (target, mut pane) = pane(id, window, pid);
            pane.process = Some((pid, start));
            pane.terminal = Some((TargetId(tty.into()), Leader(pid, start)));
            let session = pane.observation.session.as_mut().unwrap();
            session.id = SessionId(binding.into());
            session.window_rebind_verified = true;
            session.ended_predecessor = follow_window(
                &mut history,
                binding,
                (pid, start),
                || EndedWindow {
                    destination_alias: None,
                    pane_id: id.into(),
                    session_id: binding.into(),
                    window_id: window.into(),
                },
                true,
                uid,
            );
            Panes::from([(target, pane)])
        };
        let merge = |native: &Panes, adapter: &Panes, start| {
            let mut published = windows.merge(native, adapter, None, |_| {
                Some((
                    Leader(pid, start),
                    ProcessConversation {
                        pid,
                        generation: start,
                        session_id: "conversation".into(),
                    },
                ))
            });
            assert_eq!(published.len(), 1);
            published.drain().next().unwrap().1.observation
        };

        let ended = NonZeroU64::MIN;
        let (tty, mut native) = pane("tty:old", "tty:old", pid);
        native.process = Some((pid, ended));
        let native = Panes::from([(tty, native)]);
        merge(
            &native,
            &listed("pane-a", "before", "tty:old", ended),
            ended,
        );
        let running = merge(&native, &listed("pane-a", "after", "tty:old", ended), ended);
        assert_eq!(running.window_id.as_deref(), Some("before"));
        let next = listed("pane-b", "next", "tty:new", live);
        let reopened = merge(&Panes::new(), &next, live);
        let old = reopened.session.unwrap().ended_predecessor.unwrap();
        assert_eq!(Some(old.window_id), running.window_id);
    }

    fn recovery_predecessor(
        native_first: bool,
        reopened_adapter: bool,
        adjust_adapter: impl FnOnce(&mut Panes),
    ) -> (Option<Box<EndedWindow>>, String) {
        use azami_formation::PlainClaudeSession;
        use azami_plugin::worker::TargetKind;

        let root = tempfile::tempdir().unwrap();
        let mut windows = Windows::persistent(root.path().join("pins"), true);
        let plain = PlainClaude::default();
        windows.plain = Some(plain.clone());
        let pins = windows.pins.as_deref().unwrap();
        pins.prepare().unwrap();
        let pid = std::process::id();
        let leader = Leader(
            pid,
            process_stamp(pid, worker_effective_uid().unwrap())
                .unwrap()
                .0,
        );
        let evidence = |generation| {
            move |_: &TargetId| {
                Some((
                    leader,
                    ProcessConversation {
                        pid,
                        generation,
                        session_id: "conversation".into(),
                    },
                ))
            }
        };
        let native_pane = |id, generation| {
            let (target, mut pane) = pane(id, id, pid);
            pane.process = Some((pid, generation));
            pane.observation.kind = TargetKind::NativeTerminal;
            let binding = PlainClaudeSession::binding(pid, generation, "conversation").unwrap();
            let session = pane.observation.session.as_mut().unwrap();
            session.id = SessionId(binding);
            session.window_rebind_verified = true;
            (target, pane)
        };
        let adapter_pane = |id, window, generation| {
            let (target, mut pane) = pane(id, window, pid);
            pane.process = Some((pid, generation));
            let session = pane.observation.session.as_mut().unwrap();
            session.id = SessionId("adapter-conversation".into());
            session.window_rebind_verified = true;
            (target, pane)
        };
        let old_generation = NonZeroU64::MIN;
        let new_generation = NonZeroU64::new(2).unwrap();
        let (old_native_id, old_native) = native_pane("tty:old", old_generation);
        let (old_adapter_id, old_adapter) = adapter_pane("pane-a", "window-a", old_generation);
        let original = windows.merge(
            &Panes::from([(old_native_id.clone(), old_native.clone())]),
            &Panes::from([(old_adapter_id.clone(), old_adapter.clone())]),
            Some(pins),
            evidence(old_generation),
        );
        assert_eq!(original.len(), 1);
        assert!(original.contains_key(&old_adapter_id));
        windows.forget_closed_terminal(&old_native_id);
        windows.merge(
            &Panes::new(),
            &Panes::new(),
            Some(pins),
            evidence(old_generation),
        );
        let (new_native_id, new_native) = native_pane("tty:new", new_generation);
        let adapter_id = if reopened_adapter { "pane-a" } else { "pane-b" };
        let (new_adapter_id, mut new_adapter) =
            adapter_pane(adapter_id, "window-b", new_generation);
        if !reopened_adapter {
            new_adapter
                .observation
                .session
                .as_mut()
                .unwrap()
                .ended_predecessor = Some(Box::new(EndedWindow {
                destination_alias: None,
                pane_id: old_adapter_id.0,
                session_id: old_adapter.observation.session.unwrap().id.0,
                window_id: old_adapter.observation.window_id.unwrap(),
            }));
        }
        let native = Panes::from([(new_native_id.clone(), new_native)]);
        let mut adapter = Panes::from([(new_adapter_id.clone(), new_adapter)]);
        adjust_adapter(&mut adapter);
        let first_adapter_view = if native_first {
            Panes::new()
        } else {
            adapter.clone()
        };
        let first = windows.merge(
            &native,
            &first_adapter_view,
            Some(pins),
            evidence(new_generation),
        );
        let first_id = if native_first {
            new_native_id
        } else {
            new_adapter_id
        };
        assert_eq!(first.len(), first_adapter_view.len().max(1));
        assert!(first.contains_key(&first_id));
        let session = first[&first_id].observation.session.as_ref().unwrap();
        let alias = session.ended_predecessor.as_ref();
        // The terminal alone proves the move. An adapter can still refuse it once it is read.
        assert_eq!(
            alias.and_then(|old| old.destination_alias.as_deref()),
            native_first.then_some("adapter-conversation")
        );
        let combined = windows.merge(&native, &adapter, Some(pins), evidence(new_generation));
        assert_eq!(combined.len(), adapter.len());
        let current = &combined[&first_id].observation;
        let prior = current.session.as_ref().unwrap().ended_predecessor.clone();
        (prior, current.target.0.clone())
    }

    #[test]
    fn native_first_keeps_the_published_predecessor_of_a_resumed_terminal() {
        let (ended, published) = recovery_predecessor(true, false, |_| {});
        let ended = ended.unwrap();
        assert_eq!(published, "tty:new");
        assert_eq!(
            ended.destination_alias.as_deref(),
            Some("adapter-conversation")
        );
        assert_eq!(
            (ended.pane_id.as_str(), ended.window_id.as_str()),
            ("pane-a", "window-a")
        );
    }

    #[test]
    fn adapter_first_keeps_the_published_predecessor_of_a_resumed_terminal() {
        let (ended, published) = recovery_predecessor(false, false, |_| {});
        let ended = ended.unwrap();
        assert_eq!(published, "pane-b");
        assert_eq!(ended.destination_alias, None);
        assert_eq!(
            (ended.pane_id.as_str(), ended.window_id.as_str()),
            ("pane-a", "window-a")
        );
    }

    #[test]
    fn a_reconnected_adapter_cannot_borrow_a_missing_predecessor_proof() {
        let (ended, published) = recovery_predecessor(false, false, |adapter| {
            let (_, mut old) = pane("pane-a", "window-a", SYNTHETIC_PID);
            old.process = None;
            old.conversation = None;
            old.observation.session = None;
            adapter
                .get_mut(&TargetId("pane-b".into()))
                .unwrap()
                .observation
                .session
                .as_mut()
                .unwrap()
                .ended_predecessor = None;
            adapter.insert(old.observation.target.clone(), old);
        });
        assert_eq!(published, "pane-b");
        assert!(
            ended.is_none(),
            "the old pane is still visible without a source proof"
        );
    }

    #[test]
    fn a_refused_adapter_rebind_is_retained_at_either_address() {
        for native_first in [false, true] {
            let (ended, address) = recovery_predecessor(native_first, false, |adapter| {
                let session = adapter
                    .values_mut()
                    .next()
                    .unwrap()
                    .observation
                    .session
                    .as_mut()
                    .unwrap();
                session.window_rebind_verified = false;
            });
            assert_eq!(address, if native_first { "tty:new" } else { "pane-b" });
            assert!(ended.is_none());
        }
    }

    #[test]
    fn native_first_keeps_seat_continuity_when_the_adapter_reopens_at_the_same_address() {
        let (ended, published) = recovery_predecessor(true, true, |_| {});
        let ended = ended.unwrap();
        assert_eq!(published, "tty:new");
        assert_eq!(
            (ended.pane_id.as_str(), ended.window_id.as_str()),
            ("pane-a", "window-a")
        );
        assert_eq!(
            ended.destination_alias.as_deref(),
            Some("adapter-conversation")
        );

        let (ended, _) = recovery_predecessor(true, true, |adapter| {
            let restored = adapter.values_mut().next().unwrap();
            restored
                .observation
                .session
                .as_mut()
                .unwrap()
                .window_rebind_verified = false;
        });
        assert!(ended.is_none_or(|ended| ended.destination_alias.is_none()));

        let (ended, _) = recovery_predecessor(true, true, |adapter| {
            let (id, mut old) = pane("renumbered", "window-a", SYNTHETIC_PID);
            old.process = None;
            old.observation.session = None;
            adapter.insert(id, old);
        });
        assert!(ended.is_none_or(|ended| ended.destination_alias.is_none()));
    }

    #[test]
    fn keeps_verified_codex_visible_across_worker_replacement() {
        let root = tempfile::tempdir().unwrap();
        let (target, mut codex) = pane("tty:codex", "tty:codex", 1);
        codex.observation.session.as_mut().unwrap().agent_label = Some("codex".into());
        codex.process = None;
        let native = Panes::from([(target.clone(), codex.clone())]);

        for _ in 0..2 {
            let windows = Windows::persistent(root.path().join("pins"), true);
            windows.pins.as_ref().unwrap().prepare().unwrap();
            let result = windows.merge(&native, &Panes::new(), windows.pins.as_deref(), |_| None);
            assert_eq!(result, native);
            assert!(windows.alias(&target).is_none());
        }
    }

    #[test]
    fn keeps_the_published_window_after_replacing_the_worker() {
        use azami_plugin::claude_process::{process_stamp, worker_effective_uid};

        let native = Panes::from([pane("tty:plain", "tty:plain", SYNTHETIC_PID)]);
        let plugin = Panes::from([pane("pane", "plugin-id", SYNTHETIC_PID)]);
        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let leader = Leader(pid, process_stamp(pid, uid).unwrap().0);
        let evidence = |_: &TargetId| {
            Some((
                leader,
                ProcessConversation {
                    pid: SYNTHETIC_PID,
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
            let before =
                original.merge(&native, original_plugin, original.pins.as_deref(), evidence);
            assert_eq!(before.len(), 1);
            let target = TargetId(expected.into());
            assert!(before.contains_key(&target));
            drop(original);

            let replacement = Windows::persistent(directory, true);
            replacement.restore_pins(replacement.pins.as_ref().unwrap().prepare().unwrap());
            if expected == "tty:plain" {
                replacement.merge(
                    &Panes::new(),
                    &Panes::new(),
                    replacement.pins.as_deref(),
                    evidence,
                );
                let partial = replacement.merge(
                    &Panes::new(),
                    &plugin,
                    replacement.pins.as_deref(),
                    evidence,
                );
                assert_eq!(partial.len(), 1);
                assert!(!partial.contains_key(&TargetId("pane".into())));
                assert!(
                    replacement
                        .resolve(&Request {
                            sources: vec!["pane".into()]
                        })
                        .is_empty()
                );
                assert_eq!(
                    partial[&target].observation.window_id,
                    before[&target].observation.window_id
                );
                assert!(partial[&target].observation.session.is_none());
                assert!(partial[&target].observation.alternate_target_id.is_none());
            }
            let first =
                replacement.merge(&native, first_plugin, replacement.pins.as_deref(), evidence);
            assert_eq!(first.len(), 1);
            let mut restored = before[&target].observation.clone();
            if expected == "tty:plain" {
                restored.alternate_target_id = Some("pane".into());
            }
            assert_eq!(first[&target].observation, restored);
            let current =
                replacement.merge(&native, &plugin, replacement.pins.as_deref(), evidence);
            assert_eq!(current.len(), 1);
            assert_eq!(current[&target].observation, restored);
            if expected == "pane" {
                let mut ambiguous = plugin.clone();
                ambiguous.extend([pane("other-pane", "other-window", SYNTHETIC_PID)]);
                let pinned = replacement.pins.as_deref();
                let duplicates = replacement.merge(&native, &ambiguous, pinned, evidence);
                assert!(
                    duplicates
                        .values()
                        .all(|pane| pane.observation.session.is_none())
                );
                assert!(replacement.alias(&target).is_none());

                let recovered = replacement.merge(&native, &Panes::new(), pinned, evidence);
                assert_eq!(recovered[&target].observation, before[&target].observation);
                assert!(replacement.alias(&target).is_some());

                let switched = replacement.merge(&native, &Panes::new(), pinned, |target| {
                    let (leader, mut owner) = evidence(target).unwrap();
                    owner.session_id = "new-conversation".into();
                    Some((leader, owner))
                });
                assert!(switched[&target].observation.session.is_none());
                assert!(replacement.alias(&target).is_none());
            }
        }

        let replacement = Windows::persistent(root.path().join("pane"), true);
        let different_conversation = |target: &TargetId| {
            let (leader, mut owner) = evidence(target).unwrap();
            owner.session_id = "new-conversation".into();
            Some((leader, owner))
        };
        let view = replacement.merge(
            &native,
            &Panes::new(),
            replacement.pins.as_deref(),
            different_conversation,
        );
        assert!(view[&TargetId("pane".into())].observation.session.is_none());
        assert!(replacement.alias(&TargetId("pane".into())).is_none());
    }

    #[test]
    fn compares_a_new_terminal_with_reopening_claude_in_a_pinned_terminal() {
        use azami_plugin::claude_process::{process_stamp, worker_effective_uid};

        let root = tempfile::tempdir().unwrap();
        let pid = std::process::id();
        let leader = Leader(
            pid,
            process_stamp(pid, worker_effective_uid().unwrap())
                .unwrap()
                .0,
        );
        let evidence = |pid| {
            move |_: &TargetId| {
                Some((
                    leader,
                    ProcessConversation {
                        pid,
                        generation: NonZeroU64::MIN,
                        session_id: "conversation".into(),
                    },
                ))
            }
        };
        let native = |pid| Panes::from([pane("tty:plain", "tty:plain", pid)]);
        let (adapter_id, mut adapter_pane) = pane("pane", "plugin-id", OTHER_SYNTHETIC_PID);
        adapter_pane.observation.label = Some("Adapter label".into());
        let adapter = Panes::from([(adapter_id.clone(), adapter_pane)]);

        let old = Windows::persistent(root.path().join("old"), true);
        old.pins.as_ref().unwrap().prepare().unwrap();
        old.merge(
            &native(SYNTHETIC_PID),
            &Panes::new(),
            old.pins.as_deref(),
            evidence(SYNTHETIC_PID),
        );
        let reopened = old.merge(
            &native(OTHER_SYNTHETIC_PID),
            &adapter,
            old.pins.as_deref(),
            evidence(OTHER_SYNTHETIC_PID),
        );
        assert!(reopened.contains_key(&TargetId("tty:plain".into())));
        assert!(!reopened.contains_key(&adapter_id));
        assert_eq!(
            reopened[&TargetId("tty:plain".into())]
                .observation
                .label
                .as_deref(),
            Some("Adapter label")
        );
        let request = Request {
            sources: vec!["pane".into()],
        };
        assert_eq!(old.resolve(&request)[0].target, "tty:plain");
        assert_eq!(
            old.resolve(&request)[0].window.as_deref(),
            Some("tty:plain")
        );
        let restarted = Windows::persistent(root.path().join("old"), true);
        restarted.pins.as_ref().unwrap().prepare().unwrap();
        restarted.merge(
            &native(OTHER_SYNTHETIC_PID),
            &adapter,
            restarted.pins.as_deref(),
            evidence(OTHER_SYNTHETIC_PID),
        );
        assert_eq!(restarted.resolve(&request), old.resolve(&request));

        let mut stale = adapter.clone();
        stale.get_mut(&adapter_id).unwrap().conversation = Some("old".into());
        old.merge(
            &native(OTHER_SYNTHETIC_PID),
            &stale,
            old.pins.as_deref(),
            evidence(OTHER_SYNTHETIC_PID),
        );
        assert!(old.resolve(&request).is_empty());

        let fresh = Windows::persistent(root.path().join("fresh"), true);
        fresh.pins.as_ref().unwrap().prepare().unwrap();
        fresh.merge(
            &Panes::new(),
            &adapter,
            fresh.pins.as_deref(),
            evidence(OTHER_SYNTHETIC_PID),
        );
        assert_eq!(
            fresh.merge(
                &native(OTHER_SYNTHETIC_PID),
                &adapter,
                fresh.pins.as_deref(),
                evidence(OTHER_SYNTHETIC_PID)
            ),
            adapter,
        );
        assert_eq!(fresh.resolve(&request)[0].target, "pane");
    }

    #[test]
    fn window_choices_survive_short_observation_sequences() {
        use azami_plugin::claude_process::{process_stamp, worker_effective_uid};

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum View {
            Missing,
            Current,
            Previous,
            Unreadable,
        }

        #[derive(Clone, Copy, Debug)]
        enum Event {
            WorkerRestart,
            AdapterRestart,
            Empty,
            Clear,
            ReopenAgent,
            Close,
            Duplicate,
        }

        let pid = std::process::id();
        let leader = Leader(
            pid,
            process_stamp(pid, worker_effective_uid().unwrap())
                .unwrap()
                .0,
        );
        let views = [
            View::Missing,
            View::Current,
            View::Previous,
            View::Unreadable,
        ];
        let pairs = views
            .into_iter()
            .flat_map(|native| views.map(move |adapter| (native, adapter)))
            .collect::<Vec<_>>();

        for initial in [None, Some(false), Some(true)] {
            for &first in &pairs {
                for event in [
                    Event::WorkerRestart,
                    Event::AdapterRestart,
                    Event::Empty,
                    Event::Clear,
                    Event::ReopenAgent,
                    Event::Close,
                    Event::Duplicate,
                ] {
                    for &second in &pairs {
                        let mut windows = Windows::default();
                        let mut terminal = TargetId("tty:before".into());
                        let mut process = (SYNTHETIC_PID, NonZeroU64::MIN);
                        let mut raw = "adapter-before";
                        let mut window = "adapter-window-before";
                        let mut conversation = "a";
                        let mut chosen = initial.map(|adapter| {
                            let alias = adapter.then(|| Alias {
                                target: raw.into(),
                                window: window.into(),
                                binding: "adapter-a".into(),
                                process,
                                verified_conversation: Some("a".into()),
                            });
                            let key = alias.as_ref().map_or_else(
                                || (terminal.clone(), terminal.0.clone()),
                                |alias| (TargetId(alias.target.clone()), alias.window.clone()),
                            );
                            windows.restore_pins(vec![Pin {
                                terminal: terminal.0.clone(),
                                leader,
                                process,
                                alias,
                            }]);
                            key
                        });
                        let sequence = format!("{initial:?} → {first:?} → {event:?} → {second:?}");
                        // The oracle only inspects public rows and resolved addresses.
                        let step =
                            |windows: &Windows,
                             terminal: &TargetId,
                             process: Process,
                             raw: &str,
                             window: &str,
                             conversation: &str,
                             (native, adapter): (View, View),
                             duplicate: bool,
                             chosen: &mut Option<(TargetId, String)>| {
                                let make =
                                    |view: View, target: &str, window: &str, adapter: bool| {
                                        let mut panes = Panes::new();
                                        if view != View::Missing {
                                            let (key, mut row) = pane(target, window, process.0);
                                            row.process = Some(process);
                                            row.terminal = Some((terminal.clone(), leader));
                                            let observed = match view {
                                                View::Current => Some(conversation),
                                                View::Previous => Some(if conversation == "a" {
                                                    "b"
                                                } else {
                                                    "a"
                                                }),
                                                _ => None,
                                            };
                                            row.conversation = observed.map(str::to_owned);
                                            if let Some(observed) = observed {
                                                let source =
                                                    if adapter { "adapter" } else { "native" };
                                                row.observation.session.as_mut().unwrap().id =
                                                    SessionId(format!("{source}-{observed}"));
                                            } else {
                                                row.observation.session = None;
                                            }
                                            panes.insert(key, row);
                                        }
                                        panes
                                    };
                                let native_rows = make(native, &terminal.0, &terminal.0, false);
                                let mut adapter_rows = make(adapter, raw, window, true);
                                if duplicate && !adapter_rows.is_empty() {
                                    adapter_rows.extend(make(
                                        adapter,
                                        "duplicate",
                                        "duplicate-window",
                                        true,
                                    ));
                                }
                                let evidence = |_: &TargetId| {
                                    let row = native_rows.get(terminal)?;
                                    Some((
                                        leader,
                                        ProcessConversation {
                                            pid: process.0,
                                            generation: process.1,
                                            session_id: row.conversation.clone()?,
                                        },
                                    ))
                                };
                                let public =
                                    windows.merge(&native_rows, &adapter_rows, None, evidence);
                                assert!(public.len() <= 1, "{sequence}: {public:?}");
                                let usable: Vec<_> = public
                                    .values()
                                    .filter(|row| row.observation.session.is_some())
                                    .collect();
                                assert!(usable.len() <= 1, "{sequence}: {public:?}");
                                if let Some(row) = usable.first() {
                                    let address = (
                                        row.observation.target.clone(),
                                        row.observation.window_id.clone().unwrap(),
                                    );
                                    assert_eq!(
                                        chosen.get_or_insert_with(|| address.clone()),
                                        &address,
                                        "{sequence}"
                                    );
                                }
                                if let Some((target, window)) = chosen.as_ref() {
                                    assert_eq!(
                                        public
                                            .get(target)
                                            .and_then(|row| row.observation.window_id.as_ref()),
                                        Some(window),
                                        "{sequence}"
                                    );
                                }
                                let listed = windows.resolve(&Request {
                                    sources: Vec::new(),
                                });
                                let requested = windows.resolve(&Request {
                                    sources: vec![raw.into()],
                                });
                                assert_eq!(
                                    listed
                                        .iter()
                                        .filter(|item| item.source == raw)
                                        .cloned()
                                        .collect::<Vec<_>>(),
                                    requested,
                                    "{sequence}"
                                );
                                for item in listed {
                                    let row = &public[&TargetId(item.target.clone())].observation;
                                    assert_eq!(row.window_id, item.window, "{sequence}");
                                    assert_eq!(
                                        row.session.as_ref().map(|session| &session.id.0),
                                        item.session.as_ref(),
                                        "{sequence}"
                                    );
                                }
                                if duplicate
                                    || matches!(
                                        (native, adapter),
                                        (View::Current, View::Previous)
                                            | (View::Previous, View::Current)
                                    )
                                    || adapter == View::Unreadable
                                {
                                    assert!(requested.is_empty(), "{sequence}");
                                }
                                public
                            };

                        let first_public = step(
                            &windows,
                            &terminal,
                            process,
                            raw,
                            window,
                            conversation,
                            first,
                            false,
                            &mut chosen,
                        );
                        match event {
                            Event::WorkerRestart => {
                                windows = Windows::default();
                                if let Some((target, id)) = &chosen {
                                    let alias = if target == &terminal {
                                        None
                                    } else {
                                        let session = first_public
                                            .get(target)
                                            .and_then(|row| row.conversation.as_deref())
                                            .unwrap_or("a");
                                        Some(Alias {
                                            target: target.0.clone(),
                                            window: id.clone(),
                                            binding: format!("adapter-{session}"),
                                            process,
                                            verified_conversation: Some(session.into()),
                                        })
                                    };
                                    windows.restore_pins(vec![Pin {
                                        terminal: terminal.0.clone(),
                                        leader,
                                        process,
                                        alias,
                                    }]);
                                }
                            }
                            Event::AdapterRestart => {
                                raw = "adapter-after";
                                window = "adapter-window-after";
                            }
                            Event::Empty => {
                                step(
                                    &windows,
                                    &terminal,
                                    process,
                                    raw,
                                    window,
                                    conversation,
                                    (View::Missing, View::Missing),
                                    false,
                                    &mut chosen,
                                );
                            }
                            Event::Clear => conversation = "b",
                            Event::ReopenAgent => {
                                process = (OTHER_SYNTHETIC_PID, NonZeroU64::MIN);
                                conversation = "b";
                            }
                            Event::Close => {
                                windows.forget_closed_terminal(&terminal);
                                terminal = TargetId("tty:after".into());
                                process = (OTHER_SYNTHETIC_PID, NonZeroU64::MIN);
                                raw = "adapter-after";
                                window = "adapter-window-after";
                                chosen = None;
                            }
                            Event::Duplicate => {}
                        }
                        step(
                            &windows,
                            &terminal,
                            process,
                            raw,
                            window,
                            conversation,
                            second,
                            matches!(event, Event::Duplicate),
                            &mut chosen,
                        );
                        let settled = step(
                            &windows,
                            &terminal,
                            process,
                            raw,
                            window,
                            conversation,
                            (View::Current, View::Current),
                            false,
                            &mut chosen,
                        );
                        let (target, _) = chosen.as_ref().unwrap();
                        assert!(settled[target].observation.session.is_some(), "{sequence}");
                        assert_eq!(
                            windows
                                .resolve(&Request {
                                    sources: vec![raw.into()]
                                })
                                .len(),
                            1,
                            "{sequence}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn resolves_a_restarted_adapter_to_the_original_published_window() {
        let native = Panes::from([pane("tty:plain", "tty:plain", SYNTHETIC_PID)]);
        let adapter = Panes::from([pane("original", "window-before", SYNTHETIC_PID)]);
        let evidence = |_: &TargetId| {
            Some((
                Leader(SYNTHETIC_PID, NonZeroU64::MIN),
                ProcessConversation {
                    pid: SYNTHETIC_PID,
                    generation: NonZeroU64::MIN,
                    session_id: "conversation".into(),
                },
            ))
        };
        for source in ["original", "replacement"] {
            let windows = Windows::default();
            assert_eq!(windows.merge(&native, &adapter, None, evidence), adapter);
            let (target, mut pane) = pane(source, "window-after", SYNTHETIC_PID);
            pane.observation.label = Some("Updated label".into());
            let mut restarted = Panes::from([(target.clone(), pane)]);
            let view = windows.merge(&native, &restarted, None, evidence);
            let request = Request {
                sources: vec![source.into()],
            };
            assert_eq!(view.len(), 1);
            assert_eq!(
                windows.resolve(&request),
                [Target {
                    source: source.into(),
                    source_session: Some(format!("session-{SYNTHETIC_PID}")),
                    source_window: Some("window-after".into()),
                    target: "original".into(),
                    session: Some(format!("session-{SYNTHETIC_PID}")),
                    window: Some("window-before".into()),
                    shared_terminal: false,
                }]
            );
            assert_eq!(
                view[&TargetId("original".into())]
                    .observation
                    .label
                    .as_deref(),
                Some("Updated label")
            );
            restarted.get_mut(&target).unwrap().conversation = Some("different".into());
            windows.merge(&native, &restarted, None, evidence);
            assert!(windows.resolve(&request).is_empty());
        }
    }

    #[test]
    fn native_codex_does_not_restore_authority_to_a_held_managed_adapter() {
        let windows = Windows::default();
        let (target, mut managed) = pane("pane", "plugin-id", SYNTHETIC_PID);
        let (tty, mut local) = pane("tty:plain", "tty:plain", OTHER_SYNTHETIC_PID);
        local.observation.kind = azami_plugin::worker::TargetKind::NativeTerminal;
        for row in [&mut managed, &mut local] {
            row.observation.session.as_mut().unwrap().agent_label = Some("codex".into());
        }
        managed.process = None;
        managed.conversation = None;
        managed.continuity_only = true;
        let session = managed.observation.session.clone();
        let native = Panes::from([(tty.clone(), local)]);
        let plugin = Panes::from([(target.clone(), managed)]);
        let held = windows.merge(&native, &plugin, None, observed_terminal);
        assert!(held[&target].continuity_only);
        assert_eq!(held[&target].observation.session, session);
        assert!(!held[&tty].continuity_only);
    }

    #[test]
    fn a_held_adapter_row_does_not_replace_the_pinned_live_window() {
        let (target, adapter) = pane("adapter-pane", "seated-window", SYNTHETIC_PID);
        let (tty, native) = pane("tty:plain", "tty:plain", SYNTHETIC_PID);
        let pid = std::process::id();
        let leader = Leader(
            pid,
            process_stamp(pid, worker_effective_uid().unwrap())
                .unwrap()
                .0,
        );
        let evidence = |target: &TargetId| Some((leader, observed_terminal(target).unwrap().1));
        let process = adapter.process.unwrap();
        let saved = adapter.observation.session.as_ref().unwrap().id.clone();
        let windows = Windows::default();
        windows.restore_pins(vec![Pin {
            terminal: tty.clone().0,
            leader,
            process,
            alias: Some(Alias {
                target: target.0.clone(),
                window: "seated-window".into(),
                binding: saved.0.clone(),
                process,
                verified_conversation: adapter.conversation.clone(),
            }),
        }]);
        let native = Panes::from([(tty, native)]);
        let ready = windows.merge(
            &native,
            &Panes::from([(target.clone(), adapter.clone())]),
            None,
            evidence,
        );
        assert_eq!(
            ready[&target].observation.session.as_ref().unwrap().id,
            saved
        );

        let mut held = adapter;
        held.observation.window_id = Some("reobserved-window".into());
        held.process = None;
        held.conversation = None;
        held.continuity_only = true;
        let held = Panes::from([(target.clone(), held)]);
        let request = Request {
            sources: vec![target.0.clone()],
        };
        for local in [&native, &Panes::new()] {
            let result = windows.merge(local, &held, None, evidence);
            let row = &result[&target];
            assert_eq!(row.observation.window_id.as_deref(), Some("seated-window"));
            assert!(row.observation.session.is_none());
            assert!(row.continuity_only);
            assert!(windows.resolve(&request).is_empty());
            assert!(windows.alias(&target).is_none());
            assert!(windows.hidden(&target));
        }

        let (_, mut replacement) = pane(&target.0, "reobserved-window", OTHER_SYNTHETIC_PID);
        replacement.conversation = Some("different-conversation".into());
        let session = replacement.observation.session.as_ref().unwrap().id.clone();
        let result = windows.merge(
            &native,
            &Panes::from([(target.clone(), replacement.clone())]),
            None,
            evidence,
        );
        assert_eq!(
            result[&target].observation.window_id.as_deref(),
            Some("reobserved-window")
        );
        assert_eq!(
            result[&target].observation.session.as_ref().unwrap().id,
            session
        );
        assert_ne!(session, saved);
        assert!(windows.alias(&target).is_none());
        let fresh = windows.resolve(&request);
        assert_eq!(fresh[0].session, Some(session.0));

        replacement.continuity_only = true;
        replacement.process = None;
        replacement.conversation = None;
        let held = windows.merge(
            &native,
            &Panes::from([(target.clone(), replacement)]),
            None,
            evidence,
        );
        assert!(held[&target].continuity_only);
        assert_eq!(windows.resolve(&request), fresh);
    }

    #[test]
    fn a_held_adapter_row_does_not_duplicate_a_native_pin() {
        let pid = std::process::id();
        let leader = Leader(
            pid,
            process_stamp(pid, worker_effective_uid().unwrap())
                .unwrap()
                .0,
        );
        let (tty, native) = pane("tty:plain", "tty:plain", SYNTHETIC_PID);
        let (target, mut adapter) = pane("adapter-pane", "adapter-window", SYNTHETIC_PID);
        adapter.terminal = Some((tty.clone(), leader));
        let view = Panes::from([(target.clone(), adapter.clone())]);
        let native = Panes::from([(tty.clone(), native)]);
        let evidence = |target: &TargetId| Some((leader, observed_terminal(target).unwrap().1));
        let process = adapter.process.unwrap();
        let restore_pin = || {
            let windows = Windows::default();
            windows.restore_pins(vec![Pin {
                terminal: tty.0.clone(),
                leader,
                process,
                alias: None,
            }]);
            windows
        };
        let windows = restore_pin();
        let full = windows.merge(&native, &view, None, evidence);
        let request = Request {
            sources: vec![target.0.clone()],
        };
        assert_eq!(full.len(), 1);
        assert_eq!(windows.resolve(&request)[0].target, tty.0);

        adapter.continuity_only = true;
        adapter.process = None;
        adapter.conversation = None;
        adapter.terminal = None;
        let held = Panes::from([(target.clone(), adapter)]);
        let incomplete = windows.merge(&Panes::new(), &held, None, |_| None);
        assert_eq!(incomplete.len(), 1);
        assert_eq!(
            incomplete[&tty].observation.window_id.as_ref(),
            Some(&tty.0)
        );
        assert!(incomplete[&tty].observation.session.is_none());
        assert!(windows.hidden(&target));
        assert!(windows.resolve(&request).is_empty());

        let recovered = windows.merge(&native, &view, None, evidence);
        assert_eq!(recovered, full);
        assert_eq!(windows.resolve(&request)[0].target, tty.0);

        // The first complete adapter read can establish the correspondence
        // before the native source publishes after a restart.
        let restarted = restore_pin();
        let pending = restarted.merge(&Panes::new(), &view, None, |_| None);
        assert_eq!(pending, incomplete);
        let gap = restarted.merge(&Panes::new(), &held, None, |_| None);
        assert_eq!(gap, incomplete);
        assert!(restarted.resolve(&request).is_empty());
    }

    #[test]
    fn a_verified_adapter_window_remains_resolvable_during_a_read_gap() {
        let (target, mut adapter) = pane("w9:p1", "adapter-window", SYNTHETIC_PID);
        let pid = std::process::id();
        let leader = Leader(
            pid,
            process_stamp(pid, worker_effective_uid().unwrap())
                .unwrap()
                .0,
        );
        let windows = Windows::default();
        windows.restore_pins(vec![Pin {
            terminal: "tty:unrelated".into(),
            leader,
            process: (OTHER_SYNTHETIC_PID, NonZeroU64::MIN),
            alias: None,
        }]);
        let request = Request {
            sources: vec![target.0.clone()],
        };
        let ready = windows.merge(
            &Panes::new(),
            &Panes::from([(target.clone(), adapter.clone())]),
            None,
            |_| None,
        );
        let before = windows.resolve(&request);
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].target, target.0);

        adapter.continuity_only = true;
        adapter.process = None;
        adapter.conversation = None;
        let held = windows.merge(
            &Panes::new(),
            &Panes::from([(target.clone(), adapter)]),
            None,
            |_| None,
        );
        assert!(held[&target].continuity_only);
        assert_eq!(held[&target].observation, ready[&target].observation);
        assert_eq!(windows.resolve(&request), before);
    }

    #[test]
    fn a_native_alias_keeps_the_held_adapter_window_continuity_only() {
        let windows = Windows::default();
        let (target, mut adapter) = pane("pane", "plugin-id", SYNTHETIC_PID);
        let (tty, mut local) = pane("tty:plain", "tty:plain", SYNTHETIC_PID);
        local
            .observation
            .session
            .as_mut()
            .unwrap()
            .window_rebind_verified = true;
        let native = Panes::from([(tty, local)]);
        let mut plugin = Panes::from([(target.clone(), adapter.clone())]);
        let ready = windows.merge(&native, &plugin, None, observed_terminal);
        assert!(ready[&target].observation.session.is_some());
        assert!(!ready[&target].continuity_only);

        adapter.continuity_only = true;
        plugin.insert(target.clone(), adapter);
        let held = windows.merge(&native, &plugin, None, observed_terminal);
        let row = &held[&target];
        assert!(row.continuity_only);
        let session = row.observation.session.as_ref().unwrap();
        assert!(!session.window_rebind_verified);
        assert!(session.ended_predecessor.is_none());

        plugin.get_mut(&target).unwrap().continuity_only = false;
        let restored = windows.merge(&native, &plugin, None, observed_terminal);
        assert!(!restored[&target].continuity_only);
    }

    #[test]
    fn a_lagging_adapter_cannot_bind_a_new_conversation_to_the_old_seat() {
        use azami_plugin::claude_process::{process_stamp, worker_effective_uid};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("windows");
        let windows = Windows::persistent(path.clone(), true);
        windows.pins.as_ref().unwrap().prepare().unwrap();
        let pid = std::process::id();
        let leader = Leader(
            pid,
            process_stamp(pid, worker_effective_uid().unwrap())
                .unwrap()
                .0,
        );
        let native = Panes::from([pane("tty:plain", "tty:plain", SYNTHETIC_PID)]);
        let mut plugin = Panes::from([pane("pane", "plugin-id", SYNTHETIC_PID)]);
        let target = TargetId("pane".into());
        plugin.get_mut(&target).unwrap().conversation = Some("old".into());
        let observed = |session: &str| {
            Some((
                leader,
                ProcessConversation {
                    pid: SYNTHETIC_PID,
                    generation: NonZeroU64::MIN,
                    session_id: session.into(),
                },
            ))
        };
        let first = windows.merge(&native, &plugin, windows.pins.as_deref(), |_| {
            observed("old")
        });
        assert!(first[&target].observation.session.is_some());

        // The native registration changes before the provider reports it.
        let stale = windows.merge(&native, &plugin, windows.pins.as_deref(), |_| {
            observed("new")
        });
        assert!(stale[&target].observation.session.is_none());
        assert!(windows.hidden(&target));
        let fallback = windows.merge(&native, &Panes::new(), windows.pins.as_deref(), |_| {
            observed("new")
        });
        assert!(fallback[&target].observation.session.is_none());
        assert!(windows.alias(&target).is_none());

        let windows = Windows::persistent(path, true);
        windows.pins.as_ref().unwrap().prepare().unwrap();
        let after_restart = windows.merge(&native, &Panes::new(), windows.pins.as_deref(), |_| {
            observed("new")
        });
        assert!(after_restart[&target].observation.session.is_none());
        assert!(windows.alias(&target).is_none());

        let pane = plugin.get_mut(&target).unwrap();
        pane.conversation = Some("new".into());
        pane.observation.session.as_mut().unwrap().id = SessionId("new-binding".into());
        windows.merge(&native, &plugin, windows.pins.as_deref(), |_| {
            observed("new")
        });
        let fallback = windows.merge(&native, &Panes::new(), windows.pins.as_deref(), |_| {
            observed("new")
        });
        assert_eq!(
            fallback[&target].observation.session.as_ref().unwrap().id.0,
            "new-binding"
        );
        assert_eq!(windows.alias(&target).unwrap().1.binding, "new-binding");
    }

    fn observed_terminal(_: &TargetId) -> Option<(Leader, ProcessConversation)> {
        Some((
            Leader(OTHER_SYNTHETIC_PID, NonZeroU64::MIN),
            ProcessConversation {
                pid: SYNTHETIC_PID,
                generation: NonZeroU64::MIN,
                session_id: "conversation".into(),
            },
        ))
    }

    #[test]
    fn an_unreadable_window_pin_does_not_interrupt_other_observations() {
        use azami_plugin::claude_process::{process_stamp, worker_effective_uid};

        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let leader = Leader(pid, process_stamp(pid, uid).unwrap().0);
        let evidence = |target: &TargetId| {
            Some((
                leader,
                ProcessConversation {
                    pid: if target.0 == "tty:broken" {
                        SYNTHETIC_PID
                    } else {
                        OTHER_SYNTHETIC_PID
                    },
                    generation: NonZeroU64::MIN,
                    session_id: "conversation".into(),
                },
            ))
        };
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("windows");
        let before = Windows::persistent(directory.clone(), true);
        before.pins.as_ref().unwrap().prepare().unwrap();
        let broken = pane("tty:broken", "tty:broken", SYNTHETIC_PID);
        let (provider_target, provider_pane) =
            pane("provider-pane", "provider-window", SYNTHETIC_PID);
        let mut provider = Panes::from([(provider_target.clone(), provider_pane)]);
        let broken_view = Panes::from([broken.clone()]);
        before.merge(&broken_view, &provider, before.pins.as_deref(), evidence);
        before.merge(
            &broken_view,
            &Panes::new(),
            before.pins.as_deref(),
            evidence,
        );
        assert!(before.alias(&provider_target).is_some());

        let pin = std::fs::read_dir(&directory)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        std::fs::write(pin, b"invalid pin").unwrap();
        provider.get_mut(&provider_target).unwrap().conversation = Some("old-conversation".into());

        let replacement = Windows::persistent(directory, true);
        replacement.pins.as_ref().unwrap().prepare().unwrap();
        let broken_target = broken.0.clone();
        let current = broken.1.observation.clone();
        let (live_target, live) = pane("tty:live", "tty:live", OTHER_SYNTHETIC_PID);
        let healthy = live.observation.clone();
        let native = Panes::from([broken, (live_target.clone(), live)]);
        let initial = replacement.merge(&native, &provider, replacement.pins.as_deref(), evidence);
        assert_eq!(initial[&broken_target].observation, current);
        assert!(!initial.contains_key(&provider_target));
        assert!(replacement.hidden(&provider_target));
        assert!(replacement.alias(&provider_target).is_none());
        assert_eq!(initial[&live_target].observation, healthy);

        let updated = replacement.merge(
            &native,
            &Panes::new(),
            replacement.pins.as_deref(),
            evidence,
        );
        assert_eq!(updated.len(), 2);
        assert_eq!(updated[&broken_target].observation, current);
        assert_eq!(updated[&live_target].observation, healthy);
        assert!(replacement.alias(&provider_target).is_none());
    }

    #[test]
    fn waits_to_publish_a_native_address_until_the_known_adapter_conversation_is_verified() {
        let windows = Windows::default();
        let native = Panes::from([pane("tty:plain", "tty:plain", SYNTHETIC_PID)]);
        let mut plugin = Panes::from([pane("pane", "plugin-id", SYNTHETIC_PID)]);
        let target = TargetId("pane".into());
        plugin.get_mut(&target).unwrap().conversation = None;
        plugin.get_mut(&target).unwrap().observation.session = None;

        let waiting = windows.merge(&native, &plugin, None, observed_terminal);
        assert_eq!(waiting.len(), 1);
        assert!(waiting[&target].observation.session.is_none());
        assert!(windows.choices.lock().unwrap().canonical.is_empty());

        plugin = Panes::from([pane("pane", "plugin-id", SYNTHETIC_PID)]);
        let verified = windows.merge(&native, &plugin, None, observed_terminal);
        assert_eq!(verified, plugin);
    }

    #[test]
    fn a_shared_receiver_updates_activity_without_an_adapter_event() {
        use azami_plugin::worker::TargetKind;

        let windows = Windows::default();
        let (tty, mut terminal) = pane("tty:shared", "tty:shared", SYNTHETIC_PID);
        terminal.observation.kind = TargetKind::AttachedSharedTerminal;
        let session = terminal.observation.session.as_mut().unwrap();
        session.agent_label = Some("agy".into());
        session.activity = Some("working".into());
        let adapter = TargetId("pane".into());
        let mut plugin_pane = terminal.clone();
        plugin_pane.observation.target = adapter.clone();
        plugin_pane.observation.window_id = Some("adapter-window".into());
        plugin_pane.observation.alternate_target_id = Some(tty.0.clone());
        plugin_pane.observation.label = Some("Shared receiver".into());
        let mut plugin = Panes::from([(adapter.clone(), plugin_pane)]);

        let busy = windows.merge(
            &Panes::from([(tty.clone(), terminal.clone())]),
            &plugin,
            None,
            |_| None,
        );
        assert_eq!(
            busy[&tty].observation.alternate_target_id,
            Some(adapter.0.clone())
        );

        let session = terminal.observation.session.as_mut().unwrap();
        session.activity = Some("idle".into());
        session.window_rebind_verified = true;
        session.ended_predecessor = Some(Box::new(EndedWindow {
            destination_alias: None,
            pane_id: "tty:closed".into(),
            session_id: session.id.0.clone(),
            window_id: "tty:closed".into(),
        }));
        let native = Panes::from([(tty.clone(), terminal)]);
        let idle = windows.merge(&native, &plugin, None, |_| None);
        assert_eq!(
            idle[&tty].observation.alternate_target_id,
            Some(adapter.0.clone())
        );
        assert_eq!(idle[&tty].observation.window_id, Some(tty.0.clone()));
        assert_eq!(
            idle[&tty].observation.session,
            native[&tty].observation.session
        );
        let request = Request {
            sources: vec![adapter.0.clone()],
        };
        let resolved = windows.resolve(&request);
        assert!(
            matches!(resolved.as_slice(), [target] if target.target == tty.0 && target.shared_terminal),
            "the Worker must mark the shared receiver behind an adapter pane: {resolved:?}"
        );
        assert_eq!(
            idle[&tty]
                .observation
                .session
                .as_ref()
                .unwrap()
                .activity
                .as_deref(),
            Some("idle")
        );

        let missing = windows.merge(&Panes::new(), &plugin, None, |_| None);
        assert!(
            missing.is_empty(),
            "an old adapter row cannot keep a missing receiver busy"
        );
        assert!(windows.resolve(&request).is_empty());

        plugin
            .get_mut(&adapter)
            .unwrap()
            .observation
            .session
            .as_mut()
            .unwrap()
            .id = SessionId("different-conversation".into());
        let changed = windows.merge(&native, &plugin, None, |_| None);
        assert!(changed[&tty].observation.alternate_target_id.is_none());
    }

    #[test]
    fn publishes_activity_for_the_verified_adapter_of_an_adopted_native_window() {
        let windows = Windows::default();
        let (tty, mut terminal) = pane("tty:plain", "tty:plain", SYNTHETIC_PID);
        terminal.observation.kind = azami_plugin::worker::TargetKind::NativeTerminal;
        let native = Panes::from([(tty.clone(), terminal)]);
        let (adapter_id, mut adapter) = pane("pane", "plugin-id", SYNTHETIC_PID);
        adapter.observation.label = Some("directory-idle".into());

        let first = windows.merge(&native, &Panes::new(), None, observed_terminal);
        assert_eq!(first, native);
        for activity in ["idle", "working"] {
            adapter.observation.session.as_mut().unwrap().activity = Some(activity.into());
            let plugin = Panes::from([(adapter_id.clone(), adapter.clone())]);
            let adopted = windows.merge(&native, &plugin, None, observed_terminal);
            let observed = &adopted[&tty].observation;
            assert_eq!(observed.label.as_deref(), Some("directory-idle"));
            assert_eq!(observed.window_id, native[&tty].observation.window_id);
            let session = observed.session.as_ref().unwrap();
            assert_eq!(
                session.id,
                native[&tty].observation.session.as_ref().unwrap().id
            );
            assert!(windows.hidden(&adapter_id));
            assert_eq!(session.activity.as_deref(), Some(activity));
        }

        let missing = windows.merge(&native, &Panes::new(), None, observed_terminal);
        assert_eq!(missing, native);

        let plugin = Panes::from([(adapter_id.clone(), adapter.clone())]);
        let matched = windows.merge(&native, &plugin, None, observed_terminal);
        assert_eq!(
            matched[&tty]
                .observation
                .session
                .as_ref()
                .unwrap()
                .activity
                .as_deref(),
            Some("working")
        );
        adapter.conversation = Some("different-conversation".into());
        adapter.observation.session.as_mut().unwrap().id =
            SessionId("different-conversation".into());
        let plugin = Panes::from([(adapter_id, adapter)]);
        let mismatched = windows.merge(&native, &plugin, None, observed_terminal);
        assert_eq!(mismatched, native);
    }

    #[test]
    fn preserves_native_window_across_plugin_start_and_stop() {
        let windows = Windows::default();
        let plain = TargetId("tty:plain".into());
        let native = Panes::from([pane("tty:plain", "tty:plain", SYNTHETIC_PID)]);
        let plugin = Panes::from([
            pane("pane", "plugin-id", SYNTHETIC_PID),
            pane("other", "other-id", OTHER_SYNTHETIC_PID),
        ]);
        let initial = windows.merge(
            &native,
            &Panes::new(),
            windows.pins.as_deref(),
            observed_terminal,
        );
        let running = windows.merge(&native, &plugin, windows.pins.as_deref(), observed_terminal);
        assert_eq!(running.len(), 2);
        let mut adopted = initial[&plain].clone();
        adopted.observation.alternate_target_id = Some("pane".into());
        assert_eq!(running[&plain], adopted);
        let adapter = TargetId("pane".into());
        assert!(windows.hidden(&adapter));
        let other = TargetId("other".into());
        assert_eq!(running[&other], plugin[&other]);
        assert_eq!(
            windows.merge(
                &native,
                &Panes::new(),
                windows.pins.as_deref(),
                observed_terminal
            ),
            initial
        );
    }

    #[test]
    fn a_fresh_store_does_not_adopt_either_duplicate_adapter_window() {
        let root = tempfile::tempdir().unwrap();
        let windows = Windows::persistent(root.path().join("pins"), true);
        let pins = windows.pins.as_deref().unwrap();
        pins.prepare().unwrap();
        let (tty, native) = pane("tty:plain", "tty:plain", SYNTHETIC_PID);
        let adapter = Panes::from([
            pane("first", "first-window", SYNTHETIC_PID),
            pane("second", "second-window", SYNTHETIC_PID),
        ]);
        let published = windows.merge(
            &Panes::from([(tty.clone(), native)]),
            &adapter,
            Some(pins),
            observed_terminal,
        );
        assert_eq!(published.len(), 1);
        assert!(published[&tty].observation.session.is_some());
        let (leader, owner) = observed_terminal(&tty).unwrap();
        assert_eq!(
            pins.load(&tty.0, leader).unwrap(),
            Some(((owner.pid, owner.generation), None))
        );
    }

    #[test]
    fn preserves_plugin_window_while_its_native_terminal_remains_live() {
        let windows = Windows::default();
        let native = Panes::from([pane("tty:plain", "tty:plain", SYNTHETIC_PID)]);
        let first = Panes::from([pane("pane", "plugin-id", SYNTHETIC_PID)]);
        let replacement = Panes::from([pane("pane", "restarted-plugin-id", SYNTHETIC_PID)]);
        let initial = windows.merge(&native, &first, windows.pins.as_deref(), observed_terminal);
        assert_eq!(
            windows.merge(
                &native,
                &Panes::new(),
                windows.pins.as_deref(),
                observed_terminal
            ),
            initial
        );
        let pane = TargetId("pane".into());
        assert_eq!(windows.alias(&pane).unwrap().0.0, "tty:plain");
        assert_eq!(
            windows.merge(
                &native,
                &replacement,
                windows.pins.as_deref(),
                observed_terminal
            ),
            initial
        );
        assert_eq!(windows.alias(&pane).unwrap().1.window, "plugin-id");
    }
}
