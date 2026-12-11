//! Installation and removal of Azami delivery receipt hooks.

use std::{io::Write as _, path::Path};

use serde_json::{Value, json};

use crate::{Failure, HOOK_RECEIPT_COMMAND};

const LEGACY_COMMAND: &str = "azami hook-receipt";
const COMMAND_TAIL: &str = "' hook-receipt >/dev/null 2>&1 || :";

pub(super) fn receipt_hook_command(executable: &Path) -> Result<String, Failure> {
    let path = executable.to_str().ok_or(Failure::HookInstallFailed)?;
    // Use an absolute path and keep the provider running if Azami cannot start.
    let quoted = path.replace('\'', "'\\''");
    Ok(format!(
        "'{quoted}' {HOOK_RECEIPT_COMMAND} >/dev/null 2>&1 || :"
    ))
}

#[derive(Debug, thiserror::Error)]
#[error("invalid or ambiguous receipt hook settings")]
struct InvalidSettings;

fn is_managed(command: &str) -> Result<bool, InvalidSettings> {
    if command == LEGACY_COMMAND {
        return Ok(true);
    }
    if let Some(encoded) = command
        .strip_prefix('\'')
        .and_then(|prefix| prefix.strip_suffix(COMMAND_TAIL))
    {
        let decoded = encoded.replace("'\\''", "'");
        if decoded.replace('\'', "'\\''") == encoded
            && decoded.starts_with('/')
            && Path::new(&decoded).file_name().is_some()
        {
            return Ok(true);
        }
        return Err(InvalidSettings);
    }
    // A modified Azami receipt command could also perform user actions.
    // Refuse to remove it unless it matches one of our installed forms.
    if command.contains(HOOK_RECEIPT_COMMAND) && command.contains("azami") {
        return Err(InvalidSettings);
    }
    Ok(false)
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
}

fn edit(mut settings: Value, action: Action<'_>) -> Result<Option<Value>, InvalidSettings> {
    let settings_object = settings.as_object_mut().ok_or(InvalidSettings)?;
    if matches!(action, Action::Install(_)) {
        settings_object.entry("hooks").or_insert_with(|| json!({}));
    }
    let Some(hooks) = settings_object.get_mut("hooks") else {
        return Ok(None);
    };
    let hooks = hooks.as_object_mut().ok_or(InvalidSettings)?;
    if matches!(action, Action::Install(_)) {
        hooks.entry("UserPromptSubmit").or_insert_with(|| json!([]));
    }
    let Some(groups) = hooks.get_mut("UserPromptSubmit") else {
        return Ok(None);
    };
    let groups = groups.as_array_mut().ok_or(InvalidSettings)?;
    let mut changed = false;
    let mut installed = false;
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
                if is_managed(text)? {
                    match action {
                        Action::Install(replacement) if match_all => {
                            installed = true;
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
                        Action::Install(_) => {}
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
    Ok(changed.then_some(settings))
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

fn prepare(path: &Path, action: Action<'_>) -> Result<Option<Change>, Failure> {
    let failure = || action.failure(false);
    let original = read_settings(path).map_err(|_| failure())?;
    let settings = match &original {
        Some(bytes) => serde_json::from_slice(bytes).map_err(|_| failure())?,
        None if matches!(action, Action::Uninstall) => return Ok(None),
        None => json!({}),
    };
    let Some(settings) = edit(settings, action).map_err(|_| failure())? else {
        return Ok(None);
    };
    let mut replacement = serde_json::to_vec_pretty(&settings).map_err(|_| failure())?;
    replacement.push(b'\n');
    Ok(Some(Change {
        original,
        replacement,
    }))
}

fn persist(path: &Path, change: &Change) -> std::io::Result<()> {
    let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(parent)?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    pending.write_all(&change.replacement)?;
    if change.original.is_some() {
        pending
            .as_file()
            .set_permissions(std::fs::symlink_metadata(path)?.permissions())?;
    }
    pending.as_file().sync_all()?;
    if read_settings(path)? != change.original {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
    }
    if change.original.is_some() {
        pending.persist(path)?;
    } else {
        pending.persist_noclobber(path)?;
    }
    Ok(())
}

fn apply_to_files(
    claude: &Path,
    codex: &Path,
    action: Action<'_>,
    mut publish: impl FnMut(&Path, &Change) -> std::io::Result<()>,
) -> Result<(), Failure> {
    let claude_change = prepare(claude, action)?;
    let codex_change = prepare(codex, action)?;
    if let Some(change) = &claude_change {
        publish(claude, change).map_err(|_| action.failure(false))?;
    }
    if let Some(change) = &codex_change {
        publish(codex, change).map_err(|_| action.failure(claude_change.is_some()))?;
    }
    Ok(())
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

pub(super) fn install_agent_hooks() -> Result<(), Failure> {
    let (claude, codex) = provider_paths().ok_or(Failure::HookInstallFailed)?;
    let executable = std::env::current_exe().map_err(|_| Failure::HookInstallFailed)?;
    let command = receipt_hook_command(&executable)?;
    apply_to_files(&claude, &codex, Action::Install(&command), persist)
}

pub(super) fn uninstall_agent_hooks() -> Result<(), Failure> {
    let (claude, codex) = provider_paths().ok_or(Failure::HookUninstallFailed)?;
    apply_to_files(&claude, &codex, Action::Uninstall, persist)
}

#[cfg(test)]
mod tests {
    use azami_i18n::Language;

    use super::*;

    #[test]
    fn reports_partial_updates_and_can_retry() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("claude/settings.json");
        let codex = directory.path().join("codex/hooks.json");
        let command = receipt_hook_command(Path::new("/opt/azami")).unwrap();

        let fail_second = |path: &Path, change: &Change| {
            if path == codex {
                return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
            }
            persist(path, change)
        };
        let failure =
            apply_to_files(&claude, &codex, Action::Install(&command), fail_second).unwrap_err();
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

        apply_to_files(&claude, &codex, Action::Install(&command), persist).unwrap();
        for path in [&claude, &codex] {
            let settings = std::fs::read_to_string(path).unwrap();
            assert_eq!(settings.matches(&command).count(), 1);
        }
        let failure = apply_to_files(&claude, &codex, Action::Uninstall, fail_second).unwrap_err();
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

        apply_to_files(&claude, &codex, Action::Uninstall, persist).unwrap();
        assert_eq!(std::fs::read_to_string(&codex).unwrap(), "{}\n");
    }
}
