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
    let home = root.join("home");
    let bin = root.join("bin");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&bin).unwrap();
    for program in agents {
        let path = bin.join(program);
        fs::write(&path, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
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
    let output = env(root.path(), &["claude"])
        .env("CI", "true")
        .args(["setup", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "setup_terminal_required");
    assert_eq!(diagnostic["next_commands"][0], "azami setup --yes");
    assert!(!root.path().join("home/.claude").exists());
    assert!(output.stdout.is_empty());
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
            .any(|command| command == "azami worker join SERVER")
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
    let terminal = pairing_terminal::Terminal::new();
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

#[test]
fn interactive_setup_shows_one_localized_checklist_and_applies_toggles() {
    let root = tempfile::tempdir().unwrap();
    let (mut terminal, mut child) = interactive(root.path(), &["claude"]);
    let first = terminal.wait_output(&mut child, "Esc 中止");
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
            printf '{"result":{"plugins":[{"manifest_path":"%s","enabled":false}]}}\n' "$manifest"
        else
            printf '{"result":{"plugins":[]}}\n'
        fi
        ;;
    link)
        [ "$4" = --disabled ] && [ -f "$3" ] || exit 1
        printf '%s\n' "$3" > "$HOME/manifest"
        printf 'link\n' >> "$HOME/herdr-operations"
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
    assert_eq!(step["next_command"], "herdr plugin enable azami");
    assert_eq!(first, result(&run()));
    assert_eq!(
        fs::read_to_string(root.path().join("home/herdr-operations")).unwrap(),
        "link\n"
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
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let mut command = env(root.path(), &["codex"]);
    let codex = root.path().join("home/.codex");
    fs::create_dir(&codex).unwrap();
    fs::write(codex.join("hooks.json"), "{broken").unwrap();
    let (mut terminal, mut child) = spawn_setup(command.args(["--lang", "en", "setup"]));
    let list = terminal.wait_output(&mut child, "Esc Cancel");
    assert!(list.contains("[-] Hooks: cannot verify"), "{list}");
    assert!(list.contains("not valid JSON"), "{list}");
    terminal.send(b"\x1b[B ");
    let plan = review(&mut terminal, &mut child, "en");
    assert!(plan.contains("Skills (codex)"), "{plan}");
    assert!(!plan.contains("Hooks (codex)"), "{plan}");
    terminal.send(b"\r");
    terminal.wait_output(&mut child, "\x1b[?1049l");
    let output = pairing_terminal::finish(child);
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    let result = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "Hooks (codex): cannot verify",
        "Read status",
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
