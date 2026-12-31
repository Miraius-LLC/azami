//! Ownership of the global Antigravity CLI settings and delivery hook.

use serde::Serialize;

use super::*;

const PROVIDER: &str = "Antigravity CLI";
const HOOK: &str = "azami-delivery-receipt";
const LEGACY_STATUS_LINE: &str = "statusLine";
type Document = serde_json::Map<String, Value>;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AntigravitySetting {
    SharedServer,
    Title,
}

impl AntigravitySetting {
    pub const fn key(self) -> &'static str {
        match self {
            Self::SharedServer => "sharedServer",
            Self::Title => "title",
        }
    }

    fn value(self, executable: &Path) -> Result<Value, Failure> {
        match self {
            Self::SharedServer => Ok(json!("auto-start")),
            Self::Title => Ok(json!({
                "type": "command",
                "command": format!(
                    "AZAMI_AGY_STATUS_LINE=1 {} {HOOK_RECEIPT_COMMAND} 2>/dev/null || :",
                    quote_path(executable)?
                )
            })),
        }
    }
}

fn gemini_home() -> Option<PathBuf> {
    std::env::home_dir()
        .filter(|home| home.is_absolute())
        .map(|home| home.join(".gemini"))
}

pub(super) fn hook_path() -> Option<PathBuf> {
    gemini_home().map(|directory| directory.join("config/hooks.json"))
}

pub fn settings_path() -> Option<PathBuf> {
    gemini_home().map(|directory| directory.join("antigravity-cli/settings.json"))
}

fn marker_path() -> Option<PathBuf> {
    gemini_home().map(|directory| directory.join(".azami-configured-antigravity.json"))
}

fn failure(install: bool, cause: SettingsFailure) -> Failure {
    let action = if install {
        Action::Install("")
    } else {
        Action::Uninstall("")
    };
    action.settings_failure(Agent::Agy, cause, false)
}

fn load(path: &Path, install: bool) -> Result<(Option<Vec<u8>>, Document), Failure> {
    let (original, value) = load_settings(path, |cause| failure(install, cause))?;
    let Value::Object(value) = value else {
        return Err(failure(install, SettingsFailure::Structure));
    };
    Ok((original, value))
}

pub fn inspect() -> Result<[(AntigravitySetting, bool); 2], Failure> {
    let path = settings_path().ok_or(Failure::HookInstallFailed)?;
    let (_, settings) = load(&path, true)?;
    Ok(
        [AntigravitySetting::SharedServer, AntigravitySetting::Title]
            .map(|setting| (setting, !settings.contains_key(setting.key()))),
    )
}

pub(super) fn inspect_hooks() -> Result<(), Failure> {
    let path = hook_path().ok_or(Failure::HookInstallFailed)?;
    let (_, settings) = load(&path, true)?;
    let ownership = marker_path().ok_or(Failure::HookInstallFailed)?;
    let (_, owned) = load(&ownership, true)?;
    let (executable, _) = hook_executable().map_err(|_| Failure::HookInstallFailed)?;
    verify_hook_owner(
        &path,
        settings.get(HOOK),
        owned.get(HOOK),
        &hook(&executable)?,
    )
}

fn verify_hook_owner(
    path: &Path,
    existing: Option<&Value>,
    owned: Option<&Value>,
    candidate: &Value,
) -> Result<(), Failure> {
    if existing.is_some_and(|value| value != candidate && Some(value) != owned) {
        return Err(Failure::HookOwnershipConflict {
            path: format!("{path:?}"),
        });
    }
    Ok(())
}

fn hook(executable: &Path) -> Result<Value, Failure> {
    let executable = quote_path(executable)?;
    let pre_invocation = json!({
        "type":"command",
        "command": format!(
            "if response=$(AZAMI_AGY_PRE_INVOCATION=1 {executable} {HOOK_RECEIPT_COMMAND} 2>/dev/null) && [ -n \"$response\" ]; then printf '%s\\n' \"$response\"; fi"
        ),
        "timeout":1,
    });
    Ok(json!({"PreInvocation":[pre_invocation]}))
}

