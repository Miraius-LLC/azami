use std::process::Command;

use azami_cli::command_definition;

#[path = "../../../xtask/src/command_surface/matching.rs"]
mod matching;

fn public_paths(command: &clap::Command, paths: &mut Vec<Vec<String>>, path: Vec<String>) {
    paths.push(path.clone());
    // Public command families include hidden recovery verbs that setup documents
    // explicitly. Hidden top-level hooks and helpers are internal entry points.
    for child in command
        .get_subcommands()
        .filter(|child| !path.is_empty() || !child.is_hide_set())
    {
        let mut child_path = path.clone();
        child_path.push(child.get_name().to_owned());
        public_paths(child, paths, child_path);
    }
}

#[test]
fn task_wait_help_covers_direct_delivery_and_explicit_resume() {
    for (language, direct, fallback, resume, skips) in [
        (
            "en",
            "If Reports arrive in your conversation, end your turn while waiting.",
            "without direct delivery, or to wait in a script",
            "Resume with next_cursor and keep the same --progress setting",
            "the wait skips Results it already returned",
        ),
        (
            "ja",
            "会話に報告が届く席では、待つ間はターンを終えてください。",
            "直接届かないコーディネーターの席やスクリプトでは azami task wait -p",
            "next_cursor から続けるときは、--progress の指定を変えないでください",
            "すでに受け取った Result を飛ばします",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .args(["--lang", language, "task", "wait", "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(
            help.contains(direct)
                && help.contains(fallback)
                && help.contains(resume)
                && help.contains(skips)
                && help.contains("[TASK]..."),
            "{help}"
        );
    }
}

#[test]
fn setup_help_shows_node_enrollment_in_both_languages() {
    for language in ["en", "ja"] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .args(["--lang", language, "help", "setup"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains("azami node add SERVER"), "{language}: {help}");
        for removed in [
            "trust-export",
            "trust-import",
            "node add trust",
            "--ca FILE",
        ] {
            assert!(!help.contains(removed), "{language}: {help}");
        }
    }
}

#[test]
fn worker_deployment_option_is_only_in_start_help() {
    for language in ["en", "ja"] {
        for (action, has_config) in [("start", true), ("stop", false), ("restart", false)] {
            let output = Command::new(env!("CARGO_BIN_EXE_azami"))
                .env_clear()
                .args(["--lang", language, "worker", action, "--help"])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let usage = String::from_utf8(output.stdout).unwrap();
            assert_eq!(
                usage.contains("--config"),
                has_config,
                "{language}/{action}: {usage}"
            );
        }
    }
}

#[test]
fn task_help_explains_the_report_target_with_a_command_id() {
    for (language, line) in [
        ("en", "With task write --command-id, specify the Task."),
        (
            "ja",
            "task write で --command-id を使う時は Task を指定してください。",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .args(["--lang", language, "task", "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains(line));
    }
}

#[test]
fn task_create_command_id_help_explains_reconciliation_only() {
    for (language, explanation) in [
        (
            "en",
            "Use only the original Command ID to look up a prior write without creating a Task.",
        ),
        (
            "ja",
            "照合だけ行う場合は元の Command ID を指定し、作成用の入力は省いてください。",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .args(["--lang", language, "task", "create", "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let help = String::from_utf8(output.stdout).unwrap();
        let (_, option) = help.split_once("-c, --command-id <COMMAND_ID>").unwrap();
        assert!(
            option.lines().nth(1).unwrap().contains(explanation),
            "{help}"
        );
    }
}

#[test]
fn rendered_help_has_no_removed_command_forms() {
    let isolated = tempfile::tempdir().unwrap();
    let mut root = command_definition();
    root.build();
    let mut paths = Vec::new();
    public_paths(&root, &mut paths, Vec::new());

    let help = root.find_subcommand("help").expect("public help command");
    let topic = help
        .get_arguments()
        .find(|arg| arg.get_id() == "topic")
        .unwrap();
    let help_topics = std::iter::once(vec!["help".into()]).chain(
        topic
            .get_possible_values()
            .into_iter()
            .filter(|value| !value.is_hide_set())
            .map(|value| vec!["help".into(), value.get_name().into()]),
    );
    let invocations = paths
        .iter()
        .flat_map(|path| {
            ["-h", "--help"].map(|flag| {
                let mut args = path.clone();
                args.push(flag.into());
                args
            })
        })
        .chain(help_topics)
        .collect::<Vec<_>>();

    let mut findings = Vec::new();
    for language in ["en", "ja"] {
        for args in &invocations {
            let invocation = format!("azami --lang {language} {}", args.join(" "));
            let output = Command::new(env!("CARGO_BIN_EXE_azami"))
                .current_dir(isolated.path())
                .env_clear()
                .env("HOME", isolated.path())
                .env("USERPROFILE", isolated.path())
                .env("XDG_CONFIG_HOME", isolated.path())
                .args(["--lang", language])
                .args(args)
                .output()
                .unwrap_or_else(|error| panic!("{invocation}: {error}"));
            assert!(
                output.status.success(),
                "{invocation}: {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            let help = String::from_utf8(output.stdout)
                .unwrap_or_else(|error| panic!("{invocation}: {error}"));
            assert!(!help.trim().is_empty(), "{invocation}: empty help");
            for (line, text) in help.lines().enumerate() {
                for form in matching::rendered_line_forms(text) {
                    findings.push(format!(
                        "{invocation}:{}: removed command form `{form}`",
                        line + 1
                    ));
                }
            }
        }
    }
    println!(
        "Checked {count} real help invocations ({routes} command paths, two languages and two flags, plus help topics)",
        count = invocations.len() * 2,
        routes = paths.len()
    );
    println!("Command paths: {paths:?}");
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}
