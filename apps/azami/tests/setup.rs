#[cfg(all(unix, feature = "bundled-herdr"))]
#[path = "support/herdr_registration.rs"]
mod herdr_registration;

#[cfg(unix)]
#[allow(dead_code)]
#[path = "support/pairing_terminal.rs"]
mod pairing_terminal;
#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "macos", target_os = "linux")
))]
#[path = "support/socket.rs"]
mod socket_fixture;

#[path = "support/skill_discovery.rs"]
mod skill_discovery;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
#[cfg(unix)]
use std::{io::Write as _, os::unix::fs::PermissionsExt as _};

use serde_json::Value;

fn setup_root() -> tempfile::TempDir {
    // setup_env puts the receipt socket's runtime directory under this root.
    #[cfg(unix)]
    let root = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    #[cfg(windows)]
    let root = azami_config::test_fixtures::windows_profile().unwrap();
    #[cfg(not(any(unix, windows)))]
    let root = tempfile::tempdir().unwrap();
    skill_discovery::isolate_skill_discovery(root.path());
    root
}

fn env(root: &Path, agents: &[&str]) -> Command {
    setup_env(Command::new(env!("CARGO_BIN_EXE_azami")), root, agents)
}

#[test]
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn unattended_full_setup_saves_only_a_missing_machine_name() {
    let root = setup_root();
    let config = root.path().join("home/.config");
    let worker = config.join("azami/worker.toml");
    fs::create_dir_all(worker.parent().unwrap()).unwrap();
    let original = "# keep this comment\n[worker]\nheartbeat_interval_ms = 500 # keep this too\n";
    fs::write(&worker, original).unwrap();
    #[cfg(unix)]
    fs::set_permissions(&worker, fs::Permissions::from_mode(0o640)).unwrap();
    #[cfg(unix)]
    let hostname = sysinfo::System::host_name().unwrap();
    #[cfg(windows)]
    let hostname = std::env::var("COMPUTERNAME").unwrap();
    let expected = hostname.trim_suffix(".local");
    let run = || {
        env(root.path(), &[])
            .env("COMPUTERNAME", &hostname)
            .args(["setup", "--yes", "--json"])
            .output()
            .unwrap()
    };
    result(&run());
    assert_eq!(
        azami_config::worker_display_name(None, Some(&config), None)
            .unwrap()
            .as_deref(),
        Some(expected),
    );
    let saved = fs::read_to_string(&worker).unwrap();
    assert!(saved.starts_with(original), "{saved}");
    #[cfg(unix)]
    assert_eq!(
        fs::metadata(&worker).unwrap().permissions().mode() & 0o777,
        0o640
    );
    for existing in ["", "Chosen name"] {
        let unchanged = format!("{original}display_name = '{existing}' # existing name\n");
        fs::write(&worker, &unchanged).unwrap();
        result(&run());
        assert_eq!(fs::read_to_string(&worker).unwrap(), unchanged);
    }
    let malformed = "[worker\ndisplay_name = 'Do not rewrite'";
    fs::write(&worker, malformed).unwrap();
    assert!(!run().status.success());
    assert_eq!(fs::read_to_string(&worker).unwrap(), malformed);
    #[cfg(windows)]
    {
        fs::remove_file(&worker).unwrap();
        result(
            &env(root.path(), &[])
                .args(["setup", "--yes", "--json"])
                .output()
                .unwrap(),
        );
        assert!(!worker.exists());
    }
}

#[test]
#[cfg(unix)]
fn interactive_full_setup_offers_a_name_before_saving() {
    use azami_config::{
        CredentialScope, CredentialStore, CredentialTarget, OsKeyring, SecretString,
    };

    let root = setup_root();
    let config = root.path().join("home/.config");
    let worker = config.join("azami/worker.toml");
    let (mut terminal, mut child) =
        spawn_setup(env(root.path(), &[]).args(["--lang", "en", "setup"]));
    terminal.wait_output(&mut child, "Esc Cancel");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    let hostname = sysinfo::System::host_name().unwrap();
    let name = hostname.trim_suffix(".local");
    let prompt = format!("Name of this machine [{name}]");
    let screen = terminal.wait_output(&mut child, &prompt);
    assert!(screen.contains("Authorized readers on this Server can see this name."));
    println!("{}", screen.replace(name, "Machine"));
    assert!(!worker.exists());
    terminal.send(b"\r");
    let output = terminal.finish(child);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        azami_config::worker_display_name(None, Some(&config), None)
            .unwrap()
            .as_deref(),
        Some(name),
    );

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    CredentialStore::new(Some(root.path().join("data/azami/credentials")), OsKeyring)
        .save_enrollment(&target, Ok(SecretString::from("fixture-worker-credential")))
        .unwrap();
    let (mut terminal, mut child) = spawn_setup(
        env(root.path(), &[])
            .env("AZAMI_SERVER_URL", origin)
            .args(["--lang", "en", "setup"]),
    );
    let checklist = terminal.wait_output(&mut child, "Esc Cancel");
    if checklist.contains("[x] Worker service") {
        terminal.send(b" ");
    }
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    terminal.wait_output(&mut child, &prompt);
    terminal.send(b"Review room\r");
    let output = terminal.finish(child);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("Machine name saved (Review room)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("same command and configuration"),
        "{stdout}"
    );
    assert!(!stdout.contains("Register this machine"), "{stdout}");
    println!("{stdout}");
}

#[test]
#[cfg(not(windows))]
fn config_show_reports_hook_status_and_source_without_changes() {
    let root = setup_root();
    let show = || {
        result(
            &env(root.path(), &[])
                .args(["config", "show", "--json"])
                .output()
                .unwrap(),
        )
    };
    let home = root.path().join("home");
    let claude = home.join(".claude/settings.json");
    let codex = home.join(".codex/hooks.json");
    assert_eq!(
        show()["settings"]["hooks.claude.user_settings"]["value"],
        "not_configured"
    );
    assert!(!claude.exists() && !codex.exists());
    result(
        &env(root.path(), &[])
            .args(["hooks", "install", "--agent", "claude", "--json"])
            .output()
            .unwrap(),
    );
    let installed = fs::read(&claude).unwrap();
    fs::create_dir_all(codex.parent().unwrap()).unwrap();
    fs::write(&codex, "unclosed JSON with private marker").unwrap();
    let config = show();
    assert_eq!(
        config["settings"]["hooks.claude.user_settings"]["value"],
        "configured"
    );
    assert_eq!(
        config["settings"]["hooks.claude.user_settings"]["source"]["path"],
        Path::new("~")
            .join(".claude")
            .join("settings.json")
            .to_string_lossy()
            .as_ref()
    );
    assert_eq!(
        config["settings"]["hooks.codex.user_settings"]["value"],
        "unavailable"
    );
    assert!(!config.to_string().contains("private marker"));
    assert_eq!(fs::read(&claude).unwrap(), installed);
    assert_eq!(
        fs::read_to_string(&codex).unwrap(),
        "unclosed JSON with private marker"
    );
}

#[cfg(all(unix, feature = "bundled-herdr"))]
fn install_herdr_fixture(package: &Path) -> (PathBuf, PathBuf) {
    let executable = package.join("bin/azami");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    let compiled = env!("CARGO_BIN_EXE_azami");
    if fs::hard_link(compiled, &executable).is_err() {
        executable_fixture::copy_executable(compiled, &executable);
    }
    let manifest = package.join("share/azami/herdr/herdr-plugin.toml");
    fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/herdr/popup");
    for name in ["herdr-plugin.toml", "open.sh", "open-claude.sh"] {
        fs::copy(assets.join(name), manifest.with_file_name(name)).unwrap();
    }
    (executable, manifest.canonicalize().unwrap())
}

#[path = "support/isolated_service.rs"]
mod isolated_service;

fn setup_env(mut command: Command, root: &Path, agents: &[&str]) -> Command {
    let home = root.join("home");
    let bin = root.join("bin");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&bin).unwrap();
    for program in agents {
        let path = bin.join(program);
        #[cfg(unix)]
        {
            executable_fixture::write_executable(&path, "#!/bin/sh\nexit 1\n", 0o755);
        }
        #[cfg(not(unix))]
        // These cases exercise presence detection only.
        fs::File::create(&path).unwrap();
    }
    command
        .env_clear()
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_RUNTIME_DIR", root.join("run"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("PATH", bin)
        .current_dir(root);
    #[cfg(windows)]
    command.env("LOCALAPPDATA", root);
    isolated_service::isolate_service(&mut command, &home);
    command
}

fn result(output: &Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["result"].clone()
}

#[cfg(not(windows))]
fn failed_setup(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "setup_incomplete", "{error}");
    assert_eq!(error["exit_code"], 5);
    assert_eq!(error["retry_safe"], false);
    error["setup"].clone()
}

