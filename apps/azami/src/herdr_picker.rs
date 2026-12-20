//! Terminal application launched by the Herdr plugin manifest.

mod create;
mod terminal;
#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    env, fs,
    io::{self, IsTerminal as _, Read as _},
    path::{Path, PathBuf},
};

use azami_cli::{Failure, Language, LocalConfig, product_catalog};
use azami_client::{
    ActiveTeam, Client, ListActiveTeamsRequest, ObservationFreshness, ReadPickerViewResponse,
    ReadRunStatusRequest, ReadRunStatusResponse, SeatingIssueReason,
};
use azami_config::{Invocation, PublicValue, resolve};
use azami_formation::FormationDefinition;
use azami_i18n::Catalog;
use create::{Enrolled, Outcome};
use crossterm::event::KeyCode;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
struct Binding {
    node: String,
    pane: String,
    session: String,
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    window_id: Option<String>,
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
}

struct Pane {
    node: String,
    id: String,
    label: String,
    state: PaneState,
    binding: Option<Binding>,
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
            })
        })
        .collect()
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
    source_pane: Option<String>,
    enrolled: Option<Enrolled>,
    outcome: Option<Outcome>,
    workspace: Option<String>,
    open_shortcuts: Option<Vec<String>>,
    directory: Option<PathBuf>,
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
            source_pane: None,
            enrolled: None,
            outcome: None,
            workspace: None,
            open_shortcuts: Some(Vec::new()),
            directory: None,
        }
    }

    async fn read_panes(&mut self) {
        self.pane_message = None;
        let Some(pane) = self.source_pane.clone() else {
            self.pane_message = Some("herdr-picker-create-window");
            return;
        };
        let Ok(enrolled) = Enrolled::connect(pane).await else {
            self.pane_message = Some("herdr-picker-create-connect");
            self.enrolled = None;
            self.clear_panes();
            return;
        };
        let result = enrolled.panes().await;
        self.enrolled = Some(enrolled);
        match result {
            Ok(view) => {
                self.panes = observations(view);
                if self.draft.reconcile(&self.panes) {
                    self.review = None;
                    self.message = Some("herdr-picker-changed");
                }
                if self.enrolled.as_ref().is_some_and(|enrolled| {
                    !self
                        .panes
                        .iter()
                        .filter_map(|pane| pane.binding.as_ref())
                        .any(|binding| enrolled.is_source(binding))
                }) {
                    self.pane_message = Some("herdr-picker-source-occupied");
                }
            }
            Err(error) => {
                self.clear_panes();
                self.pane_message = Some(create::refusal(error));
            }
        }
    }

    fn clear_panes(&mut self) {
        for pane in &mut self.panes {
            pane.state = PaneState::Stale;
            pane.binding = None;
        }
        self.draft.reconcile(&self.panes);
        self.review = None;
    }

    async fn read_teams(&mut self, more: bool) {
        let Ok(client) = &self.client else {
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
        let selected = self
            .teams
            .rows
            .get(self.teams.focus)
            .map(|row| row.team_id.clone());
        match client
            .list_active_teams(ListActiveTeamsRequest {
                page_token,
                ..Default::default()
            })
            .await
        {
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
                self.message = Some(read_error(&error));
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
            Ok(intent) => {
                if let Some(enrolled) = &self.enrolled
                    && !intent.seats.iter().any(|seat| {
                        seat.role == intent.formation.coordinator.0
                            && enrolled.is_source(&seat.binding)
                    })
                {
                    self.message = Some("herdr-picker-coordinator-local");
                    return;
                }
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
        if matches!(key, KeyCode::Tab | KeyCode::BackTab) {
            self.tab = self.tab.switch(key == KeyCode::BackTab);
            if self.tab == Tab::Teams && !self.teams.loaded {
                self.read_teams(false).await;
            }
            return true;
        }
        if key == KeyCode::Esc {
            if self.tab == Tab::Picker && self.review.take().is_some() {
                return true;
            }
            return false;
        }
        match self.tab {
            Tab::Picker if self.outcome.is_some() => {
                if let (Some(Outcome::Unknown(pending)), Some(enrolled), KeyCode::Enter) =
                    (&self.outcome, &self.enrolled, key)
                    && let Some(result) = enrolled.lookup(pending).await
                {
                    self.outcome = Some(Outcome::Created { result });
                }
            }
            Tab::Picker if self.review.is_some() => {
                if matches!(key, KeyCode::Char('c' | 'C')) {
                    self.confirm_create().await;
                }
            }
            Tab::Picker => match key {
                KeyCode::Char('f' | 'F') => {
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
                KeyCode::Char('n' | 'N') => {
                    self.edit = Some(Editing {
                        field: Edit::Name,
                        value: self.draft.name.clone(),
                    })
                }
                KeyCode::Char('r' | 'R') => self.read_panes().await,
                KeyCode::Up => self.draft.focus = self.draft.focus.saturating_sub(1),
                KeyCode::Down => {
                    self.draft.focus =
                        (self.draft.focus + 1).min(self.panes.len().saturating_sub(1))
                }
                KeyCode::Left | KeyCode::Right => {
                    self.draft.cycle(&self.panes, key == KeyCode::Right)
                }
                KeyCode::Enter => self.begin_review(),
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
                KeyCode::Char('r' | 'R') => self.read_teams(false).await,
                KeyCode::Char('m' | 'M') => self.read_teams(true).await,
                _ => {}
            },
            Tab::Settings => {}
        }
        true
    }
}

fn read_error(error: &azami_client::ClientError) -> &'static str {
    use azami_client::ClientError;
    match error {
        ClientError::ProtocolIncompatible => "herdr-picker-incompatible",
        ClientError::AuthenticationFailed
        | ClientError::RemoteAuthenticationRejected
        | ClientError::MemberCredentialRejected => "herdr-picker-denied",
        ClientError::RunRejected(_) if error.exit_code() == 6 => "herdr-picker-denied",
        _ => "herdr-picker-read-error",
    }
}

#[derive(Default, Deserialize)]
struct Context {
    focused_pane_id: Option<String>,
    workspace_label: Option<String>,
    tab_label: Option<String>,
    workspace_cwd: Option<PathBuf>,
    focused_pane_cwd: Option<PathBuf>,
}

pub(super) async fn run(language: Language, json: bool) -> Result<(), Failure> {
    if json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Failure::InvalidArguments);
    }
    let catalog = product_catalog(language).map_err(|_| Failure::InvalidArguments)?;
    let context = env::var("HERDR_PLUGIN_CONTEXT_JSON")
        .ok()
        .and_then(|json| serde_json::from_str::<Context>(&json).ok())
        .unwrap_or_default();
    let settings = public_settings();
    let client = super::configured_operator_client()
        .map_err(|error| operator_setup_message(error, settings.is_ok()));
    let mut popup = Popup::start(settings, client);
    popup.open_shortcuts = open_shortcuts();
    popup.language = language;
    popup.source_pane = context
        .focused_pane_id
        .filter(|pane| !pane.trim().is_empty());
    popup.directory = context.focused_pane_cwd.or(context.workspace_cwd);
    if let Some(directory) = &popup.directory {
        popup.draft.path = directory
            .join("formation.toml")
            .to_string_lossy()
            .into_owned();
        if !popup.draft.load() {
            popup.draft.path.clear();
        }
    }
    popup.workspace = match (context.workspace_label, context.tab_label) {
        (Some(workspace), Some(tab)) => Some(format!("{workspace} / {tab}")),
        (workspace, tab) => workspace.or(tab),
    };
    popup.read_panes().await;
    terminal::run(&mut popup, &catalog, language)
        .await
        .map_err(Failure::OutputFailed)
}

fn label(catalog: &Catalog, key: &str) -> String {
    catalog.render(key, &[]).unwrap_or_else(|_| key.to_owned())
}
