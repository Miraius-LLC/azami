use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    path::{Component, Path},
};

const MANIFEST: &str = ".azami-owned.json";
const STOCK_REVISIONS: &str = include_str!("../../assets/skill-revisions.txt");
struct CodexPreferences {
    disabled: Vec<Option<usize>>,
    ignored: bool,
}

#[derive(Deserialize)]
struct CodexSkillRule {
    path: Option<PathBuf>,
    name: Option<String>,
    enabled: toml::Spanned<bool>,
}

#[derive(Deserialize)]
struct CodexConfig {
    skills: CodexSkills,
}

#[derive(Deserialize)]
struct CodexSkills {
    config: Vec<CodexSkillRule>,
}

/// A destination or outcome reported while applying a skill bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    Target,
    Retained,
    IgnoredCodexConfig,
    SkippedCodexSkill { skill: &'static str, line: usize },
}

fn targets<'a>(
    agents: &'a [Agent],
    bundles: &'a [Bundle],
    skipped: &'a [Option<usize>],
) -> impl Iterator<Item = (Agent, &'a Bundle)> + 'a {
    agents.iter().copied().flat_map(move |agent| {
        bundles
            .iter()
            .zip(skipped)
            .filter_map(move |(bundle, line)| {
                (agent != Agent::Codex || line.is_none()).then_some((agent, bundle))
            })
    })
}

fn normalized_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        if component == Component::ParentDir {
            normalized.pop();
        } else {
            normalized.push(component);
        }
    }
    // Resolve aliases through the existing part of the path.
    for ancestor in normalized.ancestors() {
        if let Ok(canonical) = fs::canonicalize(ancestor) {
            return canonical.join(normalized.strip_prefix(ancestor).expect("path ancestor"));
        }
    }
    normalized
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    agent: Agent,
    skill: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin: Option<String>,
    destination: PathBuf,
    version: String,
    revision: String,
    files: BTreeMap<String, String>,
}
/// The resulting state of a skill at one agent's installation path.
#[derive(Serialize)]
pub struct Entry {
    pub agent: Agent,
    pub skill: String,
    pub path: PathBuf,
    pub state: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub disabled_by_codex: bool,
    pub installed_version: Option<String>,
    pub installed_revision: Option<String>,
    pub bundled_revision: String,
    pub retained_paths: Vec<PathBuf>,
    pub bundled_version: &'static str,
}
pub(super) struct Context {
    pub home: PathBuf,
    pub codex_home: PathBuf,
    pub cwd: PathBuf,
    pub detected: Vec<Agent>,
    pub claude_config_override: bool,
}
pub(super) fn detect_agents(configs: [Option<&Path>; 2]) -> Vec<Agent> {
    [Agent::Codex, Agent::Claude]
        .into_iter()
        .zip(configs)
        .filter_map(|(agent, config)| {
            (config.is_some_and(Path::is_dir) || super::executable_on_path(agent.name()).is_some())
                .then_some(agent)
        })
        .collect()
}

