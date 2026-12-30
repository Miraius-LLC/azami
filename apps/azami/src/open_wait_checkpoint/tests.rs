use super::*;
use std::{
    fs::{self as std_fs, Permissions},
    os::unix::fs::{PermissionsExt as _, symlink},
    path::PathBuf,
    process::Command,
};

const KEY: &str = "wait";

fn private_fixture() -> tempfile::TempDir {
    // Checkpoints reject writable ancestors, including an arbitrary TMPDIR.
    tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap()
}

fn state_home(fixture: &tempfile::TempDir) -> PathBuf {
    fixture.path().canonicalize().unwrap().join("state")
}

fn pending(state_home: &Path, sequence: i64) -> PendingCheckpoint {
    PendingCheckpoint {
        checkpoint: Checkpoint::open(state_home, KEY.into()).unwrap(),
        position: Position {
            sequence,
            history_proof: [4; 32],
        },
    }
}

fn saved_sequence(state_home: &Path) -> Option<i64> {
    Checkpoint::open(state_home, KEY.into())
        .unwrap()
        .previous
        .map(|position| position.sequence)
}

#[test]
fn flush_failure_keeps_the_previous_position_and_concurrent_updates_are_preserved() {
    use azami_cli::Language::English;

    struct Unflushable;
    impl io::Write for Unflushable {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("fixture flush failure"))
        }
    }

    let fixture = private_fixture();
    let state_home = state_home(&fixture);
    finish(Vec::new(), Some(Ok(pending(&state_home, 1))), English).unwrap();
    assert!(finish(Unflushable, Some(Ok(pending(&state_home, 2))), English).is_err());
    assert_eq!(saved_sequence(&state_home), Some(1));

    let concurrent = pending(&state_home, 2);
    // A child between fork and exec may still hold the previous writer's lock FD.
    let previous_lock = std_fs::OpenOptions::new()
        .write(true)
        .open(state_home.join("azami/open-task-wait/wait.lock"))
        .unwrap();
    let previous_writer = ExclusiveFileLock::try_acquire(previous_lock).unwrap();
    let inherited_descriptor = previous_writer.duplicate_descriptor().unwrap();
    drop(previous_writer);

    finish(Vec::new(), Some(Ok(pending(&state_home, 3))), English).unwrap();
    assert_eq!(saved_sequence(&state_home), Some(3));
    drop(inherited_descriptor);
    finish(Vec::new(), Some(Ok(concurrent)), English).unwrap();
    assert_eq!(saved_sequence(&state_home), Some(3));
}

#[test]
fn saving_a_different_position_reports_a_concurrent_update() {
    let fixture = private_fixture();
    let state_home = state_home(&fixture);
    let first = pending(&state_home, 2);
    let same = pending(&state_home, 2);
    let later = pending(&state_home, 3);

    first.save().unwrap();
    same.save().unwrap();
    let error = later.save().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(saved_sequence(&state_home), Some(2));
}

#[test]
fn rejects_symlinked_or_writable_ancestors_and_non_private_files() {
    let fixture = private_fixture();
    let state_home = state_home(&fixture);
    pending(&state_home, 1).save().unwrap();
    let alias = state_home.with_extension("alias");
    symlink(&state_home, &alias).unwrap();
    assert!(Checkpoint::open(&alias, KEY.into()).is_err());

    let azami = state_home.join("azami");
    std_fs::set_permissions(&azami, Permissions::from_mode(0o777)).unwrap();
    assert!(Checkpoint::open(&state_home, KEY.into()).is_err());
    std_fs::set_permissions(&azami, Permissions::from_mode(0o700)).unwrap();

    let directory = azami.join("open-task-wait");
    std_fs::set_permissions(&directory, Permissions::from_mode(0o750)).unwrap();
    assert!(Checkpoint::open(&state_home, KEY.into()).is_err());
    std_fs::set_permissions(&directory, Permissions::from_mode(0o700)).unwrap();

    let position = directory.join("wait.json");
    std_fs::set_permissions(&position, Permissions::from_mode(0o644)).unwrap();
    assert!(Checkpoint::open(&state_home, KEY.into()).is_err());
    std_fs::set_permissions(&position, Permissions::from_mode(0o600)).unwrap();
    let moved = position.with_extension("original");
    std_fs::rename(&position, &moved).unwrap();
    symlink(&moved, &position).unwrap();
    assert!(Checkpoint::open(&state_home, KEY.into()).is_err());
}

#[test]
fn refuses_fifo_lock_on_load_and_save() {
    let fixture = private_fixture();
    let state_home = state_home(&fixture);
    let pending = pending(&state_home, 1);
    let lock = state_home.join("azami/open-task-wait/wait.lock");
    assert!(
        Command::new("mkfifo")
            .args(["-m", "600"])
            .arg(&lock)
            .status()
            .unwrap()
            .success()
    );
    assert!(Checkpoint::open(&state_home, KEY.into()).is_err());
    assert!(pending.save().is_err());
    std_fs::remove_file(lock).unwrap();
    assert_eq!(saved_sequence(&state_home), None);
}
