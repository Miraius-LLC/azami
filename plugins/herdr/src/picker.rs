//! Herdr popup entry, observations and interaction.

#[doc(hidden)]
pub mod bundled;
mod popup;
#[doc(hidden)]
pub use popup::run;
pub mod controls;
pub mod draft;
pub mod modal;
pub mod panes;
pub mod reads;
pub mod terminal;

/// Localized messages owned by the popup.
pub fn catalog_source(language: &str) -> &'static str {
    if language == "ja" {
        include_str!("../locales/ja.ftl")
    } else {
        include_str!("../locales/en.ftl")
    }
}

/// Localized label for the popup's selected display language.
#[doc(hidden)]
pub fn language_label(language: &str) -> &'static str {
    if language == "ja" {
        "herdr-picker-language-ja"
    } else {
        "herdr-picker-language-en"
    }
}

use std::{
    collections::{HashMap, HashSet, VecDeque},
    env, fs,
    io::{self, Read as _},
    os::unix::fs::{FileTypeExt as _, MetadataExt as _},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use tokio::{
    task::JoinSet,
    time::{Instant, timeout_at},
};

use crate::{
    HerdrWorkerHost, HerdrWorkerProvider,
    observation::{
        AgentSession, read_during_continuity, read_snapshot, subscribe_lifecycle, window_identity,
        window_namespace,
    },
};

const CONFIG_LIMIT: u64 = 256 * 1024;

/// The private executable entry used by the Herdr popup manifest.
pub const POPUP_ENTRY: &str = "herdr-picker-popup";

/// Artwork selected for the popup's terminal layout.
#[doc(hidden)]
pub const LOGO_ARTWORK: &str = include_str!("../../../assets/brand/terminal-horizontal-picker.txt");

/// Read the configured keys for opening this plugin's picker.
pub fn open_shortcuts() -> Option<Vec<String>> {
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

fn read_open_shortcuts(path: &Path) -> Option<Vec<String>> {
    use rustix::fs::{Mode, OFlags, open};

    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Vec::new()),
        _ => return None,
    }
    // A configured path may name a FIFO. Opening it must not wait for a writer.
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let file = match open(path, flags, Mode::empty()).map(fs::File::from) {
        Ok(file) => file,
        Err(error) if io::Error::from(error).kind() == io::ErrorKind::NotFound => {
            return Some(Vec::new());
        }
        Err(_) => return None,
    };
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > CONFIG_LIMIT {
        return None;
    }
    let mut config = String::new();
    file.take(CONFIG_LIMIT + 1)
        .read_to_string(&mut config)
        .ok()?;
    if config.len() as u64 > CONFIG_LIMIT {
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

/// Use the endpoint approved by the application for local Picker observations.
pub fn host(socket: PathBuf) -> Result<HerdrWorkerHost, &'static str> {
    HerdrWorkerProvider::new(socket)
        .host(None)
        .map_err(|_| "herdr-picker-create-connect")
}

/// The context of the window that opened the picker.
#[derive(Clone, Default, Deserialize)]
pub struct PickerOrigin {
    #[serde(rename = "focused_pane_id")]
    pub pane: Option<String>,
    workspace_id: Option<String>,
    workspace_cwd: Option<PathBuf>,
    focused_pane_cwd: Option<PathBuf>,
}

impl PickerOrigin {
    #[must_use]
    pub fn capture() -> Self {
        env::var("HERDR_PLUGIN_CONTEXT_JSON")
            .ok()
            .and_then(|value| serde_json::from_str(&value).ok())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn directory(&self) -> Option<&Path> {
        self.focused_pane_cwd
            .as_deref()
            .or(self.workspace_cwd.as_deref())
    }

    /// Read the picker from the same Herdr socket used by the Worker.
    ///
    /// # Errors
    /// Returns an error if the picker belongs to another Herdr session or
    /// the Worker host cannot provide the invoking window.
    pub async fn snapshot(
        &self,
        host: &HerdrWorkerHost,
        deadline: Instant,
        preview: impl Fn(Vec<PickerWindow>),
    ) -> Result<PickerSnapshot, PickerSnapshotError> {
        let source = self
            .pane
            .as_deref()
            .ok_or(PickerSnapshotError::Unavailable)?;
        let picker = env::var("HERDR_PANE_ID")
            .ok()
            .filter(|picker| picker != source);
        let mut snapshot = read_from_worker(host, deadline, |snapshot| {
            if snapshot.panes.iter().any(|pane| {
                pane.pane_id == source
                    && self
                        .workspace_id
                        .as_deref()
                        .is_none_or(|id| id == pane.workspace_id)
            }) {
                preview(snapshot.window_rows(source, None, picker.as_deref()));
            }
        })
        .await?;
        snapshot
            .panes
            .iter()
            .find(|pane| pane.pane_id == source)
            .filter(|pane| {
                self.workspace_id
                    .as_deref()
                    .is_none_or(|workspace| pane.workspace_id == workspace)
            })
            .ok_or(PickerSnapshotError::Unavailable)?;
        if let Some(picker) = picker {
            snapshot.panes.retain(|pane| pane.pane_id != picker);
        }
        Ok(PickerSnapshot {
            source: source.into(),
            snapshot,
        })
    }
}

async fn read_from_worker(
    host: &HerdrWorkerHost,
    deadline: Instant,
    preview: impl Fn(&Snapshot),
) -> Result<Snapshot, PickerSnapshotError> {
    let opening = HerdrWorkerProvider::default()
        .host(None)
        .map_err(|_| PickerSnapshotError::Unavailable)?;
    let socket = host.socket_path();
    let matches = timeout_at(deadline, same_socket(&opening.socket_path(), &socket))
        .await
        .map_err(|_| PickerSnapshotError::TimedOut)??;
    if !matches {
        return Err(PickerSnapshotError::DifferentHost);
    }
    timeout_at(deadline, picker_snapshot(&socket, &preview))
        .await
        .map_err(|_| PickerSnapshotError::TimedOut)?
        .map_err(|_| {
            if Instant::now() >= deadline {
                PickerSnapshotError::TimedOut
            } else {
                PickerSnapshotError::Unavailable
            }
        })
}

async fn picker_snapshot(
    socket: &Path,
    preview: &impl Fn(&Snapshot),
) -> Result<Snapshot, azami_plugin::ContinuityLost> {
    let mut lifecycle = subscribe_lifecycle(socket).await?;
    read_during_continuity(&mut lifecycle, || async {
        let namespace = window_namespace(socket);
        let mut snapshot: Snapshot = read_snapshot(socket).await?;
        let namespace =
            namespace.filter(|before| window_namespace(socket).as_ref() == Some(before));
        if let Some(namespace) = namespace {
            for pane in &mut snapshot.panes {
                pane.window_id = pane
                    .terminal_id
                    .as_deref()
                    .filter(|id| !id.is_empty())
                    .map(|id| window_identity(&namespace, id));
            }
        }
        preview(&snapshot);
        Ok(snapshot)
    })
    .await
}

#[derive(Debug, thiserror::Error)]
pub enum PickerSnapshotError {
    #[error("Herdr window list could not be read before the deadline")]
    TimedOut,
    #[error("Herdr window list is unavailable")]
    Unavailable,
    #[error("The launching Herdr session differs from the Worker's session")]
    DifferentHost,
}

impl PickerSnapshotError {
    /// The popup message for this observation failure.
    pub fn diagnostic(self) -> &'static str {
        match self {
            Self::DifferentHost => "herdr-picker-herdr-mismatch",
            Self::TimedOut => "herdr-picker-read-timeout",
            Self::Unavailable => "herdr-picker-herdr-unavailable",
        }
    }
}

async fn same_socket(opening: &Path, worker: &Path) -> Result<bool, PickerSnapshotError> {
    let (opening, worker) = tokio::join!(tokio::fs::metadata(opening), tokio::fs::metadata(worker));
    let opening = opening.map_err(|_| PickerSnapshotError::Unavailable)?;
    let worker = worker.map_err(|_| PickerSnapshotError::Unavailable)?;
    Ok(opening.file_type().is_socket()
        && worker.file_type().is_socket()
        && (opening.dev(), opening.ino()) == (worker.dev(), worker.ino()))
}

pub struct PickerSnapshot {
    source: String,
    snapshot: Snapshot,
}

impl PickerSnapshot {
    pub(crate) fn source_window(&self) -> Option<&str> {
        self.snapshot
            .panes
            .iter()
            .find(|pane| pane.pane_id == self.source)?
            .window_id
            .as_deref()
    }
    pub(super) fn source_reports_agent(&self) -> bool {
        self.snapshot.panes.iter().any(|pane| {
            pane.pane_id == self.source && (pane.agent.is_some() || pane.agent_session.is_some())
        })
    }

    pub async fn windows(self, deadline: Instant) -> Vec<PickerWindow> {
        self.snapshot.windows(&self.source, deadline).await
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Activity {
    Idle,
    Working,
    Blocked,
    Done,
    #[default]
    Unknown,
}

impl Activity {
    #[must_use]
    pub fn observed(status: Option<&str>) -> Self {
        match status {
            Some("idle" | "quota_exhausted") => Self::Idle,
            Some("done") => Self::Done,
            Some("working") => Self::Working,
            Some("blocked") => Self::Blocked,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy)]
pub enum PickerAgent {
    Claude,
    Codex,
    Antigravity,
}

impl PickerAgent {
    /// Display the verified agent runtime reported by Azami.
    #[must_use]
    pub fn from_runtime_id(id: &str) -> Option<Self> {
        match id {
            "claude-code" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "agy" => Some(Self::Antigravity),
            _ => None,
        }
    }
}

/// Display metadata only. Seating still requires a binding from the Server.
#[derive(Clone)]
pub struct PickerWindow {
    pub adopted: Option<(String, Option<String>)>,
    pub id: String,
    pub name: String,
    pub group: String,
    pub group_id: String,
    pub nearby: bool,
    pub activity: Activity,
    pub agent: Option<PickerAgent>,
    pub agent_reported: bool,
    pub window_id: Option<String>,
    pub repo_unverified: bool,
}

#[derive(Deserialize)]
struct Snapshot {
    panes: Vec<Pane>,
    tabs: Vec<Tab>,
    workspaces: Vec<Workspace>,
}

#[derive(Deserialize)]
struct Pane {
    pane_id: String,
    workspace_id: String,
    tab_id: String,
    label: Option<String>,
    title: Option<String>,
    cwd: Option<PathBuf>,
    foreground_cwd: Option<PathBuf>,
    agent: Option<String>,
    agent_status: Option<String>,
    agent_session: Option<AgentSession>,
    terminal_id: Option<String>,
    #[serde(skip)]
    window_id: Option<String>,
}

impl Pane {
    fn directory(&self) -> Option<&Path> {
        self.foreground_cwd.as_deref().or(self.cwd.as_deref())
    }
}

#[derive(Deserialize)]
struct Tab {
    tab_id: String,
    workspace_id: String,
    number: u64,
    label: Option<String>,
}

#[derive(Deserialize)]
struct Workspace {
    workspace_id: String,
    number: u64,
    label: Option<String>,
}

impl Snapshot {
    async fn windows(self, source: &str, deadline: Instant) -> Vec<PickerWindow> {
        let Some(origin) = self.panes.iter().find(|pane| pane.pane_id == source) else {
            return Vec::new();
        };
        let workspace = &origin.workspace_id;
        let mut paths = HashSet::new();
        let mut directories = VecDeque::new();
        for path in origin.directory().into_iter().chain(
            self.panes
                .iter()
                .filter(|pane| &pane.workspace_id == workspace)
                .filter_map(Pane::directory),
        ) {
            if paths.insert(path) {
                directories.push_back(path.to_owned());
            }
        }
        let repositories = repositories(directories, deadline).await;
        self.window_rows(source, Some(&repositories), None)
    }

    fn window_rows(
        &self,
        source: &str,
        repositories: Option<&HashMap<PathBuf, PathBuf>>,
        excluded: Option<&str>,
    ) -> Vec<PickerWindow> {
        let Some(origin) = self.panes.iter().find(|pane| pane.pane_id == source) else {
            return Vec::new();
        };
        let workspace = &origin.workspace_id;
        let lookup = |pane: &Pane| pane.directory().and_then(|path| repositories?.get(path));
        let repository = lookup(origin);
        let mut panes: Vec<_> = self
            .panes
            .iter()
            .filter(|pane| Some(pane.pane_id.as_str()) != excluded)
            .collect();
        panes.sort_by_key(|pane| {
            let workspace = self
                .workspaces
                .iter()
                .find(|ws| ws.workspace_id == pane.workspace_id);
            let tab = self.tabs.iter().find(|tab| tab.tab_id == pane.tab_id);
            (
                workspace.map_or(u64::MAX, |ws| ws.number),
                tab.map_or(u64::MAX, |tab| tab.number),
            )
        });
        let mut windows = Vec::new();
        for pane in panes {
            let same_workspace = &pane.workspace_id == workspace;
            let pane_repo = lookup(pane);
            let repo_unverified = repositories.is_some()
                && same_workspace
                && (pane_repo.is_none() || repository.is_none());
            let nearby = pane.pane_id == source
                || (same_workspace
                    && (repositories.is_none()
                        || (repository.is_some() && pane_repo == repository)));
            let tab = self
                .tabs
                .iter()
                .find(|tab| tab.tab_id == pane.tab_id && tab.workspace_id == pane.workspace_id);
            let tab_label = tab
                .and_then(|tab| tab.label.as_deref())
                .filter(|label| !label.is_empty());
            let workspace_label = self
                .workspaces
                .iter()
                .find(|ws| ws.workspace_id == pane.workspace_id)
                .and_then(|ws| ws.label.as_deref())
                .filter(|label| !label.is_empty());
            let group = if nearby {
                tab_label.unwrap_or_default().to_owned()
            } else {
                [workspace_label, tab_label]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" / ")
            };
            windows.push(PickerWindow {
                adopted: None,
                id: pane.pane_id.clone(),
                name: pane
                    .label
                    .as_ref()
                    .filter(|label| !label.is_empty())
                    .or(pane.title.as_ref())
                    .cloned()
                    .unwrap_or_default(),
                group,
                group_id: pane.tab_id.clone(),
                nearby,
                activity: Activity::observed(pane.agent_status.as_deref()),
                // Herdr can identify the agent before that agent reports a conversation.
                agent: match pane
                    .agent
                    .as_deref()
                    .or_else(|| pane.agent_session.as_ref().map(AgentSession::agent))
                {
                    Some("claude") => Some(PickerAgent::Claude),
                    Some("codex") => Some(PickerAgent::Codex),
                    _ => None,
                },
                agent_reported: pane.agent.is_some() || pane.agent_session.is_some(),
                window_id: pane.window_id.clone(),
                repo_unverified,
            });
        }
        windows
    }
}

async fn repositories(
    mut directories: VecDeque<PathBuf>,
    deadline: Instant,
) -> HashMap<PathBuf, PathBuf> {
    const PARALLEL_GIT_READS: usize = 8;
    let mut reads = JoinSet::new();
    let mut found = HashMap::new();
    loop {
        while reads.len() < PARALLEL_GIT_READS && Instant::now() < deadline {
            let Some(path) = directories.pop_front() else {
                break;
            };
            reads.spawn(async move {
                let repo = git_common_dir(&path).await;
                (path, repo)
            });
        }
        match timeout_at(deadline, reads.join_next()).await {
            Ok(Some(Ok((path, Some(repo))))) => {
                found.insert(path, repo);
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    found
}

async fn git_common_dir(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let output = tokio::process::Command::new("git")
        .stdin(std::process::Stdio::null())
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    use std::os::unix::ffi::OsStrExt as _;
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(
        output.stdout.strip_suffix(b"\n")?,
    ));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::process::Command;

    #[test]
    fn parsing_keeps_only_this_plugin_shortcuts_in_order() {
        let shortcuts = configured_open_shortcuts(
            r#"
    [[keys.command]]
    key = "prefix+x"
    type = "plugin_action"
    command = "other.open"

    [[keys.command]]
    key = ["prefix+f", "ctrl+alt+f"]
    type = "plugin_action"
    command = "azami.open"

    [[keys.command]]
    key = "prefix+f"
    type = "plugin_action"
    command = "azami.open"
    "#,
        );
        assert_eq!(shortcuts.as_ref().unwrap(), &["prefix+f", "ctrl+alt+f"]);
        assert_eq!(configured_open_shortcuts("[keys]"), Some(Vec::new()));
        assert_eq!(configured_open_shortcuts("[keys"), None);
    }

    #[test]
    fn reads_only_small_regular_herdr_configs_and_accepts_a_bom() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        assert_eq!(read_open_shortcuts(&path), Some(Vec::new()));
        fs::write(
            &path,
            "\u{feff}[[keys.command]]\nkey = 'prefix+f'\ntype = 'plugin_action'\ncommand = 'azami.open'",
        )
        .unwrap();
        assert_eq!(read_open_shortcuts(&path).unwrap(), ["prefix+f"]);
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(CONFIG_LIMIT + 1)
            .unwrap();
        assert_eq!(read_open_shortcuts(&path), None);
        assert_eq!(read_open_shortcuts(directory.path()), None);

        let fifo = directory.path().join("fifo");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(read_open_shortcuts(&fifo), None);
    }

    fn git(path: &Path, args: &[&str]) {
        assert!(
            Command::new("git")
                .current_dir(path)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }

    #[tokio::test]
    async fn location_uses_workspace_and_git_common_dir_and_sorts_tabs() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let other = root.path().join("other");
        let linked = root.path().join("linked");
        std::fs::create_dir(&repo).unwrap();
        std::fs::create_dir(&other).unwrap();
        git(&repo, &["init", "--quiet"]);
        git(
            &repo,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.org",
                "-c",
                "commit.gpgSign=false",
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "Fixture",
            ],
        );
        git(
            &repo,
            &[
                "worktree",
                "add",
                "--quiet",
                "--detach",
                linked.to_str().unwrap(),
            ],
        );
        git(&other, &["init", "--quiet"]);
        let snapshot: Snapshot = serde_json::from_value(json!({
            "workspaces":[
                {"workspace_id":"one","number":1,"label":"Project"},
                {"workspace_id":"two","number":2,"label":"Other Workspace"}
            ],
            "tabs":[
                {"tab_id":"later","workspace_id":"one","number":2,"label":"Later"},
                {"tab_id":"early","workspace_id":"one","number":1,"label":"Earlier"},
                {"tab_id":"elsewhere","workspace_id":"two","number":1,"label":"Elsewhere"}
            ],
            "panes":[
                {"pane_id":"other-workspace","workspace_id":"two","tab_id":"elsewhere","cwd":repo,"agent_status":"done"},
                {"pane_id":"origin","workspace_id":"one","tab_id":"later","cwd":repo,"agent_status":"idle"},
                {"pane_id":"other-repo","workspace_id":"one","tab_id":"early","cwd":repo,"foreground_cwd":other,"agent_status":"blocked"},
                {"pane_id":"worktree","workspace_id":"one","tab_id":"early","cwd":linked,"agent":"codex","agent_status":"working"},
                {"pane_id":"unknown","workspace_id":"one","tab_id":"later","cwd":root.path()}
            ]
        })).unwrap();
        let windows = snapshot
            .windows("origin", Instant::now() + std::time::Duration::from_secs(2))
            .await;
        let nearby: Vec<_> = windows.iter().filter(|window| window.nearby).collect();
        assert_eq!(
            nearby
                .iter()
                .map(|window| (window.id.as_str(), window.group.as_str()))
                .collect::<Vec<_>>(),
            [("worktree", "Earlier"), ("origin", "Later")]
        );
        assert!(nearby[0].activity == Activity::Working && nearby[1].activity == Activity::Idle);
        assert!(matches!(nearby[0].agent, Some(PickerAgent::Codex)));
        assert!(nearby[0].adopted.is_none());
        assert!(
            windows
                .iter()
                .any(|window| window.id == "other-workspace" && window.activity == Activity::Done)
        );
        assert!(
            windows
                .iter()
                .find(|window| window.id == "other-repo")
                .unwrap()
                .activity
                == Activity::Blocked
        );
        assert!(
            windows
                .iter()
                .find(|window| window.id == "unknown")
                .unwrap()
                .activity
                == Activity::Unknown
        );
    }
}
