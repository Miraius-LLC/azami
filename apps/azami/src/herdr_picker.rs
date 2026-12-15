//! Terminal application launched by the Herdr plugin manifest.

mod create;
mod recovery;
mod terminal;
#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    env, fs,
    io::{self, IsTerminal as _},
    path::PathBuf,
};

use azami_cli::{Failure, Language, LocalConfig, operator_client, product_catalog};
use azami_client::{
    ActiveTeam, Client, ListActiveTeamsRequest, ObservationFreshness, ReadPickerViewResponse,
    ReadRunStatusRequest, ReadRunStatusResponse, SeatingIssueReason,
};
use azami_config::{CLIENT_TOKEN_ENV, CredentialStore, Invocation, PublicValue, resolve};
use azami_formation::FormationDefinition;
use azami_i18n::Catalog;
use create::{Enrolled, Outcome};
use crossterm::event::KeyCode;
#[cfg(test)]
use recovery::Operator;
use recovery::{Intent, Pending, Slot};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    node: String,
    pane: String,
    session: String,
    revision: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    role: String,
    member: String,
    binding: Binding,
}

impl Intent {
    fn complete(&self) -> bool {
        let roles: HashSet<_> = self
            .formation
            .roles
            .iter()
            .map(|role| role.id.0.as_str())
            .collect();
        let mut used_roles = HashSet::new();
        let mut members = HashSet::new();
        let mut panes = HashSet::new();
        !self.name.trim().is_empty()
            && self
                .seats
                .iter()
                .any(|seat| seat.role == self.formation.coordinator.0)
            && self.seats.iter().all(|seat| {
                roles.contains(seat.role.as_str())
                    && used_roles.insert(&seat.role)
                    && !seat.member.is_empty()
                    && !azami_formation::is_reserved_member_id(&seat.member)
                    && members.insert(&seat.member)
                    && !seat.binding.node.is_empty()
                    && !seat.binding.pane.is_empty()
                    && !seat.binding.session.is_empty()
                    && !seat.binding.revision.is_empty()
                    && panes.insert((&seat.binding.node, &seat.binding.pane))
            })
    }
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
            let binding = match (pane.session.as_option(), entry.binding_revision) {
                (Some(session), Some(revision))
                    if entry.freshness == ObservationFreshness::Current
                        && !session.session_id.is_empty()
                        && !revision.is_empty() =>
                {
                    Some(Binding {
                        node: entry.node_id.clone(),
                        pane: pane.pane_id.clone(),
                        session: session.session_id.clone(),
                        revision,
                    })
                }
                _ => None,
            };
            let state = if binding.is_some() {
                PaneState::Ready
            } else if entry.freshness == ObservationFreshness::Stale {
                PaneState::Stale
            } else if entry.freshness == ObservationFreshness::Current
                && entry
                    .seating_issue
                    .as_option()
                    .is_some_and(|issue| issue.reason == SeatingIssueReason::IdentityPending)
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

fn operator_read_client() -> Result<Client, Failure> {
    let (local, environment) = super::capture_config_environment(|xdg, home| {
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(|_| Failure::InvalidArguments)
    })?;
    let settings = resolve(local.inputs(), &environment, &Invocation::default())
        .map_err(|_| Failure::InvalidArguments)?;
    operator_client(
        &settings,
        &CredentialStore::from_environment(),
        None,
        env::var_os(CLIENT_TOKEN_ENV),
        false,
    )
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

enum Recovery {
    Empty,
    Pending(Box<Pending>),
    Unreadable,
}

struct Popup {
    tab: Tab,
    draft: Draft,
    edit: Option<Editing>,
    review: Option<Intent>,
    review_top: usize,
    panes: Vec<Pane>,
    teams: Teams,
    settings: Result<Settings, Failure>,
    client: Option<Client>,
    message: Option<&'static str>,
    recovery: Recovery,
    #[cfg(test)]
    slot: Option<Slot>,
    source_pane: Option<String>,
    enrolled: Option<Enrolled>,
    outcome: Option<Outcome>,
    workspace: Option<String>,
    directory: Option<PathBuf>,
}

impl Popup {
    fn start(
        slot: Option<Slot>,
        settings: Result<Settings, Failure>,
        client: Option<Client>,
    ) -> Self {
        let recovery = match slot.as_ref().map(Slot::load) {
            Some(Ok(Some(pending))) => Recovery::Pending(Box::new(pending)),
            Some(Ok(None)) | None => Recovery::Empty,
            _ => Recovery::Unreadable,
        };
        Self {
            tab: Tab::Picker,
            draft: Draft::default(),
            edit: None,
            review: None,
            review_top: 0,
            panes: Vec::new(),
            teams: Teams::new(),
            settings,
            client,
            message: None,
            recovery,
            #[cfg(test)]
            slot,
            source_pane: None,
            enrolled: None,
            outcome: None,
            workspace: None,
            directory: None,
        }
    }

    async fn read_panes(&mut self) {
        let Some(pane) = self.source_pane.clone() else {
            self.message = Some("herdr-picker-create-window");
            return;
        };
        let Ok(enrolled) = Enrolled::connect(pane).await else {
            self.message = Some("herdr-picker-create-connect");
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
                } else if self.enrolled.as_ref().is_some_and(|enrolled| {
                    !self
                        .panes
                        .iter()
                        .filter_map(|pane| pane.binding.as_ref())
                        .any(|binding| enrolled.is_source(binding))
                }) {
                    self.message = Some("herdr-picker-create-window");
                }
            }
            Err(error) => {
                self.clear_panes();
                self.message = Some(create::refusal(error));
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
        let Some(client) = &self.client else {
            self.message = Some("herdr-picker-connect");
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
        if let (Some(client), Some(row)) = (&self.client, self.teams.rows.get(self.teams.focus)) {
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
                self.review_top = 0;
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

    #[cfg(test)]
    fn stage_create(&mut self, prepare: impl FnOnce(&Intent) -> Option<(Operator, String)>) {
        let Recovery::Empty = self.recovery else {
            return;
        };
        let (Some(intent), Some(slot)) = (self.review.as_ref(), self.slot.as_ref()) else {
            return;
        };
        if let Err(error) = recovery::screened_record(intent) {
            self.note_recovery_error(&error);
            return;
        }
        let Some((operator, command_id)) = prepare(intent) else {
            return;
        };
        let pending = Pending::new(operator, command_id, intent.clone());
        match slot.save(&pending) {
            Ok(()) => {
                self.recovery = Recovery::Pending(Box::new(pending));
                self.review = None;
            }
            Err(error) => self.note_recovery_error(&error),
        }
    }

    #[cfg(test)]
    fn note_recovery_error(&mut self, error: &recovery::Error) {
        if matches!(error, recovery::Error::ContainsSecret) {
            self.review = None;
            self.message = Some("herdr-picker-secret");
        } else {
            self.message = Some("herdr-picker-save-error");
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
            Tab::Picker if !matches!(self.recovery, Recovery::Empty) => {}
            Tab::Picker if self.outcome.is_some() => match (&self.outcome, &self.enrolled, key) {
                (Some(Outcome::Unknown(pending)), Some(enrolled), KeyCode::Enter) => {
                    if let Some(result) = enrolled.lookup(pending).await {
                        self.outcome = Some(Outcome::Created(result));
                    }
                }
                _ => {}
            },
            Tab::Picker if self.review.is_some() => match key {
                KeyCode::Char('c' | 'C') => self.confirm_create().await,
                KeyCode::Up => self.review_top = self.review_top.saturating_sub(1),
                KeyCode::Down => {
                    let count = self.review.as_ref().map_or(0, |intent| intent.seats.len());
                    self.review_top = (self.review_top + 1).min(count.saturating_sub(1));
                }
                _ => {}
            },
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

fn state_directory() -> Option<Slot> {
    let state = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/state"))
        })?;
    Some(Slot(state.join("azami/herdr-picker")))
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
    let mut popup = Popup::start(
        state_directory(),
        public_settings(),
        operator_read_client().ok(),
    );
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
    if matches!(popup.recovery, Recovery::Empty) {
        popup.read_panes().await;
    }
    terminal::run(&mut popup, &catalog, language)
        .await
        .map_err(Failure::OutputFailed)
}

fn label(catalog: &Catalog, key: &str) -> String {
    catalog.render(key, &[]).unwrap_or_else(|_| key.to_owned())
}
