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
fn team_help_uses_team_in_both_languages_and_in_the_fallback() {
    let root = command_definition();
    let team = root.find_subcommand("team").expect("public Team command");
    assert_eq!(team.get_about().unwrap().to_string(), "Manage a Team");

    for (language, description) in [("en", "Manage a Team."), ("ja", "Team を管理します。")]
    {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .args(["--lang", language, "team", "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.lines().any(|line| line == description), "{help}");
    }
}

#[test]
fn task_wait_help_explains_resume_in_either_mode() {
    for (language, resume, skips) in [
        (
            "en",
            "Resume a Result or Progress wait from next_cursor",
            "already returned Results are skipped",
        ),
        (
            "ja",
            "通常の待機と --progress のどちらでも next_cursor から続けます",
            "受け取り済みの Result も飛ばします",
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
            help.contains(resume) && help.contains(skips) && help.contains("[TASK]..."),
            "{help}"
        );
    }
}

#[test]
fn setup_help_shows_code_enrollment_and_trust_in_both_languages() {
    for (language, export, import, legacy_pairing) in [
        (
            "en",
            "Omit the path.",
            "Trust export file received",
            "single-use registration string (pairing input)",
        ),
        (
            "ja",
            "ホスト名と既定以外のポートまで指定し、パスは付けないでください。",
            "信頼情報のファイル",
            "一度だけ使える登録用の文字列（ペアリング入力）",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .args(["--lang", language, "help", "setup"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let help = String::from_utf8(output.stdout).unwrap();
        for expected in [
            "azami login",
            "azami approve",
            "azami server trust-export",
            "azami worker trust-import",
            "azami worker join SERVER --code",
            "https://server.example.com:7420",
            "--with-worker",
            export,
            import,
            legacy_pairing,
        ] {
            assert!(help.contains(expected), "{language}: missing {expected}");
        }
    }
}

#[test]
fn task_create_command_id_help_explains_reconciliation_only() {
    for (language, explanation) in [
        (
            "en",
            "Without --team, this only looks up the command and creates no Task.",
        ),
        ("ja", "--team を省くと照合だけを行い、Task は作成しません。"),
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
