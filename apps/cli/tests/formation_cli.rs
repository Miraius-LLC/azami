use std::ffi::OsString;

use std::cell::Cell;

use azami_cli::{
    Failure, RunSubcommand, operator_client, write_run_end_notice_result, write_run_end_result,
};
use azami_client::ClientError;
#[cfg(unix)]
use azami_config::CredentialScope;
use azami_config::{
    CredentialKeyring, CredentialStore, CredentialTarget, Environment, Invocation, KeyringError,
    ResolveInputs, SecretString, resolve,
};
use azami_i18n::Language;

use clap::{CommandFactory, Parser, error::ErrorKind};

struct NoKeyring;

impl CredentialKeyring for NoKeyring {
    fn read(&self, _: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
        Ok(None)
    }

    fn write(&self, _: &CredentialTarget, _: &SecretString) -> Result<(), KeyringError> {
        Err(KeyringError::Unavailable)
    }
}

#[test]
fn missing_formation_server_origin_uses_the_display_language() {
    let environment = Environment::default();
    let invocation = Invocation::default();
    let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
    let store = CredentialStore::new(None, NoKeyring);
    let failure = operator_client(&settings, &store, None, None, true)
        .err()
        .unwrap();
    let english = failure.report();
    let japanese = failure.terminal_report(Language::Japanese);
    assert_eq!(english.code, "invalid_configuration");
    assert_eq!(english.exit_code, 78);
    assert!(!english.retry_safe);
    assert_eq!(english.next_commands, ["azami config explain"]);
    assert_eq!(japanese.code, english.code);
    assert_eq!(japanese.exit_code, english.exit_code);
    assert_eq!(japanese.retry_safe, english.retry_safe);
    assert_eq!(japanese.next_commands, english.next_commands);
    assert!(english.message.contains("Set server_url"));
    assert!(
        japanese.message.contains("設定してください"),
        "{}",
        japanese.message
    );
    assert!(!japanese.message.contains("Set server_url"));
}

#[test]
fn uses_the_enrolled_client_for_the_resolved_origin_only() {
    let directory = tempfile::tempdir().unwrap();
    let store = CredentialStore::new(Some(directory.path().join("credentials")), NoKeyring);
    let environment = Environment::default();
    let invocation = Invocation {
        server_url: Some("https://operator.example.test".into()),
        ..Invocation::default()
    };
    let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();

    #[cfg(unix)]
    {
        let other =
            CredentialTarget::new("https://other.example.test", CredentialScope::Client).unwrap();
        let worker =
            CredentialTarget::new("https://operator.example.test", CredentialScope::Worker)
                .unwrap();
        for target in [&other, &worker] {
            store
                .save_enrollment(target, Ok(SecretString::from("fixture-other")))
                .unwrap();
        }
    }

    let failure = operator_client(&settings, &store, None, None, cfg!(unix))
        .err()
        .unwrap();
    let failure = failure.report();
    assert_eq!(failure.code, "client_authentication_failed");
    assert!(!failure.retry_safe);
    assert_eq!(
        serde_json::to_value(&failure).unwrap()["diagnostic"]["reason"],
        "missing_local_credential"
    );
    assert!(failure.message.contains("Member seat"));

    #[cfg(unix)]
    {
        let target =
            CredentialTarget::new("https://operator.example.test", CredentialScope::Client)
                .unwrap();
        store
            .save_enrollment(&target, Ok(SecretString::from("fixture-operator")))
            .unwrap();
        assert!(operator_client(&settings, &store, None, None, true).is_ok());
    }
    #[cfg(not(unix))]
    {
        let failure = operator_client(&settings, &store, None, None, true)
            .err()
            .unwrap();
        let failure = failure.report();
        assert_eq!(failure.code, "local_protected_state_unsupported");
        assert_eq!(failure.exit_code, 69);
        assert!(!failure.retry_safe);
        assert!(!directory.path().join("credentials").exists());
    }
}

