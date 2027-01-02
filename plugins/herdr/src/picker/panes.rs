//! Window rows and selection identities used by the Picker.

use serde::Serialize;

use super::{Activity, PickerAgent, PickerWindow, controls::Place, terminal::PaneState};

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct Binding {
    pub node: String,
    pub pane: String,
    pub session: String,
    pub revision: String,
    #[serde(skip)]
    pub local: Option<LocalWindow>,
}

impl Binding {
    pub(super) fn window_id(&self) -> Option<&str> {
        self.local.as_ref().map(|window| window.window.as_str())
    }

    pub fn pending_window(&self) -> Option<&str> {
        self.window_id().filter(|_| self.session.is_empty())
    }

    fn terminal(&self) -> Option<&str> {
        self.local.as_ref()?.terminal.as_deref()
    }

    /// Decide whether newer evidence describes the window and conversation selected here.
    ///
    /// A new window learns its conversation, address and revision at different times.
    /// The Herdr terminal proves that it is still the same window.
    pub(super) fn continues_as(&self, current: &Self) -> bool {
        self == current
            || (self.node == current.node
                && self.terminal().is_some()
                && self.terminal() == current.terminal()
                && (self.session.is_empty() || self.session == current.session))
    }

    pub(super) fn is_shown_by(&self, pane: &Pane) -> bool {
        pane.unobserved_member.is_none()
            && pane.is_window(
                self.terminal(),
                &self.node,
                &self.pane,
                self.window_id(),
                &self.session,
            )
    }

    pub(super) fn disagrees_with(&self, observed: &Self) -> bool {
        if self.pending_window().is_some() {
            return !self.continues_as(observed);
        }
        self.session != observed.session
            || (!self.revision.is_empty()
                && !observed.revision.is_empty()
                && self.revision != observed.revision)
            || self
                .local
                .as_ref()
                .zip(observed.local.as_ref())
                .is_some_and(|(reviewed, current)| reviewed != current)
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct LocalWindow {
    pub source: String,
    pub window: String,
    /// The Herdr terminal, which outlives every address reported for the window.
    pub terminal: Option<String>,
}

/// Freshness of the Server's observation, before Picker display classification.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ObservationFreshness {
    Current,
    Stale,
    #[default]
    Unavailable,
}

/// Facts from a scoped observation read. A row grants no authority to change a seat.
#[derive(Default)]
pub struct ObservedPane {
    pub node: String,
    pub pane: String,
    pub window: Option<String>,
    pub session: String,
    pub label: Option<String>,
    pub activity: Option<String>,
    pub runtime: Option<String>,
    pub binding_revision: Option<String>,
    pub freshness: ObservationFreshness,
    pub has_seating_issue: bool,
    pub shared_server_disconnected: bool,
}

impl ObservedPane {
    /// Display an occupied window even when the enrolled view withheld its revision.
    pub fn into_row(self, enrolled_current_panes: bool) -> Pane {
        let current = self.freshness == ObservationFreshness::Current;
        let seated = enrolled_current_panes
            && current
            && self.binding_revision.is_none()
            && !self.has_seating_issue;
        let revision = self.binding_revision.unwrap_or_default();
        let local = if self.session.is_empty() && !revision.is_empty() {
            self.window.clone().map(|window| LocalWindow {
                source: self.pane.clone(),
                window,
                terminal: None,
            })
        } else {
            None
        };
        let binding = (current && (!self.session.is_empty() || local.is_some())).then(|| Binding {
            node: self.node.clone(),
            pane: self.pane.clone(),
            session: self.session,
            revision,
            local,
        });
        let mut row = Pane {
            node: self.node,
            id: self.pane,
            window_id: self.window,
            session: binding
                .as_ref()
                .map_or_else(String::new, |binding| binding.session.clone()),
            label: self.label.unwrap_or_default(),
            binding,
            activity: if current {
                Activity::observed(self.activity.as_deref())
            } else {
                Activity::Unknown
            },
            agent: self
                .runtime
                .as_deref()
                .and_then(PickerAgent::from_runtime_id),
            ..Pane::default()
        };
        if current && self.shared_server_disconnected {
            row.binding = None;
            row.state = PaneState::SharedServerDisconnected;
        } else if seated {
            row.state = PaneState::Seated;
        } else {
            row.classify_observation(self.freshness == ObservationFreshness::Stale);
        }
        row
    }
}

#[derive(Clone, Default)]
pub struct Pane {
    pub node: String,
    pub id: String,
    /// The Herdr terminal keeps the cursor and marks on a window whose address changes.
    pub terminal: Option<String>,
    pub unobserved_member: Option<String>,
    pub window_id: Option<String>,
    pub session: String,
    pub label: String,
    pub state: PaneState,
    pub binding: Option<Binding>,
    pub activity: Activity,
    pub agent: Option<PickerAgent>,
    pub group: Option<(String, String)>,
    pub place: Place,
    pub source: bool,
}

#[derive(PartialEq, Eq)]
pub(super) enum WindowMatch {
    Same,
    Unconfirmed,
    Different,
}

impl Pane {
    /// Classify a server row using its binding evidence and freshness.
    fn classify_observation(&mut self, stale: bool) {
        self.state = if self.vacancy().is_some() {
            PaneState::Ready
        } else if stale {
            PaneState::Stale
        } else {
            PaneState::Unavailable
        };
    }

