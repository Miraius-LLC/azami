#![cfg(unix)]

#[allow(dead_code)]
#[path = "support/pairing_terminal.rs"]
mod pairing_terminal;

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use serde_json::Value;

fn env(root: &Path, agents: &[&str]) -> Command {
    setup_env(Command::new(env!("CARGO_BIN_EXE_azami")), root, agents)
}

fn setup_env(mut command: Command, root: &Path, agents: &[&str]) -> Command {
    let home = root.join("home");
    let bin = root.join("bin");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&bin).unwrap();
    for program in agents {
        let path = bin.join(program);
        fs::write(&path, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    command
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_RUNTIME_DIR", root.join("run"))
        .env("PATH", bin)
        .current_dir(root);
    command
}

fn result(output: &Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["result"].clone()
}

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
    let root = tempfile::tempdir().unwrap();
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
            assert_eq!(json["next_commands"][0], "azami setup --yes");
            assert_eq!(json["retry_safe"], false);
        }
        assert!(!root.path().join("home/.claude").exists());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn yes_filters_components_and_repeat_keeps_owned_files_and_json() {
    let root = tempfile::tempdir().unwrap();
    let run = |language, yes| {
        env(root.path(), &["claude", "codex"])
            .args([
                "--lang", language, "setup", yes, "--agent", "claude", "--json",
            ])
            .output()
            .unwrap()
    };
    let first = result(&run("en", "--yes"));
    assert_eq!(first["steps"].as_array().unwrap().len(), 2);
    for step in first["steps"].as_array().unwrap() {
        assert_eq!(step["agent"], "claude");
        assert_eq!(step["outcome"], "ready", "{step}");
    }
    let home = root.path().join("home");
    assert!(!home.join(".codex").exists());
    let paths = [
        home.join(".claude/settings.json"),
        home.join(".claude/skills/azami-member/SKILL.md"),
    ];
    let snapshot = |paths: &[PathBuf]| {
        paths
            .iter()
            .map(|path| {
                use std::os::unix::fs::MetadataExt as _;
                let metadata = fs::metadata(path).unwrap();
                (
                    metadata.ino(),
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
fn an_optional_failure_keeps_independent_steps_and_registration_guidance() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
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
    assert!(
        report["registration_commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|command| command == "azami worker join 'SERVER' --code")
    );
    assert_eq!(
        fs::read_to_string(codex.join("hooks.json")).unwrap(),
        "invalid JSON"
    );
    assert!(!root.path().join("config/azami/worker-origin").exists());
}

fn interactive(root: &Path, agents: &[&str]) -> (pairing_terminal::Terminal, std::process::Child) {
    spawn_setup(env(root, agents).env("LC_ALL", "ja_JP.UTF-8").arg("setup"))
}

fn spawn_setup(command: &mut Command) -> (pairing_terminal::Terminal, std::process::Child) {
    spawn_setup_at(command, 92, 24)
}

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

fn review(
    terminal: &mut pairing_terminal::Terminal,
    child: &mut std::process::Child,
    language: &str,
) -> String {
    terminal.send(b"\r");
    wait_review(terminal, child, language)
}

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

fn skip_registration(
    terminal: &mut pairing_terminal::Terminal,
    child: &mut std::process::Child,
    language: &str,
) -> String {
    let prompt = if language == "ja" {
        "Enter でスキップします。"
    } else {
        "press Enter to skip."
    };
    let menu = terminal.wait_output(child, prompt);
    terminal.send(b"\r");
    menu
}

#[test]
fn interactive_setup_shows_one_localized_checklist_and_applies_toggles() {
    let root = tempfile::tempdir().unwrap();
    let (mut terminal, mut child) = interactive(root.path(), &["claude"]);
    let first = terminal.wait_output(&mut child, "Esc 中止");
    let logo = first.find("⢠").expect("horizontal setup logo");
    assert!(logo < first.find("言語  [ 日本語 ]").unwrap(), "{first}");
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
        !first.contains("Codex") && !first.contains("Herdr"),
        "{first}"
    );
    terminal.send(b"\x1b[B ");
    terminal.wait_output(&mut child, "[ ] フック");
    terminal.send(b"\x1b[B \x1b[A\r");
    let plan = wait_review(&mut terminal, &mut child, "ja");
    assert!(plan.contains("この内容で入れる"), "{plan}");
    assert!(plan.contains("スキル (claude)"), "{plan}");
    assert!(!plan.contains("フック (claude)"), "{plan}");
    assert!(!root.path().join("home/.claude").exists());
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "\x1b[?1049l");
    skip_registration(&mut terminal, &mut child, "ja");
    let output = pairing_terminal::finish(child);
    terminal.assert_modes_restored();
    assert!(output.status.success(), "{output:?}");
    let result = String::from_utf8(output.stdout).unwrap();
    assert!(result.contains("スキル (claude): 準備完了"), "{result}");
    assert!(result.contains("フック (claude): スキップ"), "{result}");
    assert!(!root.path().join("home/.claude/settings.json").exists());
    assert!(!root.path().join("home/.codex").exists());
    assert!(!root.path().join("config/azami/config.toml").exists());
}

#[test]
fn interactive_setup_cancels_without_writing() {
    let root = tempfile::tempdir().unwrap();
    let (mut terminal, mut child) = interactive(root.path(), &["claude", "codex", "herdr"]);
    let first = terminal.wait_output(&mut child, "Esc 中止");
    for label in ["Claude Code", "Codex", "プラグイン", "[-] Herdr"] {
        assert!(first.contains(label), "{first}");
    }
    terminal.send(b"\t");
    terminal.wait_output(&mut child, "Language  [ English ]");
    terminal.send(b"\x1b");
    let output = pairing_terminal::finish(child);
    terminal.assert_modes_restored();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(!root.path().join("config/azami/config.toml").exists());
    assert!(!root.path().join("home/.claude").exists());
    assert!(!root.path().join("home/.codex").exists());
}

#[test]
fn review_can_cancel_a_checked_install_and_changed_language_without_writing() {
    let root = tempfile::tempdir().unwrap();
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
        assert!(!root.path().join("config/azami/config.toml").exists());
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
    let output = pairing_terminal::finish(child);
    terminal.assert_modes_restored();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_unmodified();
}

#[test]
fn non_interactive_herdr_link_preserves_explicit_enablement_and_converges() {
    let root = tempfile::tempdir().unwrap();
    let run = || {
        env(root.path(), &[])
            .args(["setup", "-y", "--json"])
            .output()
            .unwrap()
    };
    let bin = root.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let herdr = bin.join("herdr");
    fs::write(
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
    *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&herdr, fs::Permissions::from_mode(0o755)).unwrap();
    let first = result(&run());
    let step = &first["steps"][0];
    assert_eq!(step["component"], "herdr_plugin");
    assert_eq!(step["outcome"], "disabled", "{step}");
    let next = step["next_command"].as_str().unwrap();
    assert!(
        next.starts_with("herdr plugin link ") && next.ends_with(" --enabled"),
        "{next}"
    );

    assert_eq!(first, result(&run()));
    assert_eq!(
        fs::read_to_string(root.path().join("home/herdr-operations")).unwrap(),
        "--disabled\n"
    );
    let mut command = env(root.path(), &[]);
    let (mut terminal, mut child) = spawn_setup(command.args(["--lang", "en", "setup"]));
    terminal.wait_output(&mut child, "Esc Cancel");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    skip_registration(&mut terminal, &mut child, "en");
    let output = pairing_terminal::finish(child);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(root.path().join("home/enabled")).unwrap(),
        "true\n"
    );
    fs::write(root.path().join("home/source"), "github\n").unwrap();
    fs::write(root.path().join("home/enabled"), "false\n").unwrap();
    let managed = result(&run());
    assert_eq!(
        managed["steps"][0]["next_command"],
        "herdr plugin enable azami"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("home/herdr-operations")).unwrap(),
        "--disabled\n--enabled\n"
    );
}

#[test]
fn interactive_language_change_preserves_user_settings() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config/azami/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let initial = "# personal preferences\nversion = 1\nlang = 'en' # display only\n\n[client]\n\n";
    fs::write(&config, initial).unwrap();
    let (mut terminal, mut child) = interactive(root.path(), &["claude"]);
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
    skip_registration(&mut terminal, &mut child, "ja");
    let output = pairing_terminal::finish(child);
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
    skip_registration(&mut terminal, &mut child, "en");
    let output = pairing_terminal::finish(child);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read_to_string(&config).unwrap(), expected);
}

