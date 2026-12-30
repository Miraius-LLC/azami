//! Installation and removal of Azami delivery receipt hooks.

use std::{
    ffi::OsString,
    fs::{File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) mod antigravity;

use azami_i18n::MessageValue;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    Failure, HOOK_RECEIPT_COMMAND, HookAgent as Agent, Language, SuccessReport, catalog,
    quote_shell_word, write_json,
};

/// Hook sources that can confirm an owned conversation at launch.
pub const CLAUDE_LAUNCH_START_MATCHER: &str = "startup|resume";

pub(crate) enum ClaudeSessionStart {
    Launch,
    Fork,
    Clear,
}

pub(crate) fn claude_session_start(event: &crate::HookInput) -> Option<ClaudeSessionStart> {
    if event.hook_event_name != "SessionStart" || event.session_id.trim().is_empty() {
        return None;
    }
    match event.fields.get("source")?.as_str()? {
        "startup" | "resume" => Some(ClaudeSessionStart::Launch),
        "fork" => Some(ClaudeSessionStart::Fork),
        "clear" => Some(ClaudeSessionStart::Clear),
        _ => None,
    }
}

/// Read a launch or resume report. The caller must still verify its live launch.
pub fn read_claude_launch_start(input: impl Read) -> Option<String> {
    let event = serde_json::from_reader(std::io::BufReader::new(input)).ok()?;
    matches!(
        claude_session_start(&event),
        Some(ClaudeSessionStart::Launch)
    )
    .then_some(event.session_id)
}

const LEGACY_COMMAND: &str = "azami hook-receipt";
const COMMAND_TAIL: &str = " hook-receipt >/dev/null 2>&1 || :";
const OWNERSHIP_MARKER: &str = " # azami-delivery-receipt:v1";

struct ReleaseExecutable<'a> {
    homebrew_prefix: &'a str,
    version: &'a str,
    size: u64,
    sha256: &'a str,
}

// Hashes of the extracted azami executable, not the archive. The v0.0.2
// macOS and Linux archives were verified against the official release workflow
// attestation before extraction: https://github.com/Miraius-LLC/azami/releases/tag/v0.0.2
const RELEASE_EXECUTABLES: &[ReleaseExecutable<'static>] = &[
    ReleaseExecutable {
        homebrew_prefix: "/opt/homebrew",
        version: "0.0.2",
        size: 19_548_528,
        sha256: "82bac67de8bd598869d2290e0b63366716eca6335e6095450aee0d7a0f55ef07",
    },
    ReleaseExecutable {
        homebrew_prefix: "/home/linuxbrew/.linuxbrew",
        version: "0.0.2",
        size: 23_793_216,
        sha256: "acca8b36e3de7ceaaf136e4e72c06896e95cece021a30f1338ca5930e146b656",
    },
];

fn matches_homebrew_release(path: &Path, release: &ReleaseExecutable<'_>) -> Option<()> {
    let prefix = Path::new(release.homebrew_prefix);
    // Check the recorded path before resolving links. A user-managed alias
    // can resolve to the same keg without being Homebrew's public entry.
    if path.as_os_str() != prefix.join("bin/azami").as_os_str() {
        return None;
    }
    let keg_entry = prefix
        .canonicalize()
        .ok()?
        .join("Cellar/azami")
        .join(release.version)
        .join("bin/azami");
    if path.canonicalize().ok()? != keg_entry {
        return None;
    }
    let metadata = keg_entry.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() != release.size {
        return None;
    }
    let file = File::open(keg_entry).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() != release.size {
        return None;
    }
    verify_release_contents(file, release)
}

fn verify_release_contents(file: impl Read, release: &ReleaseExecutable<'_>) -> Option<()> {
    let mut hash = Sha256::new();
    // The extra byte detects a file that grew during the read.
    let limit = release.size.checked_add(1)?;
    let mut reader = file.take(limit);
    let mut buffer = [0; 8192];
    loop {
        let count = match reader.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result.ok()?,
        };
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    (limit - reader.limit() == release.size && digest_hex(&hash.finalize()) == release.sha256)
        .then_some(())
}

fn digest_hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

pub(super) fn receipt_hook_command(executable: &Path) -> Result<String, Failure> {
    let executable = quote_path(executable)?;
    // Use an absolute path and keep the provider running if Azami cannot start.
    Ok(format!(
        "{executable} {HOOK_RECEIPT_COMMAND} >/dev/null 2>&1 || :{OWNERSHIP_MARKER}"
    ))
}

fn codex_hook_command(executable: &Path, socket: &Path, home: &Path) -> Result<String, Failure> {
    let executable = quote_path(executable)?;
    let socket = quote_path(socket)?;
    let home = quote_path(home)?;
    Ok(format!(
        "{executable} {HOOK_RECEIPT_COMMAND} --worker-socket {socket} --codex-home {home} >/dev/null 2>&1 || :{OWNERSHIP_MARKER}"
    ))
}

fn quote_path(path: &Path) -> Result<String, Failure> {
    let path = path.to_str().ok_or(Failure::HookInstallFailed)?;
    Ok(quote_shell_word(path))
}

fn read_quoted_path(input: &str) -> Option<(PathBuf, &str)> {
    let mut remaining = input.strip_prefix('\'')?;
    let mut path = String::new();
    loop {
        let (part, tail) = remaining.split_once('\'')?;
        path.push_str(part);
        if let Some(rest) = tail.strip_prefix("\\''") {
            path.push('\'');
            remaining = rest;
        } else {
            let path = PathBuf::from(path);
            return path.is_absolute().then_some((path, tail));
        }
    }
}

fn is_codex_hook_command(command: &str) -> bool {
    let Some((executable, tail)) = read_quoted_path(command) else {
        return false;
    };
    let Some(socket_arg) = tail.strip_prefix(" hook-receipt --worker-socket ") else {
        return false;
    };
    let Some((socket, tail)) = read_quoted_path(socket_arg) else {
        return false;
    };
    let Some(home_arg) = tail.strip_prefix(" --codex-home ") else {
        return false;
    };
    read_quoted_path(home_arg).is_some_and(|(_, tail)| {
        executable.file_name().is_some()
            && socket.file_name().is_some()
            && tail == " >/dev/null 2>&1 || :"
    })
}

