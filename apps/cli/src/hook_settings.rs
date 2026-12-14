//! Installation and removal of Azami delivery receipt hooks.

use std::{
    ffi::OsString,
    fs::{File, OpenOptions, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
};

use azami_i18n::MessageValue;
use serde_json::{Value, json};

use crate::{
    Failure, HOOK_RECEIPT_COMMAND, Language, SuccessReport, catalog, quote_shell_word, write_json,
};

const LEGACY_COMMAND: &str = "azami hook-receipt";
const COMMAND_TAIL: &str = " hook-receipt >/dev/null 2>&1 || :";
const OWNERSHIP_MARKER: &str = " # azami-delivery-receipt:v1";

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
    executable: Option<&Path>,
) -> Result<HookOwnership, InvalidSettings> {
    if command == LEGACY_COMMAND {
        return Ok(HookOwnership::Managed);
    }
    let marked = command.strip_suffix(OWNERSHIP_MARKER);
    if marked.is_some_and(is_codex_hook_command) {
        return Ok(HookOwnership::Managed);
    }
    if let Some((path, tail)) = read_quoted_path(marked.unwrap_or(command))
        && tail == COMMAND_TAIL
        && path.file_name().is_some()
    {
        return Ok(
            if marked.is_some()
                || executable.is_some_and(|executable| {
                    path.canonicalize().is_ok_and(|path| path == executable)
                })
            {
                HookOwnership::Managed
            } else {
                HookOwnership::UnverifiedLegacy
            },
        );
    }
    // An edited Azami hook may perform user actions. Preserve the settings
    // when a command claims our ownership but no longer has our shape.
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
    Uninstall,
}

impl Action<'_> {
    fn failure(self, partial: bool) -> Failure {
        match (self, partial) {
            (Self::Install(_), false) => Failure::HookInstallFailed,
            (Self::Install(_), true) => Failure::CodexHookInstallFailedAfterClaude,
            (Self::Uninstall, false) => Failure::HookUninstallFailed,
            (Self::Uninstall, true) => Failure::CodexHookUninstallFailedAfterClaude,
        }
    }

    fn publish_failure(self, error: PublishError, partial: bool) -> Failure {
        match (error, self, partial) {
            (PublishError::Conflict, Self::Install(_), false) => Failure::HookInstallConflict,
            (PublishError::Conflict, Self::Install(_), true) => {
                Failure::CodexHookInstallConflictAfterClaude
            }
            (PublishError::Conflict, Self::Uninstall, false) => Failure::HookUninstallConflict,
            (PublishError::Conflict, Self::Uninstall, true) => {
                Failure::CodexHookUninstallConflictAfterClaude
            }
            (PublishError::Io(_), _, _) => self.failure(partial),
        }
    }
}

#[derive(Default)]
struct SettingsEdit {
    replacement: Option<Value>,
    unverified_legacy: bool,
}