#[test]
fn explicit_language_and_yes_leave_preferences_unmodified() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config/azami/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let original = "version = 1\nlang = 'ja'\n";
    fs::write(&config, original).unwrap();
    let (mut terminal, mut child) =
        spawn_setup(env(root.path(), &["claude"]).args(["--lang", "en", "setup"]));
    let first = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(!first.contains("Language  ["), "{first}");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    skip_registration(&mut terminal, &mut child, "en");
    let output = pairing_terminal::finish(child);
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
fn interactive_language_change_creates_versioned_user_configuration() {
    let root = tempfile::tempdir().unwrap();
    let (mut terminal, mut child) = interactive(root.path(), &["claude"]);
    terminal.wait_output(&mut child, "Esc 中止");
    terminal.send(b"\x1b[D");
    terminal.wait_output(&mut child, "Language  [ English ]");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    skip_registration(&mut terminal, &mut child, "en");
    assert!(pairing_terminal::finish(child).status.success());
    assert_eq!(
        fs::read_to_string(root.path().join("config/azami/config.toml")).unwrap(),
        "lang = \"en\"\nversion = 1\n"
    );
}

#[test]
fn hook_write_failure_keeps_the_typed_cause_and_retry_command() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let mut command = env(root.path(), &["codex"]);
    let codex = root.path().join("home/.codex");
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
fn unresponsive_herdr_is_unavailable_and_does_not_block_other_components() {
    let root = tempfile::tempdir().unwrap();
    let mut command = env(root.path(), &["claude"]);
    let herdr = root.path().join("bin/herdr");
    fs::write(&herdr, "#!/bin/sh\nexec /bin/sleep 30\n").unwrap();
    fs::set_permissions(&herdr, fs::Permissions::from_mode(0o755)).unwrap();
    let report = failed_setup(&command.args(["setup", "--yes", "--json"]).output().unwrap());
    assert_eq!(report["steps"][0]["outcome"], "ready", "{report}");
    let failure = &report["steps"][2];
    assert_eq!(failure["component"], "herdr_plugin");
    assert_eq!(failure["outcome"], "unavailable");
    assert_eq!(failure["operation"], "detect");
    assert_eq!(failure["path"], herdr.to_str().unwrap());
    assert_eq!(failure["diagnostic"]["code"], "setup_herdr_failed");
    assert!(
        failure["diagnostic"]["message"]
            .as_str()
            .unwrap()
            .contains("did not respond"),
        "{failure}"
    );
    assert_eq!(failure["next_command"], "herdr --version");
}

