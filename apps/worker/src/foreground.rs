//! Verify local process ownership after the terminal reports its foreground facts.
pub mod antigravity;
mod shared;

#[cfg(target_os = "linux")]
use std::os::unix::fs::MetadataExt as _;
use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use azami_plugin::claude_process::{ProcessConversation, SweepProcessIds};

/// Verify a foreground process and return the native conversation ID.
pub fn foreground_conversation(
    pid: u32,
    claude: Option<&ProcessConversation>,
    sweep: Option<&SweepProcessIds>,
) -> Option<String> {
    use azami_plugin::claude_process::{process_arguments, process_stamp, worker_effective_uid};

    let uid = worker_effective_uid()?;
    if claude.is_none()
        && let Some(conversation) = antigravity::conversation(pid)
    {
        return Some(conversation);
    }
    let (generation, parent) = process_stamp(pid, uid)?;
    let terminal = process_terminal(pid, uid)?;
    if terminal.1 == 0 || terminal.1 != terminal.2 || terminal.3 {
        return None;
    }
    // A tool agent may inherit the same pane variables. Never treat a
    // descendant of another agent on the terminal as its replacement.
    let mut ancestor = parent;
    while ancestor > 1 {
        let Some((_, next)) = process_stamp(ancestor, uid) else {
            break;
        };
        if process_terminal(ancestor, uid).is_some_and(|tty| tty.0 == terminal.0)
            && process_arguments(ancestor)
                .and_then(|args| args.into_iter().next())
                .and_then(|arg| Path::new(&arg).file_name().map(std::ffi::OsStr::to_owned))
                .is_some_and(|name| name == "codex" || name == "claude")
        {
            return None;
        }
        ancestor = next;
    }
    let owner = if let Some(claude) = claude {
        let config = azami_plugin::claude_process::claude_process_config(pid)?;
        (claude.pid == pid
            && claude.generation == generation
            && claude.still_registered(&config, uid))
        .then(|| claude.session_id.clone())
    } else {
        codex_rollout_session(pid)
    }?;
    (verified_terminal_without_stopped_jobs(pid, sweep)
        && process_terminal(pid, uid) == Some(terminal)
        && process_stamp(pid, uid) == Some((generation, parent)))
    .then_some(owner)
}

fn codex_rollout_session(pid: u32) -> Option<String> {
    use azami_plugin::claude_process::claude_process_environment;

    let sessions = claude_process_environment(pid, |entries| {
        let mut home = None;
        let mut codex_home = None;
        for entry in entries {
            if let Some(value) = entry.strip_prefix(b"CODEX_HOME=") {
                codex_home = Some(Path::new(std::ffi::OsStr::from_bytes(value)).to_owned());
            } else if let Some(value) = entry.strip_prefix(b"HOME=") {
                home = Some(Path::new(std::ffi::OsStr::from_bytes(value)).to_owned());
            }
        }
        codex_home
            .filter(|path| !path.is_empty())
            .or_else(|| home.map(|home| home.join(".codex")))
            .filter(|path| path.is_absolute())
    })??
    .join("sessions")
    .canonicalize()
    .ok()?;
    let paths = codex_append_paths(pid)?;
    if codex_append_paths(pid)? != paths {
        return None;
    }
    let mut ids = paths
        .into_values()
        .filter_map(|path| {
            let name = path.strip_prefix(&sessions).ok()?.file_name()?.to_str()?;
            let stem = name.strip_circumfix("rollout-", ".jsonl")?;
            let id = stem.get(stem.len().checked_sub(36)?..)?;
            id.bytes()
                .enumerate()
                .all(|(i, byte)| match i {
                    8 | 13 | 18 | 23 => byte == b'-',
                    _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
                })
                .then(|| id.to_owned())
        })
        .collect::<BTreeSet<_>>();
    (ids.len() == 1).then(|| ids.pop_first()).flatten()
}

