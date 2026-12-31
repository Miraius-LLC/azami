use tokio::process::Command;

/// Run a test that constructs a real Worker observer in an isolated process.
pub(super) async fn run_isolated(case: &str) -> bool {
    const CHILD: &str = "AZAMI_TEST_ISOLATED_AGENT_ENVIRONMENT";
    if std::env::var_os(CHILD).as_deref() == Some(std::ffi::OsStr::new(case)) {
        return false;
    }

    let root = tempfile::tempdir_in("/tmp").unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", case, "--include-ignored"])
        .env(CHILD, case)
        .env("HOME", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_DATA_HOME", root.path().join("data"))
        .env("XDG_STATE_HOME", root.path().join("state"))
        .env("XDG_RUNTIME_DIR", root.path().join("runtime"))
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .kill_on_drop(true)
        .output()
        .await
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed;"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    true
}