#[test]
fn no_tty_or_ci_creates_nothing_without_yes() {
    let root = setup_root();
    for ci in [false, true] {
        let mut command = env(root.path(), &["claude"]);
        command.arg("setup").stdin(Stdio::null());
        if ci {
            command.env("CI", "true").arg("--json");
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(
            diagnostic.contains("setup_terminal_required"),
            "{diagnostic}"
        );
        assert!(diagnostic.contains("azami setup --yes"), "{diagnostic}");
        if ci {
            let json: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(json["next_commands"][0], "azami setup --yes --json");
            assert_eq!(json["retry_safe"], false);
        }
        assert!(!root.path().join("home/.claude").exists());
        assert!(output.stdout.is_empty());
    }
}

#[test]
#[cfg(unix)]
fn setup_retry_preserves_agent_language_and_json() {
    let root = setup_root();
    let output = env(root.path(), &["claude", "codex"])
        .args(["--lang", "en", "setup", "--agent", "claude", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
    let retry = diagnostic["next_commands"][0].as_str().unwrap();
    assert_eq!(diagnostic["code"], "setup_terminal_required");
    assert_eq!(retry, "azami --lang en setup --yes --agent claude --json");
    let output = env(root.path(), &["claude", "codex"])
        .args(retry.split_whitespace().skip(1))
        .output()
        .unwrap();
    assert_eq!(
        result(&output)["detected_agents"],
        serde_json::json!(["claude"])
    );
    assert!(!root.path().join("home/.codex/hooks.json").exists());
}

#[test]
#[cfg(unix)]
fn setup_rejects_closed_stdin_and_pipes_without_installing() {
    let root = setup_root();
    let (reader, writer) = rustix::pipe::pipe().unwrap();
    let mut writer = fs::File::from(writer);
    writer.write_all(b"partial input").unwrap();
    let pipe = env(root.path(), &["claude"])
        .args(["setup", "--agent", "claude", "--json"])
        .stdin(fs::File::from(reader))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(writer);
    let pipe = pairing_terminal::finish_pipe(pipe);
    let mut no_stdin = setup_env(Command::new("/bin/sh"), root.path(), &["claude"]);
    let closed_fd = no_stdin
        .args([
            "-c",
            "exec 0<&-; exec \"$@\"",
            "setup-without-stdin",
            env!("CARGO_BIN_EXE_azami"),
            "setup",
            "--agent",
            "claude",
            "--json",
        ])
        .output()
        .unwrap();
    for output in [pipe, closed_fd] {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(diagnostic["code"], "setup_terminal_required");
        assert_eq!(
            diagnostic["next_commands"][0],
            "azami setup --yes --agent claude --json"
        );
    }
    assert!(!root.path().join("home/.claude").exists());
}

#[test]
fn yes_filters_components_and_repeat_keeps_owned_files_and_json() {
    let root = setup_root();
    let run = |language, yes| {
        env(root.path(), &["claude", "codex"])
            .args([
                "--lang", language, "setup", yes, "--agent", "claude", "--json",
            ])
            .output()
            .unwrap()
    };
    let first = result(&run("en", "--yes"));
    assert!(
        first["getting_started"]
            .as_str()
            .unwrap()
            .ends_with("docs/getting-started.md#start-with-the-cli")
    );
    assert_eq!(first["steps"].as_array().unwrap().len(), 2);
    for step in first["steps"].as_array().unwrap() {
        assert_eq!(step["agent"], "claude");
        let expected = if cfg!(windows) && step["component"] == "hooks" {
            "not_applicable"
        } else {
            "ready"
        };
        assert_eq!(step["outcome"], expected, "{step}");
    }
    let home = root.path().join("home");
    assert!(!home.join(".codex").exists());
    let paths = [
        #[cfg(not(windows))]
        home.join(".claude/settings.json"),
        home.join(".claude/skills/azami-member/SKILL.md"),
    ];
    let snapshot = |paths: &[PathBuf]| {
        paths
            .iter()
            .map(|path| {
                let metadata = fs::metadata(path).unwrap();
                (
                    #[cfg(unix)]
                    std::os::unix::fs::MetadataExt::ino(&metadata),
                    metadata.modified().unwrap(),
                    fs::read(path).unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    let before = snapshot(&paths);
    let second = result(&run("ja", "-y"));
    assert_eq!(first, second);
    assert_eq!(before, snapshot(&paths));
}

#[test]
#[cfg(windows)]
fn windows_setup_and_hook_install_report_unavailable_but_uninstall_still_works() {
    let root = setup_root();
    let home = root.path().join("home");
    let settings = [
        home.join(".claude/settings.json"),
        home.join(".codex/hooks.json"),
    ];
    let old_command = format!(
        "{} hook-receipt >/dev/null 2>&1 || : # azami-delivery-receipt:v1",
        azami_cli::quote_shell_word(env!("CARGO_BIN_EXE_azami")),
    );
    let before = serde_json::json!({
        "hooks": {"UserPromptSubmit": [{"hooks": [{"type": "command", "command": old_command}]}]},
        "keep": true,
    });
    for path in &settings {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, before.to_string()).unwrap();
    }
    let agents = ["claude", "codex"];
    let setup = result(
        &env(root.path(), &agents)
            .args(["setup", "--yes", "--json"])
            .output()
            .unwrap(),
    );
    let hooks: Vec<_> = setup["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|step| step["component"] == "hooks")
        .collect();
    assert_eq!(hooks.len(), 2);
    for hook in hooks {
        assert_eq!(hook["outcome"], "not_applicable", "{hook}");
        assert_eq!(
            hook["diagnostic"]["code"], "hook_install_unsupported",
            "{hook}"
        );
    }
    for (language, message) in [
        ("en", "Receipt hooks are unavailable on Windows."),
        ("ja", "Windows では受け取りのフックを使えません。"),
    ] {
        let output = env(root.path(), &agents)
            .args(["--lang", language, "hooks", "install"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{output:?}"
        );
    }
    for path in &settings {
        assert_eq!(fs::read_to_string(path).unwrap(), before.to_string());
    }
    result(
        &env(root.path(), &agents)
            .args(["hooks", "uninstall", "--json"])
            .output()
            .unwrap(),
    );
    for path in &settings {
        let after: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(after, serde_json::json!({"keep": true}));
    }
}

#[test]
#[cfg(unix)]
fn an_optional_failure_keeps_independent_steps_and_registration_guidance() {
    let root = setup_root();
    let mut command = env(root.path(), &["codex"]);
    let codex = root.path().join("home/.codex");
    fs::create_dir(&codex).unwrap();
    fs::write(codex.join("hooks.json"), "invalid JSON").unwrap();
    let report = failed_setup(&command.args(["setup", "--yes", "--json"]).output().unwrap());
    assert_eq!(report["steps"][0]["outcome"], "ready", "{report}");
    assert_eq!(report["steps"][1]["outcome"], "unavailable", "{report}");
    assert_eq!(
        report["steps"][1]["next_command"],
        "azami hooks install --agent codex"
    );
    let failure = &report["steps"][1];
    assert_eq!(failure["operation"], "detect");
    assert_eq!(failure["diagnostic"]["code"], "hook_install_failed");
    assert!(
        failure["diagnostic"]["message"]
            .as_str()
            .unwrap()
            .contains("not valid JSON"),
        "{failure}"
    );
    assert_eq!(failure["path"], codex.join("hooks.json").to_str().unwrap());
    assert_eq!(report["steps"][2]["outcome"], "deferred", "{report}");
    assert_eq!(report["steps"][2]["next_command"], "azami node add SERVER");
    assert_eq!(
        report["registration_commands"],
        serde_json::json!(["azami node add 'SERVER'"])
    );
    assert_eq!(
        fs::read_to_string(codex.join("hooks.json")).unwrap(),
        "invalid JSON"
    );
    assert!(
        !root
            .path()
            .join("home/.config/azami/worker-origin")
            .exists()
    );
}

#[cfg(unix)]
fn interactive(root: &Path, agents: &[&str]) -> (pairing_terminal::Terminal, std::process::Child) {
    // macOS gets its native language from Core Foundation, independently of LC_ALL.
    // Set the starting language without disabling the editable language choice.
    spawn_setup(env(root, agents).env("AZAMI_LANG", "ja").arg("setup"))
}

#[cfg(unix)]
fn spawn_setup(command: &mut Command) -> (pairing_terminal::Terminal, std::process::Child) {
    spawn_setup_at(command, 92, 24)
}

#[cfg(unix)]
fn spawn_setup_at(
    command: &mut Command,
    width: u16,
    height: u16,
) -> (pairing_terminal::Terminal, std::process::Child) {
    let terminal = pairing_terminal::Terminal::new();
    rustix::termios::tcsetwinsize(
        &terminal.slave,
        rustix::termios::Winsize {
            ws_row: height,
            ws_col: width,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .unwrap();
    let child = command
        .stdin(terminal.slave.try_clone().unwrap())
        .stderr(terminal.slave.try_clone().unwrap())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    (terminal, child)
}

#[cfg(unix)]
fn review(
    terminal: &mut pairing_terminal::Terminal,
    child: &mut std::process::Child,
    language: &str,
) -> String {
    terminal.send(b"\r");
    wait_review(terminal, child, language)
}

#[cfg(unix)]
fn wait_review(
    terminal: &mut pairing_terminal::Terminal,
    child: &mut std::process::Child,
    language: &str,
) -> String {
    terminal.wait_output(
        child,
        match language {
            "ja" => "Enter インストールと保存",
            _ => "Enter Install and save",
        },
    )
}

#[cfg(unix)]
fn accept_machine_name(
    terminal: &mut pairing_terminal::Terminal,
    child: &mut std::process::Child,
    language: &str,
) {
    let screen = terminal.wait_output(
        child,
        if language == "ja" {
            "この機械の名前"
        } else {
            "Name of this machine"
        },
    );
    assert!(screen.contains("\x1b[?1049l"), "{screen}");
    terminal.send(b"\r");
}

#[test]
#[cfg(unix)]
fn interactive_setup_shows_one_localized_checklist_and_applies_toggles() {
    let root = setup_root();
    let (mut terminal, mut child) = interactive(root.path(), &["claude"]);
    let first = terminal.wait_output(&mut child, "Esc 中止");
    let logo = first.find("⢠").expect("horizontal setup logo");
    assert!(logo < first.find("言語  [ 日本語 ]").unwrap(), "{first}");
    assert!(
        first.contains("\x1b[35m") || first.contains("\x1b[38;5;"),
        "{first}"
    );
    for label in [
        "言語  [ 日本語 ]",
        "Claude Code",
        "[x] スキル",
        "[x] フック",
        "[x] 自動起動",
        "スペース 切り替え",
    ] {
        assert!(first.contains(label), "{first}");
    }
    assert!(
        !first.contains("Codex") && !first.contains("[x] Herdr"),
        "{first}"
    );
    terminal.send(b"\x1b[B ");
    terminal.wait_output(&mut child, "[ ] フック");
    terminal.send(b"\x1b[B \x1b[A\r");
    let plan = wait_review(&mut terminal, &mut child, "ja");
    assert!(plan.contains("セットアップ内容の確認"), "{plan}");
    assert!(plan.contains("スキル (claude)"), "{plan}");
    assert!(!plan.contains("フック (claude)"), "{plan}");
    assert!(!root.path().join("home/.claude").exists());
    terminal.send(b"\r");
    accept_machine_name(&mut terminal, &mut child, "ja");
    let output = terminal.finish(child);
    terminal.assert_modes_restored();
    assert!(output.status.success(), "{output:?}");
    let result = String::from_utf8(output.stdout).unwrap();
    assert!(result.contains("スキル (claude): 準備完了"), "{result}");
    assert!(result.contains("フック (claude): スキップ"), "{result}");
    assert!(!root.path().join("home/.claude/settings.json").exists());
    assert!(!root.path().join("home/.codex").exists());
    assert!(!root.path().join("home/.config/azami/config.toml").exists());
}

#[test]
#[cfg(unix)]
fn interactive_setup_cancels_without_writing() {
    let root = setup_root();
    let mut command = env(root.path(), &["claude", "codex"]);
    let herdr = root.path().join("bin/herdr");
    executable_fixture::write_executable(
        &herdr,
        "#!/bin/sh\n[ \"$1\" = --version ] && printf 'herdr 0.9.5\\n'\n",
        0o755,
    );
    let (mut terminal, mut child) =
        spawn_setup_at(command.env("AZAMI_LANG", "ja").arg("setup"), 92, 32);
    let first = terminal.wait_output(&mut child, "Esc 中止");
    for label in ["Claude Code", "Codex"] {
        assert!(first.contains(label), "{first}");
    }
    #[cfg(feature = "bundled-herdr")]
    assert!(
        first.contains("プラグイン") && first.contains("[x] Herdr"),
        "{first}"
    );
    #[cfg(not(feature = "bundled-herdr"))]
    assert!(
        !first.contains("プラグイン") && !first.contains("[x] Herdr"),
        "{first}"
    );
    terminal.send(b"\t");
    terminal.wait_output(&mut child, "Language  [ English ]");
    terminal.send(b"\x1b");
    let output = terminal.finish(child);
    terminal.assert_modes_restored();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(!root.path().join("home/.config/azami/config.toml").exists());
    assert!(!root.path().join("home/.claude").exists());
    assert!(!root.path().join("home/.codex").exists());
}

#[test]
#[cfg(unix)]
fn setup_stops_if_the_input_terminal_disconnects_on_the_checklist_or_review() {
    for review_open in [false, true] {
        let root = setup_root();
        let mut input = pairing_terminal::Terminal::new();
        let mut output = pairing_terminal::Terminal::new();
        // Keep the prompt output observable after the input PTY goes away.
        rustix::termios::tcsetwinsize(
            &output.slave,
            rustix::termios::Winsize {
                ws_row: 24,
                ws_col: 92,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .unwrap();
        let mut child = env(root.path(), &["claude"])
            .args(["--lang", "en", "setup", "--agent", "claude"])
            .stdin(input.slave.try_clone().unwrap())
            .stderr(output.slave.try_clone().unwrap())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        output.wait_output(&mut child, "Enter Review");
        if review_open {
            input.send(b"\r");
            wait_review(&mut output, &mut child, "en");
        }
        drop(input);
        let (result, diagnostic) = output.finish_capturing(child);
        assert_eq!(result.status.code(), Some(2), "{diagnostic}");
        assert!(diagnostic.contains("setup_input_closed"), "{diagnostic}");
        assert!(
            diagnostic.contains("azami --lang en setup --agent claude"),
            "{diagnostic}"
        );
        assert!(result.stdout.is_empty(), "{result:?}");
        assert!(!root.path().join("home/.claude").exists());
    }
}

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn picker_exits_when_only_its_input_terminal_disconnects() {
    let root = setup_root();
    #[cfg(feature = "bundled-herdr")]
    azami_config::save_worker_adapter(
        &root.path().join("home/.config/azami/config.toml"),
        "herdr",
        true,
        None,
    )
    .unwrap();
    #[cfg(feature = "bundled-herdr")]
    herdr_registration::register(&root.path().join("home/.config"));
    let input = pairing_terminal::Terminal::new();
    let mut output = pairing_terminal::Terminal::new();
    rustix::termios::tcsetwinsize(
        &output.slave,
        rustix::termios::Winsize {
            ws_row: 29,
            ws_col: 104,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .unwrap();
    let child = env(root.path(), &[])
        .env("HERDR_SOCKET_PATH", root.path().join("absent.sock"))
        .args(["--lang", "en", "herdr-picker-popup"])
        .stdin(input.slave.try_clone().unwrap())
        .stdout(output.slave.try_clone().unwrap())
        .stderr(output.slave.try_clone().unwrap())
        .spawn()
        .unwrap();
    #[cfg(feature = "bundled-herdr")]
    {
        let mut child = child;
        output.wait_output(&mut child, "Settings");
        drop(input);
        // The first frame can still be in flight. Drain output during shutdown.
        let (result, screen) = output.finish_capturing(child);
        assert!(result.status.success(), "{screen}");
        assert!(screen.contains("\x1b[?1049l"), "{screen}");
    }
    #[cfg(not(feature = "bundled-herdr"))]
    {
        let (result, screen) = output.finish_capturing(child);
        assert!(!screen.contains("\x1b[?1049h"));
        assert_eq!(result.status.code(), Some(2), "{result:?}");
    }
    assert!(!root.path().join("config").exists());
    assert!(!root.path().join("data").exists());
}

#[test]
#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "macos", target_os = "linux")
))]
fn picker_rejects_an_uninstalled_adapter_before_connecting() {
    let root = setup_root();
    let mut terminal = pairing_terminal::Terminal::new();
    let socket = root.path().join("terminal.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let child = env(root.path(), &[])
        .env("HERDR_SOCKET_PATH", socket)
        .args(["--lang", "en", "herdr-picker-popup"])
        .stdin(terminal.slave.try_clone().unwrap())
        .stdout(terminal.slave.try_clone().unwrap())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let output = terminal.finish(child);
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("plugin_unavailable"));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
#[cfg(unix)]
fn setup_stops_on_eof_at_each_input_prompt() {
    for stage in ["checklist", "review"] {
        let root = setup_root();
        let (mut terminal, mut child) = spawn_setup(
            env(root.path(), &["claude"]).args(["--lang", "en", "setup", "--agent", "claude"]),
        );
        terminal.wait_output(&mut child, "Esc Cancel");
        if stage == "review" {
            review(&mut terminal, &mut child, "en");
        }
        terminal.send(b"\x04");
        let (result, diagnostic) = terminal.finish_capturing(child);
        terminal.assert_modes_restored();
        assert_eq!(result.status.code(), Some(2), "{stage}: {diagnostic}");
        assert!(
            diagnostic.contains("setup_input_closed"),
            "{stage}: {diagnostic}"
        );
        assert!(
            diagnostic.contains("azami --lang en setup --agent claude"),
            "{stage}: {diagnostic}"
        );
        assert!(!root.path().join("home/.claude/settings.json").exists());
        assert!(
            !root
                .path()
                .join("home/.config/azami/worker-origin")
                .exists()
        );
        assert!(!root.path().join("data/azami/credentials").exists());
    }
}

#[test]
#[cfg(unix)]
fn setup_stops_on_eof_at_the_machine_name_prompt() {
    let root = setup_root();
    let worker = root.path().join("home/.config/azami/worker.toml");
    let (mut terminal, mut child) =
        spawn_setup(env(root.path(), &[]).args(["--lang", "en", "setup"]));
    terminal.wait_output(&mut child, "Esc Cancel");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "Name of this machine");
    assert!(!worker.exists());
    terminal.send(b"\x04");
    let (result, diagnostic) = terminal.finish_capturing(child);
    terminal.assert_modes_restored();
    assert!(
        !worker.exists(),
        "EOF saved a name; exit={:?}",
        result.status.code()
    );
    assert_eq!(result.status.code(), Some(2), "{diagnostic}");
    assert!(diagnostic.contains("setup_input_closed"), "{diagnostic}");
    assert!(diagnostic.contains("azami --lang en setup"), "{diagnostic}");
}

#[test]
#[cfg(unix)]
fn review_can_cancel_a_checked_install_and_changed_language_without_writing() {
    let root = setup_root();
    let (mut terminal, mut child) = interactive(root.path(), &["claude"]);
    terminal.wait_output(&mut child, "Esc 中止");
    terminal.send(b"\t");
    terminal.wait_output(&mut child, "Language  [ English ]");
    let plan = review(&mut terminal, &mut child, "en");
    for line in [
        "Review setup plan",
        "Skills (claude)",
        "Settings to write (config.toml)",
        "Language: English",
    ] {
        assert!(plan.contains(line), "{plan}");
    }
    let assert_unmodified = || {
        assert!(!root.path().join("home/.config/azami/config.toml").exists());
        assert!(!root.path().join("home/.claude").exists());
    };
    assert_unmodified();
    terminal.send(&[127]);
    let checklist = terminal.wait_output(&mut child, "Enter Review");
    assert!(checklist.contains("Language  [ English ]"), "{checklist}");
    assert!(checklist.contains("[x] Skills"), "{checklist}");
    assert_unmodified();
    review(&mut terminal, &mut child, "en");
    terminal.send(&[3]);
    let output = terminal.finish(child);
    terminal.assert_modes_restored();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_unmodified();
}

#[test]
#[cfg(all(unix, feature = "bundled-herdr"))]
fn setup_enables_herdr_once_and_preserves_explicit_disablement() {
    let root = setup_root();
    let compiled = Path::new(env!("CARGO_BIN_EXE_azami"));
    let executable = if cfg!(debug_assertions) {
        // Keep all executable-relative manifest candidates inside the fixture.
        let standalone_bin = root.path().join("standalone/bin");
        fs::create_dir_all(&standalone_bin).unwrap();
        let executable = standalone_bin.join("azami");
        executable_fixture::copy_executable(compiled, &executable);
        executable
    } else {
        compiled.to_path_buf()
    };
    let setup_command = || setup_env(Command::new(&executable), root.path(), &["claude"]);
    let run = || {
        setup_command()
            .args(["setup", "-y", "--json"])
            .output()
            .unwrap()
    };
    let install = || {
        setup_command()
            .args(["plugin", "install", "herdr", "--json"])
            .output()
            .unwrap()
    };
    stub_managed_herdr(root.path());
    let get_plugin = |report: &serde_json::Value| {
        report["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["plugin_id"] == "herdr")
            .cloned()
    };
    assert!(get_plugin(&result(&run())).is_none());
    assert!(!root.path().join("home/manifest").exists());
    let step = result(&install());
    assert_eq!(step["component"], "plugin");
    assert_eq!(step["outcome"], "ready", "{step}");
    assert_eq!(step["registration"], "ready");
    assert_eq!(step["plugin_skills"][0]["outcome"], "ready");
    let skill = root.path().join("home/.claude/skills/azami-herdr/SKILL.md");
    assert!(skill.is_file());
    let checkout_manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/herdr/popup/herdr-plugin.toml")
        .canonicalize()
        .unwrap();
    let linked_manifest = fs::read_to_string(root.path().join("home/manifest")).unwrap();
    assert_eq!(Path::new(linked_manifest.trim_end()), checkout_manifest);
    assert_eq!(result(&install()), step);
    let config = root.path().join("home/.config/azami/config.toml");
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("enabled = true")
    );
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(
        &config,
        "version = 1\n[plugins.herdr.worker]\nenabled = false\n",
    )
    .unwrap();
    fs::write(root.path().join("home/enabled"), "false\n").unwrap();
    assert!(get_plugin(&result(&run())).is_none());
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("enabled = false")
    );
    assert!(
        skill.is_file(),
        "skipping leaves existing skill files alone"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("home/herdr-operations")).unwrap(),
        "--enabled\n"
    );
    let mut command = setup_command();
    let (mut terminal, mut child) = spawn_setup(command.args(["--lang", "en", "setup"]));
    let checklist = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(checklist.contains("[ ] Herdr"), "{checklist}");
    for _ in 0..3 {
        terminal.send(b"\x1b[B");
    }
    terminal.send(b" ");
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "Enter Continue");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    accept_machine_name(&mut terminal, &mut child, "en");
    let output = terminal.finish(child);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(root.path().join("home/enabled")).unwrap(),
        "true\n"
    );
    fs::write(root.path().join("home/source"), "github\n").unwrap();
    fs::write(root.path().join("home/enabled"), "false\n").unwrap();
    let managed = result(&install());
    assert_eq!(
        managed["next_command"],
        "herdr plugin list --plugin azami --json"
    );
    assert_eq!(managed["outcome"], "ready");
    assert_eq!(managed["registration"], "preserved");
    assert_eq!(managed["preserved_registration_enabled"], true);
    assert_eq!(
        fs::read_to_string(root.path().join("home/source")).unwrap(),
        "github\n"
    );

    let external = root.path().join("external-herdr.toml");
    fs::write(&external, "# externally managed link").unwrap();
    fs::write(
        root.path().join("home/manifest"),
        format!("{}\n", external.display()),
    )
    .unwrap();
    fs::remove_file(root.path().join("home/source")).unwrap();
    fs::write(root.path().join("home/enabled"), "false\n").unwrap();
    fs::write(
        &config,
        "version = 1\n[plugins.herdr.worker]\nenabled = false\n",
    )
    .unwrap();
    let mut command = setup_command();
    let (mut terminal, mut child) = spawn_setup(command.args(["--lang", "en", "setup"]));
    let checklist = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(checklist.contains("[ ] Herdr"), "{checklist}");
    for _ in 0..3 {
        terminal.send(b"\x1b[B");
    }
    terminal.send(b" ");
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "Enter Continue");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    accept_machine_name(&mut terminal, &mut child, "en");
    let output = terminal.finish(child);
    assert!(output.status.success(), "{output:?}");
    let output = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.contains("existing registration preserved"),
        "{output}"
    );
    assert!(
        output.contains("The existing registration is enabled."),
        "{output}"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("home/manifest"))
            .unwrap()
            .trim(),
        external.to_str().unwrap()
    );
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("enabled = true")
    );
    fs::remove_file(&config).unwrap();
    let again = result(&install());
    assert_eq!(again["outcome"], "ready");
    assert_eq!(again["registration"], "preserved");
    assert_eq!(again["preserved_registration_enabled"], true);
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("enabled = true")
    );
    assert_eq!(
        fs::read_to_string(root.path().join("home/herdr-operations")).unwrap(),
        "--enabled\nenable\nenable\nenable\n"
    );
}

#[test]
#[cfg(all(unix, feature = "bundled-herdr"))]
fn bundled_herdr_manifest_invokes_supported_azami_entries() {
    let root = setup_root();
    let manifest: toml::Value = toml::from_str(include_str!(
        "../../../plugins/herdr/popup/herdr-plugin.toml"
    ))
    .unwrap();
    let entries = ["actions", "panes"]
        .into_iter()
        .flat_map(|group| manifest[group].as_array().unwrap());
    for entry in entries {
        let command = entry["command"].as_array().unwrap();
        let argv: Vec<_> = command.iter().map(|arg| arg.as_str().unwrap()).collect();
        let ["azami", args @ ..] = argv.as_slice() else {
            continue;
        };
        let mut command = env(root.path(), &[]);
        command.args(["--lang", "en"]).args(args);
        if args == [azami_plugin_herdr::picker::POPUP_ENTRY] {
            // The private popup has no help, but reaches its plugin-approval
            // check when invoked with a terminal.
            let mut terminal = pairing_terminal::Terminal::new();
            let mut child = command
                .stdin(terminal.slave.try_clone().unwrap())
                .stdout(terminal.slave.try_clone().unwrap())
                .stderr(terminal.slave.try_clone().unwrap())
                .spawn()
                .unwrap();
            terminal.wait_output(&mut child, "plugin_unavailable");
            assert!(!terminal.finish(child).status.success());
        } else {
            let output = command.arg("--help").output().unwrap();
            assert!(output.status.success(), "{argv:?}: {output:?}");
        }
    }
}

#[cfg(unix)]
fn stub_managed_herdr(root: &Path) {
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let herdr = bin.join("herdr");
    executable_fixture::write_executable(
        &herdr,
        r#"#!/bin/sh
if [ "$1" = --version ]; then
    printf 'herdr 0.9.5\n'
    exit 0
fi
case "$2" in
    list)
        if [ -f "$HOME/manifest" ]; then
            read -r manifest < "$HOME/manifest"
            read -r enabled < "$HOME/enabled"
            source=local
            if [ -f "$HOME/source" ]; then read -r source < "$HOME/source"; fi
            printf '{"result":{"plugins":[{"manifest_path":"%s","enabled":%s,"source":{"kind":"%s"}}]}}\n' "$manifest" "$enabled" "$source"
        else
            printf '{"result":{"plugins":[]}}\n'
        fi
        ;;
    link)
        [ -f "$3" ] || exit 1
        if [ "$4" = --enabled ]; then enabled=true; else enabled=false; fi
        printf '%s\n' "$enabled" > "$HOME/enabled"
        printf '%s\n' "$3" > "$HOME/manifest"
        printf '%s\n' "$4" >> "$HOME/herdr-operations"
        ;;
    enable)
        [ "$3" = azami ] && [ -f "$HOME/manifest" ] || exit 1
        printf 'true\n' > "$HOME/enabled"
        printf 'enable\n' >> "$HOME/herdr-operations"
        ;;
    disable)
        [ "$3" = azami ] && [ -f "$HOME/manifest" ] || exit 1
        printf 'false\n' > "$HOME/enabled"
        printf 'disable\n' >> "$HOME/herdr-operations"
        ;;
    unlink)
        [ "$3" = azami ] || exit 1
        /bin/rm "$HOME/manifest" "$HOME/enabled" || exit 1
        printf 'unlink\n' >> "$HOME/herdr-operations"
        ;;
    *) exit 1 ;;