fn edit(
    mut settings: Value,
    action: Action<'_>,
    executable: Option<&Path>,
) -> Result<SettingsEdit, InvalidSettings> {
    let settings_object = settings.as_object_mut().ok_or(InvalidSettings)?;
    if matches!(action, Action::Install(_)) {
        settings_object.entry("hooks").or_insert_with(|| json!({}));
    }
    let Some(hooks) = settings_object.get_mut("hooks") else {
        return Ok(SettingsEdit::default());
    };
    let hooks = hooks.as_object_mut().ok_or(InvalidSettings)?;
    if matches!(action, Action::Install(_)) {
        hooks.entry("UserPromptSubmit").or_insert_with(|| json!([]));
    }
    let Some(groups) = hooks.get_mut("UserPromptSubmit") else {
        return Ok(SettingsEdit::default());
    };
    let groups = groups.as_array_mut().ok_or(InvalidSettings)?;
    let mut changed = false;
    let mut installed = false;
    let mut unverified_legacy = false;
    let mut retained = Vec::with_capacity(groups.len());
    for mut group in std::mem::take(groups) {
        let group_object = group.as_object_mut().ok_or(InvalidSettings)?;
        let match_all = match group_object.get("matcher") {
            Some(matcher) => matches!(matcher.as_str(), Some("" | "*")),
            None => true,
        };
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
            if handler_type == "command" {
                let command = handler.get_mut("command").ok_or(InvalidSettings)?;
                let text = command.as_str().ok_or(InvalidSettings)?;
                let ownership = hook_ownership(text, executable)?;
                unverified_legacy |= ownership == HookOwnership::UnverifiedLegacy;
                if ownership == HookOwnership::Managed {
                    match action {
                        Action::Install(_) if match_all && installed => {
                            removed = true;
                            changed = true;
                            continue;
                        }
                        Action::Install(replacement) if match_all => {
                            installed = true;
                            let replacement = if let Some(previous) = text
                                .strip_suffix(OWNERSHIP_MARKER)
                                .filter(|text| is_codex_hook_command(text))
                            {
                                // The new default route is derived from this shell. Keep the
                                // installed socket and home while retargeting the executable.
                                let (_, previous_tail) =
                                    read_quoted_path(previous).ok_or(InvalidSettings)?;
                                let (entry, _) =
                                    read_quoted_path(replacement).ok_or(InvalidSettings)?;
                                let entry = quote_path(&entry).map_err(|_| InvalidSettings)?;
                                format!("{entry}{previous_tail}{OWNERSHIP_MARKER}").into()
                            } else {
                                std::borrow::Cow::Borrowed(replacement)
                            };
                            if text != replacement {
                                *command = json!(replacement);
                                changed = true;
                            }
                        }
                        Action::Uninstall => {
                            removed = true;
                            changed = true;
                            continue;
                        }
                        // Changing the matcher makes ownership of the placement
                        // ambiguous. Avoid adding a second submission hook.
                        Action::Install(_) => return Err(InvalidSettings),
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
            groups.push(json!({
                "hooks": [{"type": "command", "command": command, "timeout": 1}]
            }));
            changed = true;
        }
        Action::Uninstall if changed && groups.is_empty() => {
            hooks.remove("UserPromptSubmit");
            if hooks.is_empty() {
                settings_object.remove("hooks");
            }
        }
        _ => {}
    }
    Ok(SettingsEdit {
        replacement: changed.then_some(settings),
        unverified_legacy,
    })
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

/// Settings whose unverified legacy receipt hooks were preserved.
#[derive(Debug, Default)]
pub struct HookSettingsResult {
    unverified_legacy: Vec<PathBuf>,
}

impl HookSettingsResult {
    /// Write localized guidance to the terminal or warnings in a JSON success record.
    ///
    /// # Errors
    /// Returns an error if the command result cannot be written.
    pub fn write(&self, mut output: impl Write, json: bool, language: Language) -> io::Result<()> {
        if json {
            let result = (!self.unverified_legacy.is_empty()).then(|| {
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
                json!({ "warnings": warnings })
            });
            return write_json(output, &SuccessReport { result });
        }
        for path in &self.unverified_legacy {
            writeln!(output, "{}", legacy_hook_warning(language, path))?;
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

fn prepare(
    path: &Path,
    action: Action<'_>,
    executable: Option<&Path>,
    result: &mut HookSettingsResult,
) -> Result<Option<Change>, Failure> {
    let failure = || action.failure(false);
    let original = read_settings(path).map_err(|_| failure())?;
    let settings = match &original {
        Some(bytes) => serde_json::from_slice(bytes).map_err(|_| failure())?,
        None if matches!(action, Action::Uninstall) => return Ok(None),
        None => json!({}),
    };
    let edit = edit(settings, action, executable).map_err(|_| failure())?;
    if edit.unverified_legacy {
        result.unverified_legacy.push(path.to_owned());
    }
    let Some(settings) = edit.replacement else {
        return Ok(None);
    };
    let mut replacement = serde_json::to_vec_pretty(&settings).map_err(|_| failure())?;
    replacement.push(b'\n');
    Ok(Some(Change {
        original,
        replacement,
    }))
}

#[derive(Debug, thiserror::Error)]
enum PublishError {
    #[error("hook settings changed or another writer holds the settings lock")]
    Conflict,
    #[error(transparent)]
    Io(#[from] io::Error),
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
    let lock = options.open(path.with_file_name(name))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(PublishError::Conflict),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn persist(path: &Path, change: &Change) -> Result<(), PublishError> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    std::fs::create_dir_all(parent)?;
    let _lock = lock_settings(path)?;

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
    let claude_change = prepare(claude, claude_action, executable, &mut result)?;
    let codex_change = prepare(codex, codex_action, executable, &mut result)?;
    if let Some(change) = &claude_change {
        publish(claude, change).map_err(|error| claude_action.publish_failure(error, false))?;
    }
    if let Some(change) = &codex_change {
        publish(codex, change)
            .map_err(|error| codex_action.publish_failure(error, claude_change.is_some()))?;
    }
    Ok(result)
}

fn provider_paths() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let config_home = |variable: &str, fallback: &str| {
        std::env::var_os(variable)
            .filter(|path| !path.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::home_dir().map(|home| home.join(fallback)))
            .filter(|path| path.is_absolute())
    };
    Some((
        config_home("CLAUDE_CONFIG_DIR", ".claude")?.join("settings.json"),
        config_home("CODEX_HOME", ".codex")?.join("hooks.json"),
    ))
}

pub(super) fn install_agent_hooks(
    codex_socket: Option<&Path>,
) -> Result<HookSettingsResult, Failure> {
    let (claude, codex) = provider_paths().ok_or(Failure::HookInstallFailed)?;
    let executable = std::env::current_exe().map_err(|_| Failure::HookInstallFailed)?;
    let legacy_executable = executable.canonicalize().ok();
    let executable = stable_homebrew_executable(&executable)
        .or_else(|| {
            let invoked = std::env::args_os().next()?;
            verified_invoked_entry(Path::new(&invoked), &executable)
        })
        .unwrap_or(executable);
    let command = receipt_hook_command(&executable)?;
    let codex_command = if let Some(socket) = codex_socket {
        let home = codex.parent().ok_or(Failure::HookInstallFailed)?;
        codex_hook_command(&executable, socket, home)?
    } else {
        command.clone()
    };
    apply_to_files(
        &claude,
        &codex,
        [Action::Install(&command), Action::Install(&codex_command)],
        legacy_executable.as_deref(),
        persist,
    )
}

pub(super) fn uninstall_agent_hooks() -> Result<HookSettingsResult, Failure> {
    let (claude, codex) = provider_paths().ok_or(Failure::HookUninstallFailed)?;
    let executable = std::env::current_exe()
        .and_then(|executable| executable.canonicalize())
        .ok();
    apply_to_files(
        &claude,
        &codex,
        [Action::Uninstall; 2],
        executable.as_deref(),
        persist,
    )
}

#[cfg(test)]
mod tests {
    use azami_i18n::Language;

    use super::*;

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
        let unrelated = [
            "'/usr/local/bin/receipt-proxy' hook-receipt >/dev/null 2>&1 || :",
            "'/usr/local/bin/azami' hook-receipt >/dev/null 2>&1 || :",
            "my-audit hook-receipt --source azami",
        ];
        let settings = |commands: &[&str]| {
            let handlers: Vec<_> = commands
                .iter()
                .map(|command| json!({"type": "command", "command": command}))
                .collect();
            json!({"hooks": {"UserPromptSubmit": [{"hooks": handlers}]}})
        };

        let mut commands = unrelated.to_vec();
        commands.extend([legacy, &command]);
        let installed = edit(
            settings(&commands),
            Action::Install(&command),
            Some(&canonical),
        )
        .unwrap();
        assert!(installed.unverified_legacy);
        commands.truncate(unrelated.len());
        commands.push(&command);
        assert_eq!(installed.replacement, Some(settings(&commands)));

        commands.push(legacy);
        let uninstalled = edit(settings(&commands), Action::Uninstall, Some(&canonical)).unwrap();
        assert!(uninstalled.unverified_legacy);
        assert_eq!(uninstalled.replacement, Some(settings(&unrelated)));
        let untouched = edit(settings(&unrelated), Action::Uninstall, Some(&canonical)).unwrap();
        assert!(untouched.unverified_legacy);
        assert_eq!(untouched.replacement, None);
    }

    #[test]
    fn routed_codex_command_requires_the_ownership_marker_and_exact_arguments() {
        let command = codex_hook_command(
            Path::new("/opt/Azami's binary"),
            Path::new("/run/Worker's socket/receipt.sock"),
            Path::new("/home/user/Codex's config"),
        )
        .unwrap();

        assert_eq!(
            hook_ownership(&command, None).unwrap(),
            HookOwnership::Managed
        );
        assert_eq!(
            hook_ownership(command.strip_suffix(OWNERSHIP_MARKER).unwrap(), None).unwrap(),
            HookOwnership::Unrelated
        );
        let modified = command.replace(" >/dev/null", " --unexpected >/dev/null");
        assert!(hook_ownership(&modified, None).is_err());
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
            hook_ownership(legacy, Some(&first.canonicalize().unwrap())).unwrap(),
            HookOwnership::Managed
        );
        assert_eq!(
            hook_ownership(legacy, Some(&next.canonicalize().unwrap())).unwrap(),
            HookOwnership::UnverifiedLegacy
        );
    }

    #[test]
    fn competing_hook_writers_preserve_settings() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("settings.json");
        let codex = directory.path().join("hooks.json");
        let command = receipt_hook_command(Path::new("/opt/azami")).unwrap();

        for action in [Action::Install(&command), Action::Uninstall] {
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
        assert!(matches!(
            result,
            Err(Failure::CodexHookInstallConflictAfterClaude)
        ));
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
            Failure::CodexHookInstallFailedAfterClaude
        ));
        let english = failure.report();
        assert_eq!(english.code, "hook_install_failed");
        assert_eq!(english.exit_code, 1);
        assert_eq!(
            english.message,
            "The Claude Code hook is configured. The Codex hook could not be installed."
        );
        assert_eq!(
            failure.terminal_report(Language::Japanese).message,
            "Claude Code のフックは設定済みです。Codex のフックはインストールできませんでした。"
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
        for path in [&claude, &codex] {
            let settings = std::fs::read_to_string(path).unwrap();
            assert_eq!(settings.matches(&command).count(), 1);
        }
        let failure =
            apply_to_files(&claude, &codex, [Action::Uninstall; 2], None, fail_second).unwrap_err();
        assert!(matches!(
            failure,
            Failure::CodexHookUninstallFailedAfterClaude
        ));
        let english = failure.report();
        assert_eq!(english.code, "hook_uninstall_failed");
        assert_eq!(english.exit_code, 1);
        assert_eq!(
            english.message,
            "The Claude Code receipt hook was removed. The Codex receipt hook could not be removed."
        );
        assert_eq!(
            failure.terminal_report(Language::Japanese).message,
            "Claude Code の受領フックは削除されました。Codex の受領フックは削除できませんでした。"
        );
        assert_eq!(std::fs::read_to_string(&claude).unwrap(), "{}\n");
        assert!(std::fs::read_to_string(&codex).unwrap().contains(&command));

        apply_to_files(&claude, &codex, [Action::Uninstall; 2], None, persist).unwrap();
        assert_eq!(std::fs::read_to_string(&codex).unwrap(), "{}\n");
    }
}
