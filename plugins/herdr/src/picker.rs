use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;

use crate::{HerdrWorkerProvider, observation::read_snapshot};

/// The context of the window that opened the picker.
#[derive(Default, Deserialize)]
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

    /// Read one live list and group local windows in their displayed tab order.
    #[must_use]
    pub async fn windows(&self) -> Option<Vec<PickerWindow>> {
        let source = self.pane.as_deref()?;
        let host = HerdrWorkerProvider::default().host(None).ok()?;
        let mut snapshot: Snapshot =
            tokio::time::timeout(Duration::from_secs(2), read_snapshot(host.socket()))
                .await
                .ok()?
                .ok()?;
        if let Ok(picker) = env::var("HERDR_PANE_ID")
            && picker != source
        {
            snapshot.panes.retain(|pane| pane.pane_id != picker);
        }
        Some(snapshot.windows(source, self.workspace_id.as_deref()).await)
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Activity {
    Idle,
    Working,
    Blocked,
    #[default]
    Unknown,
}

impl Activity {
    #[must_use]
    pub fn observed(status: Option<&str>) -> Self {
        match status {
            Some("idle") => Self::Idle,
            Some("working") => Self::Working,
            Some("blocked") => Self::Blocked,
            _ => Self::Unknown,
        }
    }
}

/// Display metadata only. Seating still requires a binding from the Server.
pub struct PickerWindow {
    pub id: String,
    pub name: String,
    pub group: String,
    pub group_id: String,
    pub nearby: bool,
    pub activity: Activity,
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
    agent_status: Option<String>,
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
    async fn windows(self, source: &str, workspace: Option<&str>) -> Vec<PickerWindow> {
        let Some(origin) = self.panes.iter().find(|pane| pane.pane_id == source) else {
            return Vec::new();
        };
        let workspace = workspace.unwrap_or(&origin.workspace_id);
        let repository = match origin.directory() {
            Some(path) => git_common_dir(path).await,
            None => None,
        };
        let mut repositories = HashMap::new();
        let mut panes: Vec<_> = self.panes.iter().collect();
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
            let nearby = pane.pane_id == source
                || (pane.workspace_id == workspace
                    && repository.is_some()
                    && if let Some(path) = pane.directory() {
                        if !repositories.contains_key(path) {
                            repositories.insert(path, git_common_dir(path).await);
                        }
                        repositories.get(path) == Some(&repository)
                    } else {
                        false
                    });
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
            });
        }
        windows
    }
}

async fn git_common_dir(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let output = tokio::time::timeout(
        Duration::from_secs(1),
        tokio::process::Command::new("git")
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .env_remove("GIT_DIR")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_WORK_TREE")
            .current_dir(path)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    use std::os::unix::ffi::OsStrExt as _;
    let value = output.stdout.strip_suffix(b"\n")?;
    std::fs::canonicalize(Path::new(std::ffi::OsStr::from_bytes(value))).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::process::Command;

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
                {"pane_id":"other-workspace","workspace_id":"two","tab_id":"elsewhere","cwd":repo},
                {"pane_id":"origin","workspace_id":"one","tab_id":"later","cwd":repo,"agent_status":"idle"},
                {"pane_id":"other-repo","workspace_id":"one","tab_id":"early","cwd":repo,"foreground_cwd":other,"agent_status":"blocked"},
                {"pane_id":"worktree","workspace_id":"one","tab_id":"early","cwd":linked,"agent_status":"working"},
                {"pane_id":"unknown","workspace_id":"one","tab_id":"later","cwd":root.path()}
            ]
        })).unwrap();
        let windows = snapshot.windows("origin", Some("one")).await;
        let nearby: Vec<_> = windows.iter().filter(|window| window.nearby).collect();
        assert_eq!(
            nearby
                .iter()
                .map(|window| (window.id.as_str(), window.group.as_str()))
                .collect::<Vec<_>>(),
            [("worktree", "Earlier"), ("origin", "Later")]
        );
        assert!(nearby[0].activity == Activity::Working && nearby[1].activity == Activity::Idle);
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