    /// Decide whether this row shows the window that a cursor or mark refers to.
    ///
    /// Two known Herdr terminals settle it. Other rows compare their reported address.
    fn is_window(
        &self,
        terminal: Option<&str>,
        node: &str,
        pane: &str,
        window: Option<&str>,
        session: &str,
    ) -> bool {
        self.terminal.as_deref().zip(terminal).map_or_else(
            || self.matches_window(node, pane, window, session),
            |(current, selected)| current == selected,
        )
    }

    pub(super) fn matches_window(
        &self,
        node: &str,
        pane: &str,
        window: Option<&str>,
        session: &str,
    ) -> bool {
        self.window_match(node, pane, window, session) == WindowMatch::Same
    }

    pub(super) fn window_match(
        &self,
        node: &str,
        pane: &str,
        window: Option<&str>,
        session: &str,
    ) -> WindowMatch {
        if self.node != node || self.id != pane {
            return WindowMatch::Different;
        }
        if let Some(window) = window {
            return match self.window_id.as_deref() {
                Some(current) if current == window => WindowMatch::Same,
                Some(_) => WindowMatch::Different,
                None => WindowMatch::Unconfirmed,
            };
        }
        if session.is_empty() || self.session == session {
            return WindowMatch::Same;
        }
        if self.session.is_empty() && self.vacancy().and_then(Binding::pending_window).is_none() {
            return WindowMatch::Unconfirmed;
        }
        WindowMatch::Different
    }

    pub fn vacancy(&self) -> Option<&Binding> {
        self.binding
            .as_ref()
            .filter(|binding| !binding.revision.is_empty())
    }
}

#[derive(Default)]
pub struct PaneData {
    pub windows: Vec<PickerWindow>,
    pub server_panes: Vec<Pane>,
    pub verified: bool,
    pub node: Option<String>,
}

#[cfg(test)]
#[test]
fn antigravity_window_display_does_not_grant_seating_authority() {
    let observed = ObservedPane {
        node: "node".into(),
        pane: "pane".into(),
        window: Some("window".into()),
        runtime: Some("agy".into()),
        freshness: ObservationFreshness::Current,
        has_seating_issue: true,
        ..Default::default()
    };
    let row = observed.into_row(true);
    assert!(matches!(row.agent, Some(PickerAgent::Antigravity)));
    assert!(matches!(row.state, PaneState::Unavailable));
    assert!(row.vacancy().is_none());
}

pub struct UnobservedSeat<'a, Details> {
    pub member: &'a str,
    pub node: &'a str,
    pub id: &'a str,
    pub window_id: Option<&'a str>,
    pub session: &'a str,
    pub details: Details,
}

impl PaneData {
    pub fn displayed<'a, Details>(
        &self,
        node: Option<&str>,
        source: Option<&str>,
        fallback: impl IntoIterator<Item = UnobservedSeat<'a, Details>>,
    ) -> Vec<Pane>
    where
        Details: FnOnce() -> (String, Activity),
    {
        let mut panes = place_windows(
            self.windows.clone(),
            if self.verified {
                self.server_panes.clone()
            } else {
                Vec::new()
            },
            node,
            source,
        );
        let seats: Vec<_> = fallback.into_iter().collect();
        // Hide a window that may belong to a seat before adding the seat rows,
        // so one seat's row never stands in for another seat's window.
        panes.retain(|pane| {
            let mut unconfirmed = false;
            for seat in &seats {
                match pane.window_match(seat.node, seat.id, seat.window_id, seat.session) {
                    WindowMatch::Same => return true,
                    WindowMatch::Unconfirmed => unconfirmed = true,
                    WindowMatch::Different => {}
                }
            }
            !unconfirmed
        });
        for seat in seats {
            if panes
                .iter()
                .filter(|pane| pane.unobserved_member.is_none())
                .any(|pane| pane.matches_window(seat.node, seat.id, seat.window_id, seat.session))
            {
                continue;
            }
            let place = if node == Some(seat.node) {
                Place::Elsewhere
            } else {
                Place::Remote
            };
            let (label, activity) = (seat.details)();
            panes.push(Pane {
                node: seat.node.into(),
                id: seat.id.into(),
                unobserved_member: Some(seat.member.into()),
                window_id: seat.window_id.map(str::to_owned),
                session: seat.session.to_owned(),
                label,
                activity,
                place,
                ..Pane::default()
            });
        }
        panes
    }
}

