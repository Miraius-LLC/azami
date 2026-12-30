//! Discovery and lifecycle for the bundled Herdr registration.

use std::{
    env, fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

use azami_plugin::{
    HostFuture, HostUnavailable,
    setup::{Action, Applied, Failure, Offer, Reason, Registration, Selection},
};

#[derive(serde::Deserialize)]
struct PluginList {
    result: Plugins,
}

#[derive(serde::Deserialize)]
struct Plugins {
    plugins: Vec<HerdrPlugin>,
}

#[derive(serde::Deserialize)]
struct HerdrPlugin {
    plugin_id: Option<String>,
    manifest_path: PathBuf,
    enabled: bool,
    source: Option<HerdrPluginSource>,
}

#[derive(serde::Deserialize)]
struct HerdrPluginSource {
    kind: String,
}

pub(super) fn discover(selection: Selection) -> Option<Offer> {
    let executable = env::split_paths(&env::var_os("PATH")?)
        .map(|directory| directory.join("herdr"))
        .find(|path| {
            fs::metadata(path)
                .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
        })?;
    let manifest = bundled_manifest()?;
    let minimum = minimum_version(&manifest)?;
    let selected = match selection {
        Selection::Automatic { enabled } => {
            let home = env::var_os("HOME").map(PathBuf::from);
            let config = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
            let disabled = installed_without_writes(home.as_deref(), config.as_deref())?
                .is_some_and(|plugin| !plugin.enabled);
            enabled != Some(false) && !disabled
        }
        Selection::Explicit => true,
    };
    Some(Offer {
        label: "Herdr",
        guide: concat!(
            env!("CARGO_PKG_REPOSITORY"),
            "/blob/develop/plugins/herdr/skills/azami-herdr/SKILL.md"
        ),
        selected,
        registration: Box::new(HerdrRegistration {
            executable,
            installed: homebrew_formula(&manifest)
                .and_then(|_| env::home_dir())
                .map(|home| home.join(".local/share/azami/herdr/herdr-plugin.toml")),
            manifest,
            minimum,
        }),
    })
}

fn minimum_version(manifest: &Path) -> Option<Option<semver::Version>> {
    #[derive(serde::Deserialize)]
    struct Requirements {
        min_herdr_version: Option<String>,
    }
    let manifest = fs::read_to_string(manifest).ok()?;
    let requirements = toml::from_str::<Requirements>(&manifest).ok()?;
    requirements
        .min_herdr_version
        .as_deref()
        .map(semver::Version::parse)
        .transpose()
        .ok()
}

// The upstream list command can create a registry lock. Consult the existing
// registry only to establish the default; recheck it through the CLI on apply.
fn installed_without_writes(
    home: Option<&Path>,
    config: Option<&Path>,
) -> Option<Option<HerdrPlugin>> {
    let config = config
        .filter(|path| path.is_absolute())
        .map(Path::to_owned)
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|path| path.join(".config"))
        })?;
    let path = config.join("herdr/plugins.json");
    let registry = match fs::metadata(&path) {
        Ok(metadata) if metadata.is_file() => fs::read(path).ok()?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(None),
        _ => return None,
    };
    Some(
        serde_json::from_slice::<Vec<HerdrPlugin>>(&registry)
            .ok()?
            .into_iter()
            .find(|plugin| plugin.plugin_id.as_deref() == Some("azami")),
    )
}

pub(super) fn registered(
    home: Option<&Path>,
    config: Option<&Path>,
) -> Result<bool, HostUnavailable> {
    installed_without_writes(home, config)
        .map(|plugin| plugin.is_some_and(|plugin| plugin.enabled))
        .ok_or(HostUnavailable)
}

impl HerdrPlugin {
    fn belongs_to(&self, manifest: &Path, installed: Option<&Path>) -> bool {
        self.source
            .as_ref()
            .is_none_or(|source| source.kind == "local")
            && (self.manifest_path == manifest
                || installed == Some(self.manifest_path.as_path())
                || homebrew_formula(manifest)
                    .is_some_and(|formula| homebrew_formula(&self.manifest_path) == Some(formula)))
    }
}