pub(super) fn hook_status(path: &Path) -> &'static str {
    let Ok((_, hooks)) = load(path, true) else {
        return "unavailable";
    };
    let Some(existing) = hooks.get(HOOK) else {
        return "not_configured";
    };
    let expected = hook_executable().ok().and_then(|(exe, _)| hook(&exe).ok());
    if expected.as_ref() == Some(existing) {
        "configured"
    } else {
        "needs_update"
    }
}

pub(crate) fn setting_status(path: &Path) -> [(&'static str, &'static str, bool); 3] {
    let settings = load(path, true).ok().map(|(_, settings)| settings);
    let expected = hook_executable()
        .ok()
        .and_then(|(exe, _)| AntigravitySetting::Title.value(&exe).ok());
    let shared = settings
        .as_ref()
        .map(|settings| settings.get("sharedServer"));
    let shared_server = match shared {
        None => "unavailable",
        Some(None) => "off",
        Some(Some(value)) => match value.as_str() {
            Some("auto-start") => "auto-start",
            Some("attach") => "attach",
            Some("off") => "off",
            _ => "custom",
        },
    };
    let callback_status = |key: &'static str, setting: &str| {
        let value = settings.as_ref().map(|settings| settings.get(setting));
        let status = match value {
            None => "unavailable",
            Some(None) => "not_configured",
            Some(Some(value)) if Some(value) == expected.as_ref() => "configured",
            Some(Some(_)) => "custom",
        };
        (key, status, value != Some(None))
    };
    [
        ("agy.shared_server", shared_server, shared != Some(None)),
        callback_status("agy.status_line", LEGACY_STATUS_LINE),
        callback_status("agy.title", AntigravitySetting::Title.key()),
    ]
}

/// Select guidance supported by the saved settings after setup.
pub fn setup_guidance() -> Option<&'static str> {
    let settings = settings_path()?;
    let hooks = hook_path()?;
    let [(_, shared, _), _, (_, title, _)] = setting_status(&settings);
    match (shared, title, hook_status(&hooks)) {
        ("auto-start", "configured", "configured") => Some("agy-reopen"),
        ("auto-start" | "attach", "not_configured", "not_configured" | "configured") => {
            Some("agy-title-missing")
        }
        ("auto-start" | "attach", "configured", "not_configured") => Some("agy-hook-missing"),
        _ => None,
    }
}

pub fn install_setting(setting: AntigravitySetting) -> Result<bool, Failure> {
    let (executable, _) = hook_executable().map_err(|_| Failure::HookInstallFailed)?;
    let path = settings_path().ok_or(Failure::HookInstallFailed)?;
    install(&path, setting.key(), setting.value(&executable)?)
}

pub(super) fn install_hooks() -> Result<HookSettingsResult, Failure> {
    let (executable, _) = hook_executable().map_err(|_| Failure::HookInstallFailed)?;
    let path = hook_path().ok_or(Failure::HookInstallFailed)?;
    let value = hook(&executable)?;
    let changed = install(&path, HOOK, value)?;
    Ok(HookSettingsResult {
        installed: vec![(path, changed)],
        ..HookSettingsResult::default()
    })
}