pub fn place_windows(
    windows: Vec<PickerWindow>,
    mut observed: Vec<Pane>,
    local_node: Option<&str>,
    source: Option<&str>,
) -> Vec<Pane> {
    let mut result = Vec::new();
    for window in windows {
        let (adopted_id, adopted_session) = window
            .adopted
            .as_ref()
            .map_or((None, None), |(id, session)| {
                (Some(id.as_str()), session.as_deref())
            });
        let index = observed.iter().position(|pane| {
            Some(pane.node.as_str()) == local_node
                && (adopted_id == Some(pane.id.as_str())
                    || (pane.id == window.id
                        && (pane
                            .binding
                            .as_ref()
                            .and_then(Binding::pending_window)
                            .is_some()
                            || (pane.state == PaneState::SharedServerDisconnected
                                && pane.window_id.is_some()
                                && pane.window_id == window.window_id))))
        });
        let is_source = adopted_id.unwrap_or(&window.id) == source.unwrap_or_default();
        let no_agent = !window.agent_reported && adopted_session.is_none();
        let mut pane = if let Some(index) = index {
            observed.swap_remove(index)
        } else {
            Pane {
                node: local_node.unwrap_or_default().to_owned(),
                id: window.id.clone(),
                ..Pane::default()
            }
        };
        pane.terminal.clone_from(&window.window_id);
        if pane.binding.as_ref().is_some_and(|binding| {
            let native_alias = window.id != binding.pane
                && adopted_id == Some(binding.pane.as_str())
                && adopted_session.is_none();
            let adapter_window = matches!(window.agent, Some(PickerAgent::Codex))
                && binding.pending_window() == window.window_id.as_deref();
            binding.session.is_empty() && !native_alias && !adapter_window
        }) {
            pane.binding = None;
            pane.state = PaneState::Unavailable;
        }
        if no_agent
            && pane.binding.is_none()
            && pane.agent.is_none()
            && pane.state != PaneState::SharedServerDisconnected
        {
            pane.state = PaneState::NoAgent;
        }
        if pane.binding.as_ref().is_some_and(|binding| {
            !binding.session.is_empty() && adopted_session != Some(binding.session.as_str())
        }) {
            pane.binding = None;
            pane.state = if adopted_session.is_some() {
                PaneState::SessionChanged
            } else {
                PaneState::Unavailable
            };
        }
        pane.session = window
            .adopted
            .and_then(|(_, session)| session)
            .unwrap_or_default();
        if window.repo_unverified && !is_source {
            pane.binding = None;
            pane.state = PaneState::RepoUnverified;
        }
        let adapter_address = pane.id == window.id;
        if let Some(binding) = &mut pane.binding {
            binding.local = window.window_id.as_deref().map(|id| LocalWindow {
                source: window.id,
                window: binding.pending_window().unwrap_or(id).to_owned(),
                terminal: Some(id.to_owned()),
            });
            if binding.local.is_none() {
                pane.binding = None;
                pane.state = PaneState::Unavailable;
            }
        }
        pane.source = is_source;
        if adapter_address {
            pane.window_id = window.window_id;
        }
        pane.activity = window.activity;
        pane.agent = pane.agent.or(window.agent);
        pane.group = Some((window.group_id, window.group));
        pane.place = if window.nearby {
            Place::Nearby
        } else {
            Place::Elsewhere
        };
        if !window.name.is_empty() {
            pane.label = window.name;
        }
        result.push(pane);
    }
    if let Some(node) = local_node {
        for mut pane in observed {
            if pane.node != node {
                pane.place = Place::Remote;
                if pane
                    .binding
                    .as_ref()
                    .and_then(Binding::pending_window)
                    .is_some()
                {
                    pane.binding = None;
                    pane.state = PaneState::Unavailable;
                }
                result.push(pane);
            }
        }
    }
    result
}

