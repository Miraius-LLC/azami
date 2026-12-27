//! Workspace-test scratch owned by the runner rather than individual fixtures.

use std::{
    io,
    process::{Command, ExitStatus},
};

pub(super) fn run(command: &mut Command) -> io::Result<ExitStatus> {
    let scratch = tempfile::Builder::new().prefix("azami-check-").tempdir()?;
    let status = command
        .env("TEMP", scratch.path())
        .env("TMP", scratch.path())
        .status();

    // SQLite can still hold files when a fixture drops its TempDir. After
    // nextest has exited, its test processes have released those handles.
    scratch.close()?;
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, path::Path};

    const FIXTURE: &str = "AZAMI_TEST_SCRATCH_CHILD";

    #[test]
    fn workspace_scratch_is_removed_after_a_failed_test_process() {
        let mut child = Command::new(env::current_exe().unwrap());
        child
            .args(["--exact", "windows_test_temp::tests::scratch_child"])
            .env(FIXTURE, "1");

        let status = run(&mut child).unwrap();
        assert_eq!(status.code(), Some(23));
        let scratch = child
            .get_envs()
            .find(|(name, _)| *name == "TEMP")
            .and_then(|(_, value)| value)
            .unwrap();
        assert!(!Path::new(scratch).exists());
    }

    #[test]
    fn scratch_child() {
        if env::var_os(FIXTURE).is_none() {
            return;
        }
        assert_eq!(env::var_os("TEMP"), env::var_os("TMP"));
        let fixture = env::temp_dir().join("fixture");
        fs::create_dir(&fixture).unwrap();
        fs::write(fixture.join("ledger.sqlite"), b"test data").unwrap();
        std::process::exit(23);
    }
}