struct HerdrRegistration {
    executable: PathBuf,
    installed: Option<PathBuf>,
    manifest: PathBuf,
    minimum: Option<semver::Version>,
}

impl Registration for HerdrRegistration {
    fn apply(&self, action: Action, explicit: bool) -> HostFuture<'_, Result<Applied, Failure>> {
        Box::pin(async move {
            if action.enables()
                && let Some(minimum) = &self.minimum
            {
                let version = herdr_action(
                    herdr_process(&self.executable).arg("--version"),
                    &self.executable,
                    "herdr --version",
                )
                .await?;
                let actual = std::str::from_utf8(&version.stdout)
                    .ok()
                    .and_then(|value| value.split_ascii_whitespace().nth(1))
                    .and_then(|value| semver::Version::parse(value).ok());
                if actual.as_ref().is_none_or(|actual| actual < minimum) {
                    return Err(Failure {
                        path: self.executable.clone(),
                        inspect: true,
                        next: "herdr --version".into(),
                        reason: Reason::UnsupportedVersion {
                            minimum: minimum.to_string(),
                        },
                    });
                }
            }
            let list = inspect_herdr(&self.executable).await.map_err(|mut error| {
                error.inspect = true;
                error
            })?;
            let installed = list.result.plugins.first();
            let enabled = installed.is_some_and(|plugin| plugin.enabled);
            if action.enables() && installed.is_some() && !enabled && !explicit {
                return Ok(Applied::Disabled);
            }
            let external = installed
                .filter(|plugin| !plugin.belongs_to(&self.manifest, self.installed.as_deref()));
            let cached = self.installed.as_deref().filter(|_| external.is_none());
            let matches = self.installed.is_none()
                && installed.is_some_and(|plugin| plugin.manifest_path == self.manifest);
            let operation = match action {
                Action::Enable if external.is_some() || matches => (!enabled).then_some("enable"),
                Action::Enable => Some("link"),
                Action::Remove if external.is_none() && installed.is_some() => Some("unlink"),
                Action::Remove => None,
            };
            if let Some(operation) = operation {
                let mut process = herdr_process(&self.executable);
                process.args(["plugin", operation]);
                let next = if operation == "link" {
                    if let Some(cached) = cached {
                        update_bundle(&self.manifest, cached, action)?;
                    }
                    let manifest = cached.unwrap_or(&self.manifest);
                    process.arg(manifest).arg("--enabled");
                    let path = manifest.to_string_lossy().replace('\'', "'\\''");
                    format!("herdr plugin link '{path}' --enabled")
                } else {
                    process.arg("azami");
                    format!("herdr plugin {operation} azami")
                };
                let path = external.map_or(&self.manifest, |_| &self.executable);
                herdr_action(&mut process, path, &next).await?;
            }
            if let (Action::Remove, Some(cached)) = (action, cached) {
                update_bundle(&self.manifest, cached, action)?;
            }
            Ok(external.map_or(Applied::Managed, |_| Applied::Preserved {
                enabled: enabled || action.enables(),
                next: HERDR_STATUS_COMMAND.into(),
            }))
        })
    }
}

fn update_bundle(source: &Path, cached: &Path, action: Action) -> Result<(), Failure> {
    let directory = cached.parent().expect("bundle directory");
    let next = if action.enables() {
        "azami plugin install herdr"
    } else {
        "azami plugin uninstall herdr"
    };
    let failure = |path: &Path, error: std::io::Error| plugin_failure(path, next, error.into());
    if action.enables() {
        fs::create_dir_all(directory).map_err(|error| failure(directory, error))?;
    } else if directory.canonicalize().is_ok_and(|path| path != directory) {
        return Ok(());
    }
    for name in ["open.sh", "open-claude.sh", "herdr-plugin.toml"] {
        let path = directory.join(name);
        let updated = (|| match action {
            Action::Enable => {
                let staged = tempfile::NamedTempFile::new_in(directory)?;
                fs::copy(source.with_file_name(name), staged.path())?;
                staged.persist(&path)?;
                Ok(())
            }
            Action::Remove => fs::remove_file(&path),
        })();
        if let Err(error) = updated
            && (action.enables() || error.kind() != std::io::ErrorKind::NotFound)
        {
            return Err(failure(&path, error));
        }
    }
    Ok(())
}

