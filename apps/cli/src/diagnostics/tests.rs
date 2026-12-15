use super::*;
use crate::{Failure, parse_invocation};

fn failure(args: &[&str]) -> Failure {
    parse_invocation(args.iter().map(OsString::from).collect())
        .command
        .err()
        .expect("rejected without dispatch")
}

#[test]
fn missing_and_unknown_arguments_have_safe_details() {
    for (args, reason, help, names) in [
        (
            vec!["azami", "task", "write"],
            "missing_argument",
            "azami task write --help",
            vec!["--kind"],
        ),
        (
            vec!["azami", "task", "write"],
            "missing_argument",
            "azami task write --help",
            vec!["--kind"],
        ),
        (
            vec!["azami", "team", "show", "--rnu", "sentinel"],
            "unknown_argument",
            "azami team show --help",
            vec![],
        ),
        (
            vec!["azami", "team", "craete"],
            "unknown_command",
            "azami team --help",
            vec![],
        ),
        (
            vec![
                "azami",
                "task",
                "wait",
                "task-1",
                "--team",
                "fixture",
                "--timeout",
                "secret",
            ],
            "invalid_value",
            "azami task wait --help",
            vec!["--timeout"],
        ),
    ] {
        let error = failure(&args);
        let json = serde_json::to_value(error.report()).unwrap();
        assert_eq!(json["code"], "invalid_arguments");
        assert_eq!(json["exit_code"], 2);
        assert_eq!(json["retry_safe"], false);
        assert_eq!(json["diagnostic"]["reason"], reason);
        assert_eq!(json["next_commands"][0], help);
        if names.is_empty() {
            assert!(json["diagnostic"].get("arguments").is_none());
            assert!(json["diagnostic"]["input_position"].as_u64().unwrap() > 0);
        } else {
            assert_eq!(json["diagnostic"]["arguments"], serde_json::json!(names));
            assert!(json["diagnostic"].get("input_position").is_none());
        }
        for lang in [Language::English, Language::Japanese] {
            let report = error.terminal_report(lang);
            assert_eq!(report.next_commands[0], help);
            assert!(!report.message.contains("secret"));
            assert!(!report.message.contains("sentinel"));
        }
    }
}

#[test]
fn hyphen_values_keep_the_grammar_and_offer_equals() {
    let prefix = [
        "azami",
        "task",
        "create",
        "--team",
        "fixture",
        "--member",
        "fixture",
        "--summary",
        "fixture",
    ];
    for value in ["-dev", "--touching", "--help"] {
        let mut args = prefix.to_vec();
        args.extend(["--acceptance", value]);
        let error = failure(&args);
        for lang in [Language::English, Language::Japanese] {
            assert!(
                error
                    .terminal_report(lang)
                    .message
                    .contains("--acceptance='--example'")
            );
        }
    }
    let mut args = prefix.to_vec();
    args.extend(["--acceptance=-dev", "--touching", "src"]);
    assert!(
        parse_invocation(args.into_iter().map(OsString::from).collect())
            .command
            .is_ok()
    );
}

#[test]
fn submitted_text_never_reaches_diagnostics_or_debug_logs() {
    for sentinel in [
        "private-token-fixture",
        "/private/person/fixture",
        "run:private-fixture",
        "\x1b[31mprivate-fixture",
    ] {
        for args in [
            vec!["azami", sentinel],
            vec![
                "azami",
                "team",
                "show",
                "--team",
                sentinel,
                "--unknown-fixture",
            ],
            vec![
                "azami", "task", "list", "--team", "fixture", "--after", sentinel,
            ],
            vec![
                "azami", "team", "show", "--team", sentinel, "--team", sentinel,
            ],
        ] {
            let error = failure(&args);
            for lang in [Language::English, Language::Japanese] {
                let report = error.terminal_report(lang);
                assert!(!report.to_string().contains(sentinel));
                assert!(!serde_json::to_string(&report).unwrap().contains(sentinel));
            }
            assert!(!format!("{error:?}").contains(sentinel));
        }
    }
}