fn stable_homebrew_executable(executable: &Path) -> Option<PathBuf> {
    // Linux resolves the launcher symlink to the keg. Recover the public link
    // from that installation's layout and verify where it points.
    if !executable.ends_with("bin/azami") {
        return None;
    }
    let keg = executable.parent()?.parent()?;
    let formula = keg.parent()?;
    let cellar = formula.parent()?;
    if formula.file_name()? != "azami" || cellar.file_name()? != "Cellar" {
        return None;
    }
    let launcher = cellar.parent()?.join("bin/azami");
    if !std::fs::symlink_metadata(&launcher).ok()?.is_symlink()
        || launcher.canonicalize().ok()? != executable.canonicalize().ok()?
    {
        return None;
    }
    Some(launcher)
}

fn verified_invoked_entry(invoked: &Path, executable: &Path) -> Option<PathBuf> {
    let entry = if invoked.components().count() == 1 && !invoked.is_absolute() {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|base| base.join(invoked))
            .find(|path| path.is_file())?
    } else {
        invoked.to_owned()
    };
    let entry = std::path::absolute(entry).ok()?;
    (entry.canonicalize().ok()? == executable.canonicalize().ok()?).then_some(entry)
}

#[derive(Debug, thiserror::Error)]
#[error("invalid or ambiguous receipt hook settings")]
struct InvalidSettings;

#[derive(Debug, PartialEq, Eq)]
enum HookOwnership {
    Managed,
    UnverifiedLegacy,
    Unrelated,
}