fn visible(
    panes: &[Pane],
    include: impl Fn(&Pane) -> bool,
) -> impl Iterator<Item = (usize, &Pane)> {
    panes
        .iter()
        .enumerate()
        .filter(move |(_, pane)| include(pane))
}

pub fn focus_place(panes: &[Pane], include: impl Fn(&Pane) -> bool + Copy) -> usize {
    visible(panes, include)
        .find(|(_, pane)| pane.source)
        .or_else(|| visible(panes, include).next())
        .map_or(panes.len(), |(index, _)| index)
}

pub fn restore_focus(
    panes: &[Pane],
    include: impl Fn(&Pane) -> bool + Copy,
    previous: Option<&Pane>,
) -> usize {
    if let Some(previous) = previous
        && let Some(member) = &previous.unobserved_member
        && let Some((index, _)) = visible(panes, include).find(|(_, pane)| {
            pane.unobserved_member.as_ref() == Some(member) && pane.node == previous.node
        })
    {
        return index;
    }
    previous
        .and_then(|previous| {
            visible(panes, include)
                .find(|(_, pane)| {
                    if previous.unobserved_member.is_some() && pane.unobserved_member.is_some() {
                        return false;
                    }
                    let node = if previous.place != Place::Remote
                        && pane.place != Place::Remote
                        && (previous.node.is_empty() || pane.node.is_empty())
                    {
                        &pane.node
                    } else {
                        &previous.node
                    };
                    pane.is_window(
                        previous.terminal.as_deref(),
                        node,
                        &previous.id,
                        previous.window_id.as_deref(),
                        &previous.session,
                    )
                })
                .map(|(index, _)| index)
        })
        .unwrap_or_else(|| focus_place(panes, include))
}