const HERDR_STATUS_COMMAND: &str = "herdr plugin list --plugin azami --json";
const HERDR_TIMEOUT_SECS: u64 = 5;

async fn inspect_herdr(herdr: &Path) -> Result<PluginList, Failure> {
    let mut process = herdr_process(herdr);
    process.args(["plugin", "list", "--plugin", "azami", "--json"]);
    let output = herdr_action(&mut process, herdr, HERDR_STATUS_COMMAND).await?;
    serde_json::from_slice(&output.stdout).map_err(|error| {
        plugin_failure(
            herdr,
            HERDR_STATUS_COMMAND,
            Reason::InvalidStatus {
                line: error.line(),
                column: error.column(),
            },
        )
    })
}

fn herdr_process(executable: &Path) -> tokio::process::Command {
    let mut process = tokio::process::Command::new(executable);
    process.stdin(std::process::Stdio::null());
    process.kill_on_drop(true);
    process
}

fn homebrew_formula(path: &Path) -> Option<&Path> {
    let formula = path.ancestors().nth(5)?;
    (path.ends_with("share/azami/herdr/herdr-plugin.toml") && formula.ends_with("Cellar/azami"))
        .then_some(formula)
}

fn plugin_failure(path: &Path, next: &str, reason: Reason) -> Failure {
    Failure {
        inspect: false,
        path: path.to_owned(),
        next: next.into(),
        reason,
    }
}

async fn herdr_action(
    process: &mut tokio::process::Command,
    path: &Path,
    next: &str,
) -> Result<std::process::Output, Failure> {
    let failed = |reason| plugin_failure(path, next, reason);
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(HERDR_TIMEOUT_SECS),
        process.output(),
    )
    .await
    .map_err(|_| failed(Reason::Timeout(HERDR_TIMEOUT_SECS)))?
    .map_err(|error| failed(error.into()))?;
    if output.status.success() {
        return Ok(output);
    }
    // Manager output can contain inherited environment values. Classify known
    // connection errors without relaying the child output.
    let stderr = String::from_utf8_lossy(&output.stderr);
    let reason = if stderr.contains("Connection refused")
        || stderr.contains("failed to connect")
        || stderr.contains("server_not_running")
    {
        Reason::Connection(output.status)
    } else {
        Reason::Exit(output.status)
    };
    Err(failed(reason))
}