#[cfg(target_os = "linux")]
fn codex_append_paths(pid: u32) -> Option<BTreeMap<i32, PathBuf>> {
    codex_append_paths_in(&Path::new("/proc").join(pid.to_string()))
}

#[cfg(target_os = "linux")]
fn codex_append_paths_in(root: &Path) -> Option<BTreeMap<i32, PathBuf>> {
    let append = rustix::fs::OFlags::APPEND.bits();
    let mut paths = BTreeMap::new();
    for fd in std::fs::read_dir(root.join("fd")).ok()? {
        let fd = fd.ok()?;
        let info = std::fs::read_to_string(root.join("fdinfo").join(fd.file_name())).ok()?;
        let flags = u32::from_str_radix(
            info.lines()
                .find_map(|line| line.strip_prefix("flags:\t"))?,
            8,
        )
        .ok()?;
        if flags & append != 0 && flags & 3 != 0 {
            paths.insert(
                fd.file_name().to_str()?.parse().ok()?,
                std::fs::read_link(fd.path()).ok()?,
            );
        }
    }
    Some(paths)
}

#[cfg(target_os = "macos")]
fn codex_append_paths(pid: u32) -> Option<BTreeMap<i32, PathBuf>> {
    use proc_pidinfo::{
        Pid, ProcFDInfo, ProcFDType, VnodeFdInfoWithPath, proc_pidfdinfo, proc_pidinfo_list,
    };
    // Darwin exposes FWRITE and FAPPEND in the kernel file flags.
    const FWRITE_APPEND: u32 = 0x02 | 0x08;
    let pid = Pid(pid);
    let mut paths = BTreeMap::new();
    for fd in proc_pidinfo_list::<ProcFDInfo>(pid).ok()? {
        if fd.fd_type().ok()? == ProcFDType::VNODE {
            let vnode = proc_pidfdinfo::<VnodeFdInfoWithPath>(pid, fd.proc_fd).ok()??;
            if vnode.pfi.fi_openflags & FWRITE_APPEND == FWRITE_APPEND {
                let path = vnode.path().ok()?;
                if !path.is_absolute() {
                    return None;
                }
                paths.insert(fd.proc_fd.0, path.to_owned());
            }
        }
    }
    Some(paths)
}

fn verified_terminal_without_stopped_jobs(pid: u32, sweep: Option<&SweepProcessIds>) -> bool {
    use azami_plugin::claude_process::{process_ids, process_stamp, worker_effective_uid};

    let Some(uid) = worker_effective_uid() else {
        return false;
    };
    let Some(before) = process_stamp(pid, uid) else {
        return false;
    };
    let Some(terminal) = process_terminal(pid, uid) else {
        return false;
    };
    let (device, group, foreground, stopped) = terminal;
    let mut shared = sweep.and_then(|sweep| sweep.try_lock().ok());
    let fresh;
    let processes: &[u32] = if let Some(ids) = &mut shared {
        // The foreground process may have appeared after this sweep began reading.
        if ids.as_ref().is_some_and(|ids| !ids.contains(&pid)) {
            **ids = None;
        }
        ids.get_or_insert_with(process_ids)
    } else {
        fresh = process_ids();
        &fresh
    };
    group != 0
        && group == foreground
        && !stopped
        && processes.contains(&pid)
        && !processes
            .iter()
            .copied()
            .any(|other| process_terminal(other, uid).is_some_and(|job| job.0 == device && job.3))
        && process_terminal(pid, uid) == Some(terminal)
        && process_stamp(pid, uid) == Some(before)
}

#[cfg(target_os = "macos")]
fn process_terminal(pid: u32, uid: u32) -> Option<(u32, u32, u32, bool)> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};
    // Darwin sys/proc.h defines SSTOP as 4.
    const SSTOP: u32 = 4;
    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid)).ok()??;
    (info.pbi_pid.0 == pid && info.pbi_uid == uid && info.e_tdev != u32::MAX).then_some((
        info.e_tdev,
        info.pbi_pgid,
        info.e_tpgid,
        info.pbi_status == SSTOP,
    ))
}

