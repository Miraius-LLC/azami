//! Launches with a stand-in Claude Code that runs the start hook it was given.

use std::{
    fs,
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};

use tokio::{process::Child, task::JoinHandle, time::timeout};

use super::*;
use crate::windows_registration::LaunchRegistry;

const TESTS: &str = "windows_claude::launcher::tests";
const DIRECTORY: &str = "FIXTURE_CLAUDE_DIRECTORY";
const WORKER: &str = "FIXTURE_CLAUDE_WORKER";
const SEARCH_PATH: &str = "FIXTURE_CLAUDE_SEARCH_PATH";
const CONVERSATION_VARIABLES: [&str; 2] = ["CLAUDECODE", "CLAUDE_CODE_SESSION_ID"];
const DEADLINE: Duration = Duration::from_secs(30);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The arguments after `--`, which the test harness treats as name filters.
fn entry_arguments() -> Option<Vec<String>> {
    let arguments = std::env::args().skip_while(|argument| argument != "--");
    let arguments: Vec<_> = arguments.skip(1).collect();
    (!arguments.is_empty()).then_some(arguments)
}

fn entry(name: &str) -> [String; 3] {
    ["--exact".into(), format!("{TESTS}::{name}"), "--".into()]
}

/// Wait for a file another process writes, and take its content.
async fn take(path: &Path) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        // A rename makes the complete content visible at once.
        if let Ok(content) = fs::read_to_string(path) {
            fs::remove_file(path).unwrap();
            return content;
        }
        assert!(Instant::now() < deadline, "no {}", path.display());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn give(path: &Path, content: &str) {
    let partial = path.with_extension("partial");
    fs::write(&partial, content).unwrap();
    fs::rename(partial, path).unwrap();
}

/// Claude Code's side: run the hook from `--settings` exactly as it was given.
#[tokio::test]
async fn stand_in_claude() {
    let Some(arguments) = entry_arguments() else {
        return;
    };
    let directory = PathBuf::from(std::env::var_os(DIRECTORY).unwrap());
    assert!(
        CONVERSATION_VARIABLES
            .iter()
            .all(|name| std::env::var_os(name).is_none())
    );
    let value = |name: &str| {
        let position = arguments.iter().position(|argument| argument == name);
        arguments[position.unwrap() + 1].clone()
    };
    let settings: serde_json::Value = serde_json::from_str(&value("--settings")).unwrap();
    let hook = &settings["hooks"]["SessionStart"][0]["hooks"][0];
    let hook_arguments: Vec<String> = serde_json::from_value(hook["args"].clone()).unwrap();
    let mut interrupts = tokio::signal::windows::ctrl_c().unwrap();
    give(
        &directory.join("started"),
        &serde_json::json!({
            "pid": std::process::id(),
            "conversation": value("--session-id"),
            "pipe": hook_arguments.last().unwrap(),
        })
        .to_string(),
    );
    let requests = directory.join("request");
    loop {
        let request = tokio::select! {
            request = take(&requests) => request,
            _ = interrupts.recv() => {
                give(&directory.join("interrupted"), "");
                continue;
            }
        };
        match request.split_once(' ').unwrap_or((&request, "")) {
            ("hook", conversation) => {
                let mut hook = Command::new(hook["command"].as_str().unwrap())
                    .args(&hook_arguments)
                    .stdin(Stdio::piped())
                    .spawn()
                    .unwrap();
                let input = start_hook_input(conversation);
                let mut stdin = hook.stdin.take().unwrap();
                stdin.write_all(&input).await.unwrap();
                drop(stdin);
                let status = hook.wait().await.unwrap();
                give(&directory.join("answer"), &status.success().to_string());
            }
            ("leave-descendant", _) => {
                let child = Command::new(std::env::current_exe().unwrap())
                    .args(entry("stand_in_server"))
                    .arg("serve")
                    .stdin(Stdio::null())
                    .spawn()
                    .unwrap();
                give(&directory.join("answer"), &child.id().unwrap().to_string());
            }
            ("interrupt", _) => {
                // Every process that shares this hidden console receives the event.
                let signal = "Add-Type -Name K -Namespace F -MemberDefinition \
                    '[DllImport(\"kernel32.dll\")] public static extern bool \
                    GenerateConsoleCtrlEvent(uint e, uint g);'; \
                    [void][F.K]::GenerateConsoleCtrlEvent(0, 0)";
                let _ = Command::new("powershell.exe")
                    .args(["-NoProfile", "-NonInteractive", "-Command", signal])
                    .stdin(Stdio::null())
                    .spawn()
                    .unwrap();
            }
            ("exit", _) => return,
            (other, _) => panic!("unknown request {other}"),
        }
    }
}

