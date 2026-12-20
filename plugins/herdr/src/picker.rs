//! Terminal application launched by the Herdr plugin manifest.

mod terminal;
#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    env, fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
};

use azami_plugin::picker::{
    Activity, Formation, Host, Outcome, Pane, PaneState, PickerError, Review, Settings, Target,
    Team, TeamDetail,
};
use crossterm::event::KeyCode;
use serde::Deserialize;

fn error_message(error: PickerError) -> &'static str {
    match error {
        PickerError::SourceUnavailable => "herdr-picker-create-connect",
        PickerError::ReadFailed => "herdr-picker-read-error",
        PickerError::MissingDraft => "herdr-picker-required",
        PickerError::InvalidTeamName => "herdr-picker-name-invalid",
        PickerError::DraftTargetChanged => "herdr-picker-changed",
        PickerError::ConflictingSeats => "herdr-picker-conflict",
        PickerError::CoordinatorUnassigned => "herdr-picker-coordinator-required",
        PickerError::CoordinatorNotSource => "herdr-picker-coordinator-local",
        PickerError::MissingServerOrigin => "herdr-picker-endpoint-help",
        PickerError::MissingOperatorCredential => "herdr-picker-operator-missing",
        PickerError::UnreadableOperatorCredential => "herdr-picker-operator-unreadable",
        PickerError::OperatorConnectionFailed => "herdr-picker-operator-endpoint",
        PickerError::InvalidSettings => "herdr-picker-settings-error",
        PickerError::ProtocolIncompatible => "herdr-picker-incompatible",
        PickerError::ReadDenied => "herdr-picker-denied",
        PickerError::TeamNameConflict => "herdr-picker-create-name-conflict",
        PickerError::SeatingChanged => "herdr-picker-create-changed",
        PickerError::CreateDenied => "herdr-picker-create-denied",
        PickerError::CreateConnectionFailed => "herdr-picker-create-connection",
        PickerError::LedgerContainsSecret => "herdr-picker-secret",
        PickerError::CreateRefused => "herdr-picker-create-refused",
        PickerError::PendingCreate => "herdr-picker-unknown-next",
    }
}

#[derive(Default)]
struct Draft {
    path: String,
    source: String,
    name: String,
    formation: Option<Formation>,
    placements: Vec<(Target, usize)>,
    focus: usize,
}

impl Draft {
    fn load(&mut self, host: &dyn Host) -> bool {
        let Ok(source) = fs::read_to_string(&self.path) else {
            return false;
        };
        let Some((formation, changed)) = host.formation(&source, &self.source) else {
            return false;
        };
        if changed {
            self.placements.clear();
        }
        self.formation = Some(formation);
        self.source = source;
        true
    }