pub fn move_focus(
    panes: &[Pane],
    include: impl Fn(&Pane) -> bool + Copy,
    focus: usize,
    forward: bool,
) -> usize {
    let next = if forward {
        visible(panes, include).find(|(index, _)| *index > focus)
    } else {
        visible(panes, include)
            .take_while(|(index, _)| *index < focus)
            .last()
    };
    next.map_or(focus, |(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unresolved_local_session_is_not_displayed_as_a_changed_session() {
        let local = PickerWindow {
            adopted: Some(("same-pane".into(), None)),
            id: "same-pane".into(),
            name: "Live pane".into(),
            group: String::new(),
            group_id: String::new(),
            nearby: true,
            activity: Activity::Unknown,
            agent: Some(PickerAgent::Codex),
            agent_reported: true,
            window_id: Some("same-window".into()),
            repo_unverified: false,
        };
        let observed = Pane {
            node: "node".into(),
            id: "same-pane".into(),
            window_id: Some("same-window".into()),
            state: PaneState::Ready,
            binding: Some(Binding {
                node: "node".into(),
                pane: "same-pane".into(),
                session: "known-session".into(),
                revision: "revision".into(),
                local: None,
            }),
            ..Pane::default()
        };
        let place = |local| place_windows(vec![local], vec![observed.clone()], Some("node"), None);
        let panes = place(local.clone());
        let [pane] = panes.as_slice() else {
            panic!("expected one window");
        };
        assert!(
            pane.vacancy().is_none(),
            "an unverified window is unsafe to seat"
        );
        assert!(pane.state == PaneState::Unavailable);
        assert_eq!(
            pane.state.selection_help(),
            Some("herdr-picker-unavailable-help")
        );
        for (session, state, vacant) in [
            ("known-session", PaneState::Ready, true),
            ("different", PaneState::SessionChanged, false),
        ] {
            let mut local = local.clone();
            local.adopted.as_mut().unwrap().1 = Some(session.into());
            let panes = place(local);
            assert!(panes[0].state == state);
            assert_eq!(panes[0].vacancy().is_some(), vacant);
        }
    }

    #[test]
    fn displayed_builds_fallback_details_only_for_missing_seats() {
        let data = PaneData {
            windows: vec![PickerWindow {
                adopted: Some(("observed".into(), None)),
                id: "observed".into(),
                name: "Observed pane".into(),
                group: String::new(),
                group_id: String::new(),
                nearby: true,
                activity: Activity::Unknown,
                agent: None,
                agent_reported: false,
                window_id: None,
                repo_unverified: false,
            }],
            ..Default::default()
        };
        let fallback = ["observed", "missing"]
            .into_iter()
            .map(|id| UnobservedSeat {
                member: id,
                node: "node",
                id,
                window_id: None,
                session: "",
                details: move || {
                    assert_eq!(id, "missing");
                    ("Missing pane".into(), Activity::Unknown)
                },
            });

        let panes = data.displayed(Some("node"), None, fallback);
        assert_eq!(panes.len(), 2);
        assert_eq!(panes[0].label, "Observed pane");
        assert_eq!(panes[1].label, "Missing pane");
    }
}

#[cfg(test)]
mod initial_window_tests {
    use super::*;

    #[test]
    fn shell_and_unprompted_agent_are_distinct_even_when_both_observations_are_pending() {
        let windows = [("shell", None), ("codex", Some(PickerAgent::Codex))].map(|(id, agent)| {
            PickerWindow {
                adopted: None,
                id: id.into(),
                name: id.into(),
                group: String::new(),
                group_id: String::new(),
                nearby: true,
                activity: Activity::Unknown,
                agent,
                agent_reported: agent.is_some(),
                window_id: Some(id.into()),
                repo_unverified: false,
            }
        });
        let observed = ["shell", "codex"]
            .into_iter()
            .map(|id| Pane {
                node: "node".into(),
                id: id.into(),
                terminal: None,
                unobserved_member: None,
                window_id: Some(id.into()),
                session: String::new(),
                label: id.into(),
                state: PaneState::Ready,
                binding: Some(Binding {
                    node: "node".into(),
                    pane: id.into(),
                    session: String::new(),
                    revision: "revision".into(),
                    local: Some(LocalWindow {
                        source: id.into(),
                        window: id.into(),
                        terminal: Some(id.into()),
                    }),
                }),
                activity: Activity::Unknown,
                agent: None,
                group: None,
                place: Place::Nearby,
                source: false,
            })
            .collect();
        let panes = place_windows(windows.into(), observed, Some("node"), Some("shell"));
        assert!(panes[0].state == PaneState::NoAgent);
        assert!(panes[0].vacancy().is_none());
        assert!(panes[1].state == PaneState::Ready);
        assert_eq!(
            panes[1].vacancy().and_then(Binding::pending_window),
            Some("codex")
        );
    }
}

#[cfg(test)]
mod observation_projection_tests {
    use super::*;

    #[test]
    fn disconnected_shared_window_has_reopen_guidance_and_no_vacancy() {
        let pane = ObservedPane {
            node: "node".into(),
            pane: "pane".into(),
            window: Some("window".into()),
            binding_revision: Some("revision".into()),
            freshness: ObservationFreshness::Current,
            has_seating_issue: true,
            shared_server_disconnected: true,
            ..ObservedPane::default()
        }
        .into_row(true);
        assert!(matches!(pane.state, PaneState::SharedServerDisconnected));
        assert_eq!(
            pane.state.selection_help(),
            Some("cli-pane-shared-server-disconnected")
        );
        assert!(pane.vacancy().is_none());
    }

    #[test]
    fn only_current_observations_can_keep_a_revision_for_selection() {
        let row = |freshness, revision| {
            ObservedPane {
                node: "node".into(),
                pane: "pane".into(),
                window: Some("window".into()),
                session: "session".into(),
                binding_revision: revision,
                freshness,
                ..ObservedPane::default()
            }
            .into_row(true)
        };
        let occupied = row(ObservationFreshness::Current, None);
        assert!(occupied.state == PaneState::Seated);
        assert!(occupied.vacancy().is_none());
        let vacant = row(ObservationFreshness::Current, Some("revision".into()));
        assert_eq!(vacant.vacancy().unwrap().revision, "revision");
        let stale = row(ObservationFreshness::Stale, Some("revision".into()));
        assert!(stale.state == PaneState::Stale);
        assert!(stale.vacancy().is_none());
    }

    #[test]
    fn a_window_without_a_session_keeps_its_confirmed_window_id() {
        let row = ObservedPane {
            node: "node".into(),
            pane: "pane".into(),
            window: Some("window".into()),
            binding_revision: Some("revision".into()),
            freshness: ObservationFreshness::Current,
            ..ObservedPane::default()
        }
        .into_row(true);
        assert_eq!(row.vacancy().unwrap().pending_window(), Some("window"));
        assert!(row.session.is_empty());
    }
}
