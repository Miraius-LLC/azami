use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Fixture {
    directory: tempfile::TempDir,
    cwd: PathBuf,
    launcher: PathBuf,
    bin: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let cwd = directory.path().join("caller with spaces");
        let bin = directory.path().join("bin");
        let config = directory.path().join("validator with spaces");
        for path in [&cwd, &bin, &config] {
            fs::create_dir(path).unwrap();
        }
        let launcher = config.join("openspec-ci");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.config/openspec-ci"),
            &launcher,
        )
        .unwrap();
        fs::write(launcher.with_file_name("openspec-version"), "1.2.3\n").unwrap();
        Self {
            directory,
            cwd,
            launcher,
            bin,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(shell());
        command
            // The launcher finds its pin with POSIX path rules, also on Windows.
            .arg(self.launcher.to_str().unwrap().replace('\\', "/"))
            .current_dir(&self.cwd)
            .env(
                "PATH",
                std::env::join_paths([&self.bin, &self.directory.path().join("system")]).unwrap(),
            )
            .env_remove("FIXTURE_VERSION")
            .env_remove("FIXTURE_VERSION_EXIT");
        command
    }

    fn tools(&self) {
        // The launcher needs only the external validator. Compile the fixture
        // before restricting PATH so the tests never run the real OpenSpec.
        let compiled = Command::new("rustc")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/openspec_child.rs"))
            .arg("-o")
            .arg(
                self.bin
                    .join(format!("openspec{}", std::env::consts::EXE_SUFFIX)),
            )
            .output()
            .unwrap();
        assert!(compiled.status.success(), "{compiled:?}");
    }
}

fn shell() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|directory| directory.join(format!("sh{}", std::env::consts::EXE_SUFFIX)))
        .find(|path| path.is_file())
        .expect("workspace checks require a POSIX shell")
}

#[test]
fn rejects_invalid_pin_missing_validator_and_version_mismatch() {
    let fixture = Fixture::new();
    let missing = fixture.command().output().unwrap();
    assert_eq!(missing.status.code(), Some(127), "{missing:?}");
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("OpenSpec 1.2.3 is required"));

    fixture.tools();
    for (key, value) in [("FIXTURE_VERSION", "1.2.4"), ("FIXTURE_VERSION_EXIT", "1")] {
        let wrong = fixture
            .command()
            .env(key, value)
            .arg("new")
            .output()
            .unwrap();
        assert_eq!(wrong.status.code(), Some(2), "{wrong:?}");
        assert!(wrong.stdout.is_empty());
    }
    let pin = fixture.launcher.with_file_name("openspec-version");
    for invalid_pin in ["latest\n", "1..3\n", "1.2.3\n4.5.6\n"] {
        fs::write(&pin, invalid_pin).unwrap();
        let invalid = fixture.command().output().unwrap();
        assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
        assert!(invalid.stdout.is_empty());
        assert!(String::from_utf8_lossy(&invalid.stderr).contains("openspec_ci_pin_invalid"));
    }
}

#[test]
fn preserves_cwd_arguments_streams_and_exit_status() {
    let fixture = Fixture::new();
    fixture.tools();
    for exit in [0, 8] {
        let result = fixture
            .command()
            .env("FIXTURE_EXIT", exit.to_string())
            .args(["new", "change", "two words", ""])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(exit), "{result:?}");
        let mut lines = std::str::from_utf8(&result.stdout).unwrap().lines();
        assert_eq!(
            Path::new(lines.next().unwrap()).canonicalize().unwrap(),
            fixture.cwd.canonicalize().unwrap()
        );
        assert_eq!(
            lines.collect::<Vec<_>>(),
            ["0", "new", "change", "two words", ""]
        );
        assert_eq!(result.stderr, b"validator diagnostic\n");
    }
}