fn start_hook_input(conversation: &str) -> Vec<u8> {
    serde_json::json!({
        "hook_event_name": "SessionStart",
        "source": "startup",
        "session_id": conversation,
    })
    .to_string()
    .into_bytes()
}

#[tokio::test]
async fn stand_in_hook() {
    if let Some(arguments) = entry_arguments() {
        report_start(Path::new(arguments.last().unwrap()))
            .await
            .unwrap();
    }
}

/// A development server that Claude Code leaves running.
#[tokio::test]
async fn stand_in_server() {
    if entry_arguments().is_some() {
        take(&PathBuf::from(std::env::var_os(DIRECTORY).unwrap()).join("stop-server")).await;
    }
}

/// A launcher in its own process, so a test can end it or interrupt its console.
#[tokio::test]
async fn stand_in_launcher() {
    if entry_arguments().is_some() {
        let worker = PathBuf::from(std::env::var_os(WORKER).unwrap());
        let claude = match std::env::var_os(SEARCH_PATH) {
            Some(search_path) => claude_executable(&search_path).unwrap(),
            None => std::env::current_exe().unwrap(),
        };
        assert!(launch(&claude, &worker).await.unwrap().success());
    }
}

async fn launch(claude: &Path, worker: &Path) -> Result<ExitStatus, LaunchError> {
    let claude_arguments = entry("stand_in_claude");
    let hook_arguments = entry("stand_in_hook");
    run(
        Programs {
            claude,
            claude_arguments: &claude_arguments.each_ref().map(String::as_str),
            hook_arguments: &hook_arguments.each_ref().map(String::as_str),
        },
        worker,
    )
    .await
}

/// A Worker that only registers launches.
struct Worker {
    path: PathBuf,
    registry: Arc<LaunchRegistry>,
    serving: JoinHandle<()>,
}

impl Worker {
    fn start() -> Self {
        let path = PathBuf::from(format!(r"\\.\pipe\azami-fixture-worker-{}", Uuid::new_v4()));
        let listener = listen(&path).unwrap();
        let azami = image(&std::env::current_exe().unwrap()).unwrap();
        let registry = Arc::new(LaunchRegistry::new(azami));
        let held = Arc::clone(&registry);
        let serving = tokio::spawn(async move {
            let mut launches = tokio::task::JoinSet::new();
            while let Ok(launcher) = listener.accept().await {
                let registry = Arc::clone(&held);
                launches.spawn(async move { registry.serve(launcher).await });
            }
        });
        Self {
            path,
            registry,
            serving,
        }
    }

    fn registered(&self) -> usize {
        self.registry.launches().borrow().len()
    }

    async fn wait_registered(&self, count: usize) {
        timeout(
            DEADLINE,
            self.registry
                .launches()
                .wait_for(|launches| launches.len() == count),
        )
        .await
        .unwrap_or_else(|_| panic!("{} launches registered, not {count}", self.registered()))
        .unwrap();
    }
}

struct Started {
    pid: u32,
    conversation: String,
    pipe: PathBuf,
}

/// One launcher process, its stand-in Claude Code, and the folder they share.
struct Fixture {
    directory: tempfile::TempDir,
    launcher: Child,
    claude: Started,
}