    fn choice(&self, binding: &Target) -> Option<usize> {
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
    rows: Vec<Team>,
    focus: usize,
    next: String,
    detail: Option<TeamDetail>,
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

pub struct Popup {
    tab: Tab,
    draft: Draft,
    edit: Option<Editing>,
    review: Option<Review>,
    panes: Vec<Pane>,
    teams: Teams,
    settings: Option<Settings>,
    teams_error: Option<&'static str>,
    message: Option<&'static str>,
    pane_message: Option<&'static str>,
    source_pane: Option<String>,
    enrolled: bool,
    outcome: Option<Outcome>,
    workspace: Option<String>,
    open_shortcuts: Option<Vec<String>>,
    directory: Option<PathBuf>,
}

impl Popup {
    fn start(context: azami_plugin::picker::Context) -> Self {
        Self {
            tab: Tab::Picker,
            draft: Draft::default(),
            edit: None,
            review: None,
            panes: Vec::new(),
            teams: Teams::new(),
            settings: context.settings,
            teams_error: context.teams_error.map(error_message),
            message: None,
            pane_message: None,
            source_pane: None,
            enrolled: false,
            outcome: None,
            workspace: None,
            open_shortcuts: Some(Vec::new()),
            directory: None,
        }
    }

    async fn read_panes(&mut self, host: &mut dyn Host) {
        self.pane_message = None;
        let Some(pane) = self.source_pane.clone() else {
            self.pane_message = Some("herdr-picker-create-window");
            return;
        };
        let view = host.panes(pane).await;
        self.enrolled = view.enrolled;
        match view.panes {
            Ok(panes) => {
                self.panes = panes;
                if self.draft.reconcile(&self.panes) {
                    self.review = None;
                    self.message = Some("herdr-picker-changed");
                }
                if !self.panes.iter().any(|pane| pane.source) {
                    self.pane_message = Some("herdr-picker-source-occupied");
                }
            }
            Err(message) => {
                self.clear_panes();
                self.pane_message = Some(error_message(message));
            }
        }
    }

    fn clear_panes(&mut self) {
        for pane in &mut self.panes {
            pane.state = PaneState::Stale;
            pane.binding = None;
            pane.source = false;
        }
        self.draft.reconcile(&self.panes);
        self.review = None;
    }

    async fn read_teams(&mut self, host: &mut dyn Host, more: bool) {
        if self.teams_error.is_some() {
            self.message = self.teams_error;
            return;
        }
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
            .map(|row| row.id.clone());
        match host.teams(page_token).await {
            Ok(page) => {
                if !more {
                    self.teams.rows.clear();
                    self.teams.detail = None;
                }
                let mut known: HashSet<_> =
                    self.teams.rows.iter().map(|row| row.id.clone()).collect();
                self.teams.rows.extend(
                    page.teams
                        .into_iter()
                        .filter(|row| known.insert(row.id.clone())),
                );
                self.teams.next = page.next;
                self.teams.focus = selected
                    .and_then(|id| self.teams.rows.iter().position(|row| row.id == id))
                    .unwrap_or_default();
                self.teams.loaded = true;
            }
            Err(error) => {
                self.teams = Teams::new();
                self.message = Some(error_message(error));
            }
        }
    }

    async fn read_team(&mut self, host: &dyn Host) {
        self.teams.detail = None;
        if self.teams_error.is_none()
            && let Some(row) = self.teams.rows.get(self.teams.focus)
        {
            match host.team(row.id.clone()).await {
                Ok(detail) => self.teams.detail = Some(detail),
                Err(error) => self.message = Some(error_message(error)),
            }
        }
    }

    fn begin_review(&mut self, host: &mut dyn Host) {
        match host.preview(&self.draft.name, &self.draft.source, &self.draft.placements) {
            Ok(review) => self.review = Some(review),
            Err(error) => self.message = Some(error_message(error)),
        }
    }

    async fn confirm_create(&mut self, host: &mut dyn Host) {
        if !self.enrolled {
            self.message = Some("herdr-picker-create-connect");
            return;
        }
        if self.review.take().is_none() {
            return;
        }
        match host.apply().await {
            Ok(outcome) => self.outcome = Some(outcome),
            Err(error) => self.message = Some(error_message(error)),
        }
    }

    async fn key(&mut self, host: &mut dyn Host, key: KeyCode) -> bool {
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
                            if !self.draft.load(host) {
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
                self.read_teams(host, false).await;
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
                if matches!(self.outcome, Some(Outcome::Unknown { .. }))
                    && key == KeyCode::Enter
                    && let Some(team) = host.lookup().await
                {
                    self.outcome = Some(Outcome::Created(team));
                }
            }
            Tab::Picker if self.review.is_some() => {
                if matches!(key, KeyCode::Char('c' | 'C')) {
                    self.confirm_create(host).await;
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
                KeyCode::Char('r' | 'R') => self.read_panes(host).await,
                KeyCode::Up => self.draft.focus = self.draft.focus.saturating_sub(1),
                KeyCode::Down => {
                    self.draft.focus =
                        (self.draft.focus + 1).min(self.panes.len().saturating_sub(1))
                }
                KeyCode::Left | KeyCode::Right => {
                    self.draft.cycle(&self.panes, key == KeyCode::Right)
                }
                KeyCode::Enter => self.begin_review(host),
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
                KeyCode::Enter => self.read_team(host).await,
                KeyCode::Char('r' | 'R') => self.read_teams(host, false).await,
                KeyCode::Char('m' | 'M') => self.read_teams(host, true).await,
                _ => {}
            },
            Tab::Settings => {}
        }
        true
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

/// Shared product presentation used by the picker and setup.
pub struct Display<'a> {
    pub label: &'a dyn Fn(&str) -> String,
    pub language: &'static str,
    pub logo_rows: usize,
    pub logo: &'a dyn Fn(usize, usize) -> Vec<String>,
    pub clip: fn(&str, u16) -> String,
    pub plain: fn(&str) -> String,
    pub wrap: fn(&str, u16) -> Vec<String>,
}

impl Popup {
    pub async fn open(host: &mut dyn Host) -> Self {
        let context = env::var("HERDR_PLUGIN_CONTEXT_JSON")
            .ok()
            .and_then(|json| serde_json::from_str::<Context>(&json).ok())
            .unwrap_or_default();
        let mut popup = Popup::start(host.context());
        popup.open_shortcuts = open_shortcuts();
        popup.source_pane = context
            .focused_pane_id
            .filter(|pane| !pane.trim().is_empty());
        popup.directory = context.focused_pane_cwd.or(context.workspace_cwd);
        if let Some(directory) = &popup.directory {
            popup.draft.path = directory
                .join("formation.toml")
                .to_string_lossy()
                .into_owned();
            if !popup.draft.load(host) {
                popup.draft.path.clear();
            }
        }
        popup.workspace = match (context.workspace_label, context.tab_label) {
            (Some(workspace), Some(tab)) => Some(format!("{workspace} / {tab}")),
            (workspace, tab) => workspace.or(tab),
        };
        popup.read_panes(host).await;
        popup
    }

    pub async fn run(
        &mut self,
        host: &mut dyn Host,
        output: &mut impl io::Write,
        display: &Display<'_>,
    ) -> io::Result<()> {
        terminal::run(self, host, output, display).await
    }
}