esac
"#,
        0o755,
    );
}

#[test]
#[cfg(all(unix, feature = "bundled-herdr"))]
fn named_plugin_lifecycle_retries_and_reports_each_owned_skill() {
    let root = setup_root();
    stub_managed_herdr(root.path());
    let run = |action: &str| {
        env(root.path(), &["claude", "codex"])
            .args(["plugin", action, "herdr", "--json"])
            .output()
            .unwrap()
    };
    let home = root.path().join("home");
    let claude = home.join(".claude/skills/azami-herdr/SKILL.md");
    let codex = home.join(".agents/skills/azami-herdr/SKILL.md");
    let enabled = result(&run("install"));
    assert_eq!(enabled["plugin_id"], "herdr");
    assert_eq!(enabled["outcome"], "ready");
    assert!(claude.is_file() && codex.is_file());
    assert!(!home.join(".claude/skills/azami-member").exists());
    assert!(!home.join(".claude/settings.json").exists());
    let registration = fs::read_to_string(home.join("manifest")).unwrap();
    let config = home.join(".config/azami/config.toml");
    let installed_config = fs::read(&config).unwrap();
    assert!(!run("disable").status.success());
    assert!(claude.is_file() && codex.is_file());
    assert_eq!(fs::read(&config).unwrap(), installed_config);
    assert_eq!(
        fs::read_to_string(home.join("manifest")).unwrap(),
        registration
    );

    result(
        &env(root.path(), &["claude", "codex"])
            .args(["setup", "--yes", "--agent", "claude", "--json"])
            .output()
            .unwrap(),
    );
    let role = home.join(".claude/skills/azami-member/SKILL.md");
    let hooks = home.join(".claude/settings.json");
    let original_role = fs::read(&role).unwrap();
    let original_hooks = fs::read(&hooks).unwrap();

    assert_eq!(result(&run("install"))["outcome"], "ready");
    assert_eq!(
        fs::read_to_string(home.join("manifest")).unwrap(),
        registration
    );
    assert!(claude.is_file() && codex.is_file());
    fs::write(&claude, "Local edits").unwrap();
    let busy = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(home.join(".agents/skills/.azami-skills.lock"))
        .unwrap();
    busy.try_lock().unwrap();
    let initial = failed_setup(&run("uninstall"));
    let step = &initial["steps"][0];
    assert_eq!(step["registration"], "removed");
    assert_eq!(step["next_command"], "azami plugin uninstall herdr");
    let copies = step["plugin_skills"].as_array().unwrap();
    for (agent, outcome) in [("claude", "preserved"), ("codex", "failed")] {
        assert!(
            copies
                .iter()
                .any(|copy| copy["agent"] == agent && copy["outcome"] == outcome),
            "{copies:?}"
        );
    }
    assert!(
        copies
            .iter()
            .any(|copy| copy["agent"] == "codex" && copy["error"]["code"] == "skills_busy")
    );
    assert_eq!(fs::read_to_string(&claude).unwrap(), "Local edits");
    assert!(codex.exists() && !home.join("manifest").exists());
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("enabled = false")
    );

    drop(busy);
    let retry = failed_setup(&run("uninstall"));
    let copies = retry["steps"][0]["plugin_skills"].as_array().unwrap();
    assert!(
        copies
            .iter()
            .any(|copy| copy["agent"] == "codex" && copy["outcome"] == "removed")
    );
    assert!(!codex.exists());

    let retry = failed_setup(&run("uninstall"));
    let copies = retry["steps"][0]["plugin_skills"].as_array().unwrap();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(copies[0]["agent"], "claude");
    assert_eq!(copies[0]["outcome"], "preserved");
    assert_eq!(
        fs::read_to_string(home.join("herdr-operations")).unwrap(),
        "--enabled\nunlink\n"
    );
    assert_eq!(fs::read(role).unwrap(), original_role);
    assert_eq!(fs::read(hooks).unwrap(), original_hooks);
}