impl Fixture {
    async fn start(worker: &Worker) -> Self {
        Self::start_from(worker, None).await
    }

    /// Start the Claude Code found on `search_path`, or the stand-in directly.
    async fn start_from(worker: &Worker, search_path: Option<&Path>) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let mut launcher = Command::new(std::env::current_exe().unwrap());
        if let Some(search_path) = search_path {
            launcher.env(SEARCH_PATH, search_path);
        }
        let launcher = launcher
            .args(entry("stand_in_launcher"))
            .arg("launch")
            .env(DIRECTORY, directory.path())
            .env(WORKER, &worker.path)
            .envs(CONVERSATION_VARIABLES.map(|name| (name, "outer")))
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let started: serde_json::Value =
            serde_json::from_str(&take(&directory.path().join("started")).await).unwrap();
        Self {
            launcher,
            claude: Started {
                pid: started["pid"].as_u64().unwrap().try_into().unwrap(),
                conversation: started["conversation"].as_str().unwrap().into(),
                pipe: started["pipe"].as_str().unwrap().into(),
            },
            directory,
        }
    }

    fn request(&self, request: &str) {
        give(&self.directory.path().join("request"), request);
    }

    /// Run the hook for a conversation. Returns whether the launcher accepted it.
    async fn hook(&self, conversation: &str) -> bool {
        self.request(&format!("hook {conversation}"));
        take(&self.directory.path().join("answer")).await == "true"
    }

    async fn confirm(&self, worker: &Worker, count: usize) {
        assert!(self.hook(&self.claude.conversation).await);
        worker.wait_registered(count).await;
    }

    async fn launcher_exits(&mut self) {
        let status = timeout(DEADLINE, self.launcher.wait())
            .await
            .expect("the launcher outlived Claude Code")
            .unwrap();
        assert!(status.success(), "the launcher or the stand-in failed");
    }

    async fn exit(mut self) {
        self.request("exit");
        self.launcher_exits().await;
    }
}

#[tokio::test]
async fn a_launch_is_registered_from_its_first_conversation_until_claude_exits() {
    let worker = Worker::start();
    let first = Fixture::start(&worker).await;
    let second = Fixture::start(&worker).await;
    assert_eq!(worker.registered(), 0);
    first.confirm(&worker, 1).await;
    second.confirm(&worker, 2).await;
    first.exit().await;
    worker.wait_registered(1).await;
    second.exit().await;
    worker.wait_registered(0).await;
}

#[tokio::test]
async fn another_conversation_is_refused_and_the_right_one_still_registers() {
    let worker = Worker::start();
    let fixture = Fixture::start(&worker).await;
    assert!(!fixture.hook(&Uuid::new_v4().to_string()).await);
    assert_eq!(worker.registered(), 0);
    fixture.confirm(&worker, 1).await;
    fixture.exit().await;
}

#[tokio::test]
async fn a_neighboring_window_is_refused_and_the_right_hook_still_registers() {
    let worker = Worker::start();
    let fixture = Fixture::start(&worker).await;
    // This test process knows the pipe and the conversation but is not Claude's child.
    let azami = image(&std::env::current_exe().unwrap()).unwrap();
    let neighbor = connect(&fixture.claude.pipe, azami).await.unwrap();
    let report = start_hook_input(&fixture.claude.conversation);
    assert!(report_conversation(neighbor, &report).await.is_err());
    assert_eq!(worker.registered(), 0);
    fixture.confirm(&worker, 1).await;
    fixture.exit().await;
}

#[tokio::test]
async fn claude_exiting_without_a_report_ends_the_wait() {
    let worker = Worker::start();
    let mut fixture = Fixture::start(&worker).await;
    fixture.request("exit");
    fixture.launcher_exits().await;
    assert_eq!(worker.registered(), 0);
    let azami = image(&std::env::current_exe().unwrap()).unwrap();
    assert!(connect(&fixture.claude.pipe, azami).await.is_err());
}

