#[path = "support/enrolled_worker.rs"]
mod enrolled_worker;
#[path = "support/fixture_operator.rs"]
mod fixture_operator;
#[cfg(unix)]
#[path = "support/receipt_socket.rs"]
mod receipt_socket;
#[cfg(all(unix, feature = "bundled-herdr"))]
#[path = "support/socket.rs"]
mod socket_fixture;
mod support;

use std::process::Command;

#[cfg(unix)]
#[test]
fn skills_install_skips_disabled_legacy_role_from_linked_codex_config() {
    use std::{fs, os::unix::fs::symlink};

    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let codex_home = temp.path().join("codex");
    let dotfiles = temp.path().join("dotfiles");
    let workspace = temp.path().join("workspace");
    for directory in [&home.join(".claude"), &codex_home, &dotfiles, &workspace] {
        fs::create_dir_all(directory).unwrap();
    }
    let settings = "[[skills.config]]\nname = 'azami-member'\nenabled = false\n";
    let source = dotfiles.join("codex.toml");
    fs::write(&source, settings).unwrap();
    let config = codex_home.join("config.toml");
    symlink("../dotfiles/codex.toml", &config).unwrap();
    let azami = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
        command
            .env_clear()
            .env("HOME", &home)
            .env("CODEX_HOME", &codex_home)
            .current_dir(&workspace)
            .args(["--lang", "en", "--json", "skills"]);
        command
    };
    let status = azami().arg("status").output().unwrap();
    assert!(status.status.success(), "{status:?}");
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert!(status["result"].as_array().unwrap().iter().any(|entry| {
        entry["agent"] == "codex"
            && entry["skill"] == "azami-member"
            && entry["disabled_by_codex"] == true
    }));

    let legacy = codex_home.join("skills/azami-member");
    fs::create_dir_all(&legacy).unwrap();
    let previous = legacy.join("SKILL.md");
    fs::write(&previous, "legacy member skill").unwrap();
    let output = azami().arg("install").output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("Skipping") && stderr.contains("azami-member"),
        "{stderr}"
    );
    assert!(stderr.contains("config.toml\":3"), "{stderr}");
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = result["result"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|entry| entry["state"] == "current"));
    for path in [
        ".agents/skills/azami-coordinator/SKILL.md",
        ".claude/skills/azami-coordinator/SKILL.md",
        ".claude/skills/azami-member/SKILL.md",
    ] {
        assert!(home.join(path).is_file(), "{path}");
    }
    assert!(!home.join(".agents/skills/azami-member").exists());
    assert_eq!(fs::read_to_string(previous).unwrap(), "legacy member skill");
    assert_eq!(
        fs::read_link(config).unwrap(),
        std::path::Path::new("../dotfiles/codex.toml")
    );
    assert_eq!(fs::read_to_string(source).unwrap(), settings);
}

#[test]
fn skills_install_skips_disabled_legacy_role_when_codex_home_is_in_workspace() {
    assert_install_skips_disabled_legacy_role_in_workspace(|workspace| workspace.join(".codex"));
}

#[cfg(unix)]
#[test]
fn skills_install_skips_disabled_legacy_role_when_workspace_links_to_codex_home() {
    assert_install_skips_disabled_legacy_role_in_workspace(|workspace| {
        let codex_home = workspace.with_file_name("codex");
        std::fs::create_dir(&codex_home).unwrap();
        std::os::unix::fs::symlink("../codex", workspace.join(".codex")).unwrap();
        codex_home
    });
}

fn assert_install_skips_disabled_legacy_role_in_workspace(
    configure_codex_home: impl FnOnce(&std::path::Path) -> std::path::PathBuf,
) {
    use std::fs;

    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let workspace = temp.path().join("workspace");
    fs::create_dir(&workspace).unwrap();
    let codex_home = configure_codex_home(&workspace);
    let legacy = codex_home.join("skills/azami-member");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(&legacy).unwrap();
    let config = codex_home.join("config.toml");
    let settings = "[[skills.config]]\nname = 'azami-member'\nenabled = false\n";
    fs::write(&config, settings).unwrap();
    let previous = legacy.join("SKILL.md");
    fs::write(&previous, "legacy member skill").unwrap();

    let install = || {
        Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .env("HOME", &home)
            .env("CODEX_HOME", &codex_home)
            .current_dir(&workspace)
            .args(["--lang", "en", "--json", "skills", "install"])
            .output()
            .unwrap()
    };
    let output = install();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("Skipping") && stderr.contains("azami-member"),
        "{stderr}"
    );
    assert!(stderr.contains("config.toml\":3"), "{stderr}");
    for path in [
        ".agents/skills/azami-coordinator/SKILL.md",
        ".claude/skills/azami-coordinator/SKILL.md",
        ".claude/skills/azami-member/SKILL.md",
    ] {
        assert!(home.join(path).is_file(), "{path}");
    }
    assert!(!home.join(".agents/skills/azami-member").exists());
    assert_eq!(fs::read_to_string(previous).unwrap(), "legacy member skill");
    assert_eq!(fs::read_to_string(config).unwrap(), settings);

    let duplicate = workspace.join(".claude/skills/azami-member");
    fs::create_dir_all(duplicate).unwrap();
    let output = install();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "skills_duplicate");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .replace("\\\\", "\\")
            .replace('\\', "/")
            .contains(".claude/skills/azami-member"),
        "{error}"
    );
}

#[test]
#[cfg(unix)]
fn skills_install_rejects_linked_workspace_duplicates_for_disabled_codex_role() {
    use std::{fs, os::unix::fs::symlink};

    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let workspace = temp.path().join("workspace");
    let codex_home = temp.path().join("codex");
    let codex_skills = codex_home.join("skills");
    let legacy = codex_skills.join("azami-member");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(&legacy).unwrap();
    fs::write(
        codex_home.join("config.toml"),
        "[[skills.config]]\nname = 'azami-member'\nenabled = false\n",
    )
    .unwrap();
    fs::write(legacy.join("SKILL.md"), "legacy member skill").unwrap();

    for root in [".claude", ".agents"] {
        let workspace_root = workspace.join(root);
        fs::create_dir_all(&workspace_root).unwrap();
        let link = workspace_root.join("skills");
        symlink(&codex_skills, &link).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .env("HOME", &home)
            .env("CODEX_HOME", &codex_home)
            .current_dir(&workspace)
            .args(["--lang", "en", "--json", "skills", "install"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{root}: {output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], "skills_duplicate");
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .contains(&format!("{root}/skills/azami-member"))
        );
        fs::remove_file(link).unwrap();
    }
    assert!(!home.join(".claude/skills").exists());
    assert!(!home.join(".agents/skills").exists());
}

#[test]
fn message_write_explains_a_command_id_conflicting_with_send_input() {
    use std::io::Seek as _;

    let fixture = ServerConfigFixture::new("message-lookup-input");
    fixture.write("body.txt", "private-body");
    for (mode, expected) in [
        ("en", "The Message was not sent."),
        ("ja", "メッセージは送信されていません。"),
        ("json", "The Message was not sent."),
    ] {
        for destination in [
            &[][..],
            &["run:private-destination"][..],
            &["member", "--member", "private-member"][..],
        ] {
            let mut input = std::fs::File::open(fixture.0.join("body.txt")).unwrap();
            let mut command = fixture.azami();
            if mode == "json" {
                command.args(["--lang", "ja", "--json"]);
            } else {
                command.args(["--lang", mode]);
            }
            let output = command
                .args([
                    "message",
                    "write",
                    "--team",
                    "run:private-team",
                    "--command-id=private-command",
                ])
                .args(destination)
                .stdin(input.try_clone().unwrap())
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            assert_eq!(input.stream_position().unwrap(), 0);
            let stderr = String::from_utf8(output.stderr).unwrap();
            for phrase in [
                expected,
                "--command-id",
                "</dev/null",
                "azami message write --help",
            ] {
                assert!(stderr.contains(phrase), "{stderr}");
            }
            assert!(!stderr.contains("private-"), "{stderr}");
            if mode == "json" {
                let diagnostic: serde_json::Value = serde_json::from_str(&stderr).unwrap();
                assert_eq!(diagnostic["code"], "invalid_arguments");
                assert_eq!(diagnostic["retry_safe"], false);
                assert_eq!(
                    diagnostic["next_commands"],
                    serde_json::json!(["azami message write --help"])
                );
            }
        }
    }
}

#[test]
fn invalid_stage_one_targets_stop_before_credentials() {
    let fixture = ServerConfigFixture::new("stage-one-targets");
    for (args, expected_code, option, next) in [
        (
            &["team", "show", "--team="][..],
            "missing_target",
            "--team",
            "azami team show --help",
        ),
        (
            &["member", "add", "role@window", "--team", " "][..],
            "missing_target",
            "--team",
            "azami member add --help",
        ),
        (
            &["task", "write", "", "--kind", "result"][..],
            "missing_target",
            "--task",
            "azami task write --help",
        ),
        (
            &["task", "read", "--task", " "][..],
            "missing_target",
            "--task",
            "azami task read --help",
        ),
        (
            &["task", "close"][..],
            "missing_target",
            "--task",
            "azami task close --help",
        ),
        (
            &["task", "close", "task:one", "--task", "task:other"][..],
            "conflicting_target",
            "--task",
            "azami task close --help",
        ),
        (
            &[
                "team",
                "create",
                "fixture-team",
                "--formation",
                "unused",
                "--seat",
                "lead=CoOrDiNaToR@window",
            ][..],
            "reserved_member_id",
            "reserved",
            "azami team create --help",
        ),
    ] {
        let output = fixture.azami().arg("--json").args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], expected_code, "{args:?}: {error}");
        assert!(
            error["message"].as_str().unwrap().contains(option),
            "{error}"
        );
        assert_eq!(error["next_commands"][0], next, "{error}");
    }
}

#[test]
fn task_ids_without_a_prefix_get_command_specific_guidance() {
    let fixture = ServerConfigFixture::new("task-id-prefix");
    for (verb, args) in [
        ("read", &["private-value"][..]),
        ("write", &["--task", "private-value", "--kind", "result"]),
        ("wait", &["task:valid", "private-value"]),
        ("close", &["--task", "private-value"]),
        ("cancel", &["private-value", "--reason", "Replaced"]),
    ] {
        let next = format!("azami task {verb} --help");
        let output = fixture
            .azami()
            .args(["--lang", "ja", "--json", "task", verb])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{verb}: {output:?}");
        assert!(output.stdout.is_empty());
        let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(report["code"], "task_id_prefix_required");
        assert_eq!(report["retry_safe"], false);
        assert_eq!(report["next_commands"][0], next);
        let message = report["message"].as_str().unwrap();
        assert!(
            message.contains("Include the task: prefix") && message.contains("task:example"),
            "{report}"
        );
        assert!(!String::from_utf8_lossy(&output.stderr).contains("private-value"));
    }
    let output = fixture
        .azami()
        .args(["--lang", "ja", "task", "read", "private-value"])
        .output()
        .unwrap();
    let message = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        message.contains("前置き") && message.contains("task:example"),
        "{message}"
    );
    assert!(
        message.contains("azami task read --help") && !message.contains("private-value"),
        "{message}"
    );
}

#[test]
fn member_add_explains_missing_and_conflicting_modes_before_credentials() {
    let fixture = ServerConfigFixture::new("member-add-modes");
    for args in [
        &[][..],
        &["--add", "review@test", "--new-role", "docs@other"],
        &["--new-role", "docs@other", "review@test"],
    ] {
        for language in ["en", "ja"] {
            let output = fixture
                .azami()
                .args(["--lang", language, "member", "add"])
                .args(args)
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            let error = String::from_utf8(output.stderr).unwrap();
            assert!(
                error.contains("--add") && error.contains("--new-role"),
                "{error}"
            );
            assert!(error.contains("azami member add --help"), "{error}");
            if !args.is_empty() {
                let separate = if language == "en" {
                    "separately"
                } else {
                    "別々"
                };
                assert!(
                    error.contains(separate) && !error.contains("docs@other"),
                    "{error}"
                );
            }
        }
        let output = fixture
            .azami()
            .args(["--json", "member", "add"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(
            error["code"],
            if args.is_empty() {
                "missing_target"
            } else {
                "invalid_arguments"
            }
        );
        assert_eq!(
            error["next_commands"],
            serde_json::json!(["azami member add --help"])
        );
    }
}

#[test]
fn bare_object_points_to_its_own_help_and_help_errors_hide_aliases() {
    let fixture = ServerConfigFixture::new("object-help");
    for object in ["team", "member", "task", "message", "pane", "skills"] {
        let output = fixture.azami().args(["--json", object]).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(
            error["diagnostic"]["reason"], "missing_subcommand",
            "{error}"
        );
        assert_eq!(
            error["next_commands"][0],
            format!("azami {object} --help"),
            "{error}"
        );
    }
    let output = fixture
        .azami()
        .args(["--lang", "en", "help", "bogus"])
        .output()
        .unwrap();
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(
        message.contains("team, member, task, message, pane"),
        "{message}"
    );
    for alias in ["teams", "members", "tasks", "messages", "panes"] {
        assert!(!message.contains(alias), "{message}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn task_create_only_checks_stdin_bytes_already_available() {
    use std::{fs::File, io::Write as _, process::Stdio, time::Duration};
    let fixture = ServerConfigFixture::new("task-create-input");
    for body in [None, Some("private fixture body")] {
        let (reader, writer) = rustix::pipe::pipe().unwrap();
        let mut writer = File::from(writer);
        if let Some(body) = body {
            writer.write_all(body.as_bytes()).unwrap();
        }
        let mut command = tokio::process::Command::from(fixture.azami());
        command
            .env("HOME", &fixture.0)
            .args([
                "--json",
                "task",
                "create",
                "member-2",
                "--summary",
                "Review",
                "--acceptance",
                "Report findings",
            ])
            .stdin(Stdio::from(reader))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // Keep the writer open in both cases. Neither a readiness check nor
        // rejection needs EOF, and the nonempty case does not race the child.
        let output = tokio::time::timeout(Duration::from_secs(5), command.output())
            .await
            .expect("task create must not wait for an open stdin pipe")
            .unwrap();
        drop(writer);
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        if body.is_some() {
            assert_eq!(output.status.code(), Some(2), "{error}");
            assert!(
                error.contains("task_create_stdin_not_supported") && error.contains("--summary"),
                "{error}"
            );
            assert!(!error.contains("private fixture body"), "{error}");
        } else {
            assert_eq!(output.status.code(), Some(15), "{error}");
            assert!(
                error.contains("client_member_credential_rejected"),
                "{error}"
            );
        }
    }
}

#[test]
fn build_identity_version_matches_embedded_metadata_without_configuration() {
    let fixture = ServerConfigFixture::new("build-version");
    let output = fixture
        .azami()
        .arg("--version")
        .env("AZAMI_SERVER_URL", "invalid-private-value")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("azami {}\n", azami_cli::build_identity::DISPLAY_VERSION)
    );
}

#[test]
fn executable_and_server_help_are_available() {
    for (args, entries) in [
        (&["help", "setup"][..], &["config", "server", "worker"][..]),
        (&["--version"][..], &["azami"][..]),
        (
            &["worker", "--help"][..],
            &["join", "pairing", "revoke"][..],
        ),
        (
            &["server", "--help"][..],
            &["start", "check-ready", "--config", "migrate"][..],
        ),
        (&["server", "migrate", "--help"][..], &["--config"][..]),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .args(args)
            .output()
            .expect("azami should start");
        assert!(
            output.status.success(),
            "azami {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let help = String::from_utf8(output.stdout).expect("help should be UTF-8");
        assert!(!help.contains("--database-url"));
        assert!(!help.split_whitespace().any(|word| word == "mcp"));
        for entry in entries {
            assert!(help.contains(entry), "azami {args:?} should list {entry}");
        }
    }
}

#[test]
fn help_and_version_work_without_operational_configuration() {
    let fixture = ServerConfigFixture::new("offline-presentation");
    for (language, usage) in [("en", "Usage:"), ("ja", "使い方:")] {
        for (argument, expected) in [("--help", usage), ("--version", "azami ")] {
            let run = |json| {
                let mut command = fixture.azami();
                command
                    .args(["--lang", language])
                    .env("AZAMI_SERVER_URL", "invalid-origin");
                if json {
                    command.arg("--json");
                }
                command.arg(argument).output().unwrap()
            };
            let output = run(false);
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert!(output.stderr.is_empty(), "{output:?}");
            let text = std::str::from_utf8(&output.stdout).unwrap();
            assert!(text.contains(expected), "{text}");

            let json = run(true);
            assert_eq!(json.status, output.status);
            assert_eq!(json.stdout, output.stdout);
            assert_eq!(json.stderr, output.stderr);
        }
    }
}

#[test]
fn member_status_requires_a_verified_local_binding() {
    let fixture = ServerConfigFixture::new("member-status-unverified");
    let output = fixture
        .azami()
        .args(["--json", "team", "show", "--team", "fixture-run"])
        .env("AZAMI_SERVER_URL", "http://127.0.0.1:1")
        .env(azami_config::CLIENT_TOKEN_ENV, "fixture-operator")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(15), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
    assert!(
        diagnostic.contains(r#""code":"client_member_credential_rejected""#),
        "{diagnostic}"
    );
    assert!(diagnostic.contains(r#""retry_safe":false"#), "{diagnostic}");
}

#[test]
fn executable_localizes_root_and_nested_help_using_display_precedence() {
    let fixture = ServerConfigFixture::new("localized-help");
    fixture.write("xdg/azami/config.toml", "version = 1\nlang = 'ja'\n");

    for (args, environment, expected) in [
        (
            &["--lang", "ja", "worker", "--help"][..],
            "en",
            &["Worker のデプロイ設定", "--config"][..],
        ),
        (
            &["--lang", "en", "worker", "--help"][..],
            "ja",
            &["Read Worker deployment settings", "--config"][..],
        ),
        (
            &["--lang", "en", "task", "wait", "--help"][..],
            "ja",
            &[
                "azami task wait -p",
                "--after=0",
                "end your turn while waiting",
            ][..],
        ),
        (
            &["--lang", "ja", "task", "wait", "--help"][..],
            "en",
            &[
                "azami task wait -p",
                "--after=0",
                "待つ間はターンを終えてください",
            ][..],
        ),
        (
            &["--lang", "en", "task", "read", "--help"][..],
            "ja",
            &["latest Report", "--history"][..],
        ),
        (
            &["--lang", "ja", "task", "read", "--help"][..],
            "en",
            &["最新の報告", "--history"][..],
        ),
        (
            &["--lang", "en", "message", "read", "--help"][..],
            "ja",
            &["latest received Message", "--history"][..],
        ),
        (
            &["--lang", "ja", "message", "read", "--help"][..],
            "en",
            &["最新の1件", "--history"][..],
        ),
        (
            &["--lang", "ja", "--help"][..],
            "en",
            &[
                "使い方:",
                "フォーメーションを調整",
                "--lang",
                "人が入れる・整えるとき",
                "azami skills show coordinator",
            ][..],
        ),
        (
            &["--lang=ja", "server", "migrate", "--help"][..],
            "en",
            &["使い方:", "未適用の台帳マイグレーション", "--config"][..],
        ),
        (
            &["--lang", "en", "--help"][..],
            "ja",
            &[
                "Usage:",
                "Coordinate coding agents",
                "azami skills show coordinator",
            ][..],
        ),
        (
            &["--lang=", "--help"][..],
            "en",
            &["Usage:", "Coordinate coding agents"][..],
        ),
        (&["--lang", " ", "--help"][..], "ja", &["使い方:"][..]),
        (&["--help"][..], "en", &["Usage:"][..]),
        (&["--help", "--", "--lang=ja"][..], "en", &["Usage:"][..]),
        (
            &["--lang", "ja", "--help", "--", "--lang=en"][..],
            "en",
            &["使い方:"][..],
        ),
        (&["--lang=", "--help"][..], " ", &["使い方:"][..]),
        (&["--help"][..], "", &["使い方:"][..]),
        (&["--lang", "fr", "--help"][..], "ja", &["Usage:"][..]),
        (
            &["--lang", "ja", "help", "server"][..],
            "en",
            &["使い方:", "中央サーバー"][..],
        ),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .env("AZAMI_LANG", environment)
            .env("LANG", "en_US.UTF-8")
            .output()
            .expect("start azami");
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
        let help = String::from_utf8(output.stdout).expect("help should be UTF-8");
        for entry in expected {
            assert!(help.contains(entry), "{args:?} should list {entry}: {help}");
        }
    }
}

#[test]
fn executable_localizes_hook_install_help() {
    let fixture = ServerConfigFixture::new("hook-install-help");
    for (language, heading, install, hooks) in [
        (
            "en",
            "Usage:",
            "Manage local agent receipt hooks",
            "Install delivery receipt hooks for Claude Code and Codex",
        ),
        (
            "ja",
            "使い方:",
            "ローカルのエージェント受領フックを管理",
            "Claude Code と Codex に Delivery の Receipt を記録するフックをインストール",
        ),
    ] {
        for (args, expected) in [
            (&["hooks", "--help"][..], vec![install, hooks]),
            (&["hooks", "install", "--help"][..], vec![hooks]),
        ] {
            let output = fixture
                .azami()
                .args(["--lang", language])
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{args:?}: {output:?}");
            assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
            let help = String::from_utf8(output.stdout).unwrap();
            for text in expected.into_iter().chain([heading]) {
                assert!(help.contains(text), "{language} {args:?}: {help}");
            }
        }
    }
}

#[test]
fn executable_localizes_config_explain_help() {
    let fixture = ServerConfigFixture::new("config-explain-help");
    for (language, config, explain, json) in [
        (
            "ja",
            "共有設定を確認します。",
            "有効な公開設定とその出どころを表示します。",
            "コマンドの結果と診断を JSON で出力します。",
        ),
        (
            "en",
            "Inspect shared configuration.",
            "Show effective public settings and their sources.",
            "Write command results and diagnostics as JSON.",
        ),
    ] {
        for (args, expected) in [
            (&["help", "setup"][..], &[config][..]),
            (&["config", "--help"][..], &[explain][..]),
            (
                &["config", "explain", "--help"][..],
                &[explain, "--json", json][..],
            ),
        ] {
            let output = fixture
                .azami()
                .args(["--lang", language])
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(output.stderr.is_empty(), "{output:?}");
            let help = String::from_utf8(output.stdout).unwrap();
            for entry in expected {
                assert!(help.contains(entry), "{language} {args:?}: {help}");
            }
        }
    }
}

#[test]
fn executable_localizes_member_commands_without_raw_binding_options() {
    for (command, option, english, japanese) in [
        (
            "task create",
            "--acceptance",
            "Give a Member a bounded Task",
            "Member に範囲を決めた Task を割り当て",
        ),
        ("task write", "--kind", "standard input", "標準入力"),
        ("task list", "--after", "previous page", "前のページ"),
        ("team show", "--team", "Inspect Team state", "Team の状態"),
    ] {
        for (lang, expected) in [("en", english), ("ja", japanese)] {
            let output = Command::new(env!("CARGO_BIN_EXE_azami"))
                .args(["--lang", lang])
                .args(command.split_whitespace())
                .arg("--help")
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let text = String::from_utf8(output.stdout).unwrap();
            for item in [expected, option, "--team"] {
                assert!(text.contains(item), "{text}");
            }
            if command == "team show" {
                assert!(text.contains("azami team show --team team-id"), "{text}");
            }
            if command == "task list" {
                let status = if lang == "ja" {
                    "「結果提出済み」は、Result が届いていて Task がまだ閉じていない"
                } else {
                    "Result submitted means a Result has arrived and the Task is still open."
                };
                assert!(
                    text.contains(status) && text.contains("--all") && text.contains("--json"),
                    "{text}"
                );
            }
            for raw in ["--pane", "--session", "--binding-revision"] {
                assert!(!text.contains(raw), "{text}");
            }
        }
    }
}

#[test]
fn executable_localizes_nested_assignment_close_help() {
    for (lang, assign, close, summary, acceptance, retry, example_text) in [
        (
            "en",
            "Give a Member a bounded Task",
            "Accept the result",
            "Describe the work the receiving Member should do",
            "Repeat --acceptance for each condition",
            "recover an unknown result",
            [
                "--summary \"Review the patch\"",
                "--acceptance \"Review every changed file\"",
                "--acceptance \"Report findings\"",
            ],
        ),
        (
            "ja",
            "Member に範囲を決めた Task を割り当てます",
            "結果を受理",
            "受け取る Member が行う作業を説明",
            "条件ごとに --acceptance を指定",
            "結果が不明な場合",
            [
                "--summary \"パッチをレビューする\"",
                "--acceptance \"変更した全ファイルを確認する\"",
                "--acceptance \"指摘事項を報告する\"",
            ],
        ),
    ] {
        let root = Command::new(env!("CARGO_BIN_EXE_azami"))
            .args(["--lang", lang, "task", "create", "--help"])
            .output()
            .unwrap();
        assert!(root.status.success(), "{root:?}");
        let root = String::from_utf8(root.stdout).unwrap();
        for item in [
            assign,
            summary,
            acceptance,
            retry,
            "azami task create --team team-id --member member-2",
            "--command-id assign-review-1",
        ]
        .into_iter()
        .chain(example_text)
        {
            assert!(root.contains(item), "{root}");
        }

        let cancel = Command::new(env!("CARGO_BIN_EXE_azami"))
            .args(["--lang", lang, "task", "cancel", "--help"])
            .output()
            .unwrap();
        assert!(cancel.status.success(), "{cancel:?}");
        let cancel = String::from_utf8(cancel.stdout).unwrap();
        let reason_help = if lang == "ja" {
            "Task を取り消す理由を記録します"
        } else {
            "Record why the Task is canceled"
        };
        for item in ["azami task cancel", "<TASK>", "--reason", reason_help] {
            assert!(cancel.contains(item), "{cancel}");
        }

        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .args(["--lang", lang, "task", "close", "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let help = String::from_utf8(output.stdout).unwrap();
        for item in [
            close,
            "azami task close",
            "<TASK>",
            "--team",
            "--command-id <COMMAND_ID>",
            "--command-id close-review-1",
            retry,
        ] {
            assert!(help.contains(item), "{help}");
        }
        for rejected in ["--as-member", "--pane", "--session", "--binding-revision"] {
            assert!(!help.contains(rejected), "{help}");
        }
    }
}

#[test]
fn executable_localizes_delivery_input_abandonment_help() {
    for (language, expected, deadline) in [
        (
            "en",
            "Record an unknown Delivery input outcome",
            "input reservation and grace period expire",
        ),
        (
            "ja",
            "結果が不明な Delivery の入力",
            "入力の予約期限と猶予期間の満了後",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .args(["--lang", language, "team", "abandon-input", "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let help = String::from_utf8(output.stdout).unwrap();
        for item in [expected, deadline, "--team", "--delivery", "--reason"] {
            assert!(help.contains(item), "{help}");
        }
        for item in ["--pane", "--session", "--lease"] {
            assert!(!help.contains(item), "{help}");
        }
    }
}

#[test]
fn executable_localizes_team_help_from_the_command_tree() {
    let fixture = ServerConfigFixture::new("team-help");
    for language in ["en", "ja"] {
        let help = |object: &str, verb: &str| {
            let output = fixture
                .azami()
                .args(["--lang", language, object, verb, "--help"])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        let create = help("team", "create");
        assert!(create.contains("ROLE=MEMBER@LABEL"), "{create}");
        let show = help("team", "show");
        assert!(show.contains("--team") && show.contains("Team"), "{show}");
        let add = help("member", "add");
        for text in [
            "Formation",
            "identity_pending",
            "azami member add --add review@review-pane",
            "azami member add --new-role docs@docs-pane",
            "azami pane list",
        ] {
            assert!(add.contains(text), "{add}");
        }
        let delete = help("member", "delete");
        let moving = help("member", "move");
        assert!(moving.contains("ROLE=MEMBER"), "{moving}");
        for text in [&delete, &moving] {
            assert!(text.contains("Task"), "{text}");
        }
        assert!(help("team", "close").contains("--team"));
        for text in [create, add, delete, moving] {
            for raw in [
                "--node-id",
                "--pane-id",
                "--session-id",
                "--binding-revision",
                "--as-member",
            ] {
                assert!(!text.contains(raw), "{text}");
            }
        }
    }
}

#[test]
fn executable_rejects_missing_repeated_and_misplaced_language_flags() {
    let fixture = ServerConfigFixture::new("invalid-language-flag");
    for (args, expected) in [
        (&["--lang"][..], "Invalid command-line arguments."),
        (&["--lang", "--help"][..], "Invalid command-line arguments."),
        (
            &["--lang", "ja", "--lang=en", "--help"][..],
            "コマンドライン引数が無効です。",
        ),
        (
            &["server", "--lang=ja", "--help"][..],
            "Invalid command-line arguments.",
        ),
        (
            &["--help", "--lang", "ja"][..],
            "Invalid command-line arguments.",
        ),
        (
            &["--version", "--lang=ja"][..],
            "Invalid command-line arguments.",
        ),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .env("AZAMI_LANG", "en")
            .output()
            .expect("start azami");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        assert_failure(&output.stderr, "invalid_arguments", false, "azami --help");
        let stderr = String::from_utf8(output.stderr).expect("diagnostic should be UTF-8");
        assert!(stderr.contains(expected), "{args:?}: {stderr}");
    }
}

#[test]
fn json_diagnostics_remain_english_across_display_languages() {
    let fixture = ServerConfigFixture::new("json-diagnostics");
    #[cfg(any(unix, windows))]
    let (status, code, english, japanese, next) = (
        12,
        "client_authentication_failed",
        "No saved Worker enrollment is available for startup.",
        "起動に使える保存済みの Worker 登録がありません。",
        "azami worker join --help",
    );
    #[cfg(not(any(unix, windows)))]
    let (status, code, english, japanese, next) = (
        69,
        "local_protected_state_unsupported",
        "This operation requires protected local state. Use a Linux or macOS environment.",
        "この操作には保護されたローカル状態が必要です。Linux または macOS で実行してください。",
        "azami worker start --help",
    );
    let run = |language, json| {
        let mut command = fixture.azami();
        command.args(["--lang", language]);
        if json {
            command.arg("--json");
        }
        let output = command.args(["worker", "start"]).output().unwrap();
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };

    let en = run("en", true);
    assert_eq!(en, run("ja", true));
    assert!(en.starts_with('{'), "{en}");
    assert!(en.contains(english), "{en}");
    assert!(en.contains(&format!(r#""code":"{code}""#)), "{en}");
    assert!(en.contains(&format!(r#""exit_code":{status}"#)), "{en}");
    assert!(en.contains(r#""retry_safe":false"#), "{en}");
    assert!(
        en.contains(&format!(r#""next_commands":["{next}"]"#)),
        "{en}"
    );
    let terminal = run("en", false);
    assert!(terminal.contains(english), "{terminal}");
    let terminal = run("ja", false);
    assert!(terminal.contains(japanese), "{terminal}");
    #[cfg(any(unix, windows))]
    assert!(
        terminal.contains("登録を承認できる Operator に承認を依頼してください"),
        "{terminal}"
    );
}

#[test]
fn duplicate_language_flag_preserves_json_diagnostics() {
    let fixture = ServerConfigFixture::new("duplicate-language-json");
    let invalid = |args: &[&str]| {
        let output = fixture.azami().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    let first = invalid(&["--lang", "ja", "--json", "worker", "--lang=en"]);
    let last = invalid(&["--lang", "ja", "worker", "--lang=en", "--json"]);
    assert_eq!(first, last);
    assert!(first.starts_with('{'), "{first}");
    assert!(first.contains(r#""code":"invalid_arguments""#), "{first}");
    assert!(first.contains("Invalid command-line arguments."), "{first}");

    let terminated = invalid(&["--lang", "en", "worker", "--", "--json"]);
    assert!(
        terminated.starts_with("invalid_arguments: "),
        "{terminated}"
    );
}

#[test]
fn json_position_preserves_classification_and_tracks_unknown_input_position() {
    let fixture = ServerConfigFixture::new("json-position");
    let run = |args: &[&str], status| {
        let output = fixture
            .azami()
            .args(["--lang", "ja"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        let diagnostic = String::from_utf8(output.stderr).unwrap();
        assert!(diagnostic.starts_with('{'), "{args:?}: {diagnostic}");
        diagnostic
    };

    let worker_start_exit = if cfg!(any(unix, windows)) { 12 } else { 69 };
    assert_eq!(
        run(&["--json", "worker", "start"], worker_start_exit),
        run(&["worker", "start", "--json"], worker_start_exit)
    );
    let mut before: serde_json::Value =
        serde_json::from_str(&run(&["--json", "unknown"], 2)).unwrap();
    let mut after: serde_json::Value =
        serde_json::from_str(&run(&["unknown", "--json"], 2)).unwrap();
    assert_eq!(before["diagnostic"]["input_position"], 4);
    assert_eq!(after["diagnostic"]["input_position"], 3);
    assert_eq!(before["message"], "Unknown command at argument 4.");
    assert_eq!(after["message"], "Unknown command at argument 3.");
    before.as_object_mut().unwrap().remove("message");
    after.as_object_mut().unwrap().remove("message");
    before["diagnostic"]
        .as_object_mut()
        .unwrap()
        .remove("input_position");
    after["diagnostic"]
        .as_object_mut()
        .unwrap()
        .remove("input_position");
    assert_eq!(before, after);
}

#[test]
fn invalid_display_file_preserves_help_version_and_operational_failures() {
    let fixture = ServerConfigFixture::new("invalid-display-preference");
    fixture.write("xdg/azami/config.toml", "version = 1\nlang = [\n");

    for (args, expected) in [
        (&["--help"][..], "Usage:"),
        (
            &["--version"][..],
            concat!("azami ", env!("CARGO_PKG_VERSION")),
        ),
        (&["server", "--help"][..], "Usage:"),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .env("LANG", "ja_JP.UTF-8")
            .output()
            .expect("start azami");
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains(expected));
    }

    let output = fixture
        .azami()
        .args(["server", "migrate"])
        .output()
        .expect("start azami");
    assert_eq!(output.status.code(), Some(1));
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );
}

fn assert_ledger_connection_failure(url: &str, cause: &str, retry_safe: bool) {
    let fixture = ServerConfigFixture::new(cause);
    let config = "fixture's server.toml";
    fixture.write(config, "");
    let output = fixture
        .azami()
        .args(["--json", "server", "migrate"])
        .env("AZAMI_CONFIG", config)
        .env("AZAMI_DATABASE_URL", url)
        .output()
        .unwrap();
    let next = if retry_safe {
        r#"AZAMI_DATABASE_URL="${AZAMI_DATABASE_URL:?Restore the original AZAMI_DATABASE_URL}" azami server migrate --config 'fixture'\''s server.toml'"#
    } else {
        "azami server --help"
    };
    assert_ledger_diagnostic(&output, url, cause, retry_safe, next);
}

fn assert_ledger_diagnostic(
    output: &std::process::Output,
    url: &str,
    cause: &str,
    retry_safe: bool,
    next: &str,
) {
    assert_eq!(output.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostic.starts_with('{'), "{diagnostic}");
    for field in [
        r#""code":"ledger_unavailable""#.to_owned(),
        format!(r#""cause":{cause:?}"#),
        format!(r#""retry_safe":{retry_safe}"#),
        format!(r#""next_commands":[{next:?}]"#),
    ] {
        assert!(diagnostic.contains(&field), "{diagnostic}");
    }
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(!text.contains("private-value"), "{text}");
        assert!(!text.contains(url), "{text}");
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("\"code\":\"ledger_unavailable\""),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("\"cause\":\"{cause}\"")),
        "{stdout}"
    );
}

#[test]
fn sqlite_missing_ledger_file_reports_its_redacted_cause() {
    assert_ledger_connection_failure(
        "sqlite://private-value/missing.db?mode=rw",
        "file_inaccessible",
        false,
    );
}

#[test]
fn sqlite_unknown_ledger_migration_reports_typed_refusal_without_writing() {
    let fixture = ServerConfigFixture::new("unknown-ledger");
    fixture.write("private-value.db", "unrecognized content");
    let output = fixture
        .azami()
        .args(["--json", "server", "migrate"])
        .env("AZAMI_DATABASE_URL", "sqlite://private-value.db?mode=rwc")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = std::str::from_utf8(&output.stderr).unwrap();
    let diagnostic: serde_json::Value = serde_json::from_str(stderr).unwrap();
    assert_eq!(diagnostic["code"], "ledger_unrecognized");
    assert_eq!(diagnostic["retry_safe"], false);
    assert_eq!(
        diagnostic["next_commands"],
        serde_json::json!(["azami server --help"])
    );
    assert_eq!(diagnostic["recovery_action"], "select_fresh_ledger");
    assert!(!stderr.contains("private-value"), "{stderr}");
    assert_eq!(
        std::fs::read(fixture.0.join("private-value.db")).unwrap(),
        b"unrecognized content"
    );
}

#[test]
fn ledger_connection_guidance_names_deployment_sources_in_english_and_japanese() {
    let fixture = ServerConfigFixture::new("ledger-guidance");
    fixture.write(
        "deployment.toml",
        "database_url = 'sqlite://private-value/missing.db?mode=rw'\n",
    );
    for (args, expected) in [
        (&["--lang", "en"][..], "deployment file"),
        (&["--lang", "ja"][..], "配置設定ファイル"),
        (&["--lang", "ja", "--json"][..], "deployment file"),
    ] {
        let output = fixture
            .azami()
            .env_remove("AZAMI_DATABASE_URL")
            .args(args)
            .args(["server", "migrate", "--config", "deployment.toml"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(expected), "{stderr}");
        assert!(stderr.contains("AZAMI_DATABASE_URL"), "{stderr}");
        assert!(stderr.contains("azami server --help"), "{stderr}");
        assert!(!stderr.contains("private-value"), "{stderr}");
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private-value"));
    }
}

#[test]
fn server_startup_reports_unavailable_ledger_before_readiness() {
    let fixture = ServerConfigFixture::new("ledger-before-readiness");
    let health_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let url = "sqlite://private-value/missing.db?mode=rw";
    let output = fixture
        .azami()
        .args(["--json", "server", "start", "--listen", "127.0.0.1:7420"])
        .env("AZAMI_HEALTH_PORT", health_port.to_string())
        .env("AZAMI_DATABASE_URL", url)
        .output()
        .unwrap();
    assert_ne!(health_port, 7420);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let identity = stderr
        .lines()
        .find(|line| line.contains("\"event\":\"build_identity\""))
        .unwrap();
    assert!(identity.contains("\"role\":\"server\""));
    assert!(identity.contains("\"started_at_unix_ms\":"));
    assert!(identity.contains(azami_cli::build_identity::COMMIT));
    assert!(!identity.contains(url));
    assert!(!identity.contains("private-value"));
    assert_ledger_diagnostic(
        &output,
        url,
        "file_inaccessible",
        false,
        "azami server --help",
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Server listening"));
}

fn postgres_failure_fixture_url(
    database: &azami_storage::PostgresDatabase,
    replaced_options: &[&str],
) -> url::Url {
    let mut url = url::Url::parse(database.url()).unwrap();
    let options = url
        .query_pairs()
        .into_owned()
        .filter(|(key, _)| !replaced_options.contains(&key.as_str()))
        .collect::<Vec<_>>();
    url.set_query(None);
    if !options.is_empty() {
        url.query_pairs_mut().extend_pairs(options);
    }
    url
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service with SCRAM authentication"]
async fn postgres_ledger_authentication_failure_is_redacted() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let mut url = postgres_failure_fixture_url(&database, &["password"]);
    if url.password().is_some() {
        url.set_password(None).unwrap();
    }
    let bad_password = format!("private-value-{}", url.path().trim_start_matches('/'));
    url.query_pairs_mut().append_pair("password", &bad_password);
    assert_ledger_connection_failure(url.as_str(), "authentication_rejected", false);
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_ledger_tls_failure_is_redacted() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let mut url = postgres_failure_fixture_url(
        &database,
        &[
            "sslmode",
            "ssl-mode",
            "sslrootcert",
            "ssl-root-cert",
            "ssl-ca",
        ],
    );
    let scratch = tempfile::tempdir().unwrap();
    // SQLx adds an explicit CA to the default roots. A different valid CA
    // alone would therefore not fail against a publicly trusted server.
    let invalid_ca = scratch.path().join("invalid-ca.pem");
    std::fs::write(
        &invalid_ca,
        "-----BEGIN CERTIFICATE-----\nAA==\n-----END CERTIFICATE-----\n",
    )
    .unwrap();
    url.query_pairs_mut()
        .append_pair("sslmode", "verify-full")
        .append_pair("sslrootcert", invalid_ca.to_str().unwrap());
    assert_ledger_connection_failure(url.as_str(), "tls_failed", false);
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_ledger_missing_database_is_redacted() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    drop(database);
    assert_ledger_connection_failure(&url, "database_missing", false);
}

#[test]
fn postgres_ledger_connection_refusal_is_retry_safe() {
    assert_ledger_connection_failure(
        "postgres://azami:private-value@127.0.0.1:0/missing?sslmode=disable",
        "network_unreachable",
        true,
    );
}

#[test]
fn rejects_api_and_health_port_conflict_before_binding() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["server", "start", "--listen", "127.0.0.1:7420"])
        .env("PORT", &port)
        .env("AZAMI_HEALTH_PORT", &port)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("\"code\":\"port_conflict\""), "{stdout}");
    assert!(!stdout.contains("Server listening"), "{stdout}");
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );
}

#[test]
fn executable_reports_argument_and_worker_authentication_failures() {
    let fixture = ServerConfigFixture::new("process-exit-codes");
    for (args, status, code, next) in [
        (
            &["unknown-private-value"][..],
            2,
            "invalid_arguments",
            "azami --help",
        ),
        (
            &["worker", "start"][..],
            if cfg!(any(unix, windows)) { 12 } else { 69 },
            if cfg!(any(unix, windows)) {
                "client_authentication_failed"
            } else {
                "local_protected_state_unsupported"
            },
            if cfg!(any(unix, windows)) {
                "azami worker join --help"
            } else {
                "azami worker start --help"
            },
        ),
        (&["mcp"][..], 2, "invalid_arguments", "azami --help"),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .output()
            .expect("azami should start");
        assert_eq!(output.status.code(), Some(status), "{:?}", output.stderr);
        assert!(output.stdout.is_empty(), "azami {args:?} wrote to stdout");
        assert_failure(&output.stderr, code, false, next);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn failure_exit_status_survives_an_unwritable_stderr() {
    let fixture = ServerConfigFixture::new("unwritable-stderr");
    for flags in [&[][..], &["--json"][..]] {
        let sink = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .expect("open the Linux out-of-space device");
        let output = fixture
            .azami()
            .args(flags)
            .args(["worker", "start"])
            .stderr(sink)
            .output()
            .expect("start azami");
        assert_eq!(output.status.code(), Some(12), "{flags:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{flags:?}: {output:?}");
    }
}

async fn expect_starting_readiness(
    deadline: tokio::time::Instant,
    probe: impl std::future::Future<Output = std::io::Result<String>>,
) -> Result<(), String> {
    let response = tokio::time::timeout_at(deadline, probe)
        .await
        .map_err(|_| "readiness did not respond while the writer was held".to_owned())?
        .map_err(|error| format!("readiness probe failed: {error}"))?;
    if response.starts_with("HTTP/1.1 503") && response.contains("azami-readiness: starting") {
        Ok(())
    } else {
        Err(format!(
            "expected 503 starting with the writer held: {response}"
        ))
    }
}

#[tokio::test(start_paused = true)]
async fn sqlite_startup_rejects_missing_and_premature_readiness() {
    use tokio::time::{Duration, Instant};

    let deadline = || Instant::now() + Duration::from_secs(1);
    assert_eq!(
        expect_starting_readiness(deadline(), std::future::pending()).await,
        Err("readiness did not respond while the writer was held".into())
    );
    for response in ["HTTP/1.1 200 OK", "HTTP/1.1 503 Service Unavailable"] {
        assert_eq!(
            expect_starting_readiness(deadline(), async { Ok(response.into()) }).await,
            Err(format!(
                "expected 503 starting with the writer held: {response}"
            ))
        );
    }
}

#[tokio::test]
async fn fresh_sqlite_start_applies_complete_schema_after_waiting_for_the_writer() {
    use azami_storage::{Storage, test_fixtures};
    use std::{process::Stdio, time::Duration};
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::TcpStream,
        process::Command,
        time::{sleep, timeout},
    };

    let fixture = ServerConfigFixture::new("fresh-sqlite-startup-lock");
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("fresh.sqlite").display()
    );
    let blocker = Storage::connect(&url).await.unwrap();
    let listeners = support::ServerListeners::reserve();
    let health = listeners.health_address();
    fixture.write(
        "server.toml",
        &format!(
            "listen = '{}'\nhealth_port = {}\n",
            listeners.api_address(),
            health.port(),
        ),
    );
    drop(listeners);
    let probe = || async {
        let mut stream = TcpStream::connect(health).await?;
        stream
            .write_all(b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        let mut response = String::new();
        stream.read_to_string(&mut response).await?;
        Ok::<_, std::io::Error>(response)
    };
    let mut child = test_fixtures::with_fixture_writer_lock(&blocker, async {
        let mut child = Command::from(fixture.azami())
            .env("AZAMI_DATABASE_URL", &url)
            .args(["--json", "server", "--config", "server.toml", "start"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        timeout(Duration::from_secs(8), async {
            loop {
                if let Ok(response) = probe().await {
                    assert!(response.starts_with("HTTP/1.1 503"), "{response}");
                    assert!(response.contains("azami-readiness: starting"), "{response}");
                    break;
                }
                assert!(
                    child.try_wait().unwrap().is_none(),
                    "Server exited before reporting startup"
                );
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("Server did not report startup with the writer lock held");
        // Hold past the old plan's 100 ms margin, then require a fresh
        // response before releasing the writer. A stalled probe is a failure.
        let held_until = tokio::time::Instant::now() + Duration::from_millis(500);
        tokio::time::sleep_until(held_until).await;
        let probe_deadline = tokio::time::Instant::now() + Duration::from_secs(1);
        expect_starting_readiness(probe_deadline, probe())
            .await
            .unwrap();
        child
    })
    .await
    .unwrap();

    let ready = timeout(Duration::from_secs(8), async {
        loop {
            if child.try_wait().unwrap().is_some() {
                return false;
            }
            if probe()
                .await
                .is_ok_and(|response| response.starts_with("HTTP/1.1 200"))
            {
                return true;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Server did not become ready after the writer lock was released");
    if !ready {
        let output = child.wait_with_output().await.unwrap();
        panic!(
            "Server refused fresh SQLite startup: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert!(
        test_fixtures::sqlite_fixture_initialized(&blocker)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn renewal_expiry_keeps_typed_exit_when_reader_retirement_fails() {
    use std::{process::Stdio, time::Duration};
    use tokio::{process::Command, time::timeout};

    let fixture = ServerConfigFixture::new("reader-retirement-failure");
    let directory = tempfile::tempdir().unwrap();
    let database_url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("reader.sqlite").display(),
    );
    let listeners = support::ServerListeners::reserve();
    let api = listeners.api_address();
    let health = listeners.health_address().port();
    fixture.write(
        "server.toml",
        &format!("listen = '{api}'\nhealth_port = {health}\n"),
    );
    drop(listeners);

    let command = || {
        let mut command = Command::from(fixture.azami());
        command.env("AZAMI_DATABASE_URL", &database_url).args([
            "--json",
            "server",
            "--config",
            "server.toml",
        ]);
        command
    };
    let child = command()
        .arg("start")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    timeout(Duration::from_secs(8), async {
        let storage = loop {
            let check = command().arg("check-ready").output().await.unwrap();
            if check.status.success() {
                break azami_storage::Storage::connect(&database_url)
                    .await
                    .unwrap();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        azami_storage::test_fixtures::expire_reader_and_reject_retirement(&storage)
            .await
            .unwrap();
    })
    .await
    .expect("the disposable server should be ready before installing the fault");

    let output = timeout(Duration::from_secs(15), child.wait_with_output())
        .await
        .expect("reader renewal and retirement should finish within the fixture deadline")
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let records: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("structured server log"))
        .collect();
    let event_position = |event| {
        records
            .iter()
            .position(|record| record["fields"]["event"] == event)
            .unwrap_or_else(|| panic!("missing {event}: {stdout}"))
    };
    assert!(
        event_position("ledger_reader_renewal_failed")
            < event_position("server_shutdown_cleanup_failed")
    );
    let failure = &records[event_position("ledger_reader_renewal_failed")]["fields"];
    assert_eq!(failure["code"], "ledger_reader_lease_expired");
    assert_eq!(failure["reason"], "ledger_reader_lease_expired");
    assert_eq!(
        failure["next_action"],
        "Check database availability and writer contention, restart the server, then run azami server check-ready."
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    let report: serde_json::Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
    assert_eq!(report["code"], "ledger_reader_lease_expired", "{stderr}");
    assert_eq!(report["cause"], "rollback", "{stderr}");
    assert_eq!(report["exit_code"], 1, "{stderr}");
    assert_eq!(report["retry_safe"], false, "{stderr}");
}

#[test]
fn readiness_distinguishes_startup_from_an_unavailable_ledger() {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::time::Duration;

    let fixture = ServerConfigFixture::new("readiness-phase");
    let config = "fixture's server.toml";
    let starting = (
        "Azami-Readiness: starting\r\n",
        "readiness_starting",
        16,
        "azami server check-ready --config 'fixture'\\''s server.toml'",
    );
    for ((header, code, exit, next), by_flag, cause) in [
        (starting, true, None),
        (starting, false, None),
        (
            (
                "Azami-Readiness-Reason: unknown\r\n",
                "readiness_check_failed",
                4,
                starting.3,
            ),
            false,
            None,
        ),
        (
            (
                "Azami-Readiness-Reason: ledger_probe_failed\r\n",
                "readiness_check_failed",
                4,
                starting.3,
            ),
            false,
            Some("ledger_probe_failed"),
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        fixture.write(
            config,
            &format!("health_port = {}\n", listener.local_addr().unwrap().port()),
        );
        let health_port = listener.local_addr().unwrap().port();
        if cause.is_some() {
            fixture.write(config, "health_port = 1\n");
        }
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), "GET /readyz HTTP/1.1");
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 503 Service Unavailable\r\n{header}Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        });
        let mut command = fixture.azami();
        command.args(["--json", "server", "check-ready"]);
        if by_flag {
            command
                .args(["--config", config])
                .env("AZAMI_CONFIG", "missing.toml");
        } else {
            command.env("AZAMI_CONFIG", config);
        }
        if cause.is_some() {
            command.env("AZAMI_HEALTH_PORT", health_port.to_string());
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        server.join().unwrap();
        let failure = std::str::from_utf8(&output.stderr).unwrap();
        let diagnostic: serde_json::Value = serde_json::from_str(failure).unwrap();
        assert_eq!(
            diagnostic.get("cause").and_then(serde_json::Value::as_str),
            cause
        );
        for field in [
            format!(r#""code":{code:?}"#),
            format!(r#""exit_code":{exit}"#),
            r#""retry_safe":true"#.to_owned(),
            format!(r#""next_commands":[{next:?}]"#),
        ] {
            assert!(failure.contains(&field), "{field}: {failure}");
        }
    }
}

#[test]
fn readiness_probe_failure_is_retry_safe() {
    // Hold an open socket without serving HTTP, so the probe reliably times out.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["server", "check-ready"])
        .env_remove("PORT")
        .env(
            "AZAMI_HEALTH_PORT",
            listener.local_addr().unwrap().port().to_string(),
        )
        .output()
        .expect("azami should start");
    assert_eq!(output.status.code(), Some(4));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("\"code\":\"readiness_check_failed\""),
        "{stdout}"
    );
    assert_failure(
        &output.stderr,
        "readiness_check_failed",
        true,
        "azami server check-ready",
    );
}

#[test]
fn readiness_with_invalid_port_is_a_configuration_failure() {
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["server", "check-ready"])
        .env("PORT", "0")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains(r#""code":"invalid_port""#), "{stdout}");
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );
}

#[test]
fn reference_container_rejects_sqlite_on_startup_and_migration() {
    // Occupy the health port so startup exits even if it stops rejecting SQLite.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let health_port = listener.local_addr().unwrap().port().to_string();
    let azami = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
        command
            .env_remove("PORT")
            .env("AZAMI_HEALTH_PORT", &health_port)
            .env("AZAMI_DATABASE_URL", "sqlite://:memory:");
        command
    };

    for args in [
        &["server", "start", "--bind-address", "127.0.0.1"][..],
        &["server", "migrate"][..],
    ] {
        let output = azami()
            .args(args)
            .env("AZAMI_REQUIRE_POSTGRES", "1")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            stdout.contains("Configure a PostgreSQL database URL"),
            "{stdout}"
        );
    }

    let output = azami()
        .args(["server", "migrate"])
        .env_remove("AZAMI_REQUIRE_POSTGRES")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn json_success_is_reported_after_server_logs() {
    let fixture = ServerConfigFixture::new("json-migration");
    let output = fixture
        .azami()
        .args(["--lang", "ja", "--json", "server", "migrate"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("Ledger migrations are complete"),
        "{stdout}"
    );
    assert_eq!(stdout.lines().last(), Some(r#"{"result":null}"#));
}

#[cfg(target_os = "linux")]
#[test]
fn json_success_write_failure_reports_an_english_diagnostic() {
    let fixture = ServerConfigFixture::new("unwritable-stdout");
    let sink = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("open the Linux out-of-space device");
    let output = fixture
        .azami()
        .args(["--lang", "ja", "--json", "server", "migrate"])
        .stdout(sink)
        .output()
        .expect("start azami");
    assert_eq!(output.status.code(), Some(74), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr,
        concat!(
            r#"{"code":"output_failed","message":"The result could not be written. "#,
            r#"Check the output destination and inspect the command's effects before retrying.","#,
            r#""retry_safe":false,"next_commands":["azami --help"],"exit_code":74}"#,
            "\n",
        ),
    );
}

#[test]
fn migration_and_readiness_cannot_be_requested_together() {
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["--lang", "en", "server", "check-ready", "migrate"])
        .env("PORT", "0")
        .output()
        .expect("azami should start");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_failure(&output.stderr, "invalid_arguments", false, "azami --help");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("azami server check-ready --help"),
        "{stderr}"
    );
}

#[test]
fn server_migration_loads_only_explicit_deployment_files() {
    let fixture = ServerConfigFixture::new("explicit");
    for relative in [".azami/config.toml", ".azami.toml"] {
        fixture.write(relative, "private-value = [");
    }
    fixture.write("deployment.toml", "listen = '127.0.0.1:8120'\n");

    let output = fixture
        .azami()
        .args(["server", "migrate"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let output = fixture
        .azami()
        .args(["server", "migrate"])
        .env("AZAMI_CONFIG", ".azami/config.toml")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private-value"));
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );

    let output = fixture
        .azami()
        .args(["server", "migrate", "--config", "deployment.toml"])
        .env("AZAMI_CONFIG", ".azami/config.toml")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let output = fixture
        .azami()
        .args(["server", "migrate", "--config", "missing.toml"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_failure(
        &output.stderr,
        "server_failed",
        false,
        "azami server --help",
    );
}

#[test]
fn versioned_and_legacy_user_files_preserve_the_health_port() {
    let fixture = ServerConfigFixture::new("health-port");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    for file in [
        format!("version = 1\nlang = 'ja'\n[server]\nhealth_port = {port}\n"),
        format!("health_port = {port}\n"),
    ] {
        fixture.write("xdg/azami/config.toml", &file);
        let output = fixture
            .azami()
            .args(["server", "start", "--listen", "127.0.0.1:7420"])
            .env("PORT", port.to_string())
            // If port validation regresses, missing TLS files still prevent a bind.
            .env("AZAMI_TLS_CERT", fixture.0.join("missing-cert.pem"))
            .env("AZAMI_TLS_KEY", fixture.0.join("missing-key.pem"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains(r#""code":"port_conflict""#), "{stdout}");
        assert_failure(
            &output.stderr,
            "server_failed",
            false,
            "azami server --help",
        );
    }
}

#[test]
fn config_explain_reports_environment_and_repository_sources() {
    let fixture = ServerConfigFixture::new("explain");
    fixture.write(".git/HEAD", "ref: refs/heads/main\n");
    fixture.write(
        ".config/azami.toml",
        "version = 1\n[language]\nartifact = 'en'\n",
    );
    fixture.write("xdg/azami/config.toml", "version = 1\nlang = 'en'\n");
    std::fs::create_dir_all(fixture.0.join("nested")).unwrap();

    let run = |json| {
        let mut command = fixture.azami();
        command
            .current_dir(fixture.0.join("nested"))
            .args(["config", "explain"])
            .env("AZAMI_LANG", "ja_JP.UTF-8");
        if json {
            command.arg("--json");
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };

    let human = run(false);
    assert!(
        human.contains(r#"lang = "ja" (environment AZAMI_LANG)"#),
        "{human}"
    );
    assert!(human.contains("language.artifact"), "{human}");
    assert!(human.contains(".config/azami.toml"), "{human}");
    let json = run(true);
    assert!(json.starts_with(r#"{"result":{"settings":{"#), "{json}");
    assert_eq!(json.lines().count(), 1, "{json}");
    assert!(
        json.contains(
            r#""lang":{"value":"ja","source":{"kind":"environment","identifier":"AZAMI_LANG"}}"#
        ),
        "{json}"
    );
    assert!(
        json.contains(r#""kind":"repository","identifier":"language.artifact""#),
        "{json}"
    );
    let output = fixture
        .azami()
        .args(["--lang", "ja", "config", "explain", "--json"])
        .env("AZAMI_LANG", "en")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let json = String::from_utf8(output.stdout).unwrap();
    assert!(
        json.contains(r#""lang":{"value":"ja","source":{"kind":"option","identifier":"--lang"}}"#),
        "{json}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn config_explain_distinguishes_os_locale_and_english_fallback() {
    let fixture = ServerConfigFixture::new("explain-language-fallback");
    for (locale, input, value, source) in [
        ("en_US.UTF-8", None, "en", "os_locale"),
        ("ja_JP.UTF-8", None, "ja", "os_locale"),
        ("C", None, "en", "english_fallback"),
        ("ja_JP.UTF-8", Some("fr-FR"), "en", "english_fallback"),
    ] {
        let mut command = fixture.azami();
        command
            .args(["config", "explain", "--json"])
            .env("LANG", locale);
        if let Some(input) = input {
            command.env("AZAMI_LANG", input);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let json = String::from_utf8(output.stdout).unwrap();
        assert!(
            json.contains(&format!(
                r#""lang":{{"value":"{value}","source":{{"kind":"default","identifier":"{source}"}}}}"#
            )),
            "{json}"
        );
    }
}

#[test]
fn config_explain_reports_safe_failures_before_writing_stdout() {
    let fixture = ServerConfigFixture::new("explain-invalid");
    fixture.write(
        "xdg/azami/config.toml",
        "version = 1\nserver_url = 'https://private-value@example.test'\n",
    );

    let run = |args: &[&str]| {
        let output = fixture
            .azami()
            .env("HOME", &fixture.0)
            .args(["config", "explain"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.stdout.is_empty(), "{output:?}");
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(!diagnostic.contains("private-value"), "{diagnostic}");
        assert!(
            !diagnostic.contains(fixture.0.to_str().unwrap()),
            "{diagnostic}"
        );
        output
    };

    let human = run(&[]);
    assert_eq!(human.status.code(), Some(78));
    assert_failure(
        &human.stderr,
        "invalid_configuration",
        false,
        "azami config explain",
    );
    assert!(
        String::from_utf8_lossy(&human.stderr)
            .replace('\\', "/")
            .contains("~/xdg/azami/config.toml:2:")
    );

    let json = run(&["--json"]);
    assert_eq!(json.status.code(), Some(78));
    let diagnostic = String::from_utf8(json.stderr).unwrap();
    let report: serde_json::Value = serde_json::from_str(&diagnostic).unwrap();
    assert!(
        report["message"]
            .as_str()
            .unwrap()
            .replace('\\', "/")
            .contains("~/xdg/azami/config.toml:2:"),
        "{diagnostic}"
    );
    for expected in [
        r#""code":"invalid_configuration""#,
        r#""retry_safe":false"#,
        r#""next_commands":["azami config explain"]"#,
        r#""exit_code":78"#,
    ] {
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }

    let outside_home = fixture
        .azami()
        .env("HOME", fixture.0.join("xd"))
        .args(["config", "explain", "--json"])
        .output()
        .unwrap();
    assert_eq!(outside_home.status.code(), Some(78));
    let diagnostic = String::from_utf8(outside_home.stderr).unwrap();
    let outside_path = fixture.0.join("xdg/azami/config.toml");
    let report: serde_json::Value = serde_json::from_str(&diagnostic).unwrap();
    assert!(
        report["message"]
            .as_str()
            .unwrap()
            .replace('\\', "/")
            .contains(&outside_path.to_str().unwrap().replace('\\', "/")),
        "{diagnostic}"
    );

    let invalid = run(&["--json", "--unknown"]);
    assert_eq!(invalid.status.code(), Some(2));
    let diagnostic = String::from_utf8(invalid.stderr).unwrap();
    assert!(
        diagnostic.starts_with(r#"{"code":"invalid_arguments""#),
        "{diagnostic}"
    );
    assert!(diagnostic.contains(r#""exit_code":2"#), "{diagnostic}");
}

#[cfg(unix)]
#[test]
fn config_explain_shortens_home_in_repository_inspection_failures() {
    let target_tmp = env!("CARGO_TARGET_TMPDIR");
    std::fs::create_dir_all(target_tmp).unwrap();
    let directory = tempfile::tempdir_in(target_tmp).unwrap();
    let fixture = ServerConfigFixture(directory.path().canonicalize().unwrap());
    let repository = fixture.0.join("repository");
    std::fs::create_dir(&repository).unwrap();
    let marker = repository.join(".git");
    // A self-referencing symlink fails metadata lookup even for privileged users.
    std::os::unix::fs::symlink(".git", &marker).unwrap();
    let kind = std::fs::metadata(marker).unwrap_err().kind();
    let expected_message = format!("Cannot inspect ~/repository/.git ({kind}).");

    for json in [false, true] {
        let mut command = fixture.azami();
        command
            .current_dir(&repository)
            .env("HOME", &fixture.0)
            .args(["config", "explain"]);
        if json {
            command.arg("--json");
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(78), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(diagnostic.contains(&expected_message), "{diagnostic}");
        assert!(
            !diagnostic.contains(fixture.0.to_str().unwrap()),
            "{diagnostic}"
        );

        if json {
            for expected in [
                r#""code":"invalid_configuration""#,
                r#""retry_safe":false"#,
                r#""next_commands":["azami config explain"]"#,
                r#""exit_code":78"#,
            ] {
                assert!(diagnostic.contains(expected), "{diagnostic}");
            }
        } else {
            assert_failure(
                &output.stderr,
                "invalid_configuration",
                false,
                "azami config explain",
            );
        }
    }
}

#[test]
#[cfg(unix)]
fn unseated_reads_offer_only_supported_operator_forms() {
    let fixture = ServerConfigFixture::new("unseated-reads");
    for (args, next, operator_guidance) in [
        (
            &["team", "list"][..],
            "azami team list --operator",
            Some("specify --operator"),
        ),
        (
            &["pane", "list"][..],
            "azami pane list --operator",
            Some("specify --operator"),
        ),
        (
            &["team", "show"][..],
            "azami team show --help",
            Some("--operator and an explicit Team"),
        ),
        (&["member", "show"][..], "azami help team", None),
        (&["member", "show", "self"][..], "azami help team", None),
        (
            &["member", "show", "coordinator"][..],
            "azami member show --help",
            Some("a Member other than self"),
        ),
        (
            &["member", "list"][..],
            "azami member list --help",
            Some("--operator and an explicit Team"),
        ),
        (&["task", "list"][..], "azami help team", None),
    ] {
        let output = fixture.azami().arg("--json").args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(15), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(diagnostic["code"], "client_member_credential_rejected");
        assert_eq!(diagnostic["retry_safe"], false);
        assert_eq!(
            diagnostic["diagnostic"]["reason"],
            "member_pane_context_missing"
        );
        assert_eq!(diagnostic["next_commands"][0], next);
        let message = diagnostic["message"].as_str().unwrap();
        if let Some(expected) = operator_guidance {
            assert!(message.contains(expected), "{args:?}: {message}");
        } else {
            assert!(message.contains("seated agent pane"), "{args:?}: {message}");
            assert!(!message.contains("--operator"), "{args:?}: {message}");
        }
    }
    let output = fixture
        .azami()
        .args(["--lang", "ja", "team", "list"])
        .output()
        .unwrap();
    let guidance = String::from_utf8(output.stderr).unwrap();
    assert!(guidance.contains("Member の席がありません"), "{guidance}");
    assert!(
        guidance.contains("azami team list --operator"),
        "{guidance}"
    );
    for args in [
        &["team", "list"][..],
        &["pane", "list"][..],
        &["team", "show", "--team", "run:fixture"][..],
        &["member", "list", "--team", "run:fixture"][..],
        &["member", "show", "coordinator", "--team", "run:fixture"][..],
    ] {
        let output = fixture
            .azami()
            .env("AZAMI_SERVER_URL", "http://127.0.0.1:1")
            .arg("--json")
            .args(args)
            .arg("--operator")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(12), "{args:?}: {output:?}");
        let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(failure["diagnostic"]["reason"], "missing_local_credential");
    }
}

#[test]
fn client_entries_preserve_local_config_failure_diagnostics() {
    let fixture = ServerConfigFixture::new("client-config-diagnostics");
    fixture.write("home/.config/azami/config.toml", "version = 1\n");
    fixture.write("xdg/azami/config.toml", "version = 1\nprivate-value = [\n");

    let run = |args: &[&str], overrides: &[(&str, &str)]| {
        let output = fixture
            .azami()
            .env("HOME", fixture.0.join("home"))
            .env("AZAMI_SERVER_URL", "invalid-origin")
            .envs(overrides.iter().copied())
            .arg("--json")
            .args(args)
            .output()
            .unwrap();
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        (output.status.code(), stderr)
    };

    let (status, operator) = run(
        &["team", "close", "--operator", "--team", "fixture-run"],
        &[],
    );
    assert_eq!(status, Some(78), "{operator}");
    assert!(operator.contains("config.toml:2:"), "{operator}");

    #[cfg(unix)]
    {
        let (status, worker) = run(&["worker", "start"], &[]);
        assert_eq!(status, Some(78), "{worker}");
        assert!(
            worker.contains(r#""code":"invalid_configuration""#),
            "{worker}"
        );
        assert!(!worker.contains("config.toml"), "{worker}");
        assert!(!worker.contains("private-value"), "{worker}");

        let (status, missing_path) = run(
            &["worker", "start"],
            &[("XDG_CONFIG_HOME", "relative"), ("HOME", "")],
        );
        assert_eq!(status, Some(78), "{missing_path}");
        assert_eq!(missing_path, worker);

        let member = ["task", "list", "--team", "fixture-run"];
        let (status, missing_pane) = run(&member, &[]);
        assert_eq!(status, Some(15), "{missing_pane}");
        assert!(
            missing_pane.contains(r#""code":"client_member_credential_rejected""#),
            "{missing_pane}"
        );
        let diagnostic: serde_json::Value = serde_json::from_str(&missing_pane).unwrap();
        assert_eq!(
            diagnostic["diagnostic"]["reason"],
            "member_pane_context_missing"
        );
        assert_eq!(diagnostic["next_commands"][0], "azami help team");
        #[cfg(feature = "bundled-herdr")]
        {
            let (status, configured_pane) = run(&member, &[("HERDR_PANE_ID", "fixture-pane")]);
            assert_eq!(status, Some(78), "{configured_pane}");
            let mut member: serde_json::Value = serde_json::from_str(&configured_pane).unwrap();
            assert!(
                member.get("actor").is_none(),
                "no seat has been selected yet"
            );
            member.as_object_mut().unwrap().remove("actor");
            assert_eq!(
                member,
                serde_json::from_str::<serde_json::Value>(&worker).unwrap()
            );
        }
        #[cfg(not(feature = "bundled-herdr"))]
        assert_eq!(
            run(&member, &[("HERDR_PANE_ID", "fixture-pane")]),
            (Some(15), missing_pane)
        );
    }
}

#[cfg(unix)]
#[test]
fn malformed_report_page_tokens_explain_first_page_recovery() {
    let fixture = ServerConfigFixture::new("invalid-report-page-token");
    fixture.write(
        "xdg/azami/config.toml",
        "version = 1\nserver_url = 'http://127.0.0.1:1'\n",
    );
    let restart = "azami task read 'task:fixture' --team='run:fixture' --history --page-size=3";
    for (token, language) in [("not-a-token", "en"), ("-1", "ja")] {
        let flag = format!("--page-token={token}");
        let args = [
            "--lang",
            language,
            "task",
            "read",
            "task:fixture",
            "--team",
            "run:fixture",
            "--page-size",
            "3",
            &flag,
        ];
        let command = || {
            let mut command = fixture.azami();
            command
                .env("HERDR_PANE_ID", "fixture-pane")
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, "absent.sock")
                .args(args);
            command
        };
        let output = command().arg("--json").output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], "invalid_task_report_page_token");
        assert_eq!(error["retry_safe"], false);
        assert_eq!(error["next_commands"], serde_json::json!([restart]));
        assert!(!error["message"].as_str().unwrap().contains(token));
        let terminal = command().output().unwrap();
        let stderr = String::from_utf8(terminal.stderr).unwrap();
        assert!(
            stderr.contains(if language == "ja" {
                "最初のページ"
            } else {
                "first page"
            }),
            "{stderr}"
        );
        assert!(stderr.contains(restart), "{stderr}");
    }
}

#[cfg(unix)]
#[test]
fn worker_resolves_provider_socket_before_contacting_the_server() {
    let fixture = ServerConfigFixture::new("worker-provider-socket");
    fixture.write("worker.toml", "[worker]\nprovider_socket = ''\n");

    let run = |socket_override: Option<&str>| {
        let mut worker = fixture.azami();
        worker.args(["--json", "worker", "start", "--config", "worker.toml"]);
        if let Some(path) = socket_override {
            worker.env("AZAMI_WORKER_PROVIDER_SOCKET", path);
        }
        worker.output().unwrap()
    };

    let invalid = run(None);
    assert_eq!(invalid.status.code(), Some(78), "{invalid:?}");
    assert!(invalid.stdout.is_empty(), "{invalid:?}");
    let diagnostic = String::from_utf8(invalid.stderr).unwrap();
    assert!(
        diagnostic.contains(r#""code":"invalid_configuration""#),
        "{diagnostic}"
    );

    let valid = run(Some("provider.sock"));
    assert_eq!(valid.status.code(), Some(12), "{valid:?}");
    assert!(valid.stdout.is_empty(), "{valid:?}");
    let diagnostic = String::from_utf8(valid.stderr).unwrap();
    assert!(
        diagnostic.contains(r#""code":"client_authentication_failed""#),
        "{diagnostic}"
    );
}

#[cfg(unix)]
#[test]
fn worker_receipt_socket_rejects_an_overlong_runtime_before_enrollment() {
    let fixture = ServerConfigFixture::new("worker-receipt-path");
    let runtime = fixture.0.join("r".repeat(120));
    let output = fixture
        .azami()
        .args(["--json", "worker", "start"])
        .env("XDG_RUNTIME_DIR", &runtime)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(78), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
    assert!(
        diagnostic.starts_with(r#"{"code":"worker_receipt_socket_path_too_long""#),
        "{diagnostic}"
    );
    assert!(diagnostic.contains(r#""retry_safe":false"#), "{diagnostic}");
    assert!(diagnostic.contains("XDG_RUNTIME_DIR"), "{diagnostic}");
    assert!(!runtime.exists());
}

struct ServerConfigFixture(std::path::PathBuf);

impl ServerConfigFixture {
    fn new(name: &str) -> Self {
        let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("server-config-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn write(&self, relative: &str, source: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }

    fn azami(&self) -> Command {
        self.azami_at(std::path::Path::new(env!("CARGO_BIN_EXE_azami")))
    }

    fn azami_at(&self, executable: &std::path::Path) -> Command {
        let mut command = Command::new(executable);
        command
            .env_clear()
            .current_dir(&self.0)
            .env("HOME", self.0.join("home"))
            .env("XDG_CONFIG_HOME", self.0.join("xdg"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("AZAMI_DATABASE_URL", "sqlite://:memory:");
        #[cfg(windows)]
        if let Some(system_root) = std::env::var_os("SystemRoot") {
            // Winsock loads its providers relative to this system directory.
            command.env("SystemRoot", system_root);
        }
        #[cfg(windows)]
        command.env("LOCALAPPDATA", self.0.join("local"));
        command
    }
}

fn assert_failure(stderr: &[u8], code: &str, retry_safe: bool, next: &str) {
    let stderr = std::str::from_utf8(stderr).unwrap();
    assert!(!stderr.contains("private-value"), "{stderr}");
    let stderr = match stderr.split_once('\n') {
        Some((record, diagnostic)) if record.starts_with("{\"event\":\"build_identity\",") => {
            assert!(
                record.contains("\"role\":\"server\"") || record.contains("\"role\":\"worker\"")
            );
            assert!(record.contains("\"started_at_unix_ms\":"));
            assert!(record.contains(azami_cli::build_identity::COMMIT));
            diagnostic
        }
        _ => stderr,
    };
    assert!(stderr.starts_with(&format!("{code}: ")), "{stderr}");
    assert!(
        stderr.contains(&format!("retry_safe: {retry_safe}")),
        "{stderr}"
    );
    assert!(stderr.ends_with(&format!("next: {next}\n")), "{stderr}");
    assert!(!stderr.contains("private-value"), "{stderr}");
}

#[test]
fn worker_commands_reject_invalid_origins_before_connecting() {
    let fixture = ServerConfigFixture::new("worker-origin-spelling");
    fixture.write("worker.toml", "[worker]\n");
    for origin in [
        "http://127.0.0.1:1/path",
        "http://127.1:4000",
        "http://localhost:4000",
        "http://192.0.2.1",
        "https://private-value@example.com",
        "https://example.com:0",
    ] {
        for args in [
            #[cfg(unix)]
            &["worker", "--config", "worker.toml", "join", origin][..],
            &["worker", "pairing", origin][..],
            &["worker", "revoke", origin, "abcd"][..],
        ] {
            let output = fixture.azami().arg("--json").args(args).output().unwrap();
            assert_eq!(output.status.code(), Some(10), "{args:?}: {output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
            assert!(
                diagnostic.contains(r#""code":"client_endpoint_rejected""#),
                "{diagnostic}"
            );
            assert!(!diagnostic.contains("private-value"), "{diagnostic}");
        }
    }
    #[cfg(unix)]
    for origin in [
        "https://example.com",
        "http://127.0.0.1:1",
        "http://[::1]:1",
    ] {
        let output = fixture
            .azami()
            .args(["--json", "worker", "join", origin])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
    }
}

#[test]
fn empty_worker_input_is_actionable_without_connecting() {
    use std::io::Write as _;
    use std::process::Stdio;

    let fixture = ServerConfigFixture::new("empty-worker-input");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    for (action, help) in [
        #[cfg(unix)]
        ("join", "azami worker join --help"),
        ("revoke", "azami worker revoke --help"),
    ] {
        for (input, json, language) in [
            ("", false, "ja"),
            ("\r\n", true, "ja"),
            (" \t \n", false, "en"),
        ] {
            let mut command = fixture.azami();
            command
                .env("HOME", fixture.0.join("home"))
                .args(["--lang", language]);
            if json {
                command.arg("--json");
            }
            command.args(["worker", action, &origin]);
            if action == "revoke" {
                command.arg("abcd");
            }
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            let output = child.wait_with_output().unwrap();
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            let diagnostic = String::from_utf8(output.stderr).unwrap();
            if json {
                let value: serde_json::Value = serde_json::from_str(&diagnostic).unwrap();
                assert_eq!(value["code"], "worker_input_empty");
                assert_eq!(value["retry_safe"], true);
                assert_eq!(value["next_commands"], serde_json::json!([help]));
                assert!(
                    value["message"]
                        .as_str()
                        .unwrap()
                        .contains("input is empty")
                );
            } else {
                let message = if language == "en" {
                    "The input is empty."
                } else {
                    "入力が空です"
                };
                assert!(diagnostic.contains(message), "{diagnostic}");
                assert!(diagnostic.contains(help), "{diagnostic}");
            }
        }
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[cfg(unix)]
#[test]
fn noninteractive_operator_reports_an_unsafe_saved_store() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = ServerConfigFixture::new("operator-no-tty");
    let store = fixture.0.join("data/azami/credentials");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o755)).unwrap();
    let result = fixture
        .azami()
        .args(["--json", "team", "list", "--operator"])
        .env(
            "AZAMI_SERVER_URL",
            "https://noninteractive-operator-fixture.example.test",
        )
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(78), "{result:?}");
    let error: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(error["code"], "invalid_configuration");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("credential store is unsafe")
    );
    let explain = || {
        let mut command = fixture.azami();
        command
            .args(["--json", "config", "explain"])
            .env(
                "AZAMI_SERVER_URL",
                "https://noninteractive-operator-fixture.example.test",
            )
            .stdin(std::process::Stdio::null());
        command
    };
    for (token, expected) in [
        (None, serde_json::Value::Null),
        (Some("fixture-token"), serde_json::json!("environment")),
    ] {
        let mut command = explain();
        if let Some(token) = token {
            command.env("AZAMI_TOKEN", token);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["result"]["credential_source"], expected);
    }
}

#[cfg(unix)]
#[test]
fn worker_start_and_join_reject_invalid_timing_before_using_credentials() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = ServerConfigFixture::new("worker-invalid-timing");
    fixture.write(
        "worker.toml",
        "[worker]\nreconnect_initial_delay_ms = 2000\nreconnect_max_delay_ms = 100\n",
    );
    let runtime = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    for action in [&["start"][..], &["join", "http://127.0.0.1:1"][..]] {
        let output = fixture
            .azami()
            .env("XDG_RUNTIME_DIR", runtime.path())
            .args(["--json", "worker", "--config", "worker.toml"])
            .args(action)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(78), "{action:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(r#""code":"invalid_configuration""#),
            "{output:?}"
        );
        assert!(!fixture.0.join("xdg/azami/worker-origin").exists());
        assert!(!fixture.0.join("data/azami/credentials").exists());
    }
}

#[tokio::test]
async fn client_entries_send_the_resolved_origin_and_unary_budget() {
    use std::{io::Write as _, process::Stdio, time::Duration};

    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
        net::TcpListener,
        time::timeout,
    };

    for (worker, budget_ms) in [
        (false, 4_000),
        #[cfg(unix)]
        (true, 7_000),
    ] {
        let fixture = ServerConfigFixture::new(if worker {
            "worker-client-settings"
        } else {
            "operator-client-settings"
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let origin = format!("http://{address}");
        let file_origin = if worker {
            "http://127.0.0.1:1"
        } else {
            &origin
        };
        fixture.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{file_origin}'\n[client]\nunary_deadline_ms = {budget_ms}\n"
            ),
        );
        fixture.write("worker.toml", "[worker]\n");
        let mut command = fixture.azami();
        if worker {
            // The explicit origin must win even if the environment input is invalid.
            command.args(["worker", "--config", "worker.toml", "join", &origin]);
            command.env("AZAMI_SERVER_URL", "invalid-origin");
        } else {
            command.args(["team", "close", "--operator", "--team", "fixture-run"]);
            command.env(azami_config::CLIENT_TOKEN_ENV, "fixture-client");
        }
        let mut child = tokio::task::spawn_blocking(move || {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            if worker {
                writeln!(child.stdin.take().unwrap(), "fixture-pairing").unwrap();
            }
            child.wait_with_output().unwrap()
        });

        let exchange = timeout(Duration::from_secs(5), async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut stream).lines();
            let request = lines.next_line().await.unwrap().unwrap();
            assert_eq!(
                request,
                "POST /azami.v1.HandshakeService/Handshake HTTP/1.1"
            );
            let mut host_matches = false;
            let mut budget = None;
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap();
                if name.eq_ignore_ascii_case("host") {
                    host_matches = value.trim() == address.to_string();
                }
                if name.eq_ignore_ascii_case("connect-timeout-ms") {
                    budget = Some(value.trim().parse::<u64>().unwrap());
                }
            }
            assert!(host_matches);
            let budget = budget.expect("an explicit unary timeout must reach the server");
            assert!(
                (budget_ms / 2..=budget_ms).contains(&budget),
                "expected the configured {budget_ms} ms budget, received {budget} ms"
            );
            stream
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        });
        tokio::select! {
            biased;
            result = exchange => result.expect("the client should contact the configured endpoint"),
            output = &mut child => panic!("the client exited before the fixture reply: {:?}", output.unwrap()),
        }

        let output = child.await.unwrap();
        assert!(
            !output.status.success(),
            "expected the fixture's authentication rejection"
        );
    }
}

#[tokio::test]
async fn member_status_sends_the_resolved_unary_budget_on_the_rpc() {
    use std::{num::NonZeroU64, time::Duration};

    use azami_client::{Credential, ReadRunStatusRequest};
    use azami_config::{Environment, Invocation, ResolveInputs, SecretString, resolve};
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
        net::TcpListener,
        time::timeout,
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let budget_ms = 4_321;
    let invocation = Invocation {
        server_url: Some(format!("http://{}", listener.local_addr().unwrap())),
        unary_deadline_ms: NonZeroU64::new(budget_ms),
        ..Invocation::default()
    };
    let environment = Environment::default();
    let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
    let credential = Credential::Member(SecretString::from("fixture-member"));
    let client = azami_cli::member_client(&settings, Ok(Some(credential))).unwrap();

    use azami_protocol::azami::v1::{
        HandshakeResponse, PeerCompatibility, RunMemberOverview, handshake_response,
    };
    use connectrpc::codec::encode_proto;

    let handshake = encode_proto(&HandshakeResponse {
        peer: PeerCompatibility {
            version: 1,
            minimum_supported_version: 1,
            capabilities: vec![azami_protocol::RUN_MEMBER_STATUS_CAPABILITY.into()],
            ..Default::default()
        }
        .into(),
        outcome: Some(handshake_response::Outcome::NegotiatedVersion(1)),
        ..Default::default()
    })
    .unwrap();
    let status = encode_proto(&azami_client::ReadRunStatusResponse {
        member_overview: RunMemberOverview {
            scope: "run".into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    })
    .unwrap();
    let peer = async {
        for (method, response) in [
            ("HandshakeService/Handshake", handshake.as_ref()),
            ("FormationService/ReadRunStatus", status.as_ref()),
        ] {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            assert_eq!(line.trim_end(), format!("POST /azami.v1.{method} HTTP/1.1"));
            let mut headers = std::collections::BTreeMap::new();
            loop {
                line.clear();
                assert_ne!(stream.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap();
                headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
            }
            assert_eq!(headers["authorization"], "Bearer fixture-member");
            if method == "FormationService/ReadRunStatus" {
                let remaining = headers["connect-timeout-ms"].parse::<u64>().unwrap();
                assert!(
                    (budget_ms / 2..=budget_ms).contains(&remaining),
                    "expected the configured {budget_ms} ms budget, received {remaining} ms"
                );
            }
            let mut body = vec![0; headers["content-length"].parse().unwrap()];
            stream.read_exact(&mut body).await.unwrap();
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/proto\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                response.len()
            );
            stream.write_all(header.as_bytes()).await.unwrap();
            stream.write_all(response).await.unwrap();
        }
    };

    let request = ReadRunStatusRequest {
        run_id: "fixture-run".into(),
        ..Default::default()
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(client.read_run_status(request), peer)
    })
    .await
    .expect("the Member must send its status RPC to the configured endpoint");
    result.unwrap();
}

#[tokio::test]
async fn operator_status_obeys_its_unary_deadline() {
    use std::time::Duration;

    use tokio::{net::TcpListener, time::timeout};

    let fixture = ServerConfigFixture::new("operator-status-deadline");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    fixture.write(
        "xdg/azami/config.toml",
        &format!("version = 1\nserver_url = '{origin}'\n[client]\nunary_deadline_ms = 500\n"),
    );
    let mut command = fixture.azami();
    command
        .args([
            "--json",
            "team",
            "show",
            "--operator",
            "--team",
            "fixture-run",
        ])
        .env(azami_config::CLIENT_TOKEN_ENV, "fixture-operator");
    let child = tokio::task::spawn_blocking(move || command.output().unwrap());
    let (connection, _) = timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("the client should connect")
        .unwrap();
    // Keep the connection open without sending a response.
    let output = timeout(Duration::from_secs(3), child)
        .await
        .expect("the unary deadline should expire")
        .unwrap();
    drop(connection);

    assert_eq!(output.status.code(), Some(7), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
    assert!(
        diagnostic.contains(r#""code":"client_deadline_exceeded""#),
        "{diagnostic}"
    );
}

#[cfg(unix)]
#[test]
#[cfg(feature = "bundled-herdr")]
fn member_status_explains_how_to_correct_an_invalid_herdr_session() {
    let fixture = ServerConfigFixture::new("member-status-invalid-herdr-session");
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    fixture.write(
        "xdg/azami/config.toml",
        "version = 1\nserver_url = 'http://127.0.0.1:1'\n",
    );
    let output = fixture
        .azami()
        .args(["--json", "team", "show", "--team", "fixture-run"])
        .env("HERDR_PANE_ID", "fixture-pane")
        .env("HERDR_SESSION", "../main")
        .env("XDG_RUNTIME_DIR", runtime.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(78), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "invalid_configuration", "{diagnostic}");
    assert_eq!(diagnostic["retry_safe"], false, "{diagnostic}");
    assert_eq!(
        diagnostic["next_commands"][0], "azami config explain",
        "{diagnostic}"
    );
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("Correct or unset HERDR_SESSION"),
        "{diagnostic}"
    );
}

#[cfg(unix)]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn member_status_bounds_a_stalled_herdr_observation() {
    use std::time::Duration;

    use tokio::{net::UnixListener, time::timeout};

    let fixture = ServerConfigFixture::new("member-status-observation-deadline");
    fixture.write(
        "xdg/azami/config.toml",
        "version = 1\nserver_url = 'http://127.0.0.1:1'\n[client]\nunary_deadline_ms = 500\n",
    );
    let socket_directory = tempfile::tempdir_in("/tmp").unwrap();
    let socket = socket_directory.path().join("herdr.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut command = fixture.azami();
    command
        .args(["--json", "team", "show", "--team", "fixture-run"])
        .env("HERDR_PANE_ID", "fixture-pane")
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket);
    let mut child = tokio::task::spawn_blocking(move || command.output().unwrap());
    let (connection, _) = timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("the Member CLI should contact Herdr")
        .unwrap();
    let result = timeout(Duration::from_secs(3), &mut child).await;
    // Close the fixture connection even if the deadline was not enforced.
    drop(connection);
    let output = match result {
        Ok(output) => output.unwrap(),
        Err(_) => {
            child.await.unwrap();
            panic!("the Herdr observation should expire while the socket is open");
        }
    };
    assert_eq!(output.status.code(), Some(7), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
    assert!(
        diagnostic.contains(r#""code":"client_deadline_exceeded""#),
        "{diagnostic}"
    );
}

#[cfg(unix)]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_wait_initial_preparation_obeys_the_unary_deadline() {
    use std::time::Duration;

    use tokio::{net::UnixListener, time::timeout};

    let fixture = ServerConfigFixture::new("task-wait-preparation-deadline");
    fixture.write(
        "xdg/azami/config.toml",
        "version = 1\nserver_url = 'http://127.0.0.1:1'\n[client]\nunary_deadline_ms = 500\n",
    );
    let socket_directory = tempfile::tempdir_in("/tmp").unwrap();
    let socket = socket_directory.path().join("herdr.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut command = fixture.azami();
    command
        .args([
            "--json",
            "task",
            "wait",
            "--team",
            "fixture-run",
            "--timeout",
            "30",
            "task:fixture",
        ])
        .env("HERDR_PANE_ID", "fixture-pane")
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket);
    let mut child = tokio::task::spawn_blocking(move || command.output().unwrap());
    let (connection, _) = timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("the Member CLI should contact Herdr")
        .unwrap();
    let result = timeout(Duration::from_secs(3), &mut child).await;
    // Close the fixture connection even if the deadline was not enforced.
    drop(connection);
    let output = match result {
        Ok(output) => output.unwrap(),
        Err(_) => {
            child.await.unwrap();
            panic!("initial wait preparation outlasted its unary deadline");
        }
    };
    assert_eq!(output.status.code(), Some(7), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
    assert!(
        diagnostic.contains(r#""code":"client_deadline_exceeded""#),
        "{diagnostic}"
    );
}

#[cfg(unix)]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn report_retry_diagnostic_requires_the_original_stdin() {
    use std::{io::Write as _, process::Stdio, time::Duration};

    use tokio::{net::UnixListener, time::timeout};

    let fixture = ServerConfigFixture::new("report-retry-stdin");
    fixture.write(
        "xdg/azami/config.toml",
        "version = 1\nserver_url = 'http://127.0.0.1:1'\n[client]\nunary_deadline_ms = 500\n",
    );
    let socket_directory = tempfile::tempdir_in("/tmp").unwrap();
    let socket = socket_directory.path().join("herdr.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let body = "A private report body";
    let next =
        "azami task write 'assignment:fixture' --team='fixture-run' -k result -c 'fixture-report'";
    let english = "pass the original Report body on standard input";

    let mut child = fixture
        .azami()
        .args(["--lang", "ja", "--json"])
        .args([
            "task",
            "write",
            "--team",
            "fixture-run",
            "--task",
            "assignment:fixture",
            "--kind",
            "result",
            "--command-id",
            "fixture-report",
        ])
        .env("HERDR_PANE_ID", "fixture-pane")
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();

    let mut output = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap());
    let (connection, _) = timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("the Report should start Member preparation")
        .unwrap();
    // Keep the observation pending until the shared Report deadline expires.
    let result = timeout(Duration::from_secs(3), &mut output).await;
    drop(connection);
    let output = match result {
        Ok(output) => output.unwrap(),
        Err(_) => {
            output.await.unwrap();
            panic!("the Report should time out while preparation is pending");
        }
    };
    assert_eq!(output.status.code(), Some(7), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    for field in [
        r#""code":"client_deadline_exceeded""#,
        r#""retry_safe":true"#,
        &format!(r#""next_commands":["{next}"]"#),
        r#""exit_code":7"#,
    ] {
        assert!(stderr.contains(field), "{stderr}");
    }
    assert!(
        stderr.contains(r#""reason":"member_verification_timed_out""#),
        "{stderr}"
    );
    assert!(stderr.contains(english), "{stderr}");
    assert!(!stderr.contains(body), "{stderr}");
}

#[cfg(unix)]
#[path = "support/pairing_terminal.rs"]
mod pairing_terminal;

#[cfg(unix)]
#[tokio::test]
async fn formation_reader_gate_notice_respects_the_terminal_and_json() {
    use pairing_terminal::{Terminal, finish};
    use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let mut request = BufReader::new(stream);
            let mut line = String::new();
            let mut length = 0;
            while request.read_line(&mut line).await.unwrap() != 0 && line != "\r\n" {
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap();
                }
                line.clear();
            }
            request.read_exact(&mut vec![0; length]).await.unwrap();
            let payload = r#"{"code":"unavailable","message":"ledger_reader_unavailable"}"#;
            let response = format!(
                "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            request
                .get_mut()
                .write_all(response.as_bytes())
                .await
                .unwrap();
        }
    });
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config/azami");
    std::fs::create_dir_all(&config).unwrap();
    let notice = "Waiting for the Azami server to respond.";
    for (json, budget, expected_notices) in [(false, 250, 0), (false, 1_600, 1), (true, 1_600, 0)] {
        std::fs::write(
            config.join("config.toml"),
            format!("version = 1\nserver_url = 'http://{address}'\n[client]\nunary_deadline_ms = {budget}\n"),
        )
        .unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
        command
            .current_dir(root.path())
            .env_clear()
            .env("HOME", root.path())
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .env(azami_config::CLIENT_TOKEN_ENV, "formation-notice-fixture")
            .args([
                "--lang",
                "en",
                "team",
                "show",
                "--operator",
                "--team",
                "run:fixture",
            ]);
        if json {
            command.arg("--json");
            let output = tokio::task::spawn_blocking(move || command.output().unwrap())
                .await
                .unwrap();
            assert_eq!(output.status.code(), Some(7), "{output:?}");
            assert!(output.stdout.is_empty());
            let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(diagnostic["code"], "client_ledger_reader_deadline_exceeded");
            assert!(!String::from_utf8_lossy(&output.stderr).contains(notice));
        } else {
            let (status, text) = tokio::task::spawn_blocking(move || {
                let mut terminal = Terminal::new();
                let child = command
                    .stdin(terminal.slave.try_clone().unwrap())
                    .stdout(terminal.slave.try_clone().unwrap())
                    .stderr(terminal.slave.try_clone().unwrap())
                    .spawn()
                    .unwrap();
                (finish(child).status, terminal.output())
            })
            .await
            .unwrap();
            assert_eq!(status.code(), Some(7), "{text}");
            assert_eq!(text.matches(notice).count(), expected_notices, "{text}");
            assert!(
                text.contains("could not confirm Ledger read access"),
                "{text}"
            );
        }
    }
    server.abort();
}

mod worker_connection {
    // Status is still read-only, but elapsed observation age advances between reads.
    // Compare every ledger field and all other overview evidence unchanged.
    fn status_without_receipt_age(bytes: impl AsRef<[u8]>) -> serde_json::Value {
        let mut status: serde_json::Value = serde_json::from_slice(bytes.as_ref()).unwrap();
        for member in status["result"]["member_overview"]["members"]
            .as_array_mut()
            .unwrap()
        {
            let age = &mut member["observation"]["age_ms"];
            if !age.is_null() {
                assert!(age.as_u64().is_some());
                *age = serde_json::json!(0);
            }
        }
        status
    }

    #[cfg(unix)]
    mod owned_observations;
    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    mod picker;
    #[cfg(unix)]
    mod private_ca;
    #[cfg(unix)]
    mod running;

    use std::{net::TcpListener, path::PathBuf, time::Duration};

    use azami_client::{Client, ClientError, Credential, WorkerHandshake, WorkerResources};
    use secrecy::SecretString;
    use tokio::{task::JoinHandle, time::timeout};

    use super::support::ServerListeners;

    // Synthetic credentials and their SHA-256 digests for this server fixture.
    const OPERATOR: &str = "local-operator";
    const LEGACY_WORKER: &str = "legacy-worker";
    const OPERATOR_DIGEST: &str =
        "e89ea0f9ebb9513d9e60a9155fcd81ba6704ff8a473b65257f36a28b6785f472";
    const LEGACY_WORKER_DIGEST: &str =
        "b600507d535ff776997e063a1dc17b00d723dd8e963bf466d96f5e96dc22972f";

    struct ServerFixture {
        sqlite_fixture: Option<PathBuf>,
        directory: super::ServerConfigFixture,
        config: PathBuf,
        database_url: String,
        origin: String,
        listeners: ServerListeners,
        database_directory: PathBuf,
    }

    impl Drop for ServerFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.database_directory);
        }
    }

    impl ServerFixture {
        fn new(name: &str) -> Self {
            Self::with_database_url(name, None)
        }

        fn with_database_url(name: &str, database_url: Option<&str>) -> Self {
            let root = super::ServerConfigFixture::new(name);
            let listeners = ServerListeners::reserve();
            let listen = listeners.api_address().to_string();
            let health_port = listeners.health_address().port();
            // Keep the SQLite database file-backed for the restart checks.
            // CI supplies a memory-backed directory so fixture commits do not
            // compete with build artifacts for the runner's disk.
            let database_parent = if database_url.is_none() {
                std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR").map(PathBuf::from)
            } else {
                None
            };
            let database_directory =
                database_parent
                    .unwrap_or_else(std::env::temp_dir)
                    .join(format!(
                        "azami-{name}-{}-{}",
                        std::process::id(),
                        listeners.api_address().port(),
                    ));
            std::fs::create_dir(&database_directory).unwrap();
            let sqlite = database_directory.join("test.db");
            let sqlite_fixture = database_url.is_none().then(|| sqlite.clone());
            let database_url = database_url
                .map(str::to_owned)
                .unwrap_or_else(|| format!("sqlite://{}?mode=rwc", sqlite.display()));
            let config = database_directory.join("server.toml");
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.mode(0o600);
            }
            use std::io::Write as _;
            write!(
                options.open(&config).unwrap(),
                "listen = '{listen}'\nhealth_port = {health_port}\ndatabase_url = {database_url:?}\nclient_token_sha256 = '{OPERATOR_DIGEST}'\nworker_token_sha256 = '{LEGACY_WORKER_DIGEST}'\nworker_lease_timeout_ms = 20000\n",
            )
            .unwrap();
            Self {
                directory: root,
                config,
                database_url,
                origin: format!("http://{listen}"),
                listeners,
                database_directory,
                sqlite_fixture,
            }
        }

        async fn enroll_worker(&self) -> super::enrolled_worker::EnrolledWorker {
            super::enrolled_worker::register(&self.database_url, &self.origin, "fixture-bootstrap")
                .await
        }

        #[cfg(unix)]
        fn worker_client(&self) -> Client {
            let origin =
                azami_config::load_worker_origin(&self.directory.0.join("xdg/azami/worker-origin"))
                    .unwrap();
            assert_eq!(origin, self.origin);
            let store = azami_config::CredentialStore::new(
                Some(self.directory.0.join("data/azami/credentials")),
                azami_config::OsKeyring,
            );
            let target =
                azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
                    .unwrap();
            let credential = store.resolve(&target, None, None, false).unwrap().unwrap();
            Client::new(&origin, 1_000, Credential::Worker(credential.secret)).unwrap()
        }

        async fn start(&self) -> JoinHandle<std::io::Result<()>> {
            if let Some(path) = self.sqlite_fixture.as_deref()
                && !path.try_exists().unwrap()
            {
                azami_storage::test_fixtures::create_concurrent_sqlite_fixture(path)
                    .await
                    .unwrap();
                super::support::migrate_fixture_ledger(&self.database_url).await;
            }
            self.listeners.start(&self.config).await
        }
    }

    #[tokio::test]
    async fn operator_cli_and_pairing_rpc_reopen_a_ledger_at_a_native_path() {
        use std::process::Stdio;

        use tokio::io::{AsyncBufReadExt as _, BufReader};

        let cli = super::ServerConfigFixture::new("native-ledger-path");
        let directory = tempfile::Builder::new()
            .prefix("Ledger path 日本語 ")
            .tempdir()
            .unwrap();
        let config = directory.path().join("server.toml");
        let database = directory.path().join("ledger.db");
        assert!(config.is_absolute(), "{config:?}");
        let database_url = format!("sqlite://{}?mode=rwc", database.display());

        std::fs::write(
            &config,
            format!("database_url = {database_url:?}\nclient_token_sha256 = '{OPERATOR_DIGEST}'\n"),
        )
        .unwrap();

        let server_command = |action: &str| {
            let mut process = tokio::process::Command::from(cli.azami());
            process
                .env_remove("AZAMI_DATABASE_URL")
                .args(["--json", "server", "--config"])
                .arg(&config)
                .arg(action)
                .kill_on_drop(true);
            process
        };
        let migrated = server_command("migrate").output().await.unwrap();
        assert!(migrated.status.success(), "{migrated:?}");
        assert!(database.is_file(), "{database:?}");

        let start = |listen: String, health_port: String| async move {
            let mut child = server_command("start")
                .env("AZAMI_LISTEN", &listen)
                .env("AZAMI_HEALTH_PORT", health_port)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut stdout = BufReader::new(child.stdout.take().unwrap()).lines();
            let mut logs = Vec::new();
            let mut address_in_use = false;
            let listening = timeout(Duration::from_secs(15), async {
                while let Some(line) = stdout.next_line().await.unwrap() {
                    let log: serde_json::Value = serde_json::from_str(&line).unwrap();
                    if log["fields"]["message"] == "Server listening" {
                        assert_eq!(log["fields"]["listen"], listen);
                        return true;
                    }
                    address_in_use |= log["fields"]["code"] == "listener_address_in_use";
                    logs.push(line);
                }
                false
            })
            .await
            .unwrap_or_else(|_| panic!("Server child did not become ready: {logs:?}"));
            if listening {
                return Some((child, stdout));
            }
            let status = child.wait().await.unwrap();
            assert!(
                address_in_use && !status.success(),
                "Server child exited before readiness with {status}: {logs:?}"
            );
            eprintln!("Server address in use: {logs:?}");
            None
        };

        // The CLI requires nonzero ports and a pairing is bound to its origin.
        // A bind collision on either start gets a fresh address and pairing.
        let mut restarted = None;
        for _ in 0..3 {
            let listeners = ServerListeners::reserve();
            let listen = listeners.api_address().to_string();
            let health_port = listeners.health_address().port().to_string();
            let origin = format!("http://{listen}");
            drop(listeners);
            let Some((mut server, _stdout)) = start(listen.clone(), health_port.clone()).await
            else {
                continue;
            };
            let operator =
                Client::new(&origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
            let pairing = operator.grant_worker_pairing().await.unwrap();
            server.kill().await.unwrap();
            if let Some((server, stdout)) = start(listen, health_port).await {
                restarted = Some((server, stdout, origin, pairing));
                break;
            }
        }
        let (mut server, _stdout, origin, pairing) =
            restarted.expect("Server ports were taken in all three startup attempts");

        // The original pairing can only be redeemed if the reopened Ledger
        // still contains the record written before restarting the Server.
        let enrolled = Client::enroll_worker(&origin, 4_000, pairing.pairing_input)
            .await
            .unwrap();
        assert_eq!(enrolled.node_id, pairing.node_id);
        let list = |token: &str| {
            let mut process = tokio::process::Command::from(cli.azami());
            process
                .env("AZAMI_SERVER_URL", &origin)
                .env("AZAMI_TOKEN", token)
                .args(["--json", "team", "list", "--operator"])
                .kill_on_drop(true);
            process
        };
        let allowed = list(OPERATOR).output().await.unwrap();
        assert!(allowed.status.success(), "{allowed:?}");
        assert!(
            serde_json::from_slice::<serde_json::Value>(&allowed.stdout).unwrap()["result"]
                .is_object()
        );
        let refused = list("unknown-fixture-token").output().await.unwrap();
        assert_eq!(refused.status.code(), Some(12), "{refused:?}");
        assert!(refused.stdout.is_empty());
        let diagnostic: serde_json::Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(diagnostic["code"], "client_authentication_failed");
        server.kill().await.unwrap();
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn operator_save_and_forget_use_the_disposable_headless_store() {
        use super::pairing_terminal::Terminal;
        use tokio::io::AsyncWriteExt as _;

        let fixture = ServerFixture::new("operator-save");
        let server = fixture.start().await;
        let invoke = |args: &[&str]| {
            let mut command = tokio::process::Command::from(fixture.directory.azami());
            command
                .args(["--lang", "en", "--json"])
                .args(args)
                .env("AZAMI_SERVER_URL", &fixture.origin)
                .env(
                    "XDG_RUNTIME_DIR",
                    fixture.directory.0.join("no-session-bus"),
                )
                .kill_on_drop(true);
            command
        };
        let save = |input: &'static str| {
            let mut command = invoke(&["operator", "save"]);
            async move {
                let mut child = command
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .unwrap();
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(input.as_bytes())
                    .await
                    .unwrap();
                child.wait_with_output().await.unwrap()
            }
        };
        let diagnostic = |output: &std::process::Output| {
            serde_json::from_slice::<serde_json::Value>(&output.stderr)
                .unwrap_or_else(|error| panic!("{error}: {output:?}"))
        };

        let operator = ["team", "list", "--operator"];
        let output = invoke(&operator).output().await.unwrap();
        assert_eq!(
            diagnostic(&output)["diagnostic"]["reason"],
            "missing_local_credential"
        );

        let output = save(OPERATOR).await;
        assert!(output.status.success(), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stdout).contains(OPERATOR));
        assert!(output.stderr.is_empty(), "{output:?}");
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["result"]["operation"], "saved");
        assert_eq!(result["result"]["origin"], format!("{}/", fixture.origin));
        assert_eq!(result["result"]["source"], "protected_file");
        assert_eq!(result["result"]["keyring_may_override"], true);

        let output = save("invalid fixture credential").await;
        assert_eq!(diagnostic(&output)["code"], "operator_token_invalid");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("invalid fixture credential"));

        let reference = "op://fixture/item/token";
        let output = save(reference).await;
        let error = diagnostic(&output);
        assert_eq!(error["code"], "client_authentication_failed");
        assert_eq!(error["next_commands"][0], "azami operator save --help");
        assert!(error["message"].as_str().unwrap().contains("1Password"));
        assert!(!String::from_utf8_lossy(&output.stderr).contains(reference));

        let output = invoke(&operator).output().await.unwrap();
        assert!(output.status.success(), "{output:?}");
        let terminal = Terminal::new();
        let output = invoke(&operator)
            .stdin(terminal.slave.try_clone().unwrap())
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let output = invoke(&operator)
            .env("AZAMI_TOKEN", OPERATOR)
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let output = invoke(&operator)
            .stdin(terminal.slave.try_clone().unwrap())
            .env("AZAMI_TOKEN", "synthetic-invalid-override")
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(12), "{output:?}");

        let output = invoke(&["operator", "forget"]).output().await.unwrap();
        assert_eq!(
            diagnostic(&output)["code"],
            "operator_keyring_removal_unconfirmed"
        );
        let error = diagnostic(&output);
        assert_eq!(error["credential_removal"]["keyring"], "unconfirmed");
        assert_eq!(error["credential_removal"]["protected_file"], "cleared");
        let output = invoke(&operator)
            .stdin(terminal.slave.try_clone().unwrap())
            .output()
            .await
            .unwrap();
        assert_eq!(
            diagnostic(&output)["diagnostic"]["reason"],
            "missing_local_credential"
        );
        server.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fresh_origin_uses_the_new_operator_token_and_distinguishes_worker_rejection() {
        use azami_config::{
            CredentialScope, CredentialStore, CredentialTarget, ExposeSecret as _, OsKeyring,
        };
        use std::os::unix::fs::PermissionsExt as _;

        let fixture = ServerFixture::new("credential-cutover");
        let server = fixture.start().await;
        let runtime = tempfile::tempdir_in("/tmp").unwrap();
        std::fs::set_permissions(runtime.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let invoke = |args: &[&str], token: Option<&str>| {
            let mut command = fixture.directory.azami();
            command
                .args(["--lang", "en", "--json"])
                .args(args)
                .env("AZAMI_SERVER_URL", &fixture.origin)
                .env("XDG_RUNTIME_DIR", runtime.path());
            if let Some(token) = token {
                command.env("AZAMI_TOKEN", token);
            }
            async move {
                timeout(
                    Duration::from_secs(10),
                    tokio::process::Command::from(command)
                        .kill_on_drop(true)
                        .output(),
                )
                .await
                .unwrap()
                .unwrap()
            }
        };
        let old_token = "synthetic-operator-from-old-server";
        let output = invoke(&["team", "list", "--operator"], Some(old_token)).await;
        assert_eq!(output.status.code(), Some(12), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains(old_token));
        let output = invoke(&["config", "explain"], Some(OPERATOR)).await;
        assert!(output.status.success(), "{output:?}");
        let explanation: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            explanation["result"]["settings"]["server_url"]["value"],
            format!("{}/", fixture.origin)
        );
        assert_eq!(explanation["result"]["credential_source"], "environment");
        assert!(!String::from_utf8_lossy(&output.stdout).contains(OPERATOR));
        let output = invoke(&["team", "list", "--operator"], Some(OPERATOR)).await;
        assert!(output.status.success(), "{output:?}");

        let store = CredentialStore::new(
            Some(fixture.directory.0.join("data/azami/credentials")),
            OsKeyring,
        );
        let old =
            CredentialTarget::new("https://old.example.test", CredentialScope::Worker).unwrap();
        let selected = CredentialTarget::new(&fixture.origin, CredentialScope::Worker).unwrap();
        let stale = "synthetic-worker-from-old-server";
        store.save_enrollment(&old, Ok(stale.into())).unwrap();
        let output = invoke(&["worker", "start"], None).await;
        assert_eq!(output.status.code(), Some(12), "{output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(report["code"], "client_authentication_failed");
        assert!(
            report["message"]
                .as_str()
                .unwrap()
                .contains("No saved Worker enrollment")
        );
        assert_eq!(report["next_commands"][0], "azami worker join --help");
        assert!(report["diagnostic"].is_null());

        // A stale credential present at the selected origin is a different failure.
        store.save_enrollment(&selected, Ok(stale.into())).unwrap();
        let output = invoke(&["worker", "start"], None).await;
        assert_eq!(output.status.code(), Some(12), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!stderr.contains(stale));
        let report: serde_json::Value =
            serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
        assert_eq!(report["code"], "client_authentication_failed");
        assert_eq!(report["diagnostic"]["reason"], "remote_credential_rejected");
        assert!(
            report["message"]
                .as_str()
                .unwrap()
                .contains("server rejected this Worker's saved credential")
        );
        assert_eq!(report["next_commands"][0], "azami worker join --help");
        for target in [old, selected] {
            assert!(
                store
                    .resolve(&target, None, None, false)
                    .unwrap()
                    .unwrap()
                    .secret
                    .expose_secret()
                    == stale
            );
        }
        server.abort();
    }

    // Forward one loopback HTTP request per connection. For the armed route,
    // wait for the real server's status line and drop the response to the CLI.
    #[cfg(unix)]
    mod response_loss {
        use std::{
            io,
            net::SocketAddr,
            sync::{Arc, Mutex},
        };
        use tokio::{
            io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
            net::{TcpListener, TcpStream},
            sync::oneshot,
            task::JoinHandle,
        };

        enum Intervention {
            Drop(oneshot::Sender<String>),
            Hold {
                arrived: oneshot::Sender<()>,
                forward: oneshot::Receiver<()>,
                responded: oneshot::Sender<String>,
                return_response: oneshot::Receiver<()>,
            },
        }

        pub(super) struct HeldRequest {
            pub(super) arrived: oneshot::Receiver<()>,
            pub(super) forward: oneshot::Sender<()>,
            pub(super) responded: oneshot::Receiver<String>,
            pub(super) return_response: oneshot::Sender<()>,
        }

        type Pending = Option<(String, Intervention)>;

        pub(super) struct Proxy {
            pub(super) origin: String,
            pending: Arc<Mutex<Pending>>,
            listener: JoinHandle<()>,
        }

        impl Proxy {
            pub(super) async fn start(backend: SocketAddr) -> Self {
                Self::serve(backend, false).await
            }

            pub(super) async fn preserving_backend_origin(backend: SocketAddr) -> Self {
                Self::serve(backend, true).await
            }

            async fn serve(backend: SocketAddr, backend_origin: bool) -> Self {
                let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let origin = format!("http://{}", socket.local_addr().unwrap());
                let pending = Arc::new(Mutex::new(None));
                let next = Arc::clone(&pending);
                let listener = tokio::spawn(async move {
                    while let Ok((front, _)) = socket.accept().await {
                        let next = Arc::clone(&next);
                        tokio::spawn(async move {
                            forward(front, backend, backend_origin, &next).await
                        });
                    }
                });
                Self {
                    origin,
                    pending,
                    listener,
                }
            }

            pub(super) fn drop_next(&self, route: String) -> oneshot::Receiver<String> {
                let (send, receive) = oneshot::channel();
                self.arm(route, Intervention::Drop(send));
                receive
            }

            pub(super) fn hold_next(&self, route: String) -> HeldRequest {
                let (arrived, arrived_signal) = oneshot::channel();
                let (forward_signal, forward) = oneshot::channel();
                let (responded, responded_signal) = oneshot::channel();
                let (return_signal, return_response) = oneshot::channel();
                self.arm(
                    route,
                    Intervention::Hold {
                        arrived,
                        forward,
                        responded,
                        return_response,
                    },
                );
                HeldRequest {
                    arrived: arrived_signal,
                    forward: forward_signal,
                    responded: responded_signal,
                    return_response: return_signal,
                }
            }

            fn arm(&self, route: String, intervention: Intervention) {
                assert!(
                    self.pending
                        .lock()
                        .unwrap()
                        .replace((route, intervention))
                        .is_none()
                );
            }
        }

        impl Drop for Proxy {
            fn drop(&mut self) {
                self.listener.abort();
            }
        }

        async fn forward(
            front: TcpStream,
            backend: SocketAddr,
            backend_origin: bool,
            pending: &Mutex<Pending>,
        ) -> io::Result<()> {
            let mut front = BufReader::new(front);
            let mut request = Vec::new();
            if front.read_until(b'\n', &mut request).await? == 0 {
                return Ok(());
            }
            let intervention = {
                let mut pending = pending.lock().unwrap();
                if pending
                    .as_ref()
                    .is_some_and(|(route, _)| request.starts_with(route.as_bytes()))
                {
                    pending.take().map(|(_, send)| send)
                } else {
                    None
                }
            };
            let mut content_length = 0;
            loop {
                let mut line = String::new();
                if front.read_line(&mut line).await? == 0 || line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        content_length = value.trim().parse().unwrap();
                    }
                    if name.eq_ignore_ascii_case("connection") {
                        continue;
                    }
                    if backend_origin && name.eq_ignore_ascii_case("host") {
                        request.extend_from_slice(format!("Host: {backend}\r\n").as_bytes());
                        continue;
                    }
                }
                request.extend_from_slice(line.as_bytes());
            }
            request.extend_from_slice(b"Connection: close\r\n\r\n");
            let response = match intervention {
                Some(Intervention::Drop(responded)) => Some((responded, None)),
                Some(Intervention::Hold {
                    arrived,
                    forward,
                    responded,
                    return_response,
                }) => {
                    let _ = arrived.send(());
                    forward.await.map_err(io::Error::other)?;
                    Some((responded, Some(return_response)))
                }
                None => None,
            };
            let mut server = BufReader::new(TcpStream::connect(backend).await?);
            server.get_mut().write_all(&request).await?;
            tokio::io::copy(&mut (&mut front).take(content_length), server.get_mut()).await?;
            if let Some((responded, return_response)) = response {
                let mut status = String::new();
                server.read_line(&mut status).await?;
                let _ = responded.send(status.clone());
                let Some(return_response) = return_response else {
                    return front.get_mut().shutdown().await;
                };
                return_response.await.map_err(io::Error::other)?;
                front.get_mut().write_all(status.as_bytes()).await?;
            }
            tokio::io::copy(&mut server, front.get_mut()).await?;
            front.get_mut().shutdown().await
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn lost_worker_management_responses_offer_operation_specific_recovery() {
        use super::pairing_terminal::{Terminal, finish};
        use secrecy::ExposeSecret as _;
        use std::process::Stdio;
        use tokio::io::AsyncWriteExt as _;

        let fixture = ServerFixture::new("worker-management-response-loss");
        let server = fixture.start().await;
        let proxy = response_loss::Proxy::start(fixture.listeners.api_address()).await;
        let origin = &proxy.origin;
        let drop_pairing = proxy.drop_next("POST /worker/pairing ".into());
        let mut pairing = fixture.directory.azami();
        pairing.args(["--lang", "en", "worker", "pairing", origin]);
        let output = tokio::task::spawn_blocking(move || {
            let mut terminal = Terminal::new();
            let mut child = pairing
                .stdin(terminal.slave.try_clone().unwrap())
                .stdout(terminal.slave.try_clone().unwrap())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            terminal.wait_hidden(&mut child);
            terminal.send(format!("{OPERATOR}\n").as_bytes());
            let output = finish(child);
            terminal.assert_restored();
            assert!(terminal.output().is_empty());
            output
        })
        .await
        .unwrap();
        assert_eq!(output.status.code(), Some(9), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("Any unseen pairing input expires on the server."));
        assert!(stderr.contains("azami worker pairing --help"));
        assert!(!stderr.contains(OPERATOR));
        assert!(drop_pairing.await.unwrap().starts_with("HTTP/1.1 201"));

        let operator = Client::new(origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
        let pairing = operator.grant_worker_pairing().await.unwrap();
        let invoke = |args: &[&str], input: &str| {
            let mut command = fixture.directory.azami();
            command.args(["--lang", "en", "--json"]).args(args);
            let input = format!("{input}\n");
            async move {
                let mut child = tokio::process::Command::from(command)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true)
                    .spawn()
                    .unwrap();
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(input.as_bytes())
                    .await
                    .unwrap();
                timeout(Duration::from_secs(10), child.wait_with_output())
                    .await
                    .unwrap()
                    .unwrap()
            }
        };
        let drop_enroll = proxy.drop_next("POST /azami.v1.EnrollmentService/Enroll ".into());
        let join_args = ["worker", "join", origin];
        let pairing_input = pairing.pairing_input.expose_secret();
        let output = invoke(&join_args, pairing_input).await;
        assert_eq!(output.status.code(), Some(9), "{output:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!stderr.contains(pairing_input));
        let report: serde_json::Value = serde_json::from_str(&stderr).unwrap();
        assert_eq!(report["code"], "client_outcome_unknown");
        assert_eq!(report["retry_safe"], false);
        assert_eq!(
            report["next_commands"],
            serde_json::json!(["azami worker revoke --help", "azami worker recover --help"])
        );
        assert!(
            report["message"]
                .as_str()
                .unwrap()
                .contains("Do not reuse the pairing input")
        );
        assert!(drop_enroll.await.unwrap().starts_with("HTTP/1.1 200"));
        assert!(!fixture.directory.0.join("data/azami/credentials").exists());
        assert!(!fixture.directory.0.join("xdg/azami/worker-origin").exists());
        assert_eq!(
            Client::enroll_worker(origin, 4_000, pairing.pairing_input.clone())
                .await
                .err(),
            Some(ClientError::WorkerPairingInvalid)
        );

        let drop_revoke =
            proxy.drop_next(format!("DELETE /worker/registrations/{} ", pairing.node_id));
        let revoke_args = ["worker", "revoke", origin, &pairing.node_id];
        let output = invoke(&revoke_args, OPERATOR).await;
        assert_eq!(output.status.code(), Some(9), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!stderr.contains(OPERATOR));
        let report: serde_json::Value = serde_json::from_str(&stderr).unwrap();
        assert_eq!(report["code"], "client_outcome_unknown");
        assert_eq!(report["retry_safe"], false);
        assert_eq!(report["next_commands"][0], "azami worker revoke --help");
        assert!(
            report["message"]
                .as_str()
                .unwrap()
                .contains("Revoking the same Node twice is safe")
        );
        assert!(drop_revoke.await.unwrap().starts_with("HTTP/1.1 204"));
        let output = invoke(&revoke_args, OPERATOR).await;
        assert!(output.status.success(), "{output:?}");

        let fresh = operator.grant_worker_pairing().await.unwrap();
        let output = invoke(&join_args, fresh.pairing_input.expose_secret()).await;
        assert!(output.status.success(), "{output:?}");
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["result"]["node_id"], fresh.node_id);
        assert!(fixture.directory.0.join("xdg/azami/worker-origin").exists());
        server.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn pairing_rejection_explains_stdin_token_without_echoing_it() {
        use super::pairing_terminal::{Terminal, finish};
        use std::{io::Write as _, process::Stdio};

        let fixture = ServerFixture::new("pairing-rejection-guidance");
        let server = fixture.start().await;
        let origin = fixture.origin.clone();
        tokio::task::spawn_blocking(move || {
            for (language, token, source, reference) in [
                (
                    "en",
                    "synthetic-operator-denied",
                    "The server rejected the Operator token supplied on standard input",
                    false,
                ),
                (
                    "en",
                    "op://placeholder/never-echo",
                    "The Operator token supplied on standard input was not sent",
                    true,
                ),
                (
                    "ja",
                    "op://placeholder/never-echo",
                    "標準入力で渡された Operator トークンはサーバーに送信されませんでした",
                    true,
                ),
                (
                    "ja",
                    "synthetic-operator-denied",
                    "サーバーが標準入力で渡された Operator トークンを拒否しました",
                    false,
                ),
            ] {
                let mut terminal = Terminal::new();
                let mut child = fixture
                    .directory
                    .azami()
                    .args(["--lang", language, "worker", "pairing", &origin])
                    .stdin(Stdio::piped())
                    .stdout(terminal.slave.try_clone().unwrap())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                writeln!(child.stdin.take().unwrap(), "{token}").unwrap();
                let output = finish(child);
                assert_eq!(output.status.code(), Some(12), "{output:?}");
                assert!(terminal.output().is_empty());
                let guidance = String::from_utf8(output.stderr).unwrap();
                assert!(guidance.contains(source), "{guidance}");
                assert_eq!(guidance.contains("1Password"), reference, "{guidance}");
                assert!(!guidance.contains(token), "{guidance}");
                assert!(!guidance.contains("never-echo"), "{guidance}");
                assert!(
                    guidance.contains("azami worker pairing --help"),
                    "{guidance}"
                );
                assert!(!guidance.contains("azami worker join"), "{guidance}");
            }
        })
        .await
        .unwrap();
        server.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn pairing_hides_tty_stdin_and_restores_it_on_rejection_and_interrupt() {
        use super::pairing_terminal::{Terminal, finish};
        use rustix::process::{Pid, Signal, kill_process};
        use std::process::Stdio;

        let fixture = ServerFixture::new("pairing-hidden-operator-input");
        let server = fixture.start().await;
        tokio::task::spawn_blocking(move || {
            for interrupt in [false, true] {
                let mut terminal = Terminal::new();
                let mut child = fixture
                    .directory
                    .azami()
                    .args(["--lang", "en", "worker", "pairing", &fixture.origin])
                    .stdin(terminal.slave.try_clone().unwrap())
                    .stdout(terminal.slave.try_clone().unwrap())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                terminal.wait_hidden(&mut child);
                terminal.send(b"synthetic-operator-denied");
                if interrupt {
                    let pid = Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
                    kill_process(pid, Signal::INT).unwrap();
                } else {
                    terminal.send(b"\n");
                }
                let output = finish(child);
                terminal.assert_restored();
                assert!(terminal.output().is_empty());
                assert_eq!(
                    output.status.code(),
                    Some(if interrupt { 130 } else { 12 }),
                    "{output:?}"
                );
                let guidance = String::from_utf8(output.stderr).unwrap();
                assert!(guidance.contains("input is hidden"), "{guidance}");
                assert!(
                    !guidance.contains("synthetic-operator-denied"),
                    "{guidance}"
                );
                let expected = if interrupt {
                    "No request was sent"
                } else {
                    "The server rejected the Operator token"
                };
                assert!(guidance.contains(expected), "{guidance}");
                assert!(
                    guidance.contains("azami worker pairing --help"),
                    "{guidance}"
                );
            }
        })
        .await
        .unwrap();
        server.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn pairing_terminal_output_and_terminal_or_pipe_join_preserve_enrollment() {
        use super::pairing_terminal::{Terminal, finish};
        use std::{io::Write as _, os::unix::fs::PermissionsExt as _, process::Stdio};

        for (language, terminal_input, json) in [
            ("en", true, false),
            ("ja", true, false),
            ("en", false, true),
        ] {
            let fixture =
                ServerFixture::new(&format!("pairing-presentation-{language}-{terminal_input}"));
            let server = fixture.start().await;
            let mut pairing = fixture.directory.azami();
            pairing.args(["--lang", language, "worker", "pairing", &fixture.origin]);
            let origin = fixture.origin.clone();
            let (node, input) = tokio::task::spawn_blocking(move || {
                let mut terminal = Terminal::new();
                let mut child = pairing
                    .stdin(Stdio::piped())
                    .stdout(terminal.slave.try_clone().unwrap())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                let mut input = child.stdin.take().unwrap();
                writeln!(input, "{OPERATOR}").unwrap();
                writeln!(input, "unused-second-line").unwrap();
                let output = finish(child);
                drop(input);
                assert!(output.status.success());
                let result = terminal.output();
                let lines: Vec<_> = result.lines().collect();
                assert_eq!(lines.len(), 3);
                assert!(lines[0].starts_with("Node ID: "));
                assert_eq!(
                    lines[1],
                    if language == "en" {
                        "Pairing input:"
                    } else {
                        "ペアリング入力:"
                    }
                );
                assert!(!lines[2].is_empty());
                let guidance = String::from_utf8(output.stderr).unwrap();
                assert!(guidance.contains(&format!("azami worker join '{}'", origin)));
                assert!(!guidance.contains(OPERATOR));
                assert!(!guidance.contains(lines[2]));
                (
                    lines[0].strip_prefix("Node ID: ").unwrap().to_owned(),
                    lines[2].to_owned(),
                )
            })
            .await
            .unwrap();
            let mut join = fixture.directory.azami();
            join.args(["--lang", language, "worker", "join", &fixture.origin]);
            if json {
                join.arg("--json");
            }
            join.env("HOME", fixture.directory.0.join("home"));
            let join_node = node.clone();
            let join_origin = fixture.origin.clone();
            let input_for_join = input.clone();
            tokio::task::spawn_blocking(move || {
                let mut terminal = Terminal::new();
                join.stdout(Stdio::piped()).stderr(Stdio::piped());
                let mut child = if terminal_input {
                    join.stdin(terminal.slave.try_clone().unwrap())
                        .spawn()
                        .unwrap()
                } else {
                    join.stdin(Stdio::piped()).spawn().unwrap()
                };
                if terminal_input {
                    terminal.wait_hidden(&mut child);
                    terminal.send(format!("{input_for_join}\n").as_bytes());
                } else {
                    writeln!(child.stdin.take().unwrap(), "{input_for_join}").unwrap();
                }
                let output = finish(child);
                assert!(output.status.success());
                let stdout = String::from_utf8(output.stdout).unwrap();
                assert!(!stdout.contains(&input_for_join));
                if json {
                    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
                    assert_eq!(value, serde_json::json!({"result":{"status":"enrolled","node_id":join_node,"server_url":join_origin}}));
                } else {
                    assert!(stdout.contains(&join_node) && stdout.contains(&join_origin));
                    assert!(stdout.contains(if language == "ja" { "登録しました" } else { "Enrolled" }));
                }
                let stderr = String::from_utf8(output.stderr).unwrap();
                assert!(!stderr.contains(&input_for_join));
                if terminal_input {
                    terminal.assert_restored();
                    assert!(terminal.output().is_empty());
                    assert!(stderr.contains(if language == "en" {
                        "input is hidden"
                    } else {
                        "入力は表示されません"
                    }));
                } else {
                    assert!(stderr.is_empty());
                }
            })
            .await
            .unwrap();
            let credentials = fixture.directory.0.join("data/azami/credentials");
            let saved: Vec<_> = std::fs::read_dir(&credentials)
                .unwrap()
                .map(|entry| {
                    let path = entry.unwrap().path();
                    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
                    (path.clone(), std::fs::read(path).unwrap())
                })
                .collect();
            assert!(!saved.is_empty());
            assert_eq!(
                credentials.metadata().unwrap().permissions().mode() & 0o777,
                0o700
            );
            // Reuse is rejected without replacing the already enrolled credential.
            let mut rejected = fixture.directory.azami();
            rejected.args(["worker", "join", &fixture.origin, "--replace"]);
            let reused_input = input.clone();
            tokio::task::spawn_blocking(move || {
                let mut child = rejected
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                writeln!(child.stdin.take().unwrap(), "{reused_input}").unwrap();
                let output = finish(child);
                assert_eq!(output.status.code(), Some(12));
                assert!(
                    !String::from_utf8(output.stderr)
                        .unwrap()
                        .contains(&reused_input)
                );
            })
            .await
            .unwrap();
            for (path, before) in saved {
                assert_eq!(std::fs::read(path).unwrap(), before);
            }
            let connected = fixture
                .worker_client()
                .connect_worker(report())
                .await
                .unwrap();
            let mut revoke = fixture.directory.azami();
            revoke.args([
                "--lang",
                language,
                "worker",
                "revoke",
                &fixture.origin,
                connected.node_id(),
            ]);
            revoke.env("HOME", fixture.directory.0.join("home"));
            if json {
                revoke.arg("--json");
            }
            let revoke_origin = fixture.origin.clone();
            tokio::task::spawn_blocking(move || {
                // Both the first revocation and its no-op retry report the same state.
                for _ in 0..2 {
                    let mut child = revoke
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .spawn()
                        .unwrap();
                    writeln!(child.stdin.take().unwrap(), "{OPERATOR}").unwrap();
                    let output = finish(child);
                    assert!(output.status.success());
                    let stdout = String::from_utf8(output.stdout).unwrap();
                    assert!(!stdout.contains(OPERATOR) && !stdout.contains(&input));
                    if json {
                        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
                        assert_eq!(value, serde_json::json!({"result":{"status":"revoked","node_id":node,"server_url":revoke_origin}}));
                    } else {
                        let expected = if language == "ja" {
                            format!("{revoke_origin} に Worker Node {node} の有効な登録はありません。\n")
                        } else {
                            format!("No active Worker registration remains for Node {node} on {revoke_origin}.\n")
                        };
                        assert_eq!(stdout, expected);
                    }
                    assert!(output.stderr.is_empty());
                }
            })
            .await
            .unwrap();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
        }
    }

    #[tokio::test]
    async fn server_fixture_keeps_its_ports_reserved_between_starts() {
        let fixture = ServerFixture::new("reserved-server-ports");
        let addresses = [
            fixture.listeners.api_address(),
            fixture.listeners.health_address(),
        ];
        let assert_reserved = || {
            for address in addresses {
                let error =
                    TcpListener::bind(address).expect_err("the fixture must retain both listeners");
                assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
            }
        };

        assert_reserved();
        let server = fixture.start().await;
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        assert_reserved();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn worker_join_requires_confirmation_or_replace_before_redeeming_pairing() {
        use super::pairing_terminal::{Terminal, finish};
        use secrecy::ExposeSecret as _;
        use std::{io::Write as _, process::Stdio};

        let fixture = ServerFixture::new("join-replacement");
        let server = fixture.start().await;
        let operator =
            Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
        let original = operator.grant_worker_pairing().await.unwrap();
        let piped_join = |flags: &[&str], input: Option<SecretString>| {
            let mut command = fixture.directory.azami();
            command
                .env("HOME", &fixture.directory.0)
                .args(["worker", "join", &fixture.origin])
                .args(flags);
            tokio::task::spawn_blocking(move || {
                let mut child = command
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                let mut writer = child.stdin.take().unwrap();
                if let Some(input) = input {
                    writeln!(writer, "{}", input.expose_secret()).unwrap();
                }
                // The pipe is still open. A blocked join must exit without reading it.
                finish(child)
            })
        };
        assert!(
            piped_join(&[], Some(original.pairing_input))
                .await
                .unwrap()
                .status
                .success()
        );
        let previous_worker = fixture.worker_client();

        let blocked = piped_join(&["--json"], None).await.unwrap();
        assert_eq!(blocked.status.code(), Some(78), "{blocked:?}");
        assert!(blocked.stdout.is_empty());
        let diagnostic: serde_json::Value = serde_json::from_slice(&blocked.stderr).unwrap();
        assert_eq!(diagnostic["code"], "worker_replacement_required");
        assert_eq!(diagnostic["retry_safe"], false);
        assert_eq!(
            diagnostic["next_commands"],
            serde_json::json!(["azami worker join --help", "azami worker recover --help"]),
        );
        assert_eq!(
            diagnostic["previous_enrollments"],
            serde_json::json!([{"origin":fixture.origin,"node_id":original.node_id,"team_seat_counts":{}}]),
        );
        assert!(
            diagnostic["message"]
                .as_str()
                .unwrap()
                .contains(&original.node_id)
        );
        assert!(
            diagnostic["message"]
                .as_str()
                .unwrap()
                .contains("no active Team seats")
        );

        let next = operator.grant_worker_pairing().await.unwrap();
        for approve in [false, true] {
            let mut command = fixture.directory.azami();
            command.env("HOME", &fixture.directory.0).args([
                "--lang",
                "en",
                "worker",
                "join",
                &fixture.origin,
            ]);
            let pairing = next.pairing_input.clone();
            let old_node = original.node_id.clone();
            tokio::task::spawn_blocking(move || {
                let mut terminal = Terminal::new();
                let mut diagnostics = Terminal::new();
                let mut child = command
                    .stdin(terminal.slave.try_clone().unwrap())
                    .stderr(diagnostics.slave.try_clone().unwrap())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                let context =
                    diagnostics.wait_output(&mut child, "Replace the existing enrollment?");
                assert!(context.contains(&old_node));
                if approve {
                    terminal.send(b"yes\n");
                    diagnostics.wait_output(&mut child, "Paste the pairing input");
                    terminal.send(format!("{}\n", pairing.expose_secret()).as_bytes());
                    let output = finish(child);
                    assert!(output.status.success(), "{output:?}");
                    assert!(diagnostics.output().contains("azami worker revoke"));
                } else {
                    terminal.send(b"\n");
                    let output = finish(child);
                    assert_eq!(output.status.code(), Some(78), "{output:?}");
                    let guidance = diagnostics.output();
                    assert!(guidance.contains("--replace"));
                    assert!(!guidance.contains("Paste the pairing input"));
                }
                terminal.assert_restored();
                assert!(terminal.output().is_empty());
            })
            .await
            .unwrap();
            let current = fixture
                .worker_client()
                .inspect_worker_enrollment()
                .await
                .unwrap();
            assert_eq!(
                current.node_id,
                if approve {
                    &next.node_id
                } else {
                    &original.node_id
                }
                .as_str()
            );
        }

        let last = operator.grant_worker_pairing().await.unwrap();
        let replaced = piped_join(&["--json", "--replace"], Some(last.pairing_input))
            .await
            .unwrap();
        assert!(replaced.status.success(), "{replaced:?}");
        assert!(replaced.stderr.is_empty());
        let result: serde_json::Value = serde_json::from_slice(&replaced.stdout).unwrap();
        assert_eq!(result["result"]["status"], "enrolled");
        assert_eq!(result["result"]["node_id"], last.node_id);
        assert_eq!(result["result"]["server_url"], fixture.origin);
        assert_eq!(
            result["result"]["previous_enrollments"][0]["node_id"],
            next.node_id
        );
        assert!(
            result["result"]["cleanup"]
                .as_str()
                .unwrap()
                .contains("azami worker revoke")
        );
        assert_eq!(
            fixture
                .worker_client()
                .inspect_worker_enrollment()
                .await
                .unwrap()
                .node_id,
            last.node_id
        );
        assert_eq!(
            previous_worker
                .inspect_worker_enrollment()
                .await
                .unwrap()
                .node_id,
            original.node_id,
            "join must leave old Node revocation to the Operator",
        );
        server.abort();
    }

    fn report() -> WorkerHandshake {
        WorkerHandshake {
            heartbeat_interval_ms: 200,
            resources: WorkerResources {
                logical_cpus: Some(2),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }

    async fn run_worker_once(
        client: &Client,
        timing: azami_config::WorkerTiming,
    ) -> (String, String) {
        let (stopping, shutdown) = tokio::sync::oneshot::channel();
        let (connected, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let foreground = azami_worker::run_connection(
            client,
            timing,
            async {
                let _ = shutdown.await;
            },
            move |worker| {
                connected
                    .send((worker.node_id().to_owned(), worker.generation().to_owned()))
                    .unwrap();
            },
            async |_| unreachable!("the fixture has no pending offers"),
        );
        let stop = async {
            let connection = timeout(Duration::from_secs(2), connections.recv())
                .await
                .expect("Worker subscription did not open")
                .unwrap();
            stopping.send(()).unwrap();
            connection
        };
        let (stopped, connection) = tokio::join!(foreground, stop);
        stopped.unwrap();
        connection
    }

    #[tokio::test]
    async fn worker_observations_are_accepted_and_resynchronized_over_the_connection() {
        use azami_client::{
            ObservationContinuityLost, ObservationContinuityReason, ObservationSnapshot,
            ObservedPane, WorkerObservationOutcome, WorkerObservationReport,
        };

        let fixture = ServerFixture::new("worker-observations");
        let server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            1_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let grant = operator.grant_worker_pairing().await.unwrap();
        let enrollment = Client::enroll_worker(&fixture.origin, 1_000, grant.pairing_input)
            .await
            .unwrap();
        let client = Client::new(
            &fixture.origin,
            1_000,
            Credential::Worker(enrollment.credential),
        )
        .unwrap();
        let snapshot = |label: &str| {
            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: "pane".into(),
                    label: Some(label.to_owned()),
                    ..Default::default()
                }],
                ..Default::default()
            }))
        };

        let legacy = client.connect_worker(report()).await.unwrap();
        assert!(!legacy.supports_observations());
        assert_eq!(
            legacy.report_observations(1, snapshot("legacy")).await,
            Err(ClientError::ProtocolIncompatible),
        );
        let observing = client.connect_observing_worker(report()).await.unwrap();
        assert!(observing.supports_observations());
        let _delivery_stream = observing.subscribe_deliveries().await.unwrap();
        assert_eq!(
            observing.report_observations(1, snapshot("initial")).await,
            Ok(WorkerObservationOutcome::Accepted),
        );
        let loss = WorkerObservationReport::ContinuityLost(Box::new(ObservationContinuityLost {
            reason: ObservationContinuityReason::Disconnected.into(),
            ..Default::default()
        }));
        assert_eq!(
            observing.report_observations(2, loss).await,
            Ok(WorkerObservationOutcome::SnapshotRequired),
        );
        assert_eq!(
            observing.report_observations(3, snapshot("fresh")).await,
            Ok(WorkerObservationOutcome::Accepted),
        );
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    #[tokio::test]
    async fn enrolled_team_create_uses_saved_origin() {
        enrolled_team_create_fixture(ServerFixture::new("enrolled-team-create"), None).await;
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL database supplied by CI"]
    async fn postgres_enrolled_team_create_uses_saved_origin() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        enrolled_team_create_fixture(
            ServerFixture::with_database_url("postgres-enrolled-team-create", Some(&url)),
            None,
        )
        .await;
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    async fn enrolled_team_create_fixture(fixture: ServerFixture, popup: Option<picker::Scenario>) {
        use azami_client::{
            ObservationSnapshot, ObservedPane, ObservedSession, WorkerObservationReport,
        };
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
        use tracing_subscriber::prelude::*;
        let sql = SqlExchanges::default();
        let _subscriber = (fixture.database_url.starts_with("postgres:")
            || fixture.database_url.starts_with("postgresql:"))
        .then(|| {
            tracing::subscriber::set_default(tracing_subscriber::registry().with(sql.clone()))
        });

        let mut formation =
            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'verify'\n"
                .to_owned();
        let test_pending_seats = popup.is_none();
        let localized_pending = matches!(popup, Some(picker::Scenario::PendingLanguage));
        let disband = matches!(popup, Some(picker::Scenario::Disband(_)));
        if test_pending_seats {
            formation.push_str("[[roles]]\nid = 'observe'\n");
        }
        if localized_pending
            || disband
            || matches!(
                popup,
                Some(picker::Scenario::Create("en", picker::Guide::Supported))
            )
        {
            fixture.directory.write(
                ".azami.toml",
                "version = 1\n[language]\ncommunication = 'ja'\n",
            );
        }
        fixture.directory.write("formation.toml", &formation);
        let server = fixture.start().await;
        let operator =
            Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
        let grant = operator.grant_worker_pairing().await.unwrap();
        let enrolled = Client::enroll_worker(&fixture.origin, 4_000, grant.pairing_input)
            .await
            .unwrap();
        let target = azami_config::CredentialTarget::new(
            &fixture.origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        let store = azami_config::CredentialStore::new(
            Some(fixture.directory.0.join("data/azami/credentials")),
            azami_config::OsKeyring,
        );
        store
            .save_enrollment(&target, Ok(enrolled.credential.clone()))
            .unwrap();
        azami_config::save_worker_origin(
            &fixture.directory.0.join("xdg/azami/worker-origin"),
            &fixture.origin,
        )
        .unwrap();
        let worker_client = fixture.worker_client();
        let worker = if popup.is_some() {
            let client = worker_client.clone().with_delivery_offers();
            let client = if matches!(
                popup,
                Some(picker::Scenario::Create(
                    _,
                    picker::Guide::Supported | picker::Guide::Downgrade
                ))
            ) {
                client.with_coordinator_guides()
            } else {
                client
            };
            let client = if localized_pending || disband {
                client.with_direct_delivery().with_seating_notices()
            } else {
                client
            };
            client.connect_input_worker(report(), true).await
        } else {
            worker_client.connect_observing_worker(report()).await
        }
        .unwrap();
        let _create_subscription = if popup.is_none() {
            Some(worker.subscribe_deliveries().await.unwrap())
        } else {
            None
        };
        let picker_case = popup.is_some();
        let report_panes = |sequence, verification_session: Option<&'static str>, duplicate| {
            let worker = &worker;
            async move {
                let panes = [
                    ("lead-pane", "lead desk", Some("lead-session")),
                    ("verify-pane", "verify desk", verification_session),
                ]
                .into_iter()
                .chain(test_pending_seats.then_some(("observe-pane", "observer desk", None)))
                .chain(picker_case.then_some(("docs-pane", "docs desk", Some("docs-session"))))
                .chain(picker_case.then_some(("test-pane", "test desk", Some("test-session"))))
                .chain(picker_case.then_some((
                    "operator-pane",
                    "operator desk",
                    Some("operator-session"),
                )))
                .chain(picker_case.then_some(("self-pane", "self desk", Some("self-session"))))
                .chain(bool::then_some(
                    duplicate,
                    ("other-pane", "observer desk", None),
                ))
                .map(|(pane, label, session)| ObservedPane {
                    pane_id: pane.into(),
                    label: Some(label.into()),
                    session: session
                        .map(|session| ObservedSession {
                            session_id: format!(r#"["fixture","codex","{session}"]"#),
                            ..Default::default()
                        })
                        .into(),
                    ..Default::default()
                })
                .collect();
                worker
                    .report_observations(
                        sequence,
                        WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                            panes,
                            ..Default::default()
                        })),
                    )
                    .await
                    .unwrap();
            }
        };
        report_panes(1, popup.is_some().then_some("verify-session"), false).await;

        let socket_dir = tempfile::tempdir_in("/tmp").unwrap();
        let socket = socket_dir.path().join("herdr.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let proxy = if matches!(
            popup,
            Some(picker::Scenario::Create("ja", _))
                | Some(picker::Scenario::Create("en", picker::Guide::Supported))
        ) {
            let proxy =
                response_loss::Proxy::preserving_backend_origin(fixture.listeners.api_address())
                    .await;
            let target = azami_config::CredentialTarget::new(
                &proxy.origin,
                azami_config::CredentialScope::Worker,
            )
            .unwrap();
            store
                .save_enrollment(&target, Ok(enrolled.credential))
                .unwrap();
            azami_config::save_worker_origin(
                &fixture.directory.0.join("xdg/azami/worker-origin"),
                &proxy.origin,
            )
            .unwrap();
            fixture.directory.write(
                "xdg/azami/config.toml",
                "version = 1\n[client]\nunary_deadline_ms = 2000\n",
            );
            Some(proxy)
        } else {
            None
        };
        if popup.is_some() {
            assert!(
                std::process::Command::new("git")
                    .args(["init", "--quiet"])
                    .current_dir(&fixture.directory.0)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let cwd = fixture.directory.0.clone();
        let verify_changed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(matches!(
            popup,
            Some(picker::Scenario::ReadGuards)
        )));
        let herdr_verify_changed = verify_changed.clone();
        let addition_window_changed =
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let herdr_addition_window_changed = addition_window_changed.clone();
        let herdr = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let cwd = cwd.clone();
                let verify_changed = herdr_verify_changed.clone();
                let addition_window_changed = herdr_addition_window_changed.clone();
                tokio::spawn(async move {
                    let mut stream = BufReader::new(stream);
                    let mut request = String::new();
                    stream.read_line(&mut request).await.unwrap();
                    let frame: serde_json::Value = serde_json::from_str(&request).unwrap();
                    assert_ne!(frame["method"], "agent.prompt");
                    let reply = if request.contains("events.subscribe") {
                        serde_json::json!({"id":"observations","result":{"type":"subscription_started"}})
                    } else if frame["method"] == "pane.process_info" {
                        serde_json::json!({"id":frame["id"],"result":{"type":"pane_process_info","process_info":{
                            "pane_id": "verify-pane", "foreground_processes": []
                        }}})
                    } else {
                        assert!(request.contains("session.snapshot"), "{request}");
                        serde_json::json!({"id":"snapshot","result":{"type":"session_snapshot","snapshot":{
                            "workspaces":[{"workspace_id":"work","number":1,"label":"Work"}],
                            "tabs":[{"tab_id":"team","workspace_id":"work","number":1,"label":"Team"}],
                            "panes":[
                                {"pane_id":"lead-pane","workspace_id":"work","tab_id":"team","label":"lead desk","cwd":cwd,"agent_status":"idle","terminal_id":disband.then_some("fixture-lead-terminal"),"agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"lead-session"}},
                                {"pane_id":"verify-pane","workspace_id":"work","tab_id":"team","label":"verify desk","cwd":cwd,"agent_status":"working","terminal_id":"fixture-verify-terminal","agent_session":if localized_pending {
                                    serde_json::Value::Null
                                } else { serde_json::json!({
                                    "source":"fixture","agent":"codex","kind":"id",
                                    "value":if verify_changed.load(std::sync::atomic::Ordering::Relaxed) { "replacement-session" } else { "verify-session" }
                                }) }},
                                {"pane_id":"docs-pane","workspace_id":"work","tab_id":"team","label":"docs desk","cwd":cwd,"agent_status":"idle","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"docs-session"}},
                                {"pane_id":"test-pane","workspace_id":"work","tab_id":"team","label":"test desk","cwd":cwd,"agent_status":"blocked","agent_session":{
                                    "source":"fixture","agent":"codex","kind":"id",
                                    "value":if addition_window_changed.load(std::sync::atomic::Ordering::Relaxed) { "replacement-test-session" } else { "test-session" }
                                }},
                                {"pane_id":"operator-pane","workspace_id":"work","tab_id":"team","label":"operator desk","cwd":cwd,"agent_status":"idle","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"operator-session"}},
                                {"pane_id":"self-pane","workspace_id":"work","tab_id":"team","label":"self desk","cwd":cwd,"agent_status":"idle","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"self-session"}}
                            ]
                        }}})
                    };
                    stream
                        .get_mut()
                        .write_all(reply.to_string().as_bytes())
                        .await
                        .unwrap();
                    stream.get_mut().write_all(b"\n").await.unwrap();
                    if frame["method"] == "events.subscribe" {
                        let _ = stream.read_line(&mut request).await;
                    }
                });
            }
        });
        if let Some(scenario) = popup {
            match scenario {
                picker::Scenario::Create(language, guide) => {
                    picker::exercise(
                        &fixture,
                        &socket,
                        &operator,
                        (language, guide),
                        &worker,
                        proxy.as_ref(),
                        (
                            || async {
                                verify_changed.store(true, std::sync::atomic::Ordering::Relaxed);
                                report_panes(2, Some("replacement-session"), false).await;
                            },
                            |changed| {
                                addition_window_changed
                                    .store(changed, std::sync::atomic::Ordering::Relaxed)
                            },
                        ),
                    )
                    .await;
                }
                picker::Scenario::ShortReview => {
                    picker::exercise_short(&fixture, &socket, &operator).await;
                }
                picker::Scenario::LegacyLanguage => {
                    picker::exercise_legacy_language(&fixture, &socket, &operator, &worker).await;
                }
                picker::Scenario::PendingLanguage => {
                    picker::exercise_pending_language(&fixture, &socket, &operator, &worker).await;
                }
                picker::Scenario::Disband(missing) => {
                    picker::exercise_disband(&fixture, &socket, &operator, &worker, missing).await;
                }
                picker::Scenario::ReadGuards => {
                    picker::exercise_read_guards(&fixture, &socket, &operator, |changed| {
                        verify_changed.store(changed, std::sync::atomic::Ordering::Relaxed);
                    })
                    .await;
                }
            }
            herdr.abort();
            server.abort();
            return;
        }
        let invoke = |prefix: &[&str], name: &str, id: &str, as_operator: bool, extra: &[&str]| {
            let mut command = fixture.directory.azami();
            command
                .env_remove("AZAMI_SERVER_URL")
                .env_remove(azami_config::CLIENT_TOKEN_ENV)
                .env("HERDR_PANE_ID", "lead-pane")
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args(prefix)
                .args([
                    "team",
                    "create",
                    name,
                    "--formation",
                    "formation.toml",
                    "--seat",
                    "lead=lead-member@lead desk",
                    "--command-id",
                    id,
                ])
                .args(extra);
            if as_operator {
                command
                    .arg("--operator")
                    .env(azami_config::CLIENT_TOKEN_ENV, OPERATOR);
            }
            tokio::task::spawn_blocking(move || command.output().unwrap())
        };

        let pending = invoke(
            &["--json"],
            "pending-team",
            "pending-initial-seat",
            false,
            &[
                "--seat",
                "verify=verify-member@verify desk",
                "--seat",
                "observe=observe-member@observer desk",
            ],
        )
        .await
        .unwrap();
        assert_eq!(pending.status.code(), Some(5), "{pending:?}");
        let error: serde_json::Value = serde_json::from_slice(&pending.stderr).unwrap();
        assert_eq!(error["code"], "seat_identity_pending");
        assert_eq!(error["recovery_action"], "interact_with_agent");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("“verify” @ “verify desk”, “observe” @ “observer desk”"));
        assert!(message.contains("Do not send input to these panes."));
        assert!(message.contains("Ask a human to complete the first turn"));
        assert!(!message.contains("lead desk"));
        let duplicate = invoke(
            &["--json"],
            "pending-team",
            "pending-initial-seat",
            false,
            &[
                "--seat",
                "verify=verify-member@verify desk",
                "--seat",
                "observe=observe-member@lead desk",
            ],
        )
        .await
        .unwrap();
        assert_eq!(duplicate.status.code(), Some(2), "{duplicate:?}");
        let duplicate: serde_json::Value = serde_json::from_slice(&duplicate.stderr).unwrap();
        assert_eq!(duplicate["code"], "invalid_arguments");
        let absent = operator
            .read_run_status(azami_client::ReadRunStatusRequest {
                run_id: azami_client::start_run_id("pending-initial-seat"),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(absent.code(), "run_not_found");
        let denied = invoke(&["--json"], "enrolled-team", "enrolled-start", true, &[])
            .await
            .unwrap();
        assert_eq!(denied.status.code(), Some(78), "{denied:?}");
        let error: serde_json::Value = serde_json::from_slice(&denied.stderr).unwrap();
        let next = error["next_commands"][0].as_str().unwrap();
        assert!(
            next.contains(&fixture.origin) && next.contains("--operator"),
            "{next}"
        );
        assert!(!next.contains(OPERATOR));
        sql.start("enrolled team create");
        let created = invoke(&["--json"], "enrolled-team", "enrolled-start", false, &[])
            .await
            .unwrap();
        assert!(created.status.success(), "{created:?}");
        if fixture.sqlite_fixture.is_none() {
            let counts = sql.0.lock().unwrap();
            let creation = counts.last().unwrap();
            let statements = creation.entry.statements + creation.body.statements;
            let transactions = creation.entry.commits + creation.body.commits;
            assert!(
                statements > 0,
                "the PostgreSQL SQL trace must cover enrolled creation"
            );
            eprintln!(
                "enrolled team create: {statements} statements, {transactions} commits, {} application SQL exchanges including transaction boundaries",
                creation.entry.successful_exchanges() + creation.body.successful_exchanges(),
            );
        }
        let replay = invoke(&["--json"], "enrolled-team", "enrolled-start", false, &[])
            .await
            .unwrap();
        assert!(replay.status.success(), "{replay:?}");
        assert_eq!(created.stdout, replay.stdout);
        for (language, expected) in [
            (
                "en",
                "Team enrolled-team (run:enrolled-start) recorded with Command ID enrolled-start.",
            ),
            (
                "ja",
                "Team enrolled-team（run:enrolled-start）を Command ID enrolled-start で記録しました。",
            ),
        ] {
            let display = invoke(
                &["--lang", language],
                "enrolled-team",
                "enrolled-start",
                false,
                &[],
            )
            .await
            .unwrap();
            assert!(display.status.success(), "{display:?}");
            let text = String::from_utf8(display.stdout).unwrap();
            assert_eq!(text.trim(), expected);
        }

        let run = azami_client::start_run_id("enrolled-start");
        let before = operator
            .read_run_status(azami_client::ReadRunStatusRequest {
                run_id: run.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(
            worker_client
                .read_run_status(azami_client::ReadRunStatusRequest {
                    run_id: run.clone(),
                    ..Default::default()
                })
                .await
                .is_err()
        );
        assert!(
            worker_client
                .rename_team(azami_client::RenameTeamRequest {
                    team_id: run.clone(),
                    name: "should-not-change".into(),
                    command_id: "forbidden-rename".into(),
                    ..Default::default()
                })
                .await
                .is_err()
        );
        assert!(
            worker_client
                .revoke_worker(&enrolled.node_id)
                .await
                .is_err()
        );
        let denied_ledger_write = worker_client
            .abandon_delivery_input(azami_client::AbandonDeliveryInputRequest {
                run_id: run.clone(),
                command_id: "forbidden-ledger-write".into(),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(denied_ledger_write.code(), "client_authentication_failed");
        let status = operator
            .read_run_status(azami_client::ReadRunStatusRequest {
                run_id: run,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(status.team_name.as_deref(), Some("enrolled-team"));
        assert_eq!(status.seated_roles, 1);
        assert_eq!(status.ledger_sequence, before.ledger_sequence);

        let add_pending = || {
            let mut command = fixture.directory.azami();
            command
                .env_remove("AZAMI_SERVER_URL")
                .env_remove(azami_config::CLIENT_TOKEN_ENV)
                .env("HERDR_PANE_ID", "lead-pane")
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args([
                    "--json",
                    "member",
                    "add",
                    "--team",
                    &status.run_id,
                    "--add",
                    "verify@verify desk",
                    "observe@observer desk",
                ]);
            tokio::task::spawn_blocking(move || command.output().unwrap())
        };
        let pending = add_pending().await.unwrap();
        assert_eq!(pending.status.code(), Some(5), "{pending:?}");
        let pending: serde_json::Value = serde_json::from_slice(&pending.stderr).unwrap();
        assert_eq!(pending["code"], "seat_identity_pending");
        assert!(
            pending["message"]
                .as_str()
                .unwrap()
                .contains("“verify” @ “verify desk”, “observe” @ “observer desk”")
        );
        report_panes(2, None, true).await;
        let duplicate = add_pending().await.unwrap();
        assert_eq!(duplicate.status.code(), Some(2), "{duplicate:?}");
        let duplicate: serde_json::Value = serde_json::from_slice(&duplicate.stderr).unwrap();
        assert_eq!(duplicate["code"], "invalid_arguments");
        let unchanged = operator
            .read_run_status(azami_client::ReadRunStatusRequest {
                run_id: status.run_id.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(unchanged.ledger_sequence, status.ledger_sequence);
        report_panes(3, Some("verify-session"), false).await;

        let follow_on = invoke(
            &["--json"],
            "enrolled-follow-on",
            "enrolled-follow-on",
            false,
            &[],
        )
        .await
        .unwrap();
        assert!(follow_on.status.success(), "{follow_on:?}");
        let follow_on: serde_json::Value = serde_json::from_slice(&follow_on.stdout).unwrap();
        assert_eq!(follow_on["actor"]["mode"], "member");
        assert_eq!(follow_on["actor"]["member_id"], "lead-member");
        herdr.abort();
        server.abort();
    }

    #[tokio::test]
    async fn operator_starts_seats_and_ends_a_run_using_observed_labels() {
        use azami_client::{
            AbandonDeliveryInputRequest, EndRunRequest, ObservationSnapshot, ObservedPane,
            ObservedSession, ReadPickerViewRequest, RenameTeamRequest, WorkerObservationOutcome,
            WorkerObservationReport,
        };

        let fixture = ServerFixture::new("operator-run-lifecycle");
        fixture.directory.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 4000\n",
                fixture.origin
            ),
        );
        fixture.directory.write(
            "formation.toml",
            "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'tester'\n",
        );
        let server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            4_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let grant = operator.grant_worker_pairing().await.unwrap();
        let enrollment = Client::enroll_worker(&fixture.origin, 4_000, grant.pairing_input)
            .await
            .unwrap();
        #[cfg(unix)]
        {
            let store = azami_config::CredentialStore::new(
                Some(fixture.directory.0.join("data/azami/credentials")),
                azami_config::OsKeyring,
            );
            let target = azami_config::CredentialTarget::new(
                &fixture.origin,
                azami_config::CredentialScope::Worker,
            )
            .unwrap();
            store
                .save_enrollment(&target, Ok(enrollment.credential.clone()))
                .unwrap();
        }
        let worker = Client::new(
            &fixture.origin,
            4_000,
            Credential::Worker(enrollment.credential),
        )
        .unwrap();
        let worker = worker.connect_observing_worker(report()).await.unwrap();
        let _deliveries = worker.subscribe_deliveries().await.unwrap();
        let panes = [
            "coordinator desk",
            "review desk",
            "test desk",
            "duplicate",
            "duplicate",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, label)| ObservedPane {
            pane_id: format!("pane-{index}"),
            label: Some(label.into()),
            session: ObservedSession {
                session_id: format!("session-{index}"),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
        .collect();
        assert_eq!(
            worker
                .report_observations(
                    1,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes,
                        ..Default::default()
                    }))
                )
                .await
                .unwrap(),
            WorkerObservationOutcome::Accepted,
        );

        let invoke_with_format = |json: bool, args: &[&str]| {
            let mut command = fixture.directory.azami();
            command.env(azami_config::CLIENT_TOKEN_ENV, OPERATOR);
            if json {
                command.arg("--json");
            }
            command.args(args).arg("--operator");
            tokio::task::spawn_blocking(move || command.output().unwrap())
        };
        let invoke = |args: &[&str]| invoke_with_format(true, args);
        // Reuse this ID after a rejected selection to show no write was sent.
        let attempt = |label: &str| {
            let assigned = format!("coordinator=owner@{label}");
            invoke(&[
                "team",
                "create",
                "fixture-team",
                "--formation",
                "formation.toml",
                "--command-id",
                "start fixture's",
                "--seat",
                &assigned,
                "--seat",
                "reviewer=reviewer-member@review desk",
            ])
        };
        let rejected = attempt("duplicate").await.unwrap();
        assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
        assert!(String::from_utf8_lossy(&rejected.stderr).contains("invalid_arguments"));
        let started = attempt("coordinator desk").await.unwrap();
        assert!(started.status.success(), "{started:?}");
        let result = String::from_utf8(started.stdout).unwrap();
        let run = result
            .split_once("\"team_id\":\"")
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0;
        assert!(result.contains("start fixture's"));
        assert_eq!(run, azami_client::start_run_id("start fixture's"));
        let status = |args: &[&str], id: &str| {
            let mut command = fixture.directory.azami();
            command
                .env(azami_config::CLIENT_TOKEN_ENV, OPERATOR)
                .args(args)
                .args(["team", "show", "--operator", "--team", id]);
            tokio::task::spawn_blocking(move || command.output().unwrap())
        };
        let missing_id = azami_client::start_run_id("unrecorded-fixture");
        let missing = status(&["--json"], &missing_id).await.unwrap();
        assert_eq!(missing.status.code(), Some(5), "{missing:?}");
        assert!(String::from_utf8_lossy(&missing.stderr).contains("team_not_found"));

        let active = status(&["--json"], run).await.unwrap();
        assert!(active.status.success(), "{active:?}");
        let active = String::from_utf8(active.stdout).unwrap();
        assert!(active.contains(r#""ended":false"#), "{active}");
        assert!(active.contains(r#""seated_roles":2"#), "{active}");
        assert!(active.contains(r#""ledger_sequence":7"#), "{active}");
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let history = storage
            .read_run_events(&azami_formation::RunId(run.into()))
            .await
            .unwrap();
        assert_eq!(
            history
                .iter()
                .filter(|row| matches!(
                    row.entry.event.transition,
                    azami_formation::RunTransition::RecordOperatorMessage { .. }
                ))
                .count(),
            2,
            "the same seating commits a Message for each verified seat"
        );

        #[cfg(unix)]
        {
            let mut join = fixture.directory.azami();
            join.env("HOME", &fixture.directory.0).args([
                "--json",
                "worker",
                "join",
                &fixture.origin,
            ]);
            let blocked = tokio::task::spawn_blocking(move || join.output().unwrap())
                .await
                .unwrap();
            assert_eq!(blocked.status.code(), Some(78), "{blocked:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&blocked.stderr).unwrap();
            assert_eq!(
                diagnostic["previous_enrollments"][0]["team_seat_counts"][run],
                2
            );
            let message = diagnostic["message"].as_str().unwrap();
            assert!(
                message.contains(&format!("Team {run}, seats on this Node: 2.")),
                "{message}"
            );
            assert!(!message.contains("session-0"), "{message}");
        }

        let other = operator.grant_worker_pairing().await.unwrap();
        let other_enrollment = Client::enroll_worker(&fixture.origin, 4_000, other.pairing_input)
            .await
            .unwrap();
        let other_worker = Client::new(
            &fixture.origin,
            4_000,
            Credential::Worker(other_enrollment.credential),
        )
        .unwrap();
        assert!(
            other_worker
                .inspect_worker_enrollment()
                .await
                .unwrap()
                .teams
                .is_empty()
        );

        let directory = invoke(&["team", "list"]).await.unwrap();
        assert!(directory.status.success(), "{directory:?}");
        let directory: serde_json::Value = serde_json::from_slice(&directory.stdout).unwrap();
        let rows = directory["result"]["teams"].as_array().unwrap();
        let listed = rows.iter().find(|row| row["team_id"] == run).unwrap();
        assert_eq!(listed["team_name"], "fixture-team");
        for field in ["formation_display_name", "coordinator_node_name"] {
            assert_eq!(
                listed.get(field),
                Some(&serde_json::Value::Null),
                "{listed}"
            );
        }

        let view = operator
            .read_picker_view(ReadPickerViewRequest {
                run_id: Some(run.into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(view.seating.role_ids, ["reviewer", "coordinator", "tester"]);
        assert_eq!(
            view.seating
                .seats
                .iter()
                .map(|seat| seat.session_id.as_str())
                .collect::<Vec<_>>(),
            ["session-1", "session-0"]
        );

        let removed = invoke(&[
            "member",
            "delete",
            "reviewer-member",
            "--team",
            run,
            "--command-id",
            "remove-fixture",
        ])
        .await
        .unwrap();
        assert!(removed.status.success(), "{removed:?}");
        let seating_plan = [
            "member",
            "add",
            "tester@test desk",
            "--team",
            run,
            "--command-id",
            "seat-fixture",
        ];
        let seated = invoke(&seating_plan).await.unwrap();
        assert!(seated.status.success(), "{seated:?}");

        let committed = status(&["--json"], run).await.unwrap();
        assert!(committed.status.success(), "{committed:?}");
        let mut by_name = seating_plan;
        by_name[4] = "fixture-team";
        let replayed = invoke(&by_name).await.unwrap();
        assert!(replayed.status.success(), "{replayed:?}");
        assert_eq!(seated.stdout, replayed.stdout);
        let unchanged = status(&["--json"], run).await.unwrap();
        assert!(unchanged.status.success(), "{unchanged:?}");
        assert_eq!(
            status_without_receipt_age(&committed.stdout),
            status_without_receipt_age(&unchanged.stdout)
        );

        // The reverse plan is valid, but this command ID belongs to the committed plan.
        let conflicting_plan = [
            "member",
            "add",
            "reviewer@review desk",
            "--team",
            run,
            "--command-id",
            "seat-fixture",
        ];
        let inspection = azami_cli::team_inspection_command(run, true);
        assert_eq!(
            inspection,
            "azami team show --team='run:start fixture'\\''s' --operator"
        );
        let before = status(&["--json"], run).await.unwrap();
        assert!(before.status.success(), "{before:?}");
        let terminal = invoke_with_format(false, &conflicting_plan).await.unwrap();
        assert_eq!(terminal.status.code(), Some(5), "{terminal:?}");
        assert!(terminal.stdout.is_empty(), "{terminal:?}");
        super::assert_failure(
            &terminal.stderr,
            "ledger_command_conflict",
            false,
            &inspection,
        );

        let json = invoke(&conflicting_plan).await.unwrap();
        assert_eq!(json.status.code(), Some(5), "{json:?}");
        assert!(json.stdout.is_empty(), "{json:?}");
        let diagnostic = String::from_utf8(json.stderr).unwrap();
        for field in [
            r#""code":"ledger_command_conflict""#,
            r#""retry_safe":false"#,
            r#""exit_code":5"#,
        ] {
            assert!(diagnostic.contains(field), "{diagnostic}");
        }

        let error: serde_json::Value = serde_json::from_str(&diagnostic).unwrap();
        assert_eq!(error["next_commands"][0], inspection);
        let after = status(&["--json"], run).await.unwrap();
        assert!(after.status.success(), "{after:?}");
        assert_eq!(
            status_without_receipt_age(&before.stdout),
            status_without_receipt_age(&after.stdout)
        );

        let view = operator
            .read_picker_view(ReadPickerViewRequest {
                run_id: Some(run.into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            view.seating
                .seats
                .iter()
                .map(|seat| seat.role_id.as_str())
                .collect::<Vec<_>>(),
            ["coordinator", "tester"]
        );
        let added: serde_json::Value = serde_json::from_slice(&seated.stdout).unwrap();
        let tester_id = added["result"]["added"][0]["member_id"].as_str().unwrap();
        let move_tester = format!("coordinator={tester_id}");
        let swapped = invoke(&[
            "member",
            "move",
            "tester=owner",
            &move_tester,
            "--team",
            "fixture-team",
            "--command-id",
            "swap-fixture",
        ])
        .await
        .unwrap();
        assert!(swapped.status.success(), "{swapped:?}");
        let view = operator
            .read_picker_view(ReadPickerViewRequest {
                run_id: Some(run.into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            view.seating
                .seats
                .iter()
                .map(|seat| (
                    seat.role_id.as_str(),
                    seat.member_id.as_str(),
                    seat.session_id.as_str(),
                ))
                .collect::<Vec<_>>(),
            [
                ("coordinator", tester_id, "session-2"),
                ("tester", "owner", "session-0"),
            ]
        );

        // Mixed replacement is deliberately absent; a rejected plan cannot remove anyone.
        let mixed = invoke(&[
            "member",
            "add",
            "tester@review desk",
            "--vacate",
            "tester",
            "--team",
            run,
            "--command-id",
            "mixed-fixture",
        ])
        .await
        .unwrap();
        assert_eq!(mixed.status.code(), Some(2), "{mixed:?}");
        let deleted = invoke(&[
            "member",
            "delete",
            "owner",
            "--team",
            run,
            "--command-id",
            "replace-remove",
        ])
        .await
        .unwrap();
        assert!(deleted.status.success(), "{deleted:?}");
        let replaced = invoke(&[
            "member",
            "add",
            "tester@review desk",
            "--team",
            run,
            "--command-id",
            "replace-fixture",
        ])
        .await
        .unwrap();
        assert!(replaced.status.success(), "{replaced:?}");
        let view = operator
            .read_picker_view(ReadPickerViewRequest {
                run_id: Some(run.into()),
                ..Default::default()
            })
            .await
            .unwrap();
        let tester = view
            .seating
            .seats
            .iter()
            .find(|seat| seat.role_id == "tester")
            .unwrap();
        assert_ne!(tester.member_id, "owner");
        assert_ne!(tester.member_id, "reviewer-member");
        assert_eq!(tester.session_id, "session-1");
        let by_name = status(&["--json"], "fixture-team").await.unwrap();
        assert!(by_name.status.success(), "{by_name:?}");
        let opened: serde_json::Value = serde_json::from_slice(&by_name.stdout).unwrap();
        assert_eq!(opened["result"]["team_id"], run);
        assert_eq!(opened["result"]["team_name"], "fixture-team");
        let directory = invoke(&["team", "list"]).await.unwrap();
        assert!(directory.status.success(), "{directory:?}");
        let directory: serde_json::Value = serde_json::from_slice(&directory.stdout).unwrap();
        assert!(
            directory["result"]["teams"]
                .as_array()
                .unwrap()
                .iter()
                .any(|team| { team["team_id"] == run && team["team_name"] == "fixture-team" })
        );

        // Bypass CLI validation to cover all three server entry points.
        let rejected = operator
            .end_run(EndRunRequest {
                run_id: "fixture-team".into(),
                command_id: "end-fixture".into(),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(rejected.code(), "team_target_id_required");
        let rejected = operator
            .rename_team(RenameTeamRequest {
                team_id: "fixture-team".into(),
                command_id: "rename-fixture".into(),
                name: "renamed-team".into(),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(rejected.code(), "team_target_id_required");
        let rejected = operator
            .abandon_delivery_input(AbandonDeliveryInputRequest {
                run_id: "fixture-team".into(),
                command_id: "abandon-name".into(),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(rejected.code(), "team_target_id_required");

        let named_close = [
            "team",
            "close",
            "fixture-team",
            "--command-id",
            "end-fixture",
        ];
        let close = invoke(&named_close).await.unwrap();
        assert_eq!(close.status.code(), Some(2), "{close:?}");
        let diagnostic: serde_json::Value = serde_json::from_slice(&close.stderr).unwrap();
        assert_eq!(diagnostic["code"], "team_target_id_required");
        assert_eq!(diagnostic["next_commands"][0], inspection);
        let conflict = invoke(&[
            "team",
            "rename",
            run,
            "--name",
            "fixture-team",
            "--command-id",
            "unchanged-name",
        ])
        .await
        .unwrap();
        let diagnostic: serde_json::Value = serde_json::from_slice(&conflict.stderr).unwrap();
        assert_eq!(diagnostic["code"], "invalid_arguments");
        assert_eq!(diagnostic["next_commands"][0], "azami team rename --help");
        let explicit_rename = [
            "team",
            "rename",
            run,
            "--name",
            "renamed-team",
            "--command-id",
            "rename-fixture",
        ];
        let renamed = invoke(&explicit_rename).await.unwrap();
        assert!(renamed.status.success(), "{renamed:?}");
        assert!(String::from_utf8_lossy(&renamed.stdout).contains("renamed-team"));

        let conflict = invoke(&[
            "team",
            "rename",
            run,
            "--name",
            "different-name",
            "--command-id",
            "rename-fixture",
        ])
        .await
        .unwrap();
        assert_eq!(conflict.status.code(), Some(5));
        let diagnostic: serde_json::Value = serde_json::from_slice(&conflict.stderr).unwrap();
        assert_eq!(diagnostic["code"], "ledger_command_conflict");
        let next = diagnostic["next_commands"][0].as_str().unwrap();
        assert_eq!(next, inspection);
        let mut command = fixture.directory.azami();
        command
            .env(azami_config::CLIENT_TOKEN_ENV, OPERATOR)
            .arg("--json");
        let argv = std::process::Command::new("sh")
            .args([
                "-c",
                &format!("set -- {next}; shift; printf '%s\\0' \"$@\""),
            ])
            .output()
            .unwrap();
        assert!(argv.status.success());
        let argv = String::from_utf8(argv.stdout).unwrap();
        command.args(argv.trim_end_matches('\0').split('\0'));
        let checked = tokio::task::spawn_blocking(move || command.output().unwrap())
            .await
            .unwrap();
        assert!(checked.status.success(), "{checked:?}");
        let result: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
        assert_eq!(result["result"]["team_id"], run);
        assert_eq!(result["result"]["team_name"], "renamed-team");

        let b = invoke(&[
            "team",
            "create",
            "fixture-team",
            "--formation",
            "formation.toml",
            "--command-id",
            "replacement-fixture",
            "--seat",
            "coordinator=owner@coordinator desk",
        ])
        .await
        .unwrap();
        assert!(b.status.success(), "{b:?}");
        let replacement = "run:replacement-fixture";
        let ledger = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let original = azami_formation::RunId(run.into());
        let replacement = azami_formation::RunId(replacement.into());
        let before_a = ledger.read_run_events(&original).await.unwrap();
        let before_b = ledger.read_run_events(&replacement).await.unwrap();
        for args in [
            &named_close[..],
            &[
                "team",
                "rename",
                "--team",
                "fixture-team",
                "--name",
                "unused-name",
                "--command-id",
                "uncommitted-rename",
            ],
            &[
                "team",
                "rename",
                "fixture-team",
                "--name",
                "unused-name",
                "--command-id",
                "uncommitted-rename",
            ],
            &[
                "team",
                "abandon-input",
                "fixture-team",
                "--delivery",
                "delivery:unused",
                "--reason",
                "fixture",
                "--command-id",
                "abandon-name",
            ],
        ] {
            let rejected = invoke(args).await.unwrap();
            assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(diagnostic["code"], "team_target_id_required");
            assert_eq!(diagnostic["retry_safe"], false);
            assert_eq!(
                diagnostic["next_commands"][0],
                "azami team show --team='run:replacement-fixture' --operator"
            );
        }
        assert_eq!(before_a, ledger.read_run_events(&original).await.unwrap());
        assert_eq!(
            before_b,
            ledger.read_run_events(&replacement).await.unwrap()
        );

        let ended = invoke(&[
            "team",
            "close",
            "--team",
            run,
            "--command-id",
            "end-fixture",
        ])
        .await
        .unwrap();
        assert!(ended.status.success(), "{ended:?}");
        assert!(String::from_utf8_lossy(&ended.stdout).contains("end-fixture"));
        let final_status = status(&["--lang", "ja"], run).await.unwrap();
        assert!(final_status.status.success(), "{final_status:?}");
        let final_status = String::from_utf8(final_status.stdout).unwrap();
        assert!(final_status.contains(run), "{final_status}");
        assert!(final_status.contains("終了済み"), "{final_status}");
        assert!(final_status.contains("renamed-team"), "{final_status}");
        assert_eq!(
            before_b,
            ledger.read_run_events(&replacement).await.unwrap()
        );
        let missing_original_rename = invoke(&[
            "team",
            "rename",
            run,
            "--name",
            "unused-name",
            "--command-id",
            "uncommitted-rename",
        ])
        .await
        .unwrap();
        let error: serde_json::Value =
            serde_json::from_slice(&missing_original_rename.stderr).unwrap();
        assert_eq!(error["code"], "team_ended");
        let replay = invoke(&explicit_rename).await.unwrap();
        assert_eq!(renamed.stdout, replay.stdout);

        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[cfg(unix)]
    #[test]
    #[cfg(feature = "bundled-herdr")]
    fn coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes() {
        run_member_report_fixture(async || {
            member_report_contract(
                ServerFixture::new("member-commands"),
                Addition::Vacant,
                None,
            )
            .await;
        });
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    #[cfg(feature = "bundled-herdr")]
    fn coordinators_discover_send_and_read_a_private_team_message() {
        run_team_message_fixture(false);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    #[ignore = "requires a dedicated disposable PostgreSQL database"]
    fn postgres_coordinators_discover_send_and_read_a_private_team_message() {
        run_team_message_fixture(true);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn run_team_message_fixture(postgres: bool) {
        run_member_report_fixture(async move || {
            use tracing_subscriber::prelude::*;
            let database = if postgres {
                Some(azami_storage::PostgresDatabase::create().await.unwrap())
            } else {
                None
            };
            let name = if postgres {
                "team-message-pg"
            } else {
                "team-message-sqlite"
            };
            let _subscriber = postgres.then(|| {
                tracing::subscriber::set_default(
                    tracing_subscriber::registry().with(SqlExchanges::default()),
                )
            });
            member_report_contract(
                ServerFixture::with_database_url(
                    name,
                    database.as_ref().map(azami_storage::PostgresDatabase::url),
                ),
                Addition::Messages,
                None,
            )
            .await;
        });
    }

    #[cfg(unix)]
    fn run_member_report_fixture(run: impl AsyncFnOnce() + Send + 'static) {
        // The large debug future must leave room for panic unwinding.
        std::thread::Builder::new()
            .name("member-report-fixture".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(run());
            })
            .unwrap()
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
    }

    #[cfg(unix)]
    #[tokio::test]
    #[cfg(feature = "bundled-herdr")]
    async fn task_create_retry_keeps_recorded_id_if_reoffer_reservation_fails() {
        member_report_contract(
            ServerFixture::new("reoffer"),
            Addition::ReofferFailure,
            None,
        )
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    #[cfg(feature = "bundled-herdr")]
    async fn unscoped_create_reconciliation_requires_the_original_delivery() {
        member_report_contract(
            ServerFixture::new("create-reconciliation"),
            Addition::ReconcileCreate,
            None,
        )
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
    async fn postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes() {
        // The output-recovery check compares snapshots of the entire Team directory.
        let database_url =
            azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_MEMBER_REPORT_E2E_URL")
                .expect("CI must supply a dedicated Member report E2E database");
        assert_eq!(
            azami_storage::Backend::from_url(&database_url).unwrap(),
            azami_storage::Backend::Postgres
        );
        member_report_contract(
            ServerFixture::with_database_url("postgres-member-commands", Some(&database_url)),
            Addition::Vacant,
            None,
        )
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
    async fn postgres_member_cli_round_trip_budget() {
        if std::env::var_os("AZAMI_OPEN_WAIT_COST").is_some() {
            postgres_member_cli_round_trip_fixture("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL", 0, false)
                .await;
            return;
        }
        for (database, additional_teams, keep_active) in [
            ("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL", 0, false),
            ("AZAMI_TEST_POSTGRES_ROUND_TRIPS_MANY_TEAMS_URL", 9, false),
            ("AZAMI_TEST_POSTGRES_ROUND_TRIPS_ACTIVE_TEAMS_URL", 2, true),
        ] {
            postgres_member_cli_round_trip_fixture(database, additional_teams, keep_active).await;
        }
    }

    #[cfg(unix)]
    async fn postgres_member_cli_round_trip_fixture(
        database_url: &str,
        additional_teams: u8,
        keep_active: bool,
    ) {
        use tracing_subscriber::prelude::*;

        let sql = SqlExchanges::default();
        let subscriber = tracing_subscriber::registry().with(sql.clone());
        // The server and its request tasks share this test's current-thread runtime.
        let _subscriber = tracing::subscriber::set_default(subscriber);
        member_report_contract(
            ServerFixture::with_database_url("postgres-round-trips", Some(database_url)),
            Addition::Count {
                additional_teams,
                keep_active,
            },
            None,
        )
        .await;
        if std::env::var_os("AZAMI_OPEN_WAIT_COST").is_none() {
            sql.check(keep_active, additional_teams == 9);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_new_ledger_connections_bind_once() {
        use tracing::Instrument as _;
        use tracing_subscriber::prelude::*;

        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        let sql = SqlExchanges::default();
        let subscriber = tracing_subscriber::registry().with(sql.clone());
        let _subscriber = tracing::subscriber::set_default(subscriber);

        // Each new pool's initial checkout opens a distinct physical connection.
        for _ in 0..2 {
            sql.start("connect");
            let storage = azami_storage::Storage::connect(&url)
                .instrument(tracing::info_span!("ledger_api"))
                .await
                .unwrap();
            assert!(storage.is_reachable().await);
        }

        let counts = sql.0.lock().unwrap();
        let binds = counts
            .iter()
            .map(|count| count.connection_binds)
            .collect::<Vec<_>>();
        assert_eq!(binds, [1, 1]);
    }

    #[cfg(unix)]
    #[derive(Clone, Default)]
    struct SqlExchanges(std::sync::Arc<std::sync::Mutex<Vec<CommandSql>>>);

    #[cfg(unix)]
    struct CommandSql {
        command: String,
        rpcs: usize,
        decoded_rows: u64,
        worker_name_lookups: usize,
        window_notice_reads: usize,
        connection_binds: usize,
        entry: SqlPhaseCounts,
        body: SqlPhaseCounts,
    }

    #[cfg(unix)]
    #[derive(Default)]
    struct SqlPhaseCounts {
        statements: usize,
        history_ranges: usize,
        nonempty_history_ranges: usize,
        single_event_history_ranges: usize,
        direct_report_inserts: usize,
        commits: usize,
        rollbacks: usize,
    }

    #[cfg(unix)]
    impl SqlPhaseCounts {
        fn successful_exchanges(&self) -> usize {
            assert_eq!(self.rollbacks, 0);
            // The PostgreSQL driver queues BEGIN outside the SQLx query logger.
            // On this successful path, each logged COMMIT had one BEGIN.
            self.statements + 2 * self.commits
        }
    }

    #[cfg(unix)]
    impl SqlExchanges {
        fn start(&self, command: &str) {
            self.0.lock().unwrap().push(CommandSql {
                command: command.into(),
                rpcs: 0,
                decoded_rows: 0,
                worker_name_lookups: 0,
                window_notice_reads: 0,
                connection_binds: 0,
                entry: SqlPhaseCounts::default(),
                body: SqlPhaseCounts::default(),
            });
        }

        fn check(&self, keep_active: bool, warm_task_write: bool) {
            let counts = self.0.lock().unwrap();
            let mut budgets = vec![
                // Prepare resolves the named Team's visible sequence before reading its suffix.
                ("task create", 19, 2),
                // A warm Prepare needs 5 exchanges. Execute needs 12, including
                // the direct Report insert and one reusable admission history read.
                ("task write", 13, 2),
                // A named Team resolves its visible sequence before reading the new Result.
                ("task read", 11, 4),
                ("task list", 7, 2),
                ("member show", 7, 3),
                ("team show", 5, 2),
                ("team show --operator", 1, 1),
                ("task wait", 12, 5),
            ];
            if keep_active {
                // Name lookup and any indexed history ranges are checked separately.
                budgets[4] = ("member show", 11, 5);
                budgets.push(("task wait with continuation", 14, 6));
                budgets.extend([
                    ("wait one empty", 7, 3),
                    ("wait one Result", 12, 5),
                    ("wait eight empty", 7, 3),
                    ("wait eight, last Result", 12, 5),
                ]);
                if std::env::var_os("AZAMI_WAIT_BATCH_BASELINE_BIN").is_some() {
                    budgets.extend([
                        ("old wait one empty", 9, 3),
                        ("old wait one Result", 12, 4),
                        ("old wait eight empty", 23, 10),
                        ("old wait eight, last Result", 26, 11),
                    ]);
                }
            }
            assert_eq!(counts.len(), budgets.len());
            let mut actual = Vec::with_capacity(budgets.len());
            for (count, (command, _, _)) in counts.iter().zip(budgets.iter().copied()) {
                assert_eq!(count.command, command);
                let entry = count.entry.successful_exchanges();
                let body = count.body.successful_exchanges();
                let actual_statements =
                    count.entry.statements + count.body.statements - count.connection_binds;
                let actual_commits = count.entry.commits + count.body.commits;
                eprintln!(
                    "{command}: {entry} entry + {body} body; BEGIN/statement/COMMIT = [{actual_commits}, {actual_statements}, {actual_commits}]"
                );
                assert_eq!(
                    entry + body,
                    actual_statements + count.connection_binds + 2 * actual_commits
                );
                let name_lookups = usize::from(matches!(
                    command,
                    "member show" | "team show" | "team show --operator"
                ));
                assert_eq!(count.worker_name_lookups, name_lookups, "{command}");
                // Team status reads notice evidence in the same authorized snapshot.
                let notice_reads =
                    usize::from(matches!(command, "team show" | "team show --operator"));
                assert_eq!(count.window_notice_reads, notice_reads, "{command}");
                let history_refreshes = if command == "task write" {
                    // Execute reuses its admission history, and records the direct Report.
                    assert_eq!(count.body.history_ranges, 1, "{command}");
                    assert_eq!(count.body.direct_report_inserts, 1, "{command}");
                    // Prepare reads the named Team suffix only when recovery has not cached it.
                    assert!(count.entry.history_ranges <= 1, "{command}");
                    if warm_task_write {
                        assert_eq!(count.entry.history_ranges, 0, "{command}: warmed Prepare");
                    }
                    assert_eq!(
                        count.entry.history_ranges, count.entry.nonempty_history_ranges,
                        "{command}"
                    );
                    assert_eq!(entry, 5 + count.entry.history_ranges, "{command}");
                    assert_eq!(body, 12, "{command}");
                    count.entry.history_ranges
                } else if keep_active && command == "member show" {
                    // An exact cached snapshot skips its range entirely. A cold
                    // Prepare can load one required range and one one-Event suffix.
                    let prepare = count.entry.history_ranges;
                    let execute = count.body.history_ranges;
                    assert_eq!(
                        prepare, count.entry.nonempty_history_ranges,
                        "{command}: Prepare"
                    );
                    assert!(prepare <= 2, "{command}: Prepare ranges");
                    if prepare == 2 {
                        assert!(
                            count.entry.single_event_history_ranges >= 1,
                            "{command}: Prepare suffix"
                        );
                    }
                    // Execute can see an Event committed after Prepare's snapshot.
                    assert_eq!(
                        execute, count.body.nonempty_history_ranges,
                        "{command}: Execute"
                    );
                    assert!(execute <= 1, "{command}: Execute ranges");
                    eprintln!("{command}: {prepare} Prepare and {execute} Execute history ranges");
                    prepare + execute
                } else {
                    0
                };
                actual.push((
                    count.command.as_str(),
                    actual_statements - name_lookups - notice_reads - history_refreshes,
                    actual_commits,
                ));
            }
            assert_eq!(actual, budgets);
        }
    }

    #[cfg(unix)]
    impl<S> tracing_subscriber::Layer<S> for SqlExchanges
    where
        S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
    {
        fn on_new_span(
            &self,
            attrs: &tracing::span::Attributes<'_>,
            id: &tracing::Id,
            ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if attrs.metadata().name() != "ledger_api" {
                return;
            }
            let mut fields = SqlFields::default();
            attrs.record(&mut fields);
            if !fields.worker_heartbeat {
                if let Some(count) = self.0.lock().unwrap().last_mut()
                    && std::env::var_os("AZAMI_OPEN_WAIT_COST").is_some()
                {
                    count.rpcs += 1;
                }
                ctx.span(id)
                    .unwrap()
                    .extensions_mut()
                    .insert(CommandRequest {
                        entry: fields.command_entry,
                    });
            }
        }

        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if event.metadata().target() != "sqlx::query" {
                return;
            }
            let Some(mut scope) = ctx.event_scope(event) else {
                return;
            };
            let mut member_auth = false;
            let Some(request_entry) = scope.find_map(|span| {
                member_auth |= span.name() == "member_entry_auth";
                span.extensions()
                    .get::<CommandRequest>()
                    .map(|request| request.entry)
            }) else {
                return;
            };
            let mut fields = SqlFields::default();
            event.record(&mut fields);
            if let Some(kind) = fields.statement
                && let Some(command) = self.0.lock().unwrap().last_mut()
            {
                if fields.history_range {
                    command.decoded_rows += fields.rows;
                }
                if fields.worker_name_lookup {
                    command.worker_name_lookups += 1;
                }
                if fields.connection_bind {
                    command.connection_binds += 1;
                }
                if fields.window_notice_read {
                    command.window_notice_reads += 1;
                }
                let counts = if request_entry || member_auth {
                    &mut command.entry
                } else {
                    &mut command.body
                };
                if fields.history_range {
                    counts.history_ranges += 1;
                    if fields.rows > 0 {
                        counts.nonempty_history_ranges += 1;
                        if fields.rows == 1 {
                            counts.single_event_history_ranges += 1;
                        }
                    }
                }
                if fields.direct_report_insert {
                    counts.direct_report_inserts += 1;
                }
                match kind {
                    Statement::Commit => counts.commits += 1,
                    Statement::Rollback => counts.rollbacks += 1,
                    Statement::Other => counts.statements += 1,
                }
            }
        }
    }

    #[cfg(unix)]
    struct CommandRequest {
        entry: bool,
    }

    #[cfg(unix)]
    enum Statement {
        Commit,
        Rollback,
        Other,
    }

    #[cfg(unix)]
    #[derive(Default)]
    struct SqlFields {
        worker_heartbeat: bool,
        command_entry: bool,
        statement: Option<Statement>,
        rows: u64,
        history_range: bool,
        direct_report_insert: bool,
        worker_name_lookup: bool,
        window_notice_read: bool,
        connection_bind: bool,
    }

    #[cfg(unix)]
    impl tracing::field::Visit for SqlFields {
        fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}

        fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
            match field.name() {
                "worker_heartbeat" => self.worker_heartbeat = value,
                "command_entry" => self.command_entry = value,
                _ => {}
            }
        }

        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            if field.name() == "rows_returned" {
                self.rows = value;
            }
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "db.statement" {
                self.connection_bind = value
                    .trim_start()
                    .starts_with("/* Bind the new Ledger connection to its verified target. */");
                self.worker_name_lookup = value
                    .trim_start()
                    .starts_with("SELECT node_id, display_name FROM azami_worker_registrations");
                self.window_notice_read = value.trim_start().starts_with("WITH notices AS (")
                    && value.contains("FROM azami_pending_window_notices");
                self.history_range = value.contains("FROM azami_ledger_events")
                    && value.contains("AND sequence >= $2 AND sequence <= $3");
                self.direct_report_insert = value
                    .trim_start()
                    .starts_with("INSERT INTO azami_direct_deliveries")
                    && value.contains("'report'");
            }
            if field.name() == "summary" {
                self.statement = Some(match value.split_whitespace().next() {
                    Some("COMMIT") => Statement::Commit,
                    Some("ROLLBACK") => Statement::Rollback,
                    _ => Statement::Other,
                });
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    #[cfg(feature = "bundled-herdr")]
    async fn member_add_rejects_legacy_intent_without_duplicate_members() {
        member_report_contract(
            ServerFixture::new("legacy-member-add"),
            Addition::Legacy,
            None,
        )
        .await;
    }

    #[cfg(unix)]
    #[test]
    #[cfg(feature = "bundled-herdr")]
    fn coordinator_creates_four_roles_while_work_is_active() {
        run_member_report_fixture(async || {
            member_report_contract(
                ServerFixture::new("stage-b-member-add"),
                Addition::New,
                None,
            )
            .await;
        });
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
    async fn postgres_coordinator_retries_role_additions() {
        let database_url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_STAGE_B_URL")
            .expect("CI must supply a separate database for testing Role additions");
        member_report_contract(
            ServerFixture::with_database_url("postgres-stage-b-roles", Some(&database_url)),
            Addition::New,
            None,
        )
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires an older CLI without Role creation in AZAMI_TEST_STAGE_B_PREVIOUS_CLI"]
    async fn previous_cli_reads_team_after_role_additions() {
        let executable = std::env::var_os("AZAMI_TEST_STAGE_B_PREVIOUS_CLI").expect(
            "supply the older CLI built from the revision in the Role addition review record",
        );
        let executable = std::path::Path::new(&executable);
        assert!(executable.is_absolute() && executable.is_file());
        let fixture = ServerFixture::new("stage-b-previous-cli");
        let help = fixture
            .directory
            .azami_at(executable)
            .args(["--lang", "en", "member", "add", "--help"])
            .output()
            .unwrap();
        assert!(help.status.success(), "{help:?}");
        assert!(!String::from_utf8_lossy(&help.stdout).contains("--new-role"));
        member_report_contract(fixture, Addition::New, Some(executable)).await;
    }

    #[cfg(unix)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Addition {
        Messages,
        Vacant,
        Legacy,
        New,
        ReconcileCreate,
        Count {
            additional_teams: u8,
            keep_active: bool,
        },
        ReofferFailure,
    }

    #[cfg(unix)]
    struct FixtureHeartbeat {
        stop: tokio::sync::oneshot::Sender<()>,
        task: JoinHandle<()>,
    }

    #[cfg(unix)]
    impl FixtureHeartbeat {
        fn start(worker: &azami_client::ConnectedWorker) -> Self {
            let worker = worker.clone();
            let (stop, mut stopping) = tokio::sync::oneshot::channel();
            let task = tokio::spawn(async move {
                let mut ticks = tokio::time::interval(Duration::from_secs(1));
                loop {
                    tokio::select! {
                        _ = &mut stopping => return,
                        _ = ticks.tick() => worker.heartbeat().await.expect("fixture Worker heartbeat"),
                    }
                }
            });
            Self { stop, task }
        }

        async fn finish(self) {
            let _ = self.stop.send(());
            self.task.await.unwrap();
        }
    }

    #[cfg(unix)]
    #[derive(Clone)]
    struct MessageFixtureHost {
        path: PathBuf,
        fail_first_socket: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    #[cfg(unix)]
    impl MessageFixtureHost {
        const NATIVE_ID: &str = "e7393f7a-5df7-4984-a32e-5e805aa92377";

        fn session(name: &str) -> azami_plugin::SessionId {
            azami_plugin::SessionId(format!(r#"["fixture","codex","{name}-session"]"#))
        }

        fn identity() -> azami_plugin::worker::NativeSessionIdentity {
            azami_plugin::worker::NativeSessionIdentity {
                target: azami_plugin::TargetId("work-a-pane".into()),
                binding: Self::session("work-a"),
                agent_label: "claude".into(),
                id: Self::NATIVE_ID.into(),
            }
        }
    }

    #[cfg(unix)]
    impl azami_plugin::WorkerHost for MessageFixtureHost {
        fn observe(
            &self,
        ) -> azami_plugin::HostFuture<
            '_,
            Result<azami_plugin::ObservationSubscription, azami_plugin::HostUnavailable>,
        > {
            let panes = ["work-a", "work-b"]
                .into_iter()
                .map(|name| azami_plugin::PaneObservation {
                    target: azami_plugin::TargetId(format!("{name}-pane")),
                    label: Some(name.into()),
                    window_id: None,
                    workspace_id: None,
                    session: Some(azami_plugin::SessionObservation {
                        window_rebind_verified: false,
                        id: Self::session(name),
                        agent_label: Some("claude".into()),
                        activity: None,
                    }),
                })
                .collect();
            Box::pin(std::future::ready(Ok(
                azami_plugin::ObservationSubscription {
                    initial: azami_plugin::ObservationSnapshot { panes },
                    updates: Box::new(MessageFixtureUpdates),
                },
            )))
        }

        fn native_sessions(
            &self,
        ) -> azami_plugin::HostFuture<
            '_,
            Result<Vec<azami_plugin::worker::NativeSessionIdentity>, azami_plugin::HostUnavailable>,
        > {
            Box::pin(std::future::ready(Ok(vec![Self::identity()])))
        }

        fn native_socket<'a>(
            &'a self,
            _: &'a azami_plugin::TargetId,
        ) -> azami_plugin::HostFuture<
            'a,
            Result<Option<azami_plugin::worker::NativeSocket>, azami_plugin::HostUnavailable>,
        > {
            if self
                .fail_first_socket
                .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                return Box::pin(std::future::ready(Ok(None)));
            }
            Box::pin(std::future::ready(Ok(Some(
                azami_plugin::worker::NativeSocket {
                    path: self.path.clone(),
                    process_id: std::process::id(),
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    process_generation: std::num::NonZeroU64::MIN,
                    #[cfg(target_os = "macos")]
                    identity: Self::identity(),
                },
            ))))
        }

        fn submit<'a>(
            &'a self,
            _: azami_plugin::Submission<'a>,
        ) -> azami_plugin::HostFuture<'a, azami_plugin::SubmissionOutcome> {
            panic!("Message notices may not use terminal input")
        }
    }

    #[cfg(unix)]
    struct MessageFixtureUpdates;

    #[cfg(unix)]
    impl azami_plugin::ObservationUpdates for MessageFixtureUpdates {
        fn qualified_foreground_process(
            &self,
            _: &azami_plugin::TargetId,
        ) -> Option<(u32, std::num::NonZeroU64)> {
            Some((std::process::id(), std::num::NonZeroU64::MIN))
        }

        fn next(
            &mut self,
        ) -> azami_plugin::HostFuture<
            '_,
            Result<azami_plugin::ObservationChange, azami_plugin::ContinuityLost>,
        > {
            Box::pin(std::future::pending())
        }
    }

    // Read-only operations and follow-on creation cannot mutate source Run facts.
    // Existing cancellation notices may independently progress on the Worker stream.
    #[cfg(unix)]
    fn assert_only_existing_notice_progress(
        before: &[azami_storage::LedgerEvent],
        after: &[azami_storage::LedgerEvent],
    ) {
        use azami_formation::RunTransition;
        assert!(after.len() >= before.len(), "source history was removed");
        assert_eq!(
            &after[..before.len()],
            before,
            "source history was rewritten"
        );
        let notices: Vec<_> = before
            .iter()
            .filter_map(|row| match &row.entry.event.transition {
                RunTransition::RegisterCancellationNotice { delivery, .. }
                | RunTransition::RegisterMessageNotice { delivery, .. } => Some(delivery),
                _ => None,
            })
            .collect();
        for row in &after[before.len()..] {
            let delivery = match &row.entry.event.transition {
                RunTransition::ReserveFencedDeliveryOffer { delivery, .. }
                | RunTransition::BindDeliverySession { delivery, .. }
                | RunTransition::AdmitDeliveryInput { delivery, .. }
                | RunTransition::DeferDelivery { delivery, .. }
                | RunTransition::ConfirmDeliveryNoInput { delivery, .. }
                | RunTransition::RecordDeliveryReceipt { delivery, .. } => delivery,
                _ => panic!("unexpected source Run mutation: {row:?}"),
            };
            assert!(
                notices.contains(&delivery),
                "unrelated Delivery changed: {row:?}"
            );
        }
    }

    #[cfg(unix)]
    async fn member_report_contract(
        fixture: ServerFixture,
        addition: Addition,
        previous_cli: Option<&std::path::Path>,
    ) {
        use std::{
            collections::VecDeque,
            io::Write as _,
            process::Stdio,
            sync::{
                Arc, Mutex,
                atomic::{AtomicBool, Ordering},
            },
        };

        use azami_client::{
            BindDeliverySessionRequest, DeliveryDeferralReason, DeliveryReceipt,
            ObservationSnapshot, ObservedPane, ObservedSession, ReceiptSource, ReceiptStage,
            RecordDeliveryReceiptRequest, ReportDeliveryDeferralRequest, WorkerObservationReport,
        };
        use tokio::{
            io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
            net::{TcpListener as AsyncTcpListener, UnixListener},
        };

        let _ = tracing_subscriber::fmt()
            .with_test_writer()
            .with_max_level(tracing::Level::WARN)
            .try_init();

        fixture.directory.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 1200\n",
                fixture.origin
            ),
        );
        let mut definition = "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".to_owned();
        if addition != Addition::New {
            for id in 1..=4 {
                definition.push_str(&format!("[[roles]]\nid = 'helper-{id}'\n"));
            }
        }
        fixture.directory.write("formation.toml", &definition);
        let started = std::time::Instant::now();
        let server = fixture.start().await;
        let ready = started.elapsed();
        let operator = Client::new(
            &fixture.origin,
            4_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let grant = operator.grant_worker_pairing().await.unwrap();
        let enrollment_started = started.elapsed();
        let enrollment = Client::enroll_worker(&fixture.origin, 4_000, grant.pairing_input)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "Worker enrollment failed: {error:?} (server ready at {ready:?}, enrollment started at {enrollment_started:?}, failed at {:?})",
                    started.elapsed(),
                )
            });
        let worker_client = Client::new(
            &fixture.origin,
            4_000,
            Credential::Worker(enrollment.credential.clone()),
        )
        .unwrap()
        .with_delivery_offers();
        let worker = worker_client
            .connect_input_worker(report(), true)
            .await
            .unwrap();
        let heartbeat = FixtureHeartbeat::start(&worker);
        let target = azami_config::CredentialTarget::new(
            &fixture.origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        azami_config::CredentialStore::new(
            Some(fixture.directory.0.join("data/azami/credentials")),
            azami_config::OsKeyring,
        )
        .save_enrollment(&target, Ok(enrollment.credential.clone()))
        .unwrap();

        let recipient_data = fixture.directory.0.join("recipient-data");
        let panes = || {
            ["lead", "review", "work-a", "work-b", "work-c", "work-d"]
                .into_iter()
                .filter(|name| addition != Addition::Messages || ["lead", "review"].contains(name))
                .map(|name| ObservedPane {
                    pane_id: format!("{name}-pane"),
                    label: Some(name.into()),
                    session: ObservedSession {
                        session_id: format!(r#"["fixture","codex","{name}-session"]"#),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
                .collect()
        };
        worker
            .report_observations(
                1,
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: panes(),
                    ..Default::default()
                })),
            )
            .await
            .unwrap();

        // Keep Unix socket paths short even when the runner's temporary path is long.
        let socket_directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = socket_directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        enum SnapshotReply {
            Pause(
                tokio::sync::oneshot::Sender<()>,
                tokio::sync::oneshot::Receiver<()>,
            ),
            Reply,
            Replaced,
            Unavailable,
            WaitForDisconnect,
            WaitForInterrupt(tokio::sync::oneshot::Sender<()>),
        }
        let snapshot_replies = Arc::new(Mutex::new(VecDeque::<SnapshotReply>::new()));
        let fixture_replies = Arc::clone(&snapshot_replies);
        let replacement_active = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let fixture_replacement = Arc::clone(&replacement_active);
        let herdr = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let snapshot_replies = Arc::clone(&fixture_replies);
                let replacement_active = Arc::clone(&fixture_replacement);
                tokio::spawn(async move {
                    let mut stream = BufReader::new(stream);
                    let mut request = String::new();
                    stream.read_line(&mut request).await.unwrap();
                    let response = if request.contains("events.subscribe") {
                        r#"{"id":"observations","result":{"type":"subscription_started"}}"#
                    } else {
                        assert!(request.contains("session.snapshot"), "{request}");
                        let reply = snapshot_replies.lock().unwrap().pop_front();
                        let reply = if let Some(SnapshotReply::Pause(reached, resume)) = reply {
                            reached.send(()).unwrap();
                            resume.await.unwrap();
                            Some(SnapshotReply::Replaced)
                        } else {
                            reply
                        };
                        if let Some(SnapshotReply::WaitForInterrupt(reached)) = reply {
                            reached.send(()).unwrap();
                            request.clear();
                            let _ = stream.read_line(&mut request).await;
                            return;
                        }
                        if matches!(reply, Some(SnapshotReply::WaitForDisconnect)) {
                            request.clear();
                            let _ = stream.read_line(&mut request).await;
                            return;
                        }
                        if matches!(reply, Some(SnapshotReply::Unavailable)) {
                            return;
                        }
                        if matches!(reply, Some(SnapshotReply::Replaced)) {
                            stream.get_mut().write_all(b"{\"id\":\"snapshot\",\"result\":{\"type\":\"session_snapshot\",\"snapshot\":{\"panes\":[{\"pane_id\":\"lead-pane\",\"agent_session\":{\"source\":\"fixture\",\"agent\":\"codex\",\"kind\":\"id\",\"value\":\"replacement-session\"}}]}}}\n").await.unwrap();
                            return;
                        }
                        r#"{"id":"snapshot","result":{"type":"session_snapshot","snapshot":{"panes":[{"pane_id":"lead-pane","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"lead-session"}},{"pane_id":"review-pane","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"review-session"}},{"pane_id":"work-a-pane","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"work-a-session"}},{"pane_id":"work-b-pane","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"work-b-session"}},{"pane_id":"work-c-pane","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"work-c-session"}},{"pane_id":"work-d-pane","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"work-d-session"}}]}}}"#
                    };
                    let response = if replacement_active.load(std::sync::atomic::Ordering::SeqCst) {
                        response.replace("lead-session", "replacement-session")
                    } else {
                        response.to_string()
                    };
                    let response = format!("{response}\n");
                    if stream
                        .get_mut()
                        .write_all(response.as_bytes())
                        .await
                        .is_err()
                    {
                        return;
                    }
                    request.clear();
                    let _ = stream.read_line(&mut request).await;
                });
            }
        });

        let invoke_with_format =
            |pane: &str, prefix: &[&str], args: &[&str], body: Option<&str>| {
                let mut command = fixture.directory.azami();
                if addition == Addition::Messages && ["work-a-pane", "work-b-pane"].contains(&pane)
                {
                    command.env("XDG_DATA_HOME", &recipient_data);
                }
                command
                    .env(azami_config::CLIENT_TOKEN_ENV, OPERATOR)
                    .env("HERDR_PANE_ID", pane)
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .args(prefix)
                    .args(args)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                let body = body.map(str::to_owned);
                tokio::task::spawn_blocking(move || {
                    if let Some(body) = body {
                        let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
                        child
                            .stdin
                            .take()
                            .unwrap()
                            .write_all(body.as_bytes())
                            .unwrap();
                        child.wait_with_output().unwrap()
                    } else {
                        command.output().unwrap()
                    }
                })
            };
        let invoke = |pane: &str, args: &[&str], body: Option<&str>| {
            invoke_with_format(pane, &["--json"], args, body)
        };
        let invoke_seated = |pane: &str, args: &[&str]| {
            let mut command = fixture.directory.azami();
            if addition == Addition::Messages && ["work-a-pane", "work-b-pane"].contains(&pane) {
                command.env("XDG_DATA_HOME", &recipient_data);
            }
            command
                .env("HERDR_PANE_ID", pane)
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .arg("--json")
                .args(args);
            tokio::task::spawn_blocking(move || command.output().unwrap())
        };
        let read_from_previous_cli =
            async |executable: &std::path::Path, pane: &str, args: &[&str]| {
                let mut command = fixture.directory.azami_at(executable);
                command
                    .env("HERDR_PANE_ID", pane)
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .arg("--json")
                    .args(args);
                let output = tokio::task::spawn_blocking(move || command.output().unwrap())
                    .await
                    .unwrap();
                assert!(output.status.success(), "{args:?}: {output:?}");
                serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
            };
        // Seed the Teams for the unrelated Task and Message tests through the
        // existing RPC. The Picker and CLI create tests cover the new notice.
        let seed = async |command: &str, seats: [(&str, &str, &str); 2]| {
            let view = operator
                .read_picker_view(azami_client::ReadPickerViewRequest::default())
                .await
                .unwrap();
            let initial_seats = seats
                .into_iter()
                .map(|(role, member, label)| {
                    let (entry, pane) = view
                        .panes
                        .iter()
                        .filter_map(|entry| {
                            let pane = entry.pane.as_option()?;
                            (pane.label.as_deref() == Some(label)).then_some((entry, pane))
                        })
                        .next()
                        .unwrap();
                    azami_client::SeatAdd {
                        role_id: role.into(),
                        member_id: member.into(),
                        target: azami_client::SeatTarget {
                            node_id: entry.node_id.clone(),
                            pane_id: pane.pane_id.clone(),
                            session_id: pane.session.as_option().unwrap().session_id.clone(),
                            binding_revision: entry.binding_revision.clone().unwrap(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }
                })
                .collect();
            operator
                .start_run(azami_client::StartRunRequest {
                    command_id: command.into(),
                    team_name: command.into(),
                    formation_toml: definition.clone(),
                    initial_seats,
                    ..Default::default()
                })
                .await
                .unwrap()
        };
        seed(
            "member-cli",
            [("lead", "leader", "lead"), ("review", "reviewer", "review")],
        )
        .await;
        let run = "run:member-cli";
        if addition == Addition::Messages {
            let args = ["member", "list", "--team", run];
            let output = invoke("review-pane", &args, None).await.unwrap();
            assert!(output.status.success(), "{output:?}");
            let output: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                output,
                serde_json::json!({
                    "result": {"contexts": [{
                        "team_id": run,
                        "message_recipient_ids": ["leader"],
                        "message_recipients": [{"member_id": "leader", "role_id": "lead", "window_label": "lead"}]
                    }]}
                })
            );
            let terminal = invoke_with_format("review-pane", &["--lang", "ja"], &args, None)
                .await
                .unwrap();
            assert!(terminal.status.success(), "{terminal:?}");
            assert_eq!(
                String::from_utf8(terminal.stdout).unwrap(),
                format!("メッセージの宛先（Member | 役 | 窓） | {run}\nleader | lead | lead\n")
            );
            let foreign = invoke(
                "review-pane",
                &["member", "list", "--team", "run:other"],
                None,
            )
            .await
            .unwrap();
            assert!(!foreign.status.success(), "{foreign:?}");
            assert!(foreign.stdout.is_empty(), "{foreign:?}");
            let missing = [
                "message",
                "write",
                "member",
                "--team",
                run,
                "--member",
                "missing-peer",
            ];
            let next = format!("azami member list --team='{run}'");
            let rejection = invoke("review-pane", &missing, Some("Fixture message"))
                .await
                .unwrap();
            assert_eq!(rejection.status.code(), Some(5), "{rejection:?}");
            assert!(rejection.stdout.is_empty(), "{rejection:?}");
            let rejection: serde_json::Value = serde_json::from_slice(&rejection.stderr).unwrap();
            assert_eq!(rejection["code"], "message_destination_unavailable");
            assert_eq!(rejection["next_commands"], serde_json::json!([next]));
            let rejection = invoke_with_format(
                "review-pane",
                &["--lang", "ja"],
                &missing,
                Some("Fixture message"),
            )
            .await
            .unwrap();
            assert_eq!(rejection.status.code(), Some(5), "{rejection:?}");
            let text = String::from_utf8(rejection.stderr).unwrap();
            let next_line = format!("next: {next}");
            assert_eq!(text.lines().filter(|line| *line == next_line).count(), 1);
            assert!(!text.contains("missing-peer"), "{text}");
            let (language, language_flag, recorded_label) =
                if fixture.database_url.starts_with("postgres") {
                    (
                        azami_cli::Language::Japanese,
                        "ja",
                        "メッセージを記録しました",
                    )
                } else {
                    (azami_cli::Language::English, "en", "Recorded Message")
                };
            let grant = operator.grant_worker_pairing().await.unwrap();
            let recipient = Client::enroll_worker(&fixture.origin, 4_000, grant.pairing_input)
                .await
                .unwrap();
            assert_ne!(recipient.node_id, enrollment.node_id);
            azami_config::CredentialStore::new(
                Some(recipient_data.join("azami/credentials")),
                azami_config::OsKeyring,
            )
            .save_enrollment(&target, Ok(recipient.credential.clone()))
            .unwrap();
            let recipient_client = Client::new(
                &fixture.origin,
                4_000,
                Credential::Worker(recipient.credential.clone()),
            )
            .unwrap()
            .with_delivery_offers();
            let target_worker = recipient_client
                .connect_input_worker(report(), true)
                .await
                .unwrap();
            target_worker
                .report_observations(
                    1,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes: ["work-a", "work-b"]
                            .into_iter()
                            .map(|name| ObservedPane {
                                pane_id: format!("{name}-pane"),
                                label: Some(name.into()),
                                session: ObservedSession {
                                    session_id: MessageFixtureHost::session(name).0,
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            })
                            .collect(),
                        ..Default::default()
                    })),
                )
                .await
                .unwrap();
            let target = "run:message-target";
            seed(
                "message-target",
                [
                    ("lead", "target-lead", "work-a"),
                    ("review", "target-reviewer", "work-b"),
                ],
            )
            .await;
            for (format, reason, guidance) in [
                (
                    &["--json"][..],
                    "Only coordinators can send Messages to another Team.",
                    "Ask your own Team's coordinator to relay your Message.",
                ),
                (
                    &["--lang", "ja"][..],
                    "別の Team に直接送信できるのはコーディネーターだけです。",
                    "自分の Team のコーディネーターにメッセージの転送を頼んでください。",
                ),
            ] {
                let rejection = |target| async move {
                    let output = invoke_with_format(
                        "review-pane",
                        format,
                        &["message", "write", target, "--team", run],
                        Some("Fixture message"),
                    )
                    .await
                    .unwrap();
                    assert_eq!(output.status.code(), Some(5), "{output:?}");
                    assert!(output.stdout.is_empty(), "{output:?}");
                    String::from_utf8(output.stderr).unwrap()
                };
                let hidden = rejection(target).await;
                for destination in ["run:missing-target", "message-target", "missing-target"] {
                    assert_eq!(hidden, rejection(destination).await);
                }
                let next = format!("azami message write coordinator --team='{run}'");
                if format == ["--json"] {
                    let diagnostic: serde_json::Value = serde_json::from_str(&hidden).unwrap();
                    assert_eq!(
                        diagnostic["code"],
                        "message_cross_team_coordinator_required"
                    );
                    assert_eq!(diagnostic["retry_safe"], false);
                    assert_eq!(diagnostic["next_commands"], serde_json::json!([next]));
                } else {
                    assert!(hidden.lines().any(|line| line == format!("next: {next}")));
                }
                assert!(hidden.contains(reason), "{hidden}");
                assert!(hidden.contains(guidance), "{hidden}");
                assert!(!hidden.contains("azami team list"), "{hidden}");
                assert!(!hidden.contains("message-target"), "{hidden}");
            }
            let missing = invoke(
                "lead-pane",
                &["message", "write", "run:missing-target", "--team", run],
                Some("Fixture message"),
            )
            .await
            .unwrap();
            assert_eq!(missing.status.code(), Some(5), "{missing:?}");
            assert!(missing.stdout.is_empty(), "{missing:?}");
            let missing: serde_json::Value = serde_json::from_slice(&missing.stderr).unwrap();
            assert_eq!(missing["code"], "message_destination_unavailable");
            let sql = tracing::dispatcher::get_default(|dispatcher| {
                dispatcher.downcast_ref::<SqlExchanges>().cloned()
            });
            let start_count = |command| {
                if let Some(sql) = &sql {
                    sql.start(command);
                }
            };
            let print_count = || {
                if let Some(sql) = &sql {
                    let count = sql.0.lock().unwrap().pop().unwrap();
                    println!(
                        "{}: {} SQL exchanges ({} entry, {} body)",
                        count.command,
                        count.entry.successful_exchanges() + count.body.successful_exchanges(),
                        count.entry.successful_exchanges(),
                        count.body.successful_exchanges()
                    );
                }
            };
            start_count("team list");
            let listed = invoke_seated("lead-pane", &["team", "list"]).await.unwrap();
            assert!(listed.status.success(), "{listed:?}");
            print_count();
            assert!(String::from_utf8_lossy(&listed.stdout).contains(target));
            // Change only the observation. The recorded destination seat still
            // belongs to the original session when the coordinator sends.
            target_worker
                .report_observations(
                    2,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "work-a-pane".into(),
                            session: ObservedSession {
                                session_id: "fixture-remote-session".into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    })),
                )
                .await
                .unwrap();
            const PRIVATE_TEXT: &str = "Distinct private cross-Team Message text";
            start_count("message write by name");
            let sent = invoke_with_format(
                "lead-pane",
                &["--lang", language_flag],
                &["message", "write", "message-target", "--team", "member-cli"],
                Some(PRIVATE_TEXT),
            )
            .await
            .unwrap();
            assert!(sent.status.success(), "{sent:?}");
            print_count();
            let sent = String::from_utf8(sent.stdout).unwrap();
            assert!(sent.contains(recorded_label), "{sent}");
            assert!(
                sent.contains("azami team show --operator --team 'run:message-target'"),
                "{sent}"
            );
            assert!(
                sent.contains(if language_flag == "ja" {
                    "保留中です"
                } else {
                    "Held because"
                }),
                "{sent}"
            );
            assert!(!sent.contains(PRIVATE_TEXT), "{sent}");
            let lookup_line = sent.lines().last().unwrap();
            let sent_command = lookup_line
                .strip_prefix(&format!("azami message write --team='{run}' -c '"))
                .and_then(|command| command.strip_suffix("' </dev/null"))
                .expect("successful send prints the sender's exact lookup command");
            println!("send ({language_flag}): {}", sent.trim());
            let lookup_args = [
                "message",
                "write",
                "--team",
                run,
                "--command-id",
                sent_command,
            ];
            let notice_lookup = async || {
                let held = invoke_seated("lead-pane", &lookup_args).await.unwrap();
                assert!(held.status.success(), "{held:?}");
                serde_json::from_slice::<serde_json::Value>(&held.stdout).unwrap()["result"].clone()
            };
            assert_eq!(notice_lookup().await["notice_state"], "binding_changed");
            let unreported_session = || {
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![ObservedPane {
                        pane_id: "work-a-pane".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }))
            };
            // A sequence gap leaves the earlier mismatch visible only as stale evidence.
            assert_eq!(
                target_worker
                    .report_observations(4, unreported_session())
                    .await
                    .unwrap(),
                azami_client::WorkerObservationOutcome::SnapshotRequired
            );
            assert_eq!(
                notice_lookup().await["notice_state"],
                "observation_unavailable"
            );
            target_worker
                .report_observations(5, unreported_session())
                .await
                .unwrap();
            let held = notice_lookup().await;
            assert_eq!(held["notice_state"], "observation_unavailable");
            assert_eq!(held["notice_status"], "held");
            // The commit must be recoverable without a first reservation.
            heartbeat.finish().await;
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            let server = fixture.start().await;
            let sender_after_restart = worker_client
                .connect_input_worker(report(), true)
                .await
                .unwrap();
            sender_after_restart
                .report_observations(
                    1,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes: panes(),
                        ..Default::default()
                    })),
                )
                .await
                .unwrap();
            let sender_heartbeat = FixtureHeartbeat::start(&sender_after_restart);
            let native_path = socket_directory.path().join("native.sock");
            let listener = UnixListener::bind(&native_path).unwrap();
            let host = MessageFixtureHost {
                path: native_path,
                fail_first_socket: Arc::new(AtomicBool::new(
                    !fixture.database_url.starts_with("postgres"),
                )),
            };
            let codex_retry = fixture.database_url.starts_with("postgres");
            let observation_host = Box::new(host.clone());
            let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
            let catalog = azami_worker::native_input::runtime_catalog(language).unwrap();
            let (wired, mut observed) = tokio::sync::mpsc::channel(2);
            let (stop, stopping) = tokio::sync::oneshot::channel();
            let allow_retry_input = tokio::sync::Semaphore::new(0);
            let allow_retry = &allow_retry_input;
            let proxy =
                response_loss::Proxy::preserving_backend_origin(fixture.listeners.api_address())
                    .await;
            let receiving_client = Client::new(
                &proxy.origin,
                4_000,
                Credential::Worker(recipient.credential),
            )
            .unwrap()
            .with_delivery_offers();
            let worker_task = Box::pin(async move {
                let first_store_mismatch = AtomicBool::new(codex_retry);
                Box::pin(azami_worker::run_connection_with_worker_and_receipts(
                    &receiving_client,
                    timing,
                    Some(observation_host),
                    async {
                        let _ = stopping.await;
                    },
                    async |worker, gate, offer| {
                        wired.send((worker.clone(), offer.clone())).await.unwrap();
                        if first_store_mismatch.swap(false, std::sync::atomic::Ordering::SeqCst) {
                            assert_eq!(offer.notice_attempt, 1);
                            worker.report_delivery_deferral(azami_client::ReportDeliveryDeferralRequest {
                                command_id: format!("codex-store-fixture:{}", offer.delivery_id),
                                delivery_id: offer.delivery_id,
                                reason: azami_client::DeliveryDeferralReason::NoEligibleNativeRoute.into(),
                                waiting_detail: azami_client::DeliveryWaitingDetail::CodexThreadMissing.into(),
                                notice_retry_attempt: 1,
                                ..Default::default()
                            }).await?;
                            return Ok(());
                        }
                        if offer.notice_attempt == 2 {
                            allow_retry.acquire().await.unwrap().forget();
                        }
                        azami_worker::native_input::handle_offer(
                            &host,
                            &catalog,
                            worker,
                            gate,
                            offer,
                            Duration::from_secs(3),
                        )
                        .await
                    },
                    async || std::future::pending().await,
                ))
                .await
            });
            let exercise = Box::pin(async {
                let (first_worker, first) = timeout(Duration::from_secs(8), observed.recv())
                    .await
                    .expect("durable first notice discovery")
                    .unwrap();
                let (receiving_worker, offer) = timeout(Duration::from_secs(8), observed.recv())
                    .await
                    .expect("the temporary native socket failure should be retried")
                    .unwrap();
                assert_eq!(first_worker.generation(), receiving_worker.generation());
                assert_eq!(first.delivery_id, offer.delivery_id);
                assert_eq!(first.notice_attempt, 1);
                assert_eq!(offer.notice_attempt, 2);
                let waiting = notice_lookup().await;
                if codex_retry {
                    assert_eq!(waiting["notice_state"], "retrying");
                    assert_eq!(waiting["notice_reason"], "codex_thread_missing");
                } else {
                    assert_eq!(waiting["notice_state"], "pending");
                }
                let hold_admission =
                    || proxy.hold_next("POST /azami.v1.WorkerService/BeginDeliveryInput ".into());
                let paused = hold_admission();
                allow_retry_input.add_permits(1);
                timeout(Duration::from_secs(5), paused.arrived)
                    .await
                    .unwrap()
                    .unwrap();
                receiving_worker
                    .report_observations(2, unreported_session())
                    .await
                    .unwrap();
                paused.forward.send(()).unwrap();
                let refused = timeout(Duration::from_secs(5), paused.responded)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(refused.starts_with("HTTP/1.1 400 "), "{refused}");
                receiving_worker
                    .report_observations(
                        3,
                        WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                            panes: ["work-a", "work-b"]
                                .into_iter()
                                .map(|name| ObservedPane {
                                    pane_id: format!("{name}-pane"),
                                    label: Some(name.into()),
                                    session: ObservedSession {
                                        session_id: MessageFixtureHost::session(name).0,
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                })
                                .collect(),
                            ..Default::default()
                        })),
                    )
                    .await
                    .unwrap();
                use azami_client::WorkerRetirementAction;
                let maintenance = hold_admission();
                paused.return_response.send(()).unwrap();
                timeout(Duration::from_secs(5), maintenance.arrived)
                    .await
                    .unwrap()
                    .unwrap();
                receiving_worker
                    .retire_delivery_generation("notice-retirement", WorkerRetirementAction::Pause)
                    .await
                    .unwrap();
                maintenance.forward.send(()).unwrap();
                let refused = timeout(Duration::from_secs(5), maintenance.responded)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(refused.starts_with("HTTP/1.1 400 "), "{refused}");

                let resumed = hold_admission();
                maintenance.return_response.send(()).unwrap();
                timeout(Duration::from_secs(5), resumed.arrived)
                    .await
                    .expect("the bound notice should retry the maintenance refusal")
                    .unwrap();
                receiving_worker
                    .retire_delivery_generation(
                        "notice-retirement",
                        WorkerRetirementAction::Release,
                    )
                    .await
                    .unwrap();
                resumed.forward.send(()).unwrap();
                let accepted = timeout(Duration::from_secs(5), resumed.responded)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(accepted.starts_with("HTTP/1.1 200 "), "{accepted}");
                let hold_receipt = || {
                    proxy.hold_next("POST /azami.v1.WorkerService/RecordDeliveryReceipt ".into())
                };
                let finish_receipt = async |receipt: response_loss::HeldRequest| {
                    timeout(Duration::from_secs(5), receipt.arrived)
                        .await
                        .unwrap()
                        .unwrap();
                    receipt.forward.send(()).unwrap();
                    let response = timeout(Duration::from_secs(5), receipt.responded)
                        .await
                        .unwrap()
                        .unwrap();
                    assert!(response.starts_with("HTTP/1.1 200 "), "{response}");
                    receipt.return_response.send(()).unwrap();
                };
                let receipt = hold_receipt();
                resumed.return_response.send(()).unwrap();
                assert_eq!(
                    offer.purpose.as_known(),
                    Some(azami_client::DeliveryPurpose::TeamMessage)
                );
                assert_eq!(
                    (&*offer.run_id, &*offer.member_id, &*offer.pane_id),
                    (target, "target-lead", "work-a-pane")
                );
                assert!(offer.assignment_id.is_empty());
                let message = offer.message.as_option().unwrap();
                assert!(message.body.is_empty());
                assert!(!format!("{offer:?}").contains(PRIVATE_TEXT));
                use tokio::io::AsyncReadExt as _;
                let (mut peer, _) = timeout(Duration::from_secs(5), listener.accept())
                    .await
                    .expect("Worker should submit to the native Claude socket")
                    .unwrap();
                let mut notice = Vec::new();
                timeout(Duration::from_secs(5), peer.read_to_end(&mut notice))
                    .await
                    .unwrap()
                    .unwrap();
                let native: serde_json::Value = serde_json::from_slice(&notice).unwrap();
                assert_eq!(native["session_id"], MessageFixtureHost::NATIVE_ID);
                let unknown = notice_lookup().await;
                assert_eq!(unknown["notice_state"], "input_unknown");
                assert_eq!(unknown["notice_status"], "unknown");
                let storage = azami_storage::Storage::connect(&fixture.database_url)
                    .await
                    .unwrap();
                let reopened = storage
                    .message_notice_candidates(&recipient.node_id, "later-generation")
                    .await
                    .unwrap();
                assert!(
                    reopened
                        .iter()
                        .all(|candidate| candidate.delivery.0 != offer.delivery_id)
                );
                finish_receipt(receipt).await;
                let rendered = native["message"]["content"].as_str().unwrap();
                let reference = message
                    .message_id
                    .strip_prefix("message:message-write-")
                    .and_then(|suffix| suffix.get(..8))
                    .expect("generated Message identity");
                assert_eq!(offer.short_reference, reference);
                assert_eq!(
                    rendered
                        .lines()
                        .filter(|line| *line == PRIVATE_TEXT)
                        .count(),
                    1
                );
                assert!(!rendered.contains("azami message read "));
                let body = rendered
                    .strip_prefix("<cross-session-message from-mode=\"default\">\n")
                    .and_then(|body| body.strip_suffix("\n</cross-session-message>"))
                    .unwrap();
                assert!(
                    body.lines()
                        .last()
                        .unwrap()
                        .starts_with("[azami-delivery:v3 ")
                );
                let frame = azami_message::DeliveryFrame::parse(body).unwrap();
                assert_eq!(frame.delivery_id().len(), 8);
                assert_eq!(frame.delivery_id(), frame.correlation_token());
                let denied = invoke_seated(
                    "work-b-pane",
                    &["message", "read", &message.message_id, "--team", target],
                )
                .await
                .unwrap();
                assert_eq!(denied.status.code(), Some(5), "{denied:?}");
                assert!(!String::from_utf8_lossy(&denied.stderr).contains(PRIVATE_TEXT));
                start_count("message read");
                let read = invoke_with_format(
                    "work-a-pane",
                    &["--lang", language_flag],
                    &["message", "read", &message.message_id, "--team", target],
                    None,
                )
                .await
                .unwrap();
                assert!(read.status.success(), "{read:?}");
                print_count();
                let short = invoke_seated("work-a-pane", &["message", "read", reference])
                    .await
                    .unwrap();
                assert!(short.status.success(), "{short:?}");
                let short: serde_json::Value = serde_json::from_slice(&short.stdout).unwrap();
                assert_eq!(short["result"]["messages"][0]["body"], PRIVATE_TEXT);
                let text = String::from_utf8(read.stdout).unwrap();
                assert_eq!(text, format!("{PRIVATE_TEXT}\n"));
                assert_eq!(
                    short["result"]["messages"][0]["message_id"],
                    message.message_id
                );
                assert_eq!(short["result"]["messages"][0]["recipient_team_id"], target);
                assert!(
                    rendered.contains("member-cli/leader"),
                    "notice must identify the original sender"
                );
                println!(
                    "notice ({language_flag}): {}",
                    rendered
                        .lines()
                        .filter(|line| line.contains("member-cli/leader")
                            || *line == PRIVATE_TEXT
                            || line.starts_with("[azami-delivery:"))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                println!("read ({language_flag}): {}", text.trim());
                let command = message.message_id.strip_prefix("message:").unwrap();
                assert_eq!(sent_command, command);
                let mut lookup = fixture.directory.azami();
                lookup
                    .env("HERDR_PANE_ID", "lead-pane")
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .args([
                        "--json",
                        "message",
                        "write",
                        "--team",
                        run,
                        "--command-id",
                        command,
                    ])
                    .stdin(std::fs::File::open("/dev/null").unwrap());
                start_count("message write lookup");
                let result = tokio::task::spawn_blocking(move || lookup.output().unwrap())
                    .await
                    .unwrap();
                assert!(result.status.success(), "{result:?}");
                print_count();
                let result: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
                assert_eq!(result["result"]["message_id"], message.message_id);
                assert_eq!(result["result"]["notice_state"], "received");
                assert_eq!(result["result"]["notice_status"], "delivered");
                assert_eq!(result["result"]["command_id"], command);
                let mut short_lookup = fixture.directory.azami();
                short_lookup
                    .env("HERDR_PANE_ID", "lead-pane")
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .args(["--json", "message", "write", "--team", run, "-c", reference])
                    .stdin(std::fs::File::open("/dev/null").unwrap());
                let output = tokio::task::spawn_blocking(move || short_lookup.output().unwrap())
                    .await
                    .unwrap();
                assert!(output.status.success(), "{output:?}");
                let short_result: serde_json::Value =
                    serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(short_result, result);
                let events = storage
                    .read_run_events(&azami_formation::RunId(target.into()))
                    .await
                    .unwrap();
                let mut counts = [0; 3];
                for row in events {
                    use azami_formation::RunTransition;
                    match row.entry.event.transition {
                        RunTransition::BindDeliverySession { delivery, .. }
                            if delivery.0 == offer.delivery_id =>
                        {
                            counts[0] += 1
                        }
                        RunTransition::AdmitDeliveryInput {
                            delivery,
                            admission,
                        } if delivery.0 == offer.delivery_id => {
                            assert_eq!(admission.generation, receiving_worker.generation());
                            counts[1] += 1;
                        }
                        RunTransition::RecordDeliveryReceipt { delivery, .. }
                            if delivery.0 == offer.delivery_id =>
                        {
                            counts[2] += 1
                        }
                        _ => {}
                    }
                }
                assert_eq!(counts, [1, 1, 1], "Bind, admission and Receipt counts");
                assert!(timeout(Duration::from_millis(1200), async {
                    tokio::select! {
                        _ = observed.recv() => panic!("a delivered notice was offered again"),
                        _ = listener.accept() => panic!("a delivered notice was submitted again"),
                    }
                }).await.is_err());
                const REPLY: &str = "Reply to the original Team";
                let reply = invoke_with_format(
                    "work-a-pane",
                    &["--lang", language_flag],
                    &["message", "write", run, "--team", "message-target"],
                    Some(REPLY),
                )
                .await
                .unwrap();
                assert!(reply.status.success(), "{reply:?}");
                let reply = String::from_utf8(reply.stdout).unwrap();
                assert!(reply.contains(recorded_label), "{reply}");
                let mailbox = invoke_seated("lead-pane", &["message", "read", "--team", run])
                    .await
                    .unwrap();
                assert!(mailbox.status.success(), "{mailbox:?}");
                let mailbox: serde_json::Value = serde_json::from_slice(&mailbox.stdout).unwrap();
                assert_eq!(mailbox["result"]["messages"][0]["source_team_id"], target);
                assert_eq!(mailbox["result"]["messages"][0]["body"], REPLY);
                println!("reply ({language_flag}): {}", reply.trim());
                const ANNOUNCEMENT: &str = "Scheduled maintenance fixture";
                let long_announcement = ANNOUNCEMENT.repeat(100);
                for (args, operator_sender, body) in [
                    (
                        &["message", "write", "--all", "--team", run][..],
                        false,
                        ANNOUNCEMENT,
                    ),
                    (
                        &["message", "write", "--all", "--operator"][..],
                        true,
                        long_announcement.as_str(),
                    ),
                ] {
                    if operator_sender {
                        let mut source_panes = panes();
                        let lead = source_panes
                            .iter_mut()
                            .find(|pane| pane.pane_id == "lead-pane")
                            .unwrap();
                        lead.session = ObservedSession {
                            session_id: "fixture-remote-lead".into(),
                            ..Default::default()
                        }
                        .into();
                        sender_after_restart
                            .report_observations(
                                2,
                                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                                    panes: source_panes,
                                    ..Default::default()
                                })),
                            )
                            .await
                            .unwrap();
                    }
                    let announcement_receipt = hold_receipt();
                    let output = invoke("lead-pane", args, Some(body)).await.unwrap();
                    assert!(output.status.success(), "{output:?}");
                    assert!(!String::from_utf8_lossy(&output.stdout).contains(ANNOUNCEMENT));
                    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                    assert_eq!(result["result"]["recorded"], 1);
                    let (_, offer) = timeout(Duration::from_secs(8), observed.recv())
                        .await
                        .expect("announcement reaches target Worker")
                        .unwrap();
                    assert_eq!((&*offer.run_id, &*offer.member_id), (target, "target-lead"));
                    let message = offer.message.as_option().unwrap();
                    assert!(message.announcement && message.body.is_empty());
                    assert_eq!(message.operator_sender, operator_sender);
                    let (mut peer, _) = timeout(Duration::from_secs(5), listener.accept())
                        .await
                        .expect("announcement reaches the native Claude socket")
                        .unwrap();
                    let mut notice = Vec::new();
                    timeout(Duration::from_secs(5), peer.read_to_end(&mut notice))
                        .await
                        .unwrap()
                        .unwrap();
                    let native: serde_json::Value = serde_json::from_slice(&notice).unwrap();
                    let rendered = native["message"]["content"].as_str().unwrap();
                    assert_eq!(native["session_id"], MessageFixtureHost::NATIVE_ID);
                    assert!(!rendered.contains("azami message read "));
                    assert!(rendered.contains(body));
                    assert!(!rendered.contains("Reply by Message") && !rendered.contains("返信"));
                    assert_eq!(rendered.contains("Operator"), operator_sender);
                    let mail = invoke_seated(
                        "work-a-pane",
                        &["message", "read", &message.message_id, "--team", target],
                    )
                    .await
                    .unwrap();
                    assert!(mail.status.success(), "{mail:?}");
                    let mail: serde_json::Value = serde_json::from_slice(&mail.stdout).unwrap();
                    assert_eq!(mail["result"]["messages"][0]["body"], body);
                    assert_eq!(
                        mail["result"]["messages"][0]["source_mode"] == "operator",
                        operator_sender
                    );
                    let command = result["result"]["command_id"].as_str().unwrap();
                    let reference = azami_formation::ShortReference::from_message_id(&format!(
                        "message:{command}"
                    ))
                    .unwrap()
                    .to_string();
                    let mut lookup = vec!["message", "write", "-c", &reference];
                    if operator_sender {
                        lookup.push("--operator");
                    } else {
                        lookup.extend(["--team", run]);
                    }
                    let short = invoke("lead-pane", &lookup, None).await.unwrap();
                    assert!(short.status.success(), "{short:?}");
                    let short: serde_json::Value = serde_json::from_slice(&short.stdout).unwrap();
                    assert_eq!(short["result"]["command_id"], command);
                    assert_eq!(short["result"]["recorded"], 1);
                    assert_eq!(
                        short["result"]["lookup_command"],
                        result["result"]["lookup_command"]
                    );

                    let assert_operator_receipt = |result: &serde_json::Value, received| {
                        assert_eq!(result["recorded"], 1);
                        assert_eq!(result["skipped_unseated_teams"], serde_json::json!([run]));
                        let [row] = result["recipients"].as_array().unwrap().as_slice() else {
                            panic!("expected only the active recipient: {result}");
                        };
                        assert_eq!(row["team_id"], target);
                        let (code, status, stage) = if received {
                            ("received", "delivered", "handed_off")
                        } else {
                            ("pending", "pending", "waiting")
                        };
                        assert_eq!(row["notice_state"], code);
                        assert_eq!(row["notice_status"], status);
                        assert_eq!(row["delivery_stage"], stage);
                        assert!(result.get("notice_next").is_none());
                    };
                    if operator_sender {
                        assert_operator_receipt(&result["result"], false);
                    }
                    finish_receipt(announcement_receipt).await;
                    if operator_sender {
                        let id = result["result"]["command_id"].as_str().unwrap();
                        let verify = ["message", "write", "--operator", "--command-id", id];
                        for (flags, skipped, delivered) in [
                            (&["--json"][..], "", ""),
                            (
                                &["--lang", "en"][..],
                                "Teams skipped because no coordinator was seated:",
                                "Handed off to the window",
                            ),
                            (
                                &["--lang", "ja"][..],
                                "司令塔の席が無いので送らなかった Team:",
                                "窓に渡した",
                            ),
                        ] {
                            let checked = invoke_with_format("lead-pane", flags, &verify, None)
                                .await
                                .unwrap();
                            assert!(checked.status.success(), "{checked:?}");
                            let text = String::from_utf8(checked.stdout).unwrap();
                            assert!(!text.contains(ANNOUNCEMENT), "{text}");
                            if flags == ["--json"] {
                                let checked: serde_json::Value =
                                    serde_json::from_str(&text).unwrap();
                                assert_operator_receipt(&checked["result"], true);
                            } else {
                                assert!(
                                    text.lines().any(|line| line == format!("{skipped} {run}")),
                                    "{text}"
                                );
                                assert!(
                                    text.contains(&format!("{target} / target-lead: {delivered}")),
                                    "{text}"
                                );
                            }
                        }
                        sender_after_restart
                            .report_observations(
                                3,
                                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                                    panes: panes(),
                                    ..Default::default()
                                })),
                            )
                            .await
                            .unwrap();
                    }
                }
                stop.send(()).unwrap();
            });
            let (worker_result, ()) = tokio::join!(worker_task, exercise);
            worker_result.unwrap();
            let storage = azami_storage::Storage::connect(&fixture.database_url)
                .await
                .unwrap();
            let target_history = storage
                .read_run_events(&azami_formation::RunId(target.into()))
                .await
                .unwrap();
            let retry_at = target_history
                .iter()
                .find_map(|row| match row.entry.event.transition {
                    azami_formation::RunTransition::RetryMessageNotice { retry_at_ms, .. } => {
                        Some(retry_at_ms)
                    }
                    _ => None,
                })
                .expect("the temporary failure records durable backoff");
            let reservations: Vec<_> = target_history
                .iter()
                .filter(|row| {
                    matches!(
                        row.entry.event.transition,
                        azami_formation::RunTransition::ReserveFencedDeliveryOffer { .. }
                    )
                })
                .collect();
            assert_eq!(reservations.len(), 4);
            assert!(reservations[1].entry.occurred_at >= retry_at);
            let azami_formation::RunTransition::ReserveFencedDeliveryOffer { delivery, .. } =
                &reservations[0].entry.event.transition
            else {
                unreachable!();
            };
            let writes = |matches: fn(
                &azami_formation::RunTransition,
                &azami_formation::DeliveryId,
            ) -> bool| {
                target_history
                    .iter()
                    .filter(|row| matches(&row.entry.event.transition, delivery))
                    .count()
            };
            assert_eq!(
                writes(
                    |event, original| matches!(event, azami_formation::RunTransition::AdmitDeliveryInput { delivery, .. } if delivery == original)
                ),
                1
            );
            assert_eq!(
                writes(
                    |event, original| matches!(event, azami_formation::RunTransition::RecordDeliveryReceipt { delivery, .. } if delivery == original)
                ),
                1
            );
            let count_events = async |team: &str, notice: bool| {
                storage
                    .read_run_events(&azami_formation::RunId(team.into()))
                    .await
                    .unwrap()
                    .into_iter()
                    .filter(|row| match row.entry.event.transition {
                        azami_formation::RunTransition::RecordMessage { .. } => !notice,
                        azami_formation::RunTransition::RegisterMessageNotice { .. } => notice,
                        _ => false,
                    })
                    .count()
            };
            let before = (
                count_events(run, false).await,
                count_events(target, true).await,
            );
            let mut sending = fixture.directory.azami();
            sending
                .env("HERDR_PANE_ID", "lead-pane")
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args(["--json", "message", "write", target, "--team", run])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let failure = tokio::task::spawn_blocking(move || {
                let mut child = sending.spawn().unwrap();
                drop(child.stdout.take());
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(b"Receipt output fixture")
                    .unwrap();
                child.wait_with_output().unwrap()
            })
            .await
            .unwrap();
            assert_eq!(failure.status.code(), Some(74), "{failure:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&failure.stderr).unwrap();
            assert_eq!(diagnostic["code"], "output_failed");
            assert_eq!(diagnostic["retry_safe"], false);
            let next = diagnostic["next_commands"][0].as_str().unwrap();
            let command = next
                .strip_prefix("azami message write --team='run:member-cli' -c '")
                .and_then(|command| command.strip_suffix("' </dev/null"))
                .expect("only the exact read-only lookup is offered");
            let after = (
                count_events(run, false).await,
                count_events(target, true).await,
            );
            assert_eq!(after, (before.0 + 1, before.1 + 1));
            let mut lookup = fixture.directory.azami();
            lookup
                .env("HERDR_PANE_ID", "lead-pane")
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args([
                    "--json",
                    "message",
                    "write",
                    "--team",
                    run,
                    "--command-id",
                    command,
                ])
                .stdin(std::fs::File::open("/dev/null").unwrap());
            let reconciled = tokio::task::spawn_blocking(move || lookup.output().unwrap())
                .await
                .unwrap();
            assert!(reconciled.status.success(), "{reconciled:?}");
            let receipt: serde_json::Value = serde_json::from_slice(&reconciled.stdout).unwrap();
            assert_eq!(
                receipt["result"]["message_id"],
                format!("message:{command}")
            );
            assert_eq!(
                (
                    count_events(run, false).await,
                    count_events(target, true).await
                ),
                after
            );
            let long_id = format!("member-{}", "a".repeat(64));
            let hint_team = "run:recipient-hints";
            seed(
                "recipient-hints",
                [("lead", &long_id, "lead"), ("review", "reviewer", "review")],
            )
            .await;
            let before_hints = count_events(hint_team, false).await;
            let mut diagnostics = Vec::new();
            for (destination, code, exit) in [
                ("lead", "message_destination_unavailable", 5),
                (long_id.as_str(), "invalid_arguments", 2),
            ] {
                let rejected = invoke(
                    "review-pane",
                    &["message", "write", destination, "--team", hint_team],
                    Some("Fixture message"),
                )
                .await
                .unwrap();
                assert_eq!(rejected.status.code(), Some(exit), "{rejected:?}");
                assert!(rejected.stdout.is_empty(), "{rejected:?}");
                let diagnostic: serde_json::Value =
                    serde_json::from_slice(&rejected.stderr).unwrap();
                assert_eq!(diagnostic["code"], code, "{diagnostic}");
                assert_eq!(diagnostic["retry_safe"], false, "{diagnostic}");
                diagnostics.push(diagnostic);
            }
            let next_commands: Vec<_> = diagnostics.iter().map(|d| &d["next_commands"]).collect();
            assert_eq!(
                serde_json::json!(next_commands),
                serde_json::json!([
                    [format!(
                        "azami message write member 'lead' --team='{hint_team}'"
                    )],
                    [format!(
                        "azami message write member --member-id='{long_id}' --team='{hint_team}'"
                    )]
                ])
            );
            assert!(
                !diagnostics[1]["message"]
                    .as_str()
                    .unwrap()
                    .contains("lookup"),
                "{}",
                diagnostics[1]
            );
            assert_eq!(count_events(hint_team, false).await, before_hints);
            sender_heartbeat.finish().await;
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        let verify_create_reconciliation = async || {
            use azami_formation::{
                MemberId, RunEvent, RunId, RunTransition, SeatingChange, Task, TaskId,
            };
            use azami_storage::{LedgerActor, NewLedgerEvent, Storage};

            let ledger = Storage::connect(&fixture.database_url).await.unwrap();
            let team = RunId(run.into());
            let history = async || ledger.read_run_events(&team).await.unwrap();
            let start_rows = history().await;
            let placement = start_rows
                .iter()
                .find_map(|row| match &row.entry.event.transition {
                    RunTransition::ChangeSeat(SeatingChange::Add {
                        role,
                        member,
                        binding,
                    }) if member.0 == "leader" => Some((role, member, binding)),
                    _ => None,
                })
                .expect("initial coordinator seat");
            let (role, member, binding) = placement;
            let task = Task {
                id: TaskId("task:issue-only".into()),
                member: MemberId("reviewer".into()),
                summary: "Read the fixture".into(),
                touching: vec![],
                acceptance: vec!["Give the fixture result".into()],
            };
            ledger
                .append_run_command(&[NewLedgerEvent {
                    event_id: "issue-only".into(),
                    occurred_at: 1,
                    source_at: None,
                    actor: LedgerActor {
                        expected_placement_event: None,
                        member: Some(member.clone()),
                        role: Some(role.clone()),
                        session_id: Some(binding.session_id.clone()),
                    },
                    node_id: None,
                    command_id: Some("issue-only".into()),
                    causation_id: None,
                    event: RunEvent {
                        run: team.clone(),
                        transition: RunTransition::IssueTask {
                            by: member.clone(),
                            task,
                        },
                    },
                }])
                .await
                .unwrap();
            let args = |command| {
                [
                    "task",
                    "create",
                    "--member",
                    "reviewer",
                    "--summary",
                    "Read the fixture",
                    "--acceptance",
                    "Give the fixture result",
                    "--command-id",
                    command,
                ]
            };
            let before = history().await;
            let incomplete = invoke("lead-pane", &args("issue-only"), None)
                .await
                .unwrap();
            assert!(!incomplete.status.success(), "{incomplete:?}");
            let error: serde_json::Value = serde_json::from_slice(&incomplete.stderr).unwrap();
            assert_eq!(error["code"], "client_outcome_unknown", "{error}");
            assert_eq!(history().await, before);

            let mut missing_args = args("unrecorded-task");
            missing_args[8] = "-c";
            let missing = invoke("lead-pane", &missing_args, None).await.unwrap();
            assert_eq!(missing.status.code(), Some(9), "{missing:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&missing.stderr).unwrap();
            assert_eq!(diagnostic["code"], "client_outcome_unknown", "{diagnostic}");
            assert_eq!(diagnostic["retry_safe"], false);
            assert_eq!(
                diagnostic["next_commands"],
                serde_json::json!(["azami task list --all"])
            );
            let message = diagnostic["message"].as_str().unwrap();
            assert!(message.contains("creates no Task"));
            assert!(message.contains("azami --json task list --all"));
            assert!(message.contains("command_id"));
            assert!(message.contains("next_after"));
            assert_eq!(history().await, before);

            let mut explicit = args("with-delivery").to_vec();
            explicit.extend(["--team", run]);
            let created = invoke("lead-pane", &explicit, None).await.unwrap();
            assert!(created.status.success(), "{created:?}");
            let expected: serde_json::Value = serde_json::from_slice(&created.stdout).unwrap();
            assert_eq!(expected["actor"]["team_id"], run);
            assert_eq!(expected["result"]["task_id"], "task:with-delivery");
            let before = history().await;
            let reconciled = invoke("lead-pane", &args("with-delivery"), None)
                .await
                .unwrap();
            assert!(reconciled.status.success(), "{reconciled:?}");
            let replay: serde_json::Value = serde_json::from_slice(&reconciled.stdout).unwrap();
            assert_eq!(replay["actor"], expected["actor"]);
            assert_eq!(replay["result"]["task_id"], expected["result"]["task_id"]);
            assert_eq!(
                replay["result"]["command_id"],
                expected["result"]["command_id"]
            );
            assert_eq!(replay["result"]["delivery"]["status"], "not_confirmed");
            assert_eq!(history().await, before);
        };
        if addition == Addition::ReconcileCreate {
            verify_create_reconciliation().await;
            heartbeat.finish().await;
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if let Addition::Count {
            additional_teams,
            keep_active,
        } = addition
        {
            if std::env::var_os("AZAMI_OPEN_WAIT_COST").is_some() {
                let create = invoke(
                    "lead-pane",
                    &[
                        "task",
                        "create",
                        "--team",
                        run,
                        "--member",
                        "reviewer",
                        "--summary",
                        "Fixture",
                        "--acceptance",
                        "Return a marker",
                        "--command-id",
                        "cost-task",
                    ],
                    None,
                )
                .await
                .unwrap();
                assert!(create.status.success(), "{create:?}");
                let count = tracing::dispatcher::get_default(|dispatcher| {
                    dispatcher.downcast_ref::<SqlExchanges>().unwrap().clone()
                });
                for populated in [false, true] {
                    if populated {
                        for index in 0..33 {
                            let last = index == 32;
                            let id = format!("cost-report-{index}");
                            let output = invoke(
                                "review-pane",
                                &[
                                    "task",
                                    "write",
                                    "--team",
                                    run,
                                    "--task",
                                    "task:cost-task",
                                    "--kind",
                                    if last { "result" } else { "progress" },
                                    "--command-id",
                                    &id,
                                ],
                                Some("Cost marker"),
                            )
                            .await
                            .unwrap();
                            assert!(output.status.success(), "{output:?}");
                        }
                    }
                    let mut baseline = None;
                    for open in [false, false, false, true] {
                        let label = match (populated, open) {
                            (false, false) => "idle-explicit",
                            (false, true) => "idle-open",
                            (true, false) => "populated-explicit",
                            (true, true) => "populated-open",
                        };
                        let mut args = vec![
                            "task",
                            "wait",
                            "--team",
                            run,
                            "--timeout",
                            if populated { "4" } else { "1" },
                        ];
                        if !open {
                            args.push("task:cost-task");
                        }
                        count.start(label);
                        let output = invoke("lead-pane", &args, None).await.unwrap();
                        let measured = count.0.lock().unwrap().pop().unwrap();
                        let cost = (
                            measured.rpcs,
                            measured.entry.successful_exchanges()
                                + measured.body.successful_exchanges(),
                            measured.decoded_rows,
                        );
                        eprintln!("OPEN_WAIT_COST {label} {} {} {}", cost.0, cost.1, cost.2);
                        assert!(cost.2 > 0, "fixture did not observe history decoder rows");
                        if !open {
                            assert_eq!(
                                *baseline.get_or_insert(cost),
                                cost,
                                "explicit reference counts varied"
                            );
                        }
                        if populated {
                            assert!(output.status.success(), "{output:?}");
                            let report: serde_json::Value =
                                serde_json::from_slice(&output.stdout).unwrap();
                            assert_eq!(report["result"]["report_id"], "report:cost-report-32");
                            assert_eq!(report["result"]["body"], "Cost marker");
                            if open {
                                assert_eq!(measured.rpcs, 2);
                            }
                        } else {
                            assert_eq!(output.status.code(), Some(7), "{output:?}");
                        }
                    }
                }
                heartbeat.finish().await;
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
            }
            for index in 0..additional_teams {
                let start_id = format!("additional-fixture-{index}");
                let ended_team = format!("run:{start_id}");
                let close_id = format!("close-fixture-{index}");
                let started = invoke(
                    "lead-pane",
                    &[
                        "team",
                        "create",
                        &start_id,
                        "--operator",
                        "--formation",
                        "formation.toml",
                        "--command-id",
                        &start_id,
                        "--seat",
                        "lead=leader@lead",
                        "--seat",
                        "review=reviewer@review",
                    ],
                    None,
                )
                .await
                .unwrap();
                assert!(started.status.success(), "{started:?}");
                if keep_active {
                    continue;
                }
                let closed = invoke(
                    "lead-pane",
                    &[
                        "team",
                        "close",
                        "--operator",
                        "--team",
                        &ended_team,
                        "--command-id",
                        &close_id,
                    ],
                    None,
                )
                .await
                .unwrap();
                assert!(closed.status.success(), "{closed:?}");
            }
            async fn next_task_offer(
                offers: &mut azami_client::DeliverySubscription,
                expected: &str,
            ) -> azami_protocol::azami::v1::Delivery {
                timeout(Duration::from_secs(2), async {
                    loop {
                        let offer = offers.receive().await.unwrap().unwrap();
                        if offer.purpose.as_known()
                            == Some(azami_protocol::azami::v1::DeliveryPurpose::TeamMessage)
                        {
                            continue;
                        }
                        assert_eq!(offer.delivery_id, expected);
                        return offer;
                    }
                })
                .await
                .expect("the Worker receives the expected Task offer")
            }

            let mut offers = worker.subscribe_deliveries().await.unwrap();
            if keep_active {
                verify_create_reconciliation().await;
                next_task_offer(&mut offers, "delivery:with-delivery").await;
            }
            // Obtain the same collector installed on this test's dispatcher.
            let sql = tracing::dispatcher::get_default(|dispatcher| {
                dispatcher.downcast_ref::<SqlExchanges>().unwrap().clone()
            });
            if keep_active {
                let created = invoke(
                    "lead-pane",
                    &[
                        "task",
                        "create",
                        "--team",
                        run,
                        "--member",
                        "reviewer",
                        "--summary",
                        "Fixture for two reader pages",
                        "--acceptance",
                        "Find the final report",
                        "--command-id",
                        "continuation-task",
                    ],
                    None,
                )
                .await
                .unwrap();
                assert!(created.status.success(), "{created:?}");
                next_task_offer(&mut offers, "delivery:continuation-task").await;
                let recovered = invoke(
                    "lead-pane",
                    &[
                        "task",
                        "create",
                        "--member",
                        "reviewer",
                        "--summary",
                        "Fixture for two reader pages",
                        "--acceptance",
                        "Find the final report",
                        "--command-id",
                        "continuation-task",
                    ],
                    None,
                )
                .await
                .unwrap();
                assert!(recovered.status.success(), "{recovered:?}");
                let created: serde_json::Value = serde_json::from_slice(&created.stdout).unwrap();
                let recovered: serde_json::Value =
                    serde_json::from_slice(&recovered.stdout).unwrap();
                assert_eq!(created["actor"], recovered["actor"]);
                assert_eq!(created["result"]["task_id"], recovered["result"]["task_id"]);
                assert_eq!(
                    created["result"]["command_id"],
                    recovered["result"]["command_id"]
                );
                assert_eq!(recovered["result"]["delivery"]["status"], "not_confirmed");
                for index in 0..=50 {
                    let kind = if index == 50 { "result" } else { "progress" };
                    let id = format!("continuation-{index}");
                    let written = invoke(
                        "review-pane",
                        &[
                            "task",
                            "write",
                            "--team",
                            run,
                            "--task",
                            "task:continuation-task",
                            "--kind",
                            kind,
                            "--command-id",
                            &id,
                        ],
                        Some("Retain this page entry"),
                    )
                    .await
                    .unwrap();
                    assert!(written.status.success(), "{written:?}");
                }
            }
            if additional_teams == 0 {
                let missing = invoke(
                    "lead-pane",
                    &[
                        "task",
                        "create",
                        "--member",
                        "reviewer",
                        "--summary",
                        "Never create a replacement",
                        "--acceptance",
                        "Check the original Team",
                        "--command-id",
                        "missing-create-command",
                    ],
                    None,
                )
                .await
                .unwrap();
                assert!(!missing.status.success());
                let diagnostic: serde_json::Value =
                    serde_json::from_slice(&missing.stderr).unwrap();
                assert_eq!(diagnostic["code"], "client_outcome_unknown", "{diagnostic}");
                let ledger = azami_storage::Storage::connect(&fixture.database_url)
                    .await
                    .unwrap();
                let events = ledger
                    .read_run_events(&azami_formation::RunId(run.into()))
                    .await
                    .unwrap();
                assert!(
                    !events.iter().any(
                        |row| row.entry.command_id.as_deref() == Some("missing-create-command")
                    )
                );
            }
            if keep_active {
                for index in 0..9 {
                    let command = format!("batch-fixture-{index}");
                    let created = invoke(
                        "lead-pane",
                        &[
                            "task",
                            "create",
                            "--team",
                            run,
                            "--member",
                            "reviewer",
                            "--summary",
                            "Check report batching",
                            "--acceptance",
                            "Observe the report",
                            "--command-id",
                            &command,
                        ],
                        None,
                    )
                    .await
                    .unwrap();
                    assert!(created.status.success(), "{created:?}");
                    next_task_offer(&mut offers, &format!("delivery:{command}")).await;
                }
                let result = invoke(
                    "review-pane",
                    &[
                        "task",
                        "write",
                        "--team",
                        run,
                        "--task",
                        "task:batch-fixture-8",
                        "--kind",
                        "result",
                        "--command-id",
                        "batch-result",
                    ],
                    Some("Batch marker"),
                )
                .await
                .unwrap();
                assert!(result.status.success(), "{result:?}");
            }
            let commands: [(&str, &str, &[&str], Option<&str>); 8] = [
                (
                    "task create",
                    "lead-pane",
                    &[
                        "task",
                        "create",
                        "--team",
                        "member-cli",
                        "--member",
                        if keep_active { "review" } else { "reviewer" },
                        "--summary",
                        "Inspect the fixture",
                        "--acceptance",
                        "Report the marker",
                        "--command-id",
                        "count-task",
                    ],
                    None,
                ),
                (
                    "task write",
                    "review-pane",
                    &[
                        "task",
                        "write",
                        "--team",
                        "member-cli",
                        "--task",
                        "task:count-task",
                        "--kind",
                        "result",
                        "--command-id",
                        "count-report",
                    ],
                    Some("Marker"),
                ),
                (
                    "task read",
                    "lead-pane",
                    &[
                        "task",
                        "read",
                        "--team",
                        "member-cli",
                        "--task",
                        "task:count-task",
                    ],
                    None,
                ),
                (
                    "task list",
                    "review-pane",
                    &["task", "list", "--team", "member-cli"],
                    None,
                ),
                ("member show", "review-pane", &["member", "show"], None),
                (
                    "team show",
                    "lead-pane",
                    &["team", "show", "--team", "member-cli"],
                    None,
                ),
                (
                    "team show --operator",
                    "lead-pane",
                    &["team", "show", "--team", "member-cli", "--operator"],
                    None,
                ),
                (
                    "task wait",
                    "lead-pane",
                    &[
                        "task",
                        "wait",
                        "task:count-task",
                        "--team",
                        "member-cli",
                        "--timeout",
                        "3",
                    ],
                    None,
                ),
            ];
            for (name, pane, args, body) in commands {
                if name == "task write" && additional_teams == 9 {
                    sql.start("warm Task write history");
                    let inspected =
                        invoke("lead-pane", &["team", "show", "--team", "member-cli"], None)
                            .await
                            .unwrap();
                    assert!(inspected.status.success(), "{inspected:?}");
                    assert!(String::from_utf8_lossy(&inspected.stdout).contains(run));
                    let setup = sql.0.lock().unwrap().pop().unwrap();
                    assert_eq!(setup.command, "warm Task write history");
                }
                sql.start(name);
                let output = invoke(pane, args, body).await.unwrap();
                assert!(output.status.success(), "{name}: {output:?}");
                let expected = match name {
                    "task create" | "task list" => "task:count-task",
                    "task write" | "task wait" => "report:count-report",
                    "task read" => "Marker",
                    "member show" => "reviewer",
                    "team show" | "team show --operator" => run,
                    _ => unreachable!("fixture must specify its expected output"),
                };
                let decoded: serde_json::Value =
                    serde_json::from_slice(&output.stdout).expect("valid CLI success JSON");
                let result = decoded.get("result").expect("CLI success result");
                if keep_active && name == "member show" {
                    assert_eq!(result["contexts"].as_array().unwrap().len(), 3);
                }
                assert!(
                    result.to_string().contains(expected),
                    "{name}: expected marker {expected} in {result}"
                );
                eprintln!("fixture outcome {name}: successful, marker={expected}");
                if name == "task create" {
                    let offer = next_task_offer(&mut offers, "delivery:count-task").await;
                    let ledger = azami_storage::Storage::connect(&fixture.database_url)
                        .await
                        .unwrap();
                    let history = ledger
                        .read_run_events(&azami_formation::RunId(run.into()))
                        .await
                        .unwrap();
                    assert!(history.iter().any(|event| matches!(
                        &event.entry.event.transition,
                        azami_formation::RunTransition::ReserveFencedDeliveryOffer { delivery, .. }
                            if delivery.0 == offer.delivery_id
                    )));
                }
            }
            if keep_active {
                sql.start("task wait with continuation");
                let output = invoke(
                    "lead-pane",
                    &[
                        "task",
                        "wait",
                        "task:continuation-task",
                        "--team",
                        run,
                        "--timeout",
                        "5",
                    ],
                    None,
                )
                .await
                .unwrap();
                assert!(output.status.success(), "{output:?}");
                let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                assert!(
                    result["result"]
                        .to_string()
                        .contains("report:continuation-50"),
                    "{result}"
                );
            }
            if keep_active {
                let baseline = std::env::var_os("AZAMI_WAIT_BATCH_BASELINE_BIN");
                for executable in std::iter::once(None).chain(baseline.as_deref().map(Some)) {
                    for (name, targets, result) in [
                        ("wait one empty", 1, false),
                        ("wait one Result", 1, true),
                        ("wait eight empty", 8, false),
                        ("wait eight, last Result", 8, true),
                    ] {
                        let mut task_ids: Vec<_> = (0..targets)
                            .map(|index| format!("task:batch-fixture-{index}"))
                            .collect();
                        if result {
                            *task_ids.last_mut().unwrap() = "task:batch-fixture-8".into();
                        }
                        let mut args = vec!["task", "wait"];
                        args.extend(task_ids.iter().map(String::as_str));
                        args.extend(["--team", run, "--timeout", "3"]);
                        let stopped = if result {
                            None
                        } else {
                            // Interrupt on the first read after a complete empty sweep.
                            // The pending observation cannot reach the Server.
                            let mut replies = snapshot_replies.lock().unwrap();
                            assert!(replies.is_empty());
                            let reads = if executable.is_some() { targets } else { 1 };
                            replies.extend((0..2 + reads).map(|_| SnapshotReply::Reply));
                            let (reached, stopped) = tokio::sync::oneshot::channel();
                            replies.push_back(SnapshotReply::WaitForInterrupt(reached));
                            Some(stopped)
                        };
                        let mut command = match executable {
                            Some(path) => fixture.directory.azami_at(std::path::Path::new(path)),
                            None => fixture.directory.azami(),
                        };
                        command
                            .env("HERDR_PANE_ID", "lead-pane")
                            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                            .arg("--json")
                            .args(&args);
                        let label = if executable.is_some() {
                            format!("old {name}")
                        } else {
                            name.into()
                        };
                        sql.start(&label);
                        command.stdout(Stdio::piped()).stderr(Stdio::piped());
                        let child = command.spawn().unwrap();
                        let pid =
                            rustix::process::Pid::from_raw(i32::try_from(child.id()).unwrap())
                                .unwrap();
                        if let Some(stopped) = stopped {
                            timeout(Duration::from_secs(3), stopped)
                                .await
                                .unwrap()
                                .unwrap();
                            rustix::process::kill_process(pid, rustix::process::Signal::INT)
                                .unwrap();
                        }
                        let output =
                            tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
                                .await
                                .unwrap();
                        if result {
                            assert!(output.status.success(), "{name}: {output:?}");
                            let decoded: serde_json::Value =
                                serde_json::from_slice(&output.stdout).unwrap();
                            assert_eq!(decoded["result"]["report_id"], "report:batch-result");
                        } else {
                            assert_eq!(output.status.code(), Some(130), "{name}: {output:?}");
                            let decoded: serde_json::Value =
                                serde_json::from_slice(&output.stderr).unwrap();
                            assert_eq!(decoded["code"], "task_wait_interrupted");
                            assert!(snapshot_replies.lock().unwrap().is_empty());
                        }
                    }
                }
            }
            heartbeat.finish().await;
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        let source_ledger = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let source_run = azami_formation::RunId(run.into());
        let source_history = async || source_ledger.read_run_events(&source_run).await.unwrap();
        let operator_status = async || {
            let output = invoke(
                "lead-pane",
                &["team", "show", "--operator", "--team", run],
                None,
            )
            .await
            .unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        let empty = operator_status().await;
        for field in [
            r#""pending_deliveries":0"#,
            r#""deferred_deliveries":0"#,
            r#""latest_pending_delivery":null"#,
            r#""latest_delivery_deferral":null"#,
        ] {
            assert!(empty.contains(field), "{empty}");
        }

        // Prepare verifies the old session. Pause the local recheck before
        // Execute, then move the pane while retaining the selected Team and
        // Member. The prepared close must never reach the writer.
        let (reached_tx, reached_rx) = tokio::sync::oneshot::channel();
        let (resume_tx, resume_rx) = tokio::sync::oneshot::channel();
        snapshot_replies.lock().unwrap().extend([
            SnapshotReply::Reply,
            SnapshotReply::Pause(reached_tx, resume_rx),
        ]);
        let mut pending_end = Some(invoke_seated(
            "lead-pane",
            &[
                "team",
                "close",
                "--team",
                run,
                "--command-id",
                "must-not-end",
            ],
        ));
        timeout(Duration::from_secs(3), reached_rx)
            .await
            .unwrap()
            .unwrap();
        let mut resume_tx = Some(resume_tx);
        for (revision, replacement) in [(2, true), (3, false)] {
            let mut observed: Vec<ObservedPane> = panes();
            if replacement {
                observed[0].session.as_option_mut().unwrap().session_id =
                    r#"["fixture","codex","replacement-session"]"#.into();
            }
            worker
                .report_observations(
                    revision,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes: observed,
                        ..Default::default()
                    })),
                )
                .await
                .unwrap();
            if replacement {
                replacement_active.store(true, std::sync::atomic::Ordering::SeqCst);
                resume_tx.take().unwrap().send(()).unwrap();
                let rejected = pending_end.take().unwrap().await.unwrap();
                assert_eq!(rejected.status.code(), Some(15), "{rejected:?}");
                let error: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
                assert_eq!(error["code"], "client_member_credential_rejected");
                assert_eq!(error["actor"]["team_id"], run);
                assert_eq!(error["actor"]["member_id"], "leader");
                assert_eq!(error["actor"]["selection"], "selected");
                assert!(
                    source_history()
                        .await
                        .iter()
                        .all(|event| { event.entry.command_id.as_deref() != Some("must-not-end") })
                );
                replacement_active.store(false, std::sync::atomic::Ordering::SeqCst);
            }
        }

        for (pane, member) in [("lead-pane", "leader"), ("review-pane", "reviewer")] {
            let output = invoke_seated(pane, &["pane", "list"]).await.unwrap();
            assert!(output.status.success(), "{output:?}");
            let text = String::from_utf8(output.stdout).unwrap();
            assert!(
                !text.contains("session_id")
                    && !text.contains("binding_revision")
                    && !text.contains("lead-session"),
                "{text}"
            );
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(
                value["result"]["contexts"][0]["result"]["panes"]
                    .as_array()
                    .unwrap()
                    .len(),
                6
            );
            assert_eq!(value["result"]["contexts"][0]["actor"]["member_id"], member);
        }
        let member_status = ["team", "show", "--team", run];
        // An explicit origin wins even when the saved enrollment points elsewhere.
        fixture
            .directory
            .write("xdg/azami/worker-origin", "https://example.com\n");
        let explicit = invoke("lead-pane", &member_status, None).await.unwrap();
        assert!(explicit.status.success(), "{explicit:?}");

        // With no explicit origin the Member must use the same saved origin as the Worker.
        fixture.directory.write(
            "xdg/azami/config.toml",
            "version = 1\n[client]\nunary_deadline_ms = 1200\n",
        );
        fixture
            .directory
            .write("xdg/azami/worker-origin", &fixture.origin);
        let enrolled = invoke("lead-pane", &member_status, None).await.unwrap();
        assert!(enrolled.status.success(), "{enrolled:?}");

        // The saved credential belongs to the enrolled origin. An explicit
        // selection of a different origin must not silently use that credential.
        fixture.directory.write(
            "xdg/azami/config.toml",
            "version = 1\nserver_url = 'https://example.com'\n",
        );
        let different = invoke("lead-pane", &member_status, None).await.unwrap();
        assert_eq!(different.status.code(), Some(12), "{different:?}");
        fixture.directory.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 1200\n",
                fixture.origin
            ),
        );
        // Account for the initial observation and the post-preparation recheck.
        snapshot_replies
            .lock()
            .unwrap()
            .extend([SnapshotReply::Reply, SnapshotReply::Reply]);
        let output = invoke("lead-pane", &member_status, None).await.unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(snapshot_replies.lock().unwrap().is_empty());

        let english = "Verifying the Member seat timed out before the binding could be confirmed. Check the local Herdr session and Worker connection, then run azami member show.";
        // The observation after the server prepares the credential stalls.
        snapshot_replies
            .lock()
            .unwrap()
            .extend([SnapshotReply::Reply, SnapshotReply::WaitForDisconnect]);
        let output = timeout(
            Duration::from_secs(3),
            invoke_with_format(
                "lead-pane",
                &["--lang", "ja", "--json"],
                &member_status,
                None,
            ),
        )
        .await
        .expect("rechecking the Herdr binding should have its own deadline")
        .unwrap();
        assert_eq!(output.status.code(), Some(7), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(snapshot_replies.lock().unwrap().is_empty());
        let stderr = std::str::from_utf8(&output.stderr).unwrap();
        for field in [
            r#""code":"client_deadline_exceeded""#,
            r#""retry_safe":false"#,
            r#""next_commands":["azami member show","azami worker --help"]"#,
            r#""diagnostic":{"reason":"member_verification_timed_out"}"#,
            r#""exit_code":7"#,
            &format!(r#""message":"{english}""#),
        ] {
            assert!(stderr.contains(field), "{stderr}");
        }

        let mut offers = worker.subscribe_deliveries().await.unwrap();
        let assign = [
            "task",
            "create",
            "--team",
            run,
            "--member",
            "reviewer",
            "--summary",
            "Review the change",
            "--acceptance",
            "Review recorded",
            "--acceptance",
            "Preserve the evidence",
            "--touching",
            "docs/review.md",
            "--touching",
            "README.md",
            "--command-id",
            "assign-fixture",
        ];
        if addition == Addition::Vacant {
            let before = source_history().await;
            let mut without_seat = assign;
            without_seat[5] = "missing-member";
            *without_seat.last_mut().unwrap() = "missing-target-assignment";
            let denied = invoke("review-pane", &without_seat, None).await.unwrap();
            assert!(!denied.status.success(), "{denied:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&denied.stderr).unwrap();
            assert_ne!(diagnostic["code"], "target_member_not_seated");
            let refused = invoke("lead-pane", &without_seat, None).await.unwrap();
            assert_eq!(refused.status.code(), Some(5), "{refused:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&refused.stderr).unwrap();
            assert_eq!(diagnostic["code"], "target_member_not_seated");
            assert_eq!(diagnostic["retry_safe"], false);
            assert_eq!(
                diagnostic["next_commands"],
                serde_json::json!([format!("azami team show --team='{run}'")])
            );
            assert_eq!(source_history().await, before);
        }
        let mut invalid_assign = assign;
        *invalid_assign.last_mut().unwrap() = "invalid\ncommand-id";
        for (language, json, message) in [
            ("en", false, "The Task command ID"),
            ("ja", false, "Task のコマンド ID"),
            ("ja", true, "The Task command ID"),
        ] {
            let mut prefix = vec!["--lang", language];
            if json {
                prefix.push("--json");
            }
            let rejected = invoke_with_format("lead-pane", &prefix, &invalid_assign, None)
                .await
                .unwrap();
            assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
            assert!(rejected.stdout.is_empty(), "{rejected:?}");
            let stderr = std::str::from_utf8(&rejected.stderr).unwrap();
            assert!(stderr.contains(message), "{stderr}");
            assert!(stderr.contains("invalid_arguments"), "{stderr}");
            assert!(stderr.contains("azami task create --help"), "{stderr}");
            assert!(!stderr.contains("command-id"), "{stderr}");
            if json {
                assert!(stderr.contains(r#""exit_code":2"#), "{stderr}");
                assert!(stderr.contains(r#""retry_safe":false"#), "{stderr}");
            }
        }

        let exchange = worker_client.member_credential_exchange().await.unwrap();
        let binding = azami_client::MemberCredentialBinding {
            run_id: run.into(),
            member_id: "leader".into(),
            pane_id: "lead-pane".into(),
            session_id: r#"["fixture","codex","lead-session"]"#.into(),
            ..Default::default()
        };
        let preparation = exchange
            .prepare_member_credential(binding.clone())
            .await
            .unwrap();
        let credential = exchange
            .exchange_member_credential(binding, preparation)
            .await
            .unwrap();
        let coordinator = Client::new(&fixture.origin, 4_000, credential).unwrap();
        let wrong_team = coordinator
            .abandon_delivery_input(azami_client::AbandonDeliveryInputRequest {
                run_id: "run:another-team".into(),
                delivery_id: "a1b2c3d4".into(),
                reason: "Unconfirmed input".into(),
                command_id: "abandon-outside-team".into(),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(wrong_team.code(), "run_actor_required");
        for command_id in ["invalid\ncommand-id", "invalid\tcommand-id", "  "] {
            let error = coordinator
                .create_task(azami_client::CreateAssignmentRequest {
                    command_id: command_id.into(),
                    run_id: run.into(),
                    member_id: "reviewer".into(),
                    summary: "Review the change".into(),
                    acceptance_criteria: vec!["Review recorded".into()],
                    ..Default::default()
                })
                .await
                .unwrap_err();
            assert_eq!(error.code(), "invalid_arguments");
        }
        let after_rejection = operator_status().await;
        assert!(
            after_rejection.contains(r#""open_tasks":0"#),
            "{after_rejection}"
        );
        assert!(
            after_rejection.contains(r#""pending_deliveries":0"#),
            "{after_rejection}"
        );

        let wrong_pane = invoke("review-pane", &assign, None).await.unwrap();
        assert!(!wrong_pane.status.success(), "{wrong_pane:?}");
        assert!(wrong_pane.stdout.is_empty(), "{wrong_pane:?}");

        let assigned = invoke("lead-pane", &assign, None).await.unwrap();
        assert!(assigned.status.success(), "{assigned:?}");
        assert!(String::from_utf8_lossy(&assigned.stdout).contains("task:assign-fixture"));

        let offer = timeout(Duration::from_secs(2), offers.receive())
            .await
            .expect("the Worker should receive a Delivery offer")
            .unwrap()
            .unwrap();
        assert_eq!(offer.delivery_id, "delivery:assign-fixture");
        if addition == Addition::ReofferFailure {
            let mut retry = assign;
            *retry.last_mut().unwrap() = "assign-reoffer-fixture";
            let created = invoke("lead-pane", &retry, None).await.unwrap();
            assert_eq!(created.status.code(), Some(0), "{created:?}");
            let original_offer = timeout(Duration::from_secs(2), offers.receive())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(
                original_offer.delivery_id,
                "delivery:assign-reoffer-fixture"
            );
            drop(offers);
            heartbeat.finish().await;

            let replacement = worker_client
                .connect_input_worker(report(), true)
                .await
                .unwrap();
            assert_ne!(replacement.generation(), worker.generation());
            replacement
                .report_observations(
                    1,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes: panes(),
                        ..Default::default()
                    })),
                )
                .await
                .unwrap();
            let mut offers = replacement.subscribe_deliveries().await.unwrap();
            // Keep automatic recovery waiting on the first offer while the
            // CLI retries the second Task through CreateAssignment.
            let blocker = timeout(Duration::from_secs(2), offers.receive())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(blocker.delivery_id, "delivery:assign-fixture");

            use azami_storage::test_fixtures::reject_delivery_reoffer;
            reject_delivery_reoffer(&source_ledger, true).await.unwrap();
            let before_retry = source_history().await;
            let retried = invoke("lead-pane", &retry, None).await.unwrap();
            assert_eq!(retried.status.code(), Some(0), "{retried:?}");
            assert!(retried.stderr.is_empty(), "{retried:?}");
            let reply: serde_json::Value = serde_json::from_slice(&retried.stdout).unwrap();
            assert_eq!(reply["result"]["task_id"], "task:assign-reoffer-fixture");
            assert_eq!(reply["result"]["command_id"], "assign-reoffer-fixture");
            assert_eq!(reply["result"]["delivery"]["status"], "not_confirmed");
            assert_eq!(
                reply["result"]["delivery"]["reason_code"],
                "reoffer_unconfirmed"
            );
            assert_eq!(
                reply["result"]["next_commands"][0],
                format!("azami team show --team='{run}'")
            );
            assert_eq!(source_history().await, before_retry);

            reject_delivery_reoffer(&source_ledger, false)
                .await
                .unwrap();
            let recovered = invoke("lead-pane", &retry, None).await.unwrap();
            assert_eq!(recovered.status.code(), Some(0), "{recovered:?}");
            let reply: serde_json::Value = serde_json::from_slice(&recovered.stdout).unwrap();
            assert_eq!(reply["result"]["task_id"], "task:assign-reoffer-fixture");
            assert_eq!(reply["result"]["delivery"]["status"], "queued");
            let after_retry = source_history().await;
            let [reservation] = &after_retry[before_retry.len()..] else {
                panic!("retry must add exactly one reservation");
            };
            assert!(matches!(
                &reservation.entry.event.transition,
                azami_formation::RunTransition::ReserveFencedDeliveryOffer {
                    delivery, generation, previous_generation: Some(previous_generation),
                } if *delivery == azami_formation::DeliveryId("delivery:assign-reoffer-fixture".into())
                    && generation == replacement.generation()
                    && previous_generation == worker.generation()
            ));
            let replacement_offer = timeout(Duration::from_secs(2), offers.receive())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(replacement_offer.delivery_id, original_offer.delivery_id);
            herdr.abort();
            assert!(herdr.await.unwrap_err().is_cancelled());
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        let token = "a".repeat(64);
        let catalog = azami_worker::product_catalog(azami_cli::Language::English).unwrap();
        let delivered =
            azami_worker::native_input::render_delivery_text(&offer, &token, &catalog).unwrap();
        let expected_header = format!(
            "Task task:assign-fixture · {}/reviewer\nReport (stdin): azami task write --team='{run}' --task='task:assign-fixture' --kind result\nScope and acceptance: azami task list --team='{run}' --json\nFor updates, replace result with progress and keep working in this turn while you can.\nSubmit a Result only when every acceptance criterion is met.\nIf blocked on a reply or signal, or after sending your Result, end your turn. Wait for the reply, signal, or next Task without sleeping or polling.",
            run.trim_start_matches("run:")
        );
        let expected_delivery = format!(
            "{expected_header}\n\nReview the change\n\n[azami-delivery:v1 delivery:assign-fixture {token}]"
        );

        let add_args = [
            "member",
            "add",
            "--add",
            "helper-1@work-a",
            "helper-2@work-b",
            "helper-3@work-c",
            "helper-4@work-d",
            "--command-id",
            "add-four",
        ];
        let new_args = [
            "member",
            "add",
            "--team",
            run,
            "--new-role",
            "helper-1@work-a",
            "--new-role",
            "helper-2@work-b",
            "--new-role",
            "helper-3@work-c",
            "--new-role",
            "helper-4@work-d",
            "--command-id",
            "add-four",
        ];
        let add_args = if addition == Addition::New {
            &new_args[..]
        } else {
            &add_args[..]
        };
        let denied_add = invoke_seated("review-pane", add_args).await.unwrap();
        assert!(
            !denied_add.status.success() && denied_add.stdout.is_empty(),
            "{denied_add:?}"
        );
        let before_add: serde_json::Value = serde_json::from_str(&operator_status().await).unwrap();
        // Frozen pre-fold wire intent and IDs, deliberately not produced by
        // the current adapter. New seating syntax must reject the legacy intent.
        let legacy: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/member-add-recorded-intent.json")).unwrap();
        let recorded_revision = if addition == Addition::Legacy {
            let view = coordinator
                .read_picker_view(azami_client::ReadPickerViewRequest {
                    run_id: Some(run.into()),
                    ..Default::default()
                })
                .await
                .unwrap();
            let mut changes = Vec::new();
            for (index, label) in ["work-a", "work-b", "work-c", "work-d"].iter().enumerate() {
                let observation = view
                    .panes
                    .iter()
                    .find(|row| row.pane.label.as_deref() == Some(label))
                    .unwrap();
                let pane = observation.pane.as_option().unwrap();
                changes.push(azami_client::SeatingChange {
                    action: azami_client::SeatAdd {
                        role_id: format!("helper-{}", index + 1),
                        member_id: legacy["member_ids"][index].as_str().unwrap().into(),
                        target: azami_client::SeatTarget {
                            node_id: observation.node_id.clone(),
                            pane_id: pane.pane_id.clone(),
                            session_id: pane.session.session_id.clone(),
                            binding_revision: observation.binding_revision.clone().unwrap(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                });
            }
            coordinator
                .apply_seating_plan(azami_client::ApplySeatingPlanRequest {
                    command_id: "add-four".into(),
                    run_id: run.into(),
                    changes,
                    seating_plan_revision: view.seating.seating_plan_revision.clone(),
                    seating_intent: Some(legacy["intent"].as_str().unwrap().as_bytes().to_vec()),
                    ..Default::default()
                })
                .await
                .unwrap();
            Some(
                coordinator
                    .read_picker_view(azami_client::ReadPickerViewRequest {
                        run_id: Some(run.into()),
                        ..Default::default()
                    })
                    .await
                    .unwrap()
                    .seating
                    .seating_plan_revision
                    .clone(),
            )
        } else {
            None
        };
        let added = invoke_seated("lead-pane", add_args).await.unwrap();
        if let Some(revision) = recorded_revision {
            assert_eq!(added.status.code(), Some(5), "{added:?}");
            assert!(added.stdout.is_empty());
            assert!(String::from_utf8_lossy(&added.stderr).contains("ledger_command_conflict"));
            let view = coordinator
                .read_picker_view(azami_client::ReadPickerViewRequest {
                    run_id: Some(run.into()),
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(view.seating.seating_plan_revision, revision);
            for (index, id) in legacy["member_ids"].as_array().unwrap().iter().enumerate() {
                let role = format!("helper-{}", index + 1);
                let seats: Vec<_> = view
                    .seating
                    .seats
                    .iter()
                    .filter(|s| s.role_id == role)
                    .collect();
                assert_eq!(seats.len(), 1);
                assert_eq!(seats[0].member_id, id.as_str().unwrap());
            }
            heartbeat.finish().await;
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        assert!(added.status.success(), "{added:?}");
        let added_json: serde_json::Value = serde_json::from_slice(&added.stdout).unwrap();
        assert_eq!(added_json["result"]["team_id"], run);

        assert_eq!(added_json["result"]["added"].as_array().unwrap().len(), 4);
        let after_add: serde_json::Value = serde_json::from_str(&operator_status().await).unwrap();
        assert_eq!(after_add["result"]["seated_roles"], 6);
        if addition == Addition::New {
            assert_eq!(
                after_add["result"]["added_role_ids"],
                serde_json::json!(["helper-1", "helper-2", "helper-3", "helper-4"])
            );
            if let Some(executable) = previous_cli {
                let status = read_from_previous_cli(
                    executable,
                    "lead-pane",
                    &["team", "show", "--team", run],
                )
                .await;
                let [context] = status["result"]["contexts"].as_array().unwrap().as_slice() else {
                    panic!("expected the selected Team only: {status}");
                };
                assert_eq!(context["actor"]["team_id"], run);
                assert_eq!(context["actor"]["member_id"], "leader");
                assert_eq!(context["result"]["seated_roles"], 6);
                let members = context["result"]["member_overview"]["members"]
                    .as_array()
                    .unwrap();
                assert_eq!(members.len(), 6);
                for added in added_json["result"]["added"].as_array().unwrap() {
                    assert!(
                        members.iter().any(|member| {
                            member["role_id"] == added["role_id"]
                                && member["member_id"] == added["member_id"]
                                && member["seat"]["pane_id"] == added["pane_id"]
                        }),
                        "previous CLI omitted allocation {added}: {status}"
                    );
                }
            }
            let other_mode = [
                "member",
                "add",
                "--add",
                "helper-1@work-a",
                "--command-id",
                "add-four",
            ];
            let conflict = invoke_seated("lead-pane", &other_mode).await.unwrap();
            assert_eq!(conflict.status.code(), Some(5));
            assert!(String::from_utf8_lossy(&conflict.stderr).contains("ledger_command_conflict"));
            let denied_replay = invoke_seated("review-pane", add_args).await.unwrap();
            assert!(!denied_replay.status.success() && denied_replay.stdout.is_empty());

            // Formation notices reserve their offers in the background. Read
            // them before taking the replay baseline, so the full Ledger can
            // still be compared without allowing unrelated writes to race it.
            let mut remaining = std::collections::BTreeSet::from([
                "work-a-pane",
                "work-b-pane",
                "work-c-pane",
                "work-d-pane",
            ]);
            while !remaining.is_empty() {
                // The Worker receives one Message offer per recovery scan.
                let notice = timeout(Duration::from_secs(2), offers.receive())
                    .await
                    .expect("the next formation notice offer should be reserved before replay")
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    notice.purpose.as_known(),
                    Some(azami_client::DeliveryPurpose::TeamMessage)
                );
                assert!(
                    notice
                        .delivery_id
                        .starts_with("delivery:message:formation-notice:"),
                    "{notice:?}"
                );
                assert!(remaining.remove(notice.pane_id.as_str()), "{notice:?}");
            }
        }

        // Formation notices reserve their offers in the background. Read
        // them before taking the replay baseline, so the full Ledger can
        // still be compared without allowing unrelated writes to race it.
        let mut remaining = std::collections::BTreeSet::from([
            "work-a-pane",
            "work-b-pane",
            "work-c-pane",
            "work-d-pane",
        ]);
        while !remaining.is_empty() {
            // The Worker receives one Message offer per recovery scan.
            let notice = timeout(Duration::from_secs(2), offers.receive())
                .await
                .expect("the next formation notice offer should be reserved before replay")
                .unwrap()
                .unwrap();
            assert_eq!(
                notice.purpose.as_known(),
                Some(azami_client::DeliveryPurpose::TeamMessage)
            );
            assert!(
                notice
                    .delivery_id
                    .starts_with("delivery:message:formation-notice:"),
                "{notice:?}"
            );
            assert!(remaining.remove(notice.pane_id.as_str()), "{notice:?}");
        }
        for field in [
            "open_tasks",
            "pending_deliveries",
            "latest_pending_delivery",
            "delivery_receipts",
        ] {
            assert_eq!(
                before_add["result"][field], after_add["result"][field],
                "{field}"
            );
        }
        // Committed intent returns historical identities before consulting renamed labels.
        let mut renamed: Vec<ObservedPane> = panes();
        for pane in &mut renamed {
            if pane.pane_id.starts_with("work-") {
                pane.label = Some(format!("renamed-{}", pane.pane_id));
            }
        }
        worker
            .report_observations(
                4,
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: renamed,
                    ..Default::default()
                })),
            )
            .await
            .unwrap();
        let before_add_replay = source_history().await;
        let replay_add = invoke_seated("lead-pane", add_args).await.unwrap();
        assert!(replay_add.status.success(), "{replay_add:?}");
        assert_eq!(replay_add.stdout, added.stdout);
        assert_eq!(
            before_add_replay,
            source_history().await,
            "member-add replay must not append seats or any source Run event"
        );
        let mut changed_add = add_args.to_vec();
        let first_selection = if addition == Addition::New { 5 } else { 3 };
        changed_add[first_selection] = "helper-1@other-label";
        let changed = invoke_seated("lead-pane", &changed_add).await.unwrap();
        assert!(!changed.status.success() && changed.stdout.is_empty());
        assert!(String::from_utf8_lossy(&changed.stderr).contains("ledger_command_conflict"));
        let occupied = invoke_seated(
            "lead-pane",
            &[
                "member",
                "add",
                "--add",
                "helper-1@work-a",
                "--command-id",
                "occupied-role",
            ],
        )
        .await
        .unwrap();
        assert!(!occupied.status.success() && occupied.stdout.is_empty());
        let occupied: serde_json::Value = serde_json::from_slice(&occupied.stderr).unwrap();
        assert_eq!(occupied["code"], "member_add_role_unavailable");
        let team_show = format!("azami team show --team='{run}'");
        assert_eq!(occupied["next_commands"], serde_json::json!([team_show]));
        let unknown = invoke_seated(
            "lead-pane",
            &["member", "add", "--add", "missing-role@work-a"],
        )
        .await
        .unwrap();
        assert_eq!(unknown.status.code(), Some(2), "{unknown:?}");
        let unknown: serde_json::Value = serde_json::from_slice(&unknown.stderr).unwrap();
        assert_eq!(unknown["code"], "member_add_role_unknown");
        assert_eq!(unknown["next_commands"], serde_json::json!([team_show]));
        assert!(!unknown["message"].as_str().unwrap().contains("--new-role"));
        let operator_unknown = invoke(
            "lead-pane",
            &[
                "member",
                "add",
                "--operator",
                "--team",
                run,
                "--add",
                "missing-role@work-a",
            ],
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            operator_unknown.status.code(),
            Some(2),
            "{operator_unknown:?}"
        );
        let operator_unknown: serde_json::Value =
            serde_json::from_slice(&operator_unknown.stderr).unwrap();
        assert_eq!(
            operator_unknown["next_commands"][0],
            format!("{team_show} --operator")
        );
        worker
            .report_observations(
                5,
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: panes(),
                    ..Default::default()
                })),
            )
            .await
            .unwrap();
        for (index, name) in ["work-a", "work-b", "work-c", "work-d"].iter().enumerate() {
            let own = invoke_seated(&format!("{name}-pane"), &["task", "list"])
                .await
                .unwrap();
            assert!(own.status.success(), "{own:?}");
            let own: serde_json::Value = serde_json::from_slice(&own.stdout).unwrap();
            assert_eq!(
                own["result"]["contexts"][0]["actor"]["member_id"],
                added_json["result"]["added"][index]["member_id"]
            );
        }

        let pending = operator_status().await;
        let coordinator_inbox = ["task", "list", "--team", run, "--all"];
        let pending_ja =
            invoke_with_format("lead-pane", &["--lang", "ja"], &coordinator_inbox, None)
                .await
                .unwrap();
        assert!(pending_ja.status.success(), "{pending_ja:?}");
        let pending_ja = String::from_utf8(pending_ja.stdout).unwrap();
        assert!(pending_ja.contains("引き渡し結果が不明"), "{pending_ja}");
        for field in [
            r#""pending_deliveries":1"#,
            r#""deferred_deliveries":0"#,
            r#""latest_pending_delivery":{"delivery_id":"delivery:assign-fixture","task_id":"task:assign-fixture","reason_code":"handoff_outcome_unknown""#,
        ] {
            assert!(pending.contains(field), "{pending}");
        }

        let reason = DeliveryDeferralReason::NoEligibleNativeRoute;
        worker
            .report_delivery_deferral(ReportDeliveryDeferralRequest {
                command_id: "defer-fixture".into(),
                delivery_id: offer.delivery_id.clone(),
                reason: reason.into(),
                ..Default::default()
            })
            .await
            .unwrap();
        let deferred = operator_status().await;
        let latest_deferral = format!(
            r#""latest_delivery_deferral":{{"delivery_id":"delivery:assign-fixture","task_id":"task:assign-fixture","reason":{},"reason_code":"no_eligible_native_route","next_commands":["azami pane list --json"]}}"#,
            reason as i32
        );
        for field in [
            r#""pending_deliveries":0"#,
            r#""latest_pending_delivery":null"#,
            r#""deferred_deliveries":1"#,
            &latest_deferral,
        ] {
            assert!(deferred.contains(field), "{deferred}");
        }

        for (language, history, hint) in [
            (
                "en",
                "Past deferral",
                "Check the Worker log to learn why input could not be sent.",
            ),
            (
                "ja",
                "過去の延期記録",
                "入力を送れなかった理由は Worker のログで確認できます。",
            ),
        ] {
            let output = invoke_with_format(
                "lead-pane",
                &["--lang", language],
                &["team", "show", "--team", run],
                None,
            )
            .await
            .unwrap();
            assert!(output.status.success(), "{output:?}");
            let text = String::from_utf8(output.stdout).unwrap();
            assert!(text.contains("azami pane list --json"), "{text}");
            assert!(text.contains(hint), "{text}");
            assert!(text.contains(history), "{text}");
        }

        for args in [vec!["task", "list"], vec!["task", "list", "--team", run]] {
            let output = invoke("review-pane", &args, None).await.unwrap();
            assert!(output.status.success(), "{output:?}");
            let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(value["result"]["contexts"][0]["actor"]["team_id"], run);
            assert_eq!(
                value["result"]["contexts"][0]["actor"]["member_id"],
                "reviewer"
            );
            assert!(String::from_utf8_lossy(&output.stdout).contains("Review the change"));
        }
        let mismatch = invoke("review-pane", &["task", "list", "--member", "leader"], None)
            .await
            .unwrap();
        assert!(!mismatch.status.success());
        assert!(mismatch.stdout.is_empty());
        assert!(String::from_utf8_lossy(&mismatch.stderr).contains("invalid_arguments"));
        let inbox_args = ["task", "list", "--team", run];
        let inbox = invoke_with_format("review-pane", &["--lang", "en"], &inbox_args, None)
            .await
            .unwrap();
        assert!(inbox.status.success(), "{inbox:?}");
        let terminal = String::from_utf8(inbox.stdout).unwrap();
        assert!(
            terminal.contains("[Open] reviewer Review the change"),
            "{terminal}"
        );
        assert!(!terminal.contains("  Allowed paths:"), "{terminal}");
        let json = invoke_with_format("review-pane", &["--json"], &inbox_args, None)
            .await
            .unwrap();
        assert!(json.status.success(), "{json:?}");
        let json = String::from_utf8(json.stdout).unwrap();
        assert!(
            json.contains(r#""touching":["docs/review.md","README.md"]"#),
            "{json}"
        );
        assert!(
            json.contains(r#""acceptance":["Review recorded","Preserve the evidence"]"#),
            "{json}"
        );
        assert_eq!(delivered, expected_delivery);

        let japanese = invoke_with_format("review-pane", &["--lang", "ja"], &inbox_args, None)
            .await
            .unwrap();
        assert!(japanese.status.success(), "{japanese:?}");
        let japanese = String::from_utf8(japanese.stdout).unwrap();
        assert!(
            japanese.contains("[未完了] reviewer Review the change"),
            "{japanese}"
        );

        let close = |pane: &str, _member: &str| {
            invoke(
                pane,
                &[
                    "task",
                    "close",
                    "task:assign-fixture",
                    "--team",
                    run,
                    "--command-id",
                    "close-fixture",
                ],
                None,
            )
        };
        let no_result = close("lead-pane", "leader").await.unwrap();
        assert!(!no_result.status.success(), "{no_result:?}");
        let diagnostic = String::from_utf8_lossy(&no_result.stderr);
        assert!(diagnostic.contains("task_result_required"), "{diagnostic}");
        assert!(
            diagnostic.contains("azami task close --help"),
            "{diagnostic}"
        );

        let progress_args = [
            "task",
            "write",
            "--team",
            run,
            "--task",
            "task:assign-fixture",
            "--kind",
            "progress",
            "--command-id",
            "progress-fixture",
        ];
        let progress_body = "Review underway";
        if addition == Addition::Vacant {
            let command = "azami task write 'task:assign-fixture' --team='run:member-cli' -k progress -c 'progress-fixture'";
            for (observations, exit, code, reason, stage) in [
                (
                    vec![SnapshotReply::Unavailable],
                    8,
                    "client_unavailable",
                    "member_observation_unavailable",
                    "verification stopped at observation",
                ),
                (
                    // The shared preparation reads the initial observation and
                    // rechecks the binding before command execution.
                    vec![SnapshotReply::Reply, SnapshotReply::WaitForDisconnect],
                    7,
                    "client_deadline_exceeded",
                    "member_verification_timed_out",
                    "Verifying the Member seat timed out",
                ),
            ] {
                snapshot_replies.lock().unwrap().extend(observations);
                let failed = invoke("review-pane", &progress_args, Some(progress_body))
                    .await
                    .unwrap();
                assert_eq!(failed.status.code(), Some(exit), "{failed:?}");
                assert!(failed.stdout.is_empty(), "{failed:?}");
                let stderr = String::from_utf8(failed.stderr).unwrap();
                assert!(!stderr.contains(progress_body), "{stderr}");
                let diagnostic: serde_json::Value = serde_json::from_str(&stderr).unwrap();
                assert_eq!(diagnostic["code"], code);
                assert_eq!(diagnostic["exit_code"], exit);
                assert_eq!(diagnostic["retry_safe"], true);
                assert_eq!(diagnostic["next_commands"], serde_json::json!([command]));
                assert_eq!(diagnostic["diagnostic"]["reason"], reason);
                let message = diagnostic["message"].as_str().unwrap();
                assert!(message.contains(stage), "{message}");
                assert!(
                    message.contains("pass the original Report body on standard input"),
                    "{message}"
                );
                assert!(snapshot_replies.lock().unwrap().is_empty());
                assert!(
                    !source_history()
                        .await
                        .iter()
                        .any(|row| { row.entry.command_id.as_deref() == Some("progress-fixture") })
                );
            }
        }
        let progress = invoke("review-pane", &progress_args, Some(progress_body))
            .await
            .unwrap();
        assert!(progress.status.success(), "{progress:?}");

        let resume_result_wait = if addition == Addition::Vacant {
            let args = [
                "task",
                "wait",
                "task:assign-fixture",
                "task:missing-wait-fixture",
                "task:unvisited-wait-fixture",
                "--team",
                "member-cli",
                "--timeout",
                "3",
            ];
            let rejected = invoke("lead-pane", &args, None).await.unwrap();
            assert_eq!(rejected.status.code(), Some(6), "{rejected:?}");
            assert!(rejected.stdout.is_empty());
            let diagnostic: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(diagnostic["failed_task_id"], "task:missing-wait-fixture");
            assert!(
                diagnostic["message"]
                    .as_str()
                    .unwrap()
                    .contains("Remove the failed Task")
            );
            let cursor: serde_json::Value =
                serde_json::from_str(diagnostic["next_cursor"].as_str().unwrap()).unwrap();
            assert!(cursor["consumed"]["task:assign-fixture"].as_u64().unwrap() > 0);
            assert!(cursor["consumed"]["task:unvisited-wait-fixture"].is_null());
            let next = diagnostic["next_commands"][0].as_str().unwrap();
            assert!(!next.contains("task:missing-wait-fixture"));
            assert!(next.contains("task:unvisited-wait-fixture"));
            assert!(next.contains("--team='run:member-cli'"));

            let mut args = args.to_vec();
            args.push("--progress");
            let matched = invoke("lead-pane", &args, None).await.unwrap();
            assert!(matched.status.success(), "{matched:?}");
            let output: serde_json::Value = serde_json::from_slice(&matched.stdout).unwrap();
            assert_eq!(output["result"]["report_id"], "report:progress-fixture");
            Some(next.to_owned())
        } else {
            None
        };

        let wait = [
            "task",
            "wait",
            "task:assign-fixture",
            "--team",
            run,
            "--timeout",
            "1",
        ];
        let expired = invoke("lead-pane", &wait, None).await.unwrap();
        assert_eq!(expired.status.code(), Some(7), "{expired:?}");
        assert!(expired.stdout.is_empty());
        assert!(String::from_utf8_lossy(&expired.stderr).contains("task_wait_timeout"));
        snapshot_replies.lock().unwrap().extend([
            SnapshotReply::Reply,
            SnapshotReply::Reply,
            SnapshotReply::Replaced,
        ]);
        let replaced = invoke("lead-pane", &wait, None).await.unwrap();
        assert_eq!(replaced.status.code(), Some(15), "{replaced:?}");
        assert!(replaced.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&replaced.stderr).contains("client_member_credential_rejected")
        );
        assert!(snapshot_replies.lock().unwrap().is_empty());

        // Route only the report invocation through a loopback proxy that loses
        // the committed response, then returns Unavailable until the replacement
        // Server starts. The replacement accepts RPCs before the Worker reconnects.
        let proxy = AsyncTcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_origin = format!("http://{}", proxy.local_addr().unwrap());
        let proxy_target = azami_config::CredentialTarget::new(
            &proxy_origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        azami_config::CredentialStore::new(
            Some(fixture.directory.0.join("data/azami/credentials")),
            azami_config::OsKeyring,
        )
        .save_enrollment(&proxy_target, Ok(enrollment.credential))
        .unwrap();
        fixture.directory.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{proxy_origin}'\n[client]\nunary_deadline_ms = 10000\n"
            ),
        );
        let (committed, response_lost) = tokio::sync::oneshot::channel();
        let (unavailable, retry_observed) = tokio::sync::oneshot::channel();
        let (preparation, preparation_before_worker) = tokio::sync::oneshot::channel();
        let replacing = Arc::new(AtomicBool::new(false));
        let proxy_replacing = Arc::clone(&replacing);
        let miss_recovery = Arc::new(AtomicBool::new(false));
        let proxy_miss_recovery = Arc::clone(&miss_recovery);
        enum ReportFault {
            LoseReply,
            Forward,
            ServerDeadline(tokio::sync::oneshot::Sender<()>),
            ClientDeadline(tokio::sync::oneshot::Sender<()>),
        }
        const TRUNCATED_REPORT_REPLY: &[u8] =
            b"HTTP/1.1 200 OK\r\nContent-Type: application/proto\r\nContent-Length: 2\r\nConnection: close\r\n\r\n\x00";
        let (report_faults, mut pending_faults) = tokio::sync::mpsc::unbounded_channel();
        let backend = fixture.listeners.api_address();
        let mut proxy = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let mut reject_initial_preparation = true;
            let mut committed = Some(committed);
            let mut unavailable = Some(unavailable);
            let mut preparation = Some(preparation);
            let mut committed_report_body = None;
            let mut injecting_report_faults = false;
            let mut first_attempt = None;
            loop {
                let (stream, _) = proxy.accept().await.unwrap();
                let mut frontend = BufReader::new(stream);
                let mut headers = String::new();
                let mut line = String::new();
                let mut length = 0;
                loop {
                    line.clear();
                    assert_ne!(frontend.read_line(&mut line).await.unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse().unwrap();
                        }
                        if name.eq_ignore_ascii_case("connection")
                            || name.eq_ignore_ascii_case("host")
                        {
                            continue;
                        }
                    }
                    headers.push_str(&line);
                }
                let mut body = vec![0; length];
                frontend.read_exact(&mut body).await.unwrap();
                if proxy_miss_recovery.load(Ordering::Acquire)
                    && headers.starts_with("POST /azami.v1.WorkerService/PrepareFormationEntry ")
                {
                    // Buf serialization emits the last field (reconcile_only,
                    // protobuf bool field 9) only when the request is lookup-only.
                    if body.ends_with(&[0x48, 1]) {
                        assert!(
                            body.windows(b"report-fixture".len())
                                .any(|bytes| bytes == b"report-fixture")
                        );
                        assert!(proxy_miss_recovery.swap(false, Ordering::AcqRel));
                        let error = r#"{"code":"failed_precondition","message":"formation_outcome_unknown"}"#;
                        let response = format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{error}",
                            error.len()
                        );
                        frontend.write_all(response.as_bytes()).await.unwrap();
                        continue;
                    }
                }
                if reject_initial_preparation
                    && headers.starts_with("POST /azami.v1.WorkerService/PrepareFormationEntry ")
                {
                    reject_initial_preparation = false;
                    frontend.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
                    continue;
                }
                if proxy_replacing.load(Ordering::Acquire) {
                    frontend.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
                    if let Some(unavailable) = unavailable.take() {
                        unavailable.send(()).unwrap();
                    }
                    continue;
                }
                let is_report =
                    headers.starts_with("POST /azami.v1.WorkerService/ExecuteFormationEntry ");
                if is_report {
                    let fault = pending_faults.try_recv();
                    if let Ok(fault) = &fault {
                        let timeout_ms = headers
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("connect-timeout-ms")
                                    .then(|| value.trim().parse::<u64>().unwrap())
                            })
                            .expect("Report requests carry the remaining invocation budget");
                        let remaining = Duration::from_millis(timeout_ms);
                        if matches!(fault, ReportFault::LoseReply) {
                            first_attempt = Some((tokio::time::Instant::now(), remaining));
                        } else {
                            let (started, original) = first_attempt.unwrap();
                            let elapsed = started.elapsed();
                            // Allow for rounding and local proxy receive latency.
                            let tolerance = Duration::from_millis(75);
                            assert!(
                                remaining <= original
                                    && remaining <= original.saturating_sub(elapsed) + tolerance,
                                "Report recovery extended the budget: {original:?} originally, {elapsed:?} elapsed, {remaining:?} remaining",
                            );
                        }
                    }
                    match fault {
                        Ok(ReportFault::Forward) => {
                            assert_eq!(committed_report_body.as_ref(), Some(&body));
                        }
                        Ok(fault) => {
                            injecting_report_faults = true;
                            // Only inject faults into replays of the Report whose
                            // successful response we already saw from the Server.
                            assert_eq!(committed_report_body.as_ref(), Some(&body));
                            match fault {
                                ReportFault::Forward => unreachable!("handled above"),
                                ReportFault::LoseReply => {
                                    // Spend part of the invocation budget so a reset
                                    // is distinguishable from wire timing noise.
                                    tokio::time::sleep(Duration::from_millis(250)).await;
                                    frontend.write_all(TRUNCATED_REPORT_REPLY).await.unwrap();
                                }
                                ReportFault::ServerDeadline(observed) => {
                                    let error = r#"{"code":"deadline_exceeded"}"#;
                                    let response = format!(
                                        "HTTP/1.1 504 Gateway Timeout\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{error}",
                                        error.len()
                                    );
                                    frontend.write_all(response.as_bytes()).await.unwrap();
                                    observed.send(()).unwrap();
                                }
                                ReportFault::ClientDeadline(observed) => {
                                    assert_eq!(frontend.read(&mut [0]).await.unwrap(), 0);
                                    observed.send(()).unwrap();
                                }
                            }
                            continue;
                        }
                        Err(error) => assert!(
                            !injecting_report_faults,
                            "unexpected Report attempt after a terminal fault: {error}"
                        ),
                    }
                }
                headers.push_str(&format!("Host: {backend}\r\nConnection: close\r\n\r\n"));
                let mut upstream = tokio::net::TcpStream::connect(backend).await.unwrap();
                upstream.write_all(headers.as_bytes()).await.unwrap();
                upstream.write_all(&body).await.unwrap();
                let mut response = Vec::new();
                upstream.read_to_end(&mut response).await.unwrap();
                if is_report && let Some(committed) = committed.take() {
                    assert!(response.starts_with(b"HTTP/1.1 200 "), "{response:?}");
                    committed_report_body = Some(body);
                    proxy_replacing.store(true, Ordering::Release);
                    frontend.write_all(TRUNCATED_REPORT_REPLY).await.unwrap();
                    drop(frontend);
                    committed.send(()).unwrap();
                } else {
                    if committed.is_none()
                        && headers
                            .starts_with("POST /azami.v1.WorkerService/PrepareFormationEntry ")
                        && let Some(preparation) = preparation.take()
                    {
                        let status = response.split(|byte| *byte == b'\n').next().unwrap();
                        preparation
                            .send(String::from_utf8_lossy(status).into_owned())
                            .unwrap();
                    }
                    let _ = frontend.write_all(&response).await;
                }
            }
        });

        let report_args = [
            "task",
            "write",
            "--team",
            run,
            "--task",
            "task:assign-fixture",
            "--kind",
            "result",
            "--command-id",
            "report-fixture",
        ];
        let mut reported = invoke("review-pane", &report_args, Some("Review complete"));
        tokio::select! {
            received = timeout(Duration::from_secs(5), response_lost) => {
                received.expect("the Report should reach the original server").unwrap();
            }
            output = &mut reported => panic!("Report exited before the reply was lost: {:?}", output.unwrap()),
        }
        heartbeat.finish().await;
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        tokio::select! {
            observed = timeout(Duration::from_secs(5), retry_observed) => {
                observed.expect("the Report must retry during the outage").unwrap();
            }
            output = &mut reported => panic!("Report exited during the outage: {:?}", output.unwrap()),
        }
        let server = fixture.start().await;
        replacing.store(false, Ordering::Release);
        let preparation_status = tokio::select! {
            biased;
            status = timeout(Duration::from_secs(5), preparation_before_worker) => {
                status.expect("the Report should retry before the Worker reconnects").unwrap()
            }
            output = &mut reported => panic!("Report exited before Member preparation: {:?}", output.unwrap()),
        };
        assert!(
            preparation_status.starts_with("HTTP/1.1 200 "),
            "the new Server must accept the verified seat before Worker observation: {preparation_status:?}"
        );
        let wrong_author = timeout(
            Duration::from_secs(5),
            invoke(
                "lead-pane",
                &[
                    "task",
                    "write",
                    "--team",
                    run,
                    "--task",
                    "task:assign-fixture",
                    "--kind",
                    "progress",
                    "--command-id",
                    "unauthorized-during-replacement",
                ],
                Some("This is outside the caller's Task authority"),
            ),
        )
        .await
        .expect("a genuine denial must not wait for the Worker")
        .unwrap();
        assert_eq!(wrong_author.status.code(), Some(6), "{wrong_author:?}");
        assert!(wrong_author.stdout.is_empty());
        assert!(
            !String::from_utf8_lossy(&wrong_author.stderr)
                .contains("This is outside the caller's Task authority")
        );
        let reported = timeout(Duration::from_secs(12), reported)
            .await
            .expect("the original Report must recover before the Worker reconnects")
            .unwrap();
        assert!(reported.status.success(), "{reported:?}");
        assert!(String::from_utf8_lossy(&reported.stdout).contains("report:report-fixture"));

        let worker = worker_client
            .connect_input_worker(report(), true)
            .await
            .unwrap();
        let heartbeat = FixtureHeartbeat::start(&worker);
        worker
            .report_observations(
                1,
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: panes(),
                    ..Default::default()
                })),
            )
            .await
            .unwrap();
        let mut offers = worker.subscribe_deliveries().await.unwrap();

        // Lose the acknowledged reply and then exercise both ways a lookup
        // can reach its deadline. The fault order does not depend on Server timing.
        fixture.directory.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{proxy_origin}'\n[client]\nunary_deadline_ms = 1500\n"
            ),
        );
        let next = format!(
            r#""next_commands":["azami task read 'task:assign-fixture' --team='{run}' --history"]"#
        );
        for server_deadline in [true, false] {
            let (observed, terminal_fault) = tokio::sync::oneshot::channel();
            report_faults.send(ReportFault::LoseReply).unwrap();
            let fault = if server_deadline {
                ReportFault::ServerDeadline(observed)
            } else {
                ReportFault::ClientDeadline(observed)
            };
            report_faults.send(fault).unwrap();
            let retry_deadline = server_deadline.then(|| {
                // An immediate server timeout leaves time for the one exact
                // replay. Hold that request until the original client deadline.
                let (observed, deadline) = tokio::sync::oneshot::channel();
                report_faults
                    .send(ReportFault::ClientDeadline(observed))
                    .unwrap();
                deadline
            });
            let exhausted = tokio::select! {
                biased;
                result = &mut proxy => panic!("Report proxy exited: {result:?}"),
                output = timeout(Duration::from_secs(5), async {
                    let output = invoke("review-pane", &report_args, Some("Review complete"))
                        .await
                        .unwrap();
                    terminal_fault.await.unwrap();
                    if let Some(deadline) = retry_deadline {
                        deadline.await.unwrap();
                    }
                    output
                }) => output.expect("Report recovery must use the original deadline"),
            };
            assert_eq!(exhausted.status.code(), Some(9), "{exhausted:?}");
            assert!(exhausted.stdout.is_empty(), "{exhausted:?}");
            let diagnostic = String::from_utf8(exhausted.stderr).unwrap();
            for field in [
                r#""code":"client_outcome_unknown""#,
                r#""retry_safe":false"#,
                "report-fixture",
                &next,
            ] {
                assert!(diagnostic.contains(field), "{diagnostic}");
            }
            assert!(!diagnostic.contains("Review complete"), "{diagnostic}");
            assert!(
                diagnostic.contains(r#""retry_same_command":"azami task write "#),
                "{diagnostic}"
            );
        }
        miss_recovery.store(true, Ordering::Release);
        report_faults.send(ReportFault::LoseReply).unwrap();
        report_faults.send(ReportFault::Forward).unwrap();
        let recovered = tokio::select! {
            biased;
            result = &mut proxy => panic!("Report proxy exited: {result:?}"),
            output = invoke("review-pane", &report_args, Some("Review complete")) => output.unwrap(),
        };
        assert!(!miss_recovery.load(Ordering::Acquire));
        assert!(recovered.status.success(), "{recovered:?}");
        assert!(String::from_utf8_lossy(&recovered.stdout).contains("report:report-fixture"));
        miss_recovery.store(true, Ordering::Release);
        let explicit_lookup = [
            "task",
            "write",
            "--team",
            run,
            "--kind",
            "result",
            "--command-id",
            "report-fixture",
        ];
        let unresolved = tokio::select! {
            biased;
            result = &mut proxy => panic!("Report proxy exited: {result:?}"),
            output = invoke("review-pane", &explicit_lookup, Some("Review complete")) => output.unwrap(),
        };
        assert!(!miss_recovery.load(Ordering::Acquire));
        assert_eq!(unresolved.status.code(), Some(9), "{unresolved:?}");
        let diagnostic = String::from_utf8(unresolved.stderr).unwrap();
        assert!(diagnostic.contains("report-fixture"), "{diagnostic}");
        assert!(diagnostic.contains(r#""retry_safe":false"#), "{diagnostic}");
        assert!(!diagnostic.contains("azami task write"), "{diagnostic}");
        proxy.abort();
        assert!(proxy.await.unwrap_err().is_cancelled());
        assert_eq!(
            source_history()
                .await
                .iter()
                .filter(|row| {
                    row.entry.command_id.as_deref() == Some("report-fixture")
                        && matches!(
                            row.entry.event.transition,
                            azami_formation::RunTransition::RecordReport { .. }
                        )
                })
                .count(),
            1,
            "the same Report is recorded once across lookup and replay",
        );
        fixture.directory.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 1200\n",
                fixture.origin
            ),
        );

        let status = invoke("review-pane", &["team", "show", "--team", run], None)
            .await
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        assert!(String::from_utf8_lossy(&status.stdout).contains(run));
        assert!(String::from_utf8_lossy(&status.stdout).contains(r#""open_tasks":1"#));

        let history = [
            "task",
            "read",
            "task:assign-fixture",
            "--team",
            run,
            "--page-size",
            "1",
        ];
        let before_read = source_history().await;
        if let Some(resume) = resume_result_wait {
            // Execute the exact diagnostic, including its quoted cursor, in the
            // same pane as the rejected wait. The Result is now recorded.
            let script = format!("azami() {{ \"$AZAMI_TEST_BINARY\" \"$@\"; }}\n{resume}");
            let mut shell = std::process::Command::new("/bin/sh");
            shell
                .env_clear()
                .current_dir(&fixture.directory.0)
                .env("AZAMI_TEST_BINARY", env!("CARGO_BIN_EXE_azami"))
                .env("XDG_CONFIG_HOME", fixture.directory.0.join("xdg"))
                .env("XDG_DATA_HOME", fixture.directory.0.join("data"))
                .env("HERDR_PANE_ID", "lead-pane")
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args(["-c", &script]);
            let output = tokio::task::spawn_blocking(move || shell.output().unwrap())
                .await
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let stdout = String::from_utf8(output.stdout).unwrap();
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(stdout.contains("report:report-fixture"), "{stdout}");
            assert!(!stdout.contains("report:progress-fixture"), "{stdout}");
            assert!(!stderr.contains("report:progress-fixture"), "{stderr}");
        }

        // The new Task noun composes the existing authorized Report read.
        // A second target remains unconfirmed when the first already matches.
        let wait_args = [
            "task",
            "wait",
            "task:assign-fixture",
            "task:unconfirmed",
            "--team",
            run,
            "--timeout",
            "5",
        ];
        let waited = invoke("lead-pane", &wait_args, None).await.unwrap();
        assert!(waited.status.success(), "{waited:?}");
        let text = String::from_utf8(waited.stdout).unwrap();
        assert!(text.contains(r#""kind":"result""#), "{text}");
        assert!(
            text.contains(r#""unconfirmed_task_ids":["task:unconfirmed"]"#),
            "{text}"
        );
        assert!(text.contains("observed_progress"), "{text}");
        assert!(text.contains(r#""body":"Review complete""#), "{text}");
        assert!(!text.contains(r#""body":"Review underway""#), "{text}");
        let mut progress_args = wait_args.to_vec();
        progress_args.push("--progress");
        let progress = invoke("lead-pane", &progress_args, None).await.unwrap();
        assert!(progress.status.success(), "{progress:?}");
        let text = String::from_utf8(progress.stdout).unwrap();
        assert!(
            text.contains(r#""report_id":"report:progress-fixture""#),
            "{text}"
        );
        assert!(text.contains(r#""kind":"progress""#), "{text}");
        assert_only_existing_notice_progress(&before_read, &source_history().await);
        let first = invoke("lead-pane", &history, None).await.unwrap();
        assert!(first.status.success(), "{first:?}");
        let first = String::from_utf8(first.stdout).unwrap();
        for field in [
            r#""report_id":"report:progress-fixture""#,
            r#""member_id":"reviewer""#,
            r#""kind":"progress""#,
            r#""body":"Review underway""#,
        ] {
            assert!(first.contains(field), "{first}");
        }
        assert!(!first.contains("Review complete"), "{first}");
        let token = first
            .split_once(r#""next_page_token":""#)
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        assert!(!token.is_empty());
        let mut second_page = history.to_vec();
        second_page.extend(["--page-token", token]);
        let second = invoke("lead-pane", &second_page, None).await.unwrap();
        assert!(second.status.success(), "{second:?}");
        let second = String::from_utf8(second.stdout).unwrap();
        for field in [
            r#""report_id":"report:report-fixture""#,
            r#""kind":"result""#,
            r#""body":"Review complete""#,
            r#""next_page_token":null"#,
        ] {
            assert!(second.contains(field), "{second}");
        }
        assert!(!second.contains("Review underway"), "{second}");
        let terminal = invoke_with_format("lead-pane", &["--lang", "ja"], &second_page, None)
            .await
            .unwrap();
        assert!(terminal.status.success(), "{terminal:?}");
        let terminal = String::from_utf8(terminal.stdout).unwrap();
        assert!(terminal.contains("結果"), "{terminal}");
        assert!(terminal.contains("Review complete"), "{terminal}");
        let wrong_pane = invoke("work-a-pane", &history, None).await.unwrap();
        assert!(!wrong_pane.status.success(), "{wrong_pane:?}");
        assert!(wrong_pane.stdout.is_empty(), "{wrong_pane:?}");
        assert_only_existing_notice_progress(&before_read, &source_history().await);

        // Execute the exact command delivered by the Worker, including its quoting.
        // A shell function routes the public executable name to this test binary.
        let delivery_report = delivered
            .lines()
            .find_map(|line| line.strip_prefix("Report (stdin): "))
            .unwrap();
        let script = format!("azami() {{ \"$AZAMI_TEST_BINARY\" \"$@\"; }}\n{delivery_report}");
        let mut shell = std::process::Command::new("/bin/sh");
        shell
            .env_clear()
            .current_dir(&fixture.directory.0)
            .env("AZAMI_TEST_BINARY", env!("CARGO_BIN_EXE_azami"))
            .env("XDG_CONFIG_HOME", fixture.directory.0.join("xdg"))
            .env("XDG_DATA_HOME", fixture.directory.0.join("data"))
            .env("HERDR_PANE_ID", "review-pane")
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .args(["-c", &script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let sent = tokio::task::spawn_blocking(move || {
            let mut child = shell.spawn().unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(b"Verified the delivered report command")
                .unwrap();
            child.wait_with_output().unwrap()
        })
        .await
        .unwrap();
        assert!(sent.status.success(), "{sent:?}");
        let recorded = invoke(
            "lead-pane",
            &["task", "read", "task:assign-fixture", "--team", run],
            None,
        )
        .await
        .unwrap();
        assert!(recorded.status.success(), "{recorded:?}");
        assert!(
            String::from_utf8_lossy(&recorded.stdout)
                .contains("Verified the delivered report command")
        );

        let unauthorized = close("review-pane", "reviewer").await.unwrap();
        assert!(!unauthorized.status.success(), "{unauthorized:?}");
        assert!(unauthorized.stdout.is_empty(), "{unauthorized:?}");
        if addition == Addition::Vacant {
            Box::pin(async {
                for (language, label) in [("en", "Result submitted"), ("ja", "結果提出済み")]
                {
                    let output =
                        invoke_with_format("lead-pane", &["--lang", language], &inbox_args, None)
                            .await
                            .unwrap();
                    assert!(output.status.success(), "{output:?}");
                    let output = String::from_utf8(output.stdout).unwrap();
                    assert!(
                        output.contains(&format!("[{label}] reviewer Review the change")),
                        "{output}"
                    );
                    assert!(!output.contains("turn_started"), "{output}");
                }
                let output = invoke("lead-pane", &inbox_args, None).await.unwrap();
                assert!(output.status.success(), "{output:?}");
                let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                let entries = body["result"]["contexts"][0]["result"]["entries"]
                    .as_array()
                    .unwrap();
                let [entry] = entries
                    .iter()
                    .filter(|entry| entry["task_id"] == "task:assign-fixture")
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap();
                assert_eq!(entry["status"], "result_submitted");
                assert_eq!(entry["assignee_member_id"], "reviewer");
            })
            .await;
        }
        let closed = close("lead-pane", "leader").await.unwrap();
        assert!(closed.status.success(), "{closed:?}");
        let result = String::from_utf8_lossy(&closed.stdout);
        assert!(
            result.contains(r#""task_id":"task:assign-fixture""#),
            "{result}"
        );
        assert!(
            result.contains(r#""command_id":"close-fixture""#),
            "{result}"
        );
        let replayed = close("lead-pane", "leader").await.unwrap();
        assert!(replayed.status.success(), "{replayed:?}");
        assert_eq!(replayed.stdout, closed.stdout);
        if addition == Addition::Vacant {
            Box::pin(async {
                let history = invoke_with_format(
                    "lead-pane",
                    &["--lang", "en"],
                    &["task", "list", "--team", run, "--all"],
                    None,
                )
                .await
                .unwrap();
                assert!(history.status.success(), "{history:?}");
                let history = String::from_utf8(history.stdout).unwrap();
                assert!(
                    history.contains("[Closed] reviewer Review the change"),
                    "{history}"
                );
                let open = invoke_with_format("review-pane", &["--lang", "ja"], &inbox_args, None)
                    .await
                    .unwrap();
                assert!(open.status.success(), "{open:?}");
                assert!(
                    String::from_utf8_lossy(&open.stdout).contains("未完了の Task はありません。")
                );
            })
            .await;
        }

        let status = invoke("lead-pane", &["team", "show", "--team", run], None)
            .await
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        assert!(String::from_utf8_lossy(&status.stdout).contains(r#""open_tasks":0"#));
        let mut assign_input = assign;
        *assign_input.last_mut().unwrap() = "assign-input-fixture";
        let assigned = invoke("lead-pane", &assign_input, None).await.unwrap();
        assert!(assigned.status.success(), "{assigned:?}");
        let is_formation_notice = |offer: &azami_client::Delivery| {
            offer.purpose.as_known() == Some(azami_client::DeliveryPurpose::TeamMessage)
                && offer
                    .delivery_id
                    .starts_with("delivery:message:formation-notice:")
        };
        let offer = timeout(Duration::from_secs(2), async {
            loop {
                let offer = offers.receive().await.unwrap().unwrap();
                // Reconnecting can offer an outstanding seating Message alongside the Task.
                if !is_formation_notice(&offer) {
                    break offer;
                }
            }
        })
        .await
        .unwrap();
        let delivery = offer.delivery_id.as_str();
        assert_eq!(delivery, "delivery:assign-input-fixture");

        let report = invoke(
            "review-pane",
            &[
                "task",
                "write",
                "--team",
                run,
                "--task",
                "task:assign-input-fixture",
                "--kind",
                "progress",
            ],
            Some("Input outcome could not be verified"),
        )
        .await
        .unwrap();
        assert!(report.status.success(), "{report:?}");
        let session = r#"["fixture","codex","review-session"]"#;
        use sha2::{Digest as _, Sha256};
        let reference = "a1b2c3d4";
        let reference_digest = Sha256::digest(reference).to_vec();
        let bind = worker
            .bind_delivery_session_with_reference(BindDeliverySessionRequest {
                command_id: "bind-input-fixture".into(),
                delivery_id: delivery.into(),
                session_id: session.into(),
                token_digest: vec![7; 32],
                short_reference_digest: reference_digest.clone(),
                native_session_id: Some("review-session".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(bind.short_reference_registered);
        worker
            .begin_delivery_input(delivery, session, &bind.event_id)
            .await
            .unwrap();

        // Model a Claude Code approval that may have expired after input
        // admission. There is no Receipt or provider evidence in the Ledger.
        let status_command = ["team", "show", "--team", run];
        let (pending_en, pending_ja, pending_json, inbox_json) = tokio::join!(
            invoke_with_format("lead-pane", &["--lang", "en"], &status_command, None),
            invoke_with_format("lead-pane", &["--lang", "ja"], &coordinator_inbox, None),
            invoke_with_format(
                "lead-pane",
                &["--lang", "ja", "--json"],
                &status_command,
                None
            ),
            invoke("lead-pane", &coordinator_inbox, None),
        );
        let read = |output: Result<std::process::Output, tokio::task::JoinError>| {
            let output = output.unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        let pending_en = read(pending_en);
        let pending_ja = read(pending_ja);
        assert!(
            pending_en.contains("If the target is a Claude Code pane"),
            "{pending_en}"
        );
        assert!(pending_ja.contains("元のメッセージ1件"), "{pending_ja}");
        let recovery_guidance = [
            "5 minutes by default",
            "Check Receipts for this Delivery",
            "Do not resend based on silence",
            "azami team abandon-input",
            "input reservation and grace period",
            "check whether it has already started in the target pane",
            "azami task list",
            "azami task write",
        ];
        for fragment in recovery_guidance {
            assert!(pending_en.contains(fragment), "{pending_en}");
        }
        for fragment in [
            "既定は5分",
            "この Delivery の Receipt",
            "再送しない",
            "azami team abandon-input",
            "入力の予約期限と猶予期間",
            "対象のペインですでに作業が始まっていないか確認",
            "azami task list",
            "azami task write",
        ] {
            assert!(pending_ja.contains(fragment), "{pending_ja}");
        }
        let pending_json = read(pending_json);
        let inbox_json = read(inbox_json);
        for (json, notice_key) in [
            (pending_json, r#""latest_pending_delivery":{"#),
            (inbox_json, r#""pending_delivery":{"#),
        ] {
            let Some((notice, _)) = json
                .split_once(notice_key)
                .and_then(|(_, rest)| rest.split_once('}'))
            else {
                panic!("Expected a pending Delivery notice: {json}");
            };
            for field in [
                r#""delivery_id":"delivery:assign-input-fixture""#,
                r#""task_id":"task:assign-input-fixture""#,
                r#""reason_code":"handoff_outcome_unknown""#,
                r#""guidance":"If the target is a Claude Code pane"#,
                "approve the original message once",
            ] {
                assert!(notice.contains(field), "{notice}");
            }
            for fragment in recovery_guidance {
                assert!(notice.contains(fragment), "{notice}");
            }
            assert!(json.contains(r#""delivery_receipts":[]"#), "{json}");
        }

        let close_pending = ["task", "close", "task:assign-input-fixture", "--team", run];
        let (close_json, close_en, close_ja) = tokio::join!(
            invoke("lead-pane", &close_pending, None),
            invoke_with_format("lead-pane", &["--lang", "en"], &close_pending, None),
            invoke_with_format("lead-pane", &["--lang", "ja"], &close_pending, None),
        );
        let close_json = close_json.unwrap();
        assert_eq!(close_json.status.code(), Some(5), "{close_json:?}");
        assert!(close_json.stdout.is_empty());
        let report: serde_json::Value = serde_json::from_slice(&close_json.stderr).unwrap();
        assert_eq!(report["code"], "delivery_input_unresolved");
        assert_eq!(report["unresolved_delivery_id"], delivery);
        assert_eq!(report["retry_safe"], false);
        assert_eq!(
            report["next_commands"],
            serde_json::json!([format!("azami team show --team='{run}'")])
        );
        for (output, wait, retry) in [
            (
                close_en,
                "Check the Receipt with the command below",
                "run the same command again once it is recorded",
            ),
            (
                close_ja,
                "下のコマンドで Receipt を確かめ",
                "記録されていたら同じコマンドをもう一度",
            ),
        ] {
            let output = output.unwrap();
            assert_eq!(output.status.code(), Some(5), "{output:?}");
            let diagnostic = String::from_utf8(output.stderr).unwrap();
            for expected in [
                delivery,
                wait,
                retry,
                "azami team abandon-input --help",
                "azami team show",
            ] {
                assert!(diagnostic.contains(expected), "{diagnostic}");
            }
            assert!(
                !diagnostic.contains("azami task close --help"),
                "{diagnostic}"
            );
        }

        let blocked_cancel = invoke(
            "lead-pane",
            &[
                "task",
                "cancel",
                "task:assign-input-fixture",
                "--team",
                run,
                "--reason",
                "No further work is needed",
            ],
            None,
        )
        .await
        .unwrap();
        assert_eq!(blocked_cancel.status.code(), Some(5), "{blocked_cancel:?}");
        let diagnostic = String::from_utf8(blocked_cancel.stderr).unwrap();
        assert!(
            diagnostic.contains(r#""code":"delivery_input_unresolved""#),
            "{diagnostic}"
        );
        assert!(
            diagnostic.contains(r#""unresolved_delivery_id":"delivery:assign-input-fixture""#),
            "{diagnostic}"
        );

        let abandon = [
            "team",
            "abandon-input",
            "--team",
            run,
            "--delivery",
            reference,
            "--reason",
            "The Worker could not confirm the input",
            "--command-id",
            "abandon-fixture",
        ];
        let operator_abandon: Vec<_> = abandon.iter().copied().chain(["--operator"]).collect();
        let (early, early_en, early_ja) = tokio::join!(
            invoke("lead-pane", &operator_abandon, None),
            invoke_with_format("lead-pane", &["--lang", "en"], &abandon, None),
            invoke_with_format("lead-pane", &["--lang", "ja"], &abandon, None),
        );
        let early = early.unwrap();
        assert_eq!(early.status.code(), Some(5), "{early:?}");
        assert!(early.stdout.is_empty(), "{early:?}");
        let diagnostic = String::from_utf8(early.stderr).unwrap();
        let report: serde_json::Value = serde_json::from_str(&diagnostic).unwrap();
        assert_eq!(report["code"], "delivery_input_lease_active");
        assert_eq!(report["retry_safe"], true);
        assert_eq!(
            report["next_commands"],
            serde_json::json!(["azami team show --team='run:member-cli' --operator"])
        );
        let deadline = report["abandon_after_unix_ms"].as_u64().unwrap();
        for (output, prefix, suffix) in [
            (
                early_en,
                "Wait about ",
                " s, then run the same command again.",
            ),
            (
                early_ja,
                "あと約 ",
                " 秒待って、同じコマンドを再実行してください。",
            ),
        ] {
            let output = output.unwrap();
            assert_eq!(output.status.code(), Some(5), "{output:?}");
            let terminal = String::from_utf8(output.stderr).unwrap();
            assert!(
                terminal.contains("next: azami team show --team='run:member-cli'"),
                "{terminal}"
            );
            let seconds = terminal
                .lines()
                .filter_map(|line| line.strip_prefix(prefix))
                .find_map(|line| line.strip_suffix(suffix))
                .unwrap_or_else(|| panic!("{terminal}"))
                .parse::<u64>()
                .unwrap();
            assert!((1..=7).contains(&seconds), "{terminal}");
        }

        let now = std::time::SystemTime::now();
        let available = std::time::UNIX_EPOCH + Duration::from_millis(deadline);
        let remaining = available.duration_since(now).unwrap_or_default();
        assert!(remaining <= Duration::from_millis(6_001), "{diagnostic}");
        tokio::time::sleep(remaining).await;

        let before = source_history().await;
        let mut wrong_team = abandon;
        wrong_team[3] = "run:another-team";
        let (wrong_member, wrong_team) = tokio::join!(
            invoke_seated("review-pane", &abandon),
            invoke_seated("lead-pane", &wrong_team),
        );
        let wrong_member = wrong_member.unwrap();
        let wrong_team = wrong_team.unwrap();
        assert_eq!(wrong_member.status.code(), Some(6), "{wrong_member:?}");
        assert!(!wrong_team.status.success(), "{wrong_team:?}");
        assert_eq!(source_history().await, before);

        let abandoned = invoke_seated("lead-pane", &abandon).await.unwrap();
        assert!(abandoned.status.success(), "{abandoned:?}");
        let outcome = String::from_utf8_lossy(&abandoned.stdout);
        assert!(
            outcome.contains(r#""delivery_id":"delivery:assign-input-fixture""#),
            "{outcome}"
        );
        let mut full_reference = abandon;
        full_reference[5] = delivery;
        let replay = invoke_seated("lead-pane", &full_reference).await.unwrap();
        assert!(replay.status.success(), "{replay:?}");
        assert_eq!(replay.stdout, abandoned.stdout);
        let mut another_command = abandon;
        another_command[9] = "abandon-already-resolved";
        let resolved = invoke_seated("lead-pane", &another_command).await.unwrap();
        assert_eq!(resolved.status.code(), Some(5), "{resolved:?}");
        let after = source_history().await;
        let [event] = &after[before.len()..] else {
            panic!("expected exactly one event after abandoning and replaying");
        };
        assert_eq!(event.entry.command_id.as_deref(), Some("abandon-fixture"));
        assert_eq!(event.entry.actor.member.as_ref().unwrap().0, "leader");
        let status = operator_status().await;
        for field in [
            r#""abandoned_deliveries":1"#,
            r#""latest_pending_delivery":null"#,
            r#""reason_code":"coordinator_reported_unknown_outcome""#,
            r#""detail":"The Worker could not confirm the input""#,
        ] {
            assert!(status.contains(field), "{status}");
        }
        let inbox = invoke("lead-pane", &coordinator_inbox, None).await.unwrap();
        assert!(inbox.status.success(), "{inbox:?}");
        let inbox = String::from_utf8(inbox.stdout).unwrap();
        assert!(inbox.contains(r#""delivery_abandonment":{"#), "{inbox}");
        assert!(!inbox.contains(r#""guidance""#), "{inbox}");
        assert!(
            inbox.contains(r#""reason_code":"coordinator_reported_unknown_outcome""#),
            "{inbox}"
        );
        let inbox_ja = invoke_with_format("lead-pane", &["--lang", "ja"], &coordinator_inbox, None)
            .await
            .unwrap();
        assert!(inbox_ja.status.success(), "{inbox_ja:?}");
        let inbox_ja = String::from_utf8(inbox_ja.stdout).unwrap();
        assert!(inbox_ja.contains("放棄"), "{inbox_ja}");
        assert!(
            inbox_ja.contains("The Worker could not confirm the input"),
            "{inbox_ja}"
        );
        let assignee_status = invoke("review-pane", &["team", "show", "--team", run], None)
            .await
            .unwrap();
        assert!(assignee_status.status.success(), "{assignee_status:?}");
        let assignee_status = String::from_utf8(assignee_status.stdout).unwrap();
        assert!(
            assignee_status.contains(r#""abandoned_deliveries":0"#),
            "{assignee_status}"
        );
        assert!(
            !assignee_status.contains("The Worker could not confirm the input"),
            "{assignee_status}"
        );

        let closed = invoke(
            "lead-pane",
            &["task", "close", "task:assign-input-fixture", "--team", run],
            None,
        )
        .await
        .unwrap();
        assert_eq!(closed.status.code(), Some(5), "{closed:?}");
        assert!(
            String::from_utf8_lossy(&closed.stderr).contains(r#""code":"task_result_required""#),
            "{closed:?}"
        );
        let canceled = invoke(
            "lead-pane",
            &[
                "task",
                "cancel",
                "task:assign-input-fixture",
                "--team",
                run,
                "--reason",
                "No result can be recovered",
                "--command-id",
                "cancel-input-fixture",
            ],
            None,
        )
        .await
        .unwrap();
        assert!(canceled.status.success(), "{canceled:?}");

        let mut assign_observation = assign;
        *assign_observation.last_mut().unwrap() = "assign-observation-fixture";
        let assigned = invoke("lead-pane", &assign_observation, None)
            .await
            .unwrap();
        assert!(assigned.status.success(), "{assigned:?}");
        let observation_offer = timeout(Duration::from_secs(2), async {
            loop {
                let offer = offers.receive().await.unwrap().unwrap();
                // The earlier cancellation notice is independent of this Task's offer.
                if !is_formation_notice(&offer)
                    && offer.delivery_id != "delivery:cancel:cancel-input-fixture"
                {
                    break offer;
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(
            observation_offer.delivery_id,
            "delivery:assign-observation-fixture"
        );
        worker
            .report_delivery_deferral(ReportDeliveryDeferralRequest {
                command_id: "defer-observation-fixture".into(),
                delivery_id: observation_offer.delivery_id,
                reason: DeliveryDeferralReason::ObservationUnavailable.into(),
                ..Default::default()
            })
            .await
            .expect("the Worker can report unavailable observation before admission");

        let status = operator_status().await;
        assert!(
            status.contains(r#""latest_delivery_deferral":{"delivery_id":"delivery:assign-observation-fixture","task_id":"task:assign-observation-fixture","reason":4,"reason_code":"observation_unavailable","next_commands":["azami pane list --json"]}"#),
            "{status}"
        );
        let inbox = invoke("lead-pane", &coordinator_inbox, None).await.unwrap();
        assert!(inbox.status.success(), "{inbox:?}");
        let inbox = String::from_utf8(inbox.stdout).unwrap();
        assert!(
            inbox.contains(r#""reason_code":"observation_unavailable""#),
            "{inbox}"
        );
        for (language, guidance) in [
            ("en", "Check the Worker observation"),
            ("ja", "Worker の観測状況"),
        ] {
            let output =
                invoke_with_format("lead-pane", &["--lang", language], &coordinator_inbox, None)
                    .await
                    .unwrap();
            assert!(output.status.success(), "{output:?}");
            let output = String::from_utf8(output.stdout).unwrap();
            assert!(output.contains(guidance), "{output}");
            assert!(output.contains("azami pane list --json"), "{output}");
        }

        let observation_assignment = "task:assign-observation-fixture";
        let write_observation = [
            "task",
            "write",
            "--team",
            run,
            "--task",
            observation_assignment,
            "--kind",
            "result",
            "--command-id",
            "observation-report",
        ];
        if addition == Addition::Vacant {
            let rejected = invoke(
                "lead-pane",
                &[
                    "team",
                    "list",
                    "--operator",
                    "--page-size",
                    "3",
                    "--page-token",
                    "private-cursor",
                ],
                None,
            )
            .await
            .unwrap();
            assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(diagnostic["code"], "invalid_team_directory_cursor");
            assert_eq!(diagnostic["actor"]["mode"], "operator");
            assert_eq!(
                diagnostic["next_commands"],
                serde_json::json!(["azami team list --page-size=3 --operator"])
            );
            assert!(!diagnostic.to_string().contains("private-cursor"));

            const OVERSIZED: &[u8] = &[b'x'; 65_537];
            let rejected = invoke(
                "review-pane",
                &write_observation,
                Some(std::str::from_utf8(OVERSIZED).unwrap()),
            )
            .await
            .unwrap();
            assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
            assert!(rejected.stdout.is_empty());
            let diagnostic: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(diagnostic["code"], "report_body_too_large");
            assert_eq!(diagnostic["retry_safe"], false);
            let message = diagnostic["message"].as_str().unwrap();
            assert!(message.contains("65537 bytes"));
            assert!(message.contains("64 KiB"));
            assert!(!message.contains("xxxxxxxx"));
            assert_eq!(
                diagnostic["next_commands"],
                serde_json::json!([format!(
                    "azami task write '{observation_assignment}' --team='{run}' -k result -c 'observation-report'"
                )])
            );
        }
        let reported = invoke(
            "review-pane",
            &write_observation,
            Some("Observation check complete"),
        )
        .await
        .unwrap();
        assert!(reported.status.success(), "{reported:?}");
        let closed = invoke(
            "lead-pane",
            &["task", "close", observation_assignment, "--team", run],
            None,
        )
        .await
        .unwrap();
        assert!(closed.status.success(), "{closed:?}");

        let mut assign_cancel = assign;
        *assign_cancel.last_mut().unwrap() = "assign-cancel-fixture";
        let assigned = invoke("lead-pane", &assign_cancel, None).await.unwrap();
        assert!(assigned.status.success(), "{assigned:?}");
        let cancellation_target = "task:assign-cancel-fixture";
        let cancel_args = [
            "task",
            "cancel",
            cancellation_target,
            "--team",
            run,
            "--reason",
            "No further work is needed",
            "--command-id",
            "cancel-fixture",
        ];
        let assignee_cancel = cancel_args;
        let denied = invoke("review-pane", &assignee_cancel, None).await.unwrap();
        assert_eq!(denied.status.code(), Some(6), "{denied:?}");
        assert!(
            String::from_utf8_lossy(&denied.stderr).contains(r#""code":"team_actor_required""#),
            "{denied:?}"
        );

        let before_cancel = invoke(
            "review-pane",
            &["task", "list", "--team", run, "--all"],
            None,
        )
        .await
        .unwrap();
        assert!(before_cancel.status.success());
        let before: serde_json::Value = serde_json::from_slice(&before_cancel.stdout).unwrap();
        let entries = before["result"]["contexts"][0]["result"]["entries"]
            .as_array()
            .unwrap();
        // Continue history from its observed end, which can be an older Task's notice.
        let history_end = entries.last().unwrap();
        let cursor = history_end["cursor"].as_str().unwrap();
        let sequence_before_cancel = history_end["sequence"].as_i64().unwrap();
        if addition == Addition::Vacant {
            Box::pin(async {
                use azami_client::InboxEntryKind;

                let issued = entries
                    .iter()
                    .find(|entry| {
                        entry["task_id"] == cancellation_target
                            && entry["kind"] == InboxEntryKind::AssignmentIssued as i32
                    })
                    .unwrap_or_else(|| {
                        panic!("missing issuance for {cancellation_target}: {entries:?}")
                    });
                assert_eq!(issued["status"], "open", "Task {cancellation_target}");
                let older_task = "task:assign-input-fixture";
                let canceled = entries
                    .iter()
                    .find(|entry| {
                        entry["task_id"] == older_task
                            && entry["kind"] == InboxEntryKind::AssignmentCanceled as i32
                    })
                    .unwrap_or_else(|| panic!("missing cancellation for {older_task}: {entries:?}"));
                assert_eq!(canceled["status"], "canceled", "Task {older_task}");
                let issued_cursor = issued["cursor"].as_str().unwrap();
                for (lang, message) in [
                    ("en", "No open Tasks after this cursor. Remove --after to start from the beginning."),
                    ("ja", "この続きに、未完了の Task はありません。最初から見るには --after を外してください。"),
                ] {
                    let output = invoke_with_format(
                        "review-pane",
                        &["--lang", lang],
                        &["task", "list", "--team", run, "--after", issued_cursor],
                        None,
                    ).await.unwrap();
                    assert!(output.status.success(), "{output:?}");
                    let text = String::from_utf8(output.stdout).unwrap();
                    assert!(text.contains(message), "{text}");
                }
            }).await;
        }
        for (pane, args, restart) in [
            (
                "lead-pane",
                vec!["task", "list", "--team", run, "--all", "--after", cursor],
                format!("azami task list --team='{run}' --all"),
            ),
            (
                "review-pane",
                vec!["task", "list", "--after", cursor],
                "azami task list".into(),
            ),
        ] {
            let rejected = invoke(pane, &args, None).await.unwrap();
            assert_eq!(rejected.status.code(), Some(2));
            assert!(rejected.stdout.is_empty());
            let failure: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(failure["code"], "invalid_task_list_cursor");
            assert_eq!(failure["retry_safe"], false);
            assert_eq!(failure["next_commands"][0], restart);
        }
        // Force the race: an older notice advances after the cursor, before this
        // cancellation. It must not be mistaken for the cancellation entry.
        let older_notice = source_history()
            .await
            .into_iter()
            .find_map(|row| match row.entry.event.transition {
                azami_formation::RunTransition::RegisterCancellationNotice {
                    delivery,
                    task,
                    ..
                } if task.0 == "task:assign-input-fixture" => Some(delivery.0),
                _ => None,
            })
            .unwrap();
        let older_receipt = worker
            .record_delivery_receipt(RecordDeliveryReceiptRequest {
                command_id: "inbox-older-notice-receipt".into(),
                receipt: DeliveryReceipt {
                    delivery_id: older_notice,
                    stage: ReceiptStage::Received.into(),
                    source: ReceiptSource::Worker.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .await
            .unwrap();
        let canceled = invoke("lead-pane", &cancel_args, None).await.unwrap();
        assert!(canceled.status.success(), "{canceled:?}");
        let replay = invoke("lead-pane", &cancel_args, None).await.unwrap();
        assert!(replay.status.success(), "{replay:?}");
        assert_eq!(replay.stdout, canceled.stdout);
        if addition == Addition::Vacant {
            use std::{os::fd::OwnedFd, os::unix::net::UnixStream};

            let result: serde_json::Value = serde_json::from_slice(&canceled.stdout).unwrap();
            let command_id = result["result"]["command_id"].as_str().unwrap();
            let (writer, reader) = UnixStream::pair().unwrap();
            drop(reader);
            let mut command = fixture.directory.azami();
            command
                .env(azami_config::CLIENT_TOKEN_ENV, OPERATOR)
                .env("HERDR_PANE_ID", "lead-pane")
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .arg("--json")
                .args(cancel_args)
                .stdout(Stdio::from(OwnedFd::from(writer)));
            let output = tokio::task::spawn_blocking(move || command.output().unwrap())
                .await
                .unwrap();
            assert_eq!(output.status.code(), Some(74), "{output:?}");
            let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(failure["code"], "output_failed");
            assert_eq!(failure["retry_safe"], false);
            assert_eq!(failure["actor"]["mode"], "member");
            let message = failure["message"].as_str().unwrap();
            assert!(message.contains("Canceled Task task:assign-cancel-fixture"));
            assert!(message.contains(command_id));
            assert_eq!(
                failure["next_commands"],
                serde_json::json!([format!("azami team show --team='{run}'")])
            );
        }
        let status = operator_status().await;
        let cancellation =
            r#"{"task_id":"task:assign-cancel-fixture","reason":"No further work is needed"}"#;
        assert!(status.contains(r#""canceled_tasks":2"#), "{status}");
        assert!(
            status.contains(&format!(r#""latest_task_cancellation":{cancellation}"#)),
            "{status}"
        );
        let terminal_status = invoke_with_format(
            "lead-pane",
            &["--lang", "en"],
            &["team", "show", "--team", run],
            None,
        )
        .await
        .unwrap();
        assert!(terminal_status.status.success(), "{terminal_status:?}");
        let terminal_status = String::from_utf8(terminal_status.stdout).unwrap();
        assert!(
            terminal_status.contains(
                "Task task:assign-cancel-fixture canceled. Reason: No further work is needed"
            ),
            "{terminal_status}"
        );
        let inbox_args = ["task", "list", "--team", run, "--all", "--after", cursor];
        let inbox = invoke("review-pane", &inbox_args, None).await.unwrap();
        assert!(inbox.status.success(), "{inbox:?}");
        let inbox = String::from_utf8(inbox.stdout).unwrap();
        let inbox_json: serde_json::Value = serde_json::from_str(&inbox).unwrap();
        let contexts = inbox_json["result"]["contexts"].as_array().unwrap();
        assert_eq!(contexts.len(), 1, "{inbox}");
        assert_eq!(contexts[0]["actor"]["team_id"], run);
        assert_eq!(contexts[0]["actor"]["member_id"], "reviewer");
        let open = invoke("review-pane", &["task", "list", "--team", run], None)
            .await
            .unwrap();
        assert!(open.status.success(), "{open:?}");
        let open = String::from_utf8(open.stdout).unwrap();
        assert!(!open.contains("task:assign-fixture"), "{open}");
        assert!(!open.contains("task:assign-cancel-fixture"), "{open}");
        let result = &contexts[0]["result"];
        let entries = result["entries"].as_array().unwrap();
        assert!(result["next_after"].is_null(), "fixture must fit one page");
        let history = source_history().await;
        let mut previous = sequence_before_cancel;
        let mut cancellation_sequence = None;
        let mut registration_seen = false;
        let mut older_receipt_seen = false;
        for entry in entries {
            use azami_formation::RunTransition;
            let sequence = entry["sequence"].as_i64().unwrap();
            assert!(sequence > previous, "cursor/order/uniqueness: {entry}");
            previous = sequence;
            let row = history.iter().find(|row| row.sequence == sequence).unwrap();
            if let RunTransition::CancelTask { task, reason } = &row.entry.event.transition {
                assert_eq!(task.0, cancellation_target);
                assert_eq!(reason, "No further work is needed");
                assert_eq!(entry["kind"], 21);
                assert_eq!(entry["task_id"], cancellation_target);
                assert_eq!(entry["status"], "canceled", "Task {cancellation_target}");
                assert_eq!(
                    entry["task_cancellation"],
                    serde_json::from_str::<serde_json::Value>(cancellation).unwrap()
                );
                assert!(
                    cancellation_sequence.replace(sequence).is_none(),
                    "duplicate cancellation"
                );
                continue;
            }
            let delivery = match &row.entry.event.transition {
                RunTransition::RegisterCancellationNotice { delivery, .. } => {
                    assert_eq!(delivery.0, "delivery:cancel:cancel-fixture");
                    assert!(!registration_seen, "duplicate notice registration");
                    registration_seen = true;
                    delivery
                }
                RunTransition::ReserveFencedDeliveryOffer { delivery, .. }
                | RunTransition::AdmitDeliveryInput { delivery, .. }
                | RunTransition::DeferDelivery { delivery, .. }
                | RunTransition::ConfirmDeliveryNoInput { delivery, .. }
                | RunTransition::RecordDeliveryReceipt { delivery, .. } => delivery,
                _ => panic!("unexpected inbox event: {row:?}"),
            };
            let (task, member) = history
                .iter()
                .find_map(|row| match &row.entry.event.transition {
                    RunTransition::RegisterCancellationNotice {
                        delivery: id,
                        task,
                        member,
                        ..
                    } if id == delivery => Some((task, member)),
                    _ => None,
                })
                .expect("only registered cancellation notices may progress");
            assert_eq!(entry["kind"], 23);
            assert_eq!(entry["task_id"], task.0);
            assert_eq!(member.0, "reviewer");
            assert_eq!(entry["cancellation_notices"].as_array().unwrap().len(), 1);
            let notice = &entry["cancellation_notices"][0];
            assert_eq!(notice["delivery_id"], delivery.0);
            assert_eq!(notice["task_id"], task.0);
            assert_eq!(notice["member_id"], member.0);
            older_receipt_seen |= row.entry.event_id == older_receipt;
        }
        assert!(
            registration_seen,
            "missing cancellation notice registration"
        );
        assert!(
            older_receipt_seen,
            "fixture must expose the interleaved older notice"
        );
        let cancellation_sequence = cancellation_sequence.expect("missing cancellation");
        let terminal = invoke_with_format("review-pane", &["--lang", "ja"], &inbox_args, None)
            .await
            .unwrap();
        assert!(terminal.status.success(), "{terminal:?}");
        let terminal = String::from_utf8(terminal.stdout).unwrap();
        assert!(
            terminal.lines().any(|line| line == format!(
                "{cancellation_sequence} Task task:assign-cancel-fixture は取り消されました。理由は「No further work is needed」です。"
            )),
            "{terminal}"
        );

        let late_report = invoke(
            "review-pane",
            &[
                "task",
                "write",
                "--team",
                run,
                "--task",
                "task:assign-cancel-fixture",
                "--kind",
                "result",
            ],
            Some("Late result"),
        )
        .await
        .unwrap();
        assert_eq!(late_report.status.code(), Some(5), "{late_report:?}");
        assert!(
            String::from_utf8_lossy(&late_report.stderr)
                .contains(r#""code":"task_already_closed""#),
            "{late_report:?}"
        );
        let failure = String::from_utf8_lossy(&late_report.stderr);
        assert!(
            failure.contains("task list") && failure.contains(run) && failure.contains("--all"),
            "{failure}"
        );
        let status = operator_status().await;
        assert!(status.contains(r#""open_tasks":0"#), "{status}");

        let follow_on = [
            "team",
            "create",
            "seated-follow-on",
            "--formation",
            "formation.toml",
            "--team",
            run,
            "--seat",
            "lead=leader@lead",
            "--command-id",
            "seated-follow-on",
        ];
        let denied_start = follow_on;
        let denied = invoke_seated("review-pane", &denied_start).await.unwrap();
        assert!(
            !denied.status.success() && denied.stdout.is_empty(),
            "{denied:?}"
        );
        if addition == Addition::Vacant {
            fixture.directory.write(
                "other-formation.toml",
                &definition.replacen("id = 'team'", "id = 'other-team'", 1),
            );
            let mut wrong_formation = follow_on;
            wrong_formation[4] = "other-formation.toml";
            wrong_formation[10] = "different-formation";
            let rejected = invoke_seated("lead-pane", &wrong_formation).await.unwrap();
            assert_eq!(rejected.status.code(), Some(5), "{rejected:?}");
            assert!(rejected.stdout.is_empty());
            let failure: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(failure["code"], "source_formation_mismatch");
            assert_eq!(failure["retry_safe"], false);
            let next = format!("azami team show --team='{run}'");
            assert_eq!(failure["next_commands"][0], next);
            assert!(
                failure["message"]
                    .as_str()
                    .unwrap()
                    .contains("source Team's Formation file"),
                "{failure}"
            );
            let rejected =
                invoke_with_format("lead-pane", &["--lang", "ja"], &wrong_formation, None)
                    .await
                    .unwrap();
            assert_eq!(rejected.status.code(), Some(5), "{rejected:?}");
            let diagnostic = String::from_utf8(rejected.stderr).unwrap();
            assert!(
                diagnostic.contains("元の Team の Formation ファイル")
                    && diagnostic.contains(&next),
                "{diagnostic}"
            );
        }
        let before_follow_on = source_history().await;
        // Force notice progress inside the comparison interval; no scheduler timing
        // or successful retry is needed to exercise the former status-snapshot race.
        let notice_receipt = worker
            .record_delivery_receipt(RecordDeliveryReceiptRequest {
                command_id: "follow-on-notice-receipt".into(),
                receipt: DeliveryReceipt {
                    delivery_id: "delivery:cancel:cancel-fixture".into(),
                    stage: ReceiptStage::Received.into(),
                    source: ReceiptSource::Worker.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .await
            .unwrap();
        let started = invoke_seated("lead-pane", &follow_on).await.unwrap();
        assert!(started.status.success(), "{started:?}");
        let value: serde_json::Value = serde_json::from_slice(&started.stdout).unwrap();
        let follow_run = value["result"]["team_id"].as_str().unwrap();
        if addition == Addition::Vacant {
            let team = azami_formation::RunId(follow_run.into());
            let check = async |team| {
                let output = invoke("review-pane", &["team", "show", "--team", team], None)
                    .await
                    .unwrap();
                assert_eq!(output.status.code(), Some(2), "{output:?}");
                let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
                assert_eq!(
                    diagnostic["code"], "member_selection_no_match",
                    "{diagnostic}"
                );
                diagnostic["message"].clone()
            };
            let missing = check("run:missing-history-fixture").await;
            let wrong_seat = check(follow_run).await;

            let create = [
                "task",
                "create",
                "--member",
                "leader",
                "--summary",
                "Inspect the follow-on Team",
                "--acceptance",
                "Return the result",
                "--command-id",
                "follow-on-create",
            ];
            let report = [
                "task",
                "write",
                "--kind",
                "result",
                "--command-id",
                "follow-on-result",
            ];
            let body = "Follow-on result";
            let reconcile = async || {
                (
                    invoke("review-pane", &create, None).await.unwrap(),
                    invoke("review-pane", &report, Some(body)).await.unwrap(),
                )
            };
            let missing_commands = reconcile().await;
            for output in [&missing_commands.0, &missing_commands.1] {
                assert!(
                    !output.status.success() && output.stdout.is_empty(),
                    "{output:?}"
                );
                let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
                assert_eq!(diagnostic["code"], "client_outcome_unknown", "{diagnostic}");
                assert_eq!(diagnostic["retry_safe"], false, "{diagnostic}");
            }

            let mut create_scoped = create.to_vec();
            create_scoped.extend(["--team", follow_run]);
            let created = invoke("lead-pane", &create_scoped, None).await.unwrap();
            assert!(created.status.success(), "{created:?}");
            let mut report_scoped = report.to_vec();
            report_scoped.extend(["--team", follow_run, "--task", "task:follow-on-create"]);
            let reported = invoke("lead-pane", &report_scoped, Some(body))
                .await
                .unwrap();
            assert!(reported.status.success(), "{reported:?}");
            let healthy_commands = reconcile().await;

            let prior = azami_storage::test_fixtures::replace_first_event_schema(
                &source_ledger,
                &team,
                999,
            )
            .await
            .unwrap();
            let unreadable = check(follow_run).await;
            let unreadable_commands = reconcile().await;
            azami_storage::test_fixtures::replace_first_event_schema(&source_ledger, &team, prior)
                .await
                .unwrap();
            assert_eq!(missing, wrong_seat);
            assert_eq!(wrong_seat, unreadable);
            for (missing, healthy, unreadable) in [
                (
                    missing_commands.0,
                    healthy_commands.0,
                    unreadable_commands.0,
                ),
                (
                    missing_commands.1,
                    healthy_commands.1,
                    unreadable_commands.1,
                ),
            ] {
                assert_eq!(missing.status, healthy.status, "{healthy:?}");
                assert_eq!(missing.status, unreadable.status, "{unreadable:?}");
                assert_eq!(missing.stdout, healthy.stdout, "{healthy:?}");
                assert_eq!(missing.stdout, unreadable.stdout, "{unreadable:?}");
                assert_eq!(missing.stderr, healthy.stderr, "{healthy:?}");
                assert_eq!(missing.stderr, unreadable.stderr, "{unreadable:?}");
            }
            let closed = invoke_seated(
                "lead-pane",
                &[
                    "task",
                    "close",
                    "task:follow-on-create",
                    "--team",
                    follow_run,
                ],
            )
            .await
            .unwrap();
            assert!(closed.status.success(), "{closed:?}");
        }
        if addition == Addition::New {
            let view = operator
                .read_picker_view(azami_client::ReadPickerViewRequest {
                    run_id: Some(follow_run.into()),
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(view.seating.role_ids, ["lead", "review"]);
            assert!(view.seating.added_role_ids.is_empty());
            let mut wrong_team = new_args;
            wrong_team[3] = follow_run;
            let rejected = invoke_seated("lead-pane", &wrong_team).await.unwrap();
            assert_eq!(rejected.status.code(), Some(5), "{rejected:?}");
            assert!(rejected.stdout.is_empty());
            assert!(String::from_utf8_lossy(&rejected.stderr).contains("ledger_command_conflict"));
        }

        assert_eq!(value["source_team_id"], run);
        assert_eq!(value["actor"]["member_id"], "leader");
        let replay = invoke_seated("lead-pane", &follow_on).await.unwrap();
        assert!(replay.status.success(), "{replay:?}");
        assert_eq!(replay.stdout, started.stdout);
        let after_follow_on = source_history().await;
        assert_only_existing_notice_progress(&before_follow_on, &after_follow_on);
        assert!(
            after_follow_on[before_follow_on.len()..]
                .iter()
                .any(|row| { row.entry.event_id == notice_receipt }),
            "fixture must advance notice evidence within the comparison interval"
        );
        let multiple = invoke_seated("lead-pane", &["task", "list"]).await.unwrap();
        assert!(multiple.status.success(), "{multiple:?}");
        let contexts: serde_json::Value = serde_json::from_slice(&multiple.stdout).unwrap();
        assert_eq!(contexts["result"]["contexts"].as_array().unwrap().len(), 2);
        let narrowed = invoke_seated("lead-pane", &["task", "list", "--team", follow_run])
            .await
            .unwrap();
        assert!(narrowed.status.success(), "{narrowed:?}");
        let denied_end = invoke_seated("review-pane", &["team", "close", "--team", run])
            .await
            .unwrap();
        assert!(!denied_end.status.success() && denied_end.stdout.is_empty());
        let seated = invoke_seated(
            "lead-pane",
            &[
                "member",
                "add",
                "--team",
                follow_run,
                "--add",
                "review@review",
                "--command-id",
                "seated-add-review",
            ],
        )
        .await
        .unwrap();
        assert!(seated.status.success(), "{seated:?}");
        if addition == Addition::New {
            let added = invoke_seated(
                "lead-pane",
                &[
                    "member",
                    "add",
                    "--team",
                    follow_run,
                    "--new-role",
                    "docs@work-a",
                ],
            )
            .await
            .unwrap();
            assert!(added.status.success(), "{added:?}");
            let added: serde_json::Value = serde_json::from_slice(&added.stdout).unwrap();
            let added_member = added["result"]["added"][0]["member_id"].as_str().unwrap();
            let vacated = invoke_seated(
                "lead-pane",
                &["member", "delete", "--team", follow_run, added_member],
            )
            .await
            .unwrap();
            assert!(vacated.status.success(), "{vacated:?}");
            let team_status = ["team", "show", "--team", follow_run];
            for (pane, authorized) in [("lead-pane", true), ("review-pane", false)] {
                let status = invoke_seated(pane, &team_status).await.unwrap();
                assert!(status.status.success(), "{status:?}");
                let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
                let context = &status["result"]["contexts"][0];
                assert_eq!(context["actor"]["team_id"], follow_run);
                if authorized {
                    assert_eq!(
                        context["result"]["vacant_role_ids"],
                        serde_json::json!(["docs"])
                    );
                } else {
                    assert!(context["result"].get("vacant_role_ids").is_none());
                }
            }
        }
        let ended_follow = invoke_seated("lead-pane", &["team", "close", "--team", follow_run])
            .await
            .unwrap();
        assert!(ended_follow.status.success(), "{ended_follow:?}");
        let ended_team = invoke_seated("lead-pane", &["team", "show", "--team", follow_run])
            .await
            .unwrap();
        assert!(!ended_team.status.success() && ended_team.stdout.is_empty());
        let remaining_panes = invoke_seated("lead-pane", &["pane", "list"]).await.unwrap();
        assert!(remaining_panes.status.success(), "{remaining_panes:?}");
        let contexts: serde_json::Value = serde_json::from_slice(&remaining_panes.stdout).unwrap();
        assert_eq!(contexts["result"]["contexts"].as_array().unwrap().len(), 1);
        assert_eq!(contexts["result"]["contexts"][0]["actor"]["team_id"], run);

        if addition == Addition::New {
            let member = added_json["result"]["added"][0]["member_id"]
                .as_str()
                .unwrap();
            let created = invoke_seated(
                "lead-pane",
                &[
                    "task",
                    "create",
                    "--team",
                    run,
                    "--member",
                    member,
                    "--summary",
                    "Check the new seat",
                    "--acceptance",
                    "Return evidence",
                    "--command-id",
                    "worked-after-expansion",
                ],
            )
            .await
            .unwrap();
            assert!(created.status.success(), "{created:?}");
            let task = "task:worked-after-expansion";
            let listed = invoke_seated("work-a-pane", &["task", "list", "--team", run])
                .await
                .unwrap();
            assert!(
                listed.status.success() && String::from_utf8_lossy(&listed.stdout).contains(task),
                "{listed:?}"
            );
            let written = invoke(
                "work-a-pane",
                &[
                    "task", "write", "--team", run, "--task", task, "--kind", "result",
                ],
                Some("New seat verified"),
            )
            .await
            .unwrap();
            assert!(written.status.success(), "{written:?}");
            let read = invoke_seated("lead-pane", &["task", "read", task, "--team", run])
                .await
                .unwrap();
            assert!(
                read.status.success()
                    && String::from_utf8_lossy(&read.stdout).contains("New seat verified"),
                "{read:?}"
            );
            if let Some(executable) = previous_cli {
                let listed = read_from_previous_cli(
                    executable,
                    "work-a-pane",
                    &["task", "list", "--team", run],
                )
                .await;
                let [context] = listed["result"]["contexts"].as_array().unwrap().as_slice() else {
                    panic!("expected the added Member's context only: {listed}");
                };
                assert_eq!(context["actor"]["team_id"], run);
                assert_eq!(context["actor"]["member_id"], member);
                let entries = context["result"]["entries"].as_array().unwrap();
                assert_eq!(
                    entries
                        .iter()
                        .filter(|entry| entry["task_id"] == task)
                        .count(),
                    1
                );
                let report = read_from_previous_cli(
                    executable,
                    "lead-pane",
                    &["task", "read", task, "--team", run],
                )
                .await;
                let [result] = report["result"]["reports"].as_array().unwrap().as_slice() else {
                    panic!("expected one Result for the new Member's Task: {report}");
                };
                assert_eq!(result["member_id"], member);
                assert_eq!(result["kind"], "result");
                assert_eq!(result["body"], "New seat verified");
            }
            let closed = invoke_seated("lead-pane", &["task", "close", task, "--team", run])
                .await
                .unwrap();
            assert!(closed.status.success(), "{closed:?}");
        }

        if addition == Addition::Vacant {
            use std::{os::fd::OwnedFd, os::unix::net::UnixStream};

            let broken_stdout = |mut command: std::process::Command| {
                let (writer, reader) = UnixStream::pair().unwrap();
                drop(reader);
                command.stdout(Stdio::from(OwnedFd::from(writer)));
                tokio::task::spawn_blocking(move || command.output().unwrap())
            };
            let mut create = fixture.directory.azami();
            create
                .env("HERDR_PANE_ID", "lead-pane")
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args([
                    "--json",
                    "task",
                    "create",
                    "--team",
                    run,
                    "--member",
                    "reviewer",
                    "--summary",
                    "Check a first write with closed stdout",
                    "--acceptance",
                    "Read the resulting Task",
                ]);
            let output = broken_stdout(create).await.unwrap();
            assert_eq!(output.status.code(), Some(74), "{output:?}");
            let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(failure["code"], "output_failed");
            assert_eq!(failure["retry_safe"], false);
            assert_eq!(
                failure["next_commands"],
                serde_json::json!([format!("azami team show --team='{run}'")])
            );
            let events = source_history().await;
            let matching: Vec<_> = events
                .iter()
                .filter_map(|row| match &row.entry.event.transition {
                    azami_formation::RunTransition::IssueTask { task, .. }
                        if task.summary == "Check a first write with closed stdout" =>
                    {
                        Some((task.id.0.as_str(), row.entry.command_id.as_deref().unwrap()))
                    }
                    _ => None,
                })
                .collect();
            let &[(task, command_id)] = matching.as_slice() else {
                panic!("expected exactly one recorded Task, got {matching:?}");
            };
            let message = failure["message"].as_str().unwrap();
            assert!(
                message.contains(task) && message.contains(command_id),
                "{message}"
            );
            assert!(!message.contains("retry"), "{message}");
            let inspected = invoke("lead-pane", &["team", "show", "--team", run], None)
                .await
                .unwrap();
            assert!(inspected.status.success(), "{inspected:?}");
            assert!(
                String::from_utf8_lossy(&inspected.stdout).contains(task),
                "{inspected:?}"
            );

            // A clean Operator environment has no pane context to fall back to.
            let mut cancel = fixture.directory.azami();
            cancel.env(azami_config::CLIENT_TOKEN_ENV, OPERATOR).args([
                "--json",
                "task",
                "cancel",
                "--operator",
                "--team",
                run,
                task,
                "--reason",
                "Inspection complete",
                "--command-id",
                "operator-output",
            ]);
            let output = broken_stdout(cancel).await.unwrap();
            assert_eq!(output.status.code(), Some(74), "{output:?}");
            let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(failure["code"], "output_failed");
            assert_eq!(failure["retry_safe"], false);
            assert_eq!(failure["actor"]["mode"], "operator");
            assert_eq!(
                failure["next_commands"],
                serde_json::json!([format!("azami team show --operator --team='{run}'")])
            );
            let mut inspect = fixture.directory.azami();
            inspect.env(azami_config::CLIENT_TOKEN_ENV, OPERATOR).args([
                "--json",
                "team",
                "show",
                "--operator",
                "--team",
                run,
            ]);
            let output = tokio::task::spawn_blocking(move || inspect.output().unwrap())
                .await
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let status: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                status["result"]["latest_task_cancellation"]["task_id"],
                task
            );
        }

        let ended = invoke("lead-pane", &["team", "close", "--team", run], None)
            .await
            .unwrap();
        assert!(ended.status.success(), "{ended:?}");
        // A historical receipt does not supply an acting seat.
        let before_replay = source_history().await;
        let created_team = azami_formation::RunId(follow_run.into());
        let created_history = source_ledger.read_run_events(&created_team).await.unwrap();
        let replay_after_end = invoke_seated("lead-pane", &follow_on).await.unwrap();
        assert_eq!(
            replay_after_end.status.code(),
            Some(2),
            "{replay_after_end:?}"
        );
        assert!(replay_after_end.stdout.is_empty());
        let failure: serde_json::Value = serde_json::from_slice(&replay_after_end.stderr).unwrap();
        assert_eq!(failure["code"], "member_selection_no_match");
        assert_eq!(failure["retry_safe"], false);
        let message = failure["message"].as_str().unwrap();
        assert!(message.contains("source Team ended"), "{message}");
        let inspect = format!("azami team show --operator --team '{run}'");
        assert!(message.contains(&inspect), "{message}");
        assert_eq!(failure["next_commands"][0], inspect);
        // Without the source Team, the enrolled pane has a different creation
        // authority. It must not replay or overwrite the earlier Member command.
        let retry_as_enrolled = invoke_seated(
            "lead-pane",
            &[
                "team",
                "create",
                "seated-follow-on",
                "--formation",
                "formation.toml",
                "--seat",
                "lead=leader@lead",
                "--command-id",
                "seated-follow-on",
            ],
        )
        .await
        .unwrap();
        assert_eq!(
            retry_as_enrolled.status.code(),
            Some(5),
            "{retry_as_enrolled:?}"
        );
        assert!(retry_as_enrolled.stdout.is_empty(), "{retry_as_enrolled:?}");
        let conflict: serde_json::Value =
            serde_json::from_slice(&retry_as_enrolled.stderr).unwrap();
        assert_eq!(conflict["code"], "ledger_command_conflict");
        assert_eq!(conflict["retry_safe"], false);
        assert_only_existing_notice_progress(&before_replay, &source_history().await);
        assert_eq!(
            source_ledger
                .read_run_events(&created_team)
                .await
                .unwrap()
                .len(),
            created_history.len()
        );
        let late = worker
            .record_delivery_receipt(RecordDeliveryReceiptRequest {
                command_id: "late-input-fixture".into(),
                receipt: DeliveryReceipt {
                    delivery_id: delivery.into(),
                    stage: ReceiptStage::Received.into(),
                    source: ReceiptSource::Worker.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .await
            .unwrap();
        let status = operator_status().await;
        assert!(status.contains(r#""after_run_end":true"#), "{status}");
        assert!(status.contains(&late), "{status}");
        let seated = invoke_seated("lead-pane", &["team", "show", "--team", run])
            .await
            .unwrap();
        assert!(seated.status.success(), "{seated:?}");
        let seated: serde_json::Value = serde_json::from_slice(&seated.stdout).unwrap();
        let contexts = seated["result"]["contexts"].as_array().unwrap();
        let [context] = contexts.as_slice() else {
            panic!("expected one seated Team context: {seated}");
        };
        let receipts = context["result"]["delivery_receipts"].as_array().unwrap();
        assert!(receipts.iter().any(|receipt| receipt["event_id"] == late));
        assert!(
            receipts
                .iter()
                .all(|receipt| receipt["after_run_end"] == true)
        );
        for field in [
            r#""stage_code":"received""#,
            r#""source_code":"worker""#,
            r#""source_at":null"#,
            r#""occurred_at":{"seconds":"#,
        ] {
            assert!(status.contains(field), "{status}");
        }
        let terminal = invoke_with_format(
            "lead-pane",
            &["--lang", "en"],
            &["team", "show", "--operator", "--team", run],
            None,
        )
        .await
        .unwrap();
        assert!(terminal.status.success(), "{terminal:?}");
        let status = String::from_utf8(terminal.stdout).unwrap();
        assert!(status.contains("was recorded after Team end"), "{status}");
        assert!(status.contains("received"), "{status}");
        let localized = invoke_with_format(
            "lead-pane",
            &["--lang", "ja"],
            &["team", "show", "--operator", "--team", run],
            None,
        )
        .await
        .unwrap();
        assert!(localized.status.success(), "{localized:?}");
        let localized = String::from_utf8(localized.stdout).unwrap();
        assert!(localized.contains("受領"), "{localized}");
        assert!(localized.contains("Team 終了後"), "{localized}");

        let other_member = invoke("review-pane", &["team", "show", "--team", run], None)
            .await
            .unwrap();
        assert!(!other_member.status.success(), "{other_member:?}");
        assert!(other_member.stdout.is_empty(), "{other_member:?}");
        assert!(
            String::from_utf8_lossy(&other_member.stderr)
                .contains(r#""code":"member_selection_no_match""#),
            "{other_member:?}"
        );
        let ended_write = invoke("lead-pane", &assign_input, None).await.unwrap();
        assert!(!ended_write.status.success(), "{ended_write:?}");
        assert!(ended_write.stdout.is_empty(), "{ended_write:?}");
        assert!(
            String::from_utf8_lossy(&ended_write.stderr)
                .contains(r#""code":"member_selection_no_match""#),
            "{ended_write:?}"
        );

        if addition == Addition::Vacant {
            use std::{os::fd::OwnedFd, os::unix::net::UnixStream};

            let teams = async || source_ledger.read_team_directory_snapshot().await.unwrap();
            let before = teams().await;
            let mut create_team = fixture.directory.azami();
            create_team
                .env(azami_config::CLIENT_TOKEN_ENV, OPERATOR)
                .args([
                    "--json",
                    "team",
                    "create",
                    "output-failure-team",
                    "--operator",
                    "--formation",
                    "formation.toml",
                    "--seat",
                    "lead=leader@lead",
                ]);
            let (writer, reader) = UnixStream::pair().unwrap();
            drop(reader);
            create_team.stdout(Stdio::from(OwnedFd::from(writer)));
            let output = tokio::task::spawn_blocking(move || create_team.output().unwrap())
                .await
                .unwrap();
            assert_eq!(output.status.code(), Some(74), "{output:?}");
            let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(failure["code"], "output_failed");
            assert_eq!(failure["retry_safe"], false);
            assert_eq!(failure["actor"]["mode"], "operator");
            let after = teams().await;
            let created: Vec<_> = after
                .iter()
                .filter(|team| before.iter().all(|old| old.id() != team.id()))
                .collect();
            let [team] = created[..] else {
                let ids: Vec<_> = created.iter().map(|team| team.id()).collect();
                panic!("expected one new Team, got {ids:?}");
            };
            // The formation notice is offered to the seated Member in the background.
            let recorded = async || -> Vec<_> {
                let mut events = source_ledger.read_run_events(team.id()).await.unwrap();
                events.retain(|row| !row.entry.event_id.starts_with("message-notice-offer:"));
                events
            };
            let history = recorded().await;
            let commands: Vec<_> = history
                .iter()
                .filter_map(|row| match row.entry.event.transition {
                    azami_formation::RunTransition::StartWithSeating { .. } => {
                        row.entry.command_id.as_deref()
                    }
                    _ => None,
                })
                .collect();
            let &[command_id] = commands.as_slice() else {
                panic!("expected one recorded Team creation, got {commands:?}");
            };
            let team_id = team.id().0.as_str();
            let message = failure["message"].as_str().unwrap();
            assert!(
                message.contains(team_id) && message.contains(command_id),
                "{message}"
            );
            assert!(!message.contains("retry"), "{message}");
            let next = failure["next_commands"][0].as_str().unwrap();
            assert_eq!(
                next,
                format!("azami team show --operator --team='{team_id}'")
            );
            let mut inspect_team = fixture.directory.azami();
            inspect_team
                .env(azami_config::CLIENT_TOKEN_ENV, OPERATOR)
                .args(["--json", "team", "show", "--operator", "--team", team_id]);
            let output = tokio::task::spawn_blocking(move || inspect_team.output().unwrap())
                .await
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let status: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(status["result"]["team_id"], team_id);
            assert_eq!(status["result"]["team_name"], "output-failure-team");
            assert_eq!(recorded().await, history);
        }

        // Reconcile the already-bound native hook after a server outage.
        // The existing Received evidence and the terminal Run stay intact.
        let before_reconnect = source_history().await;
        let command_id = format!("hook-turn-started:{reference}");
        let late_hook = RecordDeliveryReceiptRequest {
            command_id: command_id.clone(),
            receipt: DeliveryReceipt {
                delivery_id: reference.into(),
                stage: ReceiptStage::TurnStarted.into(),
                source: ReceiptSource::AgentHook.into(),
                ..Default::default()
            }
            .into(),
            hook_evidence: azami_client::DeliveryHookEvidence {
                session_id: "review-session".into(),
                token_digest: reference_digest,
                ..Default::default()
            }
            .into(),
            require_input_admission: true,
            ..Default::default()
        };
        let mut request = Some(late_hook.clone());

        herdr.abort();
        assert!(herdr.await.unwrap_err().is_cancelled());
        heartbeat.finish().await;
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        let (received, accepted) = tokio::sync::oneshot::channel();
        let (stop, shutdown) = tokio::sync::oneshot::channel();
        let mut received = Some(received);
        // Keep the Worker reconnect state out of the long-lived test future.
        let foreground = Box::pin(azami_worker::run_connection_with_input_gate_and_receipts(
            &worker_client,
            azami_config::WorkerDeployment::default().resolve().unwrap(),
            None,
            async { shutdown.await.unwrap() },
            |_| {},
            async |_, _| panic!("Receipt reconciliation must never send input"),
            async || match request.take() {
                Some(request) => {
                    received.take().unwrap().send(()).unwrap();
                    Ok(request)
                }
                None => std::future::pending().await,
            },
        ));
        let mut resumed_server = None;
        let recover = async {
            timeout(Duration::from_secs(5), accepted)
                .await
                .expect("Worker should accept the local Receipt before connecting")
                .unwrap();
            let resumed = fixture.start().await;
            let ledger = azami_storage::Storage::connect(&fixture.database_url)
                .await
                .unwrap();
            let run_id = azami_formation::RunId(run.into());
            timeout(Duration::from_secs(10), async {
                loop {
                    let events = ledger.read_run_events(&run_id).await.unwrap();
                    let mut receipts = events
                        .iter()
                        .filter(|row| row.entry.command_id.as_deref() == Some(command_id.as_str()));
                    if let Some(receipt) = receipts.next() {
                        assert!(matches!(
                            receipt.entry.event.transition,
                            azami_formation::RunTransition::RecordDeliveryReceipt { .. }
                        ));
                        assert!(receipts.next().is_none(), "Receipt was written twice");
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("the original Receipt should persist after reconnecting");
            stop.send(()).unwrap();
            resumed_server = Some(resumed);
        };
        let (result, ()) = tokio::join!(foreground, recover);
        result.unwrap();
        let resumed = resumed_server.unwrap();
        let after_reconnect = source_history().await;
        let [event] = &after_reconnect[before_reconnect.len()..] else {
            panic!("expected exactly one late hook event after reconnect");
        };
        assert_eq!(
            &after_reconnect[..before_reconnect.len()],
            &before_reconnect
        );
        let azami_formation::RunTransition::RecordDeliveryReceipt {
            delivery: canonical,
            receipt,
            ..
        } = &event.entry.event.transition
        else {
            panic!("expected a late hook Receipt");
        };
        assert_eq!(canonical.0, delivery);
        assert!(receipt.after_run_end);
        let replay_worker = worker_client
            .connect_input_worker(self::report(), true)
            .await
            .unwrap();
        let replayed = replay_worker
            .record_delivery_receipt(late_hook)
            .await
            .unwrap();
        assert_eq!(replayed, receipt.event_id);
        assert_eq!(source_history().await, after_reconnect);
        let status: serde_json::Value = serde_json::from_str(&operator_status().await).unwrap();
        assert_eq!(status["result"]["ended"], true);
        assert_eq!(status["result"]["abandoned_deliveries"], 1);
        if addition == Addition::New {
            let restarted_status: serde_json::Value =
                serde_json::from_str(&operator_status().await).unwrap();
            assert_eq!(restarted_status["result"]["ended"], true);
            assert_eq!(restarted_status["result"]["seated_roles"], 6);
            assert_eq!(
                restarted_status["result"]["added_role_ids"],
                serde_json::json!(["helper-1", "helper-2", "helper-3", "helper-4"])
            );
            let events = source_history().await;
            let projected = azami_formation::Run::replay(
                &events
                    .iter()
                    .map(|row| row.entry.event.clone())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            for allocation in added_json["result"]["added"].as_array().unwrap() {
                let role = azami_formation::RoleId(allocation["role_id"].as_str().unwrap().into());
                let member = projected.occupant(&role).unwrap();
                let binding = projected.seat_binding(member).unwrap();
                assert_eq!(allocation["member_id"], member.0);
                assert_eq!(allocation["node_id"], binding.node_id);
                assert_eq!(allocation["pane_id"], binding.pane_id);
            }
            let task = azami_formation::TaskId("task:worked-after-expansion".into());
            assert!(projected.task(&task).unwrap().is_closed());
            let reports = events
                .iter()
                .filter_map(|row| match &row.entry.event.transition {
                    azami_formation::RunTransition::RecordReport {
                        task: reported,
                        report,
                    } if reported == &task => Some((row.sequence, &report.by)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [(sequence, author)] = reports.as_slice() else {
                panic!("expected one recorded report after restart");
            };
            assert_eq!(added_json["result"]["added"][0]["member_id"], author.0);
            let bodies = source_ledger
                .read_report_bodies(&source_run, &[*sequence])
                .await
                .unwrap();
            assert_eq!(
                bodies.get(sequence).map(String::as_str),
                Some("New seat verified")
            );
        }
        resumed.abort();
        assert!(resumed.await.unwrap_err().is_cancelled());
    }

    #[cfg(unix)]
    #[tokio::test]
    #[cfg(feature = "bundled-herdr")]
    async fn observing_worker_recovers_when_herdr_starts_late() {
        use tokio::{
            io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
            net::{UnixListener, UnixStream},
        };

        async fn accept_request(listener: &UnixListener, method: &str) -> UnixStream {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut line = String::new();
                let read = BufReader::new(&mut socket)
                    .read_line(&mut line)
                    .await
                    .unwrap();
                if read == 0 {
                    // Implicit discovery probes the default path before opening an RPC.
                    continue;
                }
                assert!(line.contains(method), "{line}");
                return socket;
            }
        }

        async fn reply(listener: &UnixListener, method: &str, response: &str) -> UnixStream {
            let mut socket = accept_request(listener, method).await;
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.write_all(b"\n").await.unwrap();
            socket
        }

        async fn subscribe(listener: &UnixListener) -> UnixStream {
            let subscription = reply(
                listener,
                "events.subscribe",
                r#"{"id":"observations","result":{"type":"subscription_started"}}"#,
            )
            .await;
            reply(
                listener,
                "session.snapshot",
                r#"{"id":"snapshot","result":{"type":"session_snapshot","snapshot":{"panes":[{"pane_id":"pane"}]}}}"#,
            )
            .await;
            reply(listener, "pane.process_info", r#"{"id":"process","result":{"type":"pane_process_info","process_info":{"pane_id":"pane","foreground_processes":[]}}}"#).await;
            subscription
        }

        let fixture = ServerFixture::new("worker-herdr");
        let mut server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            1_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let grant = operator.grant_worker_pairing().await.unwrap();
        let enrollment = Client::enroll_worker(&fixture.origin, 1_000, grant.pairing_input)
            .await
            .unwrap();
        let target = azami_config::CredentialTarget::new(
            &fixture.origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        let data_home = fixture.directory.0.join("data".repeat(32));
        azami_config::CredentialStore::new(
            Some(data_home.join("azami/credentials")),
            azami_config::OsKeyring,
        )
        .save_enrollment(&target, Ok(enrollment.credential))
        .unwrap();
        // A long TMPDIR can exceed the Unix socket path limit.
        let socket_fixture = tempfile::tempdir_in("/tmp").unwrap();
        let socket_directory = socket_fixture.path();
        std::fs::create_dir(socket_directory.join("herdr")).unwrap();
        azami_config::save_worker_origin(
            &socket_directory.join("azami/worker-origin"),
            &fixture.origin,
        )
        .unwrap();
        let socket = socket_directory.join("herdr/herdr.sock");
        let default_listener = UnixListener::bind(&socket).unwrap();
        let deployed = socket_directory.join("herdr/deployed.sock");
        let deployed_listener = UnixListener::bind(&deployed).unwrap();
        fixture
            .directory
            .write("worker.toml", "[worker]\nreconnect_initial_delay_ms = 10\n");

        struct WorkerProcess(std::process::Child);

        impl WorkerProcess {
            async fn wait_for_exit(&mut self) -> std::process::ExitStatus {
                // The standard child handle only supports synchronous exit checks.
                let mut poll = tokio::time::interval(Duration::from_millis(10));
                loop {
                    if let Some(status) = self.0.try_wait().expect("check Worker process status") {
                        return status;
                    }
                    poll.tick().await;
                }
            }
        }

        impl Drop for WorkerProcess {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        let absent = socket_directory.join("absent.sock");
        let assert_member_socket =
            async |expected: &UnixListener,
                   override_socket: Option<&std::path::Path>,
                   herdr_socket: Option<&std::path::Path>| {
                let mut member = fixture.directory.azami();
                member
                    .args(["--json", "task", "list", "--team", "fixture-run"])
                    .env("HERDR_PANE_ID", "pane")
                    .env("XDG_CONFIG_HOME", socket_directory)
                    .env("XDG_DATA_HOME", &data_home)
                    .env("XDG_RUNTIME_DIR", socket_directory)
                    .env_remove("AZAMI_WORKER_PROVIDER_SOCKET")
                    .env_remove("HERDR_SOCKET_PATH");
                if let Some(path) = override_socket {
                    member.env("AZAMI_WORKER_PROVIDER_SOCKET", path);
                }
                if let Some(path) = herdr_socket {
                    member.env("HERDR_SOCKET_PATH", path);
                }
                let mut output = tokio::task::spawn_blocking(move || member.output().unwrap());
                let subscription = tokio::select! {
                    result = &mut output => {
                        panic!("Member exited before observing the expected socket: {:?}", result.unwrap());
                    }
                    result = timeout(Duration::from_secs(5), subscribe(expected)) => {
                        result.expect("Member must contact the expected socket")
                    }
                };
                // The fixture exposes a pane without a settled agent session. Member
                // authorization must reject it after observing the selected socket.
                let output = timeout(Duration::from_secs(5), output)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .contains("client_member_credential_rejected"),
                    "{output:?}"
                );
                drop(subscription);
            };

        for (explicit, deployment_only) in [(true, false), (false, false), (false, true)] {
            let listener = if deployment_only {
                let deployment = format!(
                    "[worker]\nreconnect_initial_delay_ms = 10\nprovider_socket = {:?}\n",
                    deployed.to_str().unwrap()
                );
                fixture.directory.write("worker.toml", &deployment);
                &deployed_listener
            } else {
                &default_listener
            };
            let mut command = fixture.directory.azami();
            command
                .args(["worker", "start", "--config", "worker.toml"])
                .env("XDG_CONFIG_HOME", socket_directory)
                .env("XDG_DATA_HOME", &data_home)
                .env("XDG_RUNTIME_DIR", socket_directory);
            if explicit {
                command
                    .env("AZAMI_WORKER_PROVIDER_SOCKET", &socket)
                    .env("HERDR_SOCKET_PATH", socket_directory.join("absent.sock"));
            }
            let mut worker = WorkerProcess(command.spawn().unwrap());
            let recovery = async {
                // A closed observation socket makes the first subscription fail.
                // Serving the next attempt models Herdr becoming available later.
                drop(accept_request(listener, "events.subscribe").await);
                subscribe(listener).await
            };
            let subscription = tokio::select! {
                biased;
                result = &mut server => panic!("server exited during Herdr recovery: {result:?}"),
                status = worker.wait_for_exit() => {
                    panic!("Worker exited before Herdr recovery (explicit socket: {explicit}): {status}");
                }
                subscription = recovery => subscription,
            };
            if deployment_only {
                assert_member_socket(listener, None, Some(&absent)).await;
                assert_member_socket(&default_listener, Some(&socket), Some(&absent)).await;
            }
            // Closing the socket first could let this Worker reconnect into the next case.
            drop(worker);
            drop(subscription);
            if deployment_only {
                assert_member_socket(&default_listener, None, None).await;
            }
        }

        // Unlink the old address before replacing it with an endpoint that
        // refuses connections, even if a child still holds the old listener.
        std::fs::remove_file(&socket).unwrap();
        let _unnamed_not_listening = crate::socket_fixture::bind_without_listening(&socket);
        let main = socket_directory.join("herdr/sessions/main/herdr.sock");
        std::fs::create_dir_all(main.parent().unwrap()).unwrap();
        let _main_not_listening = crate::socket_fixture::bind_without_listening(&main);
        let named = socket_directory.join("herdr/sessions/work/herdr.sock");
        std::fs::create_dir_all(named.parent().unwrap()).unwrap();

        // Reset the deployment so the environment or implicit discovery applies.
        fixture
            .directory
            .write("worker.toml", "[worker]\nreconnect_initial_delay_ms = 10\n");
        for (session, late_socket, runtime) in [
            (None, &socket, socket_directory.join("implicit")),
            (Some("work"), &named, socket_directory.join("named")),
        ] {
            std::fs::create_dir(&runtime).unwrap();
            let mut command = fixture.directory.azami();
            command
                .args(["worker", "start", "--config", "worker.toml"])
                .env("XDG_CONFIG_HOME", socket_directory)
                .env("XDG_DATA_HOME", &data_home)
                .env("XDG_RUNTIME_DIR", &runtime);
            if let Some(session) = session {
                command.env("HERDR_SESSION", session);
            }

            let mut worker = WorkerProcess(command.spawn().unwrap());
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            let recovery = async {
                // The receipt listener starts after provider activation.
                let receipt = runtime.join("azami-hooks/receipt.sock");
                crate::receipt_socket::wait_for_listener(&receipt, deadline)
                    .await
                    .expect("Worker receipt listener must start before Herdr");
                if late_socket == &socket {
                    std::fs::remove_file(late_socket).unwrap();
                }
                let listener = UnixListener::bind(late_socket).unwrap();
                subscribe(&listener).await
            };
            let subscription = tokio::select! {
                status = worker.wait_for_exit() => {
                    panic!("Worker exited before the late Herdr listener (session: {session:?}): {status}");
                }
                subscription = tokio::time::timeout_at(deadline, recovery) => {
                    subscription.expect("Worker must observe the late listener at the selected path")
                }
            };
            drop(worker);
            drop(subscription);
        }

        let invalid = fixture
            .directory
            .azami()
            .args(["--json", "worker", "start", "--config", "worker.toml"])
            .env("XDG_CONFIG_HOME", socket_directory)
            .env("XDG_DATA_HOME", &data_home)
            .env("XDG_RUNTIME_DIR", socket_directory)
            .env("HERDR_SESSION", "../main")
            .output()
            .unwrap();
        assert_eq!(invalid.status.code(), Some(78), "{invalid:?}");
        let diagnostic = String::from_utf8_lossy(&invalid.stderr);
        assert!(diagnostic.contains("invalid_configuration"), "{diagnostic}");
        assert!(
            diagnostic.contains("Correct or unset HERDR_SESSION"),
            "{diagnostic}"
        );

        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn worker_join_reports_confirmed_node_when_credential_save_fails() {
        use super::pairing_terminal::{Terminal, finish};
        use secrecy::ExposeSecret as _;
        use std::{fs, os::unix::fs::PermissionsExt as _, process::Stdio};

        let fixture = ServerFixture::new("worker-credential-save-failure");
        let server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            4_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let pairing = operator.grant_worker_pairing().await.unwrap();
        let mut join = fixture.directory.azami();
        join.args(["--json", "worker", "join", &fixture.origin]);
        let credentials = fixture.directory.0.join("data/azami/credentials");
        let input = pairing.pairing_input.clone();
        let output = tokio::task::spawn_blocking(move || {
            let mut terminal = Terminal::new();
            let mut child = join
                .stdin(terminal.slave.try_clone().unwrap())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            terminal.wait_hidden(&mut child);
            // Preflight saw no store. The save must now refuse this unsafe directory.
            fs::create_dir_all(&credentials).unwrap();
            fs::set_permissions(&credentials, fs::Permissions::from_mode(0o755)).unwrap();
            terminal.send(format!("{}\n", input.expose_secret()).as_bytes());
            let output = finish(child);
            terminal.assert_restored();
            assert!(terminal.output().is_empty());
            assert_eq!(fs::read_dir(credentials).unwrap().count(), 0);
            output
        })
        .await
        .unwrap();
        assert_eq!(output.status.code(), Some(78));
        assert!(output.stdout.is_empty());
        let stderr = std::str::from_utf8(&output.stderr).unwrap();
        assert!(!stderr.contains(pairing.pairing_input.expose_secret()));
        assert!(!stderr.contains(OPERATOR));
        let report: serde_json::Value = serde_json::from_str(stderr).unwrap();
        assert_eq!(report["code"], "worker_credential_save_failed");
        assert_eq!(report["retry_safe"], false);
        assert_eq!(report["node_id"], pairing.node_id);
        assert_eq!(
            report["next_commands"],
            serde_json::json!([format!(
                "azami worker revoke {} {}",
                azami_cli::quote_shell_word(&fixture.origin),
                azami_cli::quote_shell_word(&pairing.node_id),
            )])
        );
        assert_eq!(
            Client::enroll_worker(&fixture.origin, 4_000, pairing.pairing_input)
                .await
                .err(),
            Some(ClientError::WorkerPairingInvalid),
        );
        let revoke = report["next_commands"][0].as_str().unwrap();
        let args = revoke.strip_prefix("azami ").unwrap();
        let mut revoke = fixture.directory.azami_at(std::path::Path::new("/bin/sh"));
        revoke.args([
            "-c",
            &format!("exec \"$1\" --lang en {args}"),
            "revoke",
            env!("CARGO_BIN_EXE_azami"),
        ]);
        let output = tokio::task::spawn_blocking(move || {
            let mut terminal = Terminal::new();
            let mut child = revoke
                .stdin(terminal.slave.try_clone().unwrap())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            terminal.wait_hidden(&mut child);
            terminal.send(format!("{OPERATOR}\n").as_bytes());
            let output = finish(child);
            terminal.assert_restored();
            assert!(terminal.output().is_empty());
            output
        })
        .await
        .unwrap();
        assert!(output.status.success(), "{output:?}");
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        let stderr = std::str::from_utf8(&output.stderr).unwrap();
        assert!(stderr.contains("Paste the Operator token and press Enter (input is hidden)"));
        for text in [stdout, stderr] {
            assert!(!text.contains(OPERATOR));
        }
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        assert!(
            !storage
                .revoke_worker_registration(&pairing.node_id)
                .await
                .unwrap()
        );
        server.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn worker_recovers_origin_after_pairing_was_consumed() {
        worker_recovers_origin(None).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_worker_recovers_origin_with_a_registered_credential() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let database_url = database.url();
        worker_recovers_origin(Some(database_url)).await;
    }

    #[cfg(unix)]
    async fn worker_recovers_origin(database_url: Option<&str>) {
        use secrecy::ExposeSecret as _;
        use std::{io::Write as _, process::Stdio};

        let fixture = ServerFixture::with_database_url("worker-recover-origin", database_url);
        let server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            4_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let pairing = operator.grant_worker_pairing().await.unwrap();
        let origin_path = fixture.directory.0.join("xdg/azami/worker-origin");
        std::fs::create_dir_all(origin_path.parent().unwrap()).unwrap();

        let mut join = fixture.directory.azami();
        join.args(["worker", "join", &fixture.origin]);
        let input = pairing.pairing_input.clone();
        let join_origin_path = origin_path.clone();
        let failed = tokio::task::spawn_blocking(move || {
            let mut child = join
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let staging = join_origin_path.with_extension(format!("new-{}", child.id()));
            std::fs::create_dir(&staging).unwrap();
            writeln!(child.stdin.take().unwrap(), "{}", input.expose_secret()).unwrap();
            let output = child.wait_with_output().unwrap();
            std::fs::remove_dir(staging).unwrap();
            output
        })
        .await
        .unwrap();
        assert_eq!(failed.status.code(), Some(78), "{failed:?}");
        super::assert_failure(
            &failed.stderr,
            "worker_origin_save_failed",
            false,
            &format!(
                "azami worker recover {}",
                azami_cli::quote_shell_word(&fixture.origin)
            ),
        );
        assert!(failed.stdout.is_empty());
        let diagnostic = std::str::from_utf8(&failed.stderr).unwrap();
        assert!(diagnostic.contains(&pairing.node_id));
        assert!(!diagnostic.contains(pairing.pairing_input.expose_secret()));
        assert_eq!(
            Client::enroll_worker(&fixture.origin, 4_000, pairing.pairing_input)
                .await
                .err(),
            Some(ClientError::WorkerPairingInvalid),
        );
        for (options, expected) in [
            (
                &["--lang", "en"][..],
                format!(
                    "Verified the Worker enrollment and saved server origin {}.\n",
                    fixture.origin
                ),
            ),
            (
                &["--lang", "ja"][..],
                format!(
                    "Worker の登録を確認し、サーバーのアドレス {} を保存しました。\n",
                    fixture.origin
                ),
            ),
            (&["--json"][..], "{\"result\":null}\n".to_owned()),
        ] {
            let mut recover = fixture.directory.azami();
            recover
                .args(options)
                .args(["worker", "recover", &fixture.origin]);
            let restored = tokio::task::spawn_blocking(move || recover.output().unwrap())
                .await
                .unwrap();
            assert!(restored.status.success(), "{restored:?}");
            assert_eq!(String::from_utf8(restored.stdout).unwrap(), expected);
            assert!(restored.stderr.is_empty());
            assert_eq!(
                std::fs::read_to_string(&origin_path).unwrap().trim_end(),
                fixture.origin
            );
        }
        assert_eq!(
            fixture
                .worker_client()
                .connect_worker(report())
                .await
                .unwrap()
                .node_id(),
            pairing.node_id,
        );

        operator.revoke_worker(&pairing.node_id).await.unwrap();
        std::fs::remove_file(&origin_path).unwrap();
        let mut recover = fixture.directory.azami();
        recover.args(["worker", "recover", &fixture.origin]);
        let rejected = tokio::task::spawn_blocking(move || recover.output().unwrap())
            .await
            .unwrap();
        assert!(!rejected.status.success(), "{rejected:?}");
        assert!(!origin_path.exists());
        server.abort();
    }

    #[tokio::test]
    async fn worker_enrollment_is_operator_only_single_use_and_survives_server_restart() {
        let fixture = ServerFixture::new("worker-connection");
        let first_server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            1_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        assert_eq!(operator.connect().await, Ok(1));
        let unprivileged = Client::new(
            &fixture.origin,
            1_000,
            Credential::Worker(SecretString::from(LEGACY_WORKER)),
        )
        .unwrap();
        assert_eq!(
            unprivileged.grant_worker_pairing().await.err(),
            Some(ClientError::RemoteAuthenticationRejected)
        );
        let revoked = operator.grant_worker_pairing().await.unwrap();
        operator.revoke_worker(&revoked.node_id).await.unwrap();
        assert_eq!(
            Client::enroll_worker(&fixture.origin, 1_000, revoked.pairing_input)
                .await
                .err(),
            Some(ClientError::WorkerPairingRevoked)
        );
        let link = operator.grant_worker_pairing().await.unwrap();
        #[cfg(unix)]
        let new_client = {
            fixture.directory.write(
                "invalid-worker.toml",
                "[worker]\nreconnect_initial_delay_ms = 2000\nreconnect_max_delay_ms = 100\n",
            );
            let invalid = fixture
                .directory
                .azami()
                .args([
                    "worker",
                    "--config",
                    "invalid-worker.toml",
                    "join",
                    &fixture.origin,
                ])
                .output()
                .unwrap();
            assert_eq!(invalid.status.code(), Some(78), "{invalid:?}");
            fixture.directory.write(
                "long-heartbeat.toml",
                "[worker]\nheartbeat_interval_ms = 20000\n",
            );
            let mut join = fixture.directory.azami();
            join.args([
                "worker",
                "--config",
                "long-heartbeat.toml",
                "join",
                &fixture.origin,
            ]);
            let input = link.pairing_input.clone();
            let joined = tokio::task::spawn_blocking(move || {
                use secrecy::ExposeSecret as _;
                use std::{io::Write as _, process::Stdio};
                let mut command = join
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                writeln!(command.stdin.take().unwrap(), "{}", input.expose_secret()).unwrap();
                command.wait_with_output().unwrap()
            })
            .await
            .unwrap();
            assert!(joined.status.success(), "{joined:?}");
            assert!(
                String::from_utf8_lossy(&joined.stdout).contains(&fixture.origin),
                "{joined:?}"
            );
            assert!(joined.stderr.is_empty(), "{joined:?}");
            let mut start = fixture.directory.azami();
            start.args(["worker", "start", "--config", "long-heartbeat.toml"]);
            let rejected = tokio::task::spawn_blocking(move || start.output().unwrap())
                .await
                .unwrap();
            assert_eq!(rejected.status.code(), Some(78), "{rejected:?}");
            super::assert_failure(
                &rejected.stderr,
                "invalid_configuration",
                false,
                "azami worker --help",
            );
            || fixture.worker_client()
        };
        #[cfg(not(unix))]
        let new_client = {
            let enrollment =
                Client::enroll_worker(&fixture.origin, 1_000, link.pairing_input.clone())
                    .await
                    .unwrap();
            let origin = &fixture.origin;
            move || {
                Client::new(
                    origin,
                    1_000,
                    Credential::Worker(enrollment.credential.clone()),
                )
                .unwrap()
            }
        };
        assert_eq!(
            Client::enroll_worker(&fixture.origin, 1_000, link.pairing_input)
                .await
                .err(),
            Some(ClientError::WorkerPairingInvalid)
        );

        let client = new_client();
        let first = client.connect_worker(report()).await.unwrap();
        let mut first_stream = first.subscribe_deliveries().await.unwrap();
        first.heartbeat().await.unwrap();
        assert_eq!(first.node_id(), link.node_id);
        let replacement = client.connect_worker(report()).await.unwrap();
        assert_eq!(replacement.node_id(), first.node_id());
        assert_ne!(first.generation(), replacement.generation());
        replacement.heartbeat().await.unwrap();
        let expired = first.heartbeat().await.unwrap_err();
        assert_eq!(expired.code(), "worker_delivery_connection_expired");
        assert!(
            timeout(Duration::from_secs(1), first_stream.receive())
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );

        first_server.abort();
        assert!(first_server.await.unwrap_err().is_cancelled());
        let second_server = fixture.start().await;
        let reconnected = new_client().connect_worker(report()).await.unwrap();
        assert_eq!(reconnected.node_id(), link.node_id);
        assert_ne!(reconnected.generation(), replacement.generation());
        assert_eq!(
            unprivileged.revoke_worker(&link.node_id).await,
            Err(ClientError::RemoteAuthenticationRejected)
        );
        let reconnected_stream = reconnected.subscribe_deliveries().await.unwrap();
        drop(reconnected_stream);
        timeout(Duration::from_secs(2), async {
            loop {
                match reconnected.heartbeat().await {
                    Ok(()) => tokio::task::yield_now().await,
                    Err(error) if error.code() == "worker_delivery_connection_expired" => break,
                    Err(error) => panic!("unexpected disconnect outcome: {error}"),
                }
            }
        })
        .await
        .expect("dropping the stream did not retire the generation");

        let timing = azami_config::WorkerDeployment {
            heartbeat_interval_ms: std::num::NonZeroU64::new(100),
            ..Default::default()
        }
        .resolve()
        .unwrap();
        let (first_node, first_generation) = run_worker_once(&new_client(), timing).await;
        assert_eq!(first_node, link.node_id);
        assert_ne!(first_generation, reconnected.generation());

        let (second_node, second_generation) = run_worker_once(&new_client(), timing).await;
        assert_eq!(second_node, first_node);
        assert_ne!(first_generation, second_generation);

        let current = client.connect_worker(report()).await.unwrap();
        let mut reconnected_stream = current.subscribe_deliveries().await.unwrap();
        operator.revoke_worker(&link.node_id).await.unwrap();
        operator.revoke_worker(&link.node_id).await.unwrap();
        assert!(
            timeout(Duration::from_secs(1), reconnected_stream.receive())
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
        assert_eq!(
            client.connect_worker(report()).await.err(),
            Some(ClientError::RemoteAuthenticationRejected)
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let directory = fixture.directory.0.join("data/azami/credentials");
            let file = std::fs::read_dir(directory)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o644)).unwrap();
            let unsafe_store = fixture
                .directory
                .azami()
                .args(["--lang", "en", "worker", "start"])
                .output()
                .unwrap();
            assert_eq!(unsafe_store.status.code(), Some(78), "{unsafe_store:?}");
            super::assert_failure(
                &unsafe_store.stderr,
                "invalid_configuration",
                false,
                "azami worker join --help",
            );
            assert!(
                String::from_utf8(unsafe_store.stderr)
                    .unwrap()
                    .contains("owner-only")
            );
        }
        second_server.abort();
    }
    #[tokio::test]
    #[ignore = "opt-in loopback Worker connection latency experiment"]
    async fn worker_connect_latency() {
        let fixture = ServerFixture::new("worker-connect-latency");
        let server = fixture.start().await;
        let operator = Client::new(
            &fixture.origin,
            1_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let link = operator.grant_worker_pairing().await.unwrap();
        let enrolled = Client::enroll_worker(&fixture.origin, 1_000, link.pairing_input)
            .await
            .unwrap();
        let client = Client::new(
            &fixture.origin,
            1_000,
            Credential::Worker(enrolled.credential),
        )
        .unwrap();
        let mut samples = Vec::new();
        for index in 0..33 {
            let started = std::time::Instant::now();
            let worker = client.connect_worker(report()).await.unwrap();
            let subscription = worker.subscribe_deliveries().await.unwrap();
            let elapsed = started.elapsed().as_micros();
            assert_eq!(worker.node_id(), enrolled.node_id);
            drop(subscription);
            if index >= 3 {
                samples.push(elapsed);
            }
        }
        samples.sort_unstable();
        eprintln!(
            "worker_connect samples={} min_us={} p50_us={} p95_us={} max_us={}",
            samples.len(),
            samples[0],
            samples[14],
            samples[28],
            samples[29]
        );
        server.abort();
    }
}

#[test]
fn config_explain_uses_defaults_without_creating_configuration_files() {
    let fixture = ServerConfigFixture::new("explain-defaults");
    fixture.write(".git/HEAD", "ref: refs/heads/main\n");

    let output = fixture
        .azami()
        .env("HOME", fixture.0.join("home"))
        .env_remove("AZAMI_DATABASE_URL")
        .args(["config", "explain"])
        .output()
        .expect("start azami without configuration");

    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let settings = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "client.unary_deadline_ms = 30000 (default)",
        "delivery.deadline_ms = 30000 (default)",
    ] {
        assert!(settings.lines().any(|line| line == expected), "{settings}");
    }
    for (language, replayable, other) in
        [("en", "30 seconds", "10 seconds"), ("ja", "30 秒", "10 秒")]
    {
        let help = fixture
            .azami()
            .args(["--lang", language, "config", "explain", "--help"])
            .output()
            .unwrap();
        assert!(help.status.success(), "{help:?}");
        let help = String::from_utf8(help.stdout).unwrap();
        let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in ["client.unary_deadline_ms", replayable, other] {
            assert!(help.contains(expected), "{help}");
        }
    }

    for relative in [
        "xdg/azami/config.toml",
        "home/.config/azami/config.toml",
        ".config/azami.toml",
        ".azami.toml",
    ] {
        assert!(!fixture.0.join(relative).exists(), "created {relative}");
    }
}

#[cfg(unix)]
#[test]
fn hook_install_rejects_an_overlong_receipt_socket_before_changing_settings() {
    let fixture = ServerConfigFixture::new("install-hooks-overlong-socket");
    let paths = ["claude/settings.json", "codex/hooks.json"];
    let originals = ["{\n  \"hooks\": {}\n}\n", "{ \"hooks\": {} }\n"];
    for (path, original) in paths.into_iter().zip(originals) {
        fixture.write(path, original);
    }
    let runtime = fixture.0.join("r".repeat(160));
    for (args, message) in [
        (
            &["--lang", "en"][..],
            "The Worker receipt socket path exceeds the Unix socket limit",
        ),
        (
            &["--lang", "ja"][..],
            "Worker の受領ソケットのパスが Unix ソケットの上限を超えています",
        ),
        (
            &["--json"][..],
            r#"{"code":"worker_receipt_socket_path_too_long""#,
        ),
    ] {
        let output = fixture
            .azami()
            .args(args)
            .args(["hooks", "install"])
            .env("HOME", fixture.0.join("home"))
            .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
            .env("CODEX_HOME", fixture.0.join("codex"))
            .env("XDG_RUNTIME_DIR", &runtime)
            .output()
            .unwrap();
        let settings = paths.map(|path| std::fs::read_to_string(fixture.0.join(path)).unwrap());
        assert_eq!(
            output.status.code(),
            Some(78),
            "{args:?}: {output:?}, settings: {settings:?}"
        );
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
        assert!(diagnostic.contains(message), "{diagnostic}");
        assert!(diagnostic.contains("XDG_RUNTIME_DIR"), "{diagnostic}");
        if args == ["--json"] {
            assert!(diagnostic.contains(r#""retry_safe":false"#), "{diagnostic}");
        }
        assert_eq!(settings, originals.map(str::to_owned));
        assert!(!runtime.exists());
    }
}

#[test]
#[cfg(unix)]
fn hook_install_preserves_handlers_and_is_idempotent() {
    use std::{io::Write as _, os::unix::fs::PermissionsExt as _, process::Stdio};

    let fixture = ServerConfigFixture::new("install-hooks");
    let original = r#"{"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":"other-hook"},{"type":"command","command":"azami hook-receipt","timeout":1}]}],"Stop":[]},"custom":true}"#;
    let paths = ["claude/settings.json", "codex/hooks.json"];
    for path in paths {
        fixture.write(path, original);
    }
    let home = fixture.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    fixture.write(
        "bin/azami",
        "#!/bin/sh\nprintf '%s' old > old-azami-called\nexit 2\n",
    );
    std::fs::set_permissions(
        fixture.0.join("bin/azami"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let install = |json, language| {
        let mut command = fixture.azami();
        command.args(["--lang", language]);
        if json {
            command.arg("--json");
        }
        command
            .args(["hooks", "install"])
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
            .env("CODEX_HOME", fixture.0.join("codex"))
            .env("XDG_RUNTIME_DIR", runtime.path())
            .output()
            .unwrap()
    };
    let first = install(false, "ja");
    assert!(first.status.success(), "{:?}", first.stderr);
    let summary = String::from_utf8(first.stdout).unwrap();
    for (line, path) in summary.lines().zip(paths) {
        assert_eq!(
            line,
            format!(
                "{} に受領フックを設定しました。",
                fixture.0.join(path).display()
            )
        );
    }
    assert_eq!(summary.lines().count(), 2);
    let configured = paths.map(|path| std::fs::read_to_string(fixture.0.join(path)).unwrap());
    let token = "a".repeat(64);
    for (index, (file, provider_fields)) in configured
        .iter()
        .zip(["", r#","turn_id":"fixture-turn""#])
        .enumerate()
    {
        assert!(file.contains("other-hook"));
        assert!(file.contains("\"Stop\": []"));
        assert!(file.contains("\"custom\": true"));
        assert!(!file.contains("\"azami hook-receipt\""));
        assert_eq!(
            file.matches(" hook-receipt ").count(),
            if index == 0 { 4 } else { 1 }
        );
        let settings: serde_json::Value = serde_json::from_str(file).unwrap();
        let starts = &settings["hooks"]["SessionStart"];
        if index == 0 {
            assert_eq!(starts[0]["matcher"], "clear");
            assert_eq!(starts[1]["matcher"], "startup|resume|fork");
            assert_eq!(settings["hooks"]["SessionEnd"][0]["matcher"], "clear");
            assert_eq!(
                starts[0]["hooks"][0]["command"],
                installed_receipt_hook(file)
            );
            assert_eq!(
                starts[1]["hooks"][0]["command"],
                installed_receipt_hook(file)
            );
        } else {
            assert!(starts.is_null());
        }
        assert!(file.contains(env!("CARGO_BIN_EXE_azami")));
        let command = installed_receipt_hook(file);
        let mut hook = Command::new("/bin/sh")
            .args(["-c", command])
            .env_clear()
            .env("PATH", fixture.0.join("bin"))
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
            .env("CODEX_HOME", fixture.0.join("codex"))
            .env("XDG_RUNTIME_DIR", runtime.path())
            .current_dir(&fixture.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        write!(
            hook.stdin.take().unwrap(),
            r#"{{"hook_event_name":"UserPromptSubmit","session_id":"fixture","prompt":"hello\n\n[azami-delivery:v1 delivery:42 {token}]"{provider_fields}}}"#
        )
        .unwrap();
        let output = hook.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(
            output.stdout.is_empty() && output.stderr.is_empty(),
            "{output:?}"
        );
        assert!(!fixture.0.join("old-azami-called").exists());
    }
    let unchanged = install(false, "en");
    assert!(unchanged.status.success(), "{unchanged:?}");
    let text = String::from_utf8(unchanged.stdout).unwrap();
    for (line, path) in text.lines().zip(paths) {
        assert_eq!(
            line,
            format!(
                "The receipt hook is already configured in {}.",
                fixture.0.join(path).display()
            )
        );
    }
    assert_eq!(text.lines().count(), 2);

    let repeated = install(true, "en");
    assert!(repeated.status.success(), "{repeated:?}");
    let result: serde_json::Value = serde_json::from_slice(&repeated.stdout).unwrap();
    for (settings, path) in result["result"]["settings"]
        .as_array()
        .unwrap()
        .iter()
        .zip(paths)
    {
        assert_eq!(
            settings["settings_file"],
            fixture.0.join(path).to_str().unwrap()
        );
        assert_eq!(settings["changed"], false);
    }
    assert_eq!(result["result"]["settings"].as_array().unwrap().len(), 2);
    assert_eq!(
        configured,
        paths.map(|path| std::fs::read_to_string(fixture.0.join(path)).unwrap())
    );
}

#[cfg(unix)]
#[test]
fn hook_install_preserves_unverified_commands_and_refuses_duplicates() {
    use std::{fs, os::unix::fs::symlink};

    let home = tempfile::tempdir_in("/tmp").unwrap();
    let root = home.path();
    for dir in [
        ".claude",
        ".codex",
        ".agents/skills/local",
        "config",
        "data",
        "rt",
    ] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    let skill = root.join(".agents/skills/local/SKILL.md");
    fs::write(&skill, "local edit").unwrap();
    let entry = root.join("azami-current");
    let actual = fs::canonicalize(env!("CARGO_BIN_EXE_azami")).unwrap();
    symlink(&actual, &entry).unwrap();
    let claude = root.join(".claude/settings.json");
    let codex = root.join(".codex/hooks.json");
    let settings = |commands: &[&str]| {
        let handlers: Vec<_> = commands
            .iter()
            .map(|command| serde_json::json!({"type": "command", "timeout": 1, "command":command}))
            .collect();
        serde_json::to_vec(&serde_json::json!({
            "custom": true, "hooks": {"UserPromptSubmit": [{"hooks": handlers}]}
        }))
        .unwrap()
    };
    let install = || {
        Command::new(&entry)
            .env_clear()
            .env("HOME", root)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_RUNTIME_DIR", root.join("rt"))
            .current_dir(root)
            .args(["--json", "hooks", "install"])
            .output()
            .unwrap()
    };

    let generated = |executable: &std::path::Path| {
        format!(
            "'{}' hook-receipt >/dev/null 2>&1 || : # azami-delivery-receipt:v1",
            executable.display()
        )
    };
    let previous = generated(&actual);
    fs::write(&claude, settings(&[&previous])).unwrap();
    let first = install();
    assert!(first.status.success(), "{first:?}");
    let output: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(
        output,
        serde_json::json!({"result": {"warnings": [], "settings": [
            {"settings_file": claude, "changed": true},
            {"settings_file": codex, "changed": true},
        ]}})
    );
    let installed = [&claude, &codex].map(|file| fs::read_to_string(file).unwrap());
    assert_eq!(installed_receipt_hook(&installed[0]), generated(&entry));
    let repeated = install();
    assert!(repeated.status.success(), "{repeated:?}");
    assert_eq!(
        installed,
        [&claude, &codex].map(|file| fs::read_to_string(file).unwrap())
    );

    let old_homebrew = generated(&root.join("unverified/opt/homebrew/bin/azami"));
    let unmarked = "'/missing/azami' hook-receipt >/dev/null 2>&1 || :";
    let routed = installed_receipt_hook(&installed[1]);
    let wrapper = routed.replacen(
        &entry.display().to_string(),
        &root.join("user-wrapper").display().to_string(),
        1,
    );
    assert_ne!(wrapper, routed);
    let same_binary_generic = generated(&entry);
    let different_route = routed.replace("/rt/azami-hooks/", "/other/azami-hooks/");
    assert_ne!(different_route, routed);
    for commands in [
        vec![wrapper.as_str()],
        vec![routed, different_route.as_str()],
        vec![routed, same_binary_generic.as_str()],
        vec![old_homebrew.as_str()],
        vec![unmarked],
    ] {
        // Claude has a pending update. A Codex conflict must preserve both files.
        let claude_before = settings(&[&previous]);
        let codex_before = settings(&commands);
        fs::write(&claude, &claude_before).unwrap();
        fs::write(&codex, &codex_before).unwrap();
        let rejected = install();
        assert_eq!(rejected.status.code(), Some(1), "{rejected:?}");
        let diagnostic = String::from_utf8(rejected.stderr).unwrap();
        assert_eq!(diagnostic.lines().count(), 1);
        assert!(
            diagnostic.contains("hook_settings_conflict"),
            "{diagnostic}"
        );
        assert!(diagnostic.contains("hooks.json"), "{diagnostic}");
        assert_eq!(fs::read(&claude).unwrap(), claude_before);
        assert_eq!(fs::read(&codex).unwrap(), codex_before);
    }
    assert_eq!(fs::read_to_string(skill).unwrap(), "local edit");
}

#[cfg(unix)]
fn installed_receipt_hook(settings: &str) -> &str {
    settings
        .split("\"command\":")
        .skip(1)
        .filter_map(|rest| rest.trim_start().strip_prefix('"')?.split_once('"'))
        .map(|(command, _)| command)
        .find(|command| command.contains(" hook-receipt "))
        .expect("installed command without JSON escapes")
}

#[test]
fn hook_install_and_uninstall_round_trip_settings() {
    let fixture = ServerConfigFixture::new("hook-round-trip");
    let settings = [
        (
            "claude/settings.json",
            concat!(
                "{\n",
                "  \"hooks\": {\n",
                "    \"PreToolUse\": [\n",
                "      {\n",
                "        \"hooks\": [\n",
                "          {\n",
                "            \"command\": \"rtk hook claude\",\n",
                "            \"type\": \"command\"\n",
                "          }\n",
                "        ]\n",
                "      }\n",
                "    ]\n",
                "  },\n",
                "  \"keep\": true\n",
                "}\n",
            ),
        ),
        ("codex/hooks.json", "{\n  \"keep\": \":\"\n}\n"),
    ];
    for (path, original) in settings {
        fixture.write(path, original);
    }
    for verb in ["install", "install", "uninstall", "uninstall"] {
        let output = run_hook_settings(&fixture, verb);
        assert!(output.status.success(), "{verb}: {output:?}");
    }
    for (path, expected) in settings {
        assert_eq!(
            std::fs::read_to_string(fixture.0.join(path)).unwrap(),
            expected
        );
    }
}

#[cfg(unix)]
#[test]
fn hook_install_and_uninstall_accept_a_renamed_executable() {
    let fixture = ServerConfigFixture::new("hook-renamed");
    let executable = fixture.0.join("azami-dev");
    executable_fixture::copy_executable(env!("CARGO_BIN_EXE_azami"), &executable);
    for path in ["claude/settings.json", "codex/hooks.json"] {
        fixture.write(path, "{}\n");
    }

    let run = |verb| {
        let output = Command::new(&executable)
            .env_clear()
            .current_dir(&fixture.0)
            .env("HOME", fixture.0.join("home"))
            .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
            .env("CODEX_HOME", fixture.0.join("codex"))
            .args(["--lang", "en", "hooks", verb])
            .output()
            .unwrap();
        assert!(output.status.success(), "{verb}: {output:?}");
    };
    let settings = || {
        ["claude/settings.json", "codex/hooks.json"]
            .map(|path| std::fs::read_to_string(fixture.0.join(path)).unwrap())
    };

    run("install");
    let installed = settings();
    for file in &installed {
        assert!(installed_receipt_hook(file).contains("/azami-dev"));
    }
    run("install");
    assert_eq!(settings(), installed);
    run("uninstall");
    assert_eq!(settings(), ["{}\n", "{}\n"]);
}

#[test]
fn hook_uninstall_does_not_write_when_uninstalled() {
    let fixture = ServerConfigFixture::new("hook-missing");
    let codex = " {\"hooks\":{\"UserPromptSubmit\":[]}}\n";
    fixture.write("codex/hooks.json", codex);
    let output = run_hook_settings(&fixture, "uninstall");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "Claude Code: No managed receipt hook found.\nCodex: No managed receipt hook found.\n"
    );
    let json = fixture
        .azami()
        .args(["--json", "hooks", "uninstall"])
        .env("HOME", fixture.0.join("home"))
        .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
        .env("CODEX_HOME", fixture.0.join("codex"))
        .output()
        .unwrap();
    assert!(json.status.success(), "{json:?}");
    assert!(json.stderr.is_empty(), "{json:?}");
    assert_eq!(json.stdout, b"{\"result\":null}\n");
    assert!(!fixture.0.join("claude/settings.json").exists());
    assert_eq!(
        std::fs::read(fixture.0.join("codex/hooks.json")).unwrap(),
        codex.as_bytes()
    );
}

#[test]
fn hook_uninstall_refuses_invalid_or_ambiguous_settings_before_either_write() {
    let fixture = ServerConfigFixture::new("hook-uninstall-legacy");
    let before = r#"{ "hooks": {"UserPromptSubmit":[{"hooks":[{"type":"command","command":"azami hook-receipt"}]}]},"keep":true }"#;
    fixture.write("claude/settings.json", before);
    for invalid in [
        "{",
        r#"{"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":"azami hook-receipt --unrecognized"}]}]}}"#,
    ] {
        fixture.write("codex/hooks.json", invalid);
        let output = run_hook_settings(&fixture, "uninstall");
        assert!(!output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("hook_uninstall_failed"));
        assert_eq!(
            std::fs::read_to_string(fixture.0.join("claude/settings.json")).unwrap(),
            before
        );
        assert_eq!(
            std::fs::read_to_string(fixture.0.join("codex/hooks.json")).unwrap(),
            invalid
        );
    }

    fixture.write("codex/hooks.json", before);
    assert!(run_hook_settings(&fixture, "uninstall").status.success());
    for path in ["claude/settings.json", "codex/hooks.json"] {
        assert_eq!(
            std::fs::read_to_string(fixture.0.join(path)).unwrap(),
            "{\n  \"keep\": true\n}\n"
        );
    }
}

#[test]
fn hook_uninstall_keeps_settings_added_after_installation() {
    let fixture = ServerConfigFixture::new("hook-uninstall-edited");
    assert!(run_hook_settings(&fixture, "install").status.success());
    let path = fixture.0.join("claude/settings.json");
    let installed = std::fs::read_to_string(&path).unwrap();
    let edited = format!("{{ \"other\": [ 4 ] ,{}", &installed[1..]);
    std::fs::write(&path, edited).unwrap();

    let output = run_hook_settings(&fixture, "uninstall");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "Claude Code: Removed the managed receipt hook.\nCodex: Removed the managed receipt hook.\n"
    );
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "{\n  \"other\": [\n    4\n  ]\n}\n"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.0.join("codex/hooks.json")).unwrap(),
        "{}\n"
    );
}

#[test]
fn hook_uninstall_help_describes_removal_in_both_languages() {
    let fixture = ServerConfigFixture::new("hook-uninstall-help");
    for (language, expected) in [
        ("en", "Remove Azami delivery receipt hooks"),
        ("ja", "Azami の受領フックを削除"),
    ] {
        let output = fixture
            .azami()
            .args(["--lang", language, "hooks", "uninstall", "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains(expected),
            "{output:?}"
        );
    }
}

fn run_hook_settings(fixture: &ServerConfigFixture, verb: &str) -> std::process::Output {
    fixture
        .azami()
        .args(["--lang", "en", "hooks", verb])
        .env("HOME", fixture.0.join("home"))
        .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
        .env("CODEX_HOME", fixture.0.join("codex"))
        .output()
        .unwrap()
}

#[cfg(unix)]
const UNVERIFIED_LEGACY_RECEIPT_HOOK: &str = r#"{"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":"'/missing/azami' hook-receipt >/dev/null 2>&1 || :"}]}]}}"#;

#[cfg(unix)]
#[test]
fn retained_legacy_hook_warns_in_the_selected_language_or_json_result() {
    let fixture = ServerConfigFixture::new("unverified-hook-output");
    fixture.write("claude/settings.json", UNVERIFIED_LEGACY_RECEIPT_HOOK);
    let paths = || {
        let mut command = fixture.azami();
        command
            .env("HOME", fixture.0.join("home"))
            .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
            .env("CODEX_HOME", fixture.0.join("codex"));
        command
    };
    for (language, expected) in [
        ("en", "unverified legacy receipt hook"),
        ("ja", "旧形式の受領フックを保持"),
    ] {
        let output = paths()
            .args(["--lang", language, "hooks", "uninstall"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<_> = stderr.lines().collect();
        assert_eq!(lines.len(), 2, "{output:?}");
        assert!(
            lines[0].starts_with("Claude Code: ") && lines[0].contains(expected),
            "{output:?}"
        );
        assert!(lines[1].starts_with("Codex: "), "{output:?}");
    }
    let output = paths()
        .args(["--lang", "ja", "--json", "hooks", "uninstall"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let result = std::str::from_utf8(&output.stdout).unwrap();
    assert_eq!(result.lines().count(), 1, "{result}");
    assert!(
        result.starts_with(r#"{"result":{"warnings":[{"#),
        "{result}"
    );
    assert_eq!(
        result
            .matches(r#""code":"unverified_legacy_receipt_hook""#)
            .count(),
        1,
        "{result}"
    );
    let settings = fixture.0.join("claude/settings.json");
    assert!(
        result.contains(&format!(r#""settings_file":"{}""#, settings.display())),
        "{result}"
    );
    assert!(
        result.contains(r#""message":"An unverified legacy receipt hook"#),
        "{result}"
    );
    assert_eq!(
        std::fs::read_to_string(settings).unwrap(),
        UNVERIFIED_LEGACY_RECEIPT_HOOK
    );
}

#[cfg(unix)]
#[test]
fn hook_settings_conflict_keeps_stderr_as_one_json_diagnostic() {
    let fixture = ServerConfigFixture::new("unverified-hook-conflict");
    fixture.write("claude/settings.json", "{}");
    fixture.write("codex/hooks.json", "{}");
    let lock = std::fs::File::create(fixture.0.join("codex/.azami-hooks.json.lock")).unwrap();
    lock.try_lock().unwrap();
    let output = fixture
        .azami()
        .env("HOME", fixture.0.join("home"))
        .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
        .env("CODEX_HOME", fixture.0.join("codex"))
        .args(["--json", "hooks", "install"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
    assert_eq!(diagnostic.lines().count(), 1, "{diagnostic}");
    assert!(
        diagnostic.starts_with('{') && diagnostic.ends_with("}\n"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains(r#""code":"hook_settings_conflict""#),
        "{diagnostic}"
    );
}

#[test]
fn hook_install_does_not_replace_an_invalid_config() {
    let fixture = ServerConfigFixture::new("invalid-hooks");
    fixture.write("claude/settings.json", "{}");
    let invalid = r#"{"hooks":{"UserPromptSubmit":null}}"#;
    fixture.write("codex/hooks.json", invalid);
    let output = fixture
        .azami()
        .args(["hooks", "install"])
        .env("HOME", fixture.0.join("home"))
        .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
        .env("CODEX_HOME", fixture.0.join("codex"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        std::fs::read_to_string(fixture.0.join("claude/settings.json")).unwrap(),
        "{}"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.0.join("codex/hooks.json")).unwrap(),
        invalid
    );
}

#[cfg(unix)]
#[tokio::test]
async fn hook_receipt_fails_open_on_bad_input_and_stalled_stdin() {
    use std::{process::Stdio, time::Duration};
    use tokio::io::AsyncWriteExt as _;

    let fixture = ServerConfigFixture::new("hook-fail-open");
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let token = "a".repeat(64);
    for (args, input, keep_stdin_open, broken_socket, valid_frame) in [
        (vec!["--unexpected"], String::new(), false, false, false),
        (vec![], String::from("invalid-json"), false, false, false),
        (
            vec![],
            format!(
                r#"{{"hook_event_name":"UserPromptSubmit","session_id":"fixture","prompt":"hello\n\n[azami-delivery:v1 delivery:42 {token}]"}}"#
            ),
            false,
            false,
            true,
        ),
        (
            vec![],
            format!(
                r#"{{"hook_event_name":"UserPromptSubmit","session_id":"fixture","turn_id":"fixture-turn","prompt":"hello\n\n[azami-delivery:v1 delivery:42 {token}]"}}"#
            ),
            false,
            true,
            true,
        ),
        (vec![], String::from("{"), true, false, false),
    ] {
        if broken_socket {
            std::fs::create_dir(runtime.path().join("azami-hooks")).unwrap();
            std::fs::write(runtime.path().join("azami-hooks/receipt.sock"), "").unwrap();
        }
        let mut command = tokio::process::Command::from(fixture.azami());
        let mut child = command
            .arg("hook-receipt")
            .args(&args)
            .env("HOME", &fixture.0)
            .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
            .env("CODEX_HOME", fixture.0.join("codex"))
            .env("XDG_RUNTIME_DIR", runtime.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).await.unwrap();
        let _held_stdin = keep_stdin_open.then_some(stdin);
        let output = tokio::time::timeout(Duration::from_secs(3), child.wait_with_output())
            .await
            .expect("receipt hook must exit even when stdin is held open")
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        if valid_frame {
            let diagnostic = String::from_utf8(output.stderr).unwrap();
            assert!(
                diagnostic.contains("Hook receipt not acknowledged for Delivery delivery:42"),
                "{diagnostic:?}"
            );
            assert!(!diagnostic.contains(&token));
        } else {
            assert!(output.stderr.is_empty(), "{output:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn installed_codex_hook_records_an_unreachable_worker_and_fails_open() {
    use std::{io::Write as _, os::unix::fs::PermissionsExt as _, process::Stdio};

    let fixture = ServerConfigFixture::new("codex-hook-diagnostic");
    let codex = fixture.0.join("codex");
    let diagnostic = codex.join("azami-hook-receipt-error.log");
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let install = fixture
        .azami()
        .args(["hooks", "install"])
        .env("HOME", &fixture.0)
        .env("CLAUDE_CONFIG_DIR", fixture.0.join("claude"))
        .env("CODEX_HOME", &codex)
        .env("XDG_RUNTIME_DIR", runtime.path())
        .output()
        .unwrap();
    assert!(install.status.success(), "{install:?}");
    assert!(!diagnostic.exists());
    let settings = std::fs::read_to_string(codex.join("hooks.json")).unwrap();
    let token = "a".repeat(64);
    for delivery in ["delivery:41", "delivery:42"] {
        let mut child = Command::new("/bin/sh")
            .args(["-c", installed_receipt_hook(&settings)])
            .env_clear()
            .env("HOME", &fixture.0)
            .env("CODEX_HOME", &codex)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        write!(
            child.stdin.take().unwrap(),
            r#"{{"hook_event_name":"UserPromptSubmit","session_id":"fixture","prompt":"private fixture body\n\n[azami-delivery:v1 {delivery} {token}]"}}"#
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
        let recorded = std::fs::read_to_string(&diagnostic).unwrap();
        assert_eq!(recorded.lines().count(), 1);
        assert!(recorded.contains(&format!(
            "Hook receipt not acknowledged for Delivery {delivery}:"
        )));
        assert!(!recorded.contains("private fixture body"));
        assert!(!recorded.contains(&token));
        assert_eq!(
            std::fs::metadata(&diagnostic).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[cfg(unix)]
#[test]
fn installed_claude_hook_keeps_only_the_latest_private_forwarding_failure() {
    use std::{fs, os::unix::fs::PermissionsExt as _};

    let fixture = tempfile::tempdir_in("/tmp").unwrap();
    let root = fixture.path();
    let claude = root.join("claude");
    let codex = root.join("codex");
    let diagnostic = claude.join("azami-hook-receipt-error.log");
    let child_command = |program: &str| {
        let mut command = Command::new(program);
        command
            .env_clear()
            .current_dir(root)
            .env("HOME", root)
            .env("CLAUDE_CONFIG_DIR", &claude)
            .env("CODEX_HOME", &codex)
            .env("XDG_RUNTIME_DIR", root);
        command
    };
    let install = child_command(env!("CARGO_BIN_EXE_azami"))
        .args(["hooks", "install"])
        .output()
        .unwrap();
    assert!(install.status.success(), "{install:?}");
    let settings = fs::read_to_string(claude.join("settings.json")).unwrap();
    let input = root.join("prompt.json");
    let run = |prompt: String| {
        let payload = serde_json::json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": "private-session",
            "prompt": prompt,
        });
        // Make the complete submission available before the hook starts its deadline.
        fs::write(&input, payload.to_string()).unwrap();
        let result = child_command("/bin/sh")
            .args(["-c", installed_receipt_hook(&settings)])
            .stdin(fs::File::open(&input).unwrap())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert!(result.stdout.is_empty() && result.stderr.is_empty());
    };
    run("ordinary prompt".into());
    assert!(!diagnostic.exists());
    fs::write(&diagnostic, "previous failure\n").unwrap();
    let token = "a".repeat(64);
    run(format!(
        "<cross-session-message from-mode=\"default\">\nprivate body\n\n[azami-delivery:v1 delivery:42 {token}]\n</cross-session-message>"
    ));
    let record = fs::read_to_string(&diagnostic).unwrap();
    assert_eq!(
        record,
        "Claude Code hook receipt not acknowledged (worker_socket_missing): Worker receipt socket not found. Run azami worker status.\n"
    );
    assert!(!codex.join("azami-hook-receipt-error.log").exists());
    assert_eq!(
        fs::metadata(&diagnostic).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[cfg(unix)]
#[tokio::test]
async fn hook_receipt_sends_only_framed_metadata_to_the_local_worker() {
    verify_installed_hook_receipt(false).await;
}

#[cfg(unix)]
#[tokio::test]
async fn installed_hook_forwards_compact_receipts_and_ignores_unreadable_markers() {
    verify_installed_hook_receipt(true).await;
}

#[cfg(unix)]
async fn verify_installed_hook_receipt(compact: bool) {
    use sha2::{Digest as _, Sha256};
    use std::io::Write;
    use std::process::Stdio;
    use std::time::Duration;

    use azami_client::{ReceiptSource, ReceiptStage};
    use azami_worker::hook_receipts::Listener;

    let fixture = ServerConfigFixture::new(if compact {
        "hook-receipt-compact"
    } else {
        "hook-receipt-framed"
    });
    let home = fixture.0.join("home");
    let claude = fixture.0.join("claude");
    let codex = fixture.0.join("codex");
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let install = fixture
        .azami()
        .args(["hooks", "install"])
        .env("HOME", &home)
        .env("CLAUDE_CONFIG_DIR", &claude)
        .env("CODEX_HOME", &codex)
        .env("XDG_RUNTIME_DIR", runtime.path())
        .output()
        .unwrap();
    assert!(install.status.success(), "{install:?}");
    let codex_settings = std::fs::read_to_string(codex.join("hooks.json")).unwrap();
    let socket = runtime.path().join("azami-hooks/receipt.sock");
    let listener = Listener::bind(&socket).unwrap();
    let daemon_runtime = tempfile::tempdir_in("/tmp").unwrap();
    let mut child = Command::new("/bin/sh")
        .args(["-c", installed_receipt_hook(&codex_settings)])
        .env_clear()
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", daemon_runtime.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (id, token) = if compact {
        ("0123abcd", "0123abcd")
    } else {
        (
            "delivery:42",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        )
    };
    let prompt = if compact {
        azami_message::DeliveryFrame::append_reference("private-value", token)
    } else {
        azami_message::DeliveryFrame::new(id, token)
            .unwrap()
            .append_to("private-value")
    };
    let input = serde_json::json!({"hook_event_name":"UserPromptSubmit", "session_id":"observed",
        "turn_id":"fixture-turn", "prompt":prompt})
    .to_string();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let mut child_output = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap());
    let (submitted, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let allow_save = std::sync::Arc::new(tokio::sync::Notify::new());
    let allow_save_in_fixture = std::sync::Arc::clone(&allow_save);
    let serve = tokio::spawn(
        listener.serve(Duration::from_secs(2), async move |request| {
            submitted.send(request).unwrap();
            allow_save_in_fixture.notified().await;
        }),
    );
    let request = tokio::select! {
        biased;
        request = tokio::time::timeout(Duration::from_secs(2), requests.recv()) => {
            request.expect("Worker did not receive the hook submission").unwrap()
        }
        output = &mut child_output => panic!("hook exited before the durable save: {output:?}"),
    };
    allow_save.notify_one();
    let output = tokio::time::timeout(Duration::from_secs(2), child_output)
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success() && output.stdout.is_empty() && output.stderr.is_empty(),
        "{output:?}"
    );
    assert_eq!(request.command_id, format!("hook-turn-started:{id}"));
    let receipt = request.receipt.as_option().unwrap();
    assert_eq!(receipt.delivery_id, id);
    assert_eq!(receipt.stage.as_known(), Some(ReceiptStage::TurnStarted));
    assert_eq!(receipt.source.as_known(), Some(ReceiptSource::AgentHook));
    let evidence = request.hook_evidence.as_option().unwrap();
    assert_eq!(evidence.session_id, "observed");
    assert_eq!(
        evidence.token_digest.as_slice(),
        Sha256::digest(token.as_bytes()).as_slice()
    );
    assert_eq!(request.require_input_admission, compact);

    if compact {
        for bad in [
            "[azami-delivery:v3 not-hex]",
            "[azami-delivery:v99 0123abcd]",
        ] {
            let mut hook = Command::new("/bin/sh")
                .args(["-c", installed_receipt_hook(&codex_settings)])
                .env_clear()
                .env("HOME", &home)
                .env("XDG_RUNTIME_DIR", daemon_runtime.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let input = serde_json::json!({"hook_event_name":"UserPromptSubmit",
                "session_id":"observed", "turn_id":"fixture-turn",
                "prompt":format!("private value\n\n{bad}")});
            write!(hook.stdin.take().unwrap(), "{input}").unwrap();
            let output = hook.wait_with_output().unwrap();
            assert!(
                output.status.success() && output.stdout.is_empty() && output.stderr.is_empty()
            );
            assert!(requests.try_recv().is_err());
        }
    }
    let output = fixture
        .azami()
        .args(["hook-receipt", "--json"])
        .env("XDG_RUNTIME_DIR", runtime.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success() && output.stdout.is_empty() && output.stderr.is_empty());
    assert!(requests.try_recv().is_err());
    serve.abort();
    assert!(serve.await.unwrap_err().is_cancelled());
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn managed_claude_rejects_json_before_accessing_the_terminal() {
    use std::os::unix::process::CommandExt as _;

    let output = ServerConfigFixture::new("managed-claude-json")
        .azami()
        .process_group(0)
        .args(["--json", "agent", "run", "claude"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "invalid_arguments");
}

#[test]
fn cli_mistakes_redact_input_and_explain_local_operator_credentials() {
    let fixture = ServerConfigFixture::new("safe-cli-repairs");
    for language in ["en", "ja"] {
        for json in [false, true] {
            let mut command = fixture.azami();
            command.args(["--lang", language]);
            if json {
                command.arg("--json");
            }
            let output = command
                .args([
                    "task",
                    "create",
                    "--team",
                    "private-run-fixture",
                    "--member",
                    "private-assignee-fixture",
                    "--summary",
                    "private-summary-fixture",
                    "--acceptance",
                    "--private-token-fixture",
                ])
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2));
            assert!(output.stdout.is_empty());
            let text = String::from_utf8(output.stderr).unwrap();
            assert!(!text.contains("private-"), "{text}");
            assert!(text.contains("--acceptance='--example'"), "{text}");
            assert!(text.contains("azami task create --help"));
        }
    }
    for args in [
        vec!["pane", "list"],
        vec!["team", "show", "--team", "private-run-fixture"],
        vec![
            "team",
            "create",
            "fixture-team",
            "--formation",
            "private-path-fixture",
            "--seat",
            "coordinator=member@fixture",
        ],
    ] {
        let output = fixture
            .azami()
            .arg("--json")
            .args(args)
            .arg("--operator")
            .env("AZAMI_SERVER_URL", "http://127.0.0.1:1")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(12));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(!text.contains("private-"));
        assert!(!text.contains("member current"));
        let report: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(report["diagnostic"]["reason"], "missing_local_credential");
        assert!(report["message"].as_str().unwrap().contains("Member seat"));
    }
}

#[test]
fn cli_mistakes_ip_and_enum_repairs_use_help_and_allowed_values() {
    let fixture = ServerConfigFixture::new("typed-cli-repairs");
    for language in ["en", "ja"] {
        for json in [false, true] {
            for (args, help, option, choices) in [
                (
                    vec!["server", "start", "--bind-address", "--private-value"],
                    "azami server start --help",
                    "--bind-address",
                    false,
                ),
                (
                    vec!["server", "start", "--bind-address=private-value"],
                    "azami server start --help",
                    "--bind-address",
                    false,
                ),
                (
                    vec!["task", "write", "--kind", "--private-value"],
                    "azami task write --help",
                    "--kind",
                    true,
                ),
                (
                    vec!["task", "write", "--kind=private-value"],
                    "azami task write --help",
                    "--kind",
                    true,
                ),
            ] {
                let mut command = fixture.azami();
                command.args(["--lang", language]);
                if json {
                    command.arg("--json");
                }
                let output = command.args(args).output().unwrap();
                assert_eq!(output.status.code(), Some(2));
                assert!(output.stdout.is_empty());
                let text = String::from_utf8(output.stderr).unwrap();
                assert!(text.contains(help), "{text}");
                assert!(!text.contains("--example"), "{text}");
                assert!(!text.contains("private-value"), "{text}");
                if choices {
                    assert!(text.contains("progress, result"), "{text}");
                }
                if json {
                    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                    assert_eq!(value["next_commands"][0], help);
                    if value["diagnostic"]["reason"] == "unknown_argument" {
                        assert!(value["diagnostic"]["input_position"].is_u64());
                        assert!(value["diagnostic"].get("arguments").is_none());
                    } else {
                        assert_eq!(
                            value["diagnostic"]["arguments"],
                            serde_json::json!([option])
                        );
                    }
                    assert_eq!(value["code"], "invalid_arguments");
                } else if choices {
                    assert!(text.contains(if language == "ja" {
                        "指定できる値"
                    } else {
                        "Allowed values"
                    }));
                }
            }
        }
    }
}

#[test]
fn legacy_formation_defaults_are_rejected_before_network_dispatch() {
    let fixture = ServerConfigFixture::new("legacy-formation-defaults");
    fixture.write("formation.toml", "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[assignment_defaults]\nacceptance = ['private fixture content']\n");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    for json in [false, true] {
        let mut command = fixture.azami();
        command
            .env(
                "AZAMI_SERVER_URL",
                format!("http://{}", listener.local_addr().unwrap()),
            )
            .env("AZAMI_TOKEN", "local-fixture-credential")
            .args([
                "--lang",
                "en",
                "team",
                "create",
                "legacy-start",
                "--operator",
                "--formation",
                "formation.toml",
                "--command-id",
                "legacy-start",
                "--seat",
                "lead=member@fixture",
            ]);
        if json {
            command.arg("--json");
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let diagnostic = String::from_utf8(output.stderr).unwrap();
        assert!(diagnostic.contains("line 6, column 2"), "{diagnostic}");
        assert!(
            diagnostic.contains("Rename assignment_defaults to task_defaults; keep version = 1"),
            "{diagnostic}"
        );
        assert!(!diagnostic.contains("private fixture content"));
        if json {
            let value: serde_json::Value = serde_json::from_str(&diagnostic).unwrap();
            assert_eq!(value["code"], "invalid_arguments");
        }
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[tokio::test]
async fn irreversible_team_names_dispatch_inspection_only() {
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::time::timeout;

    let fixture = ServerConfigFixture::new("team-name-pre-dispatch");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    fixture.write(
        "xdg/azami/config.toml",
        &format!(
            "version = 1\nserver_url = 'http://{}'\n",
            listener.local_addr().unwrap()
        ),
    );
    let methods = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let received = methods.clone();
    let peer = tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            let method = line.split_whitespace().nth(1).unwrap().to_owned();
            received.lock().unwrap().push(method.clone());
            let mut length = 0;
            loop {
                line.clear();
                assert_ne!(stream.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                let (header, value) = line.split_once(':').unwrap();
                if header.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).await.unwrap();
            let response: &[u8] = match method.as_str() {
                "/azami.v1.HandshakeService/Handshake" => b"\x0a\x04\x08\x01\x10\x01\x10\x01",
                // ReadRunStatusResponse: run_id (field 1), team_name (field 33).
                "/azami.v1.FormationService/ReadRunStatus" => {
                    b"\x0a\x0frun:replacement\x8a\x02\x06reused"
                }
                _ => panic!("Unexpected write RPC: {method}"),
            };
            stream.write_all(format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/proto\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                response.len()
            ).as_bytes()).await.unwrap();
            stream.write_all(response).await.unwrap();
        }
    });

    for args in [
        &["close", "reused"][..],
        &["rename", "--team", "reused", "--name", "proposed"],
        &["rename", "reused", "--name", "proposed"],
        &[
            "abandon-input",
            "reused",
            "--delivery",
            "delivery:1",
            "--reason",
            "test",
        ],
    ] {
        let mut command = fixture.azami();
        command
            .env(azami_config::CLIENT_TOKEN_ENV, "fixture-operator")
            .args(["--json", "team"])
            .args(args)
            .args(["--operator", "--command-id", "uncommitted-original"]);
        let output = timeout(
            Duration::from_secs(5),
            tokio::task::spawn_blocking(move || command.output().unwrap()),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(report["code"], "team_target_id_required");
        assert_eq!(
            report["next_commands"],
            serde_json::json!(["azami team show --team='run:replacement' --operator"])
        );
    }
    assert_eq!(
        *methods.lock().unwrap(),
        [
            "/azami.v1.HandshakeService/Handshake",
            "/azami.v1.FormationService/ReadRunStatus"
        ]
        .repeat(4)
    );
    peer.abort();
}

#[test]
fn team_selectors_explain_invalid_input_and_conflicting_spellings() {
    let fixture = ServerConfigFixture::new("team-selector-diagnostics");
    for (args, code, help) in [
        (
            &["show", "not a name"][..],
            "invalid_arguments",
            "azami team show --help",
        ),
        (
            &["show", "first", "--team", "second"][..],
            "conflicting_target",
            "azami team show --help",
        ),
        (
            &[
                "rename",
                "first",
                "--team",
                "second",
                "--name",
                "new",
                "--command-id",
                "command",
            ][..],
            "conflicting_target",
            "azami team rename --help",
        ),
    ] {
        let output = fixture
            .azami()
            .args(["--json", "team"])
            .args(args)
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(report["code"], code);
        assert_eq!(report["next_commands"][0], help);
        assert!(!String::from_utf8_lossy(&output.stderr).contains("not a name"));
    }
    for (action, placeholder) in [
        ("show", "NAME-OR-ID"),
        ("create", "NAME-OR-ID"),
        ("close", "TEAM-ID"),
        ("rename", "TEAM-ID"),
    ] {
        let output = fixture
            .azami()
            .args(["team", action, "--help"])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&output.stdout).contains(placeholder),
            "{output:?}"
        );
    }
}

#[cfg(unix)]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