#[test]
#[cfg(all(unix, feature = "bundled-herdr"))]
fn named_plugin_refuses_a_config_root_different_from_the_managed_worker() {
    let root = setup_root();
    stub_managed_herdr(root.path());
    let home = root.path().join("home");
    let worker_config = home.join(".config/azami/config.toml");
    let elsewhere = home.join("other config");
    let other_config = elsewhere.join("azami/config.toml");
    let skill = home.join(".claude/skills/azami-herdr/SKILL.md");
    let operations = home.join("herdr-operations");
    result(
        &env(root.path(), &["claude"])
            .args(["plugin", "install", "herdr", "--json"])
            .output()
            .unwrap(),
    );
    let approval = fs::read(&worker_config).unwrap();
    let installed_skill = fs::read(&skill).unwrap();
    let initial_operations = fs::read(&operations).unwrap();

    #[cfg(target_os = "linux")]
    let (state, label) = (
        home.join(".local/state/azami/worker"),
        "azami-worker-fixture.service",
    );
    #[cfg(target_os = "macos")]
    let (state, label) = (
        home.join("Library/Application Support/azami/org.azami.test.worker"),
        "org.azami.test.worker",
    );
    fs::create_dir_all(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let manifest = state.join("ownership.json");
    let ownership = serde_json::json!({
        "schema": 1,
        "label": label,
        "plist_sha256": "",
        "plan": {
            "executable": "/bin/sh",
            "config": null,
            "working_directory": home,
            "provider_socket": null,
            "provider_source": "",
            "environment": {"XDG_CONFIG_HOME": home.join(".config")},
        },
    });
    fs::write(&manifest, ownership.to_string()).unwrap();
    fs::set_permissions(&manifest, fs::Permissions::from_mode(0o600)).unwrap();

    let output = env(root.path(), &["claude"])
        .env("XDG_CONFIG_HOME", &elsewhere)
        .args(["plugin", "uninstall", "herdr", "--json"])
        .output()
        .unwrap();
    let failure = failed_setup(&output);
    let step = &failure["steps"][0];
    assert_eq!(step["diagnostic"]["code"], "plugin_worker_config_mismatch");
    let message = step["diagnostic"]["message"].as_str().unwrap();
    assert!(
        message.contains(worker_config.to_str().unwrap()),
        "{message}"
    );
    assert!(!other_config.exists());
    assert_eq!(fs::read(&worker_config).unwrap(), approval);
    assert_eq!(fs::read(&skill).unwrap(), installed_skill);
    assert_eq!(fs::read(&operations).unwrap(), initial_operations);

    let retry = format!(
        "XDG_CONFIG_HOME='{}' azami plugin uninstall herdr",
        home.join(".config").display()
    );
    assert_eq!(step["next_command"], retry);
    let unconfirmed = env(root.path(), &["claude"])
        .args(["plugin", "uninstall", "herdr", "--json"])
        .output()
        .unwrap();
    assert_eq!(unconfirmed.status.code(), Some(5), "{unconfirmed:?}");
    let error: Value = serde_json::from_slice(&unconfirmed.stderr).unwrap();
    assert_eq!(error["code"], "plugin_worker_stop_unconfirmed");
    assert_eq!(fs::read(&worker_config).unwrap(), approval);
    assert_eq!(fs::read(&skill).unwrap(), installed_skill);
    assert_eq!(fs::read(&operations).unwrap(), initial_operations);

    // The malformed fixture definition is only needed for the refusals.
    fs::remove_file(manifest).unwrap();
    let retried = env(root.path(), &["claude"])
        .args(["plugin", "uninstall", "herdr", "--json"])
        .output()
        .unwrap();
    assert_eq!(result(&retried)["outcome"], "removed");
    assert!(!skill.exists());
    assert!(!other_config.exists());
}

#[tokio::test]
#[cfg(all(unix, feature = "bundled-herdr"))]
async fn uninstall_waits_for_the_foreground_worker_before_removing_registration() {
    let root = setup_root();
    stub_managed_herdr(root.path());
    let command = |action| {
        env(root.path(), &["claude"])
            .args(["plugin", action, "herdr", "--json"])
            .output()
            .unwrap()
    };
    result(&command("install"));
    let config = root.path().join("home/.config/azami/config.toml");
    let installed = fs::read(&config).unwrap();
    let receipt = root.path().join("run/azami-hooks/receipt.sock");
    let worker = azami_worker::hook_receipts::Listener::bind(&receipt).unwrap();

    let output = command("uninstall");
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "plugin_worker_stop_unconfirmed");
    assert_eq!(fs::read(&config).unwrap(), installed);
    assert_eq!(
        fs::read_to_string(root.path().join("home/herdr-operations")).unwrap(),
        "--enabled\n"
    );

    drop(worker);
    assert_eq!(result(&command("uninstall"))["outcome"], "removed");
    assert!(
        fs::read_to_string(config)
            .unwrap()
            .contains("enabled = false")
    );
}

#[test]
#[cfg(unix)]
fn named_plugin_reports_exact_id_and_available_operations() {
    let root = setup_root();
    stub_managed_herdr(root.path());
    let unknown = env(root.path(), &[])
        .args(["plugin", "install", "her", "--json"])
        .output()
        .unwrap();
    assert_eq!(unknown.status.code(), Some(2));
    let report: Value = serde_json::from_slice(&unknown.stderr).unwrap();
    assert_eq!(report["code"], "unknown_plugin");
    assert_eq!(
        report["next_commands"],
        serde_json::json!(["azami plugin --help"])
    );
    assert!(!root.path().join("home/.config/azami/config.toml").exists());
    assert!(!root.path().join("home/herdr-operations").exists());
    let missing = setup_root();
    let unavailable = env(missing.path(), &[])
        .args(["plugin", "install", "herdr", "--json"])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&unavailable.stderr).unwrap();
    #[cfg(feature = "bundled-herdr")]
    {
        assert_eq!(unavailable.status.code(), Some(5));
        assert_eq!(report["code"], "plugin_unavailable");
    }
    #[cfg(not(feature = "bundled-herdr"))]
    {
        assert_eq!(unavailable.status.code(), Some(2));
        assert_eq!(report["code"], "unknown_plugin");
    }
    assert!(
        !missing
            .path()
            .join("home/.config/azami/config.toml")
            .exists()
    );
    let help = env(root.path(), &[])
        .args(["plugin", "--help"])
        .output()
        .unwrap();
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    for action in ["install", "uninstall"] {
        assert!(help.lines().any(|line| line.trim() == action), "{help}");
    }
}

#[test]
#[cfg(all(unix, feature = "bundled-herdr"))]
fn plugin_setup_retries_the_skill_after_registration_succeeds() {
    let root = setup_root();
    let run = || {
        env(root.path(), &["claude"])
            .args(["plugin", "install", "herdr", "--json"])
            .output()
            .unwrap()
    };
    let _ = env(root.path(), &["claude"]);
    let herdr = root.path().join("bin/herdr");
    executable_fixture::write_executable(
        &herdr,
        r#"#!/bin/sh
case "$1:$2" in
    --version:) printf 'herdr 0.9.5\n' ;;
    plugin:list)
        if [ -f "$HOME/manifest" ]; then
            read -r manifest < "$HOME/manifest"
            printf '{"result":{"plugins":[{"manifest_path":"%s","enabled":true}]}}\n' "$manifest"
        else
            printf '{"result":{"plugins":[]}}\n'
        fi
        ;;
    plugin:link)
        printf '%s\n' "$3" > "$HOME/manifest"
        printf 'linked\n' >> "$HOME/operations"
        /bin/mkdir -p "$HOME/.claude/skills/azami-herdr"
        printf 'local skill\n' > "$HOME/.claude/skills/azami-herdr/SKILL.md"
        ;;
    *) exit 1 ;;
esac
"#,
        0o755,
    );
    let first = failed_setup(&run());
    let plugin = first["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["plugin_id"] == "herdr")
        .unwrap();
    assert_eq!(plugin["registration"], "ready");
    assert_eq!(plugin["skill_installation"], "failed");
    assert_eq!(plugin["outcome"], "failed");
    assert_eq!(plugin["next_command"], "azami plugin install herdr");
    let skill = root.path().join("home/.claude/skills/azami-herdr/SKILL.md");
    assert_eq!(fs::read_to_string(&skill).unwrap(), "local skill\n");
    fs::remove_file(&skill).unwrap();
    fs::remove_dir(skill.parent().unwrap()).unwrap();
    let plugin = result(&run());
    assert_eq!(plugin["outcome"], "ready");
    assert_eq!(plugin["plugin_skills"][0]["outcome"], "ready");
    assert!(skill.is_file());
    assert_eq!(
        fs::read_to_string(root.path().join("home/operations")).unwrap(),
        "linked\n"
    );
}