fn install(path: &Path, key: &str, value: Value) -> Result<bool, Failure> {
    let ownership = marker_path().ok_or(Failure::HookInstallFailed)?;
    let parent = ownership.parent().ok_or(Failure::HookInstallFailed)?;
    std::fs::create_dir_all(parent)
        .map_err(|error| failure(true, SettingsFailure::WriteIo(error)))?;
    let _lock = lock_settings(&ownership).map_err(|error| failure(true, error.into()))?;
    let (marker_original, mut owned) = load(&ownership, true)?;
    let (original, mut settings) = load(path, true)?;
    let existing = settings.get(key);
    if key == HOOK {
        verify_hook_owner(path, existing, owned.get(key), &value)?;
    }
    if existing.is_some_and(|existing| key != HOOK || existing == &value) {
        return Ok(false);
    }
    settings.insert(key.into(), value.clone());
    write(path, original, settings, true, persist)?;

    // Only record ownership after publication. An interrupted first install
    // leaves the written value in place for the user rather than claiming it.
    owned.insert(key.into(), value);
    write(&ownership, marker_original, owned, true, persist_locked)?;
    Ok(true)
}

pub(super) fn uninstall(result: &mut HookSettingsResult) -> Result<(), Failure> {
    let Some(ownership) = marker_path() else {
        return Ok(());
    };
    if read_settings(&ownership)
        .map_err(|error| failure(false, SettingsFailure::Read(error)))?
        .is_none()
    {
        return Ok(());
    }
    let _lock = lock_settings(&ownership).map_err(|error| failure(false, error.into()))?;
    let (marker_original, mut owned) = load(&ownership, false)?;
    let mut changed = false;
    for (path, keys) in [
        (
            settings_path().ok_or(Failure::HookUninstallFailed)?,
            &["sharedServer", LEGACY_STATUS_LINE, "title"][..],
        ),
        (
            hook_path().ok_or(Failure::HookUninstallFailed)?,
            &[HOOK][..],
        ),
    ] {
        if !keys.iter().any(|key| owned.contains_key(*key)) {
            continue;
        }
        let (original, mut settings) = load(&path, false)?;
        let mut removed = false;
        for key in keys {
            if let Some(saved) = owned.remove(*key) {
                changed = true;
                if settings.get(*key) == Some(&saved) {
                    settings.remove(*key);
                    removed = true;
                }
            }
        }
        if removed {
            write(&path, original, settings, false, persist)?;
        }
        if keys == [HOOK] {
            result.uninstalled.push((PROVIDER, path, removed));
        } else {
            result.agy_settings_removed = removed;
        }
    }
    if changed {
        write(&ownership, marker_original, owned, false, persist_locked)?;
    }
    Ok(())
}

fn write(
    path: &Path,
    original: Option<Vec<u8>>,
    settings: Document,
    install: bool,
    publish: impl FnOnce(&Path, &Change) -> Result<(), PublishError>,
) -> Result<(), Failure> {
    let mut replacement = serde_json::to_vec_pretty(&settings)
        .map_err(|_| failure(install, SettingsFailure::Write))?;
    replacement.push(b'\n');
    publish(
        path,
        &Change {
            original,
            replacement,
        },
    )
    .map_err(|error| failure(install, error.into()))
}

#[cfg(all(test, unix))]
mod tests {
    use std::{
        fs,
        io::Write,
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };

    use super::*;

    #[test]
    fn only_pre_invocation_returns_a_successful_hook_response() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("azami");
        fs::write(
            &executable,
            concat!(
                "#!/bin/sh\n",
                "read -r input\n",
                "case $input in empty) exit 0;; esac\n",
                "printf '%s\\n' '{\"injectSteps\":[{\"userMessage\":\"fixture body\"}]}'\n",
                "[ \"$input\" != error ]\n",
            ),
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let hooks = hook(&executable).unwrap();
        let run = |event: &str, input: &str| {
            let mut child = Command::new("/bin/sh")
                .args(["-c", hooks[event][0]["command"].as_str().unwrap()])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success());
            output.stdout
        };
        let response = run("PreInvocation", "success");
        let json: Value = serde_json::from_slice(&response).unwrap();
        assert_eq!(json["injectSteps"][0]["userMessage"], "fixture body");
        assert!(run("PreInvocation", "empty").is_empty());
        assert!(run("PreInvocation", "error").is_empty());
        assert_eq!(hooks.as_object().unwrap().len(), 1);
    }
}