#[test]
fn local_and_remote_credentials_keep_classification_without_unavailable_commands() {
    for (error, reason) in [
        (
            Failure::MissingOperatorCredential,
            "missing_local_credential",
        ),
        (
            Failure::OperatorConnection(azami_client::ClientError::RemoteAuthenticationRejected),
            "remote_credential_rejected",
        ),
    ] {
        let report = error.report();
        assert_eq!(report.code, "client_authentication_failed");
        assert_eq!(report.exit_code, 12);
        assert!(!report.retry_safe);
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["diagnostic"], serde_json::json!({"reason": reason}));
        assert!(!json.to_string().contains("member show"));
    }

    let missing = Failure::MissingOperatorCredential;
    let english = missing.report();
    assert!(english.message.contains("once to run the prepared command"));
    assert!(
        english
            .message
            .contains("Never look for, request, display or transfer credentials")
    );
    assert_eq!(english.next_commands, ["azami config explain"]);
    let japanese = missing.terminal_report(Language::Japanese);
    assert!(japanese.message.contains("一度だけ"));
    assert!(
        japanese
            .message
            .contains("資格情報を探す、聞く、表示する、移す")
    );
}

#[test]
fn complete_reports_use_specific_help_and_localized_text() {
    let error = failure(&["azami", "task", "write"]);
    assert_eq!(
        serde_json::to_value(error.report()).unwrap(),
        serde_json::json!({
            "code": "invalid_arguments",
            "message": "Required arguments are missing: --kind. Allowed values: progress, result.",
            "retry_safe": false,
            "next_commands": ["azami task write --help", "azami --help"],
            "exit_code": 2,
            "diagnostic": {"reason": "missing_argument", "arguments": ["--kind"]}
        })
    );
    assert_eq!(
        error.terminal_report(Language::Japanese).to_string(),
        "invalid_arguments: 必須の引数がありません: --kind。 指定できる値: progress, result。\nretry_safe: false\nnext: azami task write --help\nnext: azami --help"
    );
    let error = failure(&["azami", "--lang", "ja", "--json", "team", "show", "--teamm"]);
    let report = error.report();
    assert!(report.message.contains("--team"));
    assert_eq!(report.diagnostic.unwrap().input_position, Some(6));
    let error = failure(&["azami", "team", "craete"]);
    assert!(error.report().message.contains("create"));
    let error = failure(&["azami", "team", "unrelated-fixture-word"]);
    assert!(!error.report().message.contains("Did you mean"));
    assert_eq!(
        error.report().next_commands,
        ["azami team --help", "azami --help"]
    );
    let error = failure(&["azami", "unrelated-fixture-word"]);
    assert_eq!(error.report().next_commands, ["azami --help"]);
}

#[test]
fn numbers_and_report_paging_keep_existing_acceptance() {
    for value in ["-1", "18446744073709551616", "private-number"] {
        let timeout = format!("--timeout={value}");
        let error = failure(&[
            "azami", "task", "wait", "task-1", "--team", "fixture", &timeout,
        ]);
        assert!(error.report().message.contains("--timeout"));
        assert!(error.report().message.contains("18446744073709551615"));
    }
    let args = [
        "azami",
        "task",
        "read",
        "task:fixture",
        "--team",
        "fixture",
        "--page-size",
        "0",
        "--page-token",
        "unusable-fixture",
    ];
    assert!(
        parse_invocation(args.into_iter().map(OsString::from).collect())
            .command
            .is_ok()
    );
}

#[test]
fn malformed_task_list_cursors_offer_a_first_page_without_dispatch() {
    let scope = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    for cursor in [
        "7".to_owned(),
        "private-cursor".to_owned(),
        format!("v2:{scope}:7"),
        format!("v1:{scope}:0"),
        format!("v1:{scope}:-1"),
        format!("v1:{scope}:9223372036854775808"),
    ] {
        let error = failure(&[
            "azami", "task", "list", "--team", "fixture", "--after", &cursor,
        ]);
        let report = error.report();
        assert_eq!(report.code, "invalid_task_list_cursor");
        assert_eq!(report.exit_code, 2);
        assert!(!report.retry_safe);
        assert_eq!(report.next_commands, ["azami task list --team='fixture'"]);
        assert!(!report.message.contains("private-cursor"));
    }
    let cursor = format!("v1:{scope}:7");
    let args = [
        "azami", "task", "list", "--team", "fixture", "--after", &cursor,
    ];
    assert!(
        parse_invocation(args.into_iter().map(OsString::from).collect())
            .command
            .is_ok()
    );
}

