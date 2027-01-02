#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    fs,
    io::{self, BufRead as _, Read as _},
    os::unix::{fs::PermissionsExt as _, net::UnixListener, process::CommandExt as _},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use nix::sys::signal::{SigSet, SigmaskHow, Signal as NixSignal, pthread_sigmask};
use rustix::{
    process::{
        Pid, Signal, WaitOptions, getpgrp, ioctl_tiocsctty, kill_process, kill_process_group,
        setsid, waitpid,
    },
    termios::{LocalModes, OptionalActions, tcgetattr, tcgetpgrp, tcsetattr, tcsetpgrp},
};
use tokio::signal::unix::{Signal as ChildChanges, SignalKind, signal};

#[path = "support/pairing_terminal.rs"]
#[allow(dead_code)]
mod pairing_terminal;

const FIXTURE_SECRET: &str = "fixture-only credential = pretend-app-server-secret";

const FIXTURE_ORIGIN: &str = "https://localhost:1/";

struct FixtureDirectory {
    directory: tempfile::TempDir,
    native_root: tempfile::TempDir,
}

impl FixtureDirectory {
    fn new() -> Self {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let home = directory.path();
        let receipt = azami_worker::hook_receipts::socket_path_for_runtime(Some(home)).unwrap();
        let credentials = azami_config::credential_directory(None, Some(home)).unwrap();
        let root = azami_worker::claude::native_codex_root(&receipt, &credentials, FIXTURE_ORIGIN);
        let native_root = tempfile::Builder::new()
            .prefix(root.file_name().unwrap())
            .rand_bytes(0)
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(root.parent().unwrap())
            .unwrap();
        Self {
            directory,
            native_root,
        }
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }
}

#[test]
fn codex_json_reports_a_conversation_without_an_interactive_terminal() {
    const THREAD: &str = "12345678-1234-4234-8234-123456789abc";
    let root = tempfile::tempdir().unwrap();
    executable_fixture::write_executable(
        root.path().join("codex"),
        r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) printf '%s\n' '{"id":1,"result":{}}' ;;
    *'"method":"initialized"'*) ;;
    *'"method":"thread/start"'*) printf '%s\n' '{"id":2,"result":{"thread":{"id":"12345678-1234-4234-8234-123456789abc"}}}' ;;
    *) exit 97 ;;
  esac
done
"#,
        0o700,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["--json", "agent", "create", "codex"])
        .env_clear()
        .env("HOME", root.path())
        .env("PATH", root.path())
        .current_dir(root.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let generation = body["result"]["launch_generation"].as_str().unwrap();
    assert_eq!(generation.len(), 32);
    assert!(generation.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(
        body,
        serde_json::json!({"result":{"thread_id":THREAD,"launch_generation":generation}})
    );
}

#[test]
fn managed_codex_rejects_profiles_before_launch() {
    let root = tempfile::tempdir().unwrap();
    executable_fixture::write_executable(
        root.path().join("codex"),
        "#!/bin/sh\n: > launched\n",
        0o700,
    );
    for (language, arguments, message) in [
        (
            "en",
            &["--profile", "restricted"][..],
            "Codex App Server does not support named profiles",
        ),
        (
            "ja",
            &["--profile=restricted"][..],
            "Codex App Server は名前付きプロファイルに対応していません",
        ),
        (
            "en",
            &[
                "-p",
                "restricted",
                "resume",
                "12345678-1234-4234-8234-123456789abc",
            ][..],
            "Codex App Server does not support named profiles",
        ),
        (
            "en",
            &["-prestricted"][..],
            "Codex App Server does not support named profiles",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .args(["--lang", language, "agent", "create", "codex", "--"])
            .args(arguments)
            .env_clear()
            .env("HOME", root.path())
            .env("PATH", root.path())
            .current_dir(root.path())
            .output()
            .unwrap();
        let report = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{arguments:?}: {report}");
        assert!(report.contains("invalid_arguments"), "{report}");
        assert!(report.contains(message), "{report}");
        assert!(!report.contains("\nnext:"), "{report}");
        assert!(!root.path().join("launched").exists());
    }
}

#[test]
fn terminal_finish_drains_output_larger_than_the_pty_buffer() {
    let mut terminal = pairing_terminal::Terminal::new();
    let child = Command::new("/bin/dd")
        .args(["if=/dev/zero", "bs=16384", "count=8"])
        .stdout(terminal.slave.try_clone().unwrap())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (output, screen) = terminal.finish_capturing(child);
    assert!(output.status.success());
    assert_eq!(screen.len(), 128 * 1024);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn managed_codex_launch_and_selected_resume_do_not_contact_the_owned_relay() {
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::UnixListener,
    };

    for (mode, value) in [
        ("FIXTURE_DEFAULT", "relay"),
        ("FIXTURE_SELECTED_RESUME", "1"),
    ] {
        let directory = FixtureDirectory::new();
        let runtime = directory.path().join("azami-hooks");
        fs::create_dir(&runtime).unwrap();
        let listener = UnixListener::bind(runtime.join("owned.sock")).unwrap();
        let (contacted, mut relay_contact) = tokio::sync::oneshot::channel();
        let relay = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            contacted.send(()).unwrap();
            let mut probe = vec![0; usize::from(stream.read_u16().await.unwrap())];
            stream.read_exact(&mut probe).await.unwrap();
            if probe == br#"{"kind":"probe"}"# {
                stream.write_all(b"\x01\x00\x05epoch").await.unwrap();
            }
        });

        let mut terminal = pairing_terminal::Terminal::new();
        let mut supervisor = start_fixture(directory.path(), &terminal, mode, value, "en");
        terminal.wait_output(&mut supervisor, "Fixture Codex TUI ready");
        terminal.send(b"x");
        terminal.wait_output(&mut supervisor, "Fixture launcher exited");
        assert!(terminal.finish(supervisor).status.success());

        assert!(
            matches!(
                relay_contact.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            ),
            "{mode} contacted the owned relay"
        );
        relay.abort();
        assert!(relay.await.unwrap_err().is_cancelled());
    }
}