#[test]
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
        let root = tempfile::tempdir_in("/tmp").unwrap();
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
        terminal.wait_output(&mut child, "\x1b[?1049l");
        skip_registration(&mut terminal, &mut child, language);
        let output = pairing_terminal::finish(child);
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
fn herdr_registry_lookup_waits_for_confirmation() {
    let root = tempfile::tempdir().unwrap();
    let mut command = env(root.path(), &["claude"]);
    let herdr = root.path().join("bin/herdr");
    fs::write(
        &herdr,
        r#"#!/bin/sh
case "$1" in
    --version) printf 'herdr 0.9.5\n' ;;
    *) : > "$HOME/queried-registry" ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&herdr, fs::Permissions::from_mode(0o755)).unwrap();
    let (mut terminal, mut child) = spawn_setup(command.args(["--lang", "en", "setup"]));
    let checklist = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(checklist.contains("[x] Herdr"), "{checklist}");
    review(&mut terminal, &mut child, "en");
    let registry = root.path().join("home/queried-registry");
    assert!(!registry.exists());
    terminal.send(&[3]);
    assert!(pairing_terminal::finish(child).status.success());
    assert!(!registry.exists());
}

#[test]
fn invalid_herdr_status_reports_the_read_operation_on_apply() {
    let root = tempfile::tempdir().unwrap();
    let mut command = env(root.path(), &["claude"]);
    let herdr = root.path().join("bin/herdr");
    fs::write(
        &herdr,
        r#"#!/bin/sh
case "$1:$2" in
    --version:) printf 'herdr 0.9.5\n' ;;
    plugin:list) printf 'invalid registry response\n' ;;
    *) : > "$HOME/ran-installer" ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&herdr, fs::Permissions::from_mode(0o755)).unwrap();
    let report = failed_setup(&command.args(["setup", "--yes", "--json"]).output().unwrap());
    assert_eq!(report["steps"][0]["outcome"], "ready");
    let failure = &report["steps"][2];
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
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let output = env(root.path(), detected)
            .args(["setup", "--yes", "--json"])
            .output()
            .unwrap();
        let report = result(&output);
        assert_eq!(
            report["steps"].as_array().unwrap().len(),
            detected.len() * 2 + 1,
            "{report}"
        );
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
                    detected.contains(&provider),
                    "{detected:?}: {file}"
                );
            }
        }
        assert!(!root.path().join("config/azami/config.toml").exists());
    }
}

#[test]
fn narrow_review_shows_controls_and_scrolls_to_settings_in_both_languages() {
    for (language, cancel, apply, settings) in [
        ("en", "Esc Cancel", "Install and save", "(config.toml)"),
        ("ja", "Esc 中止", "インストールと保存", "（config.toml）"),
    ] {
        let root = tempfile::tempdir_in("/tmp").unwrap();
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
        assert!(pairing_terminal::finish(child).status.success());
        terminal.assert_modes_restored();
        assert!(!root.path().join("home/.claude").exists());
        assert!(!root.path().join("home/.codex").exists());
    }
}