#[test]
fn opaque_member_binding_and_uncertain_outcomes_stay_separate() {
    use azami_client::ClientError;
    // Both unknown Run and mismatched Member already map to this opaque error.
    let error = Failure::MemberConnection(ClientError::MemberCredentialRejected);
    let json = serde_json::to_value(error.report()).unwrap();
    assert_eq!(
        json["diagnostic"],
        serde_json::json!({"reason": "member_binding_rejected"})
    );
    assert_eq!(json["exit_code"], 15);
    assert_eq!(
        json["next_commands"],
        serde_json::json!(["azami worker --help"])
    );
    for error in [
        ClientError::OutcomeUnknown,
        ClientError::DeadlineExceeded,
        ClientError::Unavailable,
        ClientError::AuthenticationFailed,
    ] {
        let failure = Failure::OperatorConnection(error);
        assert!(failure.report().diagnostic.is_none());
        assert_eq!(failure.report().exit_code, error.exit_code());
    }
}

#[test]
fn positions_follow_the_parser_boundary_and_never_identify_a_value_as_a_command() {
    for (args, position) in [
        (
            vec!["azami", "team", "show", "--team", "-", "--unrecognized"],
            5,
        ),
        (
            vec![
                "azami",
                "team",
                "show",
                "--team",
                "run",
                "--",
                "private-fixture",
                "extra-fixture",
            ],
            7,
        ),
        (
            vec![
                "azami",
                "task",
                "read",
                "fixture",
                "--team",
                "fixture",
                "extra-fixture",
            ],
            6,
        ),
    ] {
        let error = failure(&args);
        assert_eq!(
            error.report().diagnostic.unwrap().input_position,
            Some(position)
        );
    }
}