#[test]
#[cfg(unix)]
fn setup_leaves_a_disabled_adapter_out_of_the_worker_plan() {
    let root = setup_root();
    let (mut command, listener) = setup_with_unselected_adapter_fixture(root.path());
    let registry = root.path().join("home/.config/herdr/plugins.json");
    let before = r#"[{"plugin_id":"azami","manifest_path":"fixture.toml","enabled":false}]"#;
    fs::write(&registry, before).unwrap();

    let report = result(&command.args(["setup", "--yes", "--json"]).output().unwrap());
    assert!(
        report["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|step| step.get("plugin_id").is_none())
    );
    assert_eq!(fs::read_to_string(&registry).unwrap(), before);
    assert!(!root.path().join("home/registry-action").exists());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
#[cfg(unix)]
fn setup_diagnoses_legacy_config_before_registering_the_plugin() {
    let root = setup_root();
    let (mut command, _listener) = setup_with_unselected_adapter_fixture(root.path());
    let config = root.path().join("home/.config/azami/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let legacy = "listen = 'localhost:7420'\ndatabase_url = 'sqlite://fixture.db'\n";
    fs::write(&config, legacy).unwrap();

    #[cfg(feature = "bundled-herdr")]
    let output = command
        .args(["plugin", "install", "herdr", "--json"])
        .output()
        .unwrap();
    #[cfg(not(feature = "bundled-herdr"))]
    let output = command.args(["setup", "--yes", "--json"]).output().unwrap();
    #[cfg(feature = "bundled-herdr")]
    {
        let report = failed_setup(&output);
        let plugin = report["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["plugin_id"] == "herdr")
            .unwrap();
        assert_eq!(plugin["diagnostic"]["code"], "setup_plugin_config");
        assert!(
            plugin["diagnostic"]["message"]
                .as_str()
                .unwrap()
                .contains("Move legacy server settings")
        );
        assert!(plugin.get("registration").is_none());
    }
    #[cfg(not(feature = "bundled-herdr"))]
    {
        let report = result(&output);
        assert_eq!(report["steps"][0]["outcome"], "ready", "{report}");
        assert!(
            report["steps"]
                .as_array()
                .unwrap()
                .iter()
                .all(|step| step.get("plugin_id").is_none()),
            "{report}"
        );
    }
    assert!(!root.path().join("home/registry-action").exists());
    assert_eq!(fs::read_to_string(&config).unwrap(), legacy);
}

#[cfg(unix)]
fn setup_with_unselected_adapter_fixture(
    root: &Path,
) -> (Command, std::os::unix::net::UnixListener) {
    let command = env(root, &["claude"]);
    let path = root.join("bin/herdr");
    executable_fixture::write_executable(
        &path,
        r#"#!/bin/sh
if [ "$1" = --version ]; then
    printf 'herdr 0.9.5\n'
else
    : > "$HOME/registry-action"
    exit 1
fi
"#,
        0o755,
    );
    let socket = root.join("home/.config/herdr/herdr.sock");
    fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    (command, listener)
}

#[test]
#[cfg(unix)]
fn interactive_language_change_preserves_user_settings() {
    let root = setup_root();
    let config = root.path().join("home/.config/azami/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let initial = "# personal preferences\nversion = 1\nlang = 'en' # display only\n\n[client]\n\n";
    fs::write(&config, initial).unwrap();
    let (mut terminal, mut child) = spawn_setup(env(root.path(), &["claude"]).arg("setup"));
    let first = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(first.contains("Language  [ English ]"), "{first}");
    terminal.send(b"\x1b[A\x1b[C");
    let japanese = terminal.wait_output(&mut child, "Esc 中止");
    assert!(japanese.contains("言語  [ 日本語 ]"), "{japanese}");
    let plan = review(&mut terminal, &mut child, "ja");
    assert!(plan.contains("言語: 日本語"), "{plan}");
    assert_eq!(fs::read_to_string(&config).unwrap(), initial);
    assert!(!root.path().join("home/.claude").exists());
    terminal.send(b"\r");
    accept_machine_name(&mut terminal, &mut child, "ja");
    let output = terminal.finish(child);
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("準備完了")
    );
    let expected = initial.replace("'en'", "\"ja\"");
    assert_eq!(fs::read_to_string(&config).unwrap(), expected);

    let (mut terminal, mut child) = spawn_setup(
        env(root.path(), &["claude"])
            .env("AZAMI_LANG", "en")
            .arg("setup"),
    );
    let overridden = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(overridden.contains("Language  [ English ]"), "{overridden}");
    let plan = review(&mut terminal, &mut child, "en");
    assert!(!plan.contains("Language:"), "{plan}");
    terminal.send(b"\r");
    accept_machine_name(&mut terminal, &mut child, "en");
    let output = terminal.finish(child);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read_to_string(&config).unwrap(), expected);
}

#[test]
#[cfg(unix)]
fn explicit_language_and_yes_leave_preferences_unmodified() {
    let root = setup_root();
    let config = root.path().join("home/.config/azami/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let original = "version = 1\nlang = 'ja'\n";
    fs::write(&config, original).unwrap();
    let (mut terminal, mut child) =
        spawn_setup(env(root.path(), &["claude"]).args(["--lang", "en", "setup"]));
    let first = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(!first.contains("Language  ["), "{first}");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    accept_machine_name(&mut terminal, &mut child, "en");
    let output = terminal.finish(child);
    assert!(output.status.success(), "{output:?}");

    let output = env(root.path(), &["claude"])
        .env("AZAMI_LANG", "en")
        .args(["setup", "--yes", "--json"])
        .output()
        .unwrap();
    result(&output);
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
}

#[test]
#[cfg(unix)]
fn interactive_language_change_creates_versioned_user_configuration() {
    let root = setup_root();
    let (mut terminal, mut child) = interactive(root.path(), &["claude"]);
    terminal.wait_output(&mut child, "Esc 中止");
    terminal.send(b"\x1b[D");
    terminal.wait_output(&mut child, "Language  [ English ]");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    accept_machine_name(&mut terminal, &mut child, "en");
    assert!(terminal.finish(child).status.success());
    assert_eq!(
        fs::read_to_string(root.path().join("home/.config/azami/config.toml")).unwrap(),
        "lang = \"en\"\nversion = 1\n"
    );
}

#[test]
#[cfg(not(windows))]
fn hook_write_failure_keeps_the_typed_cause_and_retry_command() {
    let root = setup_root();
    let mut command = env(root.path(), &["codex"]);
    let codex = root.path().join("home").join(".codex");
    fs::create_dir_all(codex.join(".azami-hooks.json.lock")).unwrap();
    let report = failed_setup(&command.args(["setup", "--yes", "--json"]).output().unwrap());
    assert_eq!(report["steps"][0]["outcome"], "ready", "{report}");
    let failure = &report["steps"][1];
    assert_eq!(failure["outcome"], "failed");
    assert_eq!(failure["operation"], "install");
    assert_eq!(failure["path"], codex.join("hooks.json").to_str().unwrap());
    assert_eq!(failure["diagnostic"]["code"], "hook_install_failed");
    assert_eq!(failure["diagnostic"]["retry_safe"], false);
    assert!(
        failure["diagnostic"]["message"]
            .as_str()
            .unwrap()
            .contains("directory"),
        "{failure}"
    );
    #[cfg(unix)]
    assert!(
        failure["diagnostic"]["message"]
            .as_str()
            .unwrap()
            .contains(".azami-hooks.json.lock"),
        "{failure}"
    );
    assert_eq!(failure["next_command"], "azami hooks install --agent codex");
    assert!(!codex.join("hooks.json").exists());
}

#[test]
#[cfg(unix)]
fn noninteractive_setup_never_starts_an_uninstalled_adapter() {
    let root = setup_root();
    let mut command = env(root.path(), &["claude"]);
    let herdr = root.path().join("bin/herdr");
    executable_fixture::write_executable(
        &herdr,
        "#!/bin/sh\n: > \"$HOME/started-herdr\"\nexit 1\n",
        0o755,
    );
    let report = result(&command.args(["setup", "--yes", "--json"]).output().unwrap());
    assert_eq!(report["steps"][0]["outcome"], "ready", "{report}");
    assert!(
        report["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|step| step.get("plugin_id").is_none())
    );
    assert!(!root.path().join("home/started-herdr").exists());
}

#[test]
#[cfg(unix)]
fn interactive_unavailable_hook_keeps_its_reason_and_cannot_be_selected() {
    for (language, cancel, unavailable, reason, skills, hooks, check) in [
        (
            "en",
            "Esc Cancel",
            "[-] Hooks: cannot verify",
            "not valid JSON",
            "Skills (codex)",
            "Hooks (codex)",
            "Read status",
        ),
        (
            "ja",
            "Esc 中止",
            "[-] フック: 確認できません",
            "JSON ではありません",
            "スキル (codex)",
            "フック (codex)",
            "状態の確認",
        ),
    ] {
        let root = setup_root();
        let mut command = env(root.path(), &["codex"]);
        let codex = root.path().join("home/.codex");
        fs::create_dir(&codex).unwrap();
        fs::write(codex.join("hooks.json"), "{broken").unwrap();
        let (mut terminal, mut child) =
            spawn_setup_at(command.args(["--lang", language, "setup"]), 52, 12);
        terminal.wait_output(&mut child, cancel);
        terminal.send(b"\x1b[B ");
        let list = terminal.wait_output(&mut child, reason);
        assert!(list.contains(unavailable), "{list}");
        terminal.send(b"\r");
        let plan = wait_review(&mut terminal, &mut child, language);
        assert!(plan.contains(skills), "{plan}");
        assert!(!plan.contains(hooks), "{plan}");
        terminal.send(b"\r");
        accept_machine_name(&mut terminal, &mut child, language);
        let output = terminal.finish(child);
        assert_eq!(output.status.code(), Some(5), "{output:?}");
        let result = String::from_utf8(output.stdout).unwrap();
        for expected in [
            hooks,
            check,
            reason,
            "hook_install_failed",
            "hooks.json",
            "next: azami hooks install --agent codex",
        ] {
            assert!(result.contains(expected), "{result}");
        }
        assert_eq!(
            fs::read_to_string(codex.join("hooks.json")).unwrap(),
            "{broken"
        );
    }
}

#[test]
#[cfg(all(unix, feature = "bundled-herdr"))]
fn herdr_commands_wait_for_confirmation() {
    let root = setup_root();
    let (executable, _) = install_herdr_fixture(&root.path().join("package"));
    let mut command = setup_env(Command::new(&executable), root.path(), &["claude"]);
    let herdr = root.path().join("bin/herdr");
    executable_fixture::write_executable(
        &herdr,
        r#"#!/bin/sh
: > "$HOME/started-herdr"
"#,
        0o755,
    );
    let (mut terminal, mut child) = spawn_setup(command.args(["--lang", "en", "setup"]));
    let checklist = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(checklist.contains("[x] Herdr"), "{checklist}");
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "Enter Continue");
    let started = root.path().join("home/started-herdr");
    assert!(!started.exists());
    terminal.send(&[3]);
    assert!(terminal.finish(child).status.success());
    assert!(!started.exists());
    let mut command = env(root.path(), &["claude"]);
    let (mut terminal, mut child) = spawn_setup(command.args(["--lang", "en", "setup"]));
    let checklist = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(checklist.contains("[x] Herdr"), "{checklist}");
    for _ in 0..3 {
        terminal.send(b"\x1b[B");
    }
    terminal.send(b" ");
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "Enter Continue");
    let plugins = review(&mut terminal, &mut child, "en");
    assert!(!plugins.contains("Herdr"), "{plugins}");
    terminal.send(b"\r");
    accept_machine_name(&mut terminal, &mut child, "en");
    let output = terminal.finish(child);
    assert!(output.status.success(), "{output:?}");
    assert!(!started.exists());
    assert!(!root.path().join("home/.claude/skills/azami-herdr").exists());
}

#[test]
#[cfg(all(unix, feature = "bundled-herdr"))]
fn invalid_herdr_status_reports_the_read_operation_on_apply() {
    let root = setup_root();
    let (executable, _) = install_herdr_fixture(&root.path().join("package"));
    let mut command = setup_env(Command::new(&executable), root.path(), &["claude"]);
    let herdr = root.path().join("bin/herdr");
    executable_fixture::write_executable(
        &herdr,
        r#"#!/bin/sh
case "$1:$2" in
    --version:) printf 'herdr 0.9.5\n' ;;
    plugin:list) printf 'invalid registry response\n' ;;
    *) : > "$HOME/ran-installer" ;;
esac
"#,
        0o755,
    );
    let report = failed_setup(
        &command
            .args(["plugin", "install", "herdr", "--json"])
            .output()
            .unwrap(),
    );
    let failure = report["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["plugin_id"] == "herdr")
        .unwrap();
    assert_eq!(failure["operation"], "detect");
    assert_eq!(failure["outcome"], "unavailable");
    assert!(
        failure["diagnostic"]["message"]
            .as_str()
            .unwrap()
            .contains("invalid plugin status JSON")
    );
    assert_eq!(
        failure["next_command"],
        "herdr plugin list --plugin azami --json"
    );
    assert!(!root.path().join("home/ran-installer").exists());
}

#[test]
fn fresh_home_setup_handles_each_provider_combination() {
    let providers = ["claude", "codex"];
    for detected in [
        &providers[..0],
        &providers[..1],
        &providers[1..],
        &providers[..],
    ] {
        let root = setup_root();
        let output = env(root.path(), detected)
            .args(["setup", "--yes", "--json"])
            .output()
            .unwrap();
        let report = result(&output);
        assert_eq!(
            report["steps"].as_array().unwrap().len(),
            detected.len() * 2 + usize::from(cfg!(any(target_os = "macos", target_os = "linux"))),
            "{report}"
        );
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        assert_eq!(
            report["steps"].as_array().unwrap().last().unwrap()["outcome"],
            "deferred"
        );
        for (provider, files) in [
            (
                "claude",
                [
                    ".claude/settings.json",
                    ".claude/skills/azami-member/SKILL.md",
                ],
            ),
            (
                "codex",
                [".codex/hooks.json", ".agents/skills/azami-member/SKILL.md"],
            ),
        ] {
            for file in files {
                assert_eq!(
                    root.path().join("home").join(file).is_file(),
                    detected.contains(&provider) && (!cfg!(windows) || file.ends_with("SKILL.md")),
                    "{detected:?}: {file}"
                );
            }
        }
        assert!(!root.path().join("home/.config/azami/config.toml").exists());
    }
}

#[test]
#[cfg(unix)]
fn narrow_review_shows_controls_and_scrolls_to_settings_in_both_languages() {
    for (language, cancel, apply, settings) in [
        ("en", "Esc Cancel", "Install and save", "(config.toml)"),
        ("ja", "Esc 中止", "インストールと保存", "（config.toml）"),
    ] {
        let root = setup_root();
        let mut command = env(root.path(), &["claude", "codex"]);
        let (mut terminal, mut child) =
            spawn_setup_at(command.args(["--lang", language, "setup"]), 36, 9);
        let checklist = terminal.wait_output(&mut child, cancel);
        assert!(checklist.contains("\x1b[1;1HAzami"), "{checklist}");
        assert!(!checklist.contains("⢠"), "{checklist}");
        terminal.send(b"\r");
        let review = terminal.wait_output(&mut child, cancel);
        assert!(review.contains("Enter"), "{review}");
        assert!(review.contains(apply), "{review}");
        assert!(review.contains("Backspace"), "{review}");
        assert!(!review.contains(settings), "{review}");
        terminal.send(b"\x1b[B\x1b[B\x1b[B\x1b[B\x1b[B\x1b[B");
        terminal.wait_output(&mut child, settings);
        terminal.send(b"\x1b");
        terminal.wait_output(&mut child, "\x1b[?1049l");
        assert!(terminal.finish(child).status.success());
        terminal.assert_modes_restored();
        assert!(!root.path().join("home/.claude").exists());
        assert!(!root.path().join("home/.codex").exists());
    }
}

#[test]
#[cfg(all(unix, feature = "bundled-herdr"))]
fn package_upgrade_relinks_the_current_manifest_with_the_previous_enabled_state() {
    let root = setup_root();
    let root_path = root.path();
    let installed =
        |version: &str| install_herdr_fixture(&root_path.join("Cellar/azami").join(version));
    let (_, old_manifest) = installed("0.0.3");
    installed("0.0.4");
    let opt = root_path.join("opt");
    fs::create_dir(&opt).unwrap();
    std::os::unix::fs::symlink(root_path.join("Cellar/azami/0.0.4"), opt.join("azami")).unwrap();
    let current = opt.join("azami/bin/azami");
    fs::remove_file(&old_manifest).unwrap();

    for (enabled, flag) in [(true, "--enabled"), (false, "--disabled")] {
        let fixture = root_path.join(flag);
        let run = || {
            setup_env(Command::new(&current), &fixture, &[])
                .args(["setup", "--yes", "--json"])
                .output()
                .unwrap()
        };
        let home = fixture.join("home");
        let bin = fixture.join("bin");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&bin).unwrap();
        fs::write(
            home.join("manifest"),
            format!("{}\n", old_manifest.display()),
        )
        .unwrap();
        fs::write(home.join("enabled"), format!("{enabled}\n")).unwrap();
        let herdr = bin.join("herdr");
        executable_fixture::write_executable(
            &herdr,
            r#"#!/bin/sh
case "$1:$2" in
    --version:) printf 'herdr 0.9.5\n' ;;
    plugin:list)
        read -r manifest < "$HOME/manifest"
        read -r enabled < "$HOME/enabled"
        printf '{"result":{"plugins":[{"manifest_path":"%s","enabled":%s}]}}\n' "$manifest" "$enabled"
        ;;
    plugin:link)
        [ -f "$3" ] && [ "$3" = "$HOME/.local/share/azami/herdr/herdr-plugin.toml" ] || exit 1
        printf '%s\n' "$3" > "$HOME/manifest"
        printf '%s\n' "$4" >> "$HOME/operations"
        ;;
    *) exit 1 ;;