impl Context {
    pub fn environment(selected: Option<Agent>) -> Result<Self, SkillsError> {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
            .ok_or(SkillsError::Home)?;
        let home = fs::canonicalize(&home).map_err(|e| io_error(&home, e))?;
        let cwd = env::current_dir()
            .and_then(fs::canonicalize)
            .map_err(|e| io_error(&home, e))?;
        let codex_home = if selected != Some(Agent::Claude)
            && let Some(value) = env::var("CODEX_HOME")
                .ok()
                .filter(|value| !value.is_empty())
        {
            fs::canonicalize(value)
                .ok()
                .filter(|path| path.is_dir())
                .ok_or_else(|| SkillsError::Layout("CODEX_HOME".into()))?
        } else {
            home.join(".codex")
        };
        let detected = detect_agents([Some(&codex_home), Some(&home.join(".claude"))]);
        Ok(Self {
            home,
            codex_home,
            cwd,
            detected,
            claude_config_override: env::var_os("CLAUDE_CONFIG_DIR").is_some(),
        })
    }
    fn root(&self, agent: Agent) -> PathBuf {
        self.home.join(agent.root()).join("skills")
    }
    fn path(&self, agent: Agent, bundle: &Bundle) -> PathBuf {
        self.root(agent).join(bundle.name)
    }
    fn validate_path(&self, path: &Path) -> Result<(), SkillsError> {
        let relative = path
            .strip_prefix(&self.home)
            .map_err(|_| SkillsError::Layout(path.into()))?;
        let mut current = self.home.clone();
        for part in relative.components() {
            if !matches!(part, Component::Normal(_)) {
                return Err(SkillsError::Layout(path.into()));
            }
            current.push(part);
            match fs::symlink_metadata(&current) {
                Ok(m) if m.file_type().is_symlink() => return Err(SkillsError::Linked(current)),
                Ok(m) if m.is_dir() => (),
                Ok(_) => return Err(SkillsError::Layout(current)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(io_error(&current, e)),
            }
        }
        Ok(())
    }
    fn codex_preferences(&self, bundles: &[Bundle]) -> Result<CodexPreferences, SkillsError> {
        let config_path = self.codex_home.join("config.toml");
        let layout = || SkillsError::Layout(config_path.clone());
        let mut preferences = CodexPreferences {
            disabled: vec![None; bundles.len()],
            ignored: false,
        };
        // This file is read-only to Azami, including when a dotfiles link
        // supplies it. Keep the stricter checks on managed files and roots.
        match fs::metadata(&config_path) {
            Ok(metadata) if metadata.is_file() => (),
            Ok(_) => return Err(SkillsError::Conflict(config_path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound && !exists(&config_path)? => {
                return Ok(preferences);
            }
            Err(e) => return Err(io_error(&config_path, e)),
        }
        let bytes = fs::read(&config_path).map_err(|e| io_error(&config_path, e))?;
        let source = std::str::from_utf8(&bytes).map_err(|_| layout())?;
        let parsed: toml::Table = toml::from_str(source).map_err(|_| layout())?;
        let Some(skills) = parsed.get("skills") else {
            return Ok(preferences);
        };
        match skills.as_table().map(|table| table.get("config")) {
            Some(None) => return Ok(preferences),
            Some(Some(rules))
                if rules
                    .as_array()
                    .is_some_and(|array| array.iter().all(toml::Value::is_table)) => {}
            _ => {
                preferences.ignored = true;
                return Ok(preferences);
            }
        }
        // Parse from the source to preserve the location of each enabled value.
        let Ok(config) = toml::from_str::<CodexConfig>(source) else {
            preferences.ignored = true;
            return Ok(preferences);
        };
        let documents: Vec<_> = bundles
            .iter()
            .map(|bundle| normalized_path(&self.path(Agent::Codex, bundle).join("SKILL.md")))
            .collect();
        for rule in config.skills.config {
            let index = match (rule.path, rule.name.as_deref().map(str::trim)) {
                (Some(path), None) => {
                    let path = match path.strip_prefix("~") {
                        Ok(relative) => self.home.join(relative),
                        Err(_) => self.codex_home.join(path),
                    };
                    let path = normalized_path(&path);
                    documents.iter().position(|document| *document == path)
                }
                (None, Some(name)) if !name.is_empty() => {
                    bundles.iter().position(|bundle| bundle.name == name)
                }
                _ => {
                    preferences.ignored = true;
                    None
                }
            };
            if let Some(index) = index {
                preferences.disabled[index] =
                    (!rule.enabled.get_ref()).then(|| rule.enabled.span().start);
            }
        }
        for offset in &mut preferences.disabled {
            *offset = offset.map(|offset| {
                source.as_bytes()[..offset]
                    .iter()
                    .filter(|&&b| b == b'\n')
                    .count()
                    + 1
            });
        }
        Ok(preferences)
    }
    fn preflight(
        &self,
        selected: &[Agent],
        bundles: &[Bundle],
    ) -> Result<CodexPreferences, SkillsError> {
        for &agent in selected {
            self.validate_path(&self.root(agent))?;
        }
        if selected.contains(&Agent::Claude) {
            if self.claude_config_override {
                return Err(SkillsError::Layout("CLAUDE_CONFIG_DIR".into()));
            }
            let path = self.home.join(".claude/settings.json");
            if let Some(bytes) = read_regular_optional(&path)? {
                let parsed: serde_json::Value = serde_json::from_slice(&bytes)
                    .map_err(|_| SkillsError::Layout(path.clone()))?;
                if parsed.get("skills").is_some() {
                    return Err(SkillsError::Layout(path));
                }
            }
        }
        if selected.contains(&Agent::Codex) {
            if self.codex_home == self.home.join(".codex") {
                self.validate_path(&self.codex_home)?;
            }
            self.codex_preferences(bundles)
        } else {
            Ok(CodexPreferences {
                disabled: vec![None; bundles.len()],
                ignored: false,
            })
        }
    }
    fn check_discovery(
        &self,
        selected: &[Agent],
        bundles: &[Bundle],
        skipped: &[Option<usize>],
    ) -> Result<(), SkillsError> {
        let legacy_root = self.codex_home.join("skills");
        for (bundle, disabled) in bundles.iter().zip(skipped) {
            // The same root can be reached through CODEX_HOME and a workspace link.
            let skipped_root = disabled.map(|_| normalized_path(&legacy_root));
            let check_root = |root: &Path, is_codex_legacy: bool| {
                if is_codex_legacy
                    && skipped_root
                        .as_ref()
                        .is_some_and(|skipped| normalized_path(root) == *skipped)
                {
                    return Ok(());
                }
                let path = root.join(bundle.name);
                if exists(&path)? {
                    return Err(SkillsError::Duplicate(path));
                }
                Ok(())
            };
            if selected.contains(&Agent::Codex) {
                check_root(&legacy_root, true)?;
            }
            if disabled.is_some() && !selected.contains(&Agent::Claude) {
                continue;
            }
            // Inspect the current directory and ancestors up to the repository root.
            // Do not inspect unrelated repositories or follow linked skill entries.
            for dir in self.cwd.ancestors() {
                if dir != self.home {
                    if selected.contains(&Agent::Codex) {
                        check_root(&dir.join(".agents/skills"), false)?;
                        check_root(&dir.join(".codex/skills"), true)?;
                    }
                    if selected.contains(&Agent::Claude) {
                        check_root(&dir.join(".claude/skills"), false)?;
                    }
                }
                if exists(&dir.join(".git"))? {
                    break;
                }
            }
        }
        Ok(())
    }
    fn check_targets(
        &self,
        selected: &[Agent],
        bundles: &[Bundle],
        uninstall: bool,
        automatic: bool,
        disabled: &[Option<usize>],
    ) -> Result<Vec<Option<usize>>, SkillsError> {
        let installing_codex = !uninstall && selected.contains(&Agent::Codex);
        let skipped = if installing_codex && automatic {
            disabled.to_vec()
        } else {
            vec![None; bundles.len()]
        };
        self.check_discovery(selected, bundles, &skipped)?;
        if installing_codex
            && !automatic
            && let Some(index) = disabled.iter().position(Option::is_some)
        {
            return Err(SkillsError::DisabledByCodex {
                skill: bundles[index].name,
                config: self.codex_home.join("config.toml"),
            });
        }
        for (agent, bundle) in targets(selected, bundles, &skipped) {
            self.check_destination(agent, bundle)?;
        }
        Ok(skipped)
    }
    pub(super) fn inspect(&self, agent: Agent) -> Result<(), SkillsError> {
        let selected = [agent];
        let preferences = self.preflight(&selected, &BUNDLES)?;
        self.check_targets(&selected, &BUNDLES, false, false, &preferences.disabled)
            .map(|_| ())
    }

    pub(super) fn inspect_contribution(&self, bundle: &Bundle) -> Result<(), SkillsError> {
        let bundles = std::slice::from_ref(bundle);
        let preferences = self.preflight(&self.detected, bundles)?;
        self.check_targets(&self.detected, bundles, false, true, &preferences.disabled)
            .map(|_| ())
    }

    pub(super) fn uninstall_contribution(
        &self,
        bundle: &Bundle,
        mut notice: impl FnMut(Agent, &Path, Notice),
    ) -> Vec<SkillRemoval> {
        [Agent::Codex, Agent::Claude]
            .into_iter()
            .filter_map(|agent| {
                let destination = self.path(agent, bundle);
                let result = match exists(&destination) {
                    Ok(false) => return None,
                    Ok(true) if self.recorded(agent, bundle) => self
                        .run_bundles(
                            SkillsCommand::Uninstall { agent: Some(agent) },
                            std::slice::from_ref(bundle),
                            &mut notice,
                        )
                        .map(|_| ()),
                    Ok(true) => Err(SkillsError::Conflict(destination)),
                    Err(error) => Err(error),
                };
                Some((agent, result))
            })
            .collect()
    }

    pub fn run(
        &self,
        command: SkillsCommand,
        preview: impl FnMut(Agent, &Path, Notice),
    ) -> Result<Vec<Entry>, SkillsError> {
        self.run_bundles(command, &BUNDLES, preview)
    }

    pub(super) fn run_bundles(
        &self,
        command: SkillsCommand,
        bundles: &[Bundle],
        mut preview: impl FnMut(Agent, &Path, Notice),
    ) -> Result<Vec<Entry>, SkillsError> {
        let status = matches!(command, SkillsCommand::Status);
        let uninstall = matches!(command, SkillsCommand::Uninstall { .. });
        let automatic = matches!(command, SkillsCommand::Install { agent: None });
        let selected = match command {
            SkillsCommand::Install { agent: Some(agent) }
            | SkillsCommand::Uninstall { agent: Some(agent) } => vec![agent],
            SkillsCommand::Install { agent: None } => {
                if self.detected.is_empty() {
                    return Err(SkillsError::NoAgent);
                }
                self.detected.clone()
            }
            SkillsCommand::Uninstall { agent: None } => [Agent::Codex, Agent::Claude]
                .into_iter()
                .filter(|agent| bundles.iter().any(|b| self.recorded(*agent, b)))
                .collect(),
            _ => vec![Agent::Codex, Agent::Claude],
        };
        let preferences = self.preflight(&selected, bundles)?;
        if preferences.ignored {
            preview(
                Agent::Codex,
                &self.codex_home.join("config.toml"),
                Notice::IgnoredCodexConfig,
            );
        }
        if status {
            let skipped = vec![None; bundles.len()];
            self.check_discovery(&selected, bundles, &skipped)?;
            return self.entries(&selected, bundles, &preferences.disabled, &skipped);
        }
        // Validate *all* targets before creating roots or acquiring locks.
        let skipped = self.check_targets(
            &selected,
            bundles,
            uninstall,
            automatic,
            &preferences.disabled,
        )?;
        if !uninstall {
            for (agent, bundle) in targets(&selected, bundles, &skipped) {
                preview(agent, &self.path(agent, bundle), Notice::Target);
            }
        }
        let mut locks = Vec::new();
        for agent in &selected {
            if *agent == Agent::Codex && skipped.iter().all(Option::is_some) {
                continue;
            }
            let root = self.root(*agent);
            if uninstall && !exists(&root)? {
                continue;
            }
            self.validate_path(&root)?;
            fs::create_dir_all(&root).map_err(|e| io_error(&root, e))?;
            self.validate_path(&root)?;
            let lock = root.join(".azami-skills.lock");
            if exists(&lock)? {
                regular(&lock)?;
            }
            let file = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(&lock)
                .map_err(|e| io_error(&lock, e))?;
            file.try_lock().map_err(|_| SkillsError::Busy(lock))?;
            locks.push(InstallationLock(file));
        }
        let rechecked = self.preflight(&selected, bundles)?;
        if rechecked.ignored && !preferences.ignored {
            preview(
                Agent::Codex,
                &self.codex_home.join("config.toml"),
                Notice::IgnoredCodexConfig,
            );
        }
        let disabled: Vec<_> = rechecked
            .disabled
            .iter()
            .zip(skipped)
            .map(|(current, previous)| current.or(previous))
            .collect();
        let skipped = self.check_targets(&selected, bundles, uninstall, automatic, &disabled)?;
        for (bundle, line) in bundles.iter().zip(&skipped) {
            if let Some(line) = line {
                preview(
                    Agent::Codex,
                    &self.codex_home.join("config.toml"),
                    Notice::SkippedCodexSkill {
                        skill: bundle.name,
                        line: *line,
                    },
                );
            }
        }
        for (agent, bundle) in targets(&selected, bundles, &skipped) {
            self.change(agent, bundle, !uninstall, &mut preview)?;
        }
        let entries = self.entries(&selected, bundles, &rechecked.disabled, &skipped)?;
        drop(locks);
        Ok(entries)
    }
    fn recorded(&self, agent: Agent, b: &Bundle) -> bool {
        let dest = self.path(agent, b);
        read_regular_optional(&dest.join(MANIFEST))
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok())
            .is_some_and(|m| {
                m.agent == agent
                    && m.skill == b.name
                    && m.plugin.as_deref() == b.plugin
                    && m.destination == dest
            })
    }
    fn check_destination(&self, agent: Agent, b: &Bundle) -> Result<(), SkillsError> {
        let dest = self.path(agent, b);
        if exists(&dest)? {
            owned(&dest, &dest, agent, b)?;
        }
        for legacy in [
            side(&dest, "stage"),
            side(&dest, "backup"),
            side(&dest, "operation"),
        ] {
            if exists(&legacy)? {
                return Err(SkillsError::Recovery(legacy));
            }
        }
        Ok(())
    }
    fn entries(
        &self,
        agents: &[Agent],
        bundles: &[Bundle],
        disabled: &[Option<usize>],
        skipped: &[Option<usize>],
    ) -> Result<Vec<Entry>, SkillsError> {
        let mut out = Vec::new();
        for agent in agents {
            for (index, b) in bundles.iter().enumerate() {
                if *agent == Agent::Codex && skipped[index].is_some() {
                    continue;
                }
                let path = self.path(*agent, b);
                let present = exists(&path)?;
                let found = if present {
                    owned(&path, &path, *agent, b)
                } else {
                    Err(SkillsError::Conflict(path.clone()))
                };
                if let Err(SkillsError::Io { .. }) = found {
                    return Err(found.err().expect("I/O error"));
                }
                let mut state = if !present {
                    "absent"
                } else {
                    match &found {
                        Ok(m) if m.revision == b.revision() => "current",
                        Ok(_) => "outdated",
                        Err(_) if exists(&path.join(MANIFEST))? => "modified",
                        Err(_) => "foreign",
                    }
                };
                if exists(&side(&path, "operation"))?
                    || exists(&side(&path, "stage"))?
                    || exists(&side(&path, "backup"))?
                {
                    state = "incomplete";
                }
                let m = found.ok();
                out.push(Entry {
                    agent: *agent,
                    skill: b.name.into(),
                    path,
                    state: state.into(),
                    disabled_by_codex: *agent == Agent::Codex && disabled[index].is_some(),
                    installed_version: m.as_ref().map(|m| m.version.clone()),
                    installed_revision: m.map(|m| m.revision),
                    bundled_revision: b.revision(),
                    retained_paths: self.retained(*agent, b)?,
                    bundled_version: env!("CARGO_PKG_VERSION"),
                });
            }
        }
        Ok(out)
    }
    fn retained(&self, agent: Agent, b: &Bundle) -> Result<Vec<PathBuf>, SkillsError> {
        let root = self.home.join(".azami-skill-backups");
        self.validate_path(&root)?;
        if !exists(&root)? {
            return Ok(Vec::new());
        }
        let prefix = b.backup_prefix(agent);
        let mut paths = Vec::new();
        for entry in fs::read_dir(&root).map_err(|e| io_error(&root, e))? {
            let entry = entry.map_err(|e| io_error(&root, e))?;
            if !entry.file_name().to_string_lossy().starts_with(&prefix) {
                continue;
            }
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                match fs::read_dir(&path) {
                    Ok(mut children) => {
                        if children.next().is_none() {
                            continue;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(_) => (),
                }
            }
            paths.push(path);
        }
        paths.sort();
        Ok(paths)
    }
    fn discard_stock_backup(
        &self,
        agent: Agent,
        bundle: &Bundle,
        work: &Path,
    ) -> Result<bool, SkillsError> {
        if bundle.plugin.is_some() {
            return Ok(false);
        }
        let prefix = format!("{}unix-ms-", bundle.backup_prefix(agent));
        let ordinary_name = work
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix(&prefix))
            .and_then(|name| name.split_once('-'))
            .is_some_and(|(stamp, suffix)| {
                !stamp.is_empty()
                    && stamp.bytes().all(|b| b.is_ascii_digit())
                    && suffix.len() == 6
                    && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
            });
        if !ordinary_name {
            return Ok(false);
        }
        let Some(manifest) = self.stock_backup(agent, bundle, work) else {
            return Ok(false);
        };
        checkpoint("stock-backup-verified", work)?;

        // Keep this workspace on disk if cleanup or restoration is interrupted.
        let root = work.parent().expect("backup root");
        self.validate_path(root)?;
        let stage = tempfile::Builder::new()
            .prefix(&format!("{prefix}cleanup-"))
            .tempdir_in(root)
            .map_err(|e| io_error(root, e))?
            .keep();
        let stage_guard = ParentGuard::capture(self, &stage)?;
        let isolated = stage.join("backup");
        stage_guard.check(self)?;
        if let Err(error) = fs::rename(work, &isolated) {
            let _ = fs::remove_dir(&stage);
            return Err(io_error(work, error));
        }
        stage_guard.check(self)?;
        let previous = isolated.join("previous");
        let agents = previous.join("agents");
        let guard = ParentGuard::capture(self, &agents);
        if guard.is_err() || self.stock_backup(agent, bundle, &isolated).as_ref() != Some(&manifest)
        {
            stage_guard.check(self)?;
            if exists(work)? || fs::rename(&isolated, work).is_err() {
                return Err(SkillsError::Recovery(stage));
            }
            fs::remove_dir(&stage).map_err(|e| io_error(&stage, e))?;
            return Ok(false);
        }
        guard?.check(self)?;
        for path in ["SKILL.md", "agents/openai.yaml", MANIFEST] {
            let path = previous.join(path);
            fs::remove_file(&path).map_err(|e| io_error(&path, e))?;
        }
        for path in [&agents, &previous, &isolated, &stage] {
            fs::remove_dir(path).map_err(|e| io_error(path, e))?;
        }
        Ok(true)
    }

    fn stock_backup(&self, agent: Agent, bundle: &Bundle, work: &Path) -> Option<Manifest> {
        self.validate_path(work).ok()?;
        let mut entries = fs::read_dir(work).ok()?;
        if entries.next()?.ok()?.file_name() != "previous" || entries.next().is_some() {
            return None;
        }
        let manifest = owned(
            &work.join("previous"),
            &self.path(agent, bundle),
            agent,
            bundle,
        )
        .ok()?;
        let fingerprint = format!(
            "{} {} {} {}",
            bundle.name,
            manifest.revision,
            manifest.files["SKILL.md"],
            manifest.files["agents/openai.yaml"],
        );
        STOCK_REVISIONS
            .lines()
            .any(|line| line == fingerprint)
            .then_some(manifest)
    }

    pub(super) fn change(
        &self,
        agent: Agent,
        b: &Bundle,
        install: bool,
        notice: &mut impl FnMut(Agent, &Path, Notice),
    ) -> Result<(), SkillsError> {
        let outcome = self.publish(agent, b, install);
        let retained = (|| {
            for path in self.retained(agent, b)? {
                if !install || outcome.is_err() || !self.discard_stock_backup(agent, b, &path)? {
                    notice(agent, &path, Notice::Retained);
                }
            }
            Ok(())
        })();
        outcome.and(retained)
    }

    fn publish(&self, agent: Agent, b: &Bundle, install: bool) -> Result<(), SkillsError> {
        let dest = self.path(agent, b);
        let old = if exists(&dest)? {
            Some(owned(&dest, &dest, agent, b)?)
        } else {
            None
        };
        if install && old.as_ref().is_some_and(|m| m.revision == b.revision())
            || !install && old.is_none()
        {
            return Ok(());
        }
        let root = self.home.join(".azami-skill-backups");
        self.validate_path(&root)?;
        fs::create_dir_all(&root).map_err(|e| io_error(&root, e))?;
        let guard = ParentGuard::capture(self, &self.root(agent))?;
        let backup_guard = ParentGuard::capture(self, &root)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| SkillsError::Recovery(root.clone()))?
            .as_millis();
        // Keep immediately so abrupt interruption preserves staged files.
        let work = tempfile::Builder::new()
            .prefix(&format!("{}unix-ms-{stamp}-", b.backup_prefix(agent)))
            .tempdir_in(&root)
            .map_err(|e| io_error(&root, e))?
            .keep();
        backup_guard.check(self)?;
        let work_guard = ParentGuard::capture(self, &work)?;
        let result = (|| {
            checkpoint("work-created", &work)?;
            let new = work.join("new");
            if install {
                fs::create_dir(&new).map_err(|e| io_error(&new, e))?;
                checkpoint("new-created", &work)?;
                for (name, content) in b.files() {
                    let path = new.join(name);
                    fs::create_dir_all(path.parent().expect("asset parent"))
                        .map_err(|e| io_error(&path, e))?;
                    write_new(&path, content.as_bytes())?;
                    checkpoint(name, &work)?;
                }
                let manifest = Manifest {
                    schema: 1,
                    agent,
                    skill: b.name.into(),
                    plugin: b.plugin.map(str::to_owned),
                    destination: dest.clone(),
                    version: env!("CARGO_PKG_VERSION").into(),
                    revision: b.revision(),
                    files: b
                        .files()
                        .into_iter()
                        .map(|(p, c)| (p.into(), hash(c.as_bytes())))
                        .collect(),
                };
                write_new(
                    &new.join(MANIFEST),
                    &serde_json::to_vec(&manifest).expect("manifest serializes"),
                )?;
                checkpoint("manifest-written", &work)?;
            }
            if old.is_some() {
                owned(&dest, &dest, agent, b)?;
                checkpoint("before-retain", &work)?;
                guard.check(self)?;
                work_guard.check(self)?;
                fs::rename(&dest, work.join("previous")).map_err(|e| io_error(&work, e))?;
                checkpoint("retained", &work)?;
            }
            if install {
                guard.check(self)?;
                work_guard.check(self)?;
                if exists(&dest)? {
                    return Err(SkillsError::Conflict(dest));
                }
                fs::rename(&new, &dest).map_err(|e| io_error(&work, e))?;
                checkpoint("published", &work)?;
            }
            Ok(())
        })();
        // remove_dir removes only empty directories, including on error paths.
        // Never recurse into an operation that still has staged or retained files.
        let cleanup = work_guard
            .check(self)
            .and_then(|()| match fs::remove_dir(&work) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
                Err(e) => Err(io_error(&work, e)),
            });
        result.and(cleanup)
    }
}
fn side(dest: &Path, kind: &str) -> PathBuf {
    dest.with_file_name(format!(
        ".{}.azami-{kind}",
        dest.file_name().expect("skill name").to_string_lossy()
    ))
}
fn exists(path: &Path) -> Result<bool, SkillsError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_error(path, e)),
    }
}
fn regular(path: &Path) -> Result<(), SkillsError> {
    let m = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
    if !m.is_file() || m.file_type().is_symlink() {
        return Err(SkillsError::Conflict(path.into()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return Err(SkillsError::Conflict(path.into()));
        }
    }
    Ok(())
}
fn read_regular_optional(path: &Path) -> Result<Option<Vec<u8>>, SkillsError> {
    if !exists(path)? {
        return Ok(None);
    }
    regular(path)?;
    fs::read(path).map(Some).map_err(|e| io_error(path, e))
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), SkillsError> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| io_error(path, e))?;
    f.write_all(bytes).map_err(|e| io_error(path, e))?;
    f.sync_all().map_err(|e| io_error(path, e))
}
fn owned(path: &Path, dest: &Path, agent: Agent, b: &Bundle) -> Result<Manifest, SkillsError> {
    let conflict = || SkillsError::Conflict(path.into());
    let meta = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(conflict());
    }
    let bytes = read_regular_optional(&path.join(MANIFEST))?.ok_or_else(conflict)?;
    let m: Manifest = serde_json::from_slice(&bytes).map_err(|_| conflict())?;
    if m.schema != 1
        || m.agent != agent
        || m.skill != b.name
        || m.plugin.as_deref() != b.plugin
        || m.destination != dest
        || m.files.len() != 2
        || !m.files.contains_key("SKILL.md")
        || !m.files.contains_key("agents/openai.yaml")
    {
        return Err(conflict());
    }
    let expected = ["SKILL.md", "agents", MANIFEST];
    for entry in fs::read_dir(path).map_err(|e| io_error(path, e))? {
        let entry = entry.map_err(|e| io_error(path, e))?;
        if !expected.iter().any(|n| entry.file_name() == *n) {
            return Err(conflict());
        }
    }
    let agents = path.join("agents");
    let metadata = fs::symlink_metadata(&agents).map_err(|e| io_error(&agents, e))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(conflict());
    }
    let children = fs::read_dir(&agents)
        .map_err(|e| io_error(&agents, e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| io_error(&agents, e))?;
    if children.len() != 1 || children[0].file_name() != "openai.yaml" {
        return Err(conflict());
    }
    for (file, digest) in &m.files {
        let file = path.join(file);
        regular(&file)?;
        if hash(&fs::read(&file).map_err(|e| io_error(&file, e))?) != *digest {
            return Err(conflict());
        }
    }
    Ok(m)
}
// Pin each existing parent directory. Recheck before mutation; a replacement
// must not redirect recovery to a different provider tree.
struct ParentGuard {
    paths: Vec<(PathBuf, std::fs::Metadata)>,
}
impl ParentGuard {
    fn capture(context: &Context, root: &Path) -> Result<Self, SkillsError> {
        context.validate_path(root)?;
        let mut paths = Vec::new();
        for path in root
            .ancestors()
            .take_while(|p| p.starts_with(&context.home))
        {
            paths.push((
                path.into(),
                fs::symlink_metadata(path).map_err(|e| io_error(path, e))?,
            ));
        }
        Ok(Self { paths })
    }
    fn check(&self, context: &Context) -> Result<(), SkillsError> {
        for (path, before) in &self.paths {
            context.validate_path(path)?;
            let now = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if (before.dev(), before.ino()) != (now.dev(), now.ino()) {
                    return Err(SkillsError::Recovery(path.clone()));
                }
            }
            #[cfg(not(unix))]
            if before.created().ok() != now.created().ok() {
                return Err(SkillsError::Recovery(path.clone()));
            }
        }
        Ok(())
    }
}
#[cfg(not(test))]
fn checkpoint(_: &str, _: &Path) -> Result<(), SkillsError> {
    Ok(())
}
#[cfg(test)]
type Checkpoint = Box<dyn FnMut(&str, &Path) -> Result<(), SkillsError>>;
#[cfg(test)]
thread_local! { pub(super) static CHECKPOINT: std::cell::RefCell<Option<Checkpoint>> = std::cell::RefCell::new(None); }
#[cfg(test)]
fn checkpoint(name: &str, path: &Path) -> Result<(), SkillsError> {
    CHECKPOINT.with(|hook| match hook.borrow_mut().as_mut() {
        Some(hook) => hook(name, path),
        None => Ok(()),
    })
}

// A forked process can briefly retain the open file description before exec.
// Releasing only our descriptor would leave its advisory lock held meanwhile.
struct InstallationLock(fs::File);

impl Drop for InstallationLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    #[test]
    fn release_unlocks_even_while_a_duplicate_descriptor_survives() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("installation.lock");
        let file = fs::File::create(&path).unwrap();
        file.lock().unwrap();
        let inherited = file.try_clone().unwrap();
        let owner = InstallationLock(file);
        let contender = fs::OpenOptions::new().write(true).open(&path).unwrap();
        assert!(contender.try_lock().is_err());
        drop(owner);
        contender
            .try_lock()
            .expect("retained descriptors must not retain operation ownership");
        contender.unlock().unwrap();
        drop(inherited);
    }
}
