//! Terminal application launched by the Herdr plugin manifest.

mod create;
mod seats;
mod terminal;
#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    env, fs,
    future::Future,
    io::{self, IsTerminal as _, Read as _},
    path::{Path, PathBuf},
    pin::Pin,
};

use azami_cli::{Failure, Language, LocalConfig, product_catalog};
use azami_client::{
    ActiveTeam, Client, ListActiveTeamsRequest, ListActiveTeamsResponse, ObservationFreshness,
    ReadPickerViewResponse, ReadRunStatusRequest, ReadRunStatusResponse, SeatingIssueReason,
};
use azami_config::{Invocation, PublicValue, resolve};
use azami_formation::FormationDefinition;
use azami_i18n::Catalog;
use azami_plugin_herdr::picker::{
    Activity, PickerAgent, PickerOrigin, PickerSnapshotError, PickerWindow, SelectedSeat,
};
use create::{Enrolled, Outcome};
use crossterm::event::KeyCode;
use serde::Serialize;
use tokio::time::{Instant, timeout_at};

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
struct Binding {
    node: String,
    pane: String,
    session: String,
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    window_id: Option<String>,
}

impl Binding {
    fn selected(&self) -> SelectedSeat<'_> {
        SelectedSeat {
            pane: &self.pane,
            session: &self.session,
            window: self.window_id.as_deref(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct Placement {
    role: String,
    member: String,
    binding: Binding,
}

#[derive(Debug)]
struct Intent {
    formation: FormationDefinition,
    name: String,
    seats: Vec<Placement>,
    communication: String,
}

#[derive(Debug, PartialEq, Eq)]
enum DraftError {
    Inputs,
    Name,
    Conflict,
    Coordinator,
}

#[derive(Clone, Copy)]
enum PaneState {
    Ready,
    Pending,
    Stale,
    Unavailable,
    SessionChanged,
    RepoUnverified,
}

struct Pane {
    node: String,
    id: String,
    label: String,
    state: PaneState,
    binding: Option<Binding>,
    activity: Activity,
    agent: Option<PickerAgent>,
    group: Option<(String, String)>,
    place: Place,
    source: bool,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Place {
    #[default]
    Nearby,
    Elsewhere,
    Remote,
}

impl Place {
    fn next(self) -> Self {
        match self {
            Self::Nearby => Self::Elsewhere,
            Self::Elsewhere => Self::Remote,
            Self::Remote => Self::Nearby,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Nearby => "herdr-picker-place-nearby",
            Self::Elsewhere => "herdr-picker-place-elsewhere",
            Self::Remote => "herdr-picker-place-remote",
        }
    }
}

#[derive(Default)]
struct Draft {
    path: String,
    source: String,
    name: String,
    formation: Option<FormationDefinition>,
    placements: Vec<(Binding, usize)>,
    focus: usize,
}

impl Draft {
    fn load(&mut self) -> bool {
        let Ok(source) = fs::read_to_string(&self.path) else {
            return false;
        };
        let Ok(formation) = FormationDefinition::from_toml(&source) else {
            return false;
        };
        if self.formation.as_ref() != Some(&formation) {
            self.placements.clear();
        }
        self.formation = Some(formation);
        self.source = source;
        true
    }

    fn choice(&self, binding: &Binding) -> Option<usize> {
        self.placements
            .iter()
            .find(|(target, _)| target == binding)
            .map(|(_, role)| *role)
    }

    fn cycle(&mut self, panes: &[Pane], forward: bool) {
        let Some(binding) = panes.get(self.focus).and_then(|pane| pane.binding.as_ref()) else {
            return;
        };
        let count = self
            .formation
            .as_ref()
            .map_or(0, |formation| formation.roles.len());
        let current = self.choice(binding).map_or(0, |role| role + 1);
        let next = if forward {
            (current + 1) % (count + 1)
        } else if current == 0 {
            count
        } else {
            current - 1
        };
        self.placements.retain(|(target, _)| target != binding);
        if let Some(role) = next.checked_sub(1) {
            self.placements.push((binding.clone(), role));
        }
    }

    fn reconcile(&mut self, panes: &[Pane]) -> bool {
        let available: HashSet<_> = panes
            .iter()
            .filter_map(|pane| pane.binding.as_ref())
            .collect();
        let before = self.placements.len();
        self.placements
            .retain(|(target, _)| available.contains(target));
        self.focus = self.focus.min(panes.len().saturating_sub(1));
        before != self.placements.len()
    }

    fn review(&self) -> Result<Intent, DraftError> {
        let formation = self.formation.as_ref().ok_or(DraftError::Inputs)?;
        let name = &self.name;
        if name.is_empty() {
            return Err(DraftError::Inputs);
        }
        azami_formation::TeamName::parse(name).map_err(|_| DraftError::Name)?;
        let mut roles = HashSet::new();
        let mut panes = HashSet::new();
        let mut seats = Vec::new();
        for (binding, index) in &self.placements {
            if !roles.insert(*index) || !panes.insert((&binding.node, &binding.pane)) {
                return Err(DraftError::Conflict);
            }
            seats.push(Placement {
                role: formation.roles[*index].id.0.clone(),
                member: format!("member-{}", index + 1),
                binding: binding.clone(),
            });
        }
        if seats
            .iter()
            .all(|seat| seat.role != formation.coordinator.0)
        {
            return Err(DraftError::Coordinator);
        }
        seats.sort_by_key(|seat| {
            formation
                .roles
                .iter()
                .position(|role| role.id.0 == seat.role)
        });
        Ok(Intent {
            formation: formation.clone(),
            name: name.clone(),
            seats,
            communication: String::new(),
        })
    }
}

fn observations(view: ReadPickerViewResponse) -> Vec<Pane> {
    view.panes
        .into_iter()
        .filter_map(|entry| {
            let pane = entry.pane.as_option()?;
            let usable_revision = entry.binding_revision.filter(|revision| {
                entry.freshness == ObservationFreshness::Current && !revision.is_empty()
            });
            let binding = match (pane.session.as_option(), usable_revision) {
                (Some(session), Some(revision)) if !session.session_id.is_empty() => {
                    Some(Binding {
                        node: entry.node_id.clone(),
                        pane: pane.pane_id.clone(),
                        session: session.session_id.clone(),
                        revision,
                        window_id: None,
                    })
                }
                (None, Some(revision)) => {
                    pane.window_id
                        .as_ref()
                        .filter(|id| !id.is_empty())
                        .map(|id| Binding {
                            node: entry.node_id.clone(),
                            pane: pane.pane_id.clone(),
                            session: String::new(),
                            revision,
                            window_id: Some(id.clone()),
                        })
                }
                _ => None,
            };
            let state = if binding
                .as_ref()
                .is_some_and(|binding| !binding.session.is_empty())
            {
                PaneState::Ready
            } else if entry.freshness == ObservationFreshness::Stale {
                PaneState::Stale
            } else if entry.freshness == ObservationFreshness::Current
                && (binding.is_some()
                    || entry
                        .seating_issue
                        .as_option()
                        .is_some_and(|issue| issue.reason == SeatingIssueReason::IdentityPending))
            {
                PaneState::Pending
            } else {
                PaneState::Unavailable
            };
            Some(Pane {
                node: entry.node_id,
                id: pane.pane_id.clone(),
                label: pane.label.clone().unwrap_or_default(),
                state,
                binding,
                activity: if entry.freshness == ObservationFreshness::Current {
                    Activity::observed(
                        pane.session
                            .as_option()
                            .and_then(|session| session.activity.as_deref()),
                    )
                } else {
                    Activity::Unknown
                },
                agent: pane.session.as_option().and_then(|session| {
                    match session.agent_runtime_id.as_deref() {
                        Some("claude-code") => Some(PickerAgent::Claude),
                        Some("codex") => Some(PickerAgent::Codex),
                        _ => None,
                    }
                }),
                group: None,
                place: Place::Nearby,
                source: false,
            })
        })
        .collect()
}

fn place_windows(
    windows: Vec<PickerWindow>,
    mut observed: Vec<Pane>,
    local_node: Option<&str>,
    source: Option<&str>,
) -> Vec<Pane> {
    let mut result = Vec::new();
    for window in windows {
        let index = observed
            .iter()
            .position(|pane| Some(pane.node.as_str()) == local_node && pane.id == window.id);
        let is_source = Some(window.id.as_str()) == source;
        let mut pane = if let Some(index) = index {
            observed.swap_remove(index)
        } else {
            Pane {
                node: local_node.unwrap_or_default().to_owned(),
                id: window.id,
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
            !binding
                .selected()
                .matches(window.session.as_ref(), window.window_id.as_deref())
        }) {
            pane.binding = None;
            pane.state = PaneState::SessionChanged;
        }
        if window.repo_unverified && !is_source && !matches!(pane.state, PaneState::SessionChanged)
        {
            pane.binding = None;
            pane.state = PaneState::RepoUnverified;
        }
        pane.source = is_source;
        pane.activity = window.activity;
        pane.agent = window.agent;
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
struct Settings {
    endpoint: Option<String>,
    endpoint_source: Option<String>,
    language_source: Option<String>,
}

fn public_settings() -> Result<Settings, Failure> {
    let (local, environment) = super::capture_config_environment(|xdg, home| {
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(|_| Failure::InvalidArguments)
    })?;
    let settings = resolve(local.inputs(), &environment, &Invocation::default())
        .map_err(|_| Failure::InvalidArguments)?;
    let public = settings.explain();
    let source = |key| {
        public.settings.get(key).map(|setting| {
            let source = &setting.source;
            source
                .path
                .as_deref()
                .or(source.identifier.as_deref())
                .unwrap_or(source.kind.as_str())
                .to_owned()
        })
    };
    let endpoint = public
        .settings
        .get("server_url")
        .and_then(|setting| match &setting.value {
            PublicValue::Text(value) => Some(value.to_string()),
            _ => None,
        });
    Ok(Settings {
        endpoint,
        endpoint_source: source("server_url"),
        language_source: source("lang"),
    })
}

fn open_shortcuts() -> Option<Vec<String>> {
    let path = env::var_os("HERDR_CONFIG_PATH")
        .map(PathBuf::from)
        .or_else(|| {
            let directory = env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
            Some(directory.join("herdr/config.toml"))
        })?;
    read_open_shortcuts(&path)
}

const HERDR_CONFIG_LIMIT: u64 = 256 * 1024;

fn read_open_shortcuts(path: &Path) -> Option<Vec<String>> {
    use rustix::fs::{Mode, OFlags, open};

    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() && metadata.len() <= HERDR_CONFIG_LIMIT => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Vec::new()),
        _ => return None,
    }
    // The path may change after metadata inspection. Never wait for a FIFO writer.
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let file = fs::File::from(open(path, flags, Mode::empty()).ok()?);
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut config = String::new();
    file.take(HERDR_CONFIG_LIMIT + 1)
        .read_to_string(&mut config)
        .ok()?;
    if config.len() as u64 > HERDR_CONFIG_LIMIT {
        return None;
    }
    configured_open_shortcuts(config.trim_prefix('\u{feff}'))
}

fn operator_setup_message(error: Failure, settings_readable: bool) -> &'static str {
    match error {
        Failure::MissingFormationServerOrigin => "herdr-picker-endpoint-help",
        Failure::MissingOperatorCredential => "herdr-picker-operator-missing",
        Failure::InvalidConfiguration { .. } if settings_readable => {
            "herdr-picker-operator-unreadable"
        }
        Failure::OperatorConnection(_) => "herdr-picker-operator-endpoint",
        _ => "herdr-picker-settings-error",
    }
}

fn configured_open_shortcuts(config: &str) -> Option<Vec<String>> {
    let config: toml::Table = toml::from_str(config).ok()?;
    let commands = config
        .get("keys")
        .and_then(|keys| keys.get("command"))
        .and_then(toml::Value::as_array);
    let mut shortcuts = Vec::new();
    for command in commands.into_iter().flatten() {
        if command.get("type").and_then(toml::Value::as_str) == Some("plugin_action")
            && command.get("command").and_then(toml::Value::as_str) == Some("azami.open")
            && let Some(keys) = command.get("key")
        {
            let keys = keys
                .as_array()
                .map_or(std::slice::from_ref(keys), Vec::as_slice);
            for key in keys.iter().filter_map(toml::Value::as_str) {
                if !key.trim().is_empty() && !shortcuts.iter().any(|shortcut| shortcut == key) {
                    shortcuts.push(key.to_owned());
                }
            }
        }
    }
    Some(shortcuts)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Picker,
    Teams,
    Settings,
}

impl Tab {
    const ALL: [Self; 3] = [Self::Picker, Self::Teams, Self::Settings];

    fn key(self) -> &'static str {
        match self {
            Self::Picker => "herdr-picker-tab-picker",
            Self::Teams => "herdr-picker-tab-teams",
            Self::Settings => "herdr-picker-tab-settings",
        }
    }

    fn switch(self, back: bool) -> Self {
        let index = self as usize;
        Self::ALL[(index + if back { 2 } else { 1 }) % 3]
    }
}

#[derive(Clone, Copy)]
enum Edit {
    File,
    Name,
    NewRole,
}

struct Editing {
    field: Edit,
    value: String,
}

struct Teams {
    rows: Vec<ActiveTeam>,
    focus: usize,
    next: String,
    detail: Option<ReadRunStatusResponse>,
    loaded: bool,
}

type TeamPage = (
    bool,
    Result<ListActiveTeamsResponse, azami_client::ClientError>,
);

impl Teams {
    fn new() -> Self {
        Self {
            rows: Vec::new(),
            focus: 0,
            next: String::new(),
            detail: None,
            loaded: false,
        }
    }
}

struct Popup {
    language: Language,
    tab: Tab,
    draft: Draft,
    edit: Option<Editing>,
    review: Option<Intent>,
    panes: Vec<Pane>,
    teams: Teams,
    settings: Result<Settings, Failure>,
    client: Result<Client, &'static str>,
    message: Option<&'static str>,
    pane_message: Option<&'static str>,
    pane_load: Option<Pin<Box<dyn Future<Output = PaneRead>>>>,
    pane_refresh_interrupted: bool,
    team_load: Option<Pin<Box<dyn Future<Output = TeamPage>>>>,
    origin: PickerOrigin,
    place: Place,
    seats: Vec<azami_client::DiscoveredMemberSeat>,
    team: Option<seats::Team>,
    addition: Option<seats::Addition>,
    addition_result: Option<(seats::Addition, Option<String>)>,
    closure: Option<Closure>,
    review_scroll: usize,
    team_index: usize,
    enrolled: Option<Enrolled>,
    outcome: Option<Outcome>,
    open_shortcuts: Option<Vec<String>>,
    directory: Option<PathBuf>,
}

enum Closure {
    Review(Box<seats::ClosureReview>),
    Unavailable,
    Finished(Option<bool>, Vec<String>),
    Refused(&'static str, Vec<String>),
    Unknown(String),
}

impl Popup {
    fn start(settings: Result<Settings, Failure>, client: Result<Client, &'static str>) -> Self {
        Self {
            language: Language::English,
            tab: Tab::Picker,
            draft: Draft::default(),
            edit: None,
            review: None,
            panes: Vec::new(),
            teams: Teams::new(),
            settings,
            client,
            message: None,
            pane_message: None,
            pane_load: None,
            pane_refresh_interrupted: false,
            team_load: None,
            origin: PickerOrigin::default(),
            place: Place::Nearby,
            seats: Vec::new(),
            team: None,
            addition: None,
            addition_result: None,
            closure: None,
            review_scroll: 0,
            team_index: 0,
            enrolled: None,
            outcome: None,
            open_shortcuts: Some(Vec::new()),
            directory: None,
        }
    }

    fn visible(&self) -> impl Iterator<Item = (usize, &Pane)> {
        self.panes
            .iter()
            .enumerate()
            .filter(|(_, pane)| pane.place == self.place)
    }

    fn focus_place(&mut self) {
        let focus = self
            .visible()
            .find(|(_, pane)| pane.source)
            .or_else(|| self.visible().next())
            .map_or(self.panes.len(), |(index, _)| index);
        self.draft.focus = focus;
    }

    fn read_panes(&mut self) {
        self.pane_refresh_interrupted = false;
        self.pane_message = Some("herdr-picker-loading");
        self.pane_load = Some(Box::pin(PaneRead::load(
            self.origin.clone(),
            self.team_index,
        )));
    }

    fn loading(&self) -> bool {
        self.pane_load.is_some()
    }

    fn finish_panes(&mut self, read: PaneRead) {
        self.pane_load = None;
        self.pane_message = read.message;
        self.seats = read.seats;
        self.team_index = self.team_index.min(self.seats.len().saturating_sub(1));
        self.team = read.team;
        self.enrolled = read.enrolled;
        let node = self.enrolled.as_ref().map(Enrolled::node);
        let previous = self
            .panes
            .get(self.draft.focus)
            .map(|pane| (pane.node.clone(), pane.id.clone()));
        self.panes = place_windows(
            read.windows,
            read.server_panes,
            node,
            self.origin.pane.as_deref(),
        );
        if let Some(team) = &self.team
            && let Some(overview) = team.status.member_overview.as_option()
        {
            for member in &overview.members {
                let Some(seat) = member.seat.as_option() else {
                    continue;
                };
                if self
                    .panes
                    .iter()
                    .any(|pane| pane.node == seat.node_id && pane.id == seat.pane_id)
                {
                    continue;
                }
                self.panes.push(Pane {
                    node: seat.node_id.clone(),
                    id: seat.pane_id.clone(),
                    label: azami_message::formation::member_label(&member.member_id),
                    state: PaneState::Unavailable,
                    binding: None,
                    activity: Activity::observed(
                        member
                            .observation
                            .as_option()
                            .filter(|observation| {
                                observation.available && observation.continuity != "stale"
                            })
                            .and_then(|observation| observation.activity.as_deref()),
                    ),
                    agent: None,
                    group: None,
                    place: if node == Some(seat.node_id.as_str()) {
                        Place::Elsewhere
                    } else {
                        Place::Remote
                    },
                    source: false,
                });
            }
        }
        if self.draft.reconcile(&self.panes) {
            self.review = None;
            if self.pane_message.is_none() {
                self.message = Some("herdr-picker-changed");
            }
        }
        let focus = previous.and_then(|(node, id)| {
            self.visible()
                .find(|(_, pane)| pane.id == id && pane.node == node)
                .map(|(index, _)| index)
        });
        if let Some(index) = focus {
            self.draft.focus = index;
        } else {
            self.focus_place();
        }
    }

    async fn confirm_addition(&mut self) {
        if let (Some(team), Some(enrolled), Some(addition)) =
            (&self.team, &self.enrolled, &self.addition)
            && let Err(message) = recheck_local_seats(
                self.origin.pane.as_deref(),
                enrolled.node(),
                team.selected_bindings(),
                "herdr-picker-add-changed",
            )
            .await
        {
            if !addition.attempted {
                self.addition = None;
            }
            self.message = Some(message);
            return;
        }
        let (Some(team), Some(enrolled), Some(addition)) =
            (&self.team, &self.enrolled, &mut self.addition)
        else {
            return;
        };
        addition.attempted = true;
        match team.confirm(enrolled, addition).await {
            Ok(notice) => {
                if let Some(addition) = self.addition.take() {
                    self.addition_result = Some((addition, notice));
                }
            }
            Err(Failure::MemberConnection(
                azami_client::ClientError::OutcomeUnknown
                | azami_client::ClientError::DeadlineExceeded
                | azami_client::ClientError::Unavailable
                | azami_client::ClientError::ServerErrorUnknown,
            )) => self.message = Some("herdr-picker-add-unknown"),
            Err(Failure::MemberConnection(error)) => self.message = Some(create::refusal(error)),
            Err(_) => self.message = Some("herdr-picker-source-unavailable"),
        }
    }

    async fn review_closure(&mut self) {
        if let (Some(team), Some(enrolled)) = (&self.team, &self.enrolled)
            && team.is_coordinator()
        {
            self.review_scroll = 0;
            self.closure = Some(
                team.review_closure(enrolled)
                    .await
                    .map_or(Closure::Unavailable, |review| {
                        Closure::Review(Box::new(review))
                    }),
            );
        }
    }

    async fn confirm_closure(&mut self) {
        let (Some(team), Some(Closure::Review(review))) = (&self.team, &self.closure) else {
            return;
        };
        if !review.can_close() {
            return;
        }
        self.review_scroll = 0;
        self.closure = Some(match team.close(review, self.language).await {
            Ok(reply) => Closure::Finished(
                reply.closure_notices_reported,
                reply.unconfirmed_notice_roles,
            ),
            Err(error) if error.report().code == "client_outcome_unknown" => {
                Closure::Unknown(format!(
                    "azami team close --team={} --command-id={}",
                    azami_cli::quote_shell_word(&review.status.run_id),
                    azami_cli::quote_shell_word(&review.command),
                ))
            }
            Err(error) => {
                let failure = error.report();
                let roles = failure
                    .unconfirmed_correction_roles
                    .unwrap_or_default()
                    .to_vec();
                if failure.code == "closure_seats_changed" {
                    if let Some(enrolled) = &self.enrolled
                        && let Some(mut fresh) = team.review_closure(enrolled).await
                    {
                        fresh.previous_correction = Some(roles);
                        Closure::Review(Box::new(fresh))
                    } else {
                        Closure::Refused("herdr-picker-close-seats-changed", roles)
                    }
                } else {
                    Closure::Refused(
                        match failure.code {
                            "run_has_open_assignments" => "herdr-picker-close-new-tasks",
                            "delivery_input_unresolved" => "herdr-picker-close-input",
                            _ => "herdr-picker-close-refused",
                        },
                        roles,
                    )
                }
            }
        });
    }

    fn read_teams(&mut self, more: bool) {
        let Ok(client) = self.client.clone() else {
            self.message = self.client.as_ref().err().copied();
            return;
        };
        let page_token = if more {
            if self.teams.next.is_empty() {
                return;
            }
            self.teams.next.clone()
        } else {
            String::new()
        };
        self.team_load = Some(Box::pin(async move {
            let result = client
                .list_active_teams(ListActiveTeamsRequest {
                    page_token,
                    ..Default::default()
                })
                .await;
            (more, result)
        }));
    }

    fn finish_teams(&mut self, (more, result): TeamPage) {
        self.team_load = None;
        let selected = self
            .teams
            .rows
            .get(self.teams.focus)
            .map(|row| row.team_id.clone());
        match result {
            Ok(page) => {
                if !more {
                    self.teams.rows.clear();
                    self.teams.detail = None;
                }
                let mut known: HashSet<_> = self
                    .teams
                    .rows
                    .iter()
                    .map(|row| row.team_id.clone())
                    .collect();
                self.teams.rows.extend(
                    page.teams
                        .into_iter()
                        .filter(|row| known.insert(row.team_id.clone())),
                );
                self.teams.next = page.next_page_token;
                self.teams.focus = selected
                    .and_then(|id| self.teams.rows.iter().position(|row| row.team_id == id))
                    .unwrap_or_default();
                self.teams.loaded = true;
            }
            Err(error) => {
                self.teams = Teams::new();
                if self.tab == Tab::Teams {
                    self.message = Some(read_error(&error));
                }
            }
        }
    }

    async fn read_team(&mut self) {
        self.teams.detail = None;
        if let (Ok(client), Some(row)) = (&self.client, self.teams.rows.get(self.teams.focus)) {
            match client
                .read_run_status(ReadRunStatusRequest {
                    run_id: row.team_id.clone(),
                    ..Default::default()
                })
                .await
            {
                Ok(detail) if detail.run_id == row.team_id => self.teams.detail = Some(detail),
                Ok(_) => self.message = Some("herdr-picker-read-error"),
                Err(error) => self.message = Some(read_error(&error)),
            }
        }
    }

    fn begin_review(&mut self) {
        match self.draft.review() {
            Ok(mut intent) => {
                if let Some(enrolled) = &self.enrolled
                    && !intent.seats.iter().any(|seat| {
                        seat.role == intent.formation.coordinator.0
                            && enrolled.is_source(&seat.binding)
                    })
                {
                    self.message = Some("herdr-picker-coordinator-local");
                    return;
                }
                intent.communication = if self.draft.source.is_empty() {
                    self.language.tag().into()
                } else {
                    match azami_cli::formation_communication_tag(
                        self.directory.as_deref(),
                        self.language,
                    ) {
                        Ok(tag) => tag,
                        Err(_) => {
                            self.message = Some("herdr-picker-settings-invalid");
                            return;
                        }
                    }
                };
                self.review = Some(intent);
            }
            Err(error) => {
                self.message = Some(match error {
                    DraftError::Inputs => "herdr-picker-required",
                    DraftError::Name => "herdr-picker-name-invalid",
                    DraftError::Conflict => "herdr-picker-conflict",
                    DraftError::Coordinator => "herdr-picker-coordinator-required",
                });
            }
        }
    }

    async fn confirm_create(&mut self) {
        let Some(enrolled) = &self.enrolled else {
            self.message = Some("herdr-picker-create-connect");
            return;
        };
        let Some(intent) = self.review.take() else {
            return;
        };
        if let Err(message) = recheck_local_seats(
            self.origin.pane.as_deref(),
            enrolled.node(),
            intent.seats.iter().map(|seat| &seat.binding),
            "herdr-picker-create-changed",
        )
        .await
        {
            self.message = Some(message);
            return;
        }
        match enrolled.confirm(intent, self.draft.source.clone()).await {
            Ok(outcome) => self.outcome = Some(outcome),
            Err(error) => self.message = Some(create::refusal(error)),
        }
    }

    async fn key(&mut self, key: KeyCode) -> bool {
        self.message = None;
        if let Some(edit) = &mut self.edit {
            match key {
                KeyCode::Esc => self.edit = None,
                KeyCode::Enter => {
                    let Some(edit) = self.edit.take() else {
                        return true;
                    };
                    match edit.field {
                        Edit::File => {
                            let path = self.directory.as_ref().map_or_else(
                                || PathBuf::from(&edit.value),
                                |directory| directory.join(&edit.value),
                            );
                            let old = std::mem::replace(
                                &mut self.draft.path,
                                path.to_string_lossy().into_owned(),
                            );
                            if !self.draft.load() {
                                self.draft.path = old;
                                self.message = Some("herdr-picker-file-error");
                            }
                        }
                        Edit::Name => self.draft.name = edit.value,
                        Edit::NewRole => {
                            if let (Some(team), Some(pane)) =
                                (&mut self.team, self.panes.get(self.draft.focus))
                                && !team.set_new_role(pane, &edit.value)
                            {
                                self.message = Some("herdr-picker-add-role-invalid");
                            }
                        }
                    }
                }
                KeyCode::Backspace => {
                    edit.value.pop();
                }
                KeyCode::Char(character) if !character.is_control() && edit.value.len() < 4096 => {
                    edit.value.push(character)
                }
                _ => {}
            }
            return true;
        }
        if matches!(
            key,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right
        ) {
            self.closure = None;
            if self.pane_load.take().is_some() {
                self.pane_refresh_interrupted = true;
            }
            self.tab = self
                .tab
                .switch(matches!(key, KeyCode::BackTab | KeyCode::Left));
            if self.tab == Tab::Picker && self.pane_refresh_interrupted {
                self.read_panes();
            }
            if self.tab == Tab::Teams && !self.teams.loaded && self.team_load.is_none() {
                self.read_teams(false);
            }
            return true;
        }
        if matches!(key, KeyCode::Esc | KeyCode::Char('q' | 'Q')) {
            if self.tab == Tab::Picker && self.closure.take().is_some() {
                return true;
            }
            if self.tab == Tab::Picker && self.addition.as_ref().is_some_and(|item| !item.attempted)
            {
                self.addition = None;
                return true;
            }
            if self.tab == Tab::Picker && self.review.take().is_some() {
                return true;
            }
            return false;
        }
        match self.tab {
            Tab::Picker if self.closure.is_some() => match key {
                KeyCode::Char('c' | 'C') => self.confirm_closure().await,
                KeyCode::Char('r' | 'R')
                    if !matches!(
                        self.closure,
                        Some(Closure::Finished(..) | Closure::Unknown(_))
                    ) =>
                {
                    self.review_closure().await
                }
                KeyCode::PageDown | KeyCode::Down => {
                    self.review_scroll = self.review_scroll.saturating_add(1)
                }
                KeyCode::PageUp | KeyCode::Up => {
                    self.review_scroll = self.review_scroll.saturating_sub(1)
                }
                _ => {}
            },
            Tab::Picker if self.outcome.is_some() => {
                if matches!(key, KeyCode::Enter | KeyCode::Char('r' | 'R'))
                    && let (Some(outcome), Some(enrolled)) = (self.outcome.take(), &self.enrolled)
                {
                    let lookup = match &outcome {
                        Outcome::Created { lookup, .. } | Outcome::Unknown(lookup) => lookup,
                    };
                    let found = enrolled.lookup(lookup).await;
                    self.outcome = Some(match (found, outcome) {
                        (
                            Some(result),
                            Outcome::Created { lookup, .. } | Outcome::Unknown(lookup),
                        ) => Outcome::Created { result, lookup },
                        (None, known) => known,
                    });
                }
            }
            Tab::Picker if self.addition_result.is_some() => {
                if matches!(key, KeyCode::Char('r' | 'R'))
                    && let (Some(team), Some(enrolled), Some((addition, status))) =
                        (&self.team, &self.enrolled, &mut self.addition_result)
                    && let Ok(notice) = team.confirm(enrolled, addition).await
                {
                    *status = notice;
                }
            }
            Tab::Picker if self.addition.is_some() => match key {
                KeyCode::Char('c' | 'C') => self.confirm_addition().await,
                KeyCode::PageDown | KeyCode::Down => {
                    self.review_scroll = self.review_scroll.saturating_add(1)
                }
                KeyCode::PageUp | KeyCode::Up => {
                    self.review_scroll = self.review_scroll.saturating_sub(1)
                }
                _ => {}
            },
            Tab::Picker if self.review.is_some() => match key {
                KeyCode::Char('c' | 'C') => self.confirm_create().await,
                KeyCode::PageDown | KeyCode::Down => {
                    self.review_scroll = self.review_scroll.saturating_add(1)
                }
                KeyCode::PageUp | KeyCode::Up => {
                    self.review_scroll = self.review_scroll.saturating_sub(1)
                }
                _ => {}
            },
            Tab::Picker => match key {
                KeyCode::Char('d' | 'D') if !self.loading() => self.review_closure().await,
                KeyCode::Char('f' | 'F') if self.seats.is_empty() => {
                    let value = if self.draft.path.is_empty() {
                        self.directory
                            .as_deref()
                            .and_then(|path| path.to_str())
                            .map(|path| format!("{path}/"))
                            .unwrap_or_default()
                    } else {
                        self.draft.path.clone()
                    };
                    self.edit = Some(Editing {
                        field: Edit::File,
                        value,
                    });
                }
                KeyCode::Char('n' | 'N') if self.seats.is_empty() => {
                    self.edit = Some(Editing {
                        field: Edit::Name,
                        value: self.draft.name.clone(),
                    })
                }
                KeyCode::Char('r' | 'R') => self.read_panes(),
                KeyCode::Char('l' | 'L') => {
                    self.place = self.place.next();
                    self.focus_place();
                }
                KeyCode::Up | KeyCode::Down => {
                    let focus = self.draft.focus;
                    let next = if key == KeyCode::Up {
                        self.visible()
                            .take_while(|(index, _)| *index < focus)
                            .last()
                    } else {
                        self.visible().find(|(index, _)| *index > focus)
                    };
                    if let Some((index, _)) = next {
                        self.draft.focus = index;
                    }
                }
                KeyCode::Char('t' | 'T') if self.seats.len() > 1 && !self.loading() => {
                    self.team_index = (self.team_index + 1) % self.seats.len();
                    self.read_panes();
                }
                KeyCode::Char(' ') if !self.loading() => {
                    if let (Some(team), Some(pane)) =
                        (&mut self.team, self.panes.get(self.draft.focus))
                        && team.toggle(pane)
                    {
                        self.edit = Some(Editing {
                            field: Edit::NewRole,
                            value: String::new(),
                        });
                    }
                }
                KeyCode::Char('n' | 'N') if !self.loading() => {
                    if let (Some(team), Some(pane)) = (&self.team, self.panes.get(self.draft.focus))
                        && team.can_name_role(pane)
                    {
                        self.edit = Some(Editing {
                            field: Edit::NewRole,
                            value: String::new(),
                        });
                    }
                }
                KeyCode::Char('e' | 'E') if !self.loading() => {
                    let forward = key == KeyCode::Char('e');
                    if self.seats.is_empty() {
                        self.draft.cycle(&self.panes, forward);
                    } else if let (Some(team), Some(pane)) =
                        (&mut self.team, self.panes.get(self.draft.focus))
                    {
                        team.cycle(pane, forward);
                    }
                }
                KeyCode::Enter if self.seats.is_empty() && !self.loading() => {
                    self.review_scroll = 0;
                    self.begin_review();
                }
                KeyCode::Enter if !self.loading() => {
                    self.review_scroll = 0;
                    self.addition = self
                        .team
                        .as_ref()
                        .and_then(|team| team.review(&self.panes, self.language));
                }
                _ => {}
            },
            Tab::Teams => match key {
                KeyCode::Up | KeyCode::Down => {
                    self.teams.focus = if key == KeyCode::Up {
                        self.teams.focus.saturating_sub(1)
                    } else {
                        (self.teams.focus + 1).min(self.teams.rows.len().saturating_sub(1))
                    };
                    self.teams.detail = None;
                }
                KeyCode::Enter => self.read_team().await,
                KeyCode::Char('r' | 'R') => self.read_teams(false),
                KeyCode::Char('m' | 'M') => self.read_teams(true),
                _ => {}
            },
            Tab::Settings => {}
        }
        true
    }
}

#[derive(Default)]
struct PaneRead {
    team: Option<seats::Team>,
    windows: Vec<PickerWindow>,
    server_panes: Vec<Pane>,
    enrolled: Option<Enrolled>,
    seats: Vec<azami_client::DiscoveredMemberSeat>,
    message: Option<&'static str>,
}

impl PaneRead {
    fn failed(key: &'static str) -> Self {
        Self {
            message: Some(key),
            ..Self::default()
        }
    }

    async fn load(origin: PickerOrigin, team_index: usize) -> Self {
        use crate::MemberConfiguration;
        use azami_plugin::TargetId;

        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        let Some(source) = origin.pane.clone() else {
            return Self::failed("herdr-picker-create-window");
        };
        let Ok(configuration) = MemberConfiguration::for_pane(TargetId(source.clone())) else {
            return Self::failed("herdr-picker-create-connect");
        };
        let Ok(settings) = configuration.resolve() else {
            return Self::failed("herdr-picker-create-connect");
        };
        let Ok(host) = picker_host(&settings) else {
            return Self::failed("herdr-picker-create-connect");
        };
        let snapshot = match origin.snapshot(&host, deadline).await {
            Ok(snapshot) => snapshot,
            Err(PickerSnapshotError::DifferentHost) => {
                return Self::failed("herdr-picker-herdr-mismatch");
            }
            Err(PickerSnapshotError::TimedOut) => return Self::failed(READ_TIMEOUT),
            Err(PickerSnapshotError::Unavailable) => {
                return Self::failed("herdr-picker-herdr-unavailable");
            }
        };
        let session = snapshot.source_session().cloned();
        let (windows, mut read) = tokio::join!(
            snapshot.windows(deadline),
            Self::load_server(session, source, host, &settings, team_index, deadline)
        );
        if read.message.is_none() && windows.iter().any(|window| window.repo_unverified) {
            read.message = Some("herdr-picker-repo-unverified-help");
        }
        read.windows = windows;
        read
    }

    async fn load_server(
        session: Option<azami_plugin::SessionId>,
        source: String,
        host: azami_plugin_herdr::HerdrWorkerHost,
        settings: &azami_config::ResolvedSettings<'_>,
        team_index: usize,
        deadline: Instant,
    ) -> Self {
        let Some(session) = session else {
            return Self::failed("herdr-picker-source-unavailable");
        };
        let enrolled = match timeout_at(
            deadline,
            Enrolled::connect(source, &session, host, settings),
        )
        .await
        {
            Ok(Ok(enrolled)) => enrolled,
            Ok(Err(error)) => return Self::failed(picker_connection_error(&error)),
            Err(_) => return Self::failed(READ_TIMEOUT),
        };

        let mut read = Self::default();
        {
            let panes = timeout_at(deadline, enrolled.panes());
            let seats = timeout_at(deadline, enrolled.seats());
            tokio::pin!(panes, seats);
            let (view, discovered) = tokio::select! {
                biased;
                view = &mut panes => (view, None),
                discovered = &mut seats => (panes.await, Some(discovered)),
            };
            match view {
                Ok(Ok(view)) => read.server_panes = observations(view),
                Ok(Err(azami_client::ClientError::DeadlineExceeded)) | Err(_) => {
                    read.message = Some(READ_TIMEOUT);
                }
                Ok(Err(error)) => read.message = Some(create::refusal(error)),
            }
            let vacant_source = read
                .server_panes
                .iter()
                .filter_map(|pane| pane.binding.as_ref())
                .any(|binding| enrolled.is_source(binding));
            if !vacant_source {
                let discovered = match discovered {
                    Some(discovered) => discovered,
                    None => seats.await,
                };
                match discovered {
                    Ok(Ok(seats)) if !seats.is_empty() => read.seats = seats,
                    Err(_)
                    | Ok(Err(
                        azami_worker::MemberCredentialExchangeError::ObservationTimedOut
                        | azami_worker::MemberCredentialExchangeError::Client(
                            azami_client::ClientError::DeadlineExceeded,
                        ),
                    )) => read.message = Some(READ_TIMEOUT),
                    _ => {
                        read.message
                            .get_or_insert("herdr-picker-source-unavailable");
                    }
                }
            }
        }

        if let Some(seat) = read
            .seats
            .get(team_index.min(read.seats.len().saturating_sub(1)))
        {
            match seats::Team::read(&enrolled, settings, seat, deadline).await {
                Ok((team, timed_out)) => {
                    read.team = team;
                    if timed_out {
                        read.message = Some(READ_TIMEOUT);
                    }
                }
                Err(key) => {
                    if read.message != Some(READ_TIMEOUT) {
                        read.message = Some(key);
                    }
                }
            }
        }
        read.enrolled = Some(enrolled);
        read
    }
}

fn picker_host(
    settings: &azami_config::ResolvedSettings<'_>,
) -> Result<azami_plugin_herdr::HerdrWorkerHost, &'static str> {
    use azami_plugin_herdr::HerdrWorkerProvider;
    use azami_worker::hook_receipts::{active_provider_socket, socket_path};

    let failed = "herdr-picker-create-connect";
    let active = socket_path()
        .and_then(|path| active_provider_socket(&path))
        .map_err(|_| failed)?;
    let socket = active.as_deref().or_else(|| {
        settings
            .worker_provider_socket
            .as_ref()
            .map(|socket| socket.value.as_path())
    });
    HerdrWorkerProvider::default()
        .host(socket)
        .map_err(|_| failed)
}

async fn recheck_local_seats<'a>(
    source: Option<&str>,
    node: &str,
    selected: impl Iterator<Item = &'a Binding>,
    changed: &'static str,
) -> Result<(), &'static str> {
    let source = source.ok_or("herdr-picker-create-window")?;
    let configuration = crate::MemberConfiguration::for_pane(azami_plugin::TargetId(source.into()))
        .map_err(|_| "herdr-picker-create-connect")?;
    let host = picker_host(
        &configuration
            .resolve()
            .map_err(|_| "herdr-picker-create-connect")?,
    )?;
    let seats = selected
        .filter(|binding| binding.node == node)
        .map(Binding::selected)
        .collect::<Vec<_>>();
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    match azami_plugin_herdr::picker::selected_sessions_match(&host, &seats, deadline).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(changed),
        Err(PickerSnapshotError::DifferentHost) => Err("herdr-picker-herdr-mismatch"),
        Err(PickerSnapshotError::Unavailable) => Err("herdr-picker-herdr-unavailable"),
        Err(PickerSnapshotError::TimedOut) => Err(READ_TIMEOUT),
    }
}