const CODEX_INPUT: &[u8] = b"draft\x03\x1b[200~first line\nsecond line\x1b[201~\x04\r";

#[test]
fn default_codex_passes_terminal_input_to_the_tui_and_restores_termios() {
    let directory = FixtureDirectory::new();
    let mut terminal = pairing_terminal::Terminal::new();
    let mut supervisor = start_fixture(
        directory.path(),
        &terminal,
        "FIXTURE_DEFAULT",
        "input",
        "en",
    );
    terminal.wait_output(&mut supervisor, "Fixture Codex TUI ready");
    terminal.send(CODEX_INPUT);
    terminal.wait_output(&mut supervisor, "Fixture launcher exited");
    assert!(terminal.finish(supervisor).status.success());
}

#[test]
fn dedicated_codex_restores_foreground_and_termios_after_suspend() {
    for stop in ["group", "guardian-first", "cooperative", "tui"] {
        let directory = FixtureDirectory::new();
        let mut terminal = pairing_terminal::Terminal::new();
        let mut supervisor = start_fixture(directory.path(), &terminal, "FIXTURE_STOP", stop, "en");
        terminal.wait_output(&mut supervisor, "Fixture launcher resumed");
        terminal.send(b"x");
        terminal.wait_output(&mut supervisor, "Fixture launcher exited");
        let listener = fs::read_to_string(directory.path().join("listener")).unwrap();
        assert!(!Path::new(listener.trim()).parent().unwrap().exists());
        assert!(terminal.finish(supervisor).status.success());
    }
}

#[test]
fn dedicated_codex_reports_app_server_failure_after_restoring_the_terminal() {
    check_app_server_failure(
        "en",
        "exit status: 43",
        "Check the Codex configuration, then run the launch command again.",
        "Diagnostic: ",
    );
    check_app_server_failure(
        "ja",
        "終了コード 43",
        "Codex の設定を確認してから、起動コマンドを再実行してください。",
        "診断ファイル: ",
    );
}