esac
"#,
            0o755,
        );
        let setup = result(&run());
        assert!(
            setup["steps"]
                .as_array()
                .unwrap()
                .iter()
                .all(|step| { step.get("plugin_id").is_none() })
        );
        assert_eq!(
            fs::read_to_string(home.join("manifest"))
                .unwrap()
                .trim_end(),
            old_manifest.to_str().unwrap()
        );
        assert!(!home.join("operations").exists());
        if enabled {
            let cached = home.join(".local/share/azami/herdr/herdr-plugin.toml");
            let repair = || {
                setup_env(Command::new(&current), &fixture, &[])
                    .args(["plugin", "install", "herdr", "--json"])
                    .output()
                    .unwrap()
            };
            assert_eq!(result(&repair())["outcome"], "ready");
            assert_eq!(result(&repair())["outcome"], "ready");
            assert_eq!(
                fs::read_to_string(home.join("manifest"))
                    .unwrap()
                    .trim_end(),
                cached.to_str().unwrap()
            );
            assert_eq!(
                fs::read_to_string(home.join("operations")).unwrap(),
                format!("{flag}\n").repeat(2)
            );
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(all(unix, feature = "bundled-herdr"))]
async fn setup_checks_the_named_main_socket_without_a_socket_override() {
    assert_setup_checks_herdr_socket(None, false).await;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(all(unix, feature = "bundled-herdr"))]
async fn setup_checks_main_after_the_unnamed_listener_stops() {
    assert_setup_checks_herdr_socket(None, true).await;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(all(unix, feature = "bundled-herdr"))]
