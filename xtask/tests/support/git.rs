//! Disposable repositories and subprocess-only environment poisoning.
use std::{collections::BTreeMap, ffi::OsStr, fs, path::Path, process::Command};

pub fn isolated_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    command
}

fn git(root: &Path, args: &[&str]) {
    assert!(
        isolated_command("git")
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "maintenance.auto=false",
                "-c",
                "gc.auto=0"
            ])
            .args(args)
            .current_dir(root)
            .output()
            .unwrap()
            .status
            .success()
    );
}

fn contents(root: &Path) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, files: &mut BTreeMap<std::path::PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_symlink() {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read_link(&path)
                        .unwrap()
                        .as_os_str()
                        .as_encoded_bytes()
                        .to_vec(),
                );
            } else if path.is_dir() {
                visit(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}

/// Run a selected test under hook-like Git variables, with no process-global mutation.
/// Returns false in the child so the caller can exercise its actual fixture.
pub fn in_decoy(test: &str) -> bool {
    if std::env::var_os("AZAMI_GIT_ISOLATION_CHILD").is_some() {
        return false;
    }
    let decoy = tempfile::tempdir().unwrap();
    git(decoy.path(), &["init", "-q", "-b", "decoy"]);
    git(decoy.path(), &["commit", "--allow-empty", "-qm", "Decoy"]);
    let before = contents(decoy.path());
    for extra_variables in [false, true] {
        let mut command = isolated_command(std::env::current_exe().unwrap());
        command
            .args(["--exact", test, "--nocapture"])
            .env("AZAMI_GIT_ISOLATION_CHILD", "1")
            .env("GIT_DIR", decoy.path().join(".git"))
            .env("GIT_INDEX_FILE", decoy.path().join(".git/index"));
        if extra_variables {
            command
                .env("GIT_COMMON_DIR", decoy.path().join(".git"))
                .env("GIT_WORK_TREE", decoy.path())
                .env("GIT_OBJECT_DIRECTORY", decoy.path().join(".git/objects"))
                .env(
                    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
                    decoy.path().join(".git/objects"),
                )
                .env("GIT_IMPLICIT_WORK_TREE", "0")
                .env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", "core.bare")
                .env("GIT_CONFIG_VALUE_0", "true")
                .env("GIT_CONFIG_PARAMETERS", "'core.bare'='true'");
        }
        let output = command.output().unwrap();
        let after = contents(decoy.path());
        let changed: std::collections::BTreeSet<_> = before
            .keys()
            .chain(after.keys())
            .filter(|key| before.get(*key) != after.get(*key))
            .collect();
        assert!(
            changed.is_empty(),
            "decoy changed: {changed:?}; child status: {}",
            output.status
        );
        assert!(
            output.status.success(),
            "child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    true
}