#[test]
fn repair_names_follow_renamed_command_metadata() {
    let mut root = Command::new("azami").subcommand(
        Command::new("task").subcommand(
            Command::new("create").arg(
                clap::Arg::new("acceptance")
                    .long("acceptance")
                    .required(true),
            ),
        ),
    );
    root.build();
    let args: Vec<_> = [
        "azami",
        "task",
        "create",
        "--acceptance",
        "--private-fixture",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let error = root.clone().try_get_matches_from(&args).unwrap_err();
    let detail = parse(&error, &args, &root).unwrap();
    assert_eq!(detail.help, "azami task create --help");
    assert!(
        detail
            .message(Language::English)
            .contains("--acceptance='--example'")
    );
    assert!(!format!("{detail:?}").contains("--private-fixture"));
}

#[test]
fn typed_values_do_not_receive_prose_repairs() {
    for args in [
        vec![
            "azami",
            "server",
            "start",
            "--bind-address",
            "--private-fixture",
        ],
        vec!["azami", "server", "start", "--bind-address=private-fixture"],
        vec!["azami", "task", "write", "--kind", "--private-fixture"],
        vec!["azami", "task", "write", "--kind=private-fixture"],
    ] {
        let error = failure(&args);
        for lang in [Language::English, Language::Japanese] {
            let text = error.terminal_report(lang).to_string();
            assert!(!text.contains("--example"), "{text}");
            assert!(!text.contains("private-fixture"), "{text}");
            if args[1] == "task" {
                assert!(text.contains("progress, result"), "{text}");
            }
        }
        let json = serde_json::to_value(error.report()).unwrap();
        assert!(!json.to_string().contains("--example"));
        assert_eq!(json["exit_code"], 2);
    }
}

#[test]
fn numeric_bounds_follow_zero_acceptance_and_custom_ranges() {
    for (parser, minimum, maximum) in [
        (
            clap::builder::ValueParser::from(clap::value_parser!(u64)),
            Some("0"),
            Some(u64::MAX.to_string()),
        ),
        (
            clap::value_parser!(std::num::NonZeroU32).into(),
            Some("1"),
            Some(u32::MAX.to_string()),
        ),
        (
            clap::value_parser!(u64).range(1..).into(),
            Some("1"),
            Some(u64::MAX.to_string()),
        ),
        (clap::value_parser!(u64).range(3..=10).into(), None, None),
    ] {
        let arg = clap::Arg::new("count").long("count").value_parser(parser);
        let range = numeric_range(&arg);
        assert_eq!(range.as_ref().map(|(min, _)| min.as_str()), minimum);
        assert_eq!(range.map(|(_, max)| max), maximum);
    }
}

#[test]
fn optional_values_do_not_shift_unknown_input_positions() {
    for (equals, args, position) in [
        (false, vec!["azami", "--optional", "--unknown"], 2),
        (true, vec!["azami", "--optional", "child", "--unknown"], 3),
        (
            true,
            vec!["azami", "--optional=value", "child", "--unknown"],
            3,
        ),
        (
            false,
            vec!["azami", "--optional", "value", "child", "--unknown"],
            4,
        ),
    ] {
        let mut root = Command::new("azami")
            .arg(
                clap::Arg::new("optional")
                    .long("optional")
                    .num_args(0..=1)
                    .require_equals(equals),
            )
            .subcommand(Command::new("child"));
        root.build();
        let args: Vec<_> = args.into_iter().map(OsString::from).collect();
        let error = root.clone().try_get_matches_from(&args).unwrap_err();
        let diagnostic = parse(&error, &args, &root).unwrap();
        assert_eq!(diagnostic.detail.input_position, Some(position));
        assert!(diagnostic.value_option.is_none());
        if position >= 3 {
            assert_eq!(diagnostic.help, "azami child --help");
        }
    }
}

#[test]
fn corrected_typed_values_parse_without_dispatch_or_mutation() {
    for args in [
        vec!["azami", "server", "start", "--bind-address", "127.0.0.1"],
        vec!["azami", "server", "start", "--bind-address", "::1"],
        vec![
            "azami",
            "task",
            "write",
            "--team",
            "fixture",
            "--task",
            "task:fixture",
            "--kind",
            "progress",
        ],
        vec![
            "azami",
            "task",
            "write",
            "--team",
            "fixture",
            "--task",
            "assignment:fixture",
            "--kind",
            "result",
        ],
        vec![
            "azami",
            "task",
            "list",
            "--team",
            "fixture",
            "--after",
            "v1:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef:1",
        ],
    ] {
        for language in ["en", "ja"] {
            let mut localized = vec!["azami", "--lang", language, "--json"];
            localized.extend_from_slice(&args[1..]);
            assert!(
                parse_invocation(localized.into_iter().map(OsString::from).collect())
                    .command
                    .is_ok(),
                "{args:?}"
            );
        }
    }
    let mut root = Command::new("azami").arg(
        clap::Arg::new("count")
            .long("count")
            .value_parser(clap::value_parser!(std::num::NonZeroU32)),
    );
    root.build();
    let bad: Vec<_> = ["azami", "--count", "0"]
        .into_iter()
        .map(OsString::from)
        .collect();
    let error = root.clone().try_get_matches_from(&bad).unwrap_err();
    let repair = parse(&error, &bad, &root).unwrap();
    assert!(repair.message(Language::English).contains("from 1 through"));
    assert!(repair.message(Language::Japanese).contains("1以上"));
    assert!(root.try_get_matches_from(["azami", "--count", "1"]).is_ok());
}

#[test]
fn repair_next_commands_parse_against_the_integrated_command_tree() {
    use clap::Parser;

    let failures = [
        failure(&["azami", "task", "write"]),
        failure(&["azami", "team", "craete"]),
        failure(&["azami", "server", "start", "--bind-address=invalid-fixture"]),
        failure(&["azami", "task", "write", "--kind=invalid-fixture"]),
        failure(&["azami", "task", "list", "--after=invalid-fixture"]),
        Failure::MissingOperatorCredential,
        Failure::MemberConnection(azami_client::ClientError::MemberCredentialRejected),
        Failure::OperatorConnection(azami_client::ClientError::RemoteAuthenticationRejected),
    ];
    for failure in failures {
        for language in [Language::English, Language::Japanese] {
            for command in failure.terminal_report(language).next_commands {
                match crate::Cli::try_parse_from(command.split_whitespace()) {
                    Ok(_) => {}
                    Err(error) => assert_eq!(
                        error.kind(),
                        clap::error::ErrorKind::DisplayHelp,
                        "{command}: {error}",
                    ),
                }
            }
        }
    }
}