#[cfg(target_os = "linux")]
fn process_terminal(pid: u32, uid: u32) -> Option<(u32, u32, u32, bool)> {
    let root = PathBuf::from("/proc").join(pid.to_string());
    if root.metadata().ok()?.uid() != uid {
        return None;
    }
    let stat = std::fs::read_to_string(root.join("stat")).ok()?;
    let mut fields = stat.rsplit_once(") ")?.1.split_ascii_whitespace();
    let stopped = matches!(fields.next()?, "T" | "t");
    let group = fields.nth(1)?.parse().ok()?;
    let device = fields.nth(1)?.parse::<i32>().ok()?;
    let foreground = fields.next()?.parse().ok()?;
    (device != 0).then_some((
        u32::from_ne_bytes(device.to_ne_bytes()),
        group,
        foreground,
        stopped,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncBufReadExt as _, BufReader},
        time::{Duration, Instant},
    };
    #[test]
    fn rollout_fixture_child() {
        use std::io::Write as _;
        use std::process::{Command, Stdio};

        let Some(path) = std::env::var_os("AZAMI_TEST_TERMINAL_ROLLOUT") else {
            return;
        };
        let _rollout = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        if let Some(child_rollout) = std::env::var_os("AZAMI_TEST_TERMINAL_CHILD_ROLLOUT") {
            assert!(
                Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "foreground::tests::rollout_fixture_child",
                        "--nocapture"
                    ])
                    .env("AZAMI_TEST_TERMINAL_ROLLOUT", child_rollout)
                    .env_remove("AZAMI_TEST_TERMINAL_CHILD_ROLLOUT")
                    .env(
                        "HOME",
                        std::env::var_os("AZAMI_TEST_TERMINAL_CHILD_HOME").unwrap()
                    )
                    .stdin(Stdio::inherit())
                    .stdout(Stdio::inherit())
                    .status()
                    .unwrap()
                    .success()
            );
        } else {
            let stopped = std::env::var_os("AZAMI_TEST_STOPPED_FOREGROUND_JOB").map(|_| {
                let child = Command::new("/bin/sh")
                    .args(["-c", "kill -STOP $$"])
                    .spawn()
                    .unwrap();
                let pid = rustix::process::Pid::from_raw(child.id().try_into().unwrap()).unwrap();
                let (_, status) =
                    rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::UNTRACED)
                        .unwrap()
                        .unwrap();
                assert!(status.stopped());
                child
            });
            println!("foreground={}", std::process::id());
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_line(&mut String::new()).unwrap();
            if let Some(mut child) = stopped {
                child.kill().unwrap();
                child.wait().unwrap();
            }
        }
    }

    #[tokio::test]
    async fn verifies_the_rollout_of_a_foreground_process() {
        check_foreground_rollout(false).await;
    }

    #[tokio::test]
    async fn rejects_a_foreground_conversation_with_a_stopped_job() {
        check_foreground_rollout(true).await;
    }

    async fn check_foreground_rollout(stopped_job: bool) {
        use std::process::Stdio;
        use tokio::{io::AsyncWriteExt as _, time::timeout_at};

        let directory = tempfile::tempdir().unwrap();
        let sessions = directory.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        let session = "00000000-0000-0000-0000-000000000001";
        let mut command = tokio::process::Command::new("/usr/bin/script");
        let launch = r#"exec "$AZAMI_TEST_FOREGROUND_EXECUTABLE" --exact foreground::tests::rollout_fixture_child --nocapture"#;
        #[cfg(target_os = "macos")]
        command.args(["-q", "/dev/null", "/bin/sh", "-c", launch]);
        #[cfg(target_os = "linux")]
        command.args(["-q", "-c", launch, "/dev/null"]);
        if stopped_job {
            command.env("AZAMI_TEST_STOPPED_FOREGROUND_JOB", "1");
        }
        let mut child = command
            .env("SHELL", "/bin/sh")
            .env("CODEX_HOME", directory.path())
            .env(
                "AZAMI_TEST_TERMINAL_ROLLOUT",
                sessions.join(format!("rollout-fixture-{session}.jsonl")),
            )
            .env(
                "AZAMI_TEST_FOREGROUND_EXECUTABLE",
                std::env::current_exe().unwrap(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
        let deadline = Instant::now() + Duration::from_secs(3);
        let pid = timeout_at(deadline, async {
            while let Some(line) = output.next_line().await.unwrap() {
                if let Some(pid) = line.trim().strip_prefix("foreground=") {
                    return pid.parse::<u32>().unwrap();
                }
            }
            panic!("the foreground process did not start");
        })
        .await
        .unwrap();
        let observed = foreground_conversation(pid, None, None);
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"done\n")
            .await
            .unwrap();
        assert!(
            timeout_at(deadline, child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
        assert_eq!(observed.as_deref(), (!stopped_job).then_some(session));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_incomplete_fd_scan_cannot_prove_the_rollout() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::create_dir(root.join("fd")).unwrap();
        std::fs::create_dir(root.join("fdinfo")).unwrap();
        std::os::unix::fs::symlink("/sessions/rollout.jsonl", root.join("fd/3")).unwrap();
        std::fs::write(root.join("fdinfo/3"), "flags:\t02001\n").unwrap();
        assert_eq!(codex_append_paths_in(root).unwrap().len(), 1);

        // One remaining candidate cannot stand in for a descriptor whose
        // flags or path disappeared during the scan.
        std::fs::File::create(root.join("fd/4")).unwrap();
        assert!(codex_append_paths_in(root).is_none());
        std::fs::write(root.join("fdinfo/4"), "flags:\t02001\n").unwrap();
        assert!(codex_append_paths_in(root).is_none());
    }

    #[tokio::test]
    async fn a_child_rollout_cannot_identify_the_foreground_codex() {
        use std::process::Stdio;

        let directory = tempfile::tempdir().unwrap();
        let parent = directory.path().join("parent");
        let child = directory.path().join("child");
        let outer_id = "00000000-0000-0000-0000-000000000001";
        let inner_id = "00000000-0000-0000-0000-000000000002";
        let rollout = |profile: &Path, id| {
            let sessions = profile.join(".codex/sessions");
            std::fs::create_dir_all(&sessions).unwrap();
            sessions.join(format!("rollout-2026-12-21T00-00-00-{id}.jsonl"))
        };
        let outer_rollout = rollout(&parent, outer_id);
        let inner_rollout = rollout(&child, inner_id);
        let mut outer = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "foreground::tests::rollout_fixture_child",
                "--nocapture",
            ])
            .env_remove("CODEX_HOME")
            .env("HOME", &parent)
            .env("AZAMI_TEST_TERMINAL_ROLLOUT", outer_rollout)
            .env("AZAMI_TEST_TERMINAL_CHILD_HOME", child)
            .env("AZAMI_TEST_TERMINAL_CHILD_ROLLOUT", inner_rollout)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut output = BufReader::new(outer.stdout.take().unwrap()).lines();
        let pid = tokio::time::timeout_at(deadline, async {
            while let Some(line) = output.next_line().await.unwrap() {
                if let Some(pid) = line.trim().strip_prefix("foreground=") {
                    return pid.parse::<u32>().unwrap();
                }
            }
            panic!("the inner fixture exited before reporting its PID");
        })
        .await
        .expect("the inner fixture did not report its PID before the deadline");
        let outer_session = codex_rollout_session(outer.id().unwrap());
        let inner_session = codex_rollout_session(pid);
        drop(outer.stdin.take());
        assert!(
            tokio::time::timeout_at(deadline, outer.wait())
                .await
                .expect("the rollout fixture did not exit before the deadline")
                .unwrap()
                .success()
        );
        assert_eq!(outer_session.as_deref(), Some(outer_id));
        assert_eq!(inner_session.as_deref(), Some(inner_id));
    }
}
