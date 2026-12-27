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

    pub(super) fn matches_selection(&self, current: &Self) -> bool {
        self == current
            || (self.pending_window().is_some()
                && self.node == current.node
                && self.pane == current.pane
                && self.local == current.local)
    }

    pub(super) fn disagrees_with(&self, observed: &Self) -> bool {
        if self.pending_window().is_some() {
            return !self.matches_selection(observed);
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
}

#[derive(Clone)]
pub struct Pane {
    pub node: String,
    pub id: String,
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
                state: PaneState::Unavailable,
                binding: None,
                activity,
                agent: None,
                group: None,
                place,
                source: false,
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
        let index = observed.iter().position(|pane| {
            Some(pane.node.as_str()) == local_node
                && (window
                    .adopted
                    .as_ref()
                    .is_some_and(|(id, _)| id == &pane.id)
                    || (pane.id == window.id
                        && pane
                            .binding
                            .as_ref()
                            .and_then(Binding::pending_window)
                            .is_some()))
        });
        let is_source = window
            .adopted
            .as_ref()
            .map_or(window.id.as_str(), |(id, _)| id.as_str())
            == source.unwrap_or_default();
        let no_agent = !window.agent_reported
            && !window
                .adopted
                .as_ref()
                .is_some_and(|(_, session)| session.is_some());
        let mut pane = if let Some(index) = index {
            observed.swap_remove(index)
        } else {
            Pane {
                node: local_node.unwrap_or_default().to_owned(),
                id: window.id.clone(),
                unobserved_member: None,
                window_id: None,
                session: String::new(),
                label: String::new(),
                state: PaneState::Unavailable,
                binding: None,
                activity: Activity::Unknown,
                agent: None,
                group: None,
                place: Place::Nearby,
                source: false,
            }
        };
        if pane.binding.as_ref().is_some_and(|binding| {
            binding.session.is_empty()
                && (!matches!(window.agent, Some(PickerAgent::Codex))
                    || binding.pending_window() != window.window_id.as_deref())
        }) {
            pane.binding = None;
            pane.state = PaneState::Unavailable;
        }
        if no_agent && pane.binding.is_none() && pane.agent.is_none() {
            pane.state = PaneState::NoAgent;
        }
        if pane.binding.as_ref().is_some_and(|binding| {
            !binding.session.is_empty()
                && window
                    .adopted
                    .as_ref()
                    .and_then(|(_, session)| session.as_deref())
                    != Some(&binding.session)
        }) {
            pane.binding = None;
            pane.state = PaneState::SessionChanged;
        }
        pane.session = window
            .adopted
            .as_ref()
            .and_then(|(_, session)| session.clone())
            .unwrap_or_default();
        if window.repo_unverified && !is_source {
            pane.binding = None;
            pane.state = PaneState::RepoUnverified;
        }
        if let Some(binding) = &mut pane.binding {
            binding.local = window.window_id.clone().map(|id| LocalWindow {
                source: window.id,
                window: id,
            });
            if binding.local.is_none() {
                pane.binding = None;
                pane.state = PaneState::Unavailable;
            }
        }
        pane.source = is_source;
        pane.window_id = window.window_id;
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
                    pane.matches_window(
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