fn check_app_server_failure(language: &str, status: &str, next: &str, diagnostic_label: &str) {
    let directory = FixtureDirectory::new();
    let uid = nix::unistd::geteuid().as_raw();
    let expected = directory
        .path()
        .join(format!("azami-codex-{uid}-last.stderr.log"));
    for failure in ["fresh", "resume"] {
        let mut terminal = pairing_terminal::Terminal::new();
        let mut supervisor = start_fixture(
            directory.path(),
            &terminal,
            "FIXTURE_FAILURE",
            failure,
            language,
        );
        if failure == "resume" {
            let before = terminal.wait_output(&mut supervisor, "Fixture failing TUI ready");
            assert!(!before.contains(FIXTURE_SECRET), "{before}");
            fs::write(directory.path().join("fail"), []).unwrap();
        }
        let output = terminal.wait_output(&mut supervisor, "Fixture launcher failed and restored");
        let phase = match (language, failure) {
            ("ja", "fresh") => "Codex App Server の起動に失敗しました",
            ("ja", _) => "Codex の実行中に Codex App Server が異常終了しました",
            (_, "fresh") => "Codex App Server failed during startup",
            _ => "Codex App Server failed while Codex was running",
        };
        assert!(output.contains(phase), "{output}");
        assert!(output.contains(status), "{output}");
        assert!(!output.contains(FIXTURE_SECRET), "{output}");
        assert!(output.contains(next), "{output}");
        assert!(!output.contains("The managed agent launch"), "{output}");
        if language != "ja" {
            let expected_english = format!(
                "agent_launch_failed: Azami could not run the managed agent. {phase} ({status}). {next} Diagnostic: {expected:?}"
            );
            assert!(output.contains(&expected_english), "{output}");
        }
        let diagnostic = output
            .split_once(&format!("{diagnostic_label}\""))
            .and_then(|(_, tail)| tail.split_once('"'))
            .map(|(file, _)| Path::new(file))
            .unwrap_or_else(|| panic!("missing diagnostic path: {output}"));
        assert_eq!(diagnostic, expected);
        assert_eq!(
            fs::metadata(diagnostic).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::read_to_string(diagnostic).unwrap(),
            format!("{FIXTURE_SECRET} ({failure})\n")
        );
        assert!(terminal.finish(supervisor).status.success());
    }
}

#[test]
fn codex_absent_from_path_is_reported_with_the_way_to_fix_it() {
    for (language, expected) in [
        (
            "en",
            "agent_launch_failed: Azami could not run the managed agent. Codex was not found on PATH. Install it, then run azami agent create codex again.",
        ),
        (
            "ja",
            "PATH に Codex が見つかりません。インストールしてから azami agent create codex を実行してください。",
        ),
    ] {
        let directory = FixtureDirectory::new();
        let mut terminal = pairing_terminal::Terminal::new();
        let mut supervisor = start_fixture(
            directory.path(),
            &terminal,
            "FIXTURE_FAILURE",
            "missing",
            language,
        );
        let output = terminal.wait_output(&mut supervisor, "Fixture launcher failed and restored");
        assert!(output.contains(expected), "{output}");
        assert!(terminal.finish(supervisor).status.success());
        let uid = nix::unistd::geteuid().as_raw();
        let diagnostic = format!("azami-codex-{uid}-last.stderr.log");
        assert!(!directory.path().join(diagnostic).exists());
    }
}