const READ_TIMEOUT: &str = "herdr-picker-read-timeout";

fn picker_connection_error(error: &Failure) -> &'static str {
    match error {
        Failure::MemberConnection(azami_client::ClientError::DeadlineExceeded)
        | Failure::MemberPreparationTimedOut { .. } => READ_TIMEOUT,
        _ => "herdr-picker-create-connect",
    }
}

fn read_error(error: &azami_client::ClientError) -> &'static str {
    use azami_client::ClientError;
    match error {
        ClientError::DeadlineExceeded => READ_TIMEOUT,
        ClientError::ProtocolIncompatible => "herdr-picker-incompatible",
        ClientError::AuthenticationFailed
        | ClientError::RemoteAuthenticationRejected
        | ClientError::MemberCredentialRejected => "herdr-picker-denied",
        ClientError::RunRejected(_) if error.exit_code() == 6 => "herdr-picker-denied",
        _ => "herdr-picker-read-error",
    }
}

pub(super) async fn run(language: Language, json: bool) -> Result<(), Failure> {
    if json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Failure::InvalidArguments);
    }
    let catalog = product_catalog(language).map_err(|_| Failure::InvalidArguments)?;
    let settings = public_settings();
    let client = super::configured_operator_client()
        .map_err(|error| operator_setup_message(error, settings.is_ok()));
    let mut popup = Popup::start(settings, client);
    popup.open_shortcuts = open_shortcuts();
    popup.language = language;
    popup.origin = PickerOrigin::capture();
    popup.directory = popup.origin.directory().map(Path::to_path_buf);
    if let Some(directory) = &popup.directory {
        popup.draft.path = directory
            .join("formation.toml")
            .to_string_lossy()
            .into_owned();
        if !popup.draft.load() {
            popup.draft.path.clear();
        }
    }
    popup.read_panes();
    terminal::run(&mut popup, &catalog, language)
        .await
        .map_err(Failure::OutputFailed)
}

fn label(catalog: &Catalog, key: &str) -> String {
    catalog.render(key, &[]).unwrap_or_else(|_| key.to_owned())
}