#[test]
fn reads_explicit_input_before_the_environment_and_never_falls_back_after_rejection() {
    let environment = Environment::default();
    let invocation = Invocation {
        server_url: Some("https://operator.example.test".into()),
        ..Invocation::default()
    };
    let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
    let store = CredentialStore::new(None, NoKeyring);
    let mut valid = b"fixture-stdin\n".as_slice();
    assert!(
        operator_client(
            &settings,
            &store,
            Some(&mut valid),
            Some(OsString::new()),
            false
        )
        .is_ok()
    );

    let mut invalid = b"private fixture value\n".as_slice();
    let failure = operator_client(
        &settings,
        &store,
        Some(&mut invalid),
        Some("fixture-environment".into()),
        true,
    )
    .err()
    .unwrap();
    let failure = failure.report();
    assert_eq!(failure.code, "invalid_configuration");
    assert!(!failure.message.contains("private fixture value"));
}

#[test]
fn missing_endpoint_rejects_before_looking_up_credentials() {
    struct ReadCounter<'a>(&'a Cell<u32>);
    impl CredentialKeyring for ReadCounter<'_> {
        fn read(&self, _: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
            self.0.set(self.0.get() + 1);
            Ok(None)
        }

        fn write(&self, _: &CredentialTarget, _: &SecretString) -> Result<(), KeyringError> {
            unreachable!()
        }
    }

    let environment = Environment::default();
    let invocation = Invocation::default();
    let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
    let reads = Cell::new(0);
    let store = CredentialStore::new(None, ReadCounter(&reads));
    let failure = operator_client(&settings, &store, None, None, true)
        .err()
        .unwrap();
    let failure = failure.report();
    assert_eq!(failure.code, "invalid_configuration");
    assert_eq!(reads.get(), 0);
}

#[derive(Debug, Parser)]
struct FormationCli {
    #[command(subcommand)]
    command: RunSubcommand,
}

#[test]
fn parses_run_end_and_derives_its_help() {
    let invocation =
        FormationCli::try_parse_from(["azami team", "close", "--team", "run-1"]).unwrap();
    assert!(matches!(
        invocation.command,
        RunSubcommand::End { run, command_id: None, .. } if run.as_deref() == Some("run-1")
    ));
    let retry = FormationCli::try_parse_from([
        "azami team",
        "close",
        "--team",
        "run-1",
        "--command-id",
        "end-1",
    ])
    .unwrap();
    assert!(matches!(
        retry.command,
        RunSubcommand::End { run, command_id: Some(command_id), .. }
            if run.as_deref() == Some("run-1") && command_id == "end-1"
    ));
    let help = FormationCli::try_parse_from(["azami team", "close", "--help"]).unwrap_err();
    assert_eq!(help.kind(), ErrorKind::DisplayHelp);
    assert!(help.to_string().contains("--team"));
    FormationCli::command().debug_assert();
}

#[test]
fn parses_panes_before_a_run_and_rejects_seating_options() {
    #[derive(clap::Parser)]
    struct PaneCli {
        #[command(subcommand)]
        command: azami_cli::PaneCommand,
    }
    let invocation = PaneCli::try_parse_from(["azami pane", "list"]).unwrap();
    assert!(matches!(
        invocation.command,
        azami_cli::PaneCommand::List { .. }
    ));
    for option in ["--team", "--seat", "--command-id"] {
        assert!(PaneCli::try_parse_from(["azami pane", "list", option, "value"]).is_err());
    }
    let help = PaneCli::try_parse_from(["azami pane", "list", "--help"])
        .err()
        .unwrap();
    assert_eq!(help.kind(), ErrorKind::DisplayHelp);
    assert!(help.to_string().contains("list"));
}