#[test]
fn failed_diagnostic_archive_does_not_block_the_next_launch() {
    let directory = FixtureDirectory::new();
    let uid = nix::unistd::geteuid().as_raw();
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let scope = tempfile::Builder::new()
        .prefix(&format!("azami-cn-{uid}-{}", &nonce[..20]))
        .rand_bytes(0)
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let launch = scope.path().join(format!("azami-codex-{nonce}"));
    fs::write(
        directory.path().join("same-launch"),
        launch.to_str().unwrap(),
    )
    .unwrap();
    fs::create_dir(
        directory
            .path()
            .join(format!("azami-codex-{uid}-last.stderr.log")),
    )
    .unwrap();

    let mut terminal = pairing_terminal::Terminal::new();
    let mut first = start_fixture(
        directory.path(),
        &terminal,
        "FIXTURE_FAILURE",
        "resume",
        "en",
    );
    terminal.wait_output(&mut first, "Fixture failing TUI ready");
    // The previous launcher archives alongside this directory. Leaving the
    // parent unwritable until it exits also covers interrupted cleanup.
    fs::set_permissions(scope.path(), fs::Permissions::from_mode(0o500)).unwrap();
    fs::write(directory.path().join("fail"), []).unwrap();
    let output = terminal.wait_output(&mut first, "Fixture launcher failed and restored");
    fs::set_permissions(scope.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(terminal.finish(first).status.success());
    let leftover_diagnostic = launch.join("app-server-running.stderr.log").exists();
    fs::remove_file(directory.path().join("ready")).unwrap();

    let mut terminal = pairing_terminal::Terminal::new();
    let mut next = start_fixture(directory.path(), &terminal, "FIXTURE_STOP", "group", "en");
    terminal.wait_output(&mut next, "Fixture launcher resumed");
    terminal.send(b"x");
    terminal.wait_output(&mut next, "Fixture launcher exited");
    assert!(terminal.finish(next).status.success());
    assert!(!launch.exists());
    assert!(!leftover_diagnostic);
    assert!(output.contains("while Codex was running"), "{output}");
    assert!(output.contains("exit status: 43"), "{output}");
    assert!(output.contains("Check the Codex configuration"), "{output}");
    assert!(!output.contains("Diagnostic:"), "{output}");
}

#[test]
fn explicit_placement_keeps_the_resume_intent() {
    use azami_plugin::{
        claude_process::{parent_process, process_arguments},
        unix_process::ManagedForeground,
    };

    let fixture = FixtureDirectory::new();
    let mut terminal = pairing_terminal::Terminal::new();
    let mut launcher = start_fixture(
        fixture.path(),
        &terminal,
        "FIXTURE_SELECTED_RESUME",
        "1",
        "en",
    );
    terminal.wait_output(&mut launcher, "Fixture Codex TUI ready");
    let tui = fs::read_to_string(fixture.path().join("ready"))
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let args = process_arguments(parent_process(tui).unwrap()).unwrap();
    let record = Path::new(&args[2]).join("launch.json");
    let selection = wait_for("the verified launch record", || {
        let launch: serde_json::Value = serde_json::from_slice(&fs::read(&record).ok()?).ok()?;
        serde_json::from_value::<Option<std::ffi::OsString>>(launch["selection"].clone()).ok()
    });
    terminal.send(b"x");
    terminal.wait_output(&mut launcher, "Fixture launcher exited");
    assert!(terminal.finish(launcher).status.success());

    let foreground = ManagedForeground::from_launcher((tui, std::num::NonZeroU64::MIN), &args);
    assert_eq!(
        foreground.resume.as_deref(),
        Some("12345678-1234-4234-8234-123456789abc")
    );
    let expected = azami_worker::claude::codex_placement::launch_selection(
        "run:fixture".into(),
        Some("reviewer".into()),
    );
    assert_eq!(args.get(5), Some(&expected));
    assert_eq!(selection, Some(expected));
}

#[test]
fn interrupted_placement_pin_does_not_block_relaunch() {
    let fixture = FixtureDirectory::new();
    let launch = fixture
        .native_root
        .path()
        .join(format!("azami-codex-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir(&launch).unwrap();
    fs::set_permissions(&launch, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(fixture.path().join("same-launch"), launch.to_str().unwrap()).unwrap();
    let mut writer = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "codex_fixture_process", "--nocapture"])
        .env_clear()
        .env("FIXTURE_MODE", "placement-writer")
        .current_dir(&launch)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = io::BufReader::new(writer.stdout.take().unwrap()).lines();
    assert!(output.any(|line| line.unwrap() == "Fixture placement staged"));
    writer.kill().unwrap();
    assert!(!writer.wait().unwrap().success());
    assert!(launch.join("placement.tmp-interrupted").exists());
    assert!(!launch.join("placement.json").exists());

    let mut terminal = pairing_terminal::Terminal::new();
    let mut launcher = start_fixture(fixture.path(), &terminal, "FIXTURE_STOP", "group", "en");
    terminal.wait_output(&mut launcher, "Fixture launcher resumed");
    terminal.send(b"x");
    terminal.wait_output(&mut launcher, "Fixture launcher exited");
    assert!(terminal.finish(launcher).status.success());
    assert!(!launch.exists());
}

fn start_fixture(
    directory: &Path,
    terminal: &pairing_terminal::Terminal,
    mode: &str,
    value: &str,
    language: &str,
) -> Child {
    executable_fixture::write_executable(
        directory.join("codex"),
        r#"#!/bin/sh
if [ -n "${FIXTURE_DEFAULT-}${FIXTURE_SELECTED_RESUME-}" ]; then
  [ -z "${AZAMI_OWNED_MCP_REFERENCE+x}${AZAMI_OWNED_MCP_ENDPOINT+x}" ] || exit 2
  [ -z "${CODEX_THREAD_ID+x}${CODEX_SESSION_ID+x}${CLAUDE_CODE_SESSION_ID+x}" ] || exit 2
fi
if [ -n "${FIXTURE_DEFAULT-}" ]; then
  case "$1" in
    app-server)
      [ "$#" -eq 5 ] && [ "$2" = --listen ] &&
      [ "$4" = -c ] && [ "$5" = thread_unload_delay_secs=2 ] || exit 2 ;;
    --remote)
    [ "$3" = -c ] && [ "$4" = notice.hide_rate_limit_model_nudge=true ] || exit 2
    if [ "$FIXTURE_DEFAULT" = relay ]; then
      [ "$5" = -c ] && [ "$6" = "shell_environment_policy.set.HERDR_PANE_ID=\"$HERDR_PANE_ID\"" ] || exit 2
      [ "$#" -eq 8 ] && [ "$7" = -c ] && [ "$8" = "shell_environment_policy.set.XDG_RUNTIME_DIR=\"$XDG_RUNTIME_DIR\"" ] || exit 2
    else
      [ "$#" -eq 6 ] && [ "$5" = -c ] && [ "$6" = "shell_environment_policy.set.XDG_RUNTIME_DIR=\"$XDG_RUNTIME_DIR\"" ] || exit 2
    fi ;;
    *) exit 2 ;;
  esac
fi
if [ -n "${FIXTURE_SELECTED_RESUME-}" ] && [ "$1" = app-server ]; then
  [ "$#" -eq 7 ] && [ "$2" = --listen ] &&
  [ "$4" = -c ] && [ "$5" = thread_unload_delay_secs=2 ] &&
  [ "$6" = -c ] && [ "$7" = notice.hide_rate_limit_model_nudge=false ] || exit 2
fi
if [ -n "${FIXTURE_SELECTED_RESUME-}" ] && [ "$1" = --remote ]; then
  [ "${#}" -eq 10 ] && [ "$3" = -c ] && [ "$4" = notice.hide_rate_limit_model_nudge=true ] &&
  [ "$5" = -c ] && [ "$6" = "shell_environment_policy.set.XDG_RUNTIME_DIR=\"$XDG_RUNTIME_DIR\"" ] &&
  [ "$7" = resume ] && [ "$9" = -c ] && [ "${10}" = notice.hide_rate_limit_model_nudge=false ] || exit 2
fi
export FIXTURE_MODE="$1"
if [ "$1" = --remote ]; then
  export FIXTURE_ADDRESS="$2"
else
  export FIXTURE_ADDRESS="${3-${2-}}"
fi
exec "$FIXTURE_TEST" --exact codex_fixture_process --nocapture
"#,
        0o700,
    );
    let executable = std::env::current_exe().unwrap();
    Command::new(&executable)
        .args(["--exact", "codex_fixture_supervisor", "--nocapture"])
        .env_clear()
        .env("FIXTURE_TEST", &executable)
        .env(
            "FIXTURE_AZAMI",
            std::env::var_os("AZAMI_MANAGED_CODEX_FIXTURE_BINARY")
                .unwrap_or_else(|| env!("CARGO_BIN_EXE_azami").into()),
        )
        .env(mode, value)
        .envs(
            (mode == "FIXTURE_DEFAULT" && value == "relay")
                .then_some(("HERDR_PANE_ID", "fixture:pane")),
        )
        // The launch command can itself run inside another conversation.
        .env("CLAUDE_CODE_SESSION_ID", "outer-claude")
        .env("CODEX_THREAD_ID", "outer-thread")
        .env("CODEX_SESSION_ID", "outer-session")
        .env("FIXTURE_LANG", language)
        .env("HOME", directory)
        .env("TMPDIR", directory)
        .env("XDG_RUNTIME_DIR", directory)
        .env("AZAMI_SERVER_URL", FIXTURE_ORIGIN)
        .env("PATH", directory)
        .current_dir(directory)
        .stdin(Stdio::from(terminal.slave.try_clone().unwrap()))
        .stdout(Stdio::from(terminal.slave.try_clone().unwrap()))
        .stderr(Stdio::from(terminal.slave.try_clone().unwrap()))
        .spawn()
        .unwrap()
}