#[tokio::test]
async fn a_server_claude_leaves_running_does_not_hold_the_launch() {
    let worker = Worker::start();
    let mut fixture = Fixture::start(&worker).await;
    fixture.confirm(&worker, 1).await;
    fixture.request("leave-descendant");
    let server = take(&fixture.directory.path().join("answer")).await;
    let server = Process::open(server.parse().unwrap()).unwrap();
    fixture.request("exit");
    fixture.launcher_exits().await;
    worker.wait_registered(0).await;
    assert!(server.running());
    give(&fixture.directory.path().join("stop-server"), "");
    assert!(server.wait_for_exit(30_000).unwrap());
}

#[tokio::test]
async fn an_ended_launcher_leaves_claude_running_without_a_way_back() {
    let worker = Worker::start();
    let mut fixture = Fixture::start(&worker).await;
    fixture.confirm(&worker, 1).await;
    let claude = Process::open(fixture.claude.pid).unwrap();
    fixture.launcher.kill().await.unwrap();
    worker.wait_registered(0).await;
    assert!(claude.running());
    assert!(!fixture.hook(&fixture.claude.conversation).await);
    assert_eq!(worker.registered(), 0);
    fixture.request("exit");
    assert!(claude.wait_for_exit(30_000).unwrap());
}

#[tokio::test]
async fn a_lost_worker_ends_only_the_registration() {
    let worker = Worker::start();
    let mut fixture = Fixture::start(&worker).await;
    fixture.confirm(&worker, 1).await;
    worker.serving.abort();
    worker.wait_registered(0).await;
    assert!(
        timeout(Duration::from_secs(2), fixture.launcher.wait())
            .await
            .is_err()
    );
    assert!(Process::open(fixture.claude.pid).unwrap().running());
    fixture.exit().await;
}

#[tokio::test]
async fn ctrl_c_reaches_claude_and_keeps_the_launcher() {
    let worker = Worker::start();
    let mut fixture = Fixture::start(&worker).await;
    fixture.confirm(&worker, 1).await;
    fixture.request("interrupt");
    take(&fixture.directory.path().join("interrupted")).await;
    assert!(
        timeout(Duration::from_secs(2), fixture.launcher.wait())
            .await
            .is_err()
    );
    assert_eq!(worker.registered(), 1);
    fixture.exit().await;
}

#[tokio::test]
async fn a_reused_process_id_is_not_the_launched_claude() {
    let worker = Worker::start();
    let fixture = Fixture::start(&worker).await;
    let launcher = Process::open(fixture.launcher.id().unwrap()).unwrap();
    let claude = Process::open(fixture.claude.pid).unwrap();
    let parents = parent_processes().unwrap();
    let parent = |pid| parents.get(&pid).copied();
    assert!(claude.descends_from(&launcher, parent));
    let mut earlier = launcher;
    earlier.birth -= 1;
    assert!(!claude.descends_from(&earlier, parent));
    fixture.exit().await;
}

#[tokio::test]
async fn a_failed_start_registers_nothing() {
    let worker = Worker::start();
    let directory = tempfile::tempdir().unwrap();
    let claude = directory.path().join("claude.exe");
    assert!(launch(&claude, &worker.path).await.is_err());
    // This file can be opened and identified, so the failure comes from starting it.
    fs::write(&claude, "not an executable").unwrap();
    assert!(launch(&claude, &worker.path).await.is_err());
    assert_eq!(worker.registered(), 0);
}

#[tokio::test]
async fn an_npm_installation_on_the_search_path_is_launched_and_registered() {
    let worker = Worker::start();
    let npm = tempfile::tempdir().unwrap();
    let executable = npm.path().join(NPM_EXECUTABLE);
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
    fs::write(npm.path().join("claude.cmd"), "@ECHO off").unwrap();
    let fixture = Fixture::start_from(&worker, Some(npm.path())).await;
    let claude = Process::open(fixture.claude.pid).unwrap();
    assert_eq!(claude.image().unwrap(), image(&executable).unwrap());
    fixture.confirm(&worker, 1).await;
    fixture.exit().await;
}