fn hook_ownership(
    command: &str,
    expected: &str,
    executable: Option<&Path>,
    releases: &[ReleaseExecutable<'_>],
) -> Result<HookOwnership, InvalidSettings> {
    if command == LEGACY_COMMAND || command == expected {
        return Ok(HookOwnership::Managed);
    }
    let marked = command.strip_suffix(OWNERSHIP_MARKER);
    let candidate = marked.unwrap_or(command);
    if let Some((path, tail)) = read_quoted_path(candidate)
        && (tail == COMMAND_TAIL || is_codex_hook_command(candidate))
    {
        if let Some((entry, expected_tail)) = read_quoted_path(expected)
            && let Ok(quoted) = quote_path(&path)
        {
            let generic = format!("{quoted}{COMMAND_TAIL}");
            let routed = format!("{quoted}{expected_tail}");
            let exact_generated_shape =
                candidate == generic || (marked.is_some() && command == routed);
            // A prior release needs both its package-managed entry and its
            // verified bytes. A copied binary or alias is not evidence of
            // where Azami originally wrote the hook.
            if exact_generated_shape
                && (path == entry
                    || executable == Some(path.as_path())
                    || (marked.is_some()
                        && releases
                            .iter()
                            .any(|release| matches_homebrew_release(&path, release).is_some())))
            {
                return Ok(HookOwnership::Managed);
            }
        }
        return Ok(HookOwnership::UnverifiedLegacy);
    }
    if marked.is_some()
        || command
            .strip_prefix(LEGACY_COMMAND)
            .is_some_and(|tail| tail.starts_with(char::is_whitespace))
    {
        return Err(InvalidSettings);
    }
    Ok(HookOwnership::Unrelated)
}

#[derive(Clone, Copy)]
enum Action<'a> {
    Install(&'a str),
    Uninstall(&'a str),
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsFailure {
    #[error("invalid JSON at line {line}, column {column}")]
    Json { line: usize, column: usize },
    #[error("unsupported settings structure")]
    Structure,
    #[error("permission denied")]
    Permission,
    #[error("settings could not be read")]
    Read(#[source] io::Error),
    #[error("settings could not be written: {0}")]
    WriteIo(#[source] io::Error),
    #[error("settings could not be written")]
    Write,
    #[error("settings lock is held")]
    Locked,
    #[error("settings changed during the edit")]
    Changed,
}

impl SettingsFailure {
    pub(super) fn message_key(&self) -> &'static str {
        match self {
            Self::Json { .. } => "cli-error-hook-json",
            Self::Structure => "cli-error-hook-structure",
            Self::Permission => "cli-error-hook-permission",
            Self::Read(_) => "cli-error-hook-read",
            Self::Write | Self::WriteIo(_) => "cli-error-hook-write",
            Self::Locked => "cli-error-hook-locked",
            Self::Changed => "cli-error-hook-changed",
        }
    }
}

impl Action<'_> {
    fn failure(self, partial: bool) -> Failure {
        match (self, partial) {
            (Self::Install(_), false) => Failure::HookInstallFailed,
            (Self::Install(_), true) => Failure::CodexHookInstallFailedAfterClaude,
            (Self::Uninstall(_), false) => Failure::HookUninstallFailed,
            (Self::Uninstall(_), true) => Failure::CodexHookUninstallFailedAfterClaude,
        }
    }

    fn settings_failure(self, agent: Agent, cause: SettingsFailure, partial: bool) -> Failure {
        let failure = match (&cause, self, partial) {
            (SettingsFailure::Locked | SettingsFailure::Changed, Self::Install(_), false) => {
                Failure::HookInstallConflict
            }
            (SettingsFailure::Locked | SettingsFailure::Changed, Self::Install(_), true) => {
                Failure::CodexHookInstallConflictAfterClaude
            }
            (SettingsFailure::Locked | SettingsFailure::Changed, Self::Uninstall(_), false) => {
                Failure::HookUninstallConflict
            }
            (SettingsFailure::Locked | SettingsFailure::Changed, Self::Uninstall(_), true) => {
                Failure::CodexHookUninstallConflictAfterClaude
            }
            _ => self.failure(partial),
        };
        Failure::HookSettings {
            failure: Box::new(failure),
            provider: match agent {
                Agent::Claude => "Claude Code settings.json",
                Agent::Codex => "Codex hooks.json",
                Agent::Agy => "Antigravity CLI",
            },
            cause,
            partial,
        }
    }
}

#[derive(Default)]
struct SettingsEdit {
    replacement: Option<Value>,
    unverified_legacy: bool,
}

#[derive(Debug, thiserror::Error)]
enum EditError {
    #[error(transparent)]
    Invalid(#[from] InvalidSettings),
    #[error("the existing receipt hook cannot be verified")]
    OwnershipConflict,
}

fn edit(
    agent: Agent,
    mut settings: Value,
    action: Action<'_>,
    executable: Option<&Path>,
    releases: &[ReleaseExecutable<'_>],
) -> Result<SettingsEdit, EditError> {
    let settings_object = settings.as_object_mut().ok_or(InvalidSettings)?;
    if matches!(action, Action::Install(_)) {
        settings_object.entry("hooks").or_insert_with(|| json!({}));
    }
    let Some(hooks) = settings_object.get_mut("hooks") else {
        return Ok(SettingsEdit::default());
    };
    let hooks = hooks.as_object_mut().ok_or(InvalidSettings)?;
    let mut changed = false;
    let mut unverified_legacy = false;
    for (event, matcher) in [
        ("UserPromptSubmit", None),
        ("SessionStart", Some("clear")),
        ("SessionEnd", Some("clear")),
        ("SessionStart", Some("startup|resume|fork")),
    ] {
        if matcher.is_some() && agent != Agent::Claude {
            continue;
        }
        let status = edit_event(hooks, event, matcher, action, executable, releases)?;
        changed |= status.0;
        unverified_legacy |= status.1;
    }
    if changed && hooks.is_empty() {
        settings_object.remove("hooks");
    }
    Ok(SettingsEdit {
        replacement: changed.then_some(settings),
        unverified_legacy,
    })
}

fn edit_event(
    hooks: &mut serde_json::Map<String, Value>,
    event: &str,
    matcher: Option<&str>,
    action: Action<'_>,
    executable: Option<&Path>,
    releases: &[ReleaseExecutable<'_>],
) -> Result<(bool, bool), EditError> {
    if matches!(action, Action::Install(_)) {
        hooks.entry(event).or_insert_with(|| json!([]));
    }
    let Some(groups) = hooks.get_mut(event) else {
        return Ok((false, false));
    };
    let groups = groups.as_array_mut().ok_or(InvalidSettings)?;
    let mut changed = false;
    let mut installed = false;
    let mut unverified_legacy = false;
    let mut retained = Vec::with_capacity(groups.len());
    for mut group in std::mem::take(groups) {
        let group_object = group.as_object_mut().ok_or(InvalidSettings)?;
        let actual = group_object.get("matcher").and_then(Value::as_str);
        let matches_event = match matcher {
            Some(expected) => actual == Some(expected),
            None => !group_object.contains_key("matcher") || matches!(actual, Some("" | "*")),
        };
        if matcher.is_some() && !matches_event {
            retained.push(group);
            continue;
        }
        let can_prune = group_object
            .keys()
            .all(|key| matches!(key.as_str(), "hooks" | "matcher"));
        let handlers = group_object
            .get_mut("hooks")
            .and_then(Value::as_array_mut)
            .ok_or(InvalidSettings)?;
        let mut removed = false;
        let mut kept = Vec::with_capacity(handlers.len());
        for mut handler in std::mem::take(handlers) {
            let handler_type = handler
                .get("type")
                .and_then(Value::as_str)
                .ok_or(InvalidSettings)?;
            let expected = match action {
                Action::Install(command) | Action::Uninstall(command) => command,
            };
            if handler_type != "command"
                && matches!(action, Action::Install(_))
                && handler
                    .get("command")
                    .and_then(Value::as_str)
                    .is_some_and(|command| command.ends_with(OWNERSHIP_MARKER))
            {
                return Err(EditError::OwnershipConflict);
            }
            if handler_type == "command" {
                let text = handler
                    .get("command")
                    .and_then(Value::as_str)
                    .ok_or(InvalidSettings)?;
                let ownership = match hook_ownership(text, expected, executable, releases) {
                    Err(_) if matches!(action, Action::Install(_)) => {
                        return Err(EditError::OwnershipConflict);
                    }
                    ownership => ownership?,
                };
                if ownership == HookOwnership::UnverifiedLegacy {
                    if matches!(action, Action::Install(_)) {
                        return Err(EditError::OwnershipConflict);
                    }
                    unverified_legacy = true;
                }
                if ownership == HookOwnership::Managed {
                    match action {
                        Action::Install(replacement) => {
                            // Even individually recognized entries may have different
                            // placement or routing. Leave duplicate entries for review.
                            if !matches_event
                                || installed
                                || handler.as_object().is_some_and(|fields| {
                                    fields.keys().any(|key| {
                                        !matches!(key.as_str(), "command" | "type" | "timeout")
                                    }) || fields
                                        .get("timeout")
                                        .is_some_and(|timeout| timeout.as_u64() != Some(1))
                                })
                            {
                                return Err(EditError::OwnershipConflict);
                            }
                            installed = true;
                            if text != replacement {
                                handler["command"] = json!(replacement);
                                changed = true;
                            }
                        }
                        Action::Uninstall(_) => {
                            removed = true;
                            changed = true;
                            continue;
                        }
                    }
                }
            }
            kept.push(handler);
        }
        *handlers = kept;
        if !(removed && handlers.is_empty() && can_prune) {
            retained.push(group);
        }
    }
    *groups = retained;
    match action {
        Action::Install(command) if !installed => {
            let mut group = json!({
                "hooks": [{"type": "command", "command": command, "timeout": 1}]
            });
            if let Some(matcher) = matcher {
                group["matcher"] = json!(matcher);
            }
            groups.push(group);
            changed = true;
        }
        Action::Uninstall(_) if changed && groups.is_empty() => {
            hooks.remove(event);
        }
        _ => {}
    }
    Ok((changed, unverified_legacy))
}

fn read_settings(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => std::fs::read(path).map(Some),
        Ok(_) => Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

struct Change {
    original: Option<Vec<u8>>,
    replacement: Vec<u8>,
}

/// Hook settings outcomes and settings with preserved legacy hooks.
#[derive(Debug, Default)]
pub struct HookSettingsResult {
    unverified_legacy: Vec<PathBuf>,
    installed: Vec<(PathBuf, bool)>,
    uninstalled: Vec<(&'static str, PathBuf, bool)>,
    agy_settings_removed: bool,
}

impl HookSettingsResult {
    /// Describe updates and already configured settings after installation.
    ///
    /// # Errors
    /// Returns an error if the result cannot be written.
    pub fn write_install_status(
        &self,
        mut output: impl Write,
        language: Language,
    ) -> io::Result<()> {
        for (path, changed) in &self.installed {
            let key = if *changed {
                "cli-hook-settings-updated"
            } else {
                "cli-hook-settings-current"
            };
            let path = crate::formation::escape_terminal_text(&path.to_string_lossy(), false);
            let message =
                crate::diagnostics::render(language, key, &[("path", MessageValue::Text(&path))]);
            writeln!(output, "{message}")?;
        }
        Ok(())
    }

    /// Write localized removal outcomes and guidance, or a JSON success record.
    ///
    /// # Errors
    /// Returns an error if the command result cannot be written.
    pub fn write(&self, mut output: impl Write, json: bool, language: Language) -> io::Result<()> {
        if json {
            let result =
                (!self.unverified_legacy.is_empty() || !self.installed.is_empty()).then(|| {
                    let warnings: Vec<_> = self
                        .unverified_legacy
                        .iter()
                        .map(|path| {
                            json!({
                                "code": "unverified_legacy_receipt_hook",
                                "settings_file": path.to_string_lossy(),
                                "message": legacy_hook_warning(Language::English, path),
                            })
                        })
                        .collect();
                    let mut result = json!({ "warnings": warnings });
                    if !self.installed.is_empty() {
                        result["settings"] = json!(self.installed.iter().map(|(path, changed)| {
                        json!({"settings_file": path.to_string_lossy(), "changed": changed})
                    }).collect::<Vec<_>>());
                    }
                    result
                });
            return write_json(output, &SuccessReport { result });
        }
        if self.uninstalled.is_empty() {
            for path in &self.unverified_legacy {
                writeln!(output, "{}", legacy_hook_warning(language, path))?;
            }
        } else {
            for (provider, path, removed) in &self.uninstalled {
                let key = if *removed {
                    "cli-hook-settings-removed"
                } else {
                    "cli-hook-settings-absent"
                };
                let message = crate::diagnostics::render(
                    language,
                    key,
                    &[("provider", MessageValue::Text(provider))],
                );
                if self.unverified_legacy.contains(path) {
                    writeln!(output, "{message} {}", legacy_hook_warning(language, path))?;
                } else {
                    writeln!(output, "{message}")?;
                }
            }
        }
        if self.agy_settings_removed {
            writeln!(
                output,
                "{}",
                crate::diagnostics::render(language, "cli-hook-agy-settings-removed", &[])
            )?;
        }
        Ok(())
    }
}

fn legacy_hook_warning(language: Language, path: &Path) -> String {
    let path = format!("{path:?}");
    let values = [("path", MessageValue::Text(&path))];
    let render = |language| {
        catalog::cached_product_catalog(language)?
            .render("cli-warning-unverified-legacy-receipt-hook", &values)
            .ok()
    };
    render(language)
        .or_else(|| render(Language::English))
        .unwrap_or_else(|| format!("Unverified legacy receipt hook kept in {path}."))
}

fn load_settings(
    path: &Path,
    failure: impl Fn(SettingsFailure) -> Failure,
) -> Result<(Option<Vec<u8>>, Value), Failure> {
    let original = read_settings(path).map_err(|error| {
        failure(if error.kind() == io::ErrorKind::PermissionDenied {
            SettingsFailure::Permission
        } else {
            SettingsFailure::Read(error)
        })
    })?;
    let settings = match &original {
        Some(bytes) => serde_json::from_slice(bytes).map_err(|error| {
            failure(SettingsFailure::Json {
                line: error.line(),
                column: error.column(),
            })
        })?,
        None => json!({}),
    };
    Ok((original, settings))
}

pub(super) fn inspect_agent_settings(agent: Agent) -> Result<(), Failure> {
    if agent == Agent::Agy {
        return antigravity::inspect_hooks();
    }
    let path = provider_path(agent).ok_or(Failure::HookInstallFailed)?;
    let failure = |cause| Action::Install("").settings_failure(agent, cause, false);
    let (_, settings) = load_settings(&path, failure)?;
    if !settings.is_object() {
        return Err(failure(SettingsFailure::Structure));
    }
    Ok(())
}

fn prepare(
    path: &Path,
    agent: Agent,
    action: Action<'_>,
    executable: Option<&Path>,
    result: &mut HookSettingsResult,
) -> Result<Option<Change>, Failure> {
    let failure = |cause| action.settings_failure(agent, cause, false);
    let (original, settings) = load_settings(path, failure)?;
    if original.is_none() && matches!(action, Action::Uninstall(_)) {
        return Ok(None);
    }
    let edit =
        edit(agent, settings, action, executable, RELEASE_EXECUTABLES).map_err(
            |error| match error {
                EditError::Invalid(_) => failure(SettingsFailure::Structure),
                EditError::OwnershipConflict => Failure::HookOwnershipConflict {
                    path: format!("{path:?}"),
                },
            },
        )?;
    if edit.unverified_legacy {
        result.unverified_legacy.push(path.to_owned());
    }
    let Some(settings) = edit.replacement else {
        return Ok(None);
    };
    let mut replacement =
        serde_json::to_vec_pretty(&settings).map_err(|_| failure(SettingsFailure::Write))?;
    replacement.push(b'\n');
    Ok(Some(Change {
        original,
        replacement,
    }))
}

#[derive(Debug, thiserror::Error)]
enum PublishError {
    #[error("hook settings changed during the edit")]
    Conflict,
    #[error("another writer holds the settings lock")]
    Locked,
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<PublishError> for SettingsFailure {
    fn from(error: PublishError) -> Self {
        match error {
            PublishError::Conflict => Self::Changed,
            PublishError::Locked => Self::Locked,
            PublishError::Io(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                Self::Permission
            }
            PublishError::Io(error) => Self::WriteIo(error),
        }
    }
}

fn lock_settings(path: &Path) -> Result<File, PublishError> {
    let mut name = OsString::from(".azami-");
    name.push(
        path.file_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?,
    );
    name.push(".lock");
    // Keep the sidecar inode stable when the settings file is replaced.
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let lock_path = path.with_file_name(name);
    let lock_error =
        |error: io::Error| io::Error::new(error.kind(), format!("{lock_path:?}: {error}"));
    let lock = options.open(&lock_path).map_err(lock_error)?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(PublishError::Locked),
        Err(TryLockError::Error(error)) => Err(lock_error(error).into()),
    }
}

fn persist(path: &Path, change: &Change) -> Result<(), PublishError> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    std::fs::create_dir_all(parent)?;
    let _lock = lock_settings(path)?;
    persist_locked(path, change)
}

fn persist_locked(path: &Path, change: &Change) -> Result<(), PublishError> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    pending.write_all(&change.replacement)?;
    if change.original.is_some() {
        let metadata = std::fs::symlink_metadata(path).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                PublishError::Conflict
            } else {
                error.into()
            }
        })?;
        pending.as_file().set_permissions(metadata.permissions())?;
    }
    pending.as_file().sync_all()?;
    if read_settings(path)? != change.original {
        return Err(PublishError::Conflict);
    }
    if change.original.is_some() {
        pending.persist(path).map_err(|failure| failure.error)?;
    } else {
        pending.persist_noclobber(path).map_err(|failure| {
            if failure.error.kind() == io::ErrorKind::AlreadyExists {
                PublishError::Conflict
            } else {
                failure.error.into()
            }
        })?;
    }
    Ok(())
}

fn apply_to_files(
    claude: &Path,
    codex: &Path,
    [claude_action, codex_action]: [Action<'_>; 2],
    executable: Option<&Path>,
    mut publish: impl FnMut(&Path, &Change) -> Result<(), PublishError>,
) -> Result<HookSettingsResult, Failure> {
    let mut result = HookSettingsResult::default();
    let claude_change = prepare(
        claude,
        Agent::Claude,
        claude_action,
        executable,
        &mut result,
    )?;
    let codex_change = prepare(codex, Agent::Codex, codex_action, executable, &mut result)?;
    if let Some(change) = &claude_change {
        publish(claude, change)
            .map_err(|error| claude_action.settings_failure(Agent::Claude, error.into(), false))?;
    }
    if let Some(change) = &codex_change {
        publish(codex, change).map_err(|error| {
            codex_action.settings_failure(Agent::Codex, error.into(), claude_change.is_some())
        })?;
    }
    for (provider, path, action, changed) in [
        (
            "Claude Code",
            claude,
            claude_action,
            claude_change.is_some(),
        ),
        ("Codex", codex, codex_action, codex_change.is_some()),
    ] {
        match action {
            Action::Install(_) => result.installed.push((path.to_owned(), changed)),
            Action::Uninstall(_) => result
                .uninstalled
                .push((provider, path.to_owned(), changed)),
        }
    }
    Ok(result)
}

pub(super) fn provider_path(agent: Agent) -> Option<PathBuf> {
    let (variable, directory, file) = match agent {
        Agent::Claude => ("CLAUDE_CONFIG_DIR", ".claude", "settings.json"),
        Agent::Codex => ("CODEX_HOME", ".codex", "hooks.json"),
        Agent::Agy => return antigravity::hook_path(),
    };
    std::env::var_os(variable)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(directory)))
        .filter(|path| path.is_absolute())
        .map(|path| path.join(file))
}

fn hook_executable() -> io::Result<(PathBuf, Option<PathBuf>)> {
    let executable = std::env::current_exe()?;
    let legacy = executable.canonicalize().ok();
    let entry = stable_homebrew_executable(&executable)
        .or_else(|| {
            let invoked = std::env::args_os().next()?;
            verified_invoked_entry(Path::new(&invoked), &executable)
        })
        .unwrap_or(executable);
    Ok((entry, legacy))
}

pub(super) fn provider_hook_status(
    agent: Agent,
    path: &Path,
    codex_socket: Option<&Path>,
) -> &'static str {
    if agent == Agent::Agy {
        return antigravity::hook_status(path);
    }
    let probe = || {
        let Some(bytes) = read_settings(path).ok()? else {
            return Some("not_configured");
        };
        let settings: Value = serde_json::from_slice(&bytes).ok()?;
        let (executable, legacy) = hook_executable().ok()?;
        let expected = match (agent, codex_socket) {
            (Agent::Codex, Some(socket)) => codex_hook_command(&executable, socket, path.parent()?),
            _ => receipt_hook_command(&executable),
        }
        .ok()?;
        let inspect = |settings, action| {
            edit(
                agent,
                settings,
                action,
                legacy.as_deref(),
                RELEASE_EXECUTABLES,
            )
        };
        let installed = inspect(settings.clone(), Action::Install(&expected)).ok()?;
        if installed.replacement.is_none() {
            return Some("configured");
        }
        let existing = inspect(settings, Action::Uninstall(&expected)).ok()?;
        Some(if existing.replacement.is_some() {
            "needs_update"
        } else {
            "not_configured"
        })
    };
    probe().unwrap_or("unavailable")
}

pub(super) fn apply_agent_hooks(
    codex_socket: Option<&Path>,
    install: bool,
    agent: Option<Agent>,
) -> Result<HookSettingsResult, Failure> {
    let failure = || {
        if install {
            Failure::HookInstallFailed
        } else {
            Failure::HookUninstallFailed
        }
    };
    let (executable, legacy_executable) = hook_executable().map_err(|_| failure())?;
    let command = receipt_hook_command(&executable).map_err(|_| failure())?;
    let codex_command = |path: &Path| match codex_socket {
        Some(socket) => codex_hook_command(&executable, socket, path.parent().ok_or_else(failure)?),
        None => Ok(command.clone()),
    };
    let action = if install {
        Action::Install
    } else {
        Action::Uninstall
    };
    if agent == Some(Agent::Agy) {
        return antigravity::install_hooks();
    }
    if let Some(agent) = agent {
        let path = provider_path(agent).ok_or_else(failure)?;
        let hook = match agent {
            Agent::Claude => command,
            Agent::Codex => codex_command(&path)?,
            Agent::Agy => unreachable!("Antigravity uses its own hook file"),
        };
        let action = action(&hook);
        let mut result = HookSettingsResult::default();
        let change = prepare(
            &path,
            agent,
            action,
            legacy_executable.as_deref(),
            &mut result,
        )?;
        if let Some(change) = &change {
            persist(&path, change)
                .map_err(|error| action.settings_failure(agent, error.into(), false))?;
        }
        result.installed.push((path, change.is_some()));
        return Ok(result);
    }
    let claude = provider_path(Agent::Claude).ok_or_else(failure)?;
    let codex = provider_path(Agent::Codex).ok_or_else(failure)?;
    let codex_command = codex_command(&codex)?;
    let mut result = apply_to_files(
        &claude,
        &codex,
        [action(&command), action(&codex_command)],
        legacy_executable.as_deref(),
        persist,
    )?;
    if !install {
        antigravity::uninstall(&mut result)?;
    } else if cfg!(any(target_os = "macos", target_os = "linux"))
        && crate::skills::executable_on_path(Agent::Agy.name()).is_some()
    {
        result
            .installed
            .extend(antigravity::install_hooks()?.installed);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use azami_i18n::Language;

    use super::*;

    #[test]
    fn malformed_codex_settings_name_provider_and_json_position() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("settings.json");
        let codex = directory.path().join("hooks.json");
        std::fs::write(&codex, "{\n  secret_fixture\n}").unwrap();
        let failure = apply_to_files(
            &claude,
            &codex,
            [Action::Install(LEGACY_COMMAND); 2],
            None,
            persist,
        )
        .unwrap_err();
        let report = failure.report();
        assert_eq!(report.code, "hook_install_failed");
        assert_eq!(report.next_commands, ["azami hooks install --help"]);
        assert!(report.message.contains("Codex"));
        assert!(report.message.contains("line 2"));
        assert!(!report.message.contains("secret_fixture"));
        assert!(!claude.exists());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_non_utf8_hook_path_with_the_install_failure() {
        use std::os::unix::ffi::OsStrExt as _;

        let path = Path::new(std::ffi::OsStr::from_bytes(b"/azami-\xff"));
        assert!(matches!(
            receipt_hook_command(path),
            Err(Failure::HookInstallFailed)
        ));
    }

    #[test]
    fn install_and_uninstall_migrate_only_verified_legacy_executables() {
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("Azami's binary");
        std::fs::write(&executable, "").unwrap();
        let canonical = executable.canonicalize().unwrap();
        let command = receipt_hook_command(&executable).unwrap();
        let legacy = command.strip_suffix(OWNERSHIP_MARKER).unwrap();
        let proxy = receipt_hook_command(&directory.path().join("receipt-proxy")).unwrap();
        let other = receipt_hook_command(&directory.path().join("azami")).unwrap();
        let unrelated = [
            proxy.strip_suffix(OWNERSHIP_MARKER).unwrap(),
            other.strip_suffix(OWNERSHIP_MARKER).unwrap(),
            "my-audit hook-receipt --source azami",
        ];
        let settings = |commands: &[&str]| {
            let handlers: Vec<_> = commands
                .iter()
                .map(|command| json!({"type": "command", "command": command}))
                .collect();
            json!({"hooks": {"UserPromptSubmit": [{"hooks": handlers}]}})
        };

        let installed = edit(
            Agent::Codex,
            settings(&[legacy]),
            Action::Install(&command),
            Some(&canonical),
            &[],
        )
        .unwrap();
        assert_eq!(installed.replacement, Some(settings(&[&command])));

        let mut commands = unrelated.to_vec();
        commands.push(&command);
        assert!(matches!(
            edit(
                Agent::Codex,
                settings(&commands),
                Action::Install(&command),
                Some(&canonical),
                &[],
            ),
            Err(EditError::OwnershipConflict)
        ));
        let uninstalled = edit(
            Agent::Codex,
            settings(&commands),
            Action::Uninstall(&command),
            Some(&canonical),
            &[],
        )
        .unwrap();
        assert!(uninstalled.unverified_legacy);
        assert_eq!(uninstalled.replacement, Some(settings(&unrelated)));
    }

    #[test]
    fn interrupted_release_read_preserves_the_bytes_already_hashed() {
        struct InterruptOnce(bool);
        impl Read for InterruptOnce {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                if std::mem::replace(&mut self.0, true) {
                    Ok(0)
                } else {
                    Err(io::ErrorKind::Interrupted.into())
                }
            }
        }

        let contents = b"release executable";
        let digest = digest_hex(&Sha256::digest(contents));
        let release = ReleaseExecutable {
            homebrew_prefix: "/unused",
            version: "0.0.2",
            size: contents.len() as u64,
            sha256: &digest,
        };
        let interrupted = (&contents[..7]).chain(InterruptOnce(false));
        assert_eq!(
            verify_release_contents(interrupted.chain(&contents[7..]), &release),
            Some(())
        );
    }

    #[cfg(unix)]
    #[test]
    fn retargets_v002_hooks_only_when_homebrew_entry_release_and_command_match() {
        let home = tempfile::tempdir().unwrap();
        let homebrew_prefix = home.path().join("opt/homebrew");
        let old_keg = homebrew_prefix.join("Cellar/azami/0.0.2/bin/azami");
        let old_entry = homebrew_prefix.join("bin/azami");
        let new_entry = home.path().join("home/example/.local/bin/azami");
        let prior_executable = b"fixture contents representing the published executable";
        std::fs::create_dir_all(old_keg.parent().unwrap()).unwrap();
        std::fs::create_dir_all(old_entry.parent().unwrap()).unwrap();
        std::fs::write(&old_keg, prior_executable).unwrap();
        std::os::unix::fs::symlink("../Cellar/azami/0.0.2/bin/azami", &old_entry).unwrap();
        let digest = digest_hex(&Sha256::digest(prior_executable));
        let releases = [ReleaseExecutable {
            homebrew_prefix: homebrew_prefix.to_str().unwrap(),
            version: "0.0.2",
            size: prior_executable.len() as u64,
            sha256: &digest,
        }];
        let generic = format!(
            "'{}' hook-receipt >/dev/null 2>&1 || : # azami-delivery-receipt:v1",
            old_entry.display()
        );
        let routed = format!(
            "'{}' hook-receipt --worker-socket '/tmp/azami-123-hooks/receipt.sock' --codex-home '/home/example/.codex' >/dev/null 2>&1 || : # azami-delivery-receipt:v1",
            old_entry.display()
        );
        let new_generic = receipt_hook_command(&new_entry).unwrap();
        let new_routed = codex_hook_command(
            &new_entry,
            Path::new("/tmp/azami-123-hooks/receipt.sock"),
            Path::new("/home/example/.codex"),
        )
        .unwrap();
        let settings = |command: &str| {
            json!({
                "keep": true,
                "hooks": {"UserPromptSubmit": [{"hooks": [
                    {"type": "command", "command": command, "timeout": 1}
                ]}]}
            })
        };
        for (old_command, new_command) in [(generic.as_str(), &new_generic), (&routed, &new_routed)]
        {
            let result = edit(
                Agent::Codex,
                settings(old_command),
                Action::Install(new_command),
                None,
                &releases,
            )
            .unwrap();
            assert_eq!(result.replacement, Some(settings(new_command)));
        }
        let changed_route = routed.replace("123-hooks", "456-hooks");
        assert!(matches!(
            edit(
                Agent::Codex,
                settings(&changed_route),
                Action::Install(&new_routed),
                None,
                &releases
            ),
            Err(EditError::OwnershipConflict)
        ));

        let pinned_copy = home.path().join("pinned-azami");
        let pinned_link = home.path().join("pinned-azami-link");
        std::fs::copy(&old_keg, &pinned_copy).unwrap();
        std::os::unix::fs::symlink(&old_keg, &pinned_link).unwrap();
        // All three paths have identical bytes. The two aliases and the
        // version-specific keg path are not the entry the installer records.
        for pinned in [&pinned_copy, &pinned_link, &old_keg] {
            let pinned_command = routed.replacen(
                &old_entry.display().to_string(),
                &pinned.display().to_string(),
                1,
            );
            assert!(matches!(
                edit(
                    Agent::Codex,
                    settings(&pinned_command),
                    Action::Install(&new_routed),
                    None,
                    &releases
                ),
                Err(EditError::OwnershipConflict)
            ));
        }

        // Even the official entry must lead to the expected release keg.
        std::fs::remove_file(&old_entry).unwrap();
        std::os::unix::fs::symlink(&pinned_copy, &old_entry).unwrap();
        assert!(matches!(
            edit(
                Agent::Codex,
                settings(&routed),
                Action::Install(&new_routed),
                None,
                &releases
            ),
            Err(EditError::OwnershipConflict)
        ));
        std::fs::remove_file(&old_entry).unwrap();
        std::os::unix::fs::symlink("../Cellar/azami/0.0.2/bin/azami", &old_entry).unwrap();

        let wrapper = home.path().join("wrapper");
        let mut wrapper_bytes = b"#!/bin/sh
exit 0
"
        .to_vec();
        wrapper_bytes.resize(prior_executable.len(), b' ');
        std::fs::write(&wrapper, &wrapper_bytes).unwrap();
        let wrapped = routed.replacen(
            &old_entry.display().to_string(),
            &wrapper.display().to_string(),
            1,
        );
        assert!(matches!(
            edit(
                Agent::Codex,
                settings(&wrapped),
                Action::Install(&new_routed),
                None,
                &releases
            ),
            Err(EditError::OwnershipConflict)
        ));
        std::fs::write(&old_keg, &wrapper_bytes).unwrap();
        assert!(matches!(
            edit(
                Agent::Codex,
                settings(&routed),
                Action::Install(&new_routed),
                None,
                &releases
            ),
            Err(EditError::OwnershipConflict)
        ));
    }

    #[test]
    fn routed_codex_command_requires_the_ownership_marker_and_exact_arguments() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let command = codex_hook_command(
            &root.join("Azami's binary"),
            &root.join("Worker's socket").join("receipt.sock"),
            &root.join("Codex's config"),
        )
        .unwrap();

        assert_eq!(
            hook_ownership(&command, &command, None, &[]).unwrap(),
            HookOwnership::Managed
        );
        for edited in [
            command.strip_suffix(OWNERSHIP_MARKER).unwrap().to_owned(),
            command.replace("config", "other"),
            command.replace("binary", "wrapper"),
        ] {
            assert_eq!(
                hook_ownership(&edited, &command, None, &[]).unwrap(),
                HookOwnership::UnverifiedLegacy
            );
        }
        let modified = command.replace(" >/dev/null", " --unexpected >/dev/null");
        assert!(hook_ownership(&modified, &command, None, &[]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn homebrew_launcher_must_link_to_the_running_keg() {
        use std::os::unix::fs::symlink;

        let prefix = tempfile::tempdir().unwrap();
        let first = prefix.path().join("Cellar/azami/first/bin/azami");
        let next = prefix.path().join("Cellar/azami/next/bin/azami");
        let launcher = prefix.path().join("bin/azami");
        for executable in [&first, &next, &launcher] {
            std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        }
        std::fs::write(&first, "").unwrap();
        std::fs::write(&next, "").unwrap();
        assert_eq!(stable_homebrew_executable(&first), None);

        symlink("../Cellar/azami/first/bin/azami", &launcher).unwrap();
        assert_eq!(stable_homebrew_executable(&first), Some(launcher.clone()));
        assert_eq!(stable_homebrew_executable(&launcher), None);
        assert_eq!(stable_homebrew_executable(&next), None);

        let command = receipt_hook_command(&launcher).unwrap();
        let legacy = command.strip_suffix(OWNERSHIP_MARKER).unwrap();
        assert_eq!(
            hook_ownership(legacy, &command, Some(&first.canonicalize().unwrap()), &[]).unwrap(),
            HookOwnership::Managed
        );
        assert_eq!(
            hook_ownership(
                legacy,
                &receipt_hook_command(&next).unwrap(),
                Some(&next.canonicalize().unwrap()),
                &[]
            )
            .unwrap(),
            HookOwnership::UnverifiedLegacy
        );
    }

    #[test]
    fn competing_hook_writers_preserve_settings() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("settings.json");
        let codex = directory.path().join("hooks.json");
        let command = receipt_hook_command(Path::new("/opt/azami")).unwrap();

        for action in [Action::Install(&command), Action::Uninstall(&command)] {
            let original_claude = read_settings(&claude).unwrap();
            let original_codex = read_settings(&codex).unwrap();
            let lock =
                std::fs::File::create(directory.path().join(".azami-settings.json.lock")).unwrap();
            lock.try_lock().unwrap();

            let failure = apply_to_files(&claude, &codex, [action; 2], None, persist)
                .expect_err("the other writer still holds the settings lock");
            assert_eq!(read_settings(&claude).unwrap(), original_claude);
            assert_eq!(read_settings(&codex).unwrap(), original_codex);
            assert_eq!(failure.report().code, "hook_settings_conflict");
            assert_eq!(failure.report().exit_code, 1);
            assert!(!failure.report().retry_safe);

            // A parallel test can fork before close-on-exec releases its copy.
            lock.unlock().unwrap();
            drop(lock);
            apply_to_files(&claude, &codex, [action; 2], None, persist).unwrap();
        }
    }

    #[test]
    fn later_hook_settings_are_preserved_when_the_snapshot_is_stale() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("settings.json");
        let codex = directory.path().join("hooks.json");
        std::fs::write(&claude, b"{}").unwrap();
        let command = receipt_hook_command(Path::new("/opt/azami")).unwrap();

        let edited = br#"{"custom_setting": true}"#;
        let failure = apply_to_files(
            &claude,
            &codex,
            [Action::Install(&command); 2],
            None,
            |path, change| {
                std::fs::write(path, edited).unwrap();
                persist(path, change)
            },
        )
        .unwrap_err();

        assert_eq!(std::fs::read(&claude).unwrap(), edited);
        assert!(!codex.exists());
        assert_eq!(failure.report().code, "hook_settings_conflict");
        assert!(
            failure
                .report()
                .message
                .contains("Claude Code settings.json changed during the edit")
        );
    }

    #[test]
    fn a_conflict_on_codex_keeps_its_settings_and_reports_the_claude_update() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("settings.json");
        let codex = directory.path().join("hooks.json");
        let command = receipt_hook_command(Path::new("/opt/azami")).unwrap();
        let codex_original = br#"{"custom_setting": true}"#;
        std::fs::write(&codex, codex_original).unwrap();
        let lock = std::fs::File::create(directory.path().join(".azami-hooks.json.lock")).unwrap();
        lock.try_lock().unwrap();

        let result = apply_to_files(
            &claude,
            &codex,
            [Action::Install(&command); 2],
            None,
            persist,
        );
        let failure = result.unwrap_err();
        let report = failure.report();
        assert_eq!(report.code, "hook_settings_conflict");
        assert!(report.message.contains("Claude Code"));
        assert!(
            report
                .message
                .contains("holds the lock for Codex hooks.json")
        );
        assert!(std::fs::read_to_string(&claude).unwrap().contains(&command));
        assert_eq!(std::fs::read(&codex).unwrap(), codex_original);
    }

    #[test]
    fn reports_partial_updates_and_can_retry() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("claude/settings.json");
        let codex = directory.path().join("codex/hooks.json");
        let command = receipt_hook_command(Path::new("/opt/azami")).unwrap();

        let fail_second = |path: &Path, change: &Change| {
            if path == codex {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
            }
            persist(path, change)
        };
        let failure = apply_to_files(
            &claude,
            &codex,
            [Action::Install(&command); 2],
            None,
            fail_second,
        )
        .unwrap_err();
        assert!(matches!(
            failure,
            Failure::HookSettings {
                cause: SettingsFailure::Permission,
                partial: true,
                ..
            }
        ));
        let english = failure.report();
        assert_eq!(english.code, "hook_install_failed");
        assert_eq!(english.exit_code, 1);
        assert_eq!(
            english.message,
            "The Claude Code settings were updated. Permission denied for Codex hooks.json. Check access to the settings file and its directory."
        );
        assert_eq!(
            failure.terminal_report(Language::Japanese).message,
            "Claude Code の設定は更新済みです。 Codex hooks.json にアクセスする権限がありません。設定ファイルとディレクトリの権限を確認してください。"
        );
        assert!(std::fs::read_to_string(&claude).unwrap().contains(&command));
        assert!(!codex.exists());

        apply_to_files(
            &claude,
            &codex,
            [Action::Install(&command); 2],
            None,
            persist,
        )
        .unwrap();
        for (path, count) in [(&claude, 4), (&codex, 1)] {
            let settings = std::fs::read_to_string(path).unwrap();
            assert_eq!(settings.matches(&command).count(), count);
        }
        let failure = apply_to_files(
            &claude,
            &codex,
            [Action::Uninstall(&command); 2],
            None,
            fail_second,
        )
        .unwrap_err();
        assert!(matches!(
            failure,
            Failure::HookSettings {
                cause: SettingsFailure::Permission,
                partial: true,
                ..
            }
        ));
        let english = failure.report();
        assert_eq!(english.code, "hook_uninstall_failed");
        assert_eq!(english.exit_code, 1);
        assert_eq!(
            english.message,
            "The Claude Code settings were updated. Permission denied for Codex hooks.json. Check access to the settings file and its directory."
        );
        assert_eq!(
            failure.terminal_report(Language::Japanese).message,
            "Claude Code の設定は更新済みです。 Codex hooks.json にアクセスする権限がありません。設定ファイルとディレクトリの権限を確認してください。"
        );
        assert_eq!(std::fs::read_to_string(&claude).unwrap(), "{}\n");
        assert!(std::fs::read_to_string(&codex).unwrap().contains(&command));

        apply_to_files(
            &claude,
            &codex,
            [Action::Uninstall(&command); 2],
            None,
            persist,
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(&codex).unwrap(), "{}\n");
    }

    #[test]
    fn edited_codex_settings_after_claude_update_give_one_action() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("settings.json");
        let codex = directory.path().join("hooks.json");
        let failure = apply_to_files(
            &claude,
            &codex,
            [Action::Install(LEGACY_COMMAND); 2],
            None,
            |path, change| {
                if path == codex {
                    std::fs::write(path, "{}\n").unwrap();
                }
                persist(path, change)
            },
        )
        .unwrap_err();
        let english = failure.report();
        assert_eq!(english.code, "hook_settings_conflict");
        assert_eq!(english.next_commands, ["azami hooks install --help"]);
        assert_eq!(
            english.message,
            "The Claude Code settings were updated. Codex hooks.json changed during the edit. Review the current settings before retrying."
        );
        let japanese = failure.terminal_report(Language::Japanese);
        assert_eq!(
            japanese.message,
            "Claude Code の設定は更新済みです。 編集中に Codex hooks.json が変わりました。再試行する前に現在の設定を確認してください。"
        );
        assert!(
            std::fs::read_to_string(claude)
                .unwrap()
                .contains(LEGACY_COMMAND)
        );
        assert_eq!(std::fs::read_to_string(codex).unwrap(), "{}\n");
    }
}
