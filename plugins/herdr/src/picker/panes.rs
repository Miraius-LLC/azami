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

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct LocalWindow {
    pub source: String,
    pub window: String,
}

#[derive(Clone)]
pub struct Pane {
    pub node: String,
    pub id: String,
    pub label: String,
    pub state: PaneState,
    pub binding: Option<Binding>,
    pub activity: Activity,
    pub agent: Option<PickerAgent>,
    pub group: Option<(String, String)>,
    pub place: Place,
    pub source: bool,
}

#[derive(Default)]
pub struct PaneData {
    pub windows: Vec<PickerWindow>,
    pub server_panes: Vec<Pane>,
    pub verified: bool,
}

pub struct UnobservedSeat<'a, Details> {
    pub node: &'a str,
    pub id: &'a str,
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
        for seat in fallback {
            if panes
                .iter()
                .any(|pane| pane.node == seat.node && pane.id == seat.id)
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
                    || (pane.state == PaneState::Pending && pane.id == window.id))
        });
        let is_source = window
            .adopted
            .as_ref()
            .map_or(window.id.as_str(), |(id, _)| id.as_str())
            == source.unwrap_or_default();
        let mut pane = if let Some(index) = index {
            observed.swap_remove(index)
        } else {
            Pane {
                node: local_node.unwrap_or_default().to_owned(),
                id: window.id.clone(),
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
            window
                .adopted
                .as_ref()
                .and_then(|(_, session)| session.as_deref())
                != Some(&binding.session)
        }) {
            pane.binding = None;
            pane.state = PaneState::SessionChanged;
        }
        if window.repo_unverified && !is_source {
            pane.binding = None;
            pane.state = PaneState::RepoUnverified;
        }
        if let Some(binding) = &mut pane.binding {
            binding.local = window.window_id.map(|id| LocalWindow {
                source: window.id,
                window: id,
            });
            if binding.local.is_none() {
                pane.binding = None;
                pane.state = PaneState::Unavailable;
            }
        }
        pane.source = is_source;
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
                result.push(pane);
            }
        }
    }
    result
}

#[derive(Default)]
pub struct RoleChoices {
    pub rows: Vec<(Binding, String)>,
    pub new_roles: bool,
}

impl RoleChoices {
    pub fn selected_bindings(&self) -> impl Iterator<Item = &Binding> {
        self.rows.iter().map(|(binding, _)| binding)
    }

    pub fn selected(&self, binding: &Binding) -> Option<&str> {
        self.rows
            .iter()
            .find(|(target, _)| target == binding)
            .map(|(_, role)| role.as_str())
    }

    pub fn toggle(&mut self, pane: &Pane, can_add: bool, vacant_roles: &[String]) -> bool {
        let Some(target) = pane.binding.as_ref().filter(|_| can_add) else {
            return false;
        };
        if let Some(index) = self.rows.iter().position(|(binding, _)| binding == target) {
            self.rows.remove(index);
            if self.rows.is_empty() {
                self.new_roles = false;
            }
            false
        } else if !self.new_roles
            && let Some(role) = vacant_roles
                .iter()
                .find(|role| !self.rows.iter().any(|(_, chosen)| chosen == *role))
        {
            self.rows.push((target.clone(), role.clone()));
            false
        } else {
            self.rows.is_empty() || self.new_roles
        }
    }

    pub fn can_name_role(&self, pane: &Pane, can_add: bool) -> bool {
        can_add && pane.binding.is_some() && (self.new_roles || self.rows.is_empty())
    }

    pub fn set_new_role(&mut self, pane: &Pane, role: &str, can_add: bool, known: bool) -> bool {
        let Some(binding) = pane
            .binding
            .as_ref()
            .filter(|_| self.can_name_role(pane, can_add))
        else {
            return false;
        };
        if role.trim().is_empty()
            || role.contains('@')
            || known
            || self
                .rows
                .iter()
                .any(|(target, chosen)| target != binding && chosen == role)
        {
            return false;
        }
        self.rows.retain(|(target, _)| target != binding);
        self.rows.push((binding.clone(), role.into()));
        self.new_roles = true;
        true
    }

    pub fn cycle(&mut self, pane: &Pane, forward: bool, roles: &[String]) {
        let Some((_, current)) = self
            .rows
            .iter_mut()
            .find(|(binding, _)| Some(binding) == pane.binding.as_ref())
        else {
            return;
        };
        let Some(index) = roles.iter().position(|role| role == current) else {
            return;
        };
        let next = if forward {
            (index + 1) % roles.len()
        } else {
            (index + roles.len() - 1) % roles.len()
        };
        let old = std::mem::replace(current, roles[next].clone());
        if let Some((_, role)) = self
            .rows
            .iter_mut()
            .find(|(binding, role)| Some(binding) != pane.binding.as_ref() && role == &roles[next])
        {
            *role = old;
        }
    }
}

fn visible(panes: &[Pane], place: Place) -> impl Iterator<Item = (usize, &Pane)> {
    panes
        .iter()
        .enumerate()
        .filter(move |(_, pane)| pane.place == place)
}

pub fn focus_place(panes: &[Pane], place: Place) -> usize {
    visible(panes, place)
        .find(|(_, pane)| pane.source)
        .or_else(|| visible(panes, place).next())
        .map_or(panes.len(), |(index, _)| index)
}

pub fn restore_focus(
    panes: &[Pane],
    place: Place,
    previous: Option<(String, String, Place)>,
) -> usize {
    previous
        .and_then(|(node, id, previous_place)| {
            visible(panes, place)
                .find(|(_, pane)| {
                    pane.id == id
                        && (pane.node == node
                            || (previous_place != Place::Remote
                                && pane.place != Place::Remote
                                && (node.is_empty() || pane.node.is_empty())))
                })
                .map(|(index, _)| index)
        })
        .unwrap_or_else(|| focus_place(panes, place))
}

pub fn move_focus(panes: &[Pane], place: Place, focus: usize, forward: bool) -> usize {
    let next = if forward {
        visible(panes, place).find(|(index, _)| *index > focus)
    } else {
        visible(panes, place)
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
                window_id: None,
                repo_unverified: false,
            }],
            ..Default::default()
        };
        let fallback = ["observed", "missing"]
            .into_iter()
            .map(|id| UnobservedSeat {
                node: "node",
                id,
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
