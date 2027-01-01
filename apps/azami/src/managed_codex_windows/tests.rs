use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

use azami_plugin::windows_process::Process;
use tokio::process::Command;

use super::{End, Started, run};

const FIXTURE: &str = "AZAMI_TEST_MANAGED_CODEX_FIXTURE";
const DEADLINE: Duration = Duration::from_secs(20);
const FAILURE: i32 = 23;

/// Run this test binary as one role of the launch.
fn fixture(directory: &Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "managed_codex_windows::tests::fixture_process",
            "--nocapture",
            "--",
        ])
        .env(FIXTURE, directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    command
}

fn wait_for(path: &Path) {
    let deadline = Instant::now() + DEADLINE;
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "{} did not appear",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn publish_pid(directory: &Path, role: &str) {
    let pending = directory.join(format!("{role}.pending"));
    std::fs::write(&pending, std::process::id().to_string()).unwrap();
    std::fs::rename(pending, directory.join(role)).unwrap();
}

/// Pin a role's process. The roles stay alive until the test ends them.
fn process(directory: &Path, role: &str) -> Process {
    let path = directory.join(role);
    wait_for(&path);
    Process::open(std::fs::read_to_string(path).unwrap().parse().unwrap()).unwrap()
}

fn assert_exited(processes: &[Process]) {
    for process in processes {
        assert!(
            process.wait_for_exit(5_000).unwrap(),
            "process {} outlived the launch",
            process.pid
        );
    }
}

fn leave_descendant(directory: &Path, role: &str) {
    // The role exits without waiting for this process, as Codex can.
    drop(
        fixture(directory)
            .args(["descendant", role])
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_for(&directory.join(role));
}

#[tokio::test]
async fn fixture_process() {
    let Some(directory) = std::env::var_os(FIXTURE).map(PathBuf::from) else {
        return;
    };
    let arguments: Vec<_> = std::env::args().skip_while(|arg| arg != "--").collect();
    let arguments: Vec<_> = arguments.iter().skip(1).map(String::as_str).collect();
    match arguments.as_slice() {
        ["launcher"] => {
            run(|| fixture(&directory), &[], |_: Started<'_>| ())
                .await
                .unwrap();
        }
        ["descendant", role] => {
            publish_pid(&directory, role);
            std::thread::sleep(DEADLINE * 2);
        }
        ["app-server", "--listen", address, ..] => {
            if directory.join("fail-startup").exists() {
                eprintln!("fixture startup diagnostic");
                std::process::exit(FAILURE);
            }
            leave_descendant(&directory, "server-descendant");
            publish_pid(&directory, "server");
            let socket = Path::new(address.strip_prefix("unix://").unwrap());
            std::fs::create_dir(socket.parent().unwrap()).unwrap();
            std::fs::write(socket, []).unwrap();
            wait_for(&directory.join("end-server"));
            eprintln!("fixture running diagnostic");
            std::process::exit(FAILURE);
        }
        ["--remote", address, ..] => {
            let socket = Path::new(address.strip_prefix("unix://").unwrap());
            assert!(socket.exists());
            leave_descendant(&directory, "terminal-descendant");
            publish_pid(&directory, "terminal");
            wait_for(&directory.join("end-terminal"));
        }
        other => panic!("unexpected Codex arguments: {other:?}"),
    }
}

/// End one role after the launch is registered, then return every pinned process.
async fn launch_until(directory: &Path, end: &str) -> (End, Vec<Process>, PathBuf) {
    let (send, started) = tokio::sync::oneshot::channel();
    let finish = async {
        let (socket, server, terminal): (PathBuf, u32, u32) = started.await.unwrap();
        let directory = directory.to_owned();
        let end = directory.join(end);
        let processes = tokio::task::spawn_blocking(move || {
            let processes = [
                "server",
                "server-descendant",
                "terminal",
                "terminal-descendant",
            ]
            .map(|role| process(&directory, role));
            assert_eq!((processes[0].pid, processes[2].pid), (server, terminal));
            std::fs::write(end, []).unwrap();
            processes
        })
        .await
        .unwrap();
        (Vec::from(processes), socket)
    };
    let launch = run(
        || fixture(directory),
        &[],
        |launch: Started<'_>| {
            send.send((launch.socket.to_owned(), launch.server, launch.terminal))
                .unwrap();
        },
    );
    let (end, (processes, socket)) =
        tokio::time::timeout(DEADLINE, async { tokio::join!(launch, finish) })
            .await
            .expect("the launch did not end with its process");
    (end.unwrap(), processes, socket)
}

#[tokio::test]
async fn leaving_the_terminal_stops_the_server_and_every_descendant() {
    let fixture = tempfile::tempdir().unwrap();
    let (end, processes, socket) = launch_until(fixture.path(), "end-terminal").await;
    assert!(matches!(end, End::Terminal(status) if status.success()));
    assert_exited(&processes);
    let launch = socket.ancestors().nth(2).unwrap();
    assert!(!launch.exists(), "{} was left behind", launch.display());
}

// One test covers both failures because they share the saved diagnostic's path.
#[tokio::test]
async fn a_failed_server_ends_the_launch_and_keeps_its_diagnostic() {
    let running = tempfile::tempdir().unwrap();
    let (end, processes, _) = launch_until(running.path(), "end-server").await;
    let End::ServerRunning(exit) = end else {
        panic!("unexpected end: {end:?}");
    };
    assert_exited(&processes);
    assert_eq!(exit.status.unwrap().code(), Some(FAILURE));
    let diagnostic = std::fs::read_to_string(exit.diagnostic.unwrap()).unwrap();
    assert!(diagnostic.contains("fixture running diagnostic"));

    let startup = tempfile::tempdir().unwrap();
    std::fs::write(startup.path().join("fail-startup"), []).unwrap();
    let end = run(
        || fixture(startup.path()),
        &[],
        |_: Started<'_>| panic!("registered a launch without a server"),
    )
    .await
    .unwrap();
    let End::ServerStartup(exit) = end else {
        panic!("unexpected end: {end:?}");
    };
    assert_eq!(exit.status.unwrap().code(), Some(FAILURE));
    let diagnostic = std::fs::read_to_string(exit.diagnostic.unwrap()).unwrap();
    assert!(diagnostic.contains("fixture startup diagnostic"));
    assert!(!startup.path().join("terminal").exists());
}

#[tokio::test]
async fn terminating_the_launcher_stops_both_processes_and_every_descendant() {
    let directory = tempfile::tempdir().unwrap();
    let mut launcher = fixture(directory.path())
        .arg("launcher")
        // A terminated launcher cannot remove its directory. Keep it in the fixture.
        .env("TMP", directory.path())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let processes = [
        "server",
        "server-descendant",
        "terminal",
        "terminal-descendant",
    ]
    .map(|role| process(directory.path(), role));
    launcher.kill().await.unwrap();
    assert_exited(&processes);
}

#[tokio::test]
async fn the_caller_cannot_choose_another_server() {
    let error = run(
        || panic!("started Codex"),
        &["--remote".into(), "unix://other".into()],
        |_: Started<'_>| (),
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}