fn bundled_manifest() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let bin = executable.parent()?;
    let directories = [bin.parent()?.join("share/azami/herdr"), bin.join("popup")].into_iter();
    // Cargo can place development binaries outside the checkout. Keep the
    // build machine's checkout path out of optimized distribution binaries.
    #[cfg(debug_assertions)]
    let directories = directories
        .chain([Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/herdr/popup")]);
    #[cfg(not(debug_assertions))]
    let directories = directories.chain(
        bin.parent()
            .and_then(Path::parent)
            .map(|root| root.join("plugins/herdr/popup")),
    );
    directories
        .map(|directory| directory.join("herdr-plugin.toml"))
        .find_map(|manifest| manifest.canonicalize().ok().filter(|path| path.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn install_migrates_a_manually_linked_keg_and_recovers_a_partial_refresh() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("herdr");
        let registry = root.path().join("registry");
        let assets = ["open.sh", "open-claude.sh", "herdr-plugin.toml"];
        let keg = |version: &str| {
            let bundle = root
                .path()
                .join(format!("Cellar/azami/{version}/share/azami/herdr"));
            fs::create_dir_all(&bundle).unwrap();
            for asset in assets {
                fs::write(bundle.join(asset), version).unwrap();
            }
            bundle.canonicalize().unwrap()
        };
        let old = keg("old");
        let current = keg("current");
        crate::setup::executable_fixture::write_executable(
            &executable,
            r#"#!/bin/sh
root=${0%/*}
case "$1:$2" in
  plugin:list)
    if [ -f "$root/registry" ]; then
      read -r manifest < "$root/registry" || exit 1
      printf '{"result":{"plugins":[{"manifest_path":"%s","enabled":true,"source":{"kind":"local"}}]}}\n' "$manifest"
    else
      printf '{"result":{"plugins":[]}}\n'
    fi
    ;;
  plugin:link)
    directory=$(cd -P "${3%/*}" && pwd) || exit 1
    printf '%s/%s\n' "$directory" "${3##*/}" > "$root/registry"
    ;;
  plugin:unlink) [ ! -e "$root/deny-unlink" ] && /bin/rm "$root/registry" ;;
  plugin:reload)
    read -r manifest < "$root/registry" || exit 1
    test -r "${manifest%/*}/open.sh" && test -r "${manifest%/*}/open-claude.sh" &&
      /bin/cat "$manifest"
    ;;
  *) exit 1 ;;
esac
"#,
            0o700,
        );
        let reload = || {
            std::process::Command::new(&executable)
                .args(["plugin", "reload"])
                .output()
                .unwrap()
        };
        let link = |manifest: &Path| {
            assert!(
                std::process::Command::new(&executable)
                    .args(["plugin", "link"])
                    .arg(manifest)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        link(&old.join(assets[2]));
        for asset in assets {
            fs::remove_file(old.join(asset)).unwrap();
        }
        assert!(
            !reload().status.success(),
            "the old registry lost its manifest"
        );
        let registration = HerdrRegistration {
            executable: executable.clone(),
            installed: Some(
                root.path()
                    .canonicalize()
                    .unwrap()
                    .join("home/herdr/herdr-plugin.toml"),
            ),
            manifest: current.join(assets[2]),
            minimum: None,
        };
        assert!(matches!(
            registration.apply(Action::Enable, true).await.unwrap(),
            Applied::Managed
        ));
        let reloaded = reload();
        assert!(reloaded.status.success());
        assert_eq!(reloaded.stdout, b"current");
        for asset in assets {
            fs::remove_file(current.join(asset)).unwrap();
        }
        let reloaded = reload();
        assert!(
            reloaded.status.success(),
            "the refreshed registration must survive removal of the next keg"
        );
        assert_eq!(reloaded.stdout, b"current");

        let next = keg("next");
        let refreshed = HerdrRegistration {
            manifest: next.join(assets[2]),
            ..registration
        };
        let cached = refreshed.installed.as_ref().unwrap();
        let blocked = cached.with_file_name("open-claude.sh");
        fs::remove_file(&blocked).unwrap();
        fs::create_dir(&blocked).unwrap();
        let failure = refreshed.apply(Action::Enable, true).await.err().unwrap();
        assert_eq!(failure.path, blocked);
        assert_eq!(failure.next, "azami plugin install herdr");
        assert_eq!(fs::read(cached).unwrap(), b"current");
        assert_eq!(fs::read(cached.with_file_name("open.sh")).unwrap(), b"next");
        fs::remove_dir(blocked).unwrap();
        assert!(matches!(
            refreshed.apply(Action::Enable, true).await.unwrap(),
            Applied::Managed
        ));
        assert_eq!(reload().stdout, b"next");
        for asset in assets {
            assert_eq!(fs::read(cached.with_file_name(asset)).unwrap(), b"next");
        }

        let external = root
            .path()
            .canonicalize()
            .unwrap()
            .join("custom/herdr-plugin.toml");
        fs::create_dir(external.parent().unwrap()).unwrap();
        fs::write(&external, "user link").unwrap();
        fs::write(&registry, format!("{}\n", external.display())).unwrap();
        assert!(matches!(
            refreshed.apply(Action::Enable, true).await.unwrap(),
            Applied::Preserved { .. }
        ));
        assert_eq!(
            fs::read_to_string(&registry).unwrap().trim(),
            external.to_str().unwrap()
        );
        assert_eq!(fs::read_to_string(&external).unwrap(), "user link");

        fs::remove_file(cached).unwrap();
        std::os::unix::fs::symlink(&external, cached).unwrap();
        for action in [Action::Enable, Action::Remove] {
            assert!(
                matches!(
                    refreshed.apply(action, true).await.unwrap(),
                    Applied::Preserved { .. }
                ),
                "a symlink target does not prove Azami owns the external registration"
            );
        }
        assert_eq!(fs::read_link(cached).unwrap(), external);
        assert_eq!(fs::read_to_string(&external).unwrap(), "user link");
        fs::remove_file(cached).unwrap();

        link(&next.join(assets[2]));
        refreshed.apply(Action::Enable, true).await.unwrap();
        let unrelated = cached.with_file_name("notes.txt");
        fs::write(&unrelated, "keep").unwrap();
        let deny_unlink = root.path().join("deny-unlink");
        fs::write(&deny_unlink, "").unwrap();
        assert!(refreshed.apply(Action::Remove, true).await.is_err());
        assert!(reload().status.success());
        fs::remove_file(deny_unlink).unwrap();
        refreshed.apply(Action::Remove, true).await.unwrap();
        refreshed.apply(Action::Remove, true).await.unwrap();
        assert!(!registry.exists());
        for asset in assets {
            assert!(!cached.with_file_name(asset).exists());
            assert!(next.join(asset).exists());
        }
        assert_eq!(fs::read_to_string(unrelated).unwrap(), "keep");
    }

    #[tokio::test]
    async fn managed_registration_respects_external_disablement_and_can_be_removed() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("herdr");
        let manifest = root.path().join("herdr-plugin.toml");
        fs::write(&manifest, "id = 'azami'\n").unwrap();
        crate::setup::executable_fixture::write_executable(
            &executable,
            r#"#!/bin/sh
root=${0%/*}
case "$1:$2" in
  plugin:list)
    if [ -f "$root/enabled" ]; then
      read -r enabled < "$root/enabled"
      printf '{"result":{"plugins":[{"manifest_path":"%s/herdr-plugin.toml","enabled":%s}]}}\n' "$root" "$enabled"
    else
      printf '{"result":{"plugins":[]}}\n'
    fi
    ;;
  plugin:link) [ "$4" = --enabled ] && printf 'true\n' > "$root/enabled" ;;
  plugin:enable) [ "$3" = azami ] && printf 'true\n' > "$root/enabled" ;;
  plugin:unlink) [ "$3" = azami ] && /bin/rm "$root/enabled" ;;
  *) exit 1 ;;
esac
"#,
            0o700,
        );
        let registration = HerdrRegistration {
            executable,
            installed: None,
            manifest,
            minimum: None,
        };
        let enabled = root.path().join("enabled");
        registration.apply(Action::Enable, true).await.unwrap();
        assert_eq!(fs::read_to_string(&enabled).unwrap(), "true\n");
        fs::write(&enabled, "false\n").unwrap();
        assert!(matches!(
            registration.apply(Action::Enable, false).await.unwrap(),
            Applied::Disabled
        ));
        registration.apply(Action::Enable, true).await.unwrap();
        assert_eq!(fs::read_to_string(&enabled).unwrap(), "true\n");
        registration.apply(Action::Remove, true).await.unwrap();
        registration.apply(Action::Remove, true).await.unwrap();
        assert!(!enabled.exists());
        assert!(registration.manifest.exists());
    }
}

#[cfg(all(test, unix))]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