async fn setup_checks_the_saved_session_instead_of_the_environment() {
    assert_setup_checks_herdr_socket(Some("work-1"), false).await;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[cfg(all(unix, feature = "bundled-herdr"))]
async fn assert_setup_checks_herdr_socket(session: Option<&str>, stale_default: bool) {
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
        net::UnixListener,
        process::Command as AsyncCommand,
    };

    let root = setup_root();
    let directory = root.path().join("home/.config/herdr");
    let socket = directory
        .join("sessions")
        .join(session.unwrap_or("main"))
        .join("herdr.sock");
    fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(&socket).unwrap();
    azami_config::save_worker_adapter(
        &root.path().join("home/.config/azami/config.toml"),
        "herdr",
        true,
        session.map(|_| socket.as_path()),
    )
    .unwrap();
    #[cfg(feature = "bundled-herdr")]
    herdr_registration::register(&root.path().join("home/.config"));
    let unnamed = directory.join("herdr.sock");
    let _stale_socket = stale_default.then(|| socket_fixture::bind_without_listening(&unnamed));
    let default_listener =
        (!stale_default && session.is_some()).then(|| UnixListener::bind(unnamed).unwrap());
    let mut command = AsyncCommand::from(env(root.path(), &[]));
    command
        .args(["setup", "--yes", "--json"])
        .env("HERDR_PANE_ID", "outside-fixture")
        .env(
            "HERDR_CONFIG_PATH",
            root.path().join("elsewhere/config.toml"),
        )
        .kill_on_drop(true);
    if session.is_some() {
        command.env("HERDR_SESSION", "default");
    }
    let output = command.output();
    let serve_snapshot = async {
        let mut subscription = None;
        if session.is_none() {
            let (stream, _) = listener.accept().await.unwrap();
            let mut line = String::new();
            assert_eq!(
                BufReader::new(stream).read_line(&mut line).await.unwrap(),
                0
            );
        }
        // A rejected snapshot keeps this setup check off the live manager.
        let snapshot = serde_json::json!({"type": "unexpected_snapshot"});
        for (method, result) in [
            (
                "events.subscribe",
                serde_json::json!({"type": "subscription_started"}),
            ),
            ("session.snapshot", snapshot),
        ] {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut request = String::new();
            stream.read_line(&mut request).await.unwrap();
            let request: Value = serde_json::from_str(&request).unwrap();
            assert_eq!(request["method"], method);
            let response = serde_json::json!({"id": request["id"], "result": result});
            stream
                .get_mut()
                .write_all(format!("{response}\n").as_bytes())
                .await
                .unwrap();
            if method == "events.subscribe" {
                subscription = Some(stream);
            }
        }
        subscription
    };
    let (output, _subscription) = tokio::time::timeout(std::time::Duration::from_secs(45), async {
        tokio::join!(output, serve_snapshot)
    })
    .await
    .unwrap();
    drop(default_listener);
    let output = output.unwrap();
    let report = result(&output);
    let worker = &report["steps"][0];
    assert_eq!(worker["component"], "worker_service", "{report}");
    assert_eq!(worker["operation"], "detect", "{worker}");
    assert_eq!(worker["outcome"], "not_applicable", "{worker}");
    assert_eq!(
        worker["diagnostic"]["code"], "service_provider_unavailable",
        "{worker}"
    );
    assert_eq!(
        worker["next_command"],
        worker["diagnostic"]["next_commands"][0]
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(unix)]
async fn setup_does_not_probe_main_for_an_unavailable_explicit_session() {
    use tokio::{net::UnixListener, process::Command as AsyncCommand};

    let root = setup_root();
    let main = root
        .path()
        .join("home/.config/herdr/sessions/main/herdr.sock");
    fs::create_dir_all(main.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(main).unwrap();
    let mut command = AsyncCommand::from(env(root.path(), &[]));
    command
        .args(["setup", "--yes", "--json"])
        .kill_on_drop(true);
    for session in ["missing", "default"] {
        command.env("HERDR_SESSION", session);
        let output = tokio::select! {
            biased;
            _ = listener.accept() => panic!("setup probed main for {session}"),
            output = command.output() => output.unwrap(),
        };
        let report = result(&output);
        let worker = &report["steps"][0];
        assert_eq!(worker["outcome"], "deferred", "{worker}");
        assert_eq!(worker["next_command"], "azami node add SERVER", "{worker}");
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
#[cfg(unix)]
fn setup_ignores_an_invalid_session_for_an_uninstalled_adapter() {
    let root = setup_root();
    let output = env(root.path(), &[])
        .args(["setup", "--yes", "--json"])
        .env("HERDR_SESSION", "../main")
        .output()
        .unwrap();
    let report = result(&output);
    let worker = &report["steps"][0];
    assert_eq!(worker["outcome"], "deferred", "{worker}");
    assert_eq!(worker["next_command"], "azami node add SERVER", "{worker}");
}

#[test]
#[cfg(unix)]
fn damaged_user_config_reports_unavailable_worker_and_preserves_the_file() {
    let root = setup_root();
    let config = root.path().join("home/.config/azami/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let original = "version = 1\n[client\n";
    fs::write(&config, original).unwrap();
    let run = |language| {
        env(root.path(), &["codex"])
            .args(["--lang", language, "setup", "--yes", "--json"])
            .output()
            .unwrap()
    };
    let english = run("en");
    let japanese = run("ja");
    assert_eq!(english.stderr, japanese.stderr);
    let report = failed_setup(&english);
    assert_eq!(report["steps"][0]["outcome"], "ready");
    assert_eq!(report["steps"][1]["outcome"], "ready");
    let worker = &report["steps"][2];
    assert_eq!(worker["component"], "worker_service");
    assert_eq!(worker["operation"], "detect");
    assert_eq!(worker["outcome"], "unavailable");
    assert_eq!(worker["diagnostic"]["code"], "invalid_configuration");
    assert_eq!(worker["diagnostic"]["retry_safe"], false);
    assert_eq!(worker["diagnostic"]["exit_code"], 78);
    assert_eq!(worker["next_command"], "azami config show");
    let reason = worker["diagnostic"]["message"].as_str().unwrap();
    assert!(
        reason.contains("~/.config/azami/config.toml:2:8"),
        "{reason}"
    );
    assert!(reason.contains("Correct the TOML syntax"), "{reason}");
    assert_eq!(fs::read_to_string(config).unwrap(), original);
}

#[test]
#[cfg(unix)]
fn preference_save_failure_is_reported_after_other_installers_finish() {
    let root = setup_root();
    let config = root.path().join("home/.config/azami/config.toml");
    let (mut terminal, mut child) = spawn_setup(
        env(root.path(), &["claude"])
            .env("AZAMI_LANG", "ja")
            .args(["setup", "--agent", "claude"]),
    );
    terminal.wait_output(&mut child, "Esc 中止");
    terminal.send(b"\t");
    terminal.wait_output(&mut child, "Esc Cancel");
    review(&mut terminal, &mut child, "en");
    // Invalidate a target that was absent at inspection time.
    fs::create_dir_all(&config).unwrap();
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "\x1b[?1049l");
    let output = terminal.finish(child);
    assert_eq!(output.status.code(), Some(78), "{output:?}");
    let result = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "Skills (claude): ready",
        "setup_language_save",
        config.to_str().unwrap(),
        "retry_safe: false",
        "next: azami config show",
    ] {
        assert!(result.contains(expected), "{result}");
    }
    assert!(config.is_dir());
    assert!(root.path().join("home/.claude/settings.json").is_file());
}

#[test]
#[cfg(unix)]
fn setup_prints_one_registration_command_without_contacting_the_server() {
    let root = setup_root();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let (mut terminal, mut child) = spawn_setup(
        env(root.path(), &["claude"])
            .env("AZAMI_SERVER_URL", &origin)
            .args(["--lang", "en", "setup", "--agent", "claude"]),
    );
    terminal.wait_output(&mut child, "Esc Cancel");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    let output = terminal.finish(child);
    terminal.assert_modes_restored();
    assert!(output.status.success(), "{output:?}");
    let guidance = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        guidance
            .matches(&format!("azami node add '{origin}'"))
            .count(),
        1,
        "{guidance}"
    );
    assert!(root.path().join("home/.claude/settings.json").is_file());
    assert!(
        !root
            .path()
            .join("home/.config/azami/worker-origin")
            .exists()
    );
    assert!(!root.path().join("data/azami/credentials").exists());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
#[cfg(unix)]
fn review_blocks_enter_after_resize_until_the_contents_and_keys_fit() {
    for (language, cancel, enlarge) in [
        ("en", "Esc Cancel", "Enlarge terminal"),
        ("ja", "Esc 中止", "端末を広げて確認"),
    ] {
        let root = setup_root();
        let mut command = env(root.path(), &["claude"]);
        let (mut terminal, mut child) =
            spawn_setup(command.args(["--lang", language, "setup", "--agent", "claude"]));
        terminal.wait_output(&mut child, cancel);
        review(&mut terminal, &mut child, language);
        for height in [2, 3, 4] {
            rustix::termios::tcsetwinsize(
                &terminal.slave,
                rustix::termios::Winsize {
                    ws_row: height,
                    ws_col: 36,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                },
            )
            .unwrap();
            // Redraw on an input event, including on PTYs without SIGWINCH.
            let blocked = height < 4 || language == "ja";
            terminal.send(if blocked { b"\r" } else { b"\x1b[B" });
            terminal.wait_output(&mut child, if blocked { enlarge } else { cancel });
            assert!(!root.path().join("home/.claude").exists());
        }
        rustix::termios::tcsetwinsize(
            &terminal.slave,
            rustix::termios::Winsize {
                ws_row: 24,
                ws_col: 92,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .unwrap();
        terminal.send(b"\x1b[A");
        wait_review(&mut terminal, &mut child, language);
        assert!(!root.path().join("home/.claude").exists());
        terminal.send(b"\r");
        assert!(terminal.finish(child).status.success());
        assert!(root.path().join("home/.claude/settings.json").is_file());
    }
}

#[test]
fn narrowed_skills_do_not_read_the_other_provider_config() {
    let root = setup_root();
    let mut command = env(root.path(), &["claude", "codex"]);
    let codex = root.path().join("home/.codex");
    fs::create_dir(&codex).unwrap();
    fs::write(codex.join("config.toml"), "[broken").unwrap();
    let report = result(
        &command
            .args(["setup", "--yes", "--agent", "claude", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(report["steps"][0]["outcome"], "ready");
    let hooks = &report["steps"][1];
    assert_eq!(hooks["component"], "hooks");
    if cfg!(windows) {
        assert_eq!(hooks["outcome"], "not_applicable");
        assert_eq!(hooks["diagnostic"]["code"], "hook_install_unsupported");
    } else {
        assert_eq!(hooks["outcome"], "ready");
    }
    assert_eq!(
        fs::read_to_string(codex.join("config.toml")).unwrap(),
        "[broken"
    );
}

#[test]
#[cfg(unix)]
fn setup_explains_a_receipt_socket_path_that_is_too_long() {
    let root = setup_root();
    let runtime = root.path().join("r".repeat(160));
    let output = env(root.path(), &["codex"])
        .env("XDG_RUNTIME_DIR", &runtime)
        .args(["setup", "--yes", "--agent", "codex", "--json"])
        .output()
        .unwrap();
    let report = failed_setup(&output);
    let hook = &report["steps"][1];
    assert_eq!(hook["component"], "hooks");
    assert_eq!(hook["outcome"], "failed");
    let diagnostic = &hook["diagnostic"];
    assert_eq!(diagnostic["code"], "worker_receipt_socket_path_too_long");
    let message = diagnostic["message"].as_str().unwrap();
    assert!(
        message.contains(
            &runtime
                .join("azami-hooks/receipt.sock")
                .display()
                .to_string()
        )
    );
    assert!(message.contains("shorter XDG_RUNTIME_DIR"), "{message}");
    assert!(!root.path().join("home/.codex/hooks.json").exists());
    assert!(!runtime.exists());
}

#[test]
fn codex_disabled_skill_is_unavailable_in_setup_plan() {
    let root = setup_root();
    let mut command = env(root.path(), &["codex"]);
    let codex = root.path().join("home/.codex");
    fs::create_dir(&codex).unwrap();
    fs::write(
        codex.join("config.toml"),
        "[[skills.config]]\nname = 'azami-member'\nenabled = false\n",
    )
    .unwrap();
    let output = command
        .args(["--lang", "en", "setup", "--yes", "--agent", "codex"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    let plan = String::from_utf8(output.stderr).unwrap();
    assert!(plan.contains("[-] Skills (codex)"), "{plan}");
    if cfg!(windows) {
        assert!(plan.contains("[-] Hooks (codex)"), "{plan}");
        assert!(!codex.join("hooks.json").exists());
    } else {
        assert!(plan.contains("[x] Hooks (codex)"), "{plan}");
        assert!(codex.join("hooks.json").is_file());
    }
}

#[test]
#[cfg(unix)]
fn saved_client_and_retired_pending_do_not_change_setup_guidance() {
    use azami_config::{
        CredentialKeyring, CredentialStore, CredentialTarget, KeyringError, SecretString,
    };
    struct FileOnly;
    impl CredentialKeyring for FileOnly {
        fn read(&self, _: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
            Err(KeyringError::Unavailable)
        }
        fn write(&self, _: &CredentialTarget, _: &SecretString) -> Result<(), KeyringError> {
            Err(KeyringError::Unavailable)
        }
    }
    let root = setup_root();
    let mut command = env(root.path(), &["claude"]);
    let origin = "https://127.0.0.1:9";
    let config = root.path().join("home/.config/azami");
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("config.toml"),
        format!("version = 1\nserver_url = '{origin}'\n"),
    )
    .unwrap();
    let store = CredentialStore::new(Some(root.path().join("data/azami/credentials")), FileOnly);
    store
        .save_client(origin, SecretString::from("fixture-client"))
        .unwrap();
    let record = SecretString::from(
        serde_json::json!({
            "scopes": "Both", "replace": false, "start_id": "test",
            "proof": null, "operator": null, "worker": "fixture-only",
            "replace_node": null, "attempt_id": "fixture-attempt", "effects": [],
            "complete_started": true, "active": true
        })
        .to_string(),
    );
    store
        .lock_pending_enrollment(origin)
        .unwrap()
        .save(&record)
        .unwrap();
    let report = result(
        &command
            .args(["setup", "--yes", "--agent", "claude", "--json"])
            .output()
            .unwrap(),
    );
    assert_eq!(
        report["registration_commands"],
        serde_json::json!([format!("azami node add '{origin}'")])
    );
}

#[test]
#[cfg(unix)]
fn setup_reports_worker_bound_to_another_origin_without_contacting_it() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let origin = format!("https://{}", server.local_addr().unwrap());
    let root = setup_root();
    let saved = root.path().join("home/.config/azami/worker-origin");
    fs::create_dir_all(saved.parent().unwrap()).unwrap();
    azami_config::save_worker_origin(&saved, "https://127.0.0.1:8").unwrap();
    let output = env(root.path(), &["claude"])
        .env("AZAMI_SERVER_URL", &origin)
        .args([
            "--lang", "en", "setup", "--yes", "--json", "--agent", "claude",
        ])
        .output()
        .unwrap();
    let report = result(&output);
    assert_eq!(report["registration_commands"], serde_json::json!([]));
    assert_eq!(
        report["registration_diagnostics"][0]["code"],
        "enrollment_worker_origin_changed"
    );
    assert_eq!(
        server.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(
        azami_config::load_worker_origin(&saved).unwrap(),
        "https://127.0.0.1:8"
    );
}

#[test]
#[cfg(unix)]
fn setup_keeps_its_selected_language_for_the_final_error() {
    let root = setup_root();
    let mut command = env(root.path(), &["claude"]);
    let (mut terminal, mut child) = spawn_setup(
        command
            .env("AZAMI_LANG", "en")
            .env("AZAMI_SERVER_URL", "http://127.0.0.1:9")
            .args(["setup", "--agent", "claude"]),
    );
    terminal.wait_output(&mut child, "Esc Cancel");
    terminal.send(b"\t");
    terminal.wait_output(&mut child, "Esc 中止");
    let plan = review(&mut terminal, &mut child, "ja");
    assert!(plan.contains("次回は AZAMI_LANG が優先"), "{plan}");
    terminal.send(b"\r");
    let diagnostic = terminal.wait_output(&mut child, "retry_safe: false");
    assert!(
        diagnostic.contains("enrollment_https_required"),
        "{diagnostic}"
    );
    assert!(
        !diagnostic.contains("effective Server origin"),
        "{diagnostic}"
    );
    assert!(diagnostic.contains("HTTPS"), "{diagnostic}");
    assert!(terminal.finish(child).status.success());
    assert!(root.path().join("home/.claude/settings.json").is_file());
}

#[test]
#[cfg(unix)]
fn interactive_setup_guides_loopback_http_to_https_enrollment() {
    use std::{io::ErrorKind, net::TcpListener};

    for (language, cancel, guidance) in [
        ("en", "Esc Cancel", "Use an HTTPS Server URL"),
        ("ja", "Esc 中止", "HTTPS の Server URL を指定してください"),
    ] {
        let root = setup_root();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let mut command = env(root.path(), &["claude"]);
        let (mut terminal, mut child) = spawn_setup(
            command
                .env("AZAMI_SERVER_URL", &origin)
                .args(["--lang", language, "setup", "--agent", "claude"]),
        );
        terminal.wait_output(&mut child, cancel);
        review(&mut terminal, &mut child, language);
        terminal.send(b"\r");
        let diagnostic = terminal.wait_output(&mut child, "retry_safe: false");
        for expected in ["enrollment_https_required", guidance, "next:"] {
            assert!(diagnostic.contains(expected), "{diagnostic}");
        }
        for unavailable in [
            "  1. ",
            "azami login",
            "azami worker join",
            "pairing",
            "ペアリング",
        ] {
            assert!(!diagnostic.contains(unavailable), "{diagnostic}");
        }
        let output = terminal.finish(child);
        assert!(output.status.success(), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stdout).contains(&origin));
        assert!(root.path().join("home/.claude/settings.json").is_file());
        assert!(!root.path().join("data/azami/credentials").exists());
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
}

#[test]
#[cfg(unix)]
fn non_interactive_setup_omits_code_commands_for_loopback_http() {
    use std::{io::ErrorKind, net::TcpListener};

    let root = setup_root();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let output = env(root.path(), &["claude"])
        .env("AZAMI_SERVER_URL", &origin)
        .args([
            "--lang", "ja", "setup", "--yes", "--json", "--agent", "claude",
        ])
        .output()
        .unwrap();
    let report = result(&output);
    assert_eq!(report["registration_commands"], serde_json::json!([]));
    let diagnostics = report["registration_diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1, "{report}");
    let diagnostic = &diagnostics[0];
    assert_eq!(diagnostic["code"], "enrollment_https_required");
    assert_eq!(diagnostic["retry_safe"], false);
    assert_eq!(
        diagnostic["next_commands"],
        serde_json::json!(["azami setup --help"])
    );
    let message = diagnostic["message"].as_str().unwrap();
    assert!(message.contains("HTTPS"), "{message}");
    assert!(root.path().join("home/.claude/settings.json").is_file());
    assert!(!root.path().join("data/azami/credentials").exists());
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[test]
#[cfg(unix)]
fn registration_explains_why_a_different_origin_is_blocked_without_contacting_it() {
    use std::{io::ErrorKind, net::TcpListener};

    let root = setup_root();
    let destination = TcpListener::bind("127.0.0.1:0").unwrap();
    destination.set_nonblocking(true).unwrap();
    let destination_origin = format!("https://{}", destination.local_addr().unwrap());
    let configured = TcpListener::bind("127.0.0.1:0").unwrap();
    let configured_origin = format!("https://{}", configured.local_addr().unwrap());
    let saved = root.path().join("home/.config/azami/worker-origin");
    fs::create_dir_all(saved.parent().unwrap()).unwrap();
    azami_config::save_worker_origin(&saved, &configured_origin).unwrap();
    let mut command = env(root.path(), &["claude"]);
    let (mut terminal, mut child) = spawn_setup(
        command
            .env("AZAMI_SERVER_URL", &destination_origin)
            .args(["--lang", "en", "setup", "--agent", "claude"]),
    );
    terminal.wait_output(&mut child, "Esc Cancel");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    let diagnostic = terminal.wait_output(&mut child, "next: azami node show");
    assert!(
        diagnostic.contains("enrollment_worker_origin_changed"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains("original registration origin"),
        "{diagnostic}"
    );
    assert!(!diagnostic.contains("press Enter to skip."), "{diagnostic}");
    let result = terminal.finish(child);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        azami_config::load_worker_origin(&saved).unwrap(),
        configured_origin
    );
    assert!(!String::from_utf8_lossy(&result.stdout).contains(&destination_origin));
    assert_eq!(
        destination.accept().unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
}

#[test]
#[cfg(unix)]
fn non_interactive_setup_never_probes_the_registered_server() {
    use azami_config::{
        CredentialScope, CredentialStore, CredentialTarget, OsKeyring, SecretString,
    };
    use std::{io::ErrorKind, net::TcpListener};

    let root = setup_root();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let origin = format!("https://{}", server.local_addr().unwrap());
    let worker = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    let credentials =
        CredentialStore::new(Some(root.path().join("data/azami/credentials")), OsKeyring);
    credentials
        .save_enrollment(&worker, Ok(SecretString::from("fixture-worker-credential")))
        .unwrap();
    let prepare = || {
        let output = env(root.path(), &["claude"])
            .env("AZAMI_SERVER_URL", &origin)
            .args(["setup", "--yes", "--json", "--agent", "claude"])
            .output()
            .unwrap();
        let report = result(&output);
        assert_eq!(report["registration_commands"], serde_json::json!([]));
        assert!(report.get("registration_diagnostics").is_none(), "{report}");
        assert!(root.path().join("home/.claude/settings.json").is_file());
    };
    prepare();
    assert_eq!(server.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    drop(server);
    prepare();
}

#[test]
#[cfg(unix)]
fn japanese_review_cannot_apply_in_a_one_column_terminal() {
    let root = setup_root();
    let mut command = env(root.path(), &["claude"]);
    let (mut terminal, mut child) =
        spawn_setup(command.args(["--lang", "ja", "setup", "--agent", "claude"]));
    terminal.wait_output(&mut child, "Esc 中止");
    review(&mut terminal, &mut child, "ja");
    rustix::termios::tcsetwinsize(
        &terminal.slave,
        rustix::termios::Winsize {
            ws_row: 180,
            ws_col: 1,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .unwrap();
    terminal.send(b"\x1b[A");
    terminal.wait_output(&mut child, "\x1b[2J");
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "\x1b[2J");
    terminal.send(b"\x1b");
    assert!(terminal.finish(child).status.success());
    assert!(!root.path().join("home/.claude").exists());
}

#[test]
#[cfg(unix)]
fn setup_without_a_server_guides_worker_enrollment_only() {
    let root = setup_root();
    let output = env(root.path(), &["claude"])
        .env(azami_config::CLIENT_TOKEN_ENV, "fixture-environment-token")
        .args(["setup", "--yes", "--json", "--agent", "claude"])
        .output()
        .unwrap();
    let report = result(&output);
    assert_eq!(
        report["registration_commands"],
        serde_json::json!(["azami node add 'SERVER'"])
    );
    assert!(report.get("registration_diagnostics").is_none(), "{report}");
}

#[test]
#[cfg(unix)]
fn claude_setup_rejects_an_overlong_receipt_socket_without_changing_hooks() {
    let root = setup_root();
    let mut command = env(root.path(), &["claude"]);
    let settings = root.path().join("home/.claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let original = "{ \"hooks\": {} }";
    fs::write(&settings, original).unwrap();
    let runtime = root.path().join("r".repeat(160));
    let output = command
        .env("XDG_RUNTIME_DIR", &runtime)
        .args(["setup", "--yes", "--agent", "claude", "--json"])
        .output()
        .unwrap();

    let report = failed_setup(&output);
    let steps = report["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2, "{report}");
    assert_eq!(steps[0]["component"], "skills");
    assert_eq!(steps[0]["outcome"], "ready");
    assert!(
        root.path()
            .join("home/.claude/skills/azami-member/SKILL.md")
            .is_file()
    );
    let hook = &steps[1];
    assert_eq!(hook["component"], "hooks");
    assert_eq!(hook["outcome"], "failed");
    let diagnostic = &hook["diagnostic"];
    assert_eq!(diagnostic["code"], "worker_receipt_socket_path_too_long");
    assert_eq!(diagnostic["exit_code"], 78);
    assert_eq!(diagnostic["retry_safe"], false);
    let message = diagnostic["message"].as_str().unwrap();
    let socket = runtime.join("azami-hooks/receipt.sock");
    assert!(message.contains(socket.to_str().unwrap()), "{message}");
    assert!(message.contains("shorter XDG_RUNTIME_DIR"), "{message}");
    assert_eq!(fs::read_to_string(settings).unwrap(), original);
    assert!(!runtime.exists());
}

#[cfg(unix)]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn unqualified_hook_commands_keep_claude_and_codex_independent_of_antigravity() {
    let root = setup_root();
    let home = root.path().join("home");
    let hooks = home.join(".gemini/config/hooks.json");
    let marker = home.join(".gemini/.azami-configured-antigravity.json");
    let command = |args: &[&str]| {
        env(root.path(), &["agy", "claude", "codex"])
            .args(args)
            .output()
            .unwrap()
    };
    let install = ["hooks", "install", "--json"];
    let config = ["config", "show", "--json"];

    result(&command(&install));
    assert!(!hooks.exists());
    assert!(!marker.exists());

    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    fs::write(&marker, "{broken").unwrap();
    result(&command(&install));
    let settings = result(&command(&config));
    for key in ["hooks.claude.user_settings", "hooks.codex.user_settings"] {
        assert_eq!(settings["settings"][key]["value"], "configured", "{key}");
    }

    let failure = command(&["hooks", "uninstall", "--json"]);
    assert!(!failure.status.success(), "{failure:?}");
    assert!(
        String::from_utf8_lossy(&failure.stderr).contains("Antigravity CLI"),
        "{failure:?}"
    );
    let settings = result(&command(&config));
    for key in ["hooks.claude.user_settings", "hooks.codex.user_settings"] {
        assert_eq!(
            settings["settings"][key]["value"], "not_configured",
            "{key}"
        );
    }
    assert_eq!(fs::read_to_string(&marker).unwrap(), "{broken");
    assert!(!hooks.exists());
}

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn antigravity_setup_round_trips_only_owned_settings() {
    let root = setup_root();
    let profile = root
        .path()
        .join("home/.gemini/antigravity-cli/settings.json");
    let hooks = root.path().join("home/.gemini/config/hooks.json");
    let command = |args: &[&str]| env(root.path(), &["agy"]).args(args).output().unwrap();
    let settings = |path: &Path| serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap();
    let setup = ["setup", "--yes", "--agent", "agy", "--json"];
    let install = ["hooks", "install", "--agent", "agy", "--json"];
    let uninstall = ["hooks", "uninstall", "--json"];
    let config = ["config", "show", "--json"];
    let hook_status = "hooks.agy.user_settings";
    assert_eq!(
        result(&command(&config))["settings"][hook_status]["value"],
        "not_configured"
    );
    assert!(!profile.exists() && !hooks.exists());

    result(&command(&install));
    assert!(!profile.exists());
    assert_eq!(
        result(&command(&config))["settings"][hook_status]["value"],
        "configured"
    );
    let installed = settings(&hooks);
    let receipt_hook = &installed["azami-delivery-receipt"];
    assert_eq!(receipt_hook.as_object().unwrap().len(), 1);
    let command_line = &receipt_hook["PreInvocation"][0];
    assert_eq!(command_line["type"], "command");
    assert!(
        command_line["command"]
            .as_str()
            .unwrap()
            .contains("hook-receipt")
    );

    // An earlier install owns the old group and can replace it in place.
    let mut legacy = installed.clone();
    legacy["azami-delivery-receipt"]["SessionStart"] = serde_json::json!([]);
    legacy["azami-delivery-receipt"]["Stop"] = serde_json::json!([]);
    let marker = root
        .path()
        .join("home/.gemini/.azami-configured-antigravity.json");
    fs::write(&hooks, legacy.to_string()).unwrap();
    fs::write(marker, legacy.to_string()).unwrap();
    result(&command(&install));
    assert_eq!(settings(&hooks), installed);
    result(&command(&uninstall));

    let report = result(&command(&setup));
    assert_eq!(report["steps"].as_array().unwrap().len(), 2);
    let public = result(&command(&config));
    assert_eq!(
        public["settings"]["agy.shared_server"]["value"],
        "auto-start"
    );
    assert_eq!(
        public["settings"]["agy.shared_server"]["source"]["kind"],
        "file"
    );
    assert_eq!(public["settings"]["agy.title"]["value"], "configured");
    assert_eq!(
        public["settings"]["agy.status_line"]["value"],
        "not_configured"
    );
    let configured = settings(&profile);
    assert_eq!(configured["sharedServer"], "auto-start");
    assert!(configured.get("statusLine").is_none());
    assert_eq!(configured["title"]["type"], "command");
    assert!(
        configured["title"]["command"]
            .as_str()
            .unwrap()
            .contains("AZAMI_AGY_STATUS_LINE=1")
    );
    result(&command(&setup));
    assert_eq!(settings(&profile), configured);
    assert_eq!(settings(&hooks), installed);
    result(&command(&uninstall));
    assert_eq!(settings(&profile), serde_json::json!({}));
    assert_eq!(settings(&hooks), serde_json::json!({}));
    let public = result(&command(&config));
    assert_eq!(public["settings"]["agy.shared_server"]["value"], "off");
    assert_eq!(
        public["settings"]["agy.shared_server"]["source"]["kind"],
        "default"
    );

    let customized = serde_json::json!({
        "sharedServer": "auto-start",
        "statusLine": {"type":"command","command":"private status command"},
        "unrelated": true
    });
    fs::write(&profile, customized.to_string()).unwrap();
    let user_hooks = serde_json::json!({"user": {"Stop": [{"command":"private user hook"}]}});
    fs::write(&hooks, user_hooks.to_string()).unwrap();
    result(&command(&setup));
    let mut with_title = settings(&profile);
    let title = with_title.as_object_mut().unwrap().remove("title").unwrap();
    assert_eq!(with_title, customized);
    assert_eq!(title["type"], "command");
    assert!(
        title["command"]
            .as_str()
            .unwrap()
            .contains("AZAMI_AGY_STATUS_LINE=1")
    );
    with_title["title"] = title;
    result(&command(&setup));
    assert_eq!(settings(&profile), with_title);
    let public = result(&command(&config));
    assert_eq!(public["settings"]["agy.status_line"]["value"], "custom");
    assert_eq!(public["settings"]["agy.title"]["value"], "configured");
    let shown = public.to_string();
    assert!(!shown.contains("private status command") && !shown.contains("private user hook"));
    result(&command(&uninstall));
    assert_eq!(settings(&profile), customized);
    assert_eq!(settings(&hooks), user_hooks);

    result(&command(&setup));
    let user_title = serde_json::json!({"type":"command","command":"private title command"});
    with_title["title"] = user_title;
    fs::write(&profile, with_title.to_string()).unwrap();
    result(&command(&setup));
    assert_eq!(settings(&profile), with_title);
    let public = result(&command(&config));
    assert_eq!(public["settings"]["agy.title"]["value"], "custom");
    assert!(!public.to_string().contains("private title command"));
    result(&command(&uninstall));
    assert_eq!(settings(&profile), with_title);

    let title_only = serde_json::json!({
        "sharedServer": "auto-start",
        "title": with_title["title"].clone()
    });
    fs::write(&profile, title_only.to_string()).unwrap();
    result(&command(&setup));
    assert_eq!(settings(&profile), title_only);
    result(&command(&uninstall));
    assert_eq!(settings(&profile), title_only);

    fs::write(&profile, "{}").unwrap();
    result(&command(&setup));
    let mut changed = settings(&profile);
    changed["sharedServer"] = "off".into();
    changed["title"]["command"] = "local replacement".into();
    fs::write(&profile, changed.to_string()).unwrap();
    result(&command(&uninstall));
    assert_eq!(settings(&profile), changed);

    let legacy_marker = root
        .path()
        .join("home/.gemini/.azami-configured-antigravity.json");
    let legacy = serde_json::json!({"statusLine": configured["title"].clone()});
    fs::write(&legacy_marker, legacy.to_string()).unwrap();
    fs::write(&profile, legacy.to_string()).unwrap();
    result(&command(&uninstall));
    assert_eq!(settings(&profile), serde_json::json!({}));

    fs::write(&profile, "{broken private setting").unwrap();
    let failure = command(&setup);
    assert!(!failure.status.success(), "{failure:?}");
    assert_eq!(
        fs::read_to_string(profile).unwrap(),
        "{broken private setting"
    );
    assert_eq!(settings(&hooks), user_hooks);
}

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn antigravity_setup_cancels_before_touching_provider_settings() {
    let root = setup_root();
    let (mut terminal, mut child) =
        spawn_setup(env(root.path(), &["agy"]).args(["--lang", "en", "setup", "--agent", "agy"]));
    terminal.wait_output(&mut child, "Esc Cancel");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\x1b");
    let outcome = terminal.finish(child);
    assert!(outcome.status.success(), "{outcome:?}");
    assert!(!root.path().join("home/.gemini").exists());
}

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn antigravity_setup_reopens_only_after_both_settings_are_applied() {
    for (skip_title, fail_install) in [(true, false), (false, true), (false, false)] {
        let root = setup_root();
        let (mut terminal, mut child) = spawn_setup(
            env(root.path(), &["agy"]).args(["--lang", "en", "setup", "--agent", "agy"]),
        );
        terminal.wait_output(&mut child, "Esc Cancel");
        if skip_title {
            terminal.send(b"\x1b[B ");
            terminal.wait_output(&mut child, "[ ] Add a silent Antigravity title");
        }
        review(&mut terminal, &mut child, "en");
        let hooks = root.path().join("home/.gemini/config/hooks.json");
        if fail_install {
            fs::create_dir_all(hooks.parent().unwrap()).unwrap();
            fs::write(&hooks, r#"{"azami-delivery-receipt":{"Stop":[]}}"#).unwrap();
        }
        terminal.send(b"\r");
        let output = terminal.finish(child);
        assert_eq!(output.status.success(), !fail_install, "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let profile = root
            .path()
            .join("home/.gemini/antigravity-cli/settings.json");
        let settings: Value = serde_json::from_slice(&fs::read(&profile).unwrap()).unwrap();
        let ready = !skip_title && !fail_install;
        assert_eq!(settings["sharedServer"], "auto-start");
        assert_eq!(settings.get("title").is_some(), ready);
        assert!(
            stdout.contains(
                "Enable the shared server on next agy launch (allows notice delivery): ready"
            ),
            "{stdout}"
        );
        assert_eq!(
            stdout.matches("Reopen Antigravity").count(),
            usize::from(ready),
            "{stdout}"
        );
        assert_eq!(
            stdout.matches("Next command: agy").count(),
            usize::from(ready),
            "{stdout}"
        );
        if skip_title {
            let (mut terminal, mut child) = spawn_setup(
                env(root.path(), &["agy"]).args(["--lang", "en", "setup", "--agent", "agy"]),
            );
            terminal.wait_output(&mut child, "Esc Cancel");
            review(&mut terminal, &mut child, "en");
            terminal.send(b"\r");
            let output = terminal.finish(child);
            assert!(output.status.success(), "{output:?}");
            let stdout = String::from_utf8(output.stdout).unwrap();
            let settings: Value = serde_json::from_slice(&fs::read(&profile).unwrap()).unwrap();
            assert_eq!(settings["sharedServer"], "auto-start");
            assert_eq!(settings["title"]["type"], "command");
            assert!(hooks.is_file());
            assert_eq!(
                stdout.matches("Reopen Antigravity").count(),
                1,
                "second setup must guide the completed profile: {stdout}"
            );
            assert_eq!(stdout.matches("Next command: agy").count(), 1, "{stdout}");
            assert!(
                stdout
                    .contains("Add a silent Antigravity title callback and delivery hooks: ready"),
                "{stdout}"
            );
        }
    }
}

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn antigravity_setup_guides_missing_title_and_hook_repairs() {
    let mut missing = Vec::new();
    for (language, cancel, title_choice, title_hint, hook_hint) in [
        (
            "en",
            "Esc Cancel",
            "Add a silent Antigravity title callback and delivery hooks",
            "To seat an agy window, you also need the title setting and the delivery hook. Run azami setup --agent agy again and select the option to add the title callback and delivery hook.",
            "The delivery hook is missing. Run azami hooks install --agent agy to restore it.",
        ),
        (
            "ja",
            "Esc 中止",
            "Antigravity の無出力タイトルコールバックと配送フックを追加する",
            "agy の窓を席にするには、タイトルの設定と配送フックも必要です。`azami setup --agent agy` をもう一度実行し、タイトルと配送フックを追加する項目を選んでください。",
            "配送フックがありません。`azami hooks install --agent agy` を実行すると戻ります。",
        ),
    ] {
        let root = setup_root();
        let command = || env(root.path(), &["agy", "claude", "codex"]);
        let setup = |skip_title| {
            let (mut terminal, mut child) =
                spawn_setup(command().args(["--lang", language, "setup", "--agent", "agy"]));
            terminal.wait_output(&mut child, cancel);
            if skip_title {
                terminal.send(b"\x1b[B ");
                terminal.wait_output(&mut child, &format!("[ ] {title_choice}"));
            }
            let reviewed = review(&mut terminal, &mut child, language);
            assert_eq!(reviewed.contains(title_choice), !skip_title, "{reviewed}");
            terminal.send(b"\r");
            terminal.finish(child)
        };
        let setup_again = |agent| {
            command()
                .args(["--lang", language, "setup", "--agent", agent, "--yes"])
                .output()
                .unwrap()
        };
        let stdout = |output: Output| {
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        let check = |output: &str, title_count, hook_count| {
            assert_eq!(output.matches(title_hint).count(), title_count, "{output}");
            assert_eq!(output.matches(hook_hint).count(), hook_count, "{output}");
        };
        let shared_only = stdout(setup(true));
        let complete = stdout(setup(false));
        let hooks = root.path().join("home/.gemini/config/hooks.json");
        let installed = fs::read(&hooks).unwrap();
        fs::remove_file(&hooks).unwrap();
        let hook_missing = stdout(setup_again("agy"));
        assert!(!hooks.exists());
        for agent in ["claude", "codex"] {
            check(&stdout(setup_again(agent)), 0, 0);
            assert!(!hooks.exists());
        }
        stdout(
            command()
                .args(["--lang", language, "hooks", "install", "--agent", "agy"])
                .output()
                .unwrap(),
        );
        assert_eq!(fs::read(&hooks).unwrap(), installed);
        check(&stdout(setup_again("agy")), 0, 0);
        check(&complete, 0, 0);
        for (output, hint, unexpected) in [
            (shared_only, title_hint, hook_hint),
            (hook_missing, hook_hint, title_hint),
        ] {
            assert!(!output.contains(unexpected), "{output}");
            if output.matches(hint).count() != 1 {
                missing.push((language, hint, output));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "Missing or repeated guidance: {missing:#?}"
    );
}
