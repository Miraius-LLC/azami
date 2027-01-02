#[cfg(all(unix, feature = "bundled-herdr"))]
#[path = "support/herdr_registration.rs"]
mod herdr_registration;

#[path = "support/enrolled_worker.rs"]
mod enrolled_worker;
#[path = "support/fixture_operator.rs"]
mod fixture_operator;
#[path = "support/isolated_service.rs"]
mod isolated_service;
#[cfg(all(unix, feature = "bundled-herdr"))]
#[path = "support/receipt_socket.rs"]
mod receipt_socket;
#[path = "support/skill_discovery.rs"]
mod skill_discovery;
#[cfg(all(unix, feature = "bundled-herdr"))]
#[path = "support/socket.rs"]
mod socket_fixture;
mod support;

use std::process::Command;

/// Stop a hung test. A correct run finishes long before this. The limit stays below the
/// product's 30-second sweep, which could otherwise stand in for a lost signal.
#[cfg(unix)]
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

#[cfg(unix)]
#[test]
fn skills_install_skips_disabled_legacy_role_from_linked_codex_config() {
    use std::{fs, os::unix::fs::symlink};

    let temp = tempfile::tempdir().unwrap();
    skill_discovery::isolate_skill_discovery(temp.path());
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
    let status = azami().arg("show").output().unwrap();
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
    skill_discovery::isolate_skill_discovery(temp.path());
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
            .env("USERPROFILE", &home)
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
    skill_discovery::isolate_skill_discovery(temp.path());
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
fn message_list_refuses_the_removed_sent_flag_with_json_help() {
    let fixture = ServerConfigFixture::new("message-list-removed-sent");
    let output = fixture
        .azami()
        .args(["--json", "message", "list", "--sent"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "invalid_arguments");
    assert_eq!(diagnostic["exit_code"], 2);
    assert!(
        diagnostic["next_commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|command| command == "azami message list --help"),
        "{diagnostic}"
    );
}

#[test]
fn message_write_explains_a_command_id_conflicting_with_send_input() {
    use std::io::Seek as _;

    let fixture = ServerConfigFixture::new("message-lookup-input");
    let marker = "C03-private-body-marker";
    for (body, message) in [
        (marker.repeat(1024).into_bytes(), "exceeds 16 KiB"),
        ([marker.as_bytes(), b"\xff"].concat(), "not valid UTF-8"),
    ] {
        let path = fixture.0.join("body.txt");
        std::fs::write(&path, body).unwrap();
        for flags in [&[][..], &["--json"][..]] {
            let output = fixture
                .azami()
                .args(["--lang", "en"])
                .args(flags)
                .args(["message", "write", "coordinator"])
                .stdin(std::fs::File::open(&path).unwrap())
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(
                !stderr.contains(marker),
                "CLI echoed a rejected Message body"
            );
            assert!(stderr.contains(message), "{stderr}");
            if !flags.is_empty() {
                let diagnostic: serde_json::Value = serde_json::from_str(&stderr).unwrap();
                assert_eq!(diagnostic["code"], "invalid_arguments");
            }
        }
    }
    fixture.write("body.txt", "private-body");
    for (mode, expected) in [
        ("en", "The Message was not sent."),
        ("ja", "メッセージは送信されていません。"),
        ("json", "The Message was not sent."),
    ] {
        for destination in [
            &[][..],
            &["run:private-destination"][..],
            &["member", "private-member"][..],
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
fn message_lookup_rejects_piped_body_without_consuming_it() {
    use std::io::{Read as _, Write as _};

    let fixture = ServerConfigFixture::new("message-lookup-pipe");
    let (mut reader, mut writer) = std::io::pipe().unwrap();
    writer.write_all(b"unsent body").unwrap();
    drop(writer);
    let output = fixture
        .azami()
        .args([
            "--lang",
            "en",
            "--json",
            "message",
            "write",
            "--team=run:lookup-fixture",
            "--command-id=original-command",
        ])
        .stdin(reader.try_clone().unwrap())
        .output()
        .unwrap();
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{diagnostic}");
    assert_eq!(diagnostic["code"], "invalid_arguments");
    assert!(
        diagnostic["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("The Message was not sent.")),
        "{diagnostic}"
    );
    let mut unread = Vec::new();
    reader.read_to_end(&mut unread).unwrap();
    assert_eq!(unread, b"unsent body");
}

#[test]
fn invalid_stage_one_targets_stop_before_credentials() {
    let fixture = ServerConfigFixture::new("stage-one-targets");
    for (args, expected_code, option, next) in [
        (
            &["team", "show", ""][..],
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
            "TASK",
            "azami task write --help",
        ),
        (
            &["task", "read", " "][..],
            "missing_target",
            "TASK",
            "azami task read --help",
        ),
        (
            &["task", "close", "task:one", "--task", "task:other"][..],
            "invalid_arguments",
            "Unknown argument",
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
        ("write", &["private-value", "--kind", "result"]),
        ("wait", &["task:valid", "private-value"]),
        ("close", &["private-value"]),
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
fn member_add_explains_conflicting_modes_before_credentials() {
    let fixture = ServerConfigFixture::new("member-add-modes");
    for args in [
        &["review@test", "--new-role", "docs@other"][..],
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
                error.contains("ROLE[@LABEL]") && error.contains("--new-role"),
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
        (&["worker", "--help"][..], &["start", "stop", "restart"][..]),
        (&["node", "--help"][..], &["add", "show", "delete"][..]),
        (
            &["server", "--help"][..],
            &["start", "show", "--config"][..],
        ),
        (&["server", "start", "--help"][..], &["--config"][..]),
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
        .args(["--json", "team", "show", "fixture-run"])
        .env("AZAMI_SERVER_URL", "http://127.0.0.1:1")
        .env("AZAMI_TOKEN", "fixture-operator")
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
            &["--lang", "ja", "worker", "start", "--help"][..],
            "en",
            &["Worker のデプロイ設定", "--config"][..],
        ),
        (
            &["--lang", "en", "worker", "start", "--help"][..],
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
                "azami skills read coordinator",
            ][..],
        ),
        (
            &["--lang=ja", "server", "start", "--help"][..],
            "en",
            &["使い方:", "中央サーバーを起動", "--config"][..],
        ),
        (
            &["--lang", "en", "--help"][..],
            "ja",
            &[
                "Usage:",
                "Coordinate coding agents",
                "azami skills read coordinator",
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
            "Install delivery receipt hooks for Claude Code and Codex, or for Antigravity with --agent agy",
        ),
        (
            "ja",
            "使い方:",
            "ローカルのエージェント受領フックを管理",
            "Claude Code・Codex に、配送の受け取りを記録するフックを入れます。Antigravity には --agent agy を付けます",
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
                &["config", "show", "--help"][..],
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
        (
            "team show",
            "[NAME-OR-ID]",
            "Inspect Team state",
            "Team の状態",
        ),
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
            for item in [expected, option] {
                assert!(text.contains(item), "{text}");
            }
            if command == "team show" {
                assert!(
                    text.lines().any(|line| line.ends_with("azami team show")),
                    "{text}"
                );
            }
            if command == "task list" {
                let history = if lang == "ja" {
                    ["終了・取り消しと配送の履歴", "task_id の重複を除いて"]
                } else {
                    [
                        "closed and canceled Tasks and Delivery history",
                        "Count distinct task_id values",
                    ]
                };
                for item in history.into_iter().chain(["--all", "--json"]) {
                    assert!(text.contains(item), "{text}");
                }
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
            "Omit the Task ID",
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
            "Task ID を省略できます",
            "受け取る Member が行う作業を説明",
            "複数の条件は --acceptance を繰り返します",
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
            "azami task create member-2",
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
            "必要に応じて Task を取り消す理由を記録します"
        } else {
            "Optionally record why the Task is canceled"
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
            "[TASK]",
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
fn the_manual_input_settlement_command_is_rejected() {
    let fixture = ServerConfigFixture::new("retired-input-settlement");
    let output = fixture
        .azami()
        .args([
            "--json",
            "team",
            "abandon-input",
            "run:fixture",
            "--delivery",
            "delivery:fixture",
            "--reason",
            "unknown",
            "--command-id",
            "fixture",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(failure["code"], "invalid_arguments");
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
        assert!(
            show.contains("NAME-OR-ID") && show.contains("Team"),
            "{show}"
        );
        let add = help("member", "add");
        for text in [
            "Formation",
            "identity_pending",
            "azami member add review@review-pane",
            "azami member add --new-role docs@docs-pane",
            "azami pane list",
        ] {
            assert!(add.contains(text), "{add}");
        }
        let delete = help("member", "delete");
        let moving = help("member", "move");
        assert!(moving.contains("--role"), "{moving}");
        for text in [&delete, &moving] {
            assert!(text.contains("Task"), "{text}");
        }
        assert!(help("team", "close").contains("NAME-OR-ID"));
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
    let (status, code, english, japanese, next) = (
        12,
        "client_authentication_failed",
        "No saved Worker enrollment is available.",
        "保存済みの Worker 登録がありません。",
        "azami node add --help",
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
        terminal.contains("Server の管理者に承認を依頼してください"),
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
        .args(["server", "start"])
        .output()
        .expect("start azami");
    assert_eq!(output.status.code(), Some(78));
    assert_failure(
        &output.stderr,
        "server_configuration_invalid",
        false,
        "azami server show config",
    );
}

fn available_port() -> String {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
        .to_string()
}

/// Run a Server that fails at its Ledger. It opens the health port first and refuses port
/// zero, so another process can take a free port before the Server binds it. Try another then.
fn failed_server_output(command: &mut Command) -> std::process::Output {
    use std::{
        process::Stdio,
        time::{Duration, Instant},
    };

    // A Ledger that accepts the connection starts a Server that never exits.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let health = available_port();
        let mut server = command
            .env("AZAMI_HEALTH_PORT", &health)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        while server.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                server.kill().unwrap();
                let output = server.wait_with_output().unwrap();
                panic!("the Server kept running instead of failing: {output:?}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let output = server.wait_with_output().unwrap();
        // The failure names the port, so a test can still expect another port to be in use.
        if !String::from_utf8_lossy(&output.stdout).contains("listener_address_in_use")
            || !String::from_utf8_lossy(&output.stderr).contains(&health)
        {
            return output;
        }
        assert!(Instant::now() < deadline, "no free health port: {output:?}");
    }
}

fn assert_ledger_connection_failure(url: &str, cause: &str, retry_safe: bool) {
    let fixture = ServerConfigFixture::new(cause);
    let config = "fixture's server.toml";
    fixture.write(config, "");
    let output = failed_server_output(
        fixture
            .azami()
            .args(["--json", "server", "start"])
            .env("AZAMI_CONFIG", config)
            .env("AZAMI_DATABASE_URL", url),
    );
    let next = if retry_safe && cfg!(windows) {
        r#"if ([string]::IsNullOrEmpty($env:AZAMI_DATABASE_URL)) { throw 'Restore the original AZAMI_DATABASE_URL' }; azami server start --config 'fixture''s server.toml'"#
    } else if retry_safe {
        r#"AZAMI_DATABASE_URL="${AZAMI_DATABASE_URL:?Restore the original AZAMI_DATABASE_URL}" azami server start --config 'fixture'\''s server.toml'"#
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
    assert_eq!(output.status.code(), Some(1), "{output:?}");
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
    let output = failed_server_output(
        fixture
            .azami()
            .args(["--json", "server", "start"])
            .env("AZAMI_DATABASE_URL", "sqlite://private-value.db?mode=rwc"),
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = std::str::from_utf8(&output.stderr).unwrap();
    let diagnostic: serde_json::Value =
        serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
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
        let output = failed_server_output(
            fixture
                .azami()
                .env_remove("AZAMI_DATABASE_URL")
                .args(args)
                .args(["server", "start", "--config", "deployment.toml"]),
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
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
    let url = "sqlite://private-value/missing.db?mode=rw";
    let output = failed_server_output(
        fixture
            .azami()
            .args(["--json", "server", "start", "--listen", "127.0.0.1:7420"])
            .env("AZAMI_DATABASE_URL", url),
    );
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

async fn assert_newer_ledger_is_refused(url: &str) {
    use azami_storage::{MigrationMode, Storage, test_fixtures};

    let storage = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    test_fixtures::activate_future_event_version(&storage)
        .await
        .unwrap();
    let active = test_fixtures::fixture_active_event_versions(&storage)
        .await
        .unwrap();
    let fixture = ServerConfigFixture::new("newer-ledger");
    for (args, guidance) in [
        (&["--lang", "en"][..], "Update this Server"),
        (&["--lang", "ja"][..], "Server をその版以降に更新"),
        (&["--lang", "ja", "--json"][..], "Update this Server"),
    ] {
        let output = failed_server_output(
            fixture
                .azami()
                .args(args)
                .args(["server", "start"])
                .env("AZAMI_DATABASE_URL", url),
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains(guidance),
            "{stderr}\n{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(stderr.contains("azami --version"), "{stderr}");
        assert!(!stderr.contains(url), "{stderr}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            stdout.contains(r#""code":"ledger_reader_incompatible""#),
            "{stdout}"
        );
        assert!(!stdout.contains("Server listening"), "{stdout}");
        if args.contains(&"--json") {
            let report: serde_json::Value =
                serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
            assert_eq!(report["code"], "ledger_reader_incompatible");
            assert_eq!(report["retry_safe"], false);
            assert_eq!(report["recovery_action"], "use_compatible_release");
            assert_eq!(
                report["next_commands"],
                serde_json::json!(["azami --version"])
            );
        } else {
            assert!(stderr.contains("ledger_reader_incompatible: "), "{stderr}");
            assert!(stderr.contains("retry_safe: false"), "{stderr}");
        }
    }
    assert_eq!(
        test_fixtures::fixture_active_event_versions(&storage)
            .await
            .unwrap(),
        active
    );
}

#[tokio::test]
async fn sqlite_ledger_used_by_a_newer_server_is_explained() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("newer.db");
    assert_newer_ledger_is_refused(&format!("sqlite://{}?mode=rwc", path.display())).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_ledger_used_by_a_newer_server_is_explained() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    assert_newer_ledger_is_refused(database.url()).await;
}

/// Start the Server in every output form and check the shared startup classification.
fn assert_start_refused(
    fixture: &ServerConfigFixture,
    args: &[&str],
    expected_code: (&str, i32),
    next: &str,
    texts: (&[&str], &[&str]),
) {
    let run = |command: &mut Command| command.output().unwrap();
    assert_start_refused_by(run, fixture, args, expected_code, next, texts);
}

fn assert_start_refused_by(
    run: impl Fn(&mut Command) -> std::process::Output,
    fixture: &ServerConfigFixture,
    args: &[&str],
    (code, exit): (&str, i32),
    next: &str,
    (english, japanese): (&[&str], &[&str]),
) {
    for (flags, expected) in [
        (&["--lang", "en"][..], english),
        (&["--lang", "ja"][..], japanese),
        (&["--lang", "ja", "--json"][..], english),
    ] {
        let output = run(fixture
            .azami()
            .args(flags)
            .args(["server", "start"])
            .args(args));
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(exit), "{stderr}\n{stdout}");
        for text in [&stdout, &stderr] {
            assert!(!text.contains("private-value"), "{text}");
        }
        assert!(stdout.contains(&format!(r#""code":"{code}""#)), "{stdout}");
        assert!(!stdout.contains("Server listening"), "{stdout}");
        if flags.contains(&"--json") {
            let report: serde_json::Value =
                serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
            assert_eq!(report["code"], code);
            assert_eq!(report["retry_safe"], false);
            assert_eq!(report["exit_code"], exit);
            assert_eq!(report["next_commands"], serde_json::json!([next]));
            let message = report["message"].as_str().unwrap();
            for part in expected {
                assert!(message.contains(part), "{part}: {message}");
            }
        } else {
            assert_failure(stderr.as_bytes(), code, false, next);
            for part in expected {
                assert!(stderr.contains(part), "{part}: {stderr}");
            }
        }
    }
}

#[test]
fn server_start_names_the_configuration_file_and_setting_to_correct() {
    let fixture = ServerConfigFixture::new("explain-configuration-file");
    std::fs::create_dir_all(fixture.0.join("directory.toml")).unwrap();
    for (file, source, english, japanese) in [
        (
            "missing.toml",
            None,
            &["missing.toml does not exist", "AZAMI_CONFIG"][..],
            &["missing.toml がありません", "AZAMI_CONFIG"][..],
        ),
        (
            "directory.toml",
            None,
            &["Cannot read", "directory.toml"],
            &["directory.toml を読めません"],
        ),
        (
            "unknown.toml",
            Some("# 設定\nlisten = '127.0.0.1:0'\ndatabse_url = 'private-value'\n"),
            &["Line 3", "unknown.toml", "databse_url"],
            &["unknown.toml の 3 行目", "databse_url"],
        ),
        (
            "nested.toml",
            Some("[enrollment_admin]\nbootstrap_sha = 'private-value'\n"),
            &["Line 2", "nested.toml", "enrollment_admin.bootstrap_sha"],
            &["nested.toml の 2 行目", "enrollment_admin.bootstrap_sha"],
        ),
        (
            "type.toml",
            Some("listen = '127.0.0.1:0'\nhealth_port = 'private-value'\n"),
            &["Line 2", "type.toml", "health_port"],
            &["type.toml の 2 行目", "health_port"],
        ),
        (
            "syntax.toml",
            Some("database_url = postgres://azami:private-value@db/azami\n"),
            &["line 1", "syntax.toml"],
            &["syntax.toml の 1 行目"],
        ),
        (
            "quoted.toml",
            Some("'postgres://azami:private-value@db' = 1\n"),
            &["line 1", "quoted.toml"],
            &["quoted.toml の 1 行目"],
        ),
    ] {
        if let Some(source) = source {
            fixture.write(file, source);
        }
        assert_start_refused(
            &fixture,
            &["--config", file],
            ("server_configuration_invalid", 78),
            &format!("azami server show config --config '{file}'"),
            (english, japanese),
        );
    }

    for (source, english, japanese) in [
        (
            "version = 1\n[server]\nhealth_prot = 'private-value'\n",
            "server.health_prot",
            "server.health_prot",
        ),
        ("version = 2\n", "version = 1", "version = 1"),
    ] {
        fixture.write("xdg/azami/config.toml", source);
        assert_start_refused(
            &fixture,
            &[],
            ("server_configuration_invalid", 78),
            "azami server show config",
            (&["config.toml", english], &["config.toml", japanese]),
        );
    }
    assert!(!fixture.0.join("ledger.sqlite").exists());
}

#[test]
fn server_start_identifies_the_port_that_is_in_use() {
    use std::io::{BufRead as _, BufReader};

    let fixture = ServerConfigFixture::new("explain-port-in-use");
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let held_port = held.local_addr().unwrap().port();
    // Another program that accepts connections without speaking HTTP.
    std::thread::spawn(move || held.incoming().for_each(drop));
    let start = |config: &str| {
        let command = format!("start --config '{config}'");
        if cfg!(windows) {
            format!(
                "if ([string]::IsNullOrEmpty($env:AZAMI_DATABASE_URL)) {{ throw 'Restore the original AZAMI_DATABASE_URL' }}; azami server {command}"
            )
        } else {
            format!(
                r#"AZAMI_DATABASE_URL="${{AZAMI_DATABASE_URL:?Restore the original AZAMI_DATABASE_URL}}" azami server {command}"#
            )
        }
    };
    let write = |file: &str, api: &str, health: &str| {
        fixture.write(
            file,
            &format!("listen = '127.0.0.1:{api}'\nhealth_port = {health}\n"),
        );
    };
    let held_port = held_port.to_string();
    // The health port opens first, so the API port in this file is never used.
    write("health.toml", "7420", &held_port);
    assert_start_refused(
        &fixture,
        &["--config", "health.toml"],
        ("listener_address_in_use", 1),
        &start("health.toml"),
        (
            &["Health check port", &held_port],
            &["ヘルスチェックのポート", &held_port],
        ),
    );
    fixture.write("api.toml", &format!("listen = '127.0.0.1:{held_port}'\n"));
    assert_start_refused_by(
        failed_server_output,
        &fixture,
        &["--config", "api.toml"],
        ("listener_address_in_use", 1),
        &start("api.toml"),
        (&["API port", &held_port], &["API のポート", &held_port]),
    );

    // Another process can take a free port before the Server binds it. Try others then.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let (_running, _log, health) = loop {
        let health = available_port();
        write("server.toml", &available_port(), &health);
        let running = fixture
            .azami()
            .args(["server", "start", "--config", "server.toml"])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut running = core::mem::DropGuard::new(running, |mut running| {
            let _ = running.kill();
            let _ = running.wait();
        });
        let mut log = BufReader::new(running.stdout.take().unwrap()).lines();
        let mut lines = Vec::new();
        if log.by_ref().map(Result::unwrap).any(|line| {
            let listening = line.contains("Server listening");
            lines.push(line);
            listening
        }) {
            break (running, log, health);
        }
        assert!(
            lines
                .iter()
                .any(|line| line.contains("listener_address_in_use"))
                && std::time::Instant::now() < deadline,
            "the first Server must start: {lines:?}"
        );
    };
    assert_start_refused(
        &fixture,
        &["--config", "server.toml"],
        ("listener_address_in_use", 1),
        "azami server show --config 'server.toml'",
        (
            &["Another Server is already running", &health],
            &["別の Server がすでに動いています", &health],
        ),
    );
}

#[test]
fn server_start_names_the_port_setting_to_correct() {
    let fixture = ServerConfigFixture::new("explain-port-setting");
    for (file, source, code, english, japanese) in [
        (
            "listen.toml",
            "listen = '127.0.0.1:private-value'\n",
            "invalid_port",
            &["listen", "from 1 to 65535"][..],
            &["listen", "1 から 65535"][..],
        ),
        (
            "no-port.toml",
            "listen = 'private-value'\n",
            "invalid_port",
            &["listen", "from 1 to 65535"],
            &["listen", "1 から 65535"],
        ),
        (
            "health.toml",
            "health_port = 0\n",
            "invalid_port",
            &["health_port", "from 1 to 65535"],
            &["health_port", "1 から 65535"],
        ),
        (
            "same.toml",
            "listen = '127.0.0.1:7999'\nhealth_port = 7999\n",
            "port_conflict",
            &["both use port 7999", "AZAMI_HEALTH_PORT"],
            &["同じポート 7999", "AZAMI_HEALTH_PORT"],
        ),
    ] {
        fixture.write(file, source);
        assert_start_refused(
            &fixture,
            &["--config", file],
            (code, 78),
            &format!("azami server show config --config '{file}'"),
            (english, japanese),
        );
    }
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
    assert_eq!(output.status.code(), Some(78));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("\"code\":\"port_conflict\""), "{stdout}");
    assert!(!stdout.contains("Server listening"), "{stdout}");
    assert_failure(
        &output.stderr,
        "port_conflict",
        false,
        "azami server show config --listen '127.0.0.1:7420'",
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
                "azami node add --help"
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
            let check = command().arg("show").output().await.unwrap();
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
        "Check database availability and writer contention, restart the server, then run azami server show."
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
        if cfg!(windows) {
            "azami server show --config 'fixture''s server.toml'"
        } else {
            "azami server show --config 'fixture'\\''s server.toml'"
        },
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
        (
            (
                "Azami-Readiness-Reason: ledger_reader_lease_expired\r\n",
                "readiness_check_failed",
                4,
                starting.3,
            ),
            false,
            Some("ledger_reader_lease_expired"),
        ),
        (
            (
                "Azami-Readiness-Reason: draining\r\n",
                "readiness_check_failed",
                4,
                starting.3,
            ),
            false,
            Some("draining"),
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
        command.args(["--json", "server", "show"]);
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
        .args(["server", "show"])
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
        "azami server show",
    );
}

#[test]
fn readiness_with_invalid_port_is_a_configuration_failure() {
    let output = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["server", "show"])
        .env("PORT", "0")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(78));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains(r#""code":"invalid_port""#), "{stdout}");
    assert_failure(
        &output.stderr,
        "invalid_port",
        false,
        "azami server show config",
    );
}

#[test]
fn reference_container_rejects_sqlite_on_startup() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let fixture = ServerConfigFixture::new("postgres-required");
    let output = fixture
        .azami()
        .args(["server", "start", "--bind-address", "127.0.0.1"])
        .env(
            "AZAMI_HEALTH_PORT",
            listener.local_addr().unwrap().port().to_string(),
        )
        .env("AZAMI_DATABASE_URL", "sqlite://:memory:")
        .env("AZAMI_REQUIRE_POSTGRES", "1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Configure a PostgreSQL database URL"),
        "{output:?}"
    );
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
        .args(["--lang", "ja", "--json", "server", "show", "config"])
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
fn retired_migration_rejects_before_reading_server_settings() {
    let fixture = ServerConfigFixture::new("retired-migration");
    for args in [&["migrate"][..], &["show", "migrate"][..]] {
        let output = fixture
            .azami()
            .args(["--json", "server", "--config", "missing.toml"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(failure["code"], "invalid_arguments");
    }
}

#[test]
fn server_rejects_retired_tls_ca_with_removal_guidance() {
    for (relative, source, config) in [
        (
            "deployment.toml",
            "tls_ca = 'private-value-ca.pem'\n",
            Some("deployment.toml"),
        ),
        (
            "xdg/azami/config.toml",
            "version = 1\n[server]\ntls_ca = 'private-value-ca.pem'\n",
            None,
        ),
    ] {
        let fixture = ServerConfigFixture::new(if config.is_some() {
            "retired-ca-deployment"
        } else {
            "retired-ca-shared"
        });
        fixture.write(relative, source);
        for action in [&["start"][..], &["show", "config"][..]] {
            let mut command = fixture.azami();
            command.args(["--json", "server"]).args(action);
            if let Some(config) = config {
                command.args(["--config", config]);
            }
            let output = command.output().unwrap();
            let stderr = String::from_utf8(output.stderr).unwrap();
            let diagnostic: serde_json::Value =
                serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
            assert_eq!(output.status.code(), Some(78), "{diagnostic}");
            assert_eq!(diagnostic["code"], "server_configuration_invalid");
            assert_eq!(diagnostic["retry_safe"], false);
            let message = diagnostic["message"].as_str().unwrap();
            assert!(
                message.contains("Remove the retired setting tls_ca"),
                "{message}"
            );
            assert!(!stderr.contains("private-value-ca.pem"), "{stderr}");
            assert!(!fixture.0.join("ledger.sqlite").exists());
        }
    }
}

#[test]
fn server_config_preflight_reports_all_remote_upgrade_requirements_on_startup() {
    let fixture = ServerConfigFixture::new("old-remote");
    fixture.write(
        "deployment.toml",
        "listen = '127.0.0.1:7420'\nclient_token_sha256 = 'private-value-file'\nworker_pairing_link_ttl_ms = 60000\n",
    );
    let output = fixture
        .azami()
        .args([
            "--json",
            "server",
            "start",
            "--bind-address",
            "0.0.0.0",
            "--config",
            "deployment.toml",
        ])
        .env("AZAMI_WORKER_TOKEN_SHA256", "private-value-env")
        .output()
        .unwrap();
    let stderr = std::str::from_utf8(&output.stderr).unwrap();
    let (identity, diagnostic) = stderr.split_once('\n').unwrap();
    let identity: serde_json::Value = serde_json::from_str(identity).unwrap();
    assert_eq!(identity["event"], "build_identity");
    let report: serde_json::Value = serde_json::from_str(diagnostic).unwrap();
    let message = report["message"].as_str().unwrap();
    for requirement in [
        "client_token_sha256",
        "worker_pairing_link_ttl_ms",
        "AZAMI_WORKER_TOKEN_SHA256",
        "tls_cert",
        "tls_key",
        "enrollment_admin.runtime_directory",
        "enrollment_admin.https_origin",
        "enrollment_admin.bootstrap_sha256",
        "tmpfs",
    ] {
        assert!(message.contains(requirement), "{requirement}: {message}");
    }
    assert_eq!(output.status.code(), Some(78), "{output:?}");
    assert_eq!(report["code"], "server_configuration_invalid");
    assert_eq!(report["retry_safe"], false);
    assert_eq!(
        report["next_commands"],
        serde_json::json!([
            "azami server show config --config 'deployment.toml' --bind-address 0.0.0.0"
        ])
    );
    for stream in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains("private-value"));
    }
    assert!(!fixture.0.join("ledger.sqlite").exists());
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn server_config_preflight_checks_staged_files_without_starting_the_server() {
    use std::os::unix::fs::DirBuilderExt;

    let fixture = ServerConfigFixture::new("staged");
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    fixture.write("cert.pem", &cert.cert.pem());
    fixture.write("key.pem", &cert.signing_key.serialize_pem());
    let runtime_base = tempfile::tempdir_in("/tmp").unwrap();
    let runtime = runtime_base.path().canonicalize().unwrap().join("admin");
    let api = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let health = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let local = format!(
        "listen = '{}'\nhealth_port = {}\n",
        api.local_addr().unwrap(),
        health.local_addr().unwrap().port()
    );
    let verify = |flags: &[&str]| {
        fixture
            .azami()
            .args([
                "--json",
                "server",
                "show",
                "config",
                "--config",
                "deployment.toml",
            ])
            .args(flags)
            .output()
            .unwrap()
    };
    fixture.write("deployment.toml", &local);
    let output = verify(&[]);
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["result"]["configuration"], "valid");
    let remote = ["--bind-address", "0.0.0.0"];
    let tls = format!("{local}tls_cert = 'cert.pem'\ntls_key = 'key.pem'\n");
    fixture.write(
        "deployment.toml",
        &format!("{tls}[enrollment_admin]\nbootstrap_sha256 = 'private-value'\n"),
    );
    let output = verify(&remote);
    let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    let message = report["message"].as_str().unwrap();
    for key in ["runtime_directory", "https_origin", "bootstrap_sha256"] {
        assert!(message.contains(key), "{message}");
    }
    assert!(!message.contains("private-value"));
    assert_eq!(output.status.code(), Some(78));

    let deployment = format!(
        "{tls}[enrollment_admin]\nruntime_directory = {:?}\nhttps_origin = 'https://example.test'\nbootstrap_sha256 = '{}'\n",
        runtime.to_str().unwrap(),
        "a".repeat(64),
    );
    fixture.write("deployment.toml", &deployment);
    let output = verify(&remote);
    let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    let message = report["message"].as_str().unwrap();
    assert!(message.contains("runtime_directory") && message.contains("tmpfs"));
    assert_eq!(output.status.code(), Some(78));
    assert!(!runtime.exists());

    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&runtime)
        .unwrap();
    let output = verify(&remote);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(std::fs::read_dir(&runtime).unwrap().count(), 0);
    assert_eq!(
        std::fs::read_to_string(fixture.0.join("deployment.toml")).unwrap(),
        deployment
    );

    let long_runtime = runtime.with_file_name("a".repeat(120));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&long_runtime)
        .unwrap();
    let long_deployment =
        deployment.replace(runtime.to_str().unwrap(), long_runtime.to_str().unwrap());
    fixture.write("deployment.toml", &long_deployment);
    let output = verify(&remote);
    assert_eq!(output.status.code(), Some(78), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(report["code"], "server_configuration_invalid");
    assert!(report["message"].as_str().unwrap().contains("socket path"));
    assert_eq!(std::fs::read_dir(long_runtime).unwrap().count(), 0);
    assert!(!fixture.0.join("ledger.sqlite").exists());
}

#[test]
fn server_config_preflight_rejects_invalid_database_url() {
    let fixture = ServerConfigFixture::new("check-invalid-database-url");
    for url in [
        "invalid://azami:private-value@127.0.0.1/ledger",
        "sqlite://ledger.sqlite?mode=private-value",
        "postgres://azami:private-value@127.0.0.1/ledger?port=invalid",
    ] {
        let output = fixture
            .azami()
            .args(["--json", "server", "show", "config"])
            .env("AZAMI_DATABASE_URL", url)
            .output()
            .unwrap();
        assert_ledger_diagnostic(
            &output,
            url,
            "invalid_configuration",
            false,
            "azami server --help",
        );
    }
    assert!(!fixture.0.join("ledger.sqlite").exists());
}

#[test]
fn server_config_preflight_rejects_missing_postgres_ca() {
    let fixture = ServerConfigFixture::new("check-missing-postgres-ca");
    for url in [
        "postgres://azami:private-value@127.0.0.1:1/ledger?sslmode=verify-full&sslrootcert=private-value.pem",
        "postgres://azami:private-value@127.0.0.1:1/ledger?sslmode=verify-full&ssl-ca=private-value.pem",
        "postgres://azami:private-value@127.0.0.1:1/ledger?sslmode=verify-ca",
    ] {
        let output = fixture
            .azami()
            .args(["--json", "server", "show", "config"])
            .env("AZAMI_DATABASE_URL", url)
            .env("AZAMI_REQUIRE_POSTGRES", "1")
            .env("PGSSLROOTCERT", "missing-default-ca.pem")
            .output()
            .unwrap();
        assert_ledger_diagnostic(&output, url, "tls_failed", false, "azami server --help");
    }
}

#[test]
fn server_config_preflight_accepts_database_settings_without_opening_the_ledger() {
    let fixture = ServerConfigFixture::new("check-valid-database-settings");
    let listen = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listen.set_nonblocking(true).unwrap();
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    fixture.write("ca.pem", &cert.cert.pem());
    let postgres = format!(
        "postgres://azami:private-value@{}/ledger?sslmode=verify-full&sslrootcert=unused-ca.pem&ssl-ca=ca.pem&unknown=private-value",
        listen.local_addr().unwrap()
    );
    let postgres_without_verification = format!(
        "postgres://azami@{}/ledger?sslmode=disable&sslrootcert=unused-ca.pem",
        listen.local_addr().unwrap()
    );
    for url in [
        "sqlite://ledger.sqlite?mode=rwc",
        postgres.as_str(),
        postgres_without_verification.as_str(),
    ] {
        let output = fixture
            .azami()
            .args(["--json", "server", "show", "config"])
            .env("AZAMI_DATABASE_URL", url)
            .env("PGSSLROOTCERT", "unused-default-ca.pem")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["result"]["configuration"], "valid");
    }
    assert!(!fixture.0.join("ledger.sqlite").exists());
    assert_eq!(
        listen.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn server_config_check_loads_only_explicit_deployment_files() {
    let fixture = ServerConfigFixture::new("explicit");
    for relative in [".azami/config.toml", ".azami.toml"] {
        fixture.write(relative, "private-value = [");
    }
    fixture.write("deployment.toml", "listen = '127.0.0.1:8120'\n");

    let output = fixture
        .azami()
        .args(["server", "show", "config"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let output = fixture
        .azami()
        .args(["server", "show", "config"])
        .env("AZAMI_CONFIG", ".azami/config.toml")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(78));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private-value"));
    assert_failure(
        &output.stderr,
        "server_configuration_invalid",
        false,
        "azami server show config --config '.azami/config.toml'",
    );

    let output = fixture
        .azami()
        .args(["server", "show", "config", "--config", "deployment.toml"])
        .env("AZAMI_CONFIG", ".azami/config.toml")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let output = fixture
        .azami()
        .args(["server", "show", "config", "--config", "missing.toml"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(78));
    assert_failure(
        &output.stderr,
        "server_configuration_invalid",
        false,
        "azami server show config --config 'missing.toml'",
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
        assert_eq!(output.status.code(), Some(78));
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains(r#""code":"port_conflict""#), "{stdout}");
        assert_failure(
            &output.stderr,
            "port_conflict",
            false,
            "azami server show config --listen '127.0.0.1:7420'",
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
            .args(["config", "show"])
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
        .args(["--lang", "ja", "config", "show", "--json"])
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
            .args(["config", "show", "--json"])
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
            .env("USERPROFILE", &fixture.0)
            .args(["config", "show"])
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
        "azami config show",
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
        r#""next_commands":["azami config show"]"#,
        r#""exit_code":78"#,
    ] {
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }

    let outside_home = fixture
        .azami()
        .env("HOME", fixture.0.join("xd"))
        .env("USERPROFILE", fixture.0.join("xd"))
        .args(["config", "show", "--json"])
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
            .args(["config", "show"]);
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
                r#""next_commands":["azami config show"]"#,
                r#""exit_code":78"#,
            ] {
                assert!(diagnostic.contains(expected), "{diagnostic}");
            }
        } else {
            assert_failure(
                &output.stderr,
                "invalid_configuration",
                false,
                "azami config show",
            );
        }
    }
}

#[test]
#[cfg(unix)]
fn unseated_reads_explain_the_verified_window_requirement() {
    let fixture = ServerConfigFixture::new("unseated-reads");
    for (args, next) in [
        (&["team", "list"][..], "azami team list --help"),
        (&["pane", "list"][..], "azami pane list --help"),
        (&["team", "show"][..], "azami team show --help"),
        (&["member", "show"][..], "azami member show --help"),
        (&["member", "show", "self"][..], "azami member show --help"),
        (
            &["member", "show", "coordinator"][..],
            "azami member show --help",
        ),
        (&["member", "list"][..], "azami member list --help"),
        (&["task", "list"][..], "azami member show --help"),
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
        assert!(
            message.contains("seated agent pane") || message.contains("seated conversation"),
            "{args:?}: {message}"
        );
        assert!(!message.contains("--operator"), "{args:?}: {message}");
    }
    let output = fixture
        .azami()
        .args(["--lang", "ja", "team", "list"])
        .output()
        .unwrap();
    let guidance = String::from_utf8(output.stderr).unwrap();
    assert!(guidance.contains("Member の席がありません"), "{guidance}");
    assert!(guidance.contains("azami team list --help"), "{guidance}");
    for args in [
        &["team", "list"][..],
        &["pane", "list"][..],
        &["team", "show", "run:fixture"][..],
        &["member", "list", "run:fixture"][..],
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
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(failure["diagnostic"]["reason"], "unknown_argument");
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

    let (status, config) = run(&["config", "show"], &[]);
    assert_eq!(status, Some(78), "{config}");
    assert!(config.contains("invalid_configuration"), "{config}");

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
            &[("XDG_CONFIG_HOME", "relative"), ("HOME", "relative")],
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
        assert_eq!(diagnostic["next_commands"][0], "azami member show --help");
        assert!(
            diagnostic.get("actor").is_none(),
            "no seat has been selected yet"
        );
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
    let restart = "azami task read 'task:fixture' --team='run:fixture' --history";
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

struct ServerConfigFixture(std::path::PathBuf, #[cfg(windows)] tempfile::TempDir);

impl ServerConfigFixture {
    fn new(name: &str) -> Self {
        let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("server-config-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Self(
            root,
            #[cfg(windows)]
            azami_config::test_fixtures::windows_profile().unwrap(),
        )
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
            .env("USERPROFILE", self.0.join("home"))
            .env("XDG_CONFIG_HOME", self.0.join("xdg"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env(
                "AZAMI_DATABASE_URL",
                format!(
                    "sqlite://{}?mode=rwc",
                    self.0.join("ledger.sqlite").display()
                ),
            );
        #[cfg(windows)]
        if let Some(system_root) = std::env::var_os("SystemRoot") {
            // Winsock loads its providers relative to this system directory.
            command.env("SystemRoot", system_root);
        }
        #[cfg(windows)]
        let service_root = self.1.path().to_owned();
        #[cfg(not(windows))]
        let service_root = self.0.join("home");
        isolated_service::isolate_service(&mut command, &service_root);
        #[cfg(windows)]
        command.env("LOCALAPPDATA", &service_root);
        #[cfg(unix)]
        command.env("PATH", "/usr/bin:/bin");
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
        let assert_rejected = |args: &[&str]| {
            let output = fixture.azami().arg("--json").args(args).output().unwrap();
            assert_eq!(output.status.code(), Some(10), "{args:?}: {output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            let diagnostic = std::str::from_utf8(&output.stderr).unwrap();
            assert!(
                diagnostic.contains(r#""code":"client_endpoint_rejected""#),
                "{diagnostic}"
            );
            assert!(!diagnostic.contains("private-value"), "{diagnostic}");
        };
        assert_rejected(&["node", "add", origin]);
    }
    #[cfg(unix)]
    for origin in [
        "https://example.com",
        "http://127.0.0.1:1",
        "http://[::1]:1",
    ] {
        let output = fixture
            .azami()
            .args(["--json", "node", "add", origin])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
    }
}

#[test]
fn noninteractive_setup_registration_requires_a_terminal() {
    let fixture = ServerConfigFixture::new("noninteractive-worker-join");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let output = fixture
        .azami()
        .args(["--json", "node", "add", &origin])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "enrollment_terminal_required");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[cfg(unix)]
#[test]
fn noninteractive_node_commands_report_an_unsafe_saved_store() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = ServerConfigFixture::new("operator-no-tty");
    let store = fixture.0.join("data/azami/credentials");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o755)).unwrap();
    let result = fixture
        .azami()
        .args(["--json", "worker", "start"])
        .env(
            "AZAMI_SERVER_URL",
            "https://noninteractive-node-fixture.example.test",
        )
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(78), "{result:?}");
    let error: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(error["code"], "invalid_configuration");
    assert!(result.stdout.is_empty(), "{result:?}");
    let explain = || {
        let mut command = fixture.azami();
        command
            .args(["--json", "config", "show"])
            .env(
                "AZAMI_SERVER_URL",
                "https://noninteractive-node-fixture.example.test",
            )
            .stdin(std::process::Stdio::null());
        command
    };
    let output = explain().output().unwrap();
    assert_eq!(output.status.code(), Some(78), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("credential store is unsafe"));
}

#[cfg(unix)]
#[test]
fn worker_start_rejects_invalid_timing_before_using_credentials() {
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
    {
        let action = ["worker", "start", "--config", "worker.toml"];
        let output = fixture
            .azami()
            .env("XDG_RUNTIME_DIR", runtime.path())
            .arg("--json")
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

/// Start a command that may reconnect forever, and stop it with its caller.
/// A blocking wait would keep a failed test from ending.
#[cfg(unix)]
fn output_until_dropped(
    command: Command,
) -> std::pin::Pin<Box<impl Future<Output = std::process::Output>>> {
    use std::process::Stdio;

    let child = tokio::process::Command::from(command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    Box::pin(async { child.wait_with_output().await.unwrap() })
}

#[cfg(unix)]
#[tokio::test]
async fn client_entries_send_the_resolved_origin_and_unary_budget() {
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
        net::TcpListener,
        time::timeout,
    };

    for (explicit_origin, budget_ms) in [(false, 4_000), (true, 7_000)] {
        let fixture = ServerConfigFixture::new("worker-client-settings");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let origin = format!("http://{address}");
        fixture.write(
            "xdg/azami/config.toml",
            &format!(
                "version = 1\nserver_url = '{origin}'\n[client]\nunary_deadline_ms = {budget_ms}\n"
            ),
        );
        fixture.write("worker.toml", "[worker]\n");
        let target =
            azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
                .unwrap();
        azami_config::CredentialStore::new(
            Some(fixture.0.join("data/azami/credentials")),
            azami_config::OsKeyring,
        )
        .save_enrollment(&target, Ok("fixture-worker".into()))
        .unwrap();
        let runtime = tempfile::tempdir_in("/tmp").unwrap();
        let mut command = fixture.azami();
        command.env("XDG_RUNTIME_DIR", runtime.path());
        if explicit_origin {
            command.args(["node", "add", &origin, "--config", "worker.toml"]);
        } else {
            command.args(["worker", "start"]);
        }
        let mut child = output_until_dropped(command);

        let exchange = timeout(HANG_GUARD, async {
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
            output = &mut child => panic!("the client exited before the fixture reply: {output:?}"),
        }

        drop(listener);
        let output = timeout(HANG_GUARD, child)
            .await
            .expect("the client should stop after the rejection");
        assert!(
            !output.status.success(),
            "expected the fixture's authentication rejection"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn handshake_diagnostics_name_the_proven_side_in_both_languages() {
    use azami_protocol::azami::v1::{
        HandshakeRejection, HandshakeResponse, PeerCompatibility, handshake_rejection,
        handshake_response::Outcome,
    };
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
        net::TcpListener,
        time::timeout,
    };

    for (case, worker, range, accepted, en, ja) in [
        (
            "cli",
            false,
            (2, 2),
            false,
            "Replace it with a newer version",
            "CLI を新しい版に入れ替えてください",
        ),
        (
            "worker",
            true,
            (2, 2),
            false,
            "Worker is older",
            "Worker を新しい版に入れ替えてください",
        ),
        (
            "missing",
            false,
            (1, 1),
            true,
            azami_protocol::MEMBER_CREDENTIAL_CAPABILITY,
            azami_protocol::MEMBER_CREDENTIAL_CAPABILITY,
        ),
        (
            "unknown",
            false,
            (0, 1),
            false,
            "Cannot tell",
            "特定できません",
        ),
    ] {
        for (language, expected) in [("en", en), ("ja", ja)] {
            let fixture = ServerConfigFixture::new(&format!("handshake-{case}-{language}"));
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            fixture.write(
                "xdg/azami/config.toml",
                &format!("version = 1\nserver_url = '{origin}'\n"),
            );
            fixture.write("xdg/azami/worker-origin", &format!("{origin}\n"));
            let target =
                azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
                    .unwrap();
            azami_config::CredentialStore::new(
                Some(fixture.0.join("data/azami/credentials")),
                azami_config::OsKeyring,
            )
            .save_enrollment(&target, Ok("fixture-worker".into()))
            .unwrap();
            let runtime = tempfile::tempdir_in("/tmp").unwrap();
            let mut command = fixture.azami();
            command
                .env("XDG_RUNTIME_DIR", runtime.path())
                .args(["--lang", language]);
            if worker {
                command.args(["worker", "start"]);
            } else {
                command.args(["node", "add", &origin]);
            }
            let mut child = output_until_dropped(command);
            let reply = connectrpc::codec::encode_proto(&HandshakeResponse {
                peer: PeerCompatibility {
                    minimum_supported_version: range.0,
                    version: range.1,
                    ..Default::default()
                }
                .into(),
                outcome: Some(if accepted {
                    Outcome::NegotiatedVersion(1)
                } else {
                    Outcome::Rejection(Box::new(HandshakeRejection {
                        code: handshake_rejection::Code::IncompatibleVersion.into(),
                        ..Default::default()
                    }))
                }),
                ..Default::default()
            })
            .unwrap();

            let exchange = timeout(HANG_GUARD, async {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = BufReader::new(&mut socket).lines();
                assert_eq!(
                    request.next_line().await.unwrap().unwrap(),
                    "POST /azami.v1.HandshakeService/Handshake HTTP/1.1"
                );
                while !request.next_line().await.unwrap().unwrap().is_empty() {}
                let headers = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/proto\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    reply.len()
                );
                socket.write_all(headers.as_bytes()).await.unwrap();
                socket.write_all(&reply).await.unwrap();
            });
            tokio::select! {
                biased;
                result = exchange => result.expect("the process should reach the handshake"),
                output = &mut child => panic!("process exited before the handshake: {output:?}"),
            }
            let output = timeout(HANG_GUARD, child)
                .await
                .expect("the process should stop after the rejection");
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert_eq!(output.status.code(), Some(13), "{case}: {stderr}");
            assert!(
                stderr.contains("client_protocol_incompatible"),
                "{case}: {stderr}"
            );
            assert!(stderr.contains("retry_safe: false"), "{case}: {stderr}");
            assert!(stderr.contains(expected), "{case} {language}: {stderr}");
            assert!(stderr.contains("next: azami --version"), "{case}: {stderr}");
        }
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

#[cfg(unix)]
#[tokio::test]
async fn node_enrollment_obeys_its_unary_deadline() {
    use std::time::Duration;

    use tokio::{net::TcpListener, time::timeout};

    let fixture = ServerConfigFixture::new("node-enrollment-deadline");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    fixture.write(
        "xdg/azami/config.toml",
        &format!("version = 1\nserver_url = '{origin}'\n[client]\nunary_deadline_ms = 500\n"),
    );
    let target =
        azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
            .unwrap();
    azami_config::CredentialStore::new(
        Some(fixture.0.join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .save_enrollment(&target, Ok("fixture-worker".into()))
    .unwrap();
    let mut command = fixture.azami();
    command.args(["--json", "node", "add", &origin]);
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

#[cfg(all(unix, feature = "bundled-herdr"))]
#[tokio::test]
async fn member_status_does_not_contact_an_unapproved_terminal() {
    use std::os::unix::net::UnixListener;

    let fixture = ServerConfigFixture::new("member-status-unapproved-terminal");
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let socket = runtime.path().join("herdr.sock");
    let terminal = UnixListener::bind(&socket).unwrap();
    terminal.set_nonblocking(true).unwrap();
    let receipt =
        azami_worker::hook_receipts::socket_path_for_runtime(Some(runtime.path())).unwrap();
    let worker = azami_worker::hook_receipts::Listener::bind(&receipt).unwrap();
    let config = fixture.0.join("xdg");
    let config_file = config.join("azami/config.toml");

    for (registered, enabled, published) in [
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        if registered {
            herdr_registration::register(&config);
        }
        azami_config::prepare_worker_adapter(&config_file, "herdr", enabled, Some(&socket))
            .unwrap()()
        .unwrap();
        if published {
            worker.publish_provider_socket(&socket).unwrap();
        } else {
            std::fs::remove_file(receipt.with_file_name("provider-socket")).unwrap();
        }
        let output = fixture
            .azami()
            .args(["--json", "team", "show", "fixture-run"])
            .env("HERDR_PANE_ID", "fixture-pane")
            .env("HERDR_SESSION", "../main")
            .env("HERDR_SOCKET_PATH", &socket)
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .env("XDG_RUNTIME_DIR", runtime.path())
            .output()
            .unwrap();
        assert!(output.stdout.is_empty(), "{output:?}");
        let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(
            diagnostic["diagnostic"]["reason"], "member_pane_context_missing",
            "{diagnostic}"
        );
        assert_eq!(
            terminal.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[cfg(all(unix, feature = "bundled-herdr"))]
fn publish_fixture_terminal(
    config: &std::path::Path,
    socket: &std::path::Path,
) -> receipt_socket::FixtureTargets {
    publish_adopted_fixture_terminal(config, socket, &[])
}

#[cfg(unix)]
#[cfg(feature = "bundled-herdr")]
fn publish_adopted_fixture_terminal(
    config: &std::path::Path,
    socket: &std::path::Path,
    adopted: &'static [(&'static str, &'static str)],
) -> receipt_socket::FixtureTargets {
    azami_config::prepare_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
        .unwrap()()
    .unwrap();
    herdr_registration::register(config);
    let receipt = azami_worker::hook_receipts::socket_path_for_runtime(socket.parent()).unwrap();
    let worker = azami_worker::hook_receipts::Listener::bind(&receipt).unwrap();
    worker.publish_provider_socket(socket).unwrap();
    receipt_socket::serve_adopted_fixture_targets(worker, socket, adopted)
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
    let _worker = publish_fixture_terminal(&fixture.0.join("xdg"), &socket);
    let mut command = fixture.azami();
    command
        .args(["--json", "team", "show", "fixture-run"])
        .env("HERDR_PANE_ID", "fixture-pane")
        .env("XDG_RUNTIME_DIR", socket_directory.path());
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
    let _worker = publish_fixture_terminal(&fixture.0.join("xdg"), &socket);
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
        .env("XDG_RUNTIME_DIR", socket_directory.path());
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
    let _worker = publish_fixture_terminal(&fixture.0.join("xdg"), &socket);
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
            "assignment:fixture",
            "--kind",
            "result",
            "--command-id",
            "fixture-report",
        ])
        .env("HERDR_PANE_ID", "fixture-pane")
        .env("XDG_RUNTIME_DIR", socket_directory.path())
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

#[cfg(all(unix, feature = "bundled-herdr"))]
#[tokio::test]
async fn formation_reader_gate_notice_respects_the_terminal_and_json() {
    use pairing_terminal::Terminal;
    use std::{process::Stdio, time::Duration};
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
        sync::oneshot,
        time::{Instant, timeout_at},
    };

    let notice = "Waiting for the Azami server to respond.";
    for (json, budget, expected_notices) in [(false, 250, 0), (false, 1_600, 1), (true, 1_600, 0)] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (started, serving) = oneshot::channel();
        let (first_response, response_written) = oneshot::channel();
        let server = async move {
            let mut first_response = Some(first_response);
            started.send(()).unwrap();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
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
                if let Some(first_response) = first_response.take() {
                    first_response.send(()).unwrap();
                }
            }
        };

        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config/azami");
        std::fs::create_dir_all(&config).unwrap();
        let origin = format!("http://{address}");
        let target =
            azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
                .unwrap();
        azami_config::CredentialStore::new(
            Some(root.path().join("data/azami/credentials")),
            azami_config::OsKeyring,
        )
        .save_enrollment(&target, Ok("formation-notice-fixture".into()))
        .unwrap();
        let runtime = tempfile::tempdir_in("/tmp").unwrap();
        let socket = runtime.path().join("herdr.sock");
        let terminal = tokio::net::UnixListener::bind(&socket).unwrap();
        let shell = start_local_snapshot(terminal);
        std::fs::write(
            config.join("config.toml"),
            format!("version = 1\nserver_url = 'http://{address}'\n[client]\nunary_deadline_ms = {budget}\n"),
        )
        .unwrap();
        let _local_worker = publish_fixture_terminal(&root.path().join("config"), &socket);
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_azami"));
        command
            .current_dir(root.path())
            .env_clear()
            .env("HOME", root.path())
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .env("XDG_DATA_HOME", root.path().join("data"))
            .env("HERDR_PANE_ID", "fixture-pane")
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .args(["--lang", "en", "team", "show", "run:fixture"])
            .kill_on_drop(true);

        // The fixture watchdog is independent of the CLI budget under test.
        let deadline = Instant::now() + Duration::from_secs(10);
        let check = async {
            timeout_at(deadline, serving)
                .await
                .expect("the reader-gate fixture did not start")
                .unwrap();
            let mut terminal = if json {
                command
                    .arg("--json")
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                None
            } else {
                let terminal = Terminal::new();
                command
                    .stdin(terminal.slave.try_clone().unwrap())
                    .stdout(terminal.slave.try_clone().unwrap())
                    .stderr(terminal.slave.try_clone().unwrap());
                Some(terminal)
            };
            let child = command.spawn().unwrap();
            timeout_at(deadline, response_written)
                .await
                .expect("the reader-gate fixture did not write its first 503")
                .unwrap();
            let mut screen = Vec::new();
            let output = timeout_at(deadline, async {
                let Some(terminal) = &mut terminal else {
                    return child.wait_with_output().await;
                };
                let mut wait = std::pin::pin!(child.wait_with_output());
                loop {
                    terminal.read_output(&mut screen, deadline.into_std());
                    tokio::select! {
                        result = &mut wait => return result,
                        () = tokio::time::sleep(Duration::from_millis(10)) => {}
                    }
                }
            })
            .await
            .expect("the CLI did not finish after the first reader-gate 503")
            .unwrap();
            if let Some(mut terminal) = terminal {
                terminal.read_output(&mut screen, deadline.into_std());
                let text = String::from_utf8_lossy(&screen);
                assert_eq!(output.status.code(), Some(7), "{text}");
                assert_eq!(text.matches(notice).count(), expected_notices, "{text}");
                assert!(
                    text.contains("could not confirm Ledger read access"),
                    "{text}"
                );
            } else {
                assert_eq!(output.status.code(), Some(7), "{output:?}");
                assert!(output.stdout.is_empty(), "{output:?}");
                let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
                assert_eq!(diagnostic["code"], "client_ledger_reader_deadline_exceeded");
                assert!(!String::from_utf8_lossy(&output.stderr).contains(notice));
            }
        };
        tokio::select! {
            () = check => {}
            () = server => unreachable!("the reader-gate fixture serves until the CLI exits"),
        }
        shell.abort();
    }
}

mod worker_connection {
    // Status is still read-only, but elapsed observation age advances between reads.
    // Compare every ledger field and all other overview evidence unchanged.
    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "linux", target_os = "macos")
    ))]
    fn status_without_receipt_age(bytes: impl AsRef<[u8]>) -> serde_json::Value {
        let mut status: serde_json::Value = serde_json::from_slice(bytes.as_ref()).unwrap();
        let status_context = &mut status["result"];
        let overview = if status_context.get("contexts").is_some() {
            &mut status_context["contexts"][0]["result"]
        } else {
            status_context
        };
        for member in overview["member_overview"]["members"]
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
    use tokio::{task::JoinHandle, time::timeout};

    use super::support::ServerListeners;

    // Synthetic credentials and their SHA-256 digests for this server fixture.
    const OPERATOR: &str = "local-operator";

    struct ServerFixture {
        saved_operator: std::sync::OnceLock<super::fixture_operator::FixtureOperator>,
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
                "listen = '{listen}'\nhealth_port = {health_port}\ndatabase_url = {database_url:?}\nworker_lease_timeout_ms = 20000\n",
            )
            .unwrap();
            Self {
                saved_operator: std::sync::OnceLock::new(),
                directory: root,
                config,
                database_url,
                origin: format!("http://{listen}"),
                listeners,
                database_directory,
                sqlite_fixture,
            }
        }

        #[cfg(unix)]
        async fn enroll_worker(&self) -> super::enrolled_worker::EnrolledWorker {
            super::enrolled_worker::register(&self.database_url, &self.origin, "fixture-bootstrap")
                .await
        }

        #[cfg(unix)]
        fn worker_client(&self, origin_path: &std::path::Path) -> Client {
            let origin = azami_config::load_worker_origin(origin_path).unwrap();
            assert_eq!(origin, self.origin);
            self.worker_client_for_origin(&origin)
        }

        #[cfg(unix)]
        fn worker_client_for_origin(&self, origin: &str) -> Client {
            let store = azami_config::CredentialStore::new(
                Some(self.directory.0.join("data/azami/credentials")),
                azami_config::OsKeyring,
            );
            let target =
                azami_config::CredentialTarget::new(origin, azami_config::CredentialScope::Worker)
                    .unwrap();
            let credential = store.resolve(&target).unwrap().unwrap();
            Client::new(origin, 1_000, Credential::Worker(credential.secret)).unwrap()
        }

        async fn start(&self) -> JoinHandle<std::io::Result<()>> {
            self.saved_operator.get_or_init(|| {
                super::fixture_operator::FixtureOperator::save(
                    &self.directory.0,
                    &self.origin,
                    OPERATOR,
                )
            });
            self.start_without_saved_operator().await
        }

        async fn start_without_saved_operator(&self) -> JoinHandle<std::io::Result<()>> {
            if let Some(path) = self.sqlite_fixture.as_deref()
                && !path.try_exists().unwrap()
            {
                azami_storage::test_fixtures::create_concurrent_sqlite_fixture(path)
                    .await
                    .unwrap();
                super::support::migrate_fixture_ledger(&self.database_url).await;
            }
            super::fixture_operator::FixtureOperator::register(
                &self.database_url,
                &self.origin,
                OPERATOR,
            )
            .await;
            self.listeners.start(&self.config).await
        }
    }

    #[tokio::test]
    async fn enrolled_cli_and_worker_rpc_reopen_a_ledger_at_a_native_path() {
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

        std::fs::write(&config, format!("database_url = {database_url:?}\n")).unwrap();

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

        // A registered Worker is bound to its origin. A port collision on
        // either start gets a fresh address and registration.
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
            let enrolled =
                super::enrolled_worker::register(&database_url, &origin, "fixture-bootstrap").await;
            server.kill().await.unwrap();
            if let Some((server, stdout)) = start(listen, health_port).await {
                restarted = Some((server, stdout, origin, enrolled));
                break;
            }
        }
        let (mut server, _stdout, origin, enrolled) =
            restarted.expect("Server ports were taken in all three startup attempts");

        let target =
            azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
                .unwrap();
        #[cfg(windows)]
        let _credential_cleanup = core::mem::DropGuard::new(&target, |target| {
            use azami_config::CredentialKeyring as _;
            azami_config::OsKeyring.forget(target).unwrap();
        });
        let store = azami_config::CredentialStore::new(
            Some(cli.0.join("data/azami/credentials")),
            azami_config::OsKeyring,
        );
        #[cfg(unix)]
        let runtime = tempfile::tempdir_in("/tmp").unwrap();
        let register = || {
            let mut process = tokio::process::Command::from(cli.azami());
            process.args(["--json", "node", "add", &origin]);
            #[cfg(unix)]
            process.env("XDG_RUNTIME_DIR", runtime.path());
            #[cfg(windows)]
            process.arg("--working-directory").arg(&cli.0);
            process.kill_on_drop(true);
            process
        };
        store
            .save_enrollment(&target, Ok(enrolled.credential.clone()))
            .unwrap();
        let allowed = register().output().await.unwrap();
        assert!(allowed.status.success(), "{allowed:?}");
        assert!(
            serde_json::from_slice::<serde_json::Value>(&allowed.stdout).unwrap()["result"]
                .is_object()
        );
        store
            .save_enrollment(&target, Ok("unknown-fixture-token".into()))
            .unwrap();
        let refused = register().output().await.unwrap();
        assert!(!refused.status.success(), "{refused:?}");
        assert!(refused.stdout.is_empty());
        let diagnostic: serde_json::Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(diagnostic["code"], "client_protocol_incompatible");
        let worker = Client::new(
            &origin,
            4_000,
            Credential::Worker(enrolled.credential.clone()),
        )
        .unwrap()
        .connect_worker(report())
        .await
        .unwrap();
        assert_eq!(worker.node_id(), enrolled.node_id);
        server.kill().await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn former_operator_credential_cannot_authorize_formation() {
        let fixture = ServerFixture::new("retired-operator-credential");
        let server = fixture.start().await;
        let invoke = async |args: &[&str], token: Option<&str>| {
            let mut command = tokio::process::Command::from(fixture.directory.azami());
            command
                .args(["--lang", "en", "--json"])
                .args(args)
                .env("AZAMI_SERVER_URL", &fixture.origin)
                .kill_on_drop(true);
            if let Some(token) = token {
                command.env("AZAMI_TOKEN", token);
            }
            command.output().await.unwrap()
        };
        for verb in ["save", "forget"] {
            let retired = invoke(&["operator", verb], None).await;
            assert_eq!(retired.status.code(), Some(2), "{verb}: {retired:?}");
            assert!(retired.stdout.is_empty());
        }

        for token in [None, Some(OPERATOR)] {
            let retired = invoke(&["team", "list", "--operator"], token).await;
            assert_eq!(retired.status.code(), Some(2), "{retired:?}");
            assert!(retired.stdout.is_empty());
            assert!(!String::from_utf8_lossy(&retired.stderr).contains(OPERATOR));
        }

        let former =
            Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
        let result = former
            .read_picker_view(Default::default())
            .await
            .unwrap_err();
        assert_eq!(
            result,
            azami_client::ClientError::RemoteAuthenticationRejected
        );
        let result = former
            .start_run(azami_client::StartRunRequest {
                team_name: "retired-authority".into(),
                command_id: "retired-authority".into(),
                formation_toml:
                    "version = 1\nid = 'example'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                        .into(),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(
            result,
            azami_client::ClientError::RemoteAuthenticationRejected
        );
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        assert!(
            storage
                .read_run_events(&azami_formation::RunId("run:retired-authority".into()))
                .await
                .unwrap()
                .is_empty()
        );
        server.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fresh_origin_ignores_retired_tokens_and_distinguishes_worker_rejection() {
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
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains(old_token));
        let output = invoke(&["config", "show"], Some(old_token)).await;
        assert!(output.status.success(), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stdout).contains(old_token));
        let explanation: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            explanation["result"]["settings"]["server_url"]["value"],
            format!("{}/", fixture.origin)
        );
        assert!(explanation["result"].get("credential_source").is_none());
        assert!(!String::from_utf8_lossy(&output.stdout).contains(OPERATOR));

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
        assert_eq!(report["next_commands"][0], "azami node add --help");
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
                .contains("using its enrollment origin")
        );
        assert_eq!(report["next_commands"][0], "azami node add --help");
        for target in [old, selected] {
            assert!(
                store
                    .resolve(&target)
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
    // Wait for the real server's status line before releasing the response.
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

    #[tokio::test]
    async fn worker_observations_are_accepted_and_resynchronized_over_the_connection() {
        use azami_client::{
            ObservationContinuityLost, ObservationContinuityReason, ObservationSnapshot,
            ObservedPane, WorkerObservationOutcome, WorkerObservationReport,
        };

        let fixture = ServerFixture::new("worker-observations");
        let server = fixture.start().await;
        let enrollment = super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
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
        tokio::task::spawn_blocking(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    for language in ["ja", "fr-CA"] {
                        let database = azami_storage::PostgresDatabase::create().await.unwrap();
                        enrolled_team_create_fixture(
                            ServerFixture::with_database_url(
                                "postgres-picker-language",
                                Some(database.url()),
                            ),
                            Some(picker::Scenario::LegacyLanguage(Some(language))),
                        )
                        .await;
                    }
                });
        })
        .await
        .unwrap();
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    async fn enrolled_team_create_fixture(fixture: ServerFixture, popup: Option<picker::Scenario>) {
        enrolled_seating_fixture(fixture, popup, None, false).await;
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    #[tokio::test]
    async fn enrolled_team_create_resolves_local_window_aliases() {
        enrolled_seating_fixture(
            ServerFixture::new("create-window-alias"),
            None,
            Some(true),
            false,
        )
        .await;
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    #[tokio::test]
    async fn enrolled_member_add_resolves_local_window_aliases() {
        enrolled_seating_fixture(
            ServerFixture::new("add-window-alias"),
            None,
            Some(false),
            false,
        )
        .await;
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    #[tokio::test]
    async fn enrolled_seating_restricts_explicit_ids_to_the_caller_node() {
        enrolled_seating_fixture(ServerFixture::new("local-seat-id"), None, None, true).await;
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    async fn enrolled_seating_fixture(
        fixture: ServerFixture,
        popup: Option<picker::Scenario>,
        test_create_aliases: Option<bool>,
        test_node_scope: bool,
    ) {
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
        let aliases = test_create_aliases.map(|_| {
            [
                (
                    "w1:p2",
                    "tty:verify",
                    "verify-window",
                    Some(r#"["fixture","codex","verify-session"]"#),
                    false,
                ),
                ("w1:p3", "tty:first-turn", "first-turn-window", None, true),
                ("w1:p4", "w1:p4", "shell-window", None, false),
                (
                    "tty:public",
                    "tty:public",
                    "public-window",
                    Some(r#"["fixture","codex","public-session"]"#),
                    false,
                ),
                (
                    "tty:named",
                    "tty:named",
                    "named-window",
                    Some(r#"["fixture","codex","named-session"]"#),
                    false,
                ),
            ]
        });
        if aliases.is_some() {
            formation.push_str(
                "[[roles]]\nid = 'shell'\n[[roles]]\nid = 'public'\n[[roles]]\nid = 'named'\n",
            );
        }
        let opened_window = matches!(popup, Some(picker::Scenario::OpenedWindow));
        let localized_pending =
            opened_window || matches!(popup, Some(picker::Scenario::PendingConversation));
        let disband = matches!(popup, Some(picker::Scenario::Disband(_)));
        if test_pending_seats
            || matches!(
                popup,
                Some(picker::Scenario::CustomRole | picker::Scenario::MixedExchangeLost)
            )
        {
            formation.push_str("[[roles]]\nid = 'observe'\n");
        }
        if localized_pending || disband || matches!(popup, Some(picker::Scenario::Create("en"))) {
            fixture.directory.write(
                ".azami.toml",
                "version = 1\n[language]\ncommunication = 'ja'\n",
            );
        }
        if !matches!(popup, Some(picker::Scenario::NameOnly(_))) {
            fixture.directory.write("formation.toml", &formation);
        }
        let server = fixture.start_without_saved_operator().await;
        let ledger = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let history = async |command| {
            let id = azami_formation::RunId(azami_client::start_run_id(command));
            ledger.read_run_events(&id).await.unwrap()
        };
        let enrolled = super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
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
        let origin_path = fixture.directory.0.join("xdg/azami/worker-origin");
        azami_config::save_worker_origin(&origin_path, &fixture.origin).unwrap();
        if popup.is_none() {
            let mut explain = fixture.directory.azami();
            let output = explain
                .env_remove("AZAMI_SERVER_URL")
                .args(["--json", "config", "show"])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let explanation: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                explanation["result"]["settings"]["server_url"]["value"],
                format!("{}/", fixture.origin)
            );
            assert_eq!(explanation["result"]["credential_source"], "protected_file");
        }
        let worker_client = fixture.worker_client(&origin_path);
        let worker = if popup.is_some() {
            let client = worker_client.clone().with_delivery_offers();
            let client = if localized_pending || disband {
                client.with_direct_delivery()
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
        let report_panes =
            |sequence, verification_session: Option<&'static str>, duplicate, test_session| {
                let worker = &worker;
                async move {
                    let panes = [
                        ("lead-pane", "lead desk", Some("lead-session")),
                        (
                            "verify-pane",
                            "verify desk",
                            verification_session.filter(|_| aliases.is_none()),
                        ),
                    ]
                    .into_iter()
                    .chain(test_pending_seats.then_some(("observe-pane", "observer desk", None)))
                    .chain(picker_case.then_some(("docs-pane", "docs desk", Some("docs-session"))))
                    .chain(picker_case.then_some(("test-pane", "test desk", Some(test_session))))
                    .chain([("operator-pane", "operator desk", Some("operator-session"))])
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
                    .chain(aliases.into_iter().flatten().map(
                        |(source, pane, window, session, window_seatable)| {
                            ObservedPane {
                                alternate_target_id: (source != pane).then(|| source.into()),
                                pane_id: pane.into(),
                                label: Some(window.into()),
                                window_id: Some(window.into()),
                                window_seatable,
                                session: session
                                    .map(|session_id| ObservedSession {
                                        session_id: session_id.into(),
                                        ..Default::default()
                                    })
                                    .into(),
                                ..Default::default()
                            }
                        },
                    ))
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
        if popup.is_some() {
            report_panes(1, Some("verify-session"), false, "test-session").await;
        }

        let socket_dir = tempfile::tempdir_in("/tmp").unwrap();
        let socket = socket_dir.path().join("herdr.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let proxy = if matches!(
            popup,
            Some(
                picker::Scenario::Create(_)
                    | picker::Scenario::ExchangeLost
                    | picker::Scenario::MixedExchangeLost
                    | picker::Scenario::ClosureLost
                    | picker::Scenario::RemovalLost
            )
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
                .save_enrollment(&target, Ok(enrolled.credential.clone()))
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
        let _member_terminal = (!matches!(popup, Some(picker::Scenario::ReadGuards))).then(|| {
            let adopted: &[_] = if opened_window {
                &[("verify-pane", picker::OPENED_ADDRESS)]
            } else {
                &[]
            };
            crate::publish_adopted_fixture_terminal(
                &fixture.directory.0.join("xdg"),
                &socket,
                adopted,
            )
        });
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
        // A second directory distinguishes one Git limit for the whole read from one for each.
        let docs_cwd = if matches!(popup, Some(picker::Scenario::ReadGuards)) {
            cwd.join("xdg")
        } else {
            cwd.clone()
        };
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
                let docs_cwd = docs_cwd.clone();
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
                                {"pane_id":"lead-pane","workspace_id":"work","tab_id":"team","label":"lead desk","cwd":cwd,"agent_status":"idle","terminal_id":"fixture-lead-terminal","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"lead-session"}},
                                {"pane_id":"verify-pane","workspace_id":"work","tab_id":"team","label":if opened_window && verify_changed.load(std::sync::atomic::Ordering::Relaxed) { "settled desk" } else { "verify desk" },"cwd":cwd,"agent_status":if localized_pending { "idle" } else { "working" },"terminal_id":"fixture-verify-terminal","agent":localized_pending.then_some("codex"),"agent_session":if localized_pending && !(opened_window && verify_changed.load(std::sync::atomic::Ordering::Relaxed)) {
                                    serde_json::Value::Null
                                } else { serde_json::json!({
                                    "source":"fixture","agent":"codex","kind":"id",
                                    "value":if verify_changed.load(std::sync::atomic::Ordering::Relaxed) { "replacement-session" } else { "verify-session" }
                                }) }},
                                {"pane_id":"docs-pane","terminal_id":"fixture-docs-terminal","workspace_id":"work","tab_id":"team","label":"docs desk","cwd":docs_cwd,"agent_status":if localized_pending { "unknown" } else { "idle" },"agent_session":if localized_pending {
                                    serde_json::Value::Null
                                } else { serde_json::json!({
                                    "source":"fixture","agent":"codex","kind":"id","value":"docs-session"
                                }) }},
                                {"pane_id":"test-pane","terminal_id":"fixture-test-terminal","workspace_id":"work","tab_id":"team","label":if addition_window_changed.load(std::sync::atomic::Ordering::Relaxed) { "renamed test desk" } else { "test desk" },"cwd":cwd,"agent_status":"blocked","agent_session":{
                                    "source":"fixture","agent":"codex","kind":"id",
                                    "value":if addition_window_changed.load(std::sync::atomic::Ordering::Relaxed) { "replacement-test-session" } else { "test-session" }
                                }},
                                {"pane_id":"other-pane","terminal_id":"fixture-other-terminal","workspace_id":"work","tab_id":"team","label":"other desk","cwd":cwd,"agent_status":"idle","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"other-session"}},
                                {"pane_id":"operator-pane","terminal_id":"fixture-operator-terminal","workspace_id":"work","tab_id":"team","label":"operator desk","cwd":cwd,"agent_status":"idle","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"operator-session"}},
                                {"pane_id":"self-pane","terminal_id":"fixture-self-terminal","workspace_id":"work","tab_id":"team","label":"self desk","cwd":cwd,"agent_status":"idle","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"self-session"}}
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
                picker::Scenario::Create(language) => {
                    let sequence = std::sync::atomic::AtomicU64::new(3);
                    picker::exercise(
                        &fixture,
                        &socket,
                        language,
                        &worker,
                        proxy.as_ref(),
                        (
                            || async {
                                verify_changed.store(true, std::sync::atomic::Ordering::Relaxed);
                                report_panes(2, Some("replacement-session"), false, "test-session")
                                    .await;
                            },
                            async |changed, publish| {
                                use std::sync::atomic::Ordering::Relaxed;
                                addition_window_changed.store(changed, Relaxed);
                                if !publish {
                                    return;
                                }
                                let verification = if verify_changed.load(Relaxed) {
                                    "replacement-session"
                                } else {
                                    "verify-session"
                                };
                                let addition = if changed {
                                    "replacement-test-session"
                                } else {
                                    "test-session"
                                };
                                report_panes(
                                    sequence.fetch_add(1, Relaxed),
                                    Some(verification),
                                    false,
                                    addition,
                                )
                                .await;
                            },
                            || sequence.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                        ),
                    )
                    .await;
                }
                picker::Scenario::NameOnly(language) => {
                    picker::exercise_name_only(&fixture, &socket, language).await;
                }
                picker::Scenario::ExchangeLost => {
                    picker::exercise_exchange_lost(&fixture, &socket, proxy.as_ref().unwrap())
                        .await;
                }
                picker::Scenario::MixedExchangeLost => {
                    picker::exercise_mixed_exchange_lost(
                        &fixture,
                        &socket,
                        proxy.as_ref().unwrap(),
                    )
                    .await;
                }
                picker::Scenario::ClosureLost => {
                    picker::exercise_closure_lost(&fixture, &socket, proxy.as_ref().unwrap()).await;
                }
                picker::Scenario::RemovalLost => {
                    picker::exercise_removal_lost(&fixture, &socket, proxy.as_ref().unwrap()).await;
                }
                picker::Scenario::StaleRemoval { split_additions } => {
                    picker::exercise_stale_removal(
                        &fixture,
                        &socket,
                        split_additions,
                        async || {
                            verify_changed.store(true, std::sync::atomic::Ordering::Relaxed);
                            report_panes(2, Some("replacement-session"), false, "test-session")
                                .await;
                        },
                    )
                    .await;
                }
                picker::Scenario::InitialSeatFocus => {
                    picker::exercise_initial_seat_focus(&fixture, &socket);
                }
                picker::Scenario::CustomRole => {
                    picker::exercise_custom_role(&fixture, &socket).await;
                }
                picker::Scenario::ShortReview => {
                    picker::exercise_short(&fixture, &socket).await;
                }
                picker::Scenario::LegacyLanguage(recorded_language) => {
                    picker::exercise_legacy_language(&fixture, &socket, &worker, recorded_language)
                        .await;
                }
                picker::Scenario::PendingConversation => {
                    picker::exercise_pending_conversation(&fixture, &socket, &worker).await;
                }
                picker::Scenario::OpenedWindow => {
                    picker::exercise_opened_window(&fixture, &socket, &worker, || {
                        verify_changed.store(true, std::sync::atomic::Ordering::Relaxed);
                    })
                    .await;
                }
                picker::Scenario::Disband(missing) => {
                    picker::exercise_disband(&fixture, &socket, &worker, missing).await;
                }
                picker::Scenario::ReadGuards => {
                    picker::exercise_read_guards(&fixture, &socket, async |changed, publish| {
                        verify_changed.store(changed, std::sync::atomic::Ordering::Relaxed);
                        if publish {
                            report_panes(2, Some("replacement-session"), false, "test-session")
                                .await;
                        }
                    })
                    .await;
                }
            }
            herdr.abort();
            server.abort();
            return;
        }
        let invoke_at = |prefix: &[&str],
                         name: &str,
                         id: &str,
                         as_operator: bool,
                         coordinator: &str,
                         extra: &[&str]| {
            let mut command = fixture.directory.azami();
            command
                .env_remove("AZAMI_SERVER_URL")
                .env("HERDR_PANE_ID", "lead-pane")
                .env("XDG_RUNTIME_DIR", socket_dir.path())
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args(prefix)
                .args([
                    "team",
                    "create",
                    name,
                    "--formation",
                    "formation.toml",
                    "--seat",
                    coordinator,
                    "--command-id",
                    id,
                ])
                .args(extra);
            if as_operator {
                command.arg("--operator");
            }
            tokio::task::spawn_blocking(move || command.output().unwrap())
        };

        let invoke = |prefix: &[&str], name: &str, id: &str, as_operator, extra: &[&str]| {
            invoke_at(
                prefix,
                name,
                id,
                as_operator,
                "lead=lead-member@lead desk",
                extra,
            )
        };
        if let Some(create) = test_create_aliases {
            report_panes(1, Some("verify-session"), false, "test-session").await;
            let mut failures = Vec::new();
            for (role, source, public) in [
                ("verify", "w1:p2", "tty:verify"),
                ("observe", "w1:p3", "tty:first-turn"),
                ("shell", "w1:p4", "w1:p4"),
                ("public", "tty:public", "tty:public"),
                ("named", "named-window", "tty:named"),
            ] {
                let name = format!("alias-{role}");
                let command = |args: &[&str]| {
                    let mut command = fixture.directory.azami();
                    command
                        .env_remove("AZAMI_SERVER_URL")
                        .env("HERDR_PANE_ID", "lead-pane")
                        .env("XDG_RUNTIME_DIR", socket_dir.path())
                        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                        .arg("--json")
                        .args(args);
                    tokio::task::spawn_blocking(move || command.output().unwrap())
                };
                let result = if create {
                    let seat = format!("{role}={role}-member@{source}");
                    invoke(&["--json"], &name, &name, false, &["--seat", &seat])
                        .await
                        .unwrap()
                } else {
                    let run = azami_client::start_run_id("alias-add");
                    if role == "verify" {
                        let created = invoke(&["--json"], "alias-add", "alias-add", false, &[])
                            .await
                            .unwrap();
                        assert!(created.status.success(), "{created:?}");
                    }
                    command(&["member", "add", "--team", &run, &format!("{role}@{source}")])
                        .await
                        .unwrap()
                };
                if role == "shell" {
                    assert_eq!(result.status.code(), Some(5), "{result:?}");
                    let error: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();
                    assert_eq!(error["code"], "seat_identity_pending");
                    continue;
                }
                if !result.status.success() {
                    failures.push((
                        role,
                        result.status.code(),
                        String::from_utf8_lossy(&result.stderr).into_owned(),
                    ));
                    continue;
                }
                if create {
                    let run = azami_client::start_run_id(&name);
                    assert_eq!(
                        picker::coordinator_status(&fixture, &run)
                            .await
                            .seated_roles,
                        2
                    );
                    let closed = command(&["team", "close", &run]).await.unwrap();
                    assert!(closed.status.success(), "{closed:?}");
                } else {
                    let reply: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
                    assert_eq!(reply["result"]["added"][0]["pane_id"], public);
                }
            }
            assert!(failures.is_empty(), "{failures:#?}");
            if create {
                let source = invoke(&["--json"], "alias-source", "alias-source", false, &[])
                    .await
                    .unwrap();
                assert!(source.status.success(), "{source:?}");
                let run = azami_client::start_run_id("alias-source");
                let follow_on = invoke(
                    &["--json"],
                    "alias-follow-on",
                    "alias-follow-on",
                    false,
                    &["--team", &run, "--seat", "verify=verify-member@w1:p2"],
                )
                .await
                .unwrap();
                assert!(follow_on.status.success(), "{follow_on:?}");
                let run = azami_client::start_run_id("alias-follow-on");
                assert_eq!(
                    picker::coordinator_status(&fixture, &run)
                        .await
                        .seated_roles,
                    2
                );
            }
            herdr.abort();
            server.abort();
            return;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        let unobserved = tokio::time::timeout_at(
            deadline,
            invoke(
                &["--json"],
                "enrolled-team",
                "start-abcdabcd0123456789abcdef01234567",
                false,
                &[],
            ),
        )
        .await
        .unwrap()
        .unwrap();
        tokio::time::timeout_at(
            deadline,
            report_panes(1, Some("verify-session"), false, "test-session"),
        )
        .await
        .unwrap();
        let wrong_coordinator = tokio::time::timeout_at(
            deadline,
            invoke_at(
                &["--json"],
                "enrolled-team",
                "wrong-coordinator",
                false,
                "lead=lead-member@verify desk",
                &[],
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(
            wrong_coordinator.status.code(),
            Some(6),
            "{wrong_coordinator:?}"
        );
        let wrong: serde_json::Value = serde_json::from_slice(&wrong_coordinator.stderr).unwrap();
        assert_eq!(wrong["code"], "team_actor_required");
        assert!(history("wrong-coordinator").await.is_empty());
        let unavailable: serde_json::Value = serde_json::from_slice(&unobserved.stderr).unwrap();
        assert_eq!(unavailable["code"], "client_unavailable", "{unobserved:?}");
        assert_eq!(unavailable["retry_safe"], true);
        assert_eq!(
            unavailable["diagnostic"]["reason"],
            "member_observation_unavailable"
        );
        assert!(
            history("start-abcdabcd0123456789abcdef01234567")
                .await
                .is_empty()
        );
        let remote_registration =
            super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
        let remote_client = Client::new(
            &fixture.origin,
            4_000,
            Credential::Worker(remote_registration.credential),
        )
        .unwrap();
        let remote = remote_client
            .connect_observing_worker(report())
            .await
            .unwrap();
        let _remote_deliveries = remote.subscribe_deliveries().await.unwrap();
        assert_eq!(
            remote
                .report_observations(
                    1,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "remote-pane".into(),
                            label: Some("remote desk".into()),
                            session: ObservedSession {
                                session_id: r#"["fixture","codex","remote-session"]"#.into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    })),
                )
                .await
                .unwrap(),
            azami_client::WorkerObservationOutcome::Accepted,
        );
        if test_node_scope {
            let make_pane = |id: &str, name: &str| ObservedPane {
                pane_id: id.into(),
                label: Some(name.into()),
                session: ObservedSession {
                    session_id: format!(r#"["fixture","codex","session-{id}"]"#),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            let publish = async |worker: &azami_client::ConnectedWorker, panes| {
                assert_eq!(
                    worker
                        .report_observations(
                            2,
                            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                                panes,
                                ..Default::default()
                            }))
                        )
                        .await
                        .unwrap(),
                    azami_client::WorkerObservationOutcome::Accepted
                );
            };
            let lead = ObservedPane {
                session: ObservedSession {
                    session_id: r#"["fixture","codex","lead-session"]"#.into(),
                    ..Default::default()
                }
                .into(),
                ..make_pane("lead-pane", "lead desk")
            };
            publish(&worker, vec![lead, make_pane("tty:local", "Local window")]).await;
            publish(
                &remote,
                vec![
                    make_pane("w1:p1", "Remote add"),
                    make_pane("w1:p2", "Remote create"),
                ],
            )
            .await;
            let source = invoke(
                &["--json"],
                "local-seat-source",
                "local-seat-source",
                false,
                &[],
            )
            .await
            .unwrap();
            assert!(source.status.success(), "{source:?}");
            let run = azami_client::start_run_id("local-seat-source");
            let add = |role: &str, selector: &str| {
                let mut command = fixture.directory.azami();
                command
                    .env_remove("AZAMI_SERVER_URL")
                    .env("HERDR_PANE_ID", "lead-pane")
                    .env("XDG_RUNTIME_DIR", socket_dir.path())
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .args([
                        "--json",
                        "member",
                        "add",
                        "--team",
                        &run,
                        "--new-role",
                        &format!("{role}@{selector}"),
                    ]);
                tokio::task::spawn_blocking(move || command.output().unwrap())
            };
            let create = |id: &'static str, choice: &str| {
                invoke(
                    &["--json"],
                    id,
                    id,
                    false,
                    &["--team", &run, "--seat", choice],
                )
            };
            let number_add = add("by-number", "w1:p1").await.unwrap();
            let number_create = create("by-number", "verify=reviewer@w1:p2").await.unwrap();
            let statuses = [number_add.status.code(), number_create.status.code()];
            assert_eq!(
                statuses,
                [Some(2), Some(2)],
                "{number_add:?}\n{number_create:?}"
            );
            for (failure, guidance) in [
                (
                    number_add,
                    "Use azami pane list (with --node for another Node).",
                ),
                (number_create, "For a window on another Node, use its name."),
            ] {
                let report: serde_json::Value = serde_json::from_slice(&failure.stderr).unwrap();
                assert_eq!(report["code"], "invalid_arguments");
                assert!(report["message"].as_str().unwrap().contains(guidance));
            }
            assert!(history("by-number").await.is_empty());
            let named_add = add("by-name", "Remote add").await.unwrap();
            assert!(named_add.status.success(), "{named_add:?}");
            let named: serde_json::Value = serde_json::from_slice(&named_add.stdout).unwrap();
            assert_eq!(
                named["result"]["added"][0]["node_id"],
                remote_registration.node_id
            );
            assert_eq!(named["result"]["added"][0]["pane_id"], "w1:p1");
            let named_create = create("by-name", "verify=reviewer@Remote create")
                .await
                .unwrap();
            assert!(named_create.status.success(), "{named_create:?}");
            assert_eq!(
                picker::coordinator_status(&fixture, &azami_client::start_run_id("by-name"))
                    .await
                    .seated_roles,
                2
            );
            herdr.abort();
            server.abort();
            return;
        }
        let source = azami_cli::enrolled_create_source(
            ("lead-pane", r#"["fixture","codex","lead-session"]"#),
            &"cross-node-initial",
        )
        .unwrap();
        let enrolled_view = azami_cli::read_enrolled_panes(&worker_client, &source)
            .await
            .unwrap();
        assert!(
            !enrolled_view
                .panes
                .iter()
                .any(|pane| pane.node_id == remote_registration.node_id)
        );
        assert!(
            enrolled_view
                .panes
                .iter()
                .any(|pane| pane.pane.pane_id == "lead-pane")
        );
        let remote_source = azami_cli::enrolled_create_source(
            ("remote-pane", r#"["fixture","codex","remote-session"]"#),
            &"cross-node-initial",
        )
        .unwrap();
        let remote_view = azami_cli::read_enrolled_panes(&remote_client, &remote_source)
            .await
            .unwrap();
        let seat = |pane_id: &str, role: &str| {
            let observed = enrolled_view
                .panes
                .iter()
                .chain(&remote_view.panes)
                .find(|row| row.pane.pane_id == pane_id)
                .unwrap();
            azami_client::SeatAdd {
                role_id: role.into(),
                member_id: format!("{role}-member"),
                target: azami_client::SeatTarget {
                    node_id: observed.node_id.clone(),
                    pane_id: observed.pane.pane_id.clone(),
                    session_id: observed.pane.session.session_id.clone(),
                    binding_revision: observed.binding_revision.clone().unwrap(),
                    window_id: observed.pane.window_id.clone(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
        };
        let remote_create = azami_cli::submit_enrolled_create(
            &worker_client,
            source,
            "cross-node-initial",
            "cross-node-initial",
            formation.clone(),
            vec![seat("lead-pane", "lead"), seat("remote-pane", "verify")],
            "en",
        )
        .await
        .unwrap_err();
        assert_eq!(remote_create.code(), "run_actor_required");
        assert!(history("cross-node-initial").await.is_empty());
        report_panes(2, None, false, "test-session").await;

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
        assert!(error["recovery_action"].is_null());
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("“verify” @ “verify desk”, “observe” @ “observer desk”"));
        assert!(message.contains("could not verify the windows"));
        assert!(message.contains("azami pane list"));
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
        assert!(history("pending-initial-seat").await.is_empty());
        let denied = invoke(
            &["--json"],
            "enrolled-team",
            "start-abcdabcd0123456789abcdef01234567",
            true,
            &[],
        )
        .await
        .unwrap();
        assert_eq!(denied.status.code(), Some(2), "{denied:?}");
        let error: serde_json::Value = serde_json::from_slice(&denied.stderr).unwrap();
        assert_eq!(error["diagnostic"]["reason"], "unknown_argument");
        sql.start("enrolled team create");
        let created = invoke(
            &["--json"],
            "enrolled-team",
            "start-abcdabcd0123456789abcdef01234567",
            false,
            &[],
        )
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
        let replay = invoke(
            &["--json"],
            "enrolled-team",
            "start-abcdabcd0123456789abcdef01234567",
            false,
            &[],
        )
        .await
        .unwrap();
        assert!(replay.status.success(), "{replay:?}");
        assert_eq!(created.stdout, replay.stdout);
        let created: serde_json::Value = serde_json::from_slice(&created.stdout).unwrap();
        assert!(created.get("next_commands").is_none(), "{created}");
        for (language, expected) in [
            ("en", "Created Team enrolled-team."),
            ("ja", "Team enrolled-team を作成しました。"),
        ] {
            let display = invoke(
                &["--lang", language],
                "enrolled-team",
                "start-abcdabcd0123456789abcdef01234567",
                false,
                &[],
            )
            .await
            .unwrap();
            assert!(display.status.success(), "{display:?}");
            let text = String::from_utf8(display.stdout).unwrap();
            assert_eq!(text.trim_end(), expected);
        }

        let run = azami_client::start_run_id("start-abcdabcd0123456789abcdef01234567");
        let before = history("start-abcdabcd0123456789abcdef01234567").await;
        assert!(
            worker_client
                .read_run_status(azami_client::ReadRunStatusRequest {
                    run_id: run.clone(),
                    ..Default::default()
                })
                .await
                .is_err()
        );
        use azami_client::formation_entry::{Intent, PrepareFormationEntryRequest};
        let intent = Intent::TaskCreate {
            recipient: "leader",
            summary: "Worker must prove a seated caller",
            editable_paths: &[],
            acceptance: &["Unchanged Ledger".into()],
        };
        let denied_ledger_write = worker_client
            .clone()
            .prepare_formation_entry(PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: run.clone(),
                pane_id: "unverified-window".into(),
                session_id: "unverified-session".into(),
                target_ids: vec!["leader".into()],
                command_id: "forbidden-ledger-write".into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .await;
        assert!(denied_ledger_write.is_err());
        let status = picker::coordinator_status(&fixture, &run).await;
        assert_eq!(status.team_name.as_deref(), Some("enrolled-team"));
        assert_eq!(status.seated_roles, 1);
        assert_eq!(
            history("start-abcdabcd0123456789abcdef01234567").await,
            before
        );
        let retained = super::fixture_operator::seed_retained_team(
            &fixture.database_url,
            azami_client::StartRunRequest {
                command_id: "retained-operator-team".into(),
                team_name: "retained-operator-team".into(),
                formation_toml: formation.clone(),
                initial_seats: vec![seat("operator-pane", "lead")],
                ..Default::default()
            },
        )
        .await;
        super::fixture_operator::seed_retained_team_for_operator(
            &fixture.database_url,
            azami_client::StartRunRequest {
                command_id: "foreign-enrollment-team".into(),
                team_name: "foreign-enrollment-team".into(),
                formation_toml: formation.clone(),
                initial_seats: vec![seat("remote-pane", "lead")],
                ..Default::default()
            },
            "another-operator",
        )
        .await;
        let mut seated_directory = fixture.directory.azami();
        seated_directory
            .env_remove("AZAMI_SERVER_URL")
            .env("HERDR_PANE_ID", "lead-pane")
            .env("XDG_RUNTIME_DIR", socket_dir.path())
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .args(["--json", "team", "list"]);
        let seated = tokio::task::spawn_blocking(move || seated_directory.output().unwrap())
            .await
            .unwrap();
        assert!(seated.status.success(), "{seated:?}");
        let seated: serde_json::Value = serde_json::from_slice(&seated.stdout).unwrap();
        let listed = seated["result"]["teams"].as_array().unwrap();
        assert_eq!(listed.len(), 2);
        let listed_ids = listed
            .iter()
            .map(|entry| entry["team_id"].as_str().expect("listed Team ID"))
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            listed_ids,
            std::collections::BTreeSet::from([status.run_id.as_str(), retained.0.as_str()])
        );
        assert!(!history("retained-operator-team").await.is_empty());
        let mut retained_show = fixture.directory.azami();
        retained_show
            .env_remove("AZAMI_SERVER_URL")
            .env("HERDR_PANE_ID", "operator-pane")
            .env("XDG_RUNTIME_DIR", socket_dir.path())
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .args(["--json", "team", "show", &retained.0]);
        let retained_show = tokio::task::spawn_blocking(move || retained_show.output().unwrap())
            .await
            .unwrap();
        assert!(retained_show.status.success(), "{retained_show:?}");
        let add_pending = || {
            let mut command = fixture.directory.azami();
            command
                .env_remove("AZAMI_SERVER_URL")
                .env("HERDR_PANE_ID", "lead-pane")
                .env("XDG_RUNTIME_DIR", socket_dir.path())
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args([
                    "--json",
                    "member",
                    "add",
                    "--team",
                    &status.run_id,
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
        report_panes(3, None, true, "test-session").await;
        let duplicate = add_pending().await.unwrap();
        assert_eq!(duplicate.status.code(), Some(2), "{duplicate:?}");
        let duplicate: serde_json::Value = serde_json::from_slice(&duplicate.stderr).unwrap();
        assert_eq!(duplicate["code"], "invalid_arguments");
        assert_eq!(
            history("start-abcdabcd0123456789abcdef01234567").await,
            before
        );
        report_panes(4, Some("verify-session"), false, "test-session").await;
        let mut own_directory = fixture.directory.azami();
        own_directory
            .env_remove("AZAMI_SERVER_URL")
            .env("HERDR_PANE_ID", "verify-pane")
            .env("XDG_RUNTIME_DIR", socket_dir.path())
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .args(["--json", "team", "list"]);
        let directory = tokio::task::spawn_blocking(move || own_directory.output().unwrap())
            .await
            .unwrap();
        assert!(directory.status.success(), "{directory:?}");
        let directory: serde_json::Value = serde_json::from_slice(&directory.stdout).unwrap();
        assert_eq!(directory["actor"]["mode"], "enrolled_node");
        assert_eq!(directory["result"]["teams"].as_array().unwrap().len(), 1);
        assert_eq!(directory["result"]["teams"][0]["team_id"], status.run_id);
        let mut panes = fixture.directory.azami();
        panes
            .env_remove("AZAMI_SERVER_URL")
            .env("HERDR_PANE_ID", "verify-pane")
            .env("XDG_RUNTIME_DIR", socket_dir.path())
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .args(["--json", "pane", "list"]);
        let panes = tokio::task::spawn_blocking(move || panes.output().unwrap())
            .await
            .unwrap();
        assert!(panes.status.success(), "{panes:?}");
        let panes: serde_json::Value = serde_json::from_slice(&panes.stdout).unwrap();
        let panes = panes["result"]["targets"].as_array().unwrap();
        assert!(
            panes
                .iter()
                .all(|pane| pane["node_id"] != remote_registration.node_id)
        );
        assert!(panes.iter().all(|pane| pane["target_id"] != "lead-pane"));
        assert!(
            panes
                .iter()
                .any(|pane| pane["target_id"] == "verify-pane" && pane["eligible"] == true)
        );
        let short = azami_formation::ShortReference::from_team_id(&status.run_id)
            .expect("generated Team ID")
            .to_string();
        let uppercase = short.to_uppercase();
        for selector in [
            "enrolled-team",
            status.run_id.as_str(),
            short.as_str(),
            uppercase.as_str(),
        ] {
            let mut show = fixture.directory.azami();
            show.env_remove("AZAMI_SERVER_URL")
                .env("HERDR_PANE_ID", "verify-pane")
                .env("XDG_RUNTIME_DIR", socket_dir.path())
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args(["--json", "team", "show", selector]);
            let show = tokio::task::spawn_blocking(move || show.output().unwrap())
                .await
                .unwrap();
            assert!(show.status.success(), "{show:?}");
            let show: serde_json::Value = serde_json::from_slice(&show.stdout).unwrap();
            assert_eq!(show["actor"]["mode"], "enrolled_node");
            assert_eq!(show["result"]["team_id"], status.run_id);
            assert_eq!(show["result"]["roles"][0]["member_id"], "lead-member");
            assert!(show["result"]["roles"][0].get("node_id").is_none());
        }
        for args in [
            vec!["member", "list", status.run_id.as_str()],
            vec!["member", "list", uppercase.as_str()],
            vec![
                "member",
                "show",
                "coordinator",
                "--team",
                status.run_id.as_str(),
            ],
            vec![
                "member",
                "show",
                "coordinator",
                "--team",
                uppercase.as_str(),
            ],
        ] {
            let mut members = fixture.directory.azami();
            members
                .env_remove("AZAMI_SERVER_URL")
                .env("HERDR_PANE_ID", "verify-pane")
                .env("XDG_RUNTIME_DIR", socket_dir.path())
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .arg("--json")
                .args(args);
            let members = tokio::task::spawn_blocking(move || members.output().unwrap())
                .await
                .unwrap();
            assert!(members.status.success(), "{members:?}");
            let members: serde_json::Value = serde_json::from_slice(&members.stdout).unwrap();
            assert_eq!(members["actor"]["mode"], "enrolled_node");
            let [lead] = members["result"]["roles"].as_array().unwrap().as_slice() else {
                panic!("expected just the seated coordinator: {members}");
            };
            assert_eq!(lead["member_id"], "lead-member");
            assert!(lead.get("pane_id").is_none());
        }
        let remote_source = azami_cli::enrolled_create_source(
            ("remote-pane", r#"["fixture","codex","remote-session"]"#),
            &(),
        )
        .unwrap();
        let remote_directory = remote_client
            .read_picker_view(azami_client::ReadPickerViewRequest {
                worker_create: Some(remote_source.clone()).into(),
                enrolled_team_directory: Some(azami_client::ListActiveTeamsRequest::default())
                    .into(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(remote_directory.enrolled_team_directory.teams.is_empty());
        for selector in [
            azami_client::ReadRunStatusRequest {
                run_id: status.run_id.clone(),
                ..Default::default()
            },
            azami_client::ReadRunStatusRequest {
                team_name: Some("enrolled-team".into()),
                ..Default::default()
            },
        ] {
            let denied = remote_client
                .read_picker_view(azami_client::ReadPickerViewRequest {
                    worker_create: Some(remote_source.clone()).into(),
                    enrolled_team_status: Some(selector).into(),
                    ..Default::default()
                })
                .await
                .unwrap_err();
            assert_eq!(denied.code(), "run_not_found");
        }

        let mut add_remote = fixture.directory.azami();
        add_remote
            .env_remove("AZAMI_SERVER_URL")
            .env("HERDR_PANE_ID", "lead-pane")
            .env("XDG_RUNTIME_DIR", socket_dir.path())
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .args([
                "--json",
                "member",
                "add",
                "--team",
                &status.run_id,
                "verify@remote desk",
            ]);
        let added_remote = tokio::task::spawn_blocking(move || add_remote.output())
            .await
            .unwrap()
            .unwrap();
        assert!(added_remote.status.success(), "{added_remote:?}");
        let added: serde_json::Value = serde_json::from_slice(&added_remote.stdout).unwrap();
        assert_eq!(
            added["result"]["added"][0]["node_id"],
            remote_registration.node_id
        );
        let invoke_from = |pane: &str, options: &[&str], arguments: &[&str]| {
            let mut command = fixture.directory.azami();
            command
                .env_remove("AZAMI_SERVER_URL")
                .env("AZAMI_LANG", "ja")
                .env("HERDR_PANE_ID", pane)
                .env("XDG_RUNTIME_DIR", socket_dir.path())
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args(options)
                .args(arguments);
            tokio::task::spawn_blocking(move || command.output().unwrap())
        };
        let call = |pane: &str, arguments: &[&str]| invoke_from(pane, &["--json"], arguments);
        let name_only_from_seat = call("lead-pane", &["team", "create", "no-source-formation"])
            .await
            .unwrap();
        assert!(
            !name_only_from_seat.status.success(),
            "{name_only_from_seat:?}"
        );
        let failure: serde_json::Value =
            serde_json::from_slice(&name_only_from_seat.stderr).unwrap();
        assert_eq!(failure["code"], "team_create_window_seated");
        assert_eq!(
            failure["next_commands"],
            serde_json::json!(["azami team create no-source-formation"])
        );
        let reason = failure["message"].as_str().unwrap();
        assert!(
            reason.contains("enrolled-team") && reason.contains("lead"),
            "{reason}"
        );
        assert!(reason.contains("new, unseated window"), "{reason}");
        for (language, expected) in [
            ("en", "new, unseated window"),
            ("ja", "まだ席のない新しい窓"),
        ] {
            let refused = invoke_from(
                "lead-pane",
                &["--lang", language],
                &["team", "create", "no-source-formation"],
            )
            .await
            .unwrap();
            assert_eq!(refused.status.code(), Some(5), "{refused:?}");
            let reason = String::from_utf8(refused.stderr).unwrap();
            assert!(reason.contains(expected), "{reason}");
            assert!(
                reason.contains("enrolled-team") && reason.contains("lead"),
                "{reason}"
            );
        }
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
        let own_source = azami_cli::enrolled_create_source(
            ("verify-pane", r#"["fixture","codex","verify-session"]"#),
            &(),
        )
        .unwrap();
        let list = |source, token| azami_client::ReadPickerViewRequest {
            worker_create: Some(source).into(),
            enrolled_team_directory: Some(azami_client::ListActiveTeamsRequest {
                page_size: 1,
                page_token: token,
                ..Default::default()
            })
            .into(),
            ..Default::default()
        };
        let first = worker_client
            .read_picker_view(list(own_source.clone(), String::new()))
            .await
            .unwrap()
            .enrolled_team_directory
            .into_option()
            .unwrap();
        assert_eq!(
            first.teams[0].team_name.as_deref(),
            Some("enrolled-follow-on")
        );
        assert!(!first.next_page_token.is_empty());
        let foreign = remote_client
            .read_picker_view(list(remote_source, first.next_page_token.clone()))
            .await
            .unwrap_err();
        assert_eq!(foreign.code(), "invalid_team_directory_cursor");
        let second = worker_client
            .read_picker_view(list(own_source, first.next_page_token))
            .await
            .unwrap()
            .enrolled_team_directory
            .into_option()
            .unwrap();
        assert_eq!(second.teams[0].team_name.as_deref(), Some("enrolled-team"));
        assert!(second.next_page_token.is_empty());
        let multiple = call("lead-pane", &["team", "create", "multiple-seats"])
            .await
            .unwrap();
        assert_eq!(multiple.status.code(), Some(5), "{multiple:?}");
        let multiple: serde_json::Value = serde_json::from_slice(&multiple.stderr).unwrap();
        assert_eq!(multiple["code"], "team_create_window_seated");
        let reason = multiple["message"].as_str().unwrap();
        assert!(
            reason.contains("enrolled-team") && reason.contains("enrolled-follow-on"),
            "{reason}"
        );

        let added_local = call(
            "lead-pane",
            &[
                "member",
                "add",
                "--team",
                &status.run_id,
                "--new-role",
                "local-peer@verify desk",
            ],
        )
        .await
        .unwrap();
        assert!(added_local.status.success(), "{added_local:?}");
        let member = call("verify-pane", &["team", "create", "non-coordinator"])
            .await
            .unwrap();
        assert_eq!(member.status.code(), Some(5), "{member:?}");
        let member: serde_json::Value = serde_json::from_slice(&member.stderr).unwrap();
        assert_eq!(member["code"], "team_create_window_seated");
        let reason = member["message"].as_str().unwrap();
        assert!(
            reason.contains("enrolled-team") && reason.contains("local-peer"),
            "{reason}"
        );
        use azami_client::WorkerObservationOutcome;
        assert_eq!(
            worker
                .report_observations(
                    5,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes: [
                            ("docs-pane", "docs-session", None),
                            ("test-pane", "test-session", Some("shared label")),
                            ("other-pane", "other-session", Some("shared label")),
                        ]
                        .into_iter()
                        .map(|(pane, session, label)| ObservedPane {
                            pane_id: pane.into(),
                            label: label.map(str::to_owned),
                            session: ObservedSession {
                                session_id: format!(r#"["fixture","codex","{session}"]"#),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        })
                        .collect(),
                        ..Default::default()
                    }))
                )
                .await
                .unwrap(),
            WorkerObservationOutcome::Accepted
        );
        fixture.directory.write(
            "chair.toml",
            "version=1\nid='custom'\ncoordinator='chair'\n[[roles]]\nid='chair'\n",
        );
        std::fs::create_dir(fixture.directory.0.join(".git")).unwrap();
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let lead = azami_formation::MemberId("lead".into());
        for (pane, name, tag) in [
            ("test-pane", "invalid-tag", r#""bad tag""#),
            ("other-pane", "invalid-type", "42"),
        ] {
            fixture.directory.write(
                ".azami.toml",
                &format!("version = 1\n[language]\ncommunication = {tag}\n"),
            );

            let custom = call(pane, &["team", "create", name, "--formation", "chair.toml"])
                .await
                .unwrap();
            assert!(custom.status.success(), "{custom:?}");
            let custom: serde_json::Value = serde_json::from_slice(&custom.stdout).unwrap();
            let custom_id =
                azami_formation::RunId(custom["result"]["team_id"].as_str().unwrap().into());
            let custom_team = storage.read_run_events(&custom_id).await.unwrap();
            let custom_team = azami_formation::Run::replay(
                &custom_team
                    .into_iter()
                    .map(|event| event.entry.event)
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            assert_eq!(custom_team.member_role(&lead).unwrap().0, "chair");
            assert_eq!(custom_team.communication_tag(), Some("ja"));
            assert_eq!(custom_team.seat_binding(&lead).unwrap().pane_id, pane);
            let closed = call(pane, &["team", "close", &custom_id.0]).await.unwrap();
            assert!(closed.status.success(), "{closed:?}");
        }
        let after_close = call("test-pane", &["team", "create", "after-close"])
            .await
            .unwrap();
        assert!(after_close.status.success(), "{after_close:?}");

        let invalid = call(
            "docs-pane",
            &["team", "create", "no-formation", "--seat", "lead=lead@docs"],
        )
        .await
        .unwrap();
        assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
        let invalid: serde_json::Value = serde_json::from_slice(&invalid.stderr).unwrap();
        assert_eq!(
            invalid["next_commands"],
            serde_json::json!(["azami member add --help"])
        );

        let proxy =
            response_loss::Proxy::preserving_backend_origin(fixture.listeners.api_address()).await;
        let target = azami_config::CredentialTarget::new(
            &proxy.origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        store
            .save_enrollment(&target, Ok(enrolled.credential))
            .unwrap();
        azami_config::save_worker_origin(&origin_path, &proxy.origin).unwrap();

        let config = fixture.directory.0.join("xdg/azami/config.toml");
        let settings = std::fs::read_to_string(config).unwrap();
        fixture.directory.write(
            "xdg/azami/config.toml",
            &format!("{settings}\n[client]\nunary_deadline_ms = 2000\n"),
        );
        let held = proxy.hold_next("POST /azami.v1.FormationService/StartRun ".into());
        let mut first = call("docs-pane", &["team", "create", "unlabeled"]);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        tokio::select! {
            arrived = tokio::time::timeout_at(deadline, held.arrived) => arrived.unwrap().unwrap(),
            early = &mut first => panic!("create returned before the proxy saw StartRun: {early:?}"),
        }
        held.forward.send(()).unwrap();
        let committed = tokio::time::timeout_at(deadline, held.responded)
            .await
            .unwrap()
            .unwrap();
        assert!(committed.contains(" 200 "), "{committed}");
        let first = tokio::time::timeout_at(deadline, first)
            .await
            .unwrap()
            .unwrap();
        drop(held.return_response);
        assert!(!first.status.success(), "{first:?}");
        let failure: serde_json::Value = serde_json::from_slice(&first.stderr).unwrap();
        assert_eq!(failure["code"], "client_outcome_unknown");

        let command_id = failure["command_id"].as_str().unwrap();
        let id = azami_formation::RunId(azami_client::start_run_id(command_id));
        let history = storage.read_run_events(&id).await.unwrap();
        let replay = call(
            "docs-pane",
            &["team", "create", "unlabeled", "--command-id", command_id],
        )
        .await
        .unwrap();
        assert!(replay.status.success(), "{replay:?}");
        let reply: serde_json::Value = serde_json::from_slice(&replay.stdout).unwrap();
        assert_eq!(reply["result"]["team_id"], id.0);
        assert!(
            reply["next_commands"][0]
                .as_str()
                .unwrap()
                .contains("member add --new-role")
        );
        for (language, guidance) in [("en", "To add a Role and seat"), ("ja", "役割と席の追加")]
        {
            let display = invoke_from(
                "docs-pane",
                &["--lang", language],
                &["team", "create", "unlabeled", "--command-id", command_id],
            )
            .await
            .unwrap();
            assert!(display.status.success(), "{display:?}");
            let text = String::from_utf8(display.stdout).unwrap();
            assert!(text.lines().nth(1).unwrap().starts_with(guidance), "{text}");
            assert!(
                text.contains("member add --new-role 'reviewer@WINDOW'")
                    && !text.contains("--team"),
                "{text}"
            );
        }
        let plain_retry = call("docs-pane", &["team", "create", "unlabeled"])
            .await
            .unwrap();
        assert!(!plain_retry.status.success(), "{plain_retry:?}");
        let matching_teams = storage
            .read_team_directory_snapshot()
            .await
            .unwrap()
            .into_iter()
            .filter(|team| team.name().is_some_and(|name| name.as_str() == "unlabeled"))
            .map(|team| team.id().0.clone())
            .collect::<Vec<_>>();
        assert_eq!(matching_teams.as_slice(), std::slice::from_ref(&id.0));
        assert_eq!(storage.read_run_events(&id).await.unwrap(), history);
        let team = azami_formation::Run::replay(
            &history
                .into_iter()
                .map(|event| event.entry.event)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(team.start_facts().definition.id.0, "unlabeled");
        assert_eq!(team.seat_binding(&lead).unwrap().pane_id, "docs-pane");

        herdr.abort();
        server.abort();
    }

    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "linux", target_os = "macos")
    ))]
    #[tokio::test]
    async fn seated_coordinator_starts_seats_and_ends_a_run_using_observed_labels() {
        use azami_client::{
            ObservationSnapshot, ObservedPane, ObservedSession, WorkerObservationOutcome,
            WorkerObservationReport,
        };

        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
        let fixture = ServerFixture::new("seated-run-lifecycle");
        let runtime = tempfile::tempdir_in("/tmp").unwrap();
        let socket = runtime.path().join("herdr.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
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
        let _terminal = super::publish_fixture_terminal(&fixture.directory.0.join("xdg"), &socket);
        let server = fixture.start().await;
        let enrollment = super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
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
        let node = enrollment.node_id.clone();
        let worker_client = Client::new(
            &fixture.origin,
            4_000,
            Credential::Worker(enrollment.credential),
        )
        .unwrap();
        let worker = worker_client
            .connect_observing_worker(report())
            .await
            .unwrap();
        let _deliveries = worker.subscribe_deliveries().await.unwrap();
        let labels = [
            "coordinator desk",
            "review desk",
            "test desk",
            "duplicate",
            "duplicate",
        ];
        let snapshot = serde_json::json!({"id":"snapshot","result":{"type":"session_snapshot","snapshot":{
            "workspaces":[{"workspace_id":"work","number":1,"label":"Work"}],
            "tabs":[{"tab_id":"team","workspace_id":"work","number":1,"label":"Team"}],
            "panes":labels.iter().enumerate().map(|(index, label)| serde_json::json!({
                "pane_id":format!("pane-{index}"),"workspace_id":"work","tab_id":"team","label":label,
                "cwd":fixture.directory.0,
                "agent_status":"idle",
                "agent_session":{"source":"fixture","agent":"codex","kind":"id","value":format!("session-{index}")}
            })).collect::<Vec<_>>()
        }}}).to_string() + "\n";
        let changed_session = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let changed_in_terminal = changed_session.clone();
        let terminal_listener = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let snapshot = if changed_in_terminal.load(std::sync::atomic::Ordering::Acquire) {
                    snapshot.replace("session-2", "session-replacement")
                } else {
                    snapshot.clone()
                };
                tokio::spawn(async move {
                    let mut stream = BufReader::new(stream);
                    let mut request = String::new();
                    stream.read_line(&mut request).await.unwrap();
                    if request.contains("events.subscribe") {
                        stream.write_all(b"{\"id\":\"observations\",\"result\":{\"type\":\"subscription_started\"}}\n").await.unwrap();
                        let _ = stream.read_line(&mut request).await;
                    } else {
                        assert!(request.contains("session.snapshot"), "{request}");
                        stream.write_all(snapshot.as_bytes()).await.unwrap();
                    }
                });
            }
        });
        let session =
            |index| serde_json::json!(["fixture", "codex", format!("session-{index}")]).to_string();
        let panes = labels
            .into_iter()
            .enumerate()
            .map(|(index, label)| ObservedPane {
                pane_id: format!("pane-{index}"),
                label: Some(label.into()),
                session: ObservedSession {
                    session_id: session(index),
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

        let current_pane = std::cell::Cell::new("pane-0");
        let terminal_command = || {
            let mut command = fixture.directory.azami();
            command
                .env("XDG_RUNTIME_DIR", runtime.path())
                .env("HERDR_PANE_ID", current_pane.get());
            command
        };
        let invoke_with_format = |json: bool, args: &[&str]| {
            let mut command = terminal_command();

            if json {
                command.arg("--json");
            }
            command.args(args);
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
        let created: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert!(created.get("next_commands").is_none(), "{created}");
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
            let mut command = terminal_command();
            command.args(args).args(["team", "show", id]);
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
        assert!(active.contains(r#""ledger_sequence":5"#), "{active}");
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let waiting = storage.waiting_direct_messages(&node, None).await.unwrap();
        assert_eq!(
            waiting
                .iter()
                .map(|message| message.pane_id.as_str())
                .collect::<Vec<_>>(),
            ["pane-0"],
            "Team creation notifies only the coordinator window"
        );

        let enrollment = worker_client.inspect_worker_enrollment().await.unwrap();
        let seated = enrollment
            .teams
            .iter()
            .find(|team| team.run_id == run)
            .expect("the Worker can inspect its own Team");
        assert_eq!(seated.seat_count, 2);

        let other_enrollment =
            super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
        let other_worker = Client::new(
            &fixture.origin,
            4_000,
            Credential::Worker(other_enrollment.credential.clone()),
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

        let picker_view = async || {
            use azami_client::formation_entry::{Intent, PrepareFormationEntryRequest};
            let pane = current_pane.get();
            let i = pane
                .strip_prefix("pane-")
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let intent = Intent::MemberSeating(br#"[2,[],[],[]]"#);
            let proof = worker_client
                .clone()
                .prepare_formation_entry(PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: run.into(),
                    pane_id: pane.into(),
                    session_id: session(i),
                    command_id: "inspect-seating-fixture".into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .await
                .unwrap()
                .unwrap();
            proof.scope.seating_view.into_option().unwrap()
        };
        let view = picker_view().await;
        assert_eq!(view.seating.role_ids, ["reviewer", "coordinator", "tester"]);
        assert_eq!(
            view.seating
                .seats
                .iter()
                .map(|seat| seat.session_id.as_str())
                .collect::<Vec<_>>(),
            [session(1), session(0)]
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
        let inspection = azami_cli::team_inspection_command(run);
        assert_eq!(inspection, "azami team show 'run:start fixture'\\''s'");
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

        let view = picker_view().await;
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
        let swapped = invoke(&[
            "member",
            "move",
            "owner",
            tester_id,
            "--role",
            "tester",
            "--role",
            "coordinator",
            "--team",
            "fixture-team",
            "--command-id",
            "swap-fixture",
        ])
        .await
        .unwrap();
        assert!(swapped.status.success(), "{swapped:?}");
        current_pane.set("pane-2");
        let view = picker_view().await;
        assert_eq!(
            view.seating
                .seats
                .iter()
                .map(|seat| (
                    seat.role_id.as_str(),
                    seat.member_id.as_str(),
                    seat.session_id.clone(),
                ))
                .collect::<Vec<_>>(),
            [
                ("coordinator", tester_id, session(2)),
                ("tester", "owner", session(0)),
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
        let view = picker_view().await;
        let tester = view
            .seating
            .seats
            .iter()
            .find(|seat| seat.role_id == "tester")
            .unwrap();
        assert_ne!(tester.member_id, "owner");
        assert_ne!(tester.member_id, "reviewer-member");
        assert_eq!(tester.session_id, session(1));
        let by_name = status(&["--json"], "fixture-team").await.unwrap();
        assert!(by_name.status.success(), "{by_name:?}");
        let opened: serde_json::Value = serde_json::from_slice(&by_name.stdout).unwrap();
        assert_eq!(opened["result"]["contexts"][0]["result"]["team_id"], run);
        assert_eq!(
            opened["result"]["contexts"][0]["result"]["team_name"],
            "fixture-team"
        );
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
        assert_eq!(diagnostic["next_commands"][0], "azami member show");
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
        let renamed_output = invoke(&["team", "rename", run, "--name", "renamed-team"])
            .await
            .unwrap();
        assert!(renamed_output.status.success(), "{renamed_output:?}");
        let renamed: serde_json::Value = serde_json::from_slice(&renamed_output.stdout).unwrap();
        assert_eq!(renamed["result"]["team_name"], "renamed-team");
        let command_id = renamed["result"]["command_id"].as_str().unwrap();
        assert!(!command_id.is_empty());
        let explicit_rename = [
            "team",
            "rename",
            run,
            "--name",
            "renamed-team",
            "--command-id",
            command_id,
        ];
        let replay = invoke(&explicit_rename).await.unwrap();
        assert!(replay.status.success(), "{replay:?}");
        assert_eq!(renamed_output.stdout, replay.stdout);

        let conflict = invoke(&[
            "team",
            "rename",
            run,
            "--name",
            "different-name",
            "--command-id",
            command_id,
        ])
        .await
        .unwrap();
        assert_eq!(conflict.status.code(), Some(5));
        let diagnostic: serde_json::Value = serde_json::from_slice(&conflict.stderr).unwrap();
        assert_eq!(diagnostic["code"], "ledger_command_conflict");
        let next = diagnostic["next_commands"][0].as_str().unwrap();
        assert_eq!(next, inspection);
        let mut command = terminal_command();
        command.arg("--json");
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
        assert_eq!(result["result"]["contexts"][0]["result"]["team_id"], run);
        assert_eq!(
            result["result"]["contexts"][0]["result"]["team_name"],
            "renamed-team"
        );

        current_pane.set("pane-0");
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
                "fixture-team",
                "--name",
                "unused-name",
                "--command-id",
                "uncommitted-rename",
            ],
        ] {
            let rejected = invoke(args).await.unwrap();
            assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(diagnostic["code"], "team_target_id_required");
            assert_eq!(diagnostic["retry_safe"], false);
            assert_eq!(diagnostic["next_commands"][0], "azami member show");
        }
        assert_eq!(before_a, ledger.read_run_events(&original).await.unwrap());
        assert_eq!(
            before_b,
            ledger.read_run_events(&replacement).await.unwrap()
        );

        current_pane.set("pane-2");
        let ended = invoke(&["team", "close", run, "--command-id", "end-fixture"])
            .await
            .unwrap();
        assert!(ended.status.success(), "{ended:?}");
        assert!(String::from_utf8_lossy(&ended.stdout).contains("end-fixture"));
        let final_status = status(&["--lang", "ja"], run).await.unwrap();
        assert!(final_status.status.success(), "{final_status:?}");
        let final_status = String::from_utf8(final_status.stdout).unwrap();
        assert!(!final_status.contains(run), "{final_status}");
        assert!(final_status.contains("終了済み"), "{final_status}");
        assert!(final_status.contains("renamed-team"), "{final_status}");
        let final_json = status(&["--json"], run).await.unwrap();
        assert!(final_json.status.success(), "{final_json:?}");
        let final_json: serde_json::Value = serde_json::from_slice(&final_json.stdout).unwrap();
        assert_eq!(
            final_json["result"]["contexts"][0]["result"]["team_id"],
            run
        );
        assert_eq!(
            before_b,
            ledger.read_run_events(&replacement).await.unwrap()
        );
        let finalized_events = ledger.read_run_events(&original).await.unwrap();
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
        assert_eq!(error["code"], "seat_binding_changed");
        // Ended status does not grant access to the mutation route, even for an
        // already recorded rename. The live retry is asserted above.
        let replay = invoke(&explicit_rename).await.unwrap();
        assert!(!replay.status.success(), "{replay:?}");
        let error: serde_json::Value = serde_json::from_slice(&replay.stderr).unwrap();
        assert_eq!(error["code"], "seat_binding_changed");

        let finalized = azami_formation::Run::replay(
            &finalized_events
                .iter()
                .map(|row| row.entry.event.clone())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(finalized.is_ended());
        assert!(!finalized.has_late_delivery_receipts());

        // Neither the implicit context nor name lookup includes ended Teams.
        for args in [
            &["team", "show"][..],
            &["team", "show", "renamed-team"][..],
            &["team", "list"][..],
        ] {
            let response = invoke(args).await.unwrap();
            assert!(
                !String::from_utf8_lossy(&response.stdout).contains(run),
                "{response:?}"
            );
        }
        let missing_status = async || {
            let response = status(&["--json"], run).await.unwrap();
            assert_eq!(response.status.code(), Some(5), "{response:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&response.stderr).unwrap();
            assert_eq!(diagnostic["code"], "team_not_found", "{diagnostic}");
        };

        current_pane.set("pane-1");
        missing_status().await; // The final tester is not the final coordinator.

        let pane = |id: &str, session| ObservedPane {
            pane_id: id.into(),
            session: ObservedSession {
                session_id: session,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let publish = async |observer: &azami_client::ConnectedWorker, sequence, panes| {
            assert_eq!(
                observer
                    .report_observations(
                        sequence,
                        WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                            panes,
                            ..Default::default()
                        }))
                    )
                    .await
                    .unwrap(),
                WorkerObservationOutcome::Accepted
            );
        };
        current_pane.set("pane-2");
        publish(
            &worker,
            2,
            vec![pane(
                "pane-2",
                r#"["fixture","codex","session-replacement"]"#.into(),
            )],
        )
        .await;
        changed_session.store(true, std::sync::atomic::Ordering::Release);
        missing_status().await; // The same pane now has a different conversation.

        changed_session.store(false, std::sync::atomic::Ordering::Release);
        let other_observer = other_worker
            .connect_observing_worker(report())
            .await
            .unwrap();
        publish(&other_observer, 1, vec![pane("pane-2", session(2))]).await;
        let target = azami_config::CredentialTarget::new(
            &fixture.origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        azami_config::CredentialStore::new(
            Some(fixture.directory.0.join("data/azami/credentials")),
            azami_config::OsKeyring,
        )
        .save_enrollment(&target, Ok(other_enrollment.credential))
        .unwrap();
        missing_status().await; // The pane and session spellings match on a different registered Node.
        assert_eq!(
            ledger.read_run_events(&original).await.unwrap(),
            finalized_events
        );
        terminal_listener.abort();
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
    #[test]
    #[cfg(feature = "bundled-herdr")]
    fn task_create_retry_keeps_recorded_id_if_reoffer_reservation_fails() {
        run_member_report_fixture(async || {
            member_report_contract(
                ServerFixture::new("reoffer"),
                Addition::ReofferFailure,
                None,
            )
            .await;
        });
    }

    #[cfg(unix)]
    #[test]
    #[cfg(feature = "bundled-herdr")]
    fn unscoped_create_reconciliation_requires_the_original_delivery() {
        run_member_report_fixture(async || {
            member_report_contract(
                ServerFixture::new("create-reconciliation"),
                Addition::ReconcileCreate,
                None,
            )
            .await;
        });
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
    fn postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes() {
        run_member_report_fixture(async || {
            // The output-recovery check compares snapshots of the entire Team directory.
            let database = azami_storage::PostgresDatabase::create().await.unwrap();
            let database_url = database.url();
            assert_eq!(
                azami_storage::Backend::from_url(database_url).unwrap(),
                azami_storage::Backend::Postgres
            );
            member_report_contract(
                ServerFixture::with_database_url("postgres-member-commands", Some(database_url)),
                Addition::Vacant,
                None,
            )
            .await;
        });
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
    fn postgres_member_cli_round_trip_budget() {
        run_member_report_fixture(async || {
            if std::env::var_os("AZAMI_OPEN_WAIT_COST").is_some() {
                let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL")
                    .expect("the timing experiment needs a disposable database URL");
                postgres_member_cli_round_trip_fixture(&url, 0, false).await;
                return;
            }
            for (additional_teams, keep_active) in [(0, false), (9, false), (2, true)] {
                let database = azami_storage::PostgresDatabase::create().await.unwrap();
                postgres_member_cli_round_trip_fixture(
                    database.url(),
                    additional_teams,
                    keep_active,
                )
                .await;
            }
        });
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
            .map(|count| count.entry.connection_binds + count.body.connection_binds)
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
        entry: SqlPhaseCounts,
        body: SqlPhaseCounts,
    }

    #[cfg(unix)]
    #[derive(Default)]
    struct SqlPhaseCounts {
        statements: usize,
        history_ranges: usize,
        nonempty_history_ranges: usize,
        largest_history_range: u64,
        direct_report_inserts: usize,
        connection_binds: usize,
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
                entry: SqlPhaseCounts::default(),
                body: SqlPhaseCounts::default(),
            });
        }

        fn check(&self, keep_active: bool, warm_task_write: bool) {
            let counts = self.0.lock().unwrap();
            let mut budgets = vec![
                // Prepare's optional history range is counted separately.
                ("task create", 18, 2),
                // A warm Prepare needs 5 exchanges. Execute needs 12, including
                // the direct Report insert and one reusable admission history read.
                ("task write", 13, 2),
                // A named Team resolves its visible sequence before reading the new Result.
                // The history suffix is counted separately.
                ("task read", 8, 3),
                ("task list", 5, 2),
                ("member show", 7, 3),
                ("team show", 5, 2),
                ("task wait", 10, 4),
            ];
            if keep_active {
                // Name lookup and any indexed history ranges are checked separately.
                budgets[4] = ("member show", 11, 5);
                budgets.push(("task wait with continuation", 12, 5));
                budgets.extend([
                    ("wait one empty", 7, 3),
                    ("wait one Result", 10, 4),
                    ("wait eight empty", 7, 3),
                    ("wait eight, last Result", 10, 4),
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
                // A new pooled connection adds one bind to whichever phase opens it.
                let connection_binds = count.entry.connection_binds + count.body.connection_binds;
                let actual_statements =
                    count.entry.statements + count.body.statements - connection_binds;
                let actual_commits = count.entry.commits + count.body.commits;
                eprintln!(
                    "{command}: {entry} entry + {body} body; BEGIN/statement/COMMIT = [{actual_commits}, {actual_statements}, {actual_commits}]"
                );
                assert_eq!(
                    entry + body,
                    actual_statements + connection_binds + 2 * actual_commits
                );
                let name_lookups = usize::from(matches!(command, "member show" | "team show"));
                assert_eq!(count.worker_name_lookups, name_lookups, "{command}");
                // Team status reads notice evidence in the same authorized snapshot.
                let notice_reads = usize::from(matches!(command, "team show"));
                assert_eq!(count.window_notice_reads, notice_reads, "{command}");
                let warms_history = matches!(command, "task create" | "task write" | "task read");
                let history_refreshes = if warms_history {
                    // Prepare reads the named Team suffix only when it is missing from cache.
                    let prepare = count.entry.history_ranges;
                    assert!(prepare <= 1, "{command}: Prepare ranges");
                    assert_eq!(prepare, count.entry.nonempty_history_ranges, "{command}");
                    eprintln!("{command}: {prepare} Prepare history ranges");
                    if command == "task write" {
                        // Execute reuses its admission history, and records the direct Report.
                        assert_eq!(count.body.history_ranges, 1, "{command}");
                        assert_eq!(count.body.direct_report_inserts, 1, "{command}");
                        if warm_task_write {
                            assert_eq!(prepare, 0, "{command}: warmed Prepare");
                        }
                        assert_eq!(
                            entry - count.entry.connection_binds,
                            5 + prepare,
                            "{command}"
                        );
                        assert_eq!(body - count.body.connection_binds, 12, "{command}");
                    }
                    prepare
                } else if keep_active && command == "member show" {
                    // The measured Team is already warm. Prepare can read the
                    // three initial Events of each of the two other active Teams.
                    let prepare = count.entry.history_ranges;
                    let execute = count.body.history_ranges;
                    assert_eq!(
                        prepare, count.entry.nonempty_history_ranges,
                        "{command}: Prepare"
                    );
                    assert!(prepare <= 2, "{command}: Prepare ranges");
                    assert!(
                        count.entry.largest_history_range <= 3,
                        "{command}: Prepare rows"
                    );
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
                if fields.window_notice_read {
                    command.window_notice_reads += 1;
                }
                let counts = if request_entry || member_auth {
                    &mut command.entry
                } else {
                    &mut command.body
                };
                if fields.connection_bind {
                    counts.connection_binds += 1;
                }
                if fields.history_range {
                    counts.history_ranges += 1;
                    counts.largest_history_range = counts.largest_history_range.max(fields.rows);
                    if fields.rows > 0 {
                        counts.nonempty_history_ranges += 1;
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
    #[test]
    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
    fn postgres_coordinator_retries_role_additions() {
        run_member_report_fixture(async || {
            let database = azami_storage::PostgresDatabase::create().await.unwrap();
            let database_url = database.url();
            member_report_contract(
                ServerFixture::with_database_url("postgres-stage-b-roles", Some(database_url)),
                Addition::New,
                None,
            )
            .await;
        });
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
        CloseRecovery,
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
                agent_label: "claude-code".into(),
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
                    alternate_target_id: None,
                    kind: azami_plugin::worker::TargetKind::Adapter,
                    target: azami_plugin::TargetId(format!("{name}-pane")),
                    label: Some(name.into()),
                    window_id: None,
                    workspace_id: None,
                    session: Some(azami_plugin::SessionObservation {
                        ended_predecessor: None,
                        window_rebind_verified: false,
                        id: Self::session(name),
                        agent_label: Some("claude-code".into()),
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

    #[cfg(all(unix, feature = "bundled-herdr"))]
    #[test]
    fn coordinator_recovers_the_original_team_close_after_losing_the_reply() {
        run_member_report_fixture(async || {
            member_report_contract(
                ServerFixture::new("coordinator-close-recovery"),
                Addition::CloseRecovery,
                None,
            )
            .await;
        });
    }

    #[cfg(unix)]
    fn member_report_contract(
        fixture: ServerFixture,
        addition: Addition,
        previous_cli: Option<&std::path::Path>,
    ) -> std::pin::Pin<Box<impl Future<Output = ()> + '_>> {
        // Keep the large fixture off the test thread's stack during unwinding.
        Box::pin(run_member_report_contract(fixture, addition, previous_cli))
    }

    #[cfg(unix)]
    async fn run_member_report_contract(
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
        let server = fixture.start_without_saved_operator().await;
        let enrollment = super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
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
                .filter(|name| {
                    addition != Addition::Messages || !["work-a", "work-b"].contains(name)
                })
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
        #[cfg(feature = "bundled-herdr")]
        let _member_terminal =
            crate::publish_fixture_terminal(&fixture.directory.0.join("xdg"), &socket);
        let write_member_config = |source: &str| {
            fixture.directory.write(
                "xdg/azami/config.toml",
                &format!("{source}\n[plugins.herdr.worker]\nenabled = true\n"),
            );
        };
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
        let snapshot_unavailable = Arc::new(AtomicBool::new(false));
        let fixture_unavailable = Arc::clone(&snapshot_unavailable);
        let replacement_active = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let fixture_replacement = Arc::clone(&replacement_active);
        let herdr = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let snapshot_replies = Arc::clone(&fixture_replies);
                let snapshot_unavailable = Arc::clone(&fixture_unavailable);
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
                        if snapshot_unavailable.load(Ordering::SeqCst)
                            || matches!(reply, Some(SnapshotReply::Unavailable))
                        {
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

        #[cfg(feature = "bundled-herdr")]
        {
            use azami_worker::target_resolution::{self, Request};
            let receipt =
                azami_worker::hook_receipts::socket_path_for_runtime(Some(socket_directory.path()))
                    .unwrap();
            // Keep the fixture's window metadata lookup out of the scripted
            // sequence that pauses the Member's session verification.
            target_resolution::call(&receipt, &Request { sources: vec![] })
                .await
                .unwrap();
        }

        let invoke_with_format =
            |pane: &str, prefix: &[&str], args: &[&str], body: Option<&str>| {
                let mut command = fixture.directory.azami();
                if addition == Addition::Messages && ["work-a-pane", "work-b-pane"].contains(&pane)
                {
                    command.env("XDG_DATA_HOME", &recipient_data);
                }
                command
                    .env("HERDR_PANE_ID", pane)
                    .env("XDG_RUNTIME_DIR", socket_directory.path())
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
                .env("XDG_RUNTIME_DIR", socket_directory.path())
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
                    .env("XDG_RUNTIME_DIR", socket_directory.path())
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
        let seed = async |client: &Client, command: &str, seats: [(&str, &str, &str); 2]| {
            let (_, _, label) = seats[0];
            let pane = format!("{label}-pane");
            let session = format!(r#"["fixture","codex","{label}-session"]"#);
            let source = azami_cli::enrolled_create_source(
                (&pane, &session),
                &(command, &definition, seats),
            )
            .unwrap();
            let view = azami_cli::read_enrolled_panes(client, &source)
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
            client
                .start_run(azami_client::StartRunRequest {
                    command_id: command.into(),
                    team_name: command.into(),
                    formation_toml: definition.clone(),
                    initial_seats,
                    worker_create: source.into(),
                    ..Default::default()
                })
                .await
                .unwrap()
        };
        if addition == Addition::CloseRecovery {
            let team = seed(
                &worker_client,
                "member-close-recovery",
                [("lead", "leader", "lead"), ("review", "reviewer", "review")],
            )
            .await
            .run_id;
            let proxy =
                response_loss::Proxy::preserving_backend_origin(fixture.listeners.api_address())
                    .await;
            let target = azami_config::CredentialTarget::new(
                &proxy.origin,
                azami_config::CredentialScope::Worker,
            )
            .unwrap();
            azami_config::CredentialStore::new(
                Some(fixture.directory.0.join("data/azami/credentials")),
                azami_config::OsKeyring,
            )
            .save_enrollment(&target, Ok(enrollment.credential))
            .unwrap();
            azami_config::save_worker_origin(
                &fixture.directory.0.join("xdg/azami/worker-origin"),
                &proxy.origin,
            )
            .unwrap();
            write_member_config("version = 1\n[client]\nunary_deadline_ms = 1200\n");
            let close_args = ["team", "close", &team, "--command-id", "member-close"];
            let status = invoke_seated("lead-pane", &["team", "show", &team])
                .await
                .unwrap();
            assert!(status.status.success(), "{status:?}");
            let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
            assert_eq!(
                status["result"]["contexts"][0]["result"]["ended"], false,
                "{status}"
            );
            let dropped =
                proxy.drop_next("POST /azami.v1.WorkerService/ExecuteFormationEntry ".into());
            let close = invoke_seated("lead-pane", &close_args).await.unwrap();
            assert_eq!(close.status.code(), Some(9), "{close:?}");
            let response = timeout(Duration::from_secs(2), dropped)
                .await
                .unwrap()
                .unwrap();
            assert!(response.contains("200"), "{response}");
            let error: serde_json::Value = serde_json::from_slice(&close.stderr).unwrap();
            assert_eq!(error["code"], "client_outcome_unknown");
            assert_eq!(error["retry_safe"], false);
            assert_eq!(
                error["next_commands"][0],
                format!("azami team show '{team}'")
            );
            assert_eq!(
                error["retry_same_command"],
                format!("azami team close '{team}' --command-id='member-close'")
            );
            let storage = azami_storage::Storage::connect(&fixture.database_url)
                .await
                .unwrap();
            let run_id = azami_formation::RunId(team.clone());
            let recorded = storage.read_run_events(&run_id).await.unwrap();
            let inspected = invoke_seated("lead-pane", &close_args).await.unwrap();
            assert!(inspected.status.success(), "{inspected:?}");
            let status: serde_json::Value = serde_json::from_slice(&inspected.stdout).unwrap();
            assert_eq!(status["result"]["closure_notice_status"], "replayed");
            assert_eq!(status["result"]["team_id"], team);
            assert_eq!(status["result"]["command_id"], "member-close");
            assert_eq!(
                recorded
                    .iter()
                    .filter(|row| {
                        row.entry.event.transition == azami_formation::RunTransition::End
                    })
                    .count(),
                1
            );
            assert_only_existing_notice_progress(
                &recorded,
                &storage.read_run_events(&run_id).await.unwrap(),
            );
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        seed(
            &worker_client,
            "member-cli",
            [("lead", "leader", "lead"), ("review", "reviewer", "review")],
        )
        .await;
        let run = "run:member-cli";
        if addition == Addition::Messages {
            let args = ["member", "list", run];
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
            let foreign = invoke("review-pane", &["member", "list", "run:other"], None)
                .await
                .unwrap();
            assert!(!foreign.status.success(), "{foreign:?}");
            assert!(foreign.stdout.is_empty(), "{foreign:?}");
            let missing = ["message", "write", "member", "--team", run, "missing-peer"];
            let next = format!("azami member list '{run}'");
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
            let recipient =
                super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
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
                &recipient_client,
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
            let foreign = super::fixture_operator::seed_retained_team_for_operator(
                &fixture.database_url,
                azami_client::StartRunRequest {
                    command_id: "foreign-message-team".into(),
                    team_name: "foreign-message-team".into(),
                    formation_toml: definition.clone(),
                    initial_seats: vec![azami_client::SeatAdd {
                        role_id: "lead".into(),
                        member_id: "foreign-lead".into(),
                        target: azami_client::SeatTarget {
                            node_id: recipient.node_id.clone(),
                            pane_id: "foreign-pane".into(),
                            session_id: MessageFixtureHost::session("foreign").0,
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                "another-operator",
            )
            .await;
            start_count("team list");
            let listed = invoke_seated("lead-pane", &["team", "list"]).await.unwrap();
            assert!(listed.status.success(), "{listed:?}");
            print_count();
            let listed = String::from_utf8_lossy(&listed.stdout);
            assert!(listed.contains(target), "{listed}");
            assert!(!listed.contains(&foreign.0), "{listed}");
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
                sent.contains("azami team show 'run:message-target'"),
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
            let sent_reference = lookup_line
                .strip_prefix("azami message write --team='member-cli' -c '")
                .and_then(|command| command.strip_suffix("' </dev/null"))
                .expect("successful send prints a short lookup scoped to the sender");
            let lookup_reference = azami_formation::ShortReference::parse(sent_reference).unwrap();
            println!("send ({language_flag}): {}", sent.trim());
            let lookup_args = [
                "message",
                "write",
                "--team",
                "member-cli",
                "--command-id",
                sent_reference,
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
                let sender_label = if language_flag == "ja" {
                    "送信元"
                } else {
                    "From"
                };
                assert_eq!(
                    text,
                    format!("{sender_label} run:member-cli / leader\n{PRIVATE_TEXT}\n")
                );
                assert_eq!(
                    short["result"]["messages"][0]["message_id"],
                    message.message_id
                );
                assert_eq!(short["result"]["messages"][0]["recipient_team_id"], target);
                let has_sender = |line: &str| line.contains("member-cli/leader");
                assert!(
                    rendered.lines().any(has_sender),
                    "notice must identify the original sender: {rendered}"
                );
                println!(
                    "notice ({language_flag}): {}",
                    rendered
                        .lines()
                        .filter(|line| has_sender(line)
                            || *line == PRIVATE_TEXT
                            || line.starts_with("[azami-delivery:"))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                println!("read ({language_flag}): {}", text.trim());
                let command = message.message_id.strip_prefix("message:").unwrap();
                assert_eq!(
                    azami_formation::ShortReference::from_message_id(&message.message_id),
                    Some(lookup_reference)
                );
                let mut lookup = fixture.directory.azami();
                lookup
                    .env("HERDR_PANE_ID", "lead-pane")
                    .env("XDG_RUNTIME_DIR", socket_directory.path())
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
                    .env("XDG_RUNTIME_DIR", socket_directory.path())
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
                let body = "Explicit maintenance Message fixture".repeat(100);
                for args in [
                    &["message", "write", "--all", "--team", run][..],
                    &["message", "write", "--all", "--operator"][..],
                ] {
                    let denied = invoke("lead-pane", args, Some(&body)).await.unwrap();
                    assert_eq!(denied.status.code(), Some(2), "{denied:?}");
                    let failure: serde_json::Value =
                        serde_json::from_slice(&denied.stderr).unwrap();
                    assert_eq!(failure["code"], "invalid_arguments");
                }
                let receipt = hold_receipt();
                let sent = invoke(
                    "lead-pane",
                    &["message", "write", "message-target", "--team", run],
                    Some(&body),
                )
                .await
                .unwrap();
                assert!(sent.status.success(), "{sent:?}");
                let result: serde_json::Value = serde_json::from_slice(&sent.stdout).unwrap();
                let command = result["result"]["command_id"].as_str().unwrap();
                let message_id = result["result"]["message_id"].as_str().unwrap();
                let (_, offer) = timeout(Duration::from_secs(8), observed.recv())
                    .await
                    .expect("explicit Message reaches target Worker")
                    .unwrap();
                assert_eq!((&*offer.run_id, &*offer.member_id), (target, "target-lead"));
                let message = offer.message.as_option().unwrap();
                assert_eq!(message.message_id, message_id);
                assert!(!message.announcement && !message.operator_sender);
                let (mut peer, _) = timeout(Duration::from_secs(5), listener.accept())
                    .await
                    .expect("explicit Message reaches the native Claude socket")
                    .unwrap();
                let mut notice = Vec::new();
                timeout(Duration::from_secs(5), peer.read_to_end(&mut notice))
                    .await
                    .unwrap()
                    .unwrap();
                let native: serde_json::Value = serde_json::from_slice(&notice).unwrap();
                assert_eq!(native["session_id"], MessageFixtureHost::NATIVE_ID);
                assert!(
                    native["message"]["content"]
                        .as_str()
                        .unwrap()
                        .contains(&body)
                );
                let mail = invoke_seated(
                    "work-a-pane",
                    &["message", "read", message_id, "--team", target],
                )
                .await
                .unwrap();
                assert!(mail.status.success(), "{mail:?}");
                let mail: serde_json::Value = serde_json::from_slice(&mail.stdout).unwrap();
                assert_eq!(mail["result"]["messages"][0]["body"], body);
                let reference = azami_formation::ShortReference::from_message_id(message_id)
                    .unwrap()
                    .to_string();
                let lookup = ["message", "write", "-c", &reference, "--team", run];
                let pending = invoke("lead-pane", &lookup, None).await.unwrap();
                assert!(pending.status.success(), "{pending:?}");
                let pending: serde_json::Value = serde_json::from_slice(&pending.stdout).unwrap();
                assert_eq!(pending["result"]["command_id"], command);
                assert_eq!(pending["result"]["notice_state"], "input_unknown");
                finish_receipt(receipt).await;
                let received = invoke("lead-pane", &lookup, None).await.unwrap();
                assert!(received.status.success(), "{received:?}");
                let received: serde_json::Value = serde_json::from_slice(&received.stdout).unwrap();
                assert_eq!(received["result"]["notice_state"], "received");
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
            assert_eq!(reservations.len(), 3);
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
                .env("XDG_RUNTIME_DIR", socket_directory.path())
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
                .env("XDG_RUNTIME_DIR", socket_directory.path())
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
            let custom_id = format!("member-{}", "a".repeat(63));
            let hint_team = "run:recipient-hints";
            seed(
                &worker_client,
                "recipient-hints",
                [
                    ("lead", &custom_id, "work-c"),
                    ("review", "reviewer", "work-d"),
                ],
            )
            .await;
            let before_hints = count_events(hint_team, false).await;
            let mut diagnostics = Vec::new();
            for (destination, code, exit) in [
                ("lead", "message_cross_team_coordinator_required", 5),
                (long_id.as_str(), "invalid_arguments", 2),
            ] {
                let rejected = invoke(
                    "work-d-pane",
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
                        "azami message write coordinator --team='{hint_team}'"
                    )],
                    ["azami message write --help"]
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
            let existing = format!("id={custom_id}");
            let body = "Exact recipient with a custom 63-digit Member ID";
            let accepted = invoke(
                "work-d-pane",
                &["message", "write", "member", &existing, "--team", hint_team],
                Some(body),
            )
            .await
            .unwrap();
            assert!(accepted.status.success(), "{accepted:?}");
            let receipt: serde_json::Value = serde_json::from_slice(&accepted.stdout).unwrap();
            assert_eq!(receipt["result"]["recipient_member_id"], custom_id);
            let received = invoke(
                "work-c-pane",
                &["message", "read", "--team", hint_team],
                None,
            )
            .await
            .unwrap();
            assert!(received.status.success(), "{received:?}");
            let messages: serde_json::Value = serde_json::from_slice(&received.stdout).unwrap();
            assert_eq!(messages["result"]["messages"][0]["body"], body);

            let missing_id = format!("id=member-{}", "b".repeat(63));
            let args = [
                "message",
                "write",
                "member",
                &missing_id,
                "--team",
                hint_team,
            ];
            let rejected = invoke("work-d-pane", &args, Some("No such recipient"))
                .await
                .unwrap();
            assert_eq!(rejected.status.code(), Some(5), "{rejected:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(diagnostic["code"], "message_destination_unavailable");
            assert_eq!(diagnostic["exit_code"], 5);
            assert_eq!(diagnostic["retry_safe"], false);
            assert_eq!(
                diagnostic["next_commands"],
                serde_json::json!([format!("azami member list --team='{hint_team}'")])
            );
            let message = diagnostic["message"].as_str().unwrap();
            assert!(
                message.contains("63 digits") && message.contains("64 digits"),
                "missing digit-count advice: {message}"
            );
            let localized = invoke_with_format(
                "work-d-pane",
                &["--lang", "ja"],
                &args,
                Some("No such recipient"),
            )
            .await
            .unwrap();
            assert_eq!(localized.status.code(), Some(5), "{localized:?}");
            let localized = String::from_utf8(localized.stderr).unwrap();
            assert!(localized.contains("member- の後が 63 桁"), "{localized}");
            assert!(localized.contains("64 桁"), "{localized}");

            for other in [
                format!("id=member-{}", "b".repeat(64)),
                "id=member-01234567".into(),
                "id=ABcd0123".into(),
                "id=member-4a0d227e-2b3c-4ec9-a43e-79dd66e7db8f".into(),
                "id=member-xyz".into(),
                missing_id.trim_start_matches("id=").into(),
            ] {
                let output = invoke(
                    "work-d-pane",
                    &["message", "write", "member", &other, "--team", hint_team],
                    Some("No such recipient"),
                )
                .await
                .unwrap();
                assert_eq!(output.status.code(), Some(5), "{output:?}");
                let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
                assert_eq!(failure["code"], "message_destination_unavailable");
                assert!(!failure["message"].as_str().unwrap().contains("digits"));
            }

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
                    "reviewer",
                    "--summary",
                    "Read the fixture",
                    "--acceptance",
                    "Give the fixture result",
                    "--command-id",
                    command,
                ]
            };
            let lookup = |command| ["task", "create", "--command-id", command];
            let before = history().await;
            let incomplete = invoke("lead-pane", &lookup("issue-only"), None)
                .await
                .unwrap();
            assert!(!incomplete.status.success(), "{incomplete:?}");
            let error: serde_json::Value = serde_json::from_slice(&incomplete.stderr).unwrap();
            assert_eq!(error["code"], "client_outcome_unknown", "{error}");
            assert_eq!(history().await, before);

            let missing_args = ["task", "create", "-c", "unrecorded-task"];
            let missing = invoke("lead-pane", &missing_args, None).await.unwrap();
            assert_eq!(missing.status.code(), Some(9), "{missing:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&missing.stderr).unwrap();
            assert_eq!(diagnostic["code"], "client_outcome_unknown", "{diagnostic}");
            assert_eq!(diagnostic["retry_safe"], false);
            assert_eq!(
                diagnostic["next_commands"],
                serde_json::json!([format!(
                    "azami task create --command-id={}",
                    azami_cli::quote_shell_word("unrecorded-task")
                )])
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
            let reconciled = invoke("lead-pane", &lookup("with-delivery"), None)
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
            let ledger = azami_storage::Storage::connect(&fixture.database_url)
                .await
                .unwrap();
            let team = azami_formation::RunId(run.into());
            let history = async || ledger.read_run_events(&team).await.unwrap();
            let mut offers = worker.subscribe_deliveries().await.unwrap();
            let create = |summary, acceptance| {
                [
                    "task",
                    "create",
                    "reviewer",
                    "--summary",
                    summary,
                    "--acceptance",
                    acceptance,
                    "--command-id",
                    "reused-task",
                ]
            };
            let original = create("Read the original fixture", "Return the original result");
            let changed = create("Read a different fixture", "Return a different result");
            let created = invoke("lead-pane", &original, None).await.unwrap();
            assert!(created.status.success(), "{created:?}");
            timeout(Duration::from_secs(2), async {
                loop {
                    let offer = offers.receive().await.unwrap().unwrap();
                    if offer.delivery_id == "delivery:reused-task" {
                        assert_eq!(offer.assignment_id, "task:reused-task");
                        break;
                    }
                }
            })
            .await
            .expect("the original Task reaches the recipient's subscription");

            for closed in [false, true] {
                if closed {
                    let report = invoke(
                        "review-pane",
                        &[
                            "task",
                            "write",
                            "task:reused-task",
                            "--team",
                            run,
                            "--kind",
                            "result",
                        ],
                        Some("The original result"),
                    )
                    .await
                    .unwrap();
                    assert!(report.status.success(), "{report:?}");
                    let close = invoke(
                        "lead-pane",
                        &["task", "close", "task:reused-task", "--team", run],
                        None,
                    )
                    .await
                    .unwrap();
                    assert!(close.status.success(), "{close:?}");
                }
                let before = history().await;
                let conflict = invoke("lead-pane", &changed, None).await.unwrap();
                assert_eq!(
                    conflict.status.code(),
                    Some(5),
                    "closed={closed}: {conflict:?}"
                );
                assert!(conflict.stdout.is_empty(), "{conflict:?}");
                let error: serde_json::Value = serde_json::from_slice(&conflict.stderr).unwrap();
                assert_eq!(error["code"], "ledger_command_conflict", "{error}");
                assert_eq!(error["retry_safe"], false, "{error}");
                assert!(error["next_commands"][0].is_string(), "{error}");
                assert_eq!(history().await, before, "closed={closed}");
                let unexpected_offer = timeout(Duration::from_millis(100), async {
                    loop {
                        let offer = offers.receive().await.unwrap().unwrap();
                        if offer.delivery_id == "delivery:reused-task" {
                            break offer;
                        }
                    }
                })
                .await;
                assert!(
                    unexpected_offer.is_err(),
                    "closed={closed}: {unexpected_offer:?}"
                );
                eprintln!("closed={closed}, conflict={error}, ledger unchanged, no Task offer");
                let retry = invoke("lead-pane", &original, None).await.unwrap();
                assert!(retry.status.success(), "closed={closed}: {retry:?}");
                let result: serde_json::Value = serde_json::from_slice(&retry.stdout).unwrap();
                assert_eq!(result["result"]["task_id"], "task:reused-task");
            }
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
            let storage = Arc::new(
                azami_storage::Storage::connect(&fixture.database_url)
                    .await
                    .unwrap(),
            );
            let lifecycle = azami_application::RunLifecycle::new(storage);
            let source = lifecycle
                .load_run(&azami_formation::RunId(run.into()))
                .await
                .unwrap()
                .unwrap();
            let operator_id = source.operator_id().unwrap().to_owned();
            let role = source.start_facts().definition.coordinator.clone();
            let member = source.occupant(&role).unwrap().clone();
            let binding = source.seat_binding(&member).unwrap().clone();
            let actor = azami_formation::SeatingActor::Member {
                role: role.clone(),
                member: member.clone(),
                session_id: binding.session_id.clone(),
            };
            for index in 0..additional_teams {
                let start_id = format!("additional-fixture-{index}");
                let team = azami_formation::RunId(format!("run:{start_id}"));
                let seats = source
                    .effective_roles()
                    .filter_map(|role| {
                        let member = source.occupant(&role.id)?.clone();
                        let binding = source.seat_binding(&member)?.clone();
                        Some(azami_formation::SeatingChange::Add {
                            role: role.id.clone(),
                            member,
                            binding,
                        })
                    })
                    .collect();
                lifecycle
                    .start_named_with_admission(
                        &azami_application::SeatingCommand {
                            run: &team,
                            command_id: &start_id,
                            occurred_at: 1,
                            actor: &actor,
                        },
                        azami_application::InitialSeating {
                            start: source.start_facts().clone(),
                            operator_id: operator_id.clone(),
                            communication_tag: None,
                            source_run: Some(source.id().clone()),
                            seats,
                        },
                        azami_formation::TeamName::parse(&start_id).unwrap(),
                        None,
                        azami_storage::SeatingAdmission::new(|_| true),
                    )
                    .await
                    .unwrap();
                if !keep_active {
                    lifecycle
                        .end_with_entry(
                            &azami_application::RunCommand {
                                run: &team,
                                command_id: &format!("close-fixture-{index}"),
                                occurred_at: 2,
                            },
                            &azami_application::RunPrincipal {
                                run: team.clone(),
                                role: role.clone(),
                                member: member.clone(),
                                binding: binding.clone(),
                                placement_event: None,
                            },
                            None,
                            None,
                        )
                        .await
                        .unwrap();
                }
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
                        "--team",
                        run,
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
                    &["task", "create", "--command-id", "missing-create-command"],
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
            let commands: [(&str, &str, &[&str], Option<&str>); 7] = [
                (
                    "task create",
                    "lead-pane",
                    &[
                        "task",
                        "create",
                        "--team",
                        "member-cli",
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
                    &["task", "read", "--team", "member-cli", "task:count-task"],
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
                    &["team", "show", "member-cli"],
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
                    let inspected = invoke("lead-pane", &["team", "show", "member-cli"], None)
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
                    "team show" => run,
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
                            .env("XDG_RUNTIME_DIR", socket_directory.path())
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
        let coordinator_status = async || {
            let output = invoke("lead-pane", &["team", "show", run], None)
                .await
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let status: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            let [context] = status["result"]["contexts"].as_array().unwrap().as_slice() else {
                panic!("expected one Team: {status}");
            };
            assert_eq!(context["actor"]["team_id"], run);
            context.to_string()
        };
        let empty = coordinator_status().await;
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
            &["team", "close", run, "--command-id", "must-not-end"],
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
                value["result"]["contexts"][0]["result"]["targets"]
                    .as_array()
                    .unwrap()
                    .len(),
                6
            );
            assert_eq!(value["result"]["contexts"][0]["actor"]["member_id"], member);
        }
        let member_status = ["team", "show", run];
        // An explicit origin wins even when the saved enrollment points elsewhere.
        fixture
            .directory
            .write("xdg/azami/worker-origin", "https://example.com\n");
        let explicit = invoke("lead-pane", &member_status, None).await.unwrap();
        assert!(explicit.status.success(), "{explicit:?}");

        // With no explicit origin the Member must use the same saved origin as the Worker.
        write_member_config("version = 1\n[client]\nunary_deadline_ms = 1200\n");
        fixture
            .directory
            .write("xdg/azami/worker-origin", &fixture.origin);
        let enrolled = invoke("lead-pane", &member_status, None).await.unwrap();
        assert!(enrolled.status.success(), "{enrolled:?}");

        // The saved credential belongs to the enrolled origin. An explicit
        // selection of a different origin must not silently use that credential.
        write_member_config("version = 1\nserver_url = 'https://example.com'\n");
        let different = invoke("lead-pane", &member_status, None).await.unwrap();
        assert_eq!(different.status.code(), Some(12), "{different:?}");
        write_member_config(&format!(
            "version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 1200\n",
            fixture.origin
        ));
        // Account for the initial observation and the post-preparation recheck.
        snapshot_replies
            .lock()
            .unwrap()
            .extend([SnapshotReply::Reply, SnapshotReply::Reply]);
        let output = invoke("lead-pane", &member_status, None).await.unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(snapshot_replies.lock().unwrap().is_empty());

        let english = "Verifying the Member seat timed out before the binding could be confirmed. Check the current agent session and Worker connection, then run azami member show.";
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
            without_seat[4] = "missing-member";
            *without_seat.last_mut().unwrap() = "missing-target-assignment";
            let denied = invoke("review-pane", &without_seat, None).await.unwrap();
            assert!(!denied.status.success(), "{denied:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&denied.stderr).unwrap();
            assert_eq!(diagnostic["code"], "team_actor_required");
            assert!(!diagnostic["message"].as_str().unwrap().contains(" | "));
            let refused = invoke("lead-pane", &without_seat, None).await.unwrap();
            assert_eq!(refused.status.code(), Some(5), "{refused:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&refused.stderr).unwrap();
            assert_eq!(diagnostic["code"], "message_destination_unavailable");
            assert_eq!(diagnostic["retry_safe"], false);
            assert!(
                diagnostic["message"]
                    .as_str()
                    .unwrap()
                    .contains("Available recipients")
            );
            assert_eq!(
                diagnostic["next_commands"],
                serde_json::json!([format!("azami member list '{run}'")])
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
        use azami_client::formation_entry::{Intent, PrepareFormationEntryRequest};
        let intent = Intent::TaskCreate {
            recipient: "reviewer",
            summary: "Review the change",
            editable_paths: &[],
            acceptance: &["Review recorded".into()],
        };
        let prepare = async |team: &str, command_id: &str| {
            worker_client
                .clone()
                .prepare_formation_entry(PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: team.into(),
                    pane_id: "lead-pane".into(),
                    session_id: r#"["fixture","codex","lead-session"]"#.into(),
                    target_ids: vec!["reviewer".into()],
                    command_id: command_id.into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .await
                .err()
                .expect("the Server must refuse preparation")
        };
        let wrong_team = prepare("run:another-team", "assign-outside-team").await;
        assert!(matches!(
            wrong_team.code(),
            "team_actor_required" | "member_selection_no_match"
        ));
        for command_id in ["invalid\ncommand-id", "invalid\tcommand-id", "  "] {
            assert_eq!(prepare(run, command_id).await.code(), "invalid_arguments");
        }
        let after_rejection = coordinator_status().await;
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
            // Dropping the stream retires its Worker generation. Join the
            // heartbeat first so an in-flight renewal can still complete.
            heartbeat.finish().await;
            worker.heartbeat().await.unwrap();
            drop(offers);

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
                format!("azami team show '{run}'")
            );
            assert_eq!(source_history().await, before_retry);
            replacement
                .heartbeat()
                .await
                .expect("a rejected reoffer must keep the replacement generation");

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
            "Task task:assign-fixture · {}/reviewer\nReport (stdin): azami task write --team='{run}' 'task:assign-fixture' --kind result\nScope and acceptance: azami task list --team='{run}' --json\nFor updates, replace result with progress and keep working in this turn while you can.\nSubmit a Result only when every acceptance criterion is met.\nIf blocked on a reply or signal, or after sending your Result, end your turn. Wait for the reply, signal, or next Task without sleeping or polling.",
            run.trim_start_matches("run:")
        );
        let expected_delivery = format!(
            "{expected_header}\n\nReview the change\n\n[azami-delivery:v1 delivery:assign-fixture {token}]"
        );

        let add_args = [
            "member",
            "add",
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
        if addition == Addition::New {
            assert!(
                source_history()
                    .await
                    .iter()
                    .all(|event| { event.entry.command_id.as_deref() != Some("add-four") }),
                "the ordinary Member's first use of add-four must write no Event"
            );
        }
        assert!(
            !denied_add.status.success() && denied_add.stdout.is_empty(),
            "{denied_add:?}"
        );
        let before_add: serde_json::Value =
            serde_json::from_str(&coordinator_status().await).unwrap();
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
            let recorded_intent = legacy["intent"].as_str().unwrap().as_bytes();
            let intent = Intent::MemberSeating(recorded_intent);
            let prepared = worker_client
                .clone()
                .prepare_formation_entry(PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: run.into(),
                    pane_id: "lead-pane".into(),
                    session_id: r#"["fixture","codex","lead-session"]"#.into(),
                    command_id: "add-four".into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .await
                .unwrap()
                .unwrap();
            let result = prepared
                .execute_task_completion(
                    azami_client::ApplySeatingPlanRequest {
                        command_id: "add-four".into(),
                        run_id: run.into(),
                        changes,
                        seating_plan_revision: view.seating.seating_plan_revision.clone(),
                        seating_intent: Some(recorded_intent.to_vec()),
                        ..Default::default()
                    }
                    .into(),
                )
                .await
                .unwrap();
            assert!(matches!(
                result,
                azami_client::formation_entry::execute_formation_entry_response::Result::AppliedSeating(_)
            ));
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
        let after_add: serde_json::Value =
            serde_json::from_str(&coordinator_status().await).unwrap();
        assert_eq!(after_add["result"]["seated_roles"], 6);
        if addition == Addition::New {
            assert_eq!(
                after_add["result"]["added_role_ids"],
                serde_json::json!(["helper-1", "helper-2", "helper-3", "helper-4"])
            );
            if let Some(executable) = previous_cli {
                let status =
                    read_from_previous_cli(executable, "lead-pane", &["team", "show", run]).await;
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
                "helper-1@work-a",
                "--command-id",
                "add-four",
            ];
            let conflict = invoke_seated("lead-pane", &other_mode).await.unwrap();
            assert_eq!(conflict.status.code(), Some(5));
            assert!(String::from_utf8_lossy(&conflict.stderr).contains("ledger_command_conflict"));
            let denied_replay = invoke_seated("review-pane", add_args).await.unwrap();
            assert!(!denied_replay.status.success() && denied_replay.stdout.is_empty());
        }

        if matches!(addition, Addition::New | Addition::Vacant) {
            let events = source_history().await;
            let recipients: Vec<_> = events
                .iter()
                .filter_map(|row| match &row.entry.event.transition {
                    azami_formation::RunTransition::RegisterMessageNotice {
                        member,
                        delivery,
                        ..
                    } if delivery.0.starts_with("delivery:message:formation-notice:") => {
                        Some(member)
                    }
                    _ => None,
                })
                .collect();
            assert!(
                recipients.is_empty(),
                "Direct CLI add queued notices for {recipients:?}"
            );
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
        *changed_add
            .iter_mut()
            .find(|argument| **argument == "helper-1@work-a")
            .unwrap() = "helper-1@other-label";
        let changed = invoke_seated("lead-pane", &changed_add).await.unwrap();
        assert!(!changed.status.success() && changed.stdout.is_empty());
        assert!(String::from_utf8_lossy(&changed.stderr).contains("ledger_command_conflict"));
        let occupied = invoke_seated(
            "lead-pane",
            &[
                "member",
                "add",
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
        let team_show = format!("azami team show '{run}'");
        assert_eq!(occupied["next_commands"], serde_json::json!([team_show]));
        let unknown = invoke_seated("lead-pane", &["member", "add", "missing-role@work-a"])
            .await
            .unwrap();
        assert_eq!(unknown.status.code(), Some(2), "{unknown:?}");
        let unknown: serde_json::Value = serde_json::from_slice(&unknown.stderr).unwrap();
        assert_eq!(unknown["code"], "member_add_role_unknown");
        assert_eq!(unknown["next_commands"], serde_json::json!([team_show]));
        assert!(!unknown["message"].as_str().unwrap().contains("--new-role"));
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

        let pending = coordinator_status().await;
        let coordinator_inbox = ["task", "list", "--team", run, "--all"];
        let pending_ja =
            invoke_with_format("lead-pane", &["--lang", "ja"], &coordinator_inbox, None)
                .await
                .unwrap();
        assert!(pending_ja.status.success(), "{pending_ja:?}");
        let pending_ja = String::from_utf8(pending_ja.stdout).unwrap();
        assert!(
            pending_ja.contains("引き渡しの証拠を待っています"),
            "{pending_ja}"
        );
        let pending: serde_json::Value = serde_json::from_str(&pending).unwrap();
        let pending = &pending["result"];
        assert_eq!(pending["pending_deliveries"], 1);
        assert_eq!(pending["deferred_deliveries"], 0);
        let notice = &pending["latest_pending_delivery"];
        assert_eq!(notice["delivery_id"], "delivery:assign-fixture");
        assert_eq!(notice["task_id"], "task:assign-fixture");
        assert_eq!(notice["reason_code"], "awaiting_handoff");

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
        let deferred = coordinator_status().await;
        let deferred: serde_json::Value = serde_json::from_str(&deferred).unwrap();
        let deferred = &deferred["result"];
        assert_eq!(deferred["pending_deliveries"], 0);
        assert_eq!(deferred["latest_pending_delivery"], serde_json::Value::Null);
        assert_eq!(deferred["deferred_deliveries"], 1);
        assert_eq!(
            deferred["latest_delivery_deferral"],
            serde_json::json!({
                "delivery_id": "delivery:assign-fixture",
                "task_id": "task:assign-fixture",
                "reason": reason as i32,
                "reason_code": "no_eligible_native_route",
                "next_commands": ["azami pane list --json"],
            })
        );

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
                &["team", "show", run],
                None,
            )
            .await
            .unwrap();
            assert!(output.status.success(), "{output:?}");
            let text = String::from_utf8(output.stdout).unwrap();
            assert!(text.contains("azami pane list --json"), "{text}");
            assert!(text.contains(hint), "{text}");
            assert!(!text.contains(history), "{text}");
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
        let diagnostic: serde_json::Value = serde_json::from_slice(&no_result.stderr).unwrap();
        assert_eq!(diagnostic["code"], "task_result_required", "{diagnostic}");
        assert_eq!(
            diagnostic["next_commands"],
            serde_json::json!([format!(
                "azami task cancel 'task:assign-fixture' --team='{run}'"
            )]),
            "{diagnostic}"
        );

        let progress_args = [
            "task",
            "write",
            "--team",
            run,
            "task:assign-fixture",
            "--kind",
            "progress",
            "--command-id",
            "progress-fixture",
        ];
        let progress_body = "Review underway";
        if addition == Addition::Vacant {
            let command = "azami task write 'task:assign-fixture' --team='run:member-cli' -k progress -c 'progress-fixture'";
            for (observations, exit, code, reason, stage, observation_stage) in [
                (
                    vec![],
                    8,
                    "client_unavailable",
                    "member_observation_unavailable",
                    "verification stopped at observation",
                    Some("local_observation"),
                ),
                (
                    // The shared preparation reads the initial observation and
                    // rechecks the binding before command execution.
                    vec![SnapshotReply::Reply, SnapshotReply::WaitForDisconnect],
                    7,
                    "client_deadline_exceeded",
                    "member_verification_timed_out",
                    "Verifying the Member seat timed out",
                    None,
                ),
            ] {
                snapshot_replies.lock().unwrap().extend(observations);
                let started = std::time::Instant::now();
                snapshot_unavailable.store(observation_stage.is_some(), Ordering::SeqCst);
                let failed = invoke("review-pane", &progress_args, Some(progress_body))
                    .await
                    .unwrap();
                snapshot_unavailable.store(false, Ordering::SeqCst);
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
                if let Some(observation_stage) = observation_stage {
                    assert_eq!(
                        diagnostic["diagnostic"]["observation_stage"],
                        observation_stage
                    );
                    assert!(started.elapsed() >= Duration::from_millis(1200), "{stderr}");
                }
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
            snapshot_replies
                .lock()
                .unwrap()
                .push_back(SnapshotReply::Unavailable);
        }
        let progress = invoke("review-pane", &progress_args, Some(progress_body))
            .await
            .unwrap();
        assert!(progress.status.success(), "{progress:?}");
        if addition == Addition::Vacant {
            assert!(snapshot_replies.lock().unwrap().is_empty());
            assert_eq!(
                source_history()
                    .await
                    .iter()
                    .filter(|row| {
                        row.entry.command_id.as_deref() == Some("progress-fixture")
                            && matches!(
                                row.entry.event.transition,
                                azami_formation::RunTransition::RecordReport { .. }
                            )
                    })
                    .count(),
                1,
                "a transient observation failure must record the Report exactly once",
            );
        }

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
        write_member_config(&format!(
            "version = 1\nserver_url = '{proxy_origin}'\n[client]\nunary_deadline_ms = 10000\n"
        ));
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
        write_member_config(&format!(
            "version = 1\nserver_url = '{proxy_origin}'\n[client]\nunary_deadline_ms = 1500\n"
        ));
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
        let missing_task = [
            "task",
            "write",
            "--team",
            run,
            "--kind",
            "result",
            "--command-id",
            "report-fixture",
        ];
        let refused = tokio::select! {
            biased;
            result = &mut proxy => panic!("Report proxy exited: {result:?}"),
            output = invoke("review-pane", &missing_task, Some("Review complete")) => output.unwrap(),
        };
        assert!(
            miss_recovery.load(Ordering::Acquire),
            "a missing Task must not send a Report RPC"
        );
        assert_eq!(refused.status.code(), Some(2), "{refused:?}");
        let diagnostic: serde_json::Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(diagnostic["code"], "missing_target");
        assert_eq!(diagnostic["retry_safe"], false);
        assert_eq!(
            diagnostic["next_commands"],
            serde_json::json!(["azami task write --help"])
        );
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
        write_member_config(&format!(
            "version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 1200\n",
            fixture.origin
        ));

        let status = invoke("review-pane", &["team", "show", run], None)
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
            "--history",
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
                .env("XDG_RUNTIME_DIR", socket_directory.path())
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
        let first: serde_json::Value = serde_json::from_str(&first).unwrap();
        let reports = first["result"]["reports"].as_array().unwrap();
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0]["report_id"], "report:progress-fixture");
        assert_eq!(reports[1]["report_id"], "report:report-fixture");
        assert!(first["result"]["next_page_token"].is_null());
        let token = reports[0]["sequence"].as_i64().unwrap().to_string();
        let mut second_page = history.to_vec();
        second_page.extend(["--page-token", &token]);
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
            .env("XDG_RUNTIME_DIR", socket_directory.path())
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

        let status = invoke("lead-pane", &["team", "show", run], None)
            .await
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        assert!(String::from_utf8_lossy(&status.stdout).contains(r#""open_tasks":0"#));
        let mut assign_input = assign;
        *assign_input.last_mut().unwrap() = "assign-input-fixture";
        let assigned = invoke("lead-pane", &assign_input, None).await.unwrap();
        assert!(assigned.status.success(), "{assigned:?}");
        let offer = timeout(Duration::from_secs(2), offers.receive())
            .await
            .unwrap()
            .unwrap()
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
        let admitted_at = tokio::time::Instant::now();

        // Model a Claude Code approval that may have expired after input
        // admission. There is no Receipt or provider evidence in the Ledger.
        let status_command = ["team", "show", run];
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
            pending_en.contains("Awaiting input confirmation"),
            "{pending_en}"
        );
        assert!(pending_ja.contains("元のメッセージ1件"), "{pending_ja}");
        assert!(
            !pending_en.contains("delivery:assign-input-fixture"),
            "{pending_en}"
        );
        let recovery_guidance = [
            "5 minutes by default",
            "Wait for confirmation before resending",
            "the Server records an unknown outcome",
            "reservation and grace period",
            "check whether it has already started in the target pane",
            "azami task list",
            "azami task write",
        ];
        for fragment in [
            "既定は5分",
            "確認を待ってください",
            "Server が結果を不明として記録",
            "予約期限と猶予期間",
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
                r#""reason_code":"awaiting_handoff""#,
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

        let close_pending = [
            "task",
            "close",
            "task:assign-input-fixture",
            "--team",
            run,
            "--command-id",
            "close-input-fixture",
        ];
        let repeat_close = format!(
            "azami task close 'task:assign-input-fixture' --team='{run}' --command-id='close-input-fixture'"
        );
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
            serde_json::json!([format!("azami team show --json '{run}'")])
        );
        assert_eq!(report["retry_same_command"], repeat_close);
        for (output, wait, retry) in [
            (
                close_en,
                "check the Receipt",
                "with the original Command ID",
            ),
            (close_ja, "Receipt を確認", "元の Command ID のまま"),
        ] {
            let output = output.unwrap();
            assert_eq!(output.status.code(), Some(5), "{output:?}");
            let diagnostic = String::from_utf8(output.stderr).unwrap();
            for expected in [delivery, wait, retry, "azami team show", &repeat_close] {
                assert!(diagnostic.contains(expected), "{diagnostic}");
            }
            let close_command = format!(
                "azami task close 'task:assign-input-fixture' --team='{run}' --command-id="
            );
            assert!(diagnostic.contains(&close_command), "{diagnostic}");
        }

        let cancel_args = [
            "task",
            "cancel",
            "task:assign-input-fixture",
            "--team",
            run,
            "--reason",
            "No further work is needed",
        ];
        let delete_args = ["member", "delete", "reviewer", "--team", run];
        let (cancel, delete, cancel_en, delete_ja) = tokio::join!(
            invoke("lead-pane", &cancel_args, None),
            invoke("lead-pane", &delete_args, None),
            invoke_with_format("lead-pane", &["--lang", "en"], &cancel_args, None),
            invoke_with_format("lead-pane", &["--lang", "ja"], &delete_args, None),
        );
        for (output, code) in [
            (cancel.unwrap(), "delivery_input_unresolved"),
            (delete.unwrap(), "member_has_open_tasks"),
        ] {
            assert_eq!(output.status.code(), Some(5), "{output:?}");
            let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(report["code"], code, "{report}");
            assert_eq!(report["unresolved_delivery_id"], delivery);
            assert_eq!(report["retry_safe"], false);
            assert!(report["abandon_after_unix_ms"].as_u64().is_some());
            assert!(
                report["retry_after_seconds"]
                    .as_u64()
                    .is_some_and(|seconds| seconds <= 7)
            );
            assert_eq!(report["actor"]["mode"], "member", "{report}");
            assert_eq!(
                report["next_commands"],
                serde_json::json!([format!("azami team show '{run}'")]),
                "{report}"
            );
        }
        for (output, wait) in [
            (cancel_en.unwrap(), "Server records an unknown outcome"),
            (delete_ja.unwrap(), "Server が結果を不明として記録"),
        ] {
            assert_eq!(output.status.code(), Some(5), "{output:?}");
            let diagnostic = String::from_utf8(output.stderr).unwrap();
            assert!(
                diagnostic.contains(wait) && diagnostic.contains(delivery),
                "{diagnostic}"
            );
        }

        let (admitted_ms, deadline) = source_history()
            .await
            .iter()
            .find_map(|row| match &row.entry.event.transition {
                azami_formation::RunTransition::AdmitDeliveryInput {
                    delivery: admitted,
                    admission,
                } if admitted.0 == delivery => {
                    Some((row.entry.occurred_at, admission.abandon_after_ms))
                }
                _ => None,
            })
            .expect("expected the original input admission");
        let lease = Duration::from_millis(u64::try_from(deadline - admitted_ms).unwrap());
        assert!(lease <= Duration::from_millis(6_001));
        let (_, candidates) = source_ledger.scan_delivery_input_expiries(0).await.unwrap();
        if let Some(expiry) = candidates
            .iter()
            .find(|candidate| candidate.delivery().0 == delivery)
        {
            // Use elapsed time for the initial wait and let the database decide when
            // the admission has expired. Server tests cover the in-memory lease check.
            tokio::time::sleep_until(admitted_at + lease).await;
            timeout(Duration::from_secs(1), async {
                let mut retries = tokio::time::interval(Duration::from_millis(25));
                loop {
                    retries.tick().await;
                    if let azami_storage::InputExpiryOutcome::Finished(_) = source_ledger
                        .expire_delivery_input(expiry, |_, _, _| Ok(()))
                        .await
                        .unwrap()
                    {
                        break;
                    }
                }
            })
            .await
            .expect("expected the expired admission to finish");
            assert!(matches!(
                source_ledger
                    .expire_delivery_input(expiry, |_, _, _| Ok(()))
                    .await
                    .unwrap(),
                azami_storage::InputExpiryOutcome::Finished(None)
            ));
        }
        let after = source_history().await;
        // The maintenance sweep may have settled it before the fixture did.
        let settled = after
            .iter()
            .filter(|record| {
                matches!(&record.entry.event.transition,
                azami_formation::RunTransition::AbandonDeliveryInput { delivery: settled, .. }
                    if settled.0 == delivery)
            })
            .collect::<Vec<_>>();
        let [event] = settled.as_slice() else {
            panic!(
                "expected one automatic input settlement, got {}",
                settled.len()
            );
        };
        assert!(event.entry.occurred_at >= deadline);
        assert!(event.entry.command_id.is_none());
        assert!(event.entry.actor.member.is_none());
        let status = coordinator_status().await;
        for field in [
            r#""abandoned_deliveries":1"#,
            r#""latest_pending_delivery":null"#,
            r#""reason_code":"unspecified""#,
            r#""detail":"Could not confirm input in the original conversation.""#,
        ] {
            assert!(status.contains(field), "{status}");
        }
        let inbox = invoke("lead-pane", &coordinator_inbox, None).await.unwrap();
        assert!(inbox.status.success(), "{inbox:?}");
        let inbox = String::from_utf8(inbox.stdout).unwrap();
        assert!(inbox.contains(r#""delivery_abandonment":{"#), "{inbox}");
        assert!(!inbox.contains(r#""guidance""#), "{inbox}");
        assert!(inbox.contains(r#""reason_code":"unspecified""#), "{inbox}");
        let inbox_ja = invoke_with_format("lead-pane", &["--lang", "ja"], &coordinator_inbox, None)
            .await
            .unwrap();
        assert!(inbox_ja.status.success(), "{inbox_ja:?}");
        let inbox_ja = String::from_utf8(inbox_ja.stdout).unwrap();
        assert!(inbox_ja.contains("放棄"), "{inbox_ja}");
        assert!(
            inbox_ja.contains("Could not confirm input in the original conversation."),
            "{inbox_ja}"
        );
        let assignee_status = invoke("review-pane", &["team", "show", run], None)
            .await
            .unwrap();
        assert!(assignee_status.status.success(), "{assignee_status:?}");
        let assignee_status = String::from_utf8(assignee_status.stdout).unwrap();
        assert!(
            assignee_status.contains(r#""abandoned_deliveries":0"#),
            "{assignee_status}"
        );
        assert!(
            !assignee_status.contains("Could not confirm input in the original conversation."),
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
                if offer.delivery_id != "delivery:cancel:cancel-input-fixture" {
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

        let status: serde_json::Value = serde_json::from_str(&coordinator_status().await).unwrap();
        assert_eq!(
            status["result"]["latest_delivery_deferral"],
            serde_json::json!({
                "delivery_id": "delivery:assign-observation-fixture",
                "task_id": "task:assign-observation-fixture",
                "reason": 4,
                "reason_code": "observation_unavailable",
                "next_commands": ["azami pane list --json"],
            }),
        );
        let inbox = invoke("lead-pane", &coordinator_inbox, None).await.unwrap();
        assert!(inbox.status.success(), "{inbox:?}");
        let inbox = String::from_utf8(inbox.stdout).unwrap();
        assert!(
            inbox.contains(r#""reason_code":"observation_unavailable""#),
            "{inbox}"
        );
        for (language, guidance) in [
            ("en", "Check the Worker observation of the intended target"),
            ("ja", "対象の Worker 観測を確認"),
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
            observation_assignment,
            "--kind",
            "result",
            "--command-id",
            "observation-report",
        ];
        if addition == Addition::Vacant {
            let rejected = invoke(
                "lead-pane",
                &["team", "list", "--page-token", "private-cursor"],
                None,
            )
            .await
            .unwrap();
            assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&rejected.stderr).unwrap();
            assert_eq!(diagnostic["code"], "invalid_team_directory_cursor");
            assert!(diagnostic.get("actor").is_none(), "{diagnostic}");
            assert_eq!(
                diagnostic["next_commands"],
                serde_json::json!(["azami team list"])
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
                let open = invoke("review-pane", &["task", "list", "--team", run], None)
                    .await
                    .unwrap();
                assert!(open.status.success(), "{open:?}");
                let open: serde_json::Value = serde_json::from_slice(&open.stdout).unwrap();
                let open_entries = open["result"]["contexts"][0]["result"]["entries"]
                    .as_array()
                    .unwrap();
                let issued_cursor = open_entries
                    .iter()
                    .find(|entry| entry["task_id"] == cancellation_target)
                    .expect("open Task must have a cursor")["cursor"]
                    .as_str()
                    .unwrap();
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
                vec!["task", "list", "--team", run, "--after", cursor],
                format!("azami task list --team='{run}'"),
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
                .env("HERDR_PANE_ID", "lead-pane")
                .env("XDG_RUNTIME_DIR", socket_directory.path())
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
                serde_json::json!([format!("azami team show '{run}'")])
            );
        }
        let status = coordinator_status().await;
        let status: serde_json::Value = serde_json::from_str(&status).unwrap();
        assert_eq!(status["result"]["canceled_tasks"], 2);
        let cancellation = serde_json::json!({
            "task_id": "task:assign-cancel-fixture",
            "reason": "No further work is needed",
        });
        assert_eq!(status["result"]["latest_task_cancellation"], cancellation,);
        let terminal_status =
            invoke_with_format("lead-pane", &["--lang", "en"], &["team", "show", run], None)
                .await
                .unwrap();
        assert!(terminal_status.status.success(), "{terminal_status:?}");
        let terminal_status = String::from_utf8(terminal_status.stdout).unwrap();
        assert!(
            terminal_status.contains("Cancellation notice for task:assign-cancel-fixture:"),
            "{terminal_status}"
        );
        assert!(
            !terminal_status.contains("No further work is needed"),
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
                assert_eq!(entry["task_cancellation"], cancellation);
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
        let status = coordinator_status().await;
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
            let next = format!("azami team show '{run}'");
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
                let output = invoke("review-pane", &["team", "show", team], None)
                    .await
                    .unwrap();
                assert_eq!(output.status.code(), Some(5), "{output:?}");
                let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
                assert_eq!(diagnostic["code"], "team_not_found", "{diagnostic}");
                diagnostic["message"].clone()
            };
            let missing = check("run:missing-history-fixture").await;
            let wrong_seat = check(follow_run).await;

            let create = [
                "task",
                "create",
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
                "task:follow-on-create",
                "--team",
                follow_run,
                "--kind",
                "result",
                "--command-id",
                "follow-on-result",
            ];
            let body = "Follow-on result";
            let reconcile = async || {
                (
                    invoke(
                        "review-pane",
                        &["task", "create", "--command-id", "follow-on-create"],
                        None,
                    )
                    .await
                    .unwrap(),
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
                assert_eq!(diagnostic["retry_safe"], false, "{diagnostic}");
            }

            let lookup: serde_json::Value =
                serde_json::from_slice(&missing_commands.0.stderr).unwrap();
            assert_eq!(lookup["code"], "client_outcome_unknown", "{lookup}");

            let mut create_scoped = create.to_vec();
            create_scoped.extend(["--team", follow_run]);
            let created = invoke("lead-pane", &create_scoped, None).await.unwrap();
            assert!(created.status.success(), "{created:?}");
            let reported = invoke("lead-pane", &report, Some(body)).await.unwrap();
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
            use azami_client::formation_entry::{Intent, PrepareFormationEntryRequest};
            let intent = Intent::MemberSeating(br#"[2,[],[],[]]"#);
            let view = worker_client
                .clone()
                .prepare_formation_entry(PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: follow_run.into(),
                    pane_id: "lead-pane".into(),
                    session_id: r#"["fixture","codex","lead-session"]"#.into(),
                    command_id: "inspect-follow-on-seats".into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .await
                .unwrap()
                .unwrap()
                .scope
                .seating_view
                .into_option()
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
        let shown =
            invoke_with_format("lead-pane", &["--lang", "en"], &["team", "show", run], None)
                .await
                .unwrap();
        assert!(shown.status.success(), "{shown:?}");
        let shown = String::from_utf8(shown.stdout).unwrap();
        let (tasks, receipts) = shown
            .lines()
            .find_map(|line| {
                line.strip_prefix("History: ")
                    .and_then(|commands| commands.split_once(" / "))
            })
            .unwrap_or_else(|| panic!("{shown}"));
        assert_eq!(tasks, "azami task list --team='member-cli' --all");
        assert_eq!(receipts, "azami team show --json 'member-cli'");
        for command in [tasks, receipts] {
            let args: Vec<_> = command
                .split_ascii_whitespace()
                .skip(1)
                .map(|argument| argument.replace('\'', ""))
                .collect();
            let args: Vec<_> = args.iter().map(String::as_str).collect();
            let response = invoke_seated("lead-pane", &args).await.unwrap();
            assert!(response.status.success(), "{command}: {response:?}");
            let response: serde_json::Value = serde_json::from_slice(&response.stdout).unwrap();
            let contexts = response["result"]["contexts"].as_array().unwrap();
            assert_eq!(contexts.len(), 1, "{command}: {response}");
            assert_eq!(contexts[0]["actor"]["team_id"], run, "{command}");
        }
        let narrowed = invoke_seated("lead-pane", &["task", "list", "--team", follow_run])
            .await
            .unwrap();
        assert!(narrowed.status.success(), "{narrowed:?}");
        let denied_end = invoke_seated("review-pane", &["team", "close", run])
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
            let team_status = ["team", "show", follow_run];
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
        let ended_follow = invoke_seated("lead-pane", &["team", "close", follow_run])
            .await
            .unwrap();
        assert!(ended_follow.status.success(), "{ended_follow:?}");
        let ended_team = invoke_seated("lead-pane", &["team", "show", follow_run])
            .await
            .unwrap();
        assert!(ended_team.status.success(), "{ended_team:?}");
        let status: serde_json::Value = serde_json::from_slice(&ended_team.stdout).unwrap();
        let ended = &status["result"]["contexts"][0]["result"];
        assert_eq!(ended["team_id"], follow_run);
        assert_eq!(ended["ended"], true);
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
                &["task", "write", "--team", run, task, "--kind", "result"],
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
                .env("XDG_RUNTIME_DIR", socket_directory.path())
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args([
                    "--json",
                    "task",
                    "create",
                    "--team",
                    run,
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
                serde_json::json!([format!("azami team show '{run}'")])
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
            let inspected = invoke("lead-pane", &["team", "show", run], None)
                .await
                .unwrap();
            assert!(inspected.status.success(), "{inspected:?}");
            assert!(
                String::from_utf8_lossy(&inspected.stdout).contains(task),
                "{inspected:?}"
            );

            let mut cancel = fixture.directory.azami();
            cancel
                .env("HERDR_PANE_ID", "lead-pane")
                .env("XDG_RUNTIME_DIR", socket_directory.path())
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .args([
                    "--json",
                    "task",
                    "cancel",
                    "--team",
                    run,
                    task,
                    "--reason",
                    "Inspection complete",
                    "--command-id",
                    "coordinator-output",
                ]);
            let output = broken_stdout(cancel).await.unwrap();
            assert_eq!(output.status.code(), Some(74), "{output:?}");
            let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(failure["code"], "output_failed");
            assert_eq!(failure["retry_safe"], false);
            assert_eq!(failure["actor"]["mode"], "member");
            assert_eq!(
                failure["next_commands"],
                serde_json::json!([format!("azami team show '{run}'")])
            );
            let output = invoke_seated("lead-pane", &["team", "show", run])
                .await
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let status: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                status["result"]["contexts"][0]["result"]["latest_task_cancellation"]["task_id"],
                task
            );
        }

        let ended = invoke("lead-pane", &["team", "close", run], None)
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
        let inspect = format!("azami team show '{run}'");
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
        let status = coordinator_status().await;
        assert!(status.contains(r#""after_run_end":true"#), "{status}");
        assert!(status.contains(&late), "{status}");
        let seated = invoke_seated("lead-pane", &["team", "show", run])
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
        let receipt = receipts
            .iter()
            .find(|receipt| receipt["event_id"] == late)
            .unwrap();
        assert_eq!(receipt["stage_code"], "received");
        assert_eq!(receipt["source_code"], "worker");
        assert_eq!(receipt["source_at"], serde_json::Value::Null);
        assert!(receipt["occurred_at"]["seconds"].is_i64(), "{receipt}");
        let terminal =
            invoke_with_format("lead-pane", &["--lang", "en"], &["team", "show", run], None)
                .await
                .unwrap();
        assert!(terminal.status.success(), "{terminal:?}");
        let status = String::from_utf8(terminal.stdout).unwrap();
        assert!(
            status.contains("Add --json for Receipt history."),
            "{status}"
        );
        assert!(!status.contains(&late), "{status}");
        let localized =
            invoke_with_format("lead-pane", &["--lang", "ja"], &["team", "show", run], None)
                .await
                .unwrap();
        assert!(localized.status.success(), "{localized:?}");
        let localized = String::from_utf8(localized.stdout).unwrap();
        assert!(
            localized.contains("Receipt の履歴を見るには --json"),
            "{localized}"
        );
        assert!(!localized.contains(&late), "{localized}");

        let other_member = invoke("review-pane", &["team", "show", run], None)
            .await
            .unwrap();
        assert!(!other_member.status.success(), "{other_member:?}");
        assert!(other_member.stdout.is_empty(), "{other_member:?}");
        assert!(
            String::from_utf8_lossy(&other_member.stderr).contains(r#""code":"team_not_found""#),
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
                .env("HERDR_PANE_ID", "work-c-pane")
                .env("XDG_RUNTIME_DIR", socket_directory.path())
                .args([
                    "--json",
                    "team",
                    "create",
                    "output-failure-team",
                    "--formation",
                    "formation.toml",
                    "--seat",
                    "lead=leader@work-c",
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
            assert_eq!(next, format!("azami team show '{team_id}'"));
            let mut inspect_team = fixture.directory.azami();
            inspect_team
                .env("HERDR_PANE_ID", "work-c-pane")
                .env("XDG_RUNTIME_DIR", socket_directory.path())
                .args(["--json", "team", "show", team_id]);
            let output = tokio::task::spawn_blocking(move || inspect_team.output().unwrap())
                .await
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let status: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                status["result"]["contexts"][0]["result"]["team_id"],
                team_id
            );
            assert_eq!(
                status["result"]["contexts"][0]["result"]["team_name"],
                "output-failure-team"
            );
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
            let resumed = fixture.start_without_saved_operator().await;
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
        replay_worker
            .report_observations(
                1,
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: panes(),
                    ..Default::default()
                })),
            )
            .await
            .unwrap();
        let status: serde_json::Value = serde_json::from_str(&coordinator_status().await).unwrap();
        assert_eq!(status["result"]["ended"], true);
        assert_eq!(status["result"]["abandoned_deliveries"], 0);
        assert_eq!(
            after_reconnect
                .iter()
                .filter(|row| matches!(
                    &row.entry.event.transition,
                    azami_formation::RunTransition::AbandonDeliveryInput { delivery: abandoned, .. }
                        if abandoned.0 == delivery
                ))
                .count(),
            1
        );
        if addition == Addition::New {
            let restarted_status: serde_json::Value =
                serde_json::from_str(&coordinator_status().await).unwrap();
            assert_eq!(restarted_status["result"]["ended"], true);
            assert_eq!(restarted_status["result"]["seated_roles"], 6);
            assert!(restarted_status["result"].get("added_role_ids").is_none());
            let events = source_history().await;
            let projected = azami_formation::Run::replay(
                &events
                    .iter()
                    .map(|row| row.entry.event.clone())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            assert_eq!(
                projected
                    .added_roles()
                    .iter()
                    .map(|role| role.id.0.as_str())
                    .collect::<Vec<_>>(),
                ["helper-1", "helper-2", "helper-3", "helper-4"]
            );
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
        herdr.abort();
        assert!(herdr.await.unwrap_err().is_cancelled());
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
        let enrollment = super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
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
        azami_config::prepare_worker_adapter(
            &socket_directory.join("azami/config.toml"),
            "herdr",
            true,
            None,
        )
        .unwrap()()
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

        let receipt =
            azami_worker::hook_receipts::socket_path_for_runtime(Some(socket_directory)).unwrap();
        for enabled in [true, false] {
            azami_config::prepare_worker_adapter(
                &socket_directory.join("azami/config.toml"),
                "herdr",
                enabled,
                None,
            )
            .unwrap()()
            .unwrap();
            let mut command = tokio::process::Command::from(fixture.directory.azami());
            command
                .args(["worker", "start", "--config", "worker.toml"])
                .env("XDG_CONFIG_HOME", socket_directory)
                .env("XDG_DATA_HOME", &data_home)
                .env("XDG_RUNTIME_DIR", socket_directory)
                .env("HERDR_PANE_ID", "pane")
                .env("HERDR_SOCKET_PATH", &socket)
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                .kill_on_drop(true);
            let mut worker = command.spawn().unwrap();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            tokio::select! {
                biased;
                connection = default_listener.accept() => panic!("unapproved terminal was contacted: {connection:?}"),
                status = worker.wait() => panic!("Worker exited before opening its receipt listener: {status:?}"),
                ready = crate::receipt_socket::wait_for_listener(&receipt, deadline) => ready.unwrap(),
            }
            assert_eq!(
                azami_worker::hook_receipts::active_provider_socket(&receipt).unwrap(),
                None
            );
            worker.kill().await.unwrap();
            if enabled {
                crate::herdr_registration::register(socket_directory);
            }
        }
        azami_config::prepare_worker_adapter(
            &socket_directory.join("azami/config.toml"),
            "herdr",
            true,
            None,
        )
        .unwrap()()
        .unwrap();

        let absent = socket_directory.join("absent.sock");
        let assert_unverified_member =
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
                let output = tokio::select! {
                    result = &mut output => result.unwrap(),
                    connection = expected.accept() => panic!("Member bypassed the Worker's target resolution: {connection:?}"),
                };
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .contains("client_member_credential_rejected"),
                    "{output:?}"
                );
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
                subscription = timeout(Duration::from_secs(5), recovery) => {
                    subscription.expect("Worker must reconnect to the selected terminal")
                },
            };
            if deployment_only {
                assert_unverified_member(listener, None, Some(&absent)).await;
                assert_unverified_member(listener, Some(&socket), Some(&absent)).await;
            }
            // Closing the socket first could let this Worker reconnect into the next case.
            drop(worker);
            drop(subscription);
        }

        let main = socket_directory.join("herdr/sessions/main/herdr.sock");
        std::fs::create_dir_all(main.parent().unwrap()).unwrap();
        fixture
            .directory
            .write("worker.toml", "[worker]\nreconnect_initial_delay_ms = 10\n");
        let mut command = tokio::process::Command::from(fixture.directory.azami());
        command
            .args(["worker", "start", "--config", "worker.toml"])
            .env("XDG_CONFIG_HOME", socket_directory)
            .env("XDG_DATA_HOME", &data_home)
            .env("XDG_RUNTIME_DIR", socket_directory)
            .kill_on_drop(true);
        let mut worker = command.spawn().unwrap();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let initial = tokio::time::timeout_at(deadline, subscribe(&default_listener))
            .await
            .expect("Worker must subscribe to the unnamed terminal");
        assert_eq!(
            azami_worker::hook_receipts::active_provider_socket(&receipt)
                .unwrap()
                .as_deref(),
            Some(socket.as_path())
        );

        // Keep the same Worker and replace only the observed Herdr listener.
        std::fs::remove_file(&socket).unwrap();
        let main_listener = UnixListener::bind(&main).unwrap();
        drop(initial);
        drop(default_listener);
        let main_subscription = tokio::time::timeout_at(deadline, subscribe(&main_listener))
            .await
            .expect("the same Worker must resubscribe to main");
        tokio::time::timeout_at(deadline, async {
            let mut inspect = tokio::time::interval(Duration::from_millis(10));
            while azami_worker::hook_receipts::active_provider_socket(&receipt)
                .unwrap()
                .as_deref()
                != Some(main.as_path())
            {
                inspect.tick().await;
            }
        })
        .await
        .expect("Worker must publish the endpoint it now observes");
        assert_unverified_member(&main_listener, Some(&socket), Some(&socket)).await;
        worker.kill().await.unwrap();
        drop(main_subscription);
        drop(main_listener);
        std::fs::remove_file(&main).unwrap();

        let _unnamed_not_listening = crate::socket_fixture::bind_without_listening(&socket);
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
    async fn worker_recovers_origin_with_a_registered_credential() {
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
        let fixture = ServerFixture::with_database_url("worker-recover-origin", database_url);
        let runtime = tempfile::tempdir_in("/tmp").unwrap();
        let server = fixture.start().await;
        let enrollment = fixture.enroll_worker().await;
        // Put the service definition inside the fixture home. A target directory
        // can live below a shared root such as /var/tmp.
        let config_home = fixture.directory.0.join("home/.config");
        let origin_path = config_home.join("azami/worker-origin");
        let recover = || {
            let mut command = fixture.directory.azami();
            command
                .env("XDG_CONFIG_HOME", &config_home)
                .env("XDG_RUNTIME_DIR", runtime.path());
            command
        };
        let target = azami_config::CredentialTarget::new(
            &fixture.origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        azami_config::CredentialStore::new(
            Some(fixture.directory.0.join("data/azami/credentials")),
            azami_config::OsKeyring,
        )
        .save_enrollment(&target, Ok(enrollment.credential))
        .unwrap();
        assert!(!origin_path.exists());
        for (options, expected) in [
            (
                &["--lang", "en"][..],
                format!("Registration is ready on {}.\n", fixture.origin),
            ),
            (
                &["--lang", "ja"][..],
                format!("{} への登録が完了しました。\n", fixture.origin),
            ),
            (&["--json"][..], String::new()),
        ] {
            let mut recover = recover();
            recover.args(options).args(["node", "add", &fixture.origin]);
            let restored = tokio::task::spawn_blocking(move || recover.output().unwrap())
                .await
                .unwrap();
            assert!(restored.status.success(), "{restored:?}");
            if options == ["--json"] {
                let status: serde_json::Value = serde_json::from_slice(&restored.stdout).unwrap();
                assert_eq!(status["result"]["installed"], true);
            } else {
                assert!(
                    String::from_utf8(restored.stderr)
                        .unwrap()
                        .starts_with(&expected)
                );
            }
            assert_eq!(
                std::fs::read_to_string(&origin_path).unwrap().trim_end(),
                fixture.origin
            );
        }
        let journal =
            std::fs::read_to_string(fixture.directory.0.join("home/service-fixture.log")).unwrap();
        let expected_action = if cfg!(target_os = "macos") {
            "bootstrap fixture/"
        } else {
            "start azami-worker-fixture.service"
        };
        assert_eq!(
            journal
                .lines()
                .filter(|line| line.starts_with(expected_action))
                .count(),
            1
        );
        assert!(journal.contains(if cfg!(target_os = "macos") {
            "org.azami.test.worker"
        } else {
            "azami-worker-fixture.service"
        }));
        assert!(!journal.contains("org.azami.worker"));
        assert!(!journal.contains("azami-worker.service"));
        assert!(!journal.contains("gui/"));
        assert_eq!(
            fixture
                .worker_client(&origin_path)
                .connect_worker(report())
                .await
                .unwrap()
                .node_id(),
            enrollment.node_id,
        );

        assert!(
            azami_storage::Storage::connect(&fixture.database_url)
                .await
                .unwrap()
                .revoke_worker_registration(&enrollment.node_id)
                .await
                .unwrap()
        );
        std::fs::remove_file(&origin_path).unwrap();
        let mut recover = recover();
        recover.args(["node", "add", &fixture.origin]);
        let rejected = tokio::task::spawn_blocking(move || recover.output().unwrap())
            .await
            .unwrap();
        assert!(!rejected.status.success(), "{rejected:?}");
        assert!(!origin_path.exists());
        server.abort();
    }

    #[test]
    fn pairing_commands_are_retired() {
        for args in [
            &["worker", "pairing", "https://fixture.invalid"][..],
            &["operator", "save"],
        ] {
            let output = super::ServerConfigFixture::new("retired-registration")
                .azami()
                .args(args)
                .output()
                .unwrap();
            assert!(!output.status.success(), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
        }
    }

    #[tokio::test]
    #[ignore = "opt-in loopback Worker connection latency experiment"]
    async fn worker_connect_latency() {
        let fixture = ServerFixture::new("worker-connect-latency");
        let server = fixture.start().await;
        let enrolled = super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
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
        .env_remove("AZAMI_DATABASE_URL")
        .args(["config", "show"])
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
            .args(["--lang", language, "config", "show", "--help"])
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
#[cfg(not(windows))]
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
#[cfg(not(windows))]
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
        (
            "en",
            "Remove Azami delivery receipt hooks and settings from Claude Code, Codex, and Antigravity",
        ),
        (
            "ja",
            "Claude Code・Codex・Antigravity から、Azami の受け取りのフックと設定を削除",
        ),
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
        "Claude Code hook receipt not acknowledged (worker_socket_missing): Worker receipt socket not found. Run azami node show.\n"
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
        .args(["--json", "agent", "create", "claude"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "invalid_arguments");
}

#[test]
fn cli_mistakes_redact_input_and_reject_retired_operator_flag() {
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
        vec!["team", "show", "private-run-fixture"],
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
        assert_eq!(output.status.code(), Some(2));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(!text.contains("private-"));
        assert!(!text.contains("member current"));
        let report: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(report["diagnostic"]["reason"], "unknown_argument");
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

#[cfg(all(unix, feature = "bundled-herdr"))]
fn start_local_snapshot(terminal: tokio::net::UnixListener) -> tokio::task::JoinHandle<()> {
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

    tokio::spawn(async move {
        while let Ok((stream, _)) = terminal.accept().await {
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut request = String::new();
                stream.read_line(&mut request).await.unwrap();
                let subscribed = request.contains("events.subscribe");
                let response = if subscribed {
                    r#"{"id":"observations","result":{"type":"subscription_started"}}"#
                } else {
                    r#"{"id":"snapshot","result":{"type":"session_snapshot","snapshot":{"panes":[{"pane_id":"fixture-pane","workspace_id":"fixture","tab_id":"fixture","label":"fixture","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"fixture-session"}}]}}}"#
                };
                stream
                    .get_mut()
                    .write_all(format!("{response}\n").as_bytes())
                    .await
                    .unwrap();
                if subscribed {
                    request.clear();
                    let _ = stream.read_line(&mut request).await;
                }
            });
        }
    })
}

#[cfg(all(unix, feature = "bundled-herdr"))]
#[tokio::test]
async fn legacy_formation_defaults_are_rejected_before_network_dispatch() {
    let fixture = ServerConfigFixture::new("legacy-formation-defaults");
    fixture.write("formation.toml", "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[assignment_defaults]\nacceptance = ['private fixture content']\n");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let socket_dir = tempfile::tempdir_in("/tmp").unwrap();
    let socket = socket_dir.path().join("herdr.sock");
    let terminal = tokio::net::UnixListener::bind(&socket).unwrap();
    let _terminal = publish_fixture_terminal(&fixture.0.join("xdg"), &socket);
    let target =
        azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
            .unwrap();
    azami_config::CredentialStore::new(
        Some(fixture.0.join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .save_enrollment(&target, Ok("fixture-worker".into()))
    .unwrap();
    azami_config::save_worker_origin(&fixture.0.join("xdg/azami/worker-origin"), &origin).unwrap();
    let peer = start_local_snapshot(terminal);
    for json in [false, true] {
        let mut command = fixture.azami();
        command
            .env("AZAMI_SERVER_URL", &origin)
            .env("HERDR_PANE_ID", "fixture-pane")
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
            .env("HERDR_SOCKET_PATH", &socket)
            .env("XDG_RUNTIME_DIR", socket_dir.path())
            .args([
                "--lang",
                "en",
                "team",
                "create",
                "legacy-start",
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
        let output = tokio::process::Command::from(command)
            .kill_on_drop(true)
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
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
    peer.abort();
}

#[test]
fn team_selectors_explain_invalid_input_and_reject_old_flags() {
    let fixture = ServerConfigFixture::new("team-selector-diagnostics");
    for (args, code, help) in [
        (
            &["show", "not a name"][..],
            "invalid_arguments",
            "azami team show --help",
        ),
        (
            &["show", "first", "--team", "second"][..],
            "invalid_arguments",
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
            "invalid_arguments",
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
        ("close", "NAME-OR-ID"),
        ("rename", "NAME-OR-ID"),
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