#[test]
fn package_upgrade_relinks_the_current_manifest_with_the_previous_enabled_state() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let root_path = root.path();
    let installed = |version: &str| {
        let package = root_path.join("Cellar/azami").join(version);
        let executable = package.join("bin/azami");
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        let compiled = env!("CARGO_BIN_EXE_azami");
        if fs::hard_link(compiled, &executable).is_err() {
            fs::copy(compiled, &executable).unwrap();
        }
        let manifest = package.join("share/azami/herdr/herdr-plugin.toml");
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(&manifest, "id = 'azami'\n").unwrap();
        (executable, manifest.canonicalize().unwrap())
    };
    let (_, old_manifest) = installed("0.0.3");
    let (current, current_manifest) = installed("0.0.4");
    fs::remove_file(&old_manifest).unwrap();

    for (enabled, flag, outcome) in [
        (true, "--enabled", "ready"),
        (false, "--disabled", "disabled"),
    ] {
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
        fs::write(&herdr, r#"#!/bin/sh
case "$1:$2" in
    --version:) printf 'herdr 0.9.5\n' ;;
    plugin:list)
        read -r manifest < "$HOME/manifest"
        read -r enabled < "$HOME/enabled"
        printf '{"result":{"plugins":[{"manifest_path":"%s","enabled":%s}]}}\n' "$manifest" "$enabled"
        ;;
    plugin:link)
        [ -f "$3" ] || exit 1
        printf '%s\n' "$3" > "$HOME/manifest"
        printf '%s\n' "$4" >> "$HOME/operations"
        ;;
    *) exit 1 ;;
esac
"#).unwrap();
        fs::set_permissions(&herdr, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(result(&run())["steps"][0]["outcome"], outcome);
        assert_eq!(
            fs::read_to_string(home.join("manifest"))
                .unwrap()
                .trim_end(),
            current_manifest.to_str().unwrap()
        );
        assert_eq!(result(&run())["steps"][0]["outcome"], outcome);
        assert_eq!(
            fs::read_to_string(home.join("operations")).unwrap(),
            format!("{flag}\n")
        );
    }
}

#[test]
fn damaged_user_config_reports_unavailable_worker_and_preserves_the_file() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config/azami/config.toml");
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
    assert_eq!(worker["next_command"], "azami config explain");
    let reason = worker["diagnostic"]["message"].as_str().unwrap();
    assert!(reason.contains(config.to_str().unwrap()), "{reason}");
    assert!(reason.contains("Correct the TOML syntax"), "{reason}");
    assert_eq!(fs::read_to_string(config).unwrap(), original);
}

#[test]
fn preference_save_failure_is_reported_after_other_installers_finish() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config/azami/config.toml");
    let (mut terminal, mut child) = spawn_setup(
        env(root.path(), &["claude"])
            .env("LC_ALL", "ja_JP.UTF-8")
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
    let output = pairing_terminal::finish(child);
    assert_eq!(output.status.code(), Some(78), "{output:?}");
    let result = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "Skills (claude): ready",
        "setup_language_save",
        config.to_str().unwrap(),
        "retry_safe: false",
        "next: azami config explain",
    ] {
        assert!(result.contains(expected), "{result}");
    }
    assert!(config.is_dir());
    assert!(root.path().join("home/.claude/settings.json").is_file());
}

#[test]
fn registration_scope_selection_does_not_write_until_the_origin_is_confirmed() {
    let root = tempfile::tempdir().unwrap();
    let mut command = env(root.path(), &["claude"]);
    let (mut terminal, mut child) =
        spawn_setup(command.args(["--lang", "en", "setup", "--agent", "claude"]));
    terminal.wait_output(&mut child, "Esc Cancel");
    review(&mut terminal, &mut child, "en");
    terminal.send(b"\r");
    let menu = terminal.wait_output(&mut child, "press Enter to skip.");
    assert!(menu.contains("3. Operator and Worker"), "{menu}");
    terminal.send(b"3\r");
    terminal.wait_output(&mut child, "Server HTTPS URL");
    assert!(root.path().join("home/.claude/settings.json").is_file());
    assert!(!root.path().join("config/azami/config.toml").exists());
    assert!(!root.path().join("config/azami/worker-origin").exists());
    assert!(
        !root
            .path()
            .join("home/.local/share/azami/credentials")
            .exists()
    );
    terminal.send(b"\r");
    let output = pairing_terminal::finish(child);
    assert!(output.status.success(), "{output:?}");
    let guidance = String::from_utf8(output.stdout).unwrap();
    assert!(
        guidance.contains("azami login 'SERVER' --with-worker"),
        "{guidance}"
    );
    assert!(root.path().join("home/.claude/settings.json").is_file());
}