#[test]
fn abandon_input_requires_its_own_reasoned_intent() {
    let args = [
        "azami team",
        "abandon-input",
        "--command-id",
        "abandon-1",
        "--team",
        "run-1",
        "--delivery",
        "delivery-1",
    ];
    assert_eq!(
        FormationCli::try_parse_from(args).unwrap_err().kind(),
        ErrorKind::MissingRequiredArgument
    );
    assert!(
        FormationCli::try_parse_from(args.into_iter().chain(["--reason", "worker offline"]))
            .is_ok()
    );
    assert!(FormationCli::try_parse_from(args.into_iter().chain(["--reason", "  "])).is_err());
    assert!(
        FormationCli::try_parse_from([
            "azami team",
            "close",
            "--team",
            "run-1",
            "--reason",
            "worker offline",
        ])
        .is_err()
    );
}

#[test]
fn uncertain_input_abandonment_suggests_read_only_status() {
    let status = "azami team show --team='run-1'";
    let failure = Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "abandon-input",
        command_id: Some("abandon-input-1".into()),
        inspect_command: Some(status.into()),
    };
    let report = failure.report();
    assert_eq!(report.code, "client_outcome_unknown");
    assert!(!report.retry_safe);
    assert_eq!(report.next_commands, [status]);
}

#[test]
fn parses_a_single_run_seating_intent_without_raw_observation_arguments() {
    let start = FormationCli::try_parse_from([
        "azami team",
        "create",
        "test-team",
        "--formation",
        "team.toml",
        "--seat",
        "lead=member@Editor",
        "--seat",
        "review=reviewer@Review",
    ])
    .unwrap();
    assert!(matches!(start.command, RunSubcommand::Start { seats, .. } if seats.len() == 2));
    #[derive(Parser)]
    struct MemberCli {
        #[command(subcommand)]
        command: azami_cli::member_current::MemberCommand,
    }
    let seat = MemberCli::try_parse_from(["azami member", "delete", "reviewer", "--team", "run-1"])
        .unwrap();
    assert!(matches!(
        seat.command,
        azami_cli::member_current::MemberCommand::Delete(_)
    ));
    for args in [
        &["azami team", "create", "--formation", "team.toml"][..],
        &[
            "azami team",
            "seat",
            "--team",
            "run-1",
            "--seat",
            "review=member",
        ],
        &["azami team", "seat", "--team", "run-1", "--pane-id", "pane"],
        &["azami team", "seat", "--team", "run-1", "close"],
    ] {
        assert!(
            FormationCli::try_parse_from(args.iter().copied()).is_err(),
            "{args:?}"
        );
    }
}

#[test]
fn uncertain_member_writes_offer_read_only_status_for_the_same_member() {
    let status = "azami team show --team='run-1'";
    for command in ["assign", "report", "close"] {
        for (error, exit_code) in [
            (ClientError::OutcomeUnknown, 9),
            (ClientError::DeadlineExceeded, 7),
            (ClientError::Unavailable, 8),
        ] {
            let failure = Failure::RunWrite {
                error,
                subcommand: command,
                command_id: Some("write-1".into()),
                inspect_command: Some(status.into()),
            };
            let json = serde_json::to_value(failure.report()).unwrap();
            assert_eq!(json["code"], error.code());
            assert_eq!(json["exit_code"], exit_code);
            assert_eq!(json["retry_safe"], false);
            assert_eq!(json["next_commands"], serde_json::json!([status]));
            let japanese = failure.terminal_report(Language::Japanese);
            assert_eq!(japanese.next_commands, [status]);
            assert!(japanese.message.contains("write-1"));
        }
    }
}