#[tokio::test]
async fn codex_fixture_supervisor() {
    if std::env::var_os("FIXTURE_AZAMI").is_none() {
        return;
    }
    let failure = std::env::var("FIXTURE_FAILURE").ok();
    let same_launch = fs::read_to_string("same-launch").ok();
    let default_launch = std::env::var_os("FIXTURE_DEFAULT").is_some();
    let selected_resume = std::env::var_os("FIXTURE_SELECTED_RESUME").is_some();
    let invocation = match (same_launch.is_some(), default_launch, failure.as_deref()) {
        _ if selected_resume => {
            r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" agent create codex --team run:fixture --member reviewer -- resume 12345678-1234-4234-8234-123456789abc -c notice.hide_rate_limit_model_nudge=false"#
        }
        (true, _, _) => {
            r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" --azami-codex-owner "$FIXTURE_LAUNCH" "$FIXTURE_LANG" fixture"#
        }
        (false, true, _) | (false, false, Some("fresh" | "missing")) => {
            r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" --lang "$FIXTURE_LANG" agent create codex"#
        }
        (false, false, Some("resume")) => {
            r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" --lang "$FIXTURE_LANG" agent create codex -- resume 12345678-1234-4234-8234-123456789abc"#
        }
        _ => r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" agent create codex -- fixture"#,
    };
    if failure.as_deref() == Some("missing") {
        fs::remove_file("codex").unwrap();
    }
    let tty = io::stdin();
    let shell = setsid().unwrap();
    ioctl_tiocsctty(&tty).unwrap();
    let mode_flags = |mode: rustix::termios::Termios| {
        (
            mode.local_modes - LocalModes::PENDIN,
            mode.input_modes,
            mode.output_modes,
            mode.control_modes,
        )
    };
    let modes = || mode_flags(tcgetattr(&tty).unwrap());
    let original = modes();
    let mut child_changes = signal(SignalKind::child()).unwrap();
    let mut command = Command::new("/bin/sh");
    command.args(["-c", invocation]).process_group(0);
    if let Some(same_launch) = same_launch {
        command.env("FIXTURE_LAUNCH", same_launch);
    }
    let child = command.spawn().unwrap();
    let mut job = FixtureJob::new(child);
    job.wait_stopped(&mut child_changes, "initial shell stop")
        .await;
    set_foreground(shell, job.launcher);
    kill_process(job.launcher, Signal::CONT).unwrap();
    if let Some(failure) = failure {
        if failure == "resume" {
            wait_for("failing Codex TUI readiness", || {
                Path::new("ready").exists().then_some(())
            });
            job.codex = Some(tcgetpgrp(&tty).unwrap());
            job.descendant = Some(wait_for("separate TUI descendant", || {
                Pid::from_raw(fs::read_to_string("descendant").ok()?.parse().ok()?)
            }));
            println!("Fixture failing TUI ready");
        }
        assert_eq!(job.exit_status().code(), Some(1));
        assert_eq!(modes(), original);
        if let Some(pid) = job.descendant {
            nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid.as_raw_nonzero().get()), None)
                .expect("the TUI descendant must still exist after the launcher returns");
        }
        println!("Fixture launcher failed and restored");
        return;
    }
    let tui = wait_for("Codex TUI readiness", || {
        let pid = fs::read_to_string("ready").ok()?.parse().ok()?;
        Pid::from_raw(pid)
    });
    let codex = tcgetpgrp(&tty).unwrap();
    assert_ne!(codex, shell);
    assert_ne!(codex, job.launcher);
    job.codex = Some(codex);
    let raw = modes();
    assert!(!raw.0.contains(LocalModes::ICANON));
    if default_launch || selected_resume {
        println!("Fixture Codex TUI ready");
        job.wait_exit();
        assert_eq!(tcgetpgrp(&tty).unwrap(), job.launcher);
        assert_eq!(modes(), original);
        println!("Fixture launcher exited");
        return;
    }
    let stop = std::env::var("FIXTURE_STOP").unwrap();
    println!("Codex PTY fixture stop: {stop}");
    match stop.as_str() {
        "group" => kill_process_group(codex, Signal::STOP).unwrap(),
        "guardian-first" => stop_guardian_before_tui(codex, tui),
        "cooperative" => fs::write("stop", b"").unwrap(),
        "tui" => kill_process(tui, Signal::STOP).unwrap(),
        _ => unreachable!("unknown fixture stop"),
    }
    job.wait_stopped(&mut child_changes, "Codex foreground stop")
        .await;
    assert_eq!(tcgetpgrp(&tty).unwrap(), job.launcher);
    if stop == "guardian-first" {
        resume_guardian_before_tui(job.launcher, codex, tui);
    }
    set_foreground(job.launcher, shell);
    assert_eq!(modes(), original);
    kill_process(job.launcher, Signal::CONT).unwrap();
    job.wait_stopped(
        &mut child_changes,
        "launcher stop after background continue",
    )
    .await;
    assert_eq!(tcgetpgrp(&tty).unwrap(), shell);
    set_foreground(shell, job.launcher);
    kill_process(job.launcher, Signal::CONT).unwrap();
    let phase = std::fmt::from_fn(|f| {
        let foreground = tcgetpgrp(&tty);
        let raw_restored = tcgetattr(&tty).map(|mode| mode_flags(mode) == raw);
        let launcher = job.launcher;
        write!(
            f,
            "Codex foreground and raw mode after continue\n\
             last step: foreground assigned to launcher and foreground SIGCONT sent\n\
             foreground={foreground:?}, raw_restored={raw_restored:?}\n\
             launcher={launcher:?}, guardian/group={codex:?}, TUI={tui:?}\n\
             processes before cleanup (PID, PGID, STAT; missing PID not observable):\n{}",
            fixture_process_states(launcher, codex, tui),
        )
    });
    wait_for(phase, || {
        (tcgetpgrp(&tty) == Ok(codex) && modes() == raw).then_some(())
    });
    println!("Fixture launcher resumed");

    job.wait_exit();
    assert_eq!(modes(), original);
    println!("Fixture launcher exited");
}

