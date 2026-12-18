use std::{fs, path::PathBuf, process::Command};

struct Fixture {
    _directory: tempfile::TempDir,
    cwd: PathBuf,
    pin: PathBuf,
    bin: PathBuf,
    bun: PathBuf,
    validator: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let cwd = root.join("caller with spaces");
        let bin = root.join("bin");
        let launcher = root.join("validator with spaces");
        for path in [&cwd, &bin, &launcher] {
            fs::create_dir(path).unwrap();
        }
        let validator = launcher.join("openspec-ci.ts");
        fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.config/openspec-ci.ts"),
            &validator,
        )
        .unwrap();
        let bun = Command::new("bun")
            .args(["-p", "process.execPath"])
            .output()
            .expect("Bun is required for OpenSpec validation");
        assert!(bun.status.success(), "{bun:?}");
        let bun = PathBuf::from(String::from_utf8(bun.stdout).unwrap().trim());
        fs::write(launcher.join("openspec-ci.json"), r#"{"version":"1.2.3"}"#).unwrap();
        Self {
            _directory: directory,
            cwd,
            pin: launcher.join("openspec-ci.json"),
            bin,
            bun,
            validator,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.bun);
        command
            .arg(&self.validator)
            .current_dir(&self.cwd)
            .env("PATH", &self.bin)
            .env_remove("OPENSPEC_CI")
            .env_remove("GITHUB_ACTIONS");
        command
    }
}

#[test]
fn openspec_validator_preserves_pin_and_missing_tool_failures() {
    let fixture = Fixture::new();
    let missing = fixture.command().output().unwrap();
    assert_eq!(missing.status.code(), Some(127), "{missing:?}");
    assert!(String::from_utf8_lossy(&missing.stderr).contains("use bunx"));
    fs::write(&fixture.pin, r#"{"version":"latest"}"#).unwrap();
    let invalid = fixture.command().output().unwrap();
    assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("openspec_ci_pin_invalid"));
    assert!(missing.stdout.is_empty() && invalid.stdout.is_empty());
}

#[cfg(unix)]
#[test]
fn openspec_validator_preserves_cwd_arguments_streams_and_ci_pin_selection() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = Fixture::new();
    let args = ["new", "change", "two words"];
    for (name, script) in [
        (
            "openspec",
            r#"#!/bin/sh
if [ "$1" = --version ]; then printf '%s\n' "${FIXTURE_VERSION:-1.2.3}"; exit; fi
printf '%s\n' "$PWD" "$OPENSPEC_TELEMETRY" "$@"
printf 'local diagnostic\n' >&2
exit 7
"#,
        ),
        (
            "bunx",
            r#"#!/bin/sh
printf '%s\n' "$PWD" "$OPENSPEC_TELEMETRY" "$@"
printf 'pinned diagnostic\n' >&2
exit 8
"#,
        ),
    ] {
        let path = fixture.bin.join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let cwd = fixture.cwd.canonicalize().unwrap();
    for (override_key, override_value) in [
        (None, ""),
        (Some("OPENSPEC_CI"), "1"),
        (Some("GITHUB_ACTIONS"), "true"),
        (Some("FIXTURE_VERSION"), "0.0.1"),
    ] {
        let mut command = fixture.command();
        command.env_remove("FIXTURE_VERSION");
        if let Some(key) = override_key {
            command.env(key, override_value);
        }
        let result = command.args(args).output().unwrap();
        let stdout = std::str::from_utf8(&result.stdout).unwrap();
        let stderr = std::str::from_utf8(&result.stderr).unwrap();
        let mut expected = vec![cwd.to_str().unwrap(), "0"];
        if override_key.is_some() {
            expected.extend(["--bun", "@fission-ai/openspec@1.2.3"]);
            assert_eq!(result.status.code(), Some(8));
            assert_eq!(stderr, "pinned diagnostic\n");
        } else {
            assert_eq!(result.status.code(), Some(7));
            assert_eq!(stderr, "local diagnostic\n");
        }
        expected.extend(args);
        assert_eq!(stdout.lines().collect::<Vec<_>>(), expected);
    }
}