#[test]
fn uncertain_team_close_guides_the_operator_to_team_show() {
    let command = "azami team close --team='run-1' --command-id='end-1'";
    let status = "azami team show --team='run-1'";
    let failure = Failure::RunEnd {
        unconfirmed_correction_roles: Vec::new(),
        command_id: "end-1".into(),
        error: Box::new(ClientError::OutcomeUnknown),
        inspect_command: status.into(),
        retry_command: command.into(),
    };
    let report = failure.report();
    assert_eq!(report.code, "client_outcome_unknown");
    assert_eq!(report.exit_code, 9);
    assert!(!report.retry_safe);
    assert_eq!(report.next_commands, [status]);
    assert!(report.message.contains("team show"));
    let japanese = failure.terminal_report(Language::Japanese);
    assert!(japanese.message.contains("team show"));
    assert_eq!(japanese.code, report.code);
    assert_eq!(japanese.exit_code, report.exit_code);
    assert_eq!(japanese.retry_safe, report.retry_safe);
    assert_eq!(japanese.next_commands, report.next_commands);

    let json = serde_json::to_value(failure.report()).unwrap();
    assert_eq!(json["code"], "client_outcome_unknown");
    assert_eq!(json["exit_code"], 9);
    assert_eq!(json["retry_safe"], false);
    assert_eq!(json["next_commands"], serde_json::json!([status]));
}

#[test]
fn safe_run_end_retries_preserve_the_original_command_id() {
    let command = "azami team close --team='run-1' --command-id='end-1'";
    for (error, exit_code) in [
        (ClientError::DeadlineExceeded, 7),
        (ClientError::Unavailable, 8),
    ] {
        let failure = Failure::RunEnd {
            unconfirmed_correction_roles: Vec::new(),
            command_id: "end-1".into(),
            error: Box::new(error),
            inspect_command: "azami team show --team='run-1'".into(),
            retry_command: command.into(),
        };
        let report = failure.report();
        assert!(report.retry_safe);
        assert_eq!(report.exit_code, exit_code);
        assert_eq!(report.next_commands, [command]);
    }
}

#[test]
fn operator_connection_failure_suggests_configuration_without_retrying() {
    let failure = Failure::OperatorConnection(ClientError::AuthenticationFailed);
    assert_eq!(failure.report().next_commands, ["azami config explain"]);
    assert!(!failure.report().retry_safe);
}

#[test]
fn run_end_success_localizes_terminal_output_and_preserves_json() {
    let mut results = Vec::new();
    for (language, terminal) in [
        (Language::English, "Ended Team run-1 (command end-1).\n"),
        (
            Language::Japanese,
            "Team run-1 を終了しました（コマンド ID: end-1）。\n",
        ),
    ] {
        let mut output = Vec::new();
        write_run_end_result(&mut output, "run-1", "end-1", false, language).unwrap();
        assert_eq!(output, terminal.as_bytes());

        let mut output = Vec::new();
        write_run_end_result(&mut output, "run-1", "end-1", true, language).unwrap();
        results.push(output);
    }
    assert_eq!(results[0], results[1]);
    let result: serde_json::Value = serde_json::from_slice(&results[0]).unwrap();
    assert_eq!(result["result"]["team_id"], "run-1");
    assert_eq!(result["result"]["command_id"], "end-1");
}

#[test]
fn closure_without_a_fresh_notice_result_explains_why() {
    for (reported, state, text) in [
        (
            None,
            "unsupported",
            "この Server は席への知らせに対応していないため、知らせていません",
        ),
        (
            Some(false),
            "replayed",
            "解散は済みました。席ごとの知らせの結果は分かりません",
        ),
    ] {
        let response = azami_client::EndRunResponse {
            run_id: "run:fixture".into(),
            closure_notices_reported: reported,
            ..Default::default()
        };
        let mut output = Vec::new();
        write_run_end_notice_result(
            &mut output,
            &response,
            "end-fixture",
            false,
            Language::Japanese,
        )
        .unwrap();
        assert!(String::from_utf8(output).unwrap().contains(text));
        let mut output = Vec::new();
        write_run_end_notice_result(
            &mut output,
            &response,
            "end-fixture",
            true,
            Language::Japanese,
        )
        .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(report["result"]["closure_notice_status"], state);
        assert!(report["result"].get("unconfirmed_notice_roles").is_none());
    }
}