#[test]
fn codex_fixture_process() {
    match std::env::var("FIXTURE_MODE").as_deref() {
        Ok("placement-writer") => {
            fs::write("placement.tmp-interrupted", b"[\"member\",").unwrap();
            println!("Fixture placement staged");
            loop {
                thread::park();
            }
        }
        Ok("app-server") => {
            let failure = std::env::var("FIXTURE_FAILURE").ok();
            let address = std::env::var("FIXTURE_ADDRESS").unwrap();
            let path = address.strip_prefix("unix://").unwrap();
            fs::write("listener", path).unwrap();
            if failure.as_deref() == Some("fresh") {
                fail_app_server();
            }
            let _listener = UnixListener::bind(path).unwrap();
            if failure.as_deref() == Some("resume") {
                wait_for("App Server failure request", || {
                    Path::new("fail").exists().then_some(())
                });
                fail_app_server();
            }
            loop {
                thread::park();
            }
        }
        Ok("--remote") => {
            let default_launch = std::env::var("FIXTURE_DEFAULT").ok();
            if default_launch.is_some() {
                let address = std::env::var("FIXTURE_ADDRESS").unwrap();
                let path = address.strip_prefix("unix://").unwrap();
                assert_eq!(path, fs::read_to_string("listener").unwrap());
                std::os::unix::net::UnixStream::connect(path).unwrap();
            }
            let mut tty = io::stdin().lock();
            let original = tcgetattr(&tty).unwrap();
            let mut raw = original.clone();
            raw.make_raw();
            tcsetattr(&tty, OptionalActions::Now, &raw).unwrap();
            let descendant = if std::env::var("FIXTURE_FAILURE").as_deref() == Ok("resume") {
                let child = Command::new("/bin/sleep")
                    .arg("30")
                    .process_group(0)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                fs::write("descendant", child.id().to_string()).unwrap();
                Some(child)
            } else {
                None
            };
            fs::write("ready", std::process::id().to_string()).unwrap();

            if std::env::var("FIXTURE_STOP").as_deref() == Ok("cooperative") {
                wait_for("cooperative stop request", || {
                    Path::new("stop").exists().then_some(())
                });
                tcsetattr(&tty, OptionalActions::Now, &original).unwrap();
                kill_process_group(getpgrp(), Signal::TSTP).unwrap();
                tcsetattr(&tty, OptionalActions::Now, &raw).unwrap();
            }
            let expected = if default_launch.as_deref() == Some("input") {
                CODEX_INPUT
            } else {
                b"x"
            };
            let mut input = vec![0; expected.len()];
            tty.read_exact(&mut input).unwrap();
            assert_eq!(input, expected);
            tcsetattr(&tty, OptionalActions::Now, &original).unwrap();
            if let Some(mut child) = descendant {
                child.wait().unwrap();
            }
        }
        _ => {}
    }
}

