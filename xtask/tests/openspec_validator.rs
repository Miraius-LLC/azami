use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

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
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.config/openspec-ci.ts"),
            &validator,
        )
        .unwrap();
        #[cfg(unix)]
        executable_fixture::copy_executable(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.config/openspec-ci"),
            launcher.join("openspec-ci"),
        );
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
        command.arg(&self.validator);
        self.configure(&mut command);
        command
    }

    #[cfg(unix)]
    fn shell_command(&self) -> Command {
        let mut command = Command::new("/bin/sh");
        command.arg(self.validator.with_file_name("openspec-ci"));
        self.configure(&mut command);
        command
    }

    fn configure(&self, command: &mut Command) {
        command
            .current_dir(&self.cwd)
            .env("PATH", &self.bin)
            .env_remove("OPENSPEC_CI")
            .env_remove("GITHUB_ACTIONS")
            .env_remove("FIXTURE_VERSION");
    }
}

#[test]
fn openspec_validator_preserves_pin_and_missing_tool_failures() {
    let fixture = Fixture::new();
    let missing = fixture.command().output().unwrap();
    assert_eq!(missing.status.code(), Some(127), "{missing:?}");
    assert!(String::from_utf8_lossy(&missing.stderr).contains("use bunx"));
    #[cfg(unix)]
    {
        let missing_bun = fixture.shell_command().output().unwrap();
        assert_eq!(missing_bun.status.code(), Some(127), "{missing_bun:?}");
        assert!(missing_bun.stdout.is_empty(), "{missing_bun:?}");
        assert!(String::from_utf8_lossy(&missing_bun.stderr).contains("Run mise install"));
    }
    fs::write(&fixture.pin, r#"{"version":"latest"}"#).unwrap();
    let invalid = fixture.command().output().unwrap();
    assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("openspec_ci_pin_invalid"));
    assert!(missing.stdout.is_empty() && invalid.stdout.is_empty());
}

#[test]
fn openspec_validator_preserves_cwd_arguments_streams_and_ci_pin_selection() {
    let fixture = Fixture::new();
    let args = ["new", "change", "two words"];
    let suffix = std::env::consts::EXE_SUFFIX;
    let openspec = fixture.bin.join(format!("openspec{suffix}"));
    let compiled = Command::new("rustc")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/openspec_child.rs"))
        .arg("-o")
        .arg(&openspec)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    #[cfg(unix)]
    executable_fixture::copy_executable(openspec, fixture.bin.join(format!("bunx{suffix}")));
    #[cfg(not(unix))]
    fs::copy(openspec, fixture.bin.join(format!("bunx{suffix}"))).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&fixture.bun, fixture.bin.join("bun")).unwrap();

    let cwd = fixture.cwd.canonicalize().unwrap();
    for (override_key, override_value) in [
        (None, ""),
        (Some("OPENSPEC_CI"), "1"),
        (Some("GITHUB_ACTIONS"), "true"),
        (Some("FIXTURE_VERSION"), "0.0.1"),
    ] {
        let invoke = |mut command: Command| {
            if let Some(key) = override_key {
                command.env(key, override_value);
            }
            command.args(args).output().unwrap()
        };
        let result = invoke(fixture.command());
        let Output {
            status,
            stdout,
            stderr,
        } = &result;
        let mut lines = std::str::from_utf8(stdout).unwrap().lines();
        assert_eq!(
            Path::new(lines.next().unwrap()).canonicalize().unwrap(),
            cwd
        );
        let mut expected = vec!["0"];
        if override_key.is_some() {
            expected.extend(["--bun", "@fission-ai/openspec@1.2.3"]);
            assert_eq!(status.code(), Some(8));
            assert_eq!(stderr, b"pinned diagnostic\n");
        } else {
            assert!(status.success(), "{result:?}");
            assert_eq!(stderr, b"local diagnostic\n");
        }
        expected.extend(args);
        assert_eq!(lines.collect::<Vec<_>>(), expected);

        #[cfg(unix)]
        {
            let mut shell = fixture.shell_command();
            shell.env(
                "PATH",
                std::env::join_paths([
                    fixture.bin.as_path(),
                    Path::new("/usr/bin"),
                    Path::new("/bin"),
                ])
                .unwrap(),
            );
            let delegated = invoke(shell);
            assert_eq!(delegated.status, *status);
            assert_eq!(&delegated.stdout, stdout);
            assert_eq!(&delegated.stderr, stderr);
        }
    }
}

#[cfg(unix)]
#[path = "../../tests/support/executable.rs"]
mod executable_fixture;