fn fail_app_server() -> ! {
    let stage = std::env::var("FIXTURE_FAILURE").unwrap();
    eprintln!("{FIXTURE_SECRET} ({stage})");
    std::process::exit(43)
}

fn stopped(pid: Pid) -> bool {
    let output = Command::new("/bin/ps")
        .args(["-o", "stat=", "-p", &pid.as_raw_pid().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .starts_with('T')
}

/// Stop the guardian first, so it can read the stop of its TUI only after it resumes.
fn stop_guardian_before_tui(guardian: Pid, tui: Pid) {
    kill_process(guardian, Signal::STOP).unwrap();
    wait_for("the guardian to stop", || stopped(guardian).then_some(()));
    kill_process_group(guardian, Signal::STOP).unwrap();
    wait_for("the TUI to stop", || stopped(tui).then_some(()));
}

/// Continue the group in the order that once made the guardian suspend it again:
/// the guardian runs while the TUI still looks stopped. The launcher stays stopped.
fn resume_guardian_before_tui(launcher: Pid, guardian: Pid, tui: Pid) {
    set_foreground(launcher, guardian);
    wait_for("the TUI to resume right after the guardian", || {
        let resumed = Instant::now();
        kill_process(guardian, Signal::CONT).unwrap();
        thread::sleep(Duration::from_millis(3));
        // A signal to the whole group would hide a second stop.
        kill_process(tui, Signal::CONT).unwrap();
        // The guardian waits 10 ms. A busy machine can stretch this gap past that.
        if resumed.elapsed() < Duration::from_millis(8) {
            return Some(());
        }
        stop_guardian_before_tui(guardian, tui);
        None
    });
    thread::sleep(Duration::from_millis(100));
    assert!(
        !stopped(guardian) && !stopped(tui),
        "the guardian suspended a resumed group"
    );
    stop_guardian_before_tui(guardian, tui);
    set_foreground(guardian, launcher);
}

fn set_foreground(previous: Pid, next: Pid) {
    let tty = io::stdin();
    assert_eq!(tcgetpgrp(&tty).unwrap(), previous);
    let mut blocked = SigSet::empty();
    blocked.add(NixSignal::SIGTTOU);
    let mut saved = SigSet::empty();
    pthread_sigmask(SigmaskHow::SIG_BLOCK, Some(&blocked), Some(&mut saved)).unwrap();
    let result = tcsetpgrp(&tty, next);
    pthread_sigmask(SigmaskHow::SIG_SETMASK, Some(&saved), None).unwrap();
    result.unwrap();
}

fn fixture_process_states(launcher: Pid, group: Pid, tui: Pid) -> String {
    let [launcher, group, tui] = [launcher, group, tui].map(|pid| pid.as_raw_pid().to_string());
    match Command::new("/bin/ps")
        .args(["-e", "-o", "pid=,pgid=,stat="])
        .output()
    {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| {
                let mut fields = line.split_whitespace();
                let pid = fields.next().unwrap_or_default();
                pid == launcher
                    || pid == group
                    || pid == tui
                    || fields.next() == Some(group.as_str())
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Ok(output) => format!("ps exited with {}", output.status),
        Err(error) => format!("could not inspect processes: {error}"),
    }
}

fn wait_for<T>(phase: impl std::fmt::Display, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(result) = check() {
            return result;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {phase}");
        thread::sleep(Duration::from_millis(10));
    }
}

struct FixtureJob {
    child: Child,
    launcher: Pid,
    codex: Option<Pid>,
    descendant: Option<Pid>,
    exited: bool,
}

impl FixtureJob {
    fn new(child: Child) -> Self {
        let launcher = Pid::from_raw(child.id().try_into().unwrap()).unwrap();
        Self {
            child,
            launcher,
            codex: None,
            descendant: None,
            exited: false,
        }
    }

    async fn wait_stopped(&mut self, child_changes: &mut ChildChanges, phase: &str) {
        // Darwin can make the stopped status waitable before suspending the task.
        // Its stop SIGCHLD follows suspension, when SIGCONT can take effect.
        let (_, status) = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                child_changes
                    .recv()
                    .await
                    .expect("receive child status change");
                let status = rustix::io::retry_on_intr(|| {
                    waitpid(
                        Some(self.launcher),
                        WaitOptions::NOHANG | WaitOptions::UNTRACED,
                    )
                })
                .unwrap();
                if let Some(status) = status {
                    break status;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {phase}"));
        self.exited = !status.stopped();
        assert!(!self.exited, "launcher exited before stopping: {status:?}");
    }

    fn wait_exit(&mut self) {
        let status = self.exit_status();
        assert!(status.success(), "{status}");
    }

    fn exit_status(&mut self) -> std::process::ExitStatus {
        let status = wait_for("launcher exit", || self.child.try_wait().unwrap());
        self.exited = true;
        status
    }
}

impl Drop for FixtureJob {
    fn drop(&mut self) {
        if let Some(descendant) = self.descendant {
            let _ = kill_process(descendant, Signal::KILL);
        }
        if !self.exited {
            if let Some(group) = self.codex {
                let _ = kill_process_group(group, Signal::KILL);
            }
            let _ = kill_process(self.launcher, Signal::CONT);
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _ = self.child.kill();
            let _ = self.child.try_wait();
        }
    }
}

#[cfg(unix)]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
