use super::*;

#[test]
fn formation_server_outage_points_to_the_server_in_both_languages() {
    let failure = Failure::MemberConnection(ClientError::Unavailable);
    for (language, prefix) in [
        (Language::English, "Cannot reach the Azami server"),
        (Language::Japanese, "Azami のサーバーにつながらない"),
    ] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "client_unavailable");
        assert_eq!(report.exit_code, 8);
        assert_eq!(report.next_commands, ["azami server show"]);
        assert!(report.message.starts_with(prefix), "{}", report.message);
    }
}

#[test]
fn protected_storage_refusal_retains_its_public_classification() {
    let failure = Failure::LocalProtectedStateUnsupported {
        next_command: "azami setup --help",
    };
    let report = failure.report();
    assert_eq!(report.code, "local_protected_state_unsupported");
    assert_eq!(report.exit_code, 69);
    assert!(!report.retry_safe);
    assert!(report.message.contains("Linux or macOS"));
    assert!(
        failure
            .terminal_report(Language::Japanese)
            .message
            .contains("Linux または macOS")
    );
}

#[test]
fn enrollment_approval_refusal_points_to_local_administration() {
    use azami_client::code_enrollment::{CodeEnrollmentError, Refusal};

    let failure = Failure::CodeEnrollment {
        error: CodeEnrollmentError::Refused {
            reason: Refusal::AuthorityRejected,
            retry_after_ms: None,
        },
        next: "azami server node add --help".into(),
        approving: true,
    };
    for (language, token) in [
        (Language::English, "the Server account"),
        (Language::Japanese, "Server を動かすアカウント"),
    ] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "code_enrollment_authority_rejected");
        assert_eq!(report.exit_code, 6);
        assert!(!report.retry_safe);
        assert_eq!(report.next_commands, ["azami server node add --help"]);
        for expected in [token, "azami server node add"] {
            assert!(report.message.contains(expected), "{}", report.message);
        }
    }
}

#[test]
fn missing_role_addition_names_the_capability_without_dating_the_server() {
    let failure = Failure::RunWrite {
        error: ClientError::HandshakeMismatch {
            local: (1, 1),
            peer: Some((1, 1)),
            missing: Some(azami_client::HandshakeCapability::RoleAddition),
        },
        subcommand: "member-add",
        command_id: Some("seat-fixture".into()),
        inspect_command: None,
    };
    for (language, action, older) in [
        (
            Language::English,
            "or has disabled it in its settings",
            "older",
        ),
        (Language::Japanese, "設定で止めています", "古い"),
    ] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "client_protocol_incompatible");
        assert_eq!(report.exit_code, 13);
        assert!(!report.retry_safe);
        assert_eq!(report.next_commands, ["azami --version"]);
        assert!(report.message.contains("formation.role-addition"));
        assert!(report.message.contains(action));
        assert!(!report.message.contains("1–1"));
        assert!(!report.message.contains(older));
        let message = report.message.clone();
        let json = serde_json::to_value(report).unwrap();
        assert_eq!(json["code"], "client_protocol_incompatible");
        assert_eq!(json["exit_code"], 13);
        assert_eq!(json["retry_safe"], false);
        assert_eq!(
            json["next_commands"],
            serde_json::json!(["azami --version"])
        );
        assert_eq!(json["message"], message);
    }
}

#[test]
fn handshake_version_guidance_requires_valid_disjoint_ranges() {
    for (peer, english, japanese) in [
        (
            Some((1, 1)),
            "Server is older",
            "Server を新しい版に入れ替えてください",
        ),
        (Some((1, 2)), "Cannot tell", "特定できません"),
        (Some((4, 3)), "Cannot tell", "特定できません"),
        (None, "Cannot tell", "特定できません"),
    ] {
        let failure = Failure::MemberConnection(ClientError::HandshakeMismatch {
            local: (2, 2),
            peer,
            missing: None,
        });
        for (language, expected) in [(Language::English, english), (Language::Japanese, japanese)] {
            let report = failure.terminal_report(language);
            assert_eq!(report.code, "client_protocol_incompatible");
            assert_eq!(report.exit_code, 13);
            assert!(!report.retry_safe);
            assert_eq!(report.next_commands, ["azami --version"]);
            assert!(report.message.contains(expected), "{}", report.message);
            assert!(!report.message.contains("2–2"));
            if let Some((1, 2)) = peer {
                assert!(report.message.contains("1–2"));
            }
        }
    }
}

#[test]
fn renders_localized_terminal_and_canonical_json_from_the_same_failure() {
    let failure = Failure::Worker {
        error: ClientError::RemoteAuthenticationRejected,
        retry_command: None,
    };
    let english = failure.report();
    let japanese = failure.terminal_report(Language::Japanese);
    assert_eq!(japanese.code, english.code);
    assert_eq!(japanese.exit_code, english.exit_code);
    assert_eq!(japanese.retry_safe, english.retry_safe);
    assert_eq!(japanese.next_commands, english.next_commands);
    assert_eq!(english.code, "client_authentication_failed");
    assert_eq!(english.next_commands, ["azami setup --help"]);
    assert!(japanese.message.contains("資格情報"));
    assert!(english.message.contains("credential"));

    let mut output = Vec::new();
    crate::write_json(&mut output, &english).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(json["message"], english.message);
    assert_eq!(json["exit_code"], 12);
}

#[test]
fn classifies_connection_failures_with_stable_cli_exit_codes() {
    use ClientError::*;

    for (error, exit_code, next) in [
        (InvalidConfiguration, 78, "azami config show"),
        (EndpointRejected, 10, "azami config show"),
        (TlsFailed, 11, "azami config show"),
        (AuthenticationFailed, 12, "azami config show"),
        (ProtocolIncompatible, 13, "azami --version"),
        (ServerErrorUnknown, 14, "azami --version"),
        (MemberCredentialRejected, 15, "azami team show --help"),
    ] {
        let failure = Failure::Client {
            error,
            retry_command: None,
            inspect_command: None,
        };
        let report = failure.report();
        assert_eq!(report.code, error.code());
        assert_eq!(report.exit_code, exit_code);
        assert_eq!(report.next_commands, [next]);
        use clap::Parser as _;
        match crate::Cli::try_parse_from(next.split_whitespace()) {
            Ok(_) => {}
            Err(error) => assert!(
                matches!(
                    error.kind(),
                    clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
                ),
                "{next}: {error}"
            ),
        }
        assert!(!report.retry_safe);
        assert!(!report.message.is_empty());
        if error == InvalidConfiguration {
            assert_eq!(report.message, "The client settings are invalid.");
            assert_eq!(
                failure.terminal_report(Language::Japanese).message,
                "クライアント設定が無効です。"
            );
        }
    }
}

#[test]
fn only_offers_a_retry_when_the_caller_can_preserve_the_original_operation() {
    for (error, exit_code) in [
        (ClientError::DeadlineExceeded, 7),
        (ClientError::Unavailable, 8),
        (ClientError::OutcomeUnknown, 9),
    ] {
        let retry = "azami team create";
        let inspect = "azami team show --help";
        let failure = Failure::Client {
            error,
            retry_command: Some(retry.to_owned()),
            inspect_command: Some(inspect.to_owned()),
        };
        let report = failure.report();
        assert_eq!(report.code, error.code());
        assert_eq!(report.exit_code, exit_code);
        assert_eq!(report.retry_safe, error.retry_safe());
        assert_eq!(
            report.next_commands,
            [if error.retry_safe() { retry } else { inspect }]
        );
    }

    let failure = Failure::Client {
        error: ClientError::Unavailable,
        retry_command: None,
        inspect_command: Some("azami team show --help".to_owned()),
    };
    let report = failure.report();
    assert!(!report.retry_safe);
    assert_eq!(report.next_commands, ["azami team show --help"]);
}

#[test]
fn readiness_report_and_worker_store_diagnostics_preserve_their_outputs() {
    for (failure, code, retry_safe, next, exit_code, english, japanese) in [
        (
            Failure::ReadinessStarting {
                retry_command: "azami server show".into(),
            },
            "readiness_starting",
            true,
            "azami server show",
            16,
            "The server is starting. Wait for Server listening in the server log, then retry with the same settings.",
            "サーバーは起動中です。ログに Server listening が表示されてから、同じ設定で再試行してください。",
        ),
        (
            Failure::LedgerReaderRegistrationTimedOut {
                budget_seconds: "10".into(),
                stage: "commit",
                retry_command: Some("azami server start --config 'fixture.toml'".into()),
            },
            "ledger_reader_registration_timeout",
            true,
            "azami server start --config 'fixture.toml'",
            124,
            "Ledger reader registration timed out after 10 seconds during commit. If SQLite is busy, wait for the active transaction to finish, then retry with the same settings.",
            "台帳の reader 登録が commit の段階で 10 秒の上限に達しました。SQLite が使用中の場合は、実行中のトランザクションが終了してから同じ設定で再試行してください。",
        ),
        (
            Failure::ReportRetry {
                error: ClientError::DeadlineExceeded,
                retry_command: "azami task write --team='fixture-run' --as-member='fixture-member' 'fixture-assignment' --kind=result --command-id='fixture-report'".into(),
            },
            "client_deadline_exceeded",
            true,
            "azami task write --team='fixture-run' --as-member='fixture-member' 'fixture-assignment' --kind=result --command-id='fixture-report'",
            7,
            "The server call exceeded its deadline. Retry from the currently seated conversation. Use the same Command ID and pass the original Report body on standard input. If the command shows TASK_ID, replace it with the ID from azami task list.",
            "サーバー呼び出しが期限を超えました。 現在その席にいる会話から、同じ Command ID と Report 本文で再試行してください。本文は標準入力で渡します。 コマンドに TASK_ID があれば、azami task list で出た ID に置き換えてください。",
        ),
        (
            Failure::ReportInput,
            "invalid_arguments",
            false,
            "azami task write --help",
            2,
            "The Report body on standard input is empty or contains only whitespace. Supply nonempty UTF-8 text.",
            "標準入力の報告本文が空か、空白だけです。空でない UTF-8 の本文を渡してください。",
        ),
        (
            Failure::ReportInputUnreadable,
            "invalid_arguments",
            false,
            "azami task write --help",
            2,
            "Could not read the Report body from standard input. Check that the input file or pipe is readable, then submit the Report again.",
            "標準入力から報告本文を読み取れませんでした。入力元のファイルやパイプを読み取れるか確認し、報告を送り直してください。",
        ),
        (
            Failure::ReportInputEncoding,
            "invalid_arguments",
            false,
            "azami task write --help",
            2,
            "The Report body on standard input is not valid UTF-8. Convert it to UTF-8, then submit the Report again.",
            "標準入力の報告本文が正しい UTF-8 ではありません。UTF-8 に変換して報告を送り直してください。",
        ),
        (
            Failure::WorkerCredentialStore,
            "invalid_configuration",
            false,
            "azami setup --help",
            78,
            if cfg!(windows) {
                "The Worker credential store could not be accessed. Use the Windows account that enrolled the Worker, and check access to Windows Credential Manager and the protected directory under LOCALAPPDATA."
            } else {
                "The Worker credential store could not be accessed. Check the Worker account's HOME or XDG_DATA_HOME and ensure that the credential file and directory are owner-only."
            },
            if cfg!(windows) {
                "Worker の資格情報の保存先にアクセスできませんでした。登録に使った Windows アカウントで Worker を実行し、Windows 資格情報マネージャーと LOCALAPPDATA 配下の保護されたディレクトリへのアクセスを確認してください。"
            } else {
                "Worker の資格情報の保存先にアクセスできませんでした。Worker の実行ユーザーの HOME または XDG_DATA_HOME を確認し、資格ファイルと保存先を所有者だけがアクセスできる状態にしてください。"
            },
        ),
    ] {
        for (language, message) in [(Language::English, english), (Language::Japanese, japanese)] {
            let report = failure.terminal_report(language);
            assert_eq!(report.exit_code, exit_code);
            assert_eq!(
                report.to_string(),
                format!("{code}: {message}\nretry_safe: {retry_safe}\nnext: {next}")
            );
        }

        let mut output = Vec::new();
        crate::write_json(&mut output, &failure.report()).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output).unwrap(),
            serde_json::json!({
                "code": code,
                "message": english,
                "retry_safe": retry_safe,
                "next_commands": [next],
                "exit_code": exit_code,
            }),
        );
    }
}

#[test]
fn unconfirmed_plugin_worker_stop_guides_the_user_to_repeat_uninstall() {
    let failure = Failure::PluginWorkerStopUnconfirmed {
        next: "azami plugin uninstall herdr".into(),
        source: ServiceFailure::StopTimeout,
    };
    for (language, instruction) in [
        (Language::English, "from the terminal where it was started"),
        (Language::Japanese, "Worker を起動した端末で停止"),
    ] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "plugin_worker_stop_unconfirmed");
        assert_eq!(report.next_commands, ["azami plugin uninstall herdr"]);
        assert!(report.message.contains(instruction));
    }
}

#[test]
fn member_verification_has_localized_value_free_guidance_and_parseable_commands() {
    use MemberBindingFailure as Stage;
    use clap::Parser as _;
    use serde_json::json;

    for (failure, reason, code, exit, next, english, japanese) in [
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::NoPaneContext)),
            "member_pane_context_missing",
            "client_member_credential_rejected",
            15,
            "azami member show --help",
            "retry from that seated conversation",
            "着席している会話から実行し直してください",
        ),
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::ObservationMissing)),
            "member_observation_unavailable",
            "client_member_credential_rejected",
            15,
            "azami node show",
            "Check the active Worker",
            "稼働中の Worker",
        ),
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::ObservationUnavailable(
                None,
            ))),
            "member_observation_unavailable",
            "client_unavailable",
            8,
            "azami node show",
            "verification stopped at observation",
            "着席確認は観察段階で止まりました",
        ),
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::BindingChanged)),
            "member_binding_changed",
            "client_member_credential_rejected",
            15,
            "azami member show",
            "binding changed",
            "結び付きが変わった",
        ),
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::CallerSessionMismatch)),
            "member_caller_session_mismatch",
            "client_member_credential_rejected",
            15,
            "azami member show",
            "wait for the Worker to observe it again, then run azami member show",
            "Worker の観測が更新されたら、azami member show を実行",
        ),
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::PreparationExpired)),
            "member_preparation_expired",
            "client_member_credential_rejected",
            15,
            "azami member show",
            "preparation expired",
            "準備が期限切れ",
        ),
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::PreparationTimedOut)),
            "member_preparation_timed_out",
            "client_deadline_exceeded",
            7,
            "azami node show",
            "could not confirm the Member credential preparation response",
            "準備の応答を期限内に確認できませんでした",
        ),
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::ExchangeTimedOut)),
            "member_exchange_timed_out",
            "client_deadline_exceeded",
            7,
            "azami node show",
            "could not confirm the Member credential exchange response",
            "交換の応答を期限内に確認できませんでした",
        ),
        (
            Failure::MemberConnection(ClientError::MemberBinding(Stage::VerificationTimedOut(
                None,
            ))),
            "member_verification_timed_out",
            "client_deadline_exceeded",
            7,
            "azami member show",
            "Verifying the Member seat timed out",
            "Member の席の確認が期限を超えました",
        ),
        (
            Failure::MemberPreparationTimedOut {
                deadline: std::time::Instant::now(),
            },
            "member_verification_timed_out",
            "client_deadline_exceeded",
            7,
            "azami member show",
            "Verifying the Member seat timed out",
            "Member の席の確認が期限を超えました",
        ),
    ] {
        let diagnostic = failure.report();
        let localized = failure.terminal_report(Language::Japanese);
        assert!(diagnostic.message.contains(english), "{diagnostic}");
        assert!(localized.message.contains(japanese), "{localized}");
        if matches!(
            failure,
            Failure::MemberConnection(ClientError::MemberBinding(Stage::NoPaneContext))
        ) {
            for (report, guidance) in [
                (
                    &diagnostic,
                    "Use a regular terminal on macOS or Linux, or a Herdr pane on Windows.",
                ),
                (
                    &localized,
                    "macOS・Linux では通常の端末、Windows では Herdr の窓を使います。",
                ),
            ] {
                assert!(report.message.contains("azami agent create codex"));
                assert!(!report.message.contains("azami node add"));
                assert!(!report.message.contains("azami node delete"));
                assert!(report.message.contains(guidance), "{report}");
            }
        } else if matches!(
            failure,
            Failure::MemberConnection(ClientError::MemberBinding(Stage::ObservationMissing))
        ) {
            for report in [&diagnostic, &localized] {
                assert!(report.message.contains("azami node show"));
                assert!(!report.message.contains("azami node delete"));
                assert!(!report.message.contains("azami node add SERVER"));
            }
        } else if next == "azami node show" {
            for report in [&diagnostic, &localized] {
                assert!(report.message.contains(next), "{report}");
            }
            for phrase in ["For a managed Worker", "For a manually started Worker"] {
                assert!(diagnostic.message.contains(phrase), "{diagnostic}");
            }
            for phrase in ["管理下の Worker は", "手動で起動した Worker はその出力で"]
            {
                assert!(localized.message.contains(phrase), "{localized}");
            }
        }
        assert_eq!(localized.next_commands, diagnostic.next_commands);
        assert_eq!(localized.code, code);
        assert_eq!(localized.exit_code, exit);
        let retry_safe = matches!(
            failure,
            Failure::MemberConnection(ClientError::MemberBinding(Stage::ObservationUnavailable(
                None
            ))) | Failure::MemberConnection(ClientError::MemberBinding(
                Stage::VerificationTimedOut(None)
            ))
        );
        assert_eq!(localized.retry_safe, retry_safe);
        let parsed = crate::Cli::try_parse_from(next.split_whitespace());
        // Worker status is available on platforms with a native service adapter.
        if !cfg!(any(target_os = "macos", target_os = "linux", windows))
            && next == "azami node show"
        {
            assert_eq!(
                parsed.err().unwrap().kind(),
                clap::error::ErrorKind::InvalidSubcommand
            );
        } else if next.ends_with(" --help") {
            assert!(matches!(
                parsed,
                Err(error) if error.kind() == clap::error::ErrorKind::DisplayHelp
            ));
        } else {
            parsed.unwrap();
        }

        let mut output = Vec::new();
        crate::write_json(&mut output, &diagnostic).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output).unwrap(),
            json!({
                "code": code,
                "exit_code": exit,
                "retry_safe": retry_safe,
                "message": diagnostic.message,
                "next_commands": if (retry_safe && next == "azami node show") || reason == "member_pane_context_missing" { vec![next] } else { vec![next, "azami worker --help"] },
                "diagnostic": { "reason": reason },
            })
        );
    }

    for (language, message) in [
        (
            Language::English,
            "Verifying the Member seat timed out before the binding could be confirmed. Check the current agent session and Worker connection, then run azami member show.",
        ),
        (
            Language::Japanese,
            "結び付きが確認できる前に、Member の席の確認が期限を超えました。現在のエージェントのセッションと Worker の接続を確認し、azami member show を実行してください。",
        ),
    ] {
        assert_eq!(
            (Failure::MemberPreparationTimedOut {
                deadline: std::time::Instant::now()
            })
            .terminal_report(language)
            .to_string(),
            format!(
                "client_deadline_exceeded: {message}\nretry_safe: false\nnext: azami member show\nnext: azami worker --help"
            ),
        );
    }
}

#[test]
fn ledger_reader_timeout_does_not_offer_a_lossy_retry_command() {
    let failure = Failure::LedgerReaderRegistrationTimedOut {
        budget_seconds: "10".into(),
        stage: "begin_write_transaction",
        retry_command: None,
    };
    let report = failure.report();
    assert_eq!(report.code, "ledger_reader_registration_timeout");
    assert!(!report.retry_safe);
    assert_eq!(report.next_commands, ["azami server --help"]);
}

#[test]
fn hook_conflicts_offer_help_for_the_intended_operation() {
    for (failure, next, partial) in [
        (
            Failure::HookInstallConflict,
            "azami hooks install --help",
            false,
        ),
        (
            Failure::HookUninstallConflict,
            "azami hooks uninstall --help",
            false,
        ),
        (
            Failure::CodexHookInstallConflictAfterClaude,
            "azami hooks install --help",
            true,
        ),
        (
            Failure::CodexHookUninstallConflictAfterClaude,
            "azami hooks uninstall --help",
            true,
        ),
    ] {
        let english = failure.report();
        let japanese = failure.terminal_report(Language::Japanese);
        for report in [&english, &japanese] {
            assert_eq!(report.code, "hook_settings_conflict");
            assert_eq!(report.exit_code, 1);
            assert!(!report.retry_safe);
            assert_eq!(report.next_commands, [next]);
        }
        assert_eq!(english.message.contains("another writer"), !partial);
        assert_eq!(japanese.message.contains("別の処理"), !partial);
        assert_eq!(
            english
                .message
                .contains("Claude Code settings were updated"),
            partial
        );
        assert_eq!(
            japanese.message.contains("Claude Code の設定は更新済み"),
            partial
        );
    }
}

#[test]
fn ledger_connection_reports_preserve_classification_in_both_languages() {
    for (cause, retry_safe, next) in [
        (
            "network_unreachable",
            true,
            "azami server start --config 'fixture.toml'",
        ),
        ("tls_failed", false, "azami server --help"),
        ("authentication_rejected", false, "azami server --help"),
        ("file_inaccessible", false, "azami server --help"),
        ("busy", true, "azami server start --config 'fixture.toml'"),
    ] {
        let failure = Failure::LedgerUnavailable {
            cause,
            retry_safe,
            retry_command: Some("azami server start --config 'fixture.toml'".into()),
        };
        let english = failure.report();
        let japanese = failure.terminal_report(Language::Japanese);
        assert_ne!(english.message, japanese.message);
        for report in [english, japanese] {
            assert!(report.message.contains("AZAMI_DATABASE_URL"));
            assert_eq!(report.code, "ledger_unavailable");
            assert_eq!(report.cause, Some(cause));
            assert_eq!(report.retry_safe, retry_safe);
            assert_eq!(report.next_commands, [next]);
            assert_eq!(report.exit_code, 1);
        }
    }
}

#[test]
fn invalid_seating_selectors_explain_how_to_select_a_remote_window_in_japanese() {
    for subcommand in ["member-add", "member-rebind"] {
        let failure = Failure::InvalidSeatingSelection { subcommand };
        let japanese = failure.terminal_report(Language::Japanese);
        let english = failure.report();
        assert!(japanese.message.contains("その機械で名前を変えてください"));
        assert!(english.message.contains("rename the window on that Node"));
        assert_eq!(english.exit_code, 2);
        assert!(
            english
                .next_commands
                .iter()
                .all(|command| !command.contains("--command-id"))
        );
    }
}

#[test]
fn catalogs_require_the_messages_used_by_cli_failures() {
    use azami_client::RunRejection;
    use azami_i18n::{CatalogCheckError, check_catalogs};

    let failures = [
        Failure::InvalidArguments,
        Failure::FormationFile(std::io::ErrorKind::NotFound.into()),
        Failure::ReportInput,
        Failure::MemberPreparationTimedOut {
            deadline: std::time::Instant::now(),
        },
        Failure::InvalidSeatingSelection { subcommand: "seat" },
        Failure::SeatingIdentityPending {
            subcommand: "seat",
            seats: "“reviewer” @ “Review pane”".into(),
        },
        Failure::MissingFormationServerOrigin,
        Failure::InvalidConfiguration {
            diagnostic: "setting".into(),
        },
        Failure::ServerFailed,
        Failure::LedgerReaderRegistrationTimedOut {
            budget_seconds: "10".into(),
            stage: "commit",
            retry_command: None,
        },
        Failure::ReadinessCheckFailed {
            cause: None,
            retry_command: "azami server --help".into(),
        },
        Failure::ReadinessStarting {
            retry_command: "azami server show".into(),
        },
        Failure::WorkerInputCancelled,
        Failure::WorkerEnrollmentBusy,
        Failure::WorkerInputFailed,
        Failure::WorkerCredentialStore,
        Failure::WorkerEnrollmentMissing,
        Failure::WorkerSavedCredentialRejected,
        Failure::HookInstallFailed,
        Failure::CodexHookInstallFailedAfterClaude,
        Failure::HookUninstallFailed,
        Failure::CodexHookUninstallFailedAfterClaude,
        Failure::HookInstallConflict,
        Failure::CodexHookInstallConflictAfterClaude,
        Failure::HookUninstallConflict,
        Failure::CodexHookUninstallConflictAfterClaude,
        Failure::OutputFailed(std::io::ErrorKind::BrokenPipe.into()),
        Failure::RunWrite {
            error: ClientError::OutcomeUnknown,
            subcommand: "start",
            command_id: Some("cmd-1".into()),
            inspect_command: None,
        },
        Failure::RunWrite {
            error: ClientError::OutcomeUnknown,
            subcommand: "seat",
            command_id: Some("cmd-1".into()),
            inspect_command: None,
        },
        Failure::RunEnd {
            command_id: "cmd-1".into(),
            inspect_command: "azami team show fixture".into(),
            error: Box::new(ClientError::OutcomeUnknown),
            retry_command: "azami team close".into(),
        },
        Failure::CheckFailed {
            next_command: "azami team show --help".into(),
        },
        Failure::Timeout {
            retry_command: "azami team show --help".into(),
        },
        Failure::ResourceExhausted {
            retry_command: "azami team show --help".into(),
        },
    ];
    let client_failures = [
        ClientError::InvalidConfiguration,
        ClientError::EndpointRejected,
        ClientError::TlsFailed,
        ClientError::AuthenticationFailed,
        ClientError::MemberCredentialRejected,
        ClientError::ProtocolIncompatible,
        ClientError::ServerErrorUnknown,
        ClientError::DeadlineExceeded,
        ClientError::Unavailable,
        ClientError::OutcomeUnknown,
    ]
    .map(|error| Failure::Client {
        error,
        retry_command: None,
        inspect_command: None,
    });

    let mut messages = Vec::new();
    for failure in failures.iter().chain(&client_failures) {
        messages.push((failure.message_key(failure.report().code), Vec::new()));
        if let Some((key, values)) = failure.contextual_message() {
            messages.push((
                key.to_owned(),
                values.iter().map(|&(name, _)| name).collect(),
            ));
        }
    }
    messages.extend(
        RunRejection::codes().map(|code| (message_key_for_code(task_code(code)), Vec::new())),
    );
    let required: Vec<_> = messages
        .iter()
        .map(|(key, variables)| (key.as_str(), variables.as_slice()))
        .collect();

    let english = include_str!("../../../../locales/en.ftl");
    let japanese = include_str!("../../../../locales/ja.ftl");
    check_catalogs(english, japanese, &required).unwrap();

    // Removing both translations preserves catalog parity but breaks the diagnostic.
    let worker_credential_store = Failure::WorkerCredentialStore;
    let worker_credential_store_key =
        worker_credential_store.message_key(worker_credential_store.report().code);
    for key in [
        "cli-error-readiness-starting",
        "cli-error-ledger-reader-registration-timeout",
        "cli-error-report-input",
        worker_credential_store_key.as_str(),
        "cli-error-run-write-outcome-unknown",
        "cli-error-seat-write-outcome-unknown",
        "cli-error-seating-plan-conflict",
    ] {
        let without_message = |source: &str| {
            let entry = format!("{key} =");
            let source_without_entry = source
                .lines()
                .filter(|line| !line.starts_with(&entry))
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(
                source_without_entry.lines().count() + 1,
                source.lines().count()
            );
            source_without_entry
        };
        let english = without_message(english);
        let japanese = without_message(japanese);
        assert!(
            matches!(
                check_catalogs(&english, &japanese, &required),
                Err(CatalogCheckError::RequiredMessageMismatch { key: missing }) if missing == key
            ),
            "both catalogs are missing {key}"
        );
    }
}

#[test]
fn picker_catalogs_share_the_same_keys_and_variables() {
    let english = include_str!("../../../../plugins/herdr/locales/en.ftl");
    let japanese = include_str!("../../../../plugins/herdr/locales/ja.ftl");
    azami_i18n::check_catalogs(english, japanese, &[]).unwrap();
}

#[test]
fn hidden_input_failures_share_typed_recovery_and_localized_messages() {
    for (failure, code, exit) in [
        (Failure::WorkerInputCancelled, "worker_input_cancelled", 130),
        (Failure::WorkerInputFailed, "worker_input_failed", 74),
    ] {
        for language in [Language::English, Language::Japanese] {
            let report = failure.terminal_report(language);
            assert_eq!(report.code, code);
            assert_eq!(report.exit_code, exit);
            assert!(report.retry_safe);
            assert_eq!(report.next_commands, ["azami node add --help"]);
            assert!(!report.message.is_empty());
        }
    }
}

#[test]
fn task_error_mapping_covers_only_registered_assignment_codes() {
    let mapping = [
        ("assignment_not_found", "task_not_found"),
        ("assignment_already_closed", "task_already_closed"),
        ("assignment_result_required", "task_result_required"),
        ("run_has_open_assignments", "team_has_open_tasks"),
        ("member_has_open_assignments", "member_has_open_tasks"),
    ];
    for (wire, public) in mapping {
        assert_eq!(task_code(wire), public);
    }
    let registered: Vec<_> = azami_client::RunRejection::codes()
        .filter(|code| code.contains("assignment"))
        .collect();
    assert_eq!(registered.len(), mapping.len());
    for code in registered {
        assert!(mapping.iter().any(|(wire, _)| *wire == code));
    }
    assert_eq!(
        task_code("opaque_assignment_note"),
        "opaque_assignment_note"
    );
    assert_eq!(task_code("invalid_arguments"), "invalid_arguments");
}

#[test]
fn service_failures_keep_localized_guidance_and_machine_classification_together() {
    for error in [
        ServiceFailure::ManagerUnavailable,
        ServiceFailure::ConfigurationInvalid,
        ServiceFailure::DefinitionConflict,
        ServiceFailure::StartFailed,
        ServiceFailure::StopTimeout,
        ServiceFailure::OperationFailed,
        ServiceFailure::ForegroundWorker,
        ServiceFailure::ProviderUnavailable,
    ] {
        let failure = Failure::Service(error);
        let en = failure.report();
        let ja = failure.terminal_report(Language::Japanese);
        assert!(en.code.starts_with("service_"));
        assert_eq!(en.code, ja.code);
        assert_eq!(en.exit_code, 5);
        assert!(!en.retry_safe);
        assert_eq!(en.next_commands, ["azami node show"]);
        assert_ne!(en.message, ja.message);
        assert!(!en.message.contains("cli-error"));
        assert!(!en.message.contains("Herdr"));
        assert!(!ja.message.contains("Herdr"));
    }
}

#[test]
fn preserved_service_file_reports_its_recovery_location_in_both_languages() {
    let failure = Failure::Service(ServiceFailure::RecoveryRequired {
        path: "/private/example/recovery/definition".into(),
    });
    for language in [Language::English, Language::Japanese] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "service_recovery_required");
        assert_eq!(report.exit_code, 5);
        assert!(!report.retry_safe);
        assert!(
            report
                .message
                .contains("/private/example/recovery/definition")
        );
    }
}

#[test]
fn seated_recovery_preserves_member_mode_and_original_command() {
    let actor = crate::MemberArgs {
        run: "run:a".into(),
        as_member: "lead".into(),
    };
    let failure = Failure::RunEnd {
        command_id: "original".into(),
        error: Box::new(ClientError::Unavailable),
        inspect_command: "azami team show 'run:a'".into(),
        retry_command: "azami team close 'run:a' --command-id='original'".into(),
    }
    .for_member(&actor);
    let report = failure.report();
    assert!(
        report
            .next_commands
            .iter()
            .all(|command| command.contains("'run:a'") && !command.contains("--as-member"))
    );
    assert!(report.next_commands[0].contains("original"));
    let selected = report.actor.as_ref().unwrap();
    assert_eq!(selected["mode"], "member");
    assert_eq!(selected["team_id"], "run:a");
    assert_eq!(selected["member_id"], "lead");
    assert_eq!(selected["selection"], "selected");
    for language in [Language::English, Language::Japanese] {
        let text = failure.terminal_report(language).to_string();
        assert!(text.contains("Selected Team: run:a"));
        assert!(text.contains("Selected Member: lead"));
        assert!(text.contains("does not imply write authorization"));
    }
}

#[test]
fn coordinator_recovery_keeps_explicit_authority_and_retry_identity() {
    use clap::Parser;
    for error in [
        azami_client::ClientError::Unavailable,
        azami_client::ClientError::OutcomeUnknown,
    ] {
        let failure = Failure::RunEnd {
            command_id: "close:fixture".into(),
            error: Box::new(error),
            inspect_command: "azami team show run:fixture".into(),
            retry_command: "azami team close run:fixture --command-id=close:fixture".into(),
        }
        .for_member(&crate::MemberArgs {
            run: "run:fixture".into(),
            as_member: "lead".into(),
        });
        let report = failure.report();
        assert_eq!(report.actor.as_ref().unwrap()["member_id"], "lead");
        let command = report.next_commands[0];
        assert!(!command.contains("--operator"));
        let words = command.split_whitespace();
        assert!(crate::Cli::try_parse_from(words).is_ok());
        if error == azami_client::ClientError::Unavailable {
            assert!(command.contains("--command-id=close:fixture"));
        } else {
            assert!(!report.retry_safe);
            assert_eq!(
                report.retry_same_command,
                Some("azami team close run:fixture --command-id=close:fixture")
            );
            let retry = report.retry_same_command.unwrap();
            assert!(crate::Cli::try_parse_from(retry.split_whitespace()).is_ok());
        }
    }
}

#[test]
fn team_name_errors_point_to_verified_ids_and_original_authority() {
    let ambiguous = Failure::TeamNameAmbiguous {
        candidates: "run:first, run:second".into(),
    };
    let english = ambiguous.report();
    let japanese = ambiguous.terminal_report(Language::Japanese);
    assert_eq!(english.code, "team_name_ambiguous");
    assert_eq!(english.exit_code, 5);
    assert!(!english.retry_safe);
    assert!(english.message.contains("If both are present"));
    assert!(japanese.message.contains("両方を書く場合"));
    for report in [english, japanese] {
        assert!(report.message.contains("run:first, run:second"));
        assert_eq!(report.next_commands, ["azami member show"]);
    }

    let team = "run:space and 'punctuation";
    let inspection = crate::team_inspection_command(team);
    let uncertain = Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "rename",
        command_id: Some("rename-original".into()),
        inspect_command: Some(inspection.clone()),
    };
    let uncertain = uncertain.report();
    assert_eq!(uncertain.next_commands, [inspection.as_str()]);
    assert!(!uncertain.retry_safe);
    assert!(uncertain.message.contains("rename-original"));
    assert!(uncertain.message.contains("name alone"));
    let lost = Failure::TeamRenameAuthorityLost {
        inspect: inspection.clone(),
    };
    let lost = lost.report();
    assert_eq!(lost.next_commands, [inspection.as_str()]);
    assert!(lost.message.contains("current coordinator window"));
}

#[test]
fn uncertain_task_creation_explains_the_lookup_only_form_in_both_languages() {
    let failure = Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "assign",
        command_id: Some("original-task".into()),
        inspect_command: Some("azami task create --command-id='original-task'".into()),
    };
    for (language, explanation) in [
        (Language::English, "creates no Task"),
        (Language::Japanese, "Task を作成せずに照合"),
    ] {
        let report = failure.terminal_report(language);
        assert_eq!(
            report.next_commands,
            ["azami task create --command-id='original-task'"]
        );
        assert!(!report.retry_safe);
        assert!(report.message.contains("original-task"));
        assert!(report.message.contains("--team"));
        assert!(report.message.contains(explanation));
        assert!(report.message.contains("azami --json task list --all"));
        assert!(report.message.contains("command_id"));
        assert!(report.message.contains("next_after"));
        assert!(report.message.contains("--after"));
    }

    let scoped = Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "assign",
        command_id: Some("original-task".into()),
        inspect_command: Some(
            "azami task create --command-id='original-task' --team='run:original'".into(),
        ),
    };
    let report = scoped.report();
    assert_eq!(
        report.next_commands,
        ["azami task create --command-id='original-task' --team='run:original'"]
    );
    assert!(
        report
            .message
            .contains("with the original ID and no creation inputs")
    );
    assert!(!report.retry_safe);
}

#[test]
fn team_create_unknown_keeps_its_new_id_in_member_mode() {
    let source = crate::MemberArgs {
        run: "run:source".into(),
        as_member: "coordinator".into(),
    };
    let failure = Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "start",
        command_id: Some("new-team".into()),
        inspect_command: Some(crate::team_inspection_command("run:new-team")),
    }
    .for_member(&source);
    let report = failure.report();
    assert_eq!(report.actor.unwrap()["team_id"], "run:source");
    assert_eq!(
        report.next_commands,
        ["azami team show 'run:new-team'", "azami team list"]
    );
    assert!(report.message.contains("Node that created it"));
    assert!(report.message.contains("original Team ID"));

    let japanese = failure.terminal_report(Language::Japanese);
    assert!(japanese.message.contains("元のチーム ID"));
}

#[test]
fn retirement_refusal_reports_the_confirmed_release_and_checks_worker_status() {
    let failure = Failure::Service(ServiceFailure::ActivationRetirementRefused {
        reason: WorkerRetirementReason::PendingEvidence,
        released: true,
    });
    let report = failure.report();
    assert_eq!(report.code, "worker_retirement_pending");
    assert!(!report.retry_safe);
    assert_eq!(report.next_commands, ["azami node show"]);
    assert!(
        report
            .message
            .contains("The previous Worker resumed delivery.")
    );
    assert!(report.message.contains("pending Receipt"));
}

#[test]
fn unverified_install_pane_and_unavailable_socket_explain_managed_recovery() {
    let failure = Failure::Service(ServiceFailure::ProviderTargetUnverified);
    let en = failure.report();
    let ja = failure.terminal_report(Language::Japanese);
    for report in [&en, &ja] {
        assert_eq!(report.code, "service_provider_pane_unverified");
        assert_eq!(report.exit_code, 5);
        assert!(!report.retry_safe);
        assert_eq!(report.next_commands, ["azami node add --help"]);
        assert!(report.message.contains("azami node add SERVER"));
        assert!(report.message.contains("azami worker restart"));
        assert!(!report.message.contains("AZAMI_WORKER_PROVIDER_SOCKET"));
        assert!(!report.message.contains("Herdr"));
    }
    assert!(en.message.contains("approved adapter settings"));
    assert!(ja.message.contains("承認済みのアダプター設定"));
    assert!(!en.message.contains("before registration"));
    assert!(!ja.message.contains("登録前"));
    for language in [Language::English, Language::Japanese] {
        let message = crate::service_message(language, "provider-wait");
        assert!(message.contains("azami worker restart"));
        assert!(!message.contains("azami node delete"));
        assert!(!message.contains("AZAMI_WORKER_PROVIDER_SOCKET"));
    }
}

#[test]
fn unresolved_task_close_explains_the_wait_without_changing_the_rejection() {
    for (language, wait, retry) in [
        (
            Language::English,
            "Use the suggested team show command to check the Receipt.",
            "with the original Command ID",
        ),
        (
            Language::Japanese,
            "下の team show で Receipt を確認",
            "元の Command ID のまま",
        ),
    ] {
        let failure = Failure::TaskInputUnresolved {
            delivery_id: "delivery:fixture".into(),
            inspect_command: "azami team show run:fixture".into(),
            closing: true,
            member_has_open_tasks: false,
            abandon_after_unix_ms: None,
        };
        let baseline = Failure::TaskInputUnresolved {
            delivery_id: "delivery:fixture".into(),
            inspect_command: "azami team show run:fixture".into(),
            closing: false,
            member_has_open_tasks: false,
            abandon_after_unix_ms: None,
        };
        let command = "azami task close task:fixture --team=run:fixture --command-id=original";
        let failure = Failure::SameCommandRetry {
            error: Box::new(failure),
            command: command.into(),
            original_stdin: false,
        };
        let report = failure.terminal_report(language);
        assert_eq!(report.retry_same_command, Some(command));
        println!("Before: {}", baseline.terminal_report(language).message);
        println!("After: {}", report.message);
        assert_eq!(report.code, "delivery_input_unresolved");
        assert_eq!(report.exit_code, 5);
        assert!(!report.retry_safe);
        assert_eq!(report.unresolved_delivery_id, Some("delivery:fixture"));
        assert_eq!(report.next_commands, ["azami team show run:fixture"]);
        assert!(report.message.contains(wait), "{}", report.message);
        assert!(report.message.contains(retry), "{}", report.message);
        assert!(
            !report.message.contains("azami team abandon-input"),
            "{}",
            report.message
        );
    }
}

#[test]
fn task_close_with_a_result_explains_the_active_input_lease_in_both_languages() {
    for (language, waiting, closed) in [
        (
            Language::English,
            "The Result is recorded. After the input reservation and grace period expire, run the suggested task close command with its original Command ID.",
            "Closed Task",
        ),
        (
            Language::Japanese,
            "Result は記録済みです。入力の期限と猶予が過ぎたら、下に表示された task close を元の Command ID のまま実行してください。",
            "を閉じました",
        ),
    ] {
        let message = product_message(language, "cli-error-task-close-input-active").unwrap();
        assert_eq!(message, waiting);
        let success = crate::formation::render_run_message(
            language,
            "cli-task-closed",
            &[
                ("id", MessageValue::Text("task:fixture")),
                ("command", MessageValue::Text("close-fixture")),
            ],
        )
        .unwrap();
        assert!(success.contains(closed), "{success}");
        println!("{message}\n{success}");
    }
}

#[test]
fn task_report_read_observation_timeout_keeps_the_retry_diagnostic() {
    let failure = crate::formation::TaskReportsArgs::read_failure(
        &Default::default(),
        ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(None)),
    );
    let mut output = Vec::new();
    crate::write_json(&mut output, &failure.report()).unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(report["code"], "client_unavailable");
    assert_eq!(report["exit_code"], 8);
    assert_eq!(
        report["diagnostic"]["reason"],
        "member_observation_unavailable"
    );
    assert_eq!(report["retry_safe"], true);
}

#[test]
fn exhausted_reader_wait_keeps_readiness_guidance_when_seat_preparation_has_no_retry_command() {
    let failure = Failure::MemberConnection(ClientError::LedgerReaderDeadlineExceeded);
    let report = failure.report();
    assert_eq!(report.code, "client_ledger_reader_deadline_exceeded");
    assert!(report.retry_safe);
    assert_eq!(report.next_commands, ["azami server show"]);
}

#[test]
fn unsupported_worker_replacement_guides_the_install_and_status_screens() {
    let failure = Failure::Service(ServiceFailure::ActivationReplacementUnsupported);
    assert!(
        failure
            .report()
            .message
            .ends_with("Check Worker status with azami node show.")
    );
    for (language, phrases) in [
        (
            Language::English,
            [
                "Delivery is paused.",
                "safe Worker replacement",
                "Use the commands below to inspect the Worker logs.",
            ],
        ),
        (
            Language::Japanese,
            [
                "配送受付を一時停止",
                "安全な入れ替えに必要な機能",
                "下に表示されたコマンドで Worker ログを確認",
            ],
        ),
    ] {
        let message = crate::service_message(language, "admission-retirement-unsupported");
        for phrase in phrases {
            assert!(message.contains(phrase), "{message}");
        }
        assert!(!message.contains("azami node show"), "{message}");
    }
}

#[test]
fn readiness_guidance_points_to_the_target_server_environment() {
    for (language, phrases) in [
        (
            Language::English,
            [
                "where the target server is running",
                "inside its container",
                "effective configuration and health port",
            ],
        ),
        (
            Language::Japanese,
            [
                "対象サーバーが動いている場所",
                "コンテナならその中",
                "実効設定・ヘルスポート",
            ],
        ),
    ] {
        for code in [
            "ledger_read",
            "ledger_history_unreadable",
            "ledger_event_kind_unavailable",
            "ledger_reader_lease_expired",
            "ledger_reader_renewal_failed",
            ClientError::LedgerReaderUnavailable.code(),
            ClientError::LedgerReaderDeadlineExceeded.code(),
        ] {
            let message = product_message(language, &message_key_for_code(code)).unwrap();
            assert!(message.contains("azami server show"), "{code}: {message}");
            assert!(message.contains("Operator"), "{code}: {message}");
            for phrase in phrases {
                assert!(message.contains(phrase), "{code}: {message}");
            }
        }
    }
}

#[test]
fn macos_keychain_save_identifies_the_failed_stage_and_status() {
    let failure = Failure::NodeCredentialSave {
        error: azami_config::CredentialError::Keyring(azami_config::KeyringError::MacWrite {
            stage: azami_config::MacKeychainStage::Find,
            status: -25308,
        }),
        resume: None,
    };

    assert_eq!(
        serde_json::to_value(failure.report()).unwrap()["keychain"],
        serde_json::json!({
            "stage": "find",
            "os_status": -25308,
            "reason": "interaction_denied",
        })
    );
    for (language, stage, reason) in [
        (
            Language::English,
            "looking up the entry",
            "did not allow user interaction",
        ),
        (
            Language::Japanese,
            "項目を検索する",
            "対話を許可しませんでした",
        ),
    ] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "node_credential_save_unconfirmed");
        assert_eq!(report.exit_code, 78);
        assert!(!report.retry_safe);
        assert_eq!(report.next_commands, ["azami config show"]);
        assert!(report.message.contains(stage));
        assert!(report.message.contains(reason));
        assert!(report.message.contains("-25308"));
    }
}

#[test]
fn macos_keychain_save_distinguishes_authentication_from_permissions() {
    use azami_config::{CredentialError, KeyringError, MacKeychainStage};

    for (stage, status, reason) in [
        (MacKeychainStage::Update, -25293, "authentication_failed"),
        (MacKeychainStage::Add, -61, "permission_denied"),
        (MacKeychainStage::Open, -25244, "permission_denied"),
        (MacKeychainStage::Find, -25292, "permission_denied"),
        (MacKeychainStage::Update, -34018, "permission_denied"),
    ] {
        let failure = Failure::NodeCredentialSave {
            error: CredentialError::Keyring(KeyringError::MacWrite { stage, status }),
            resume: None,
        };
        let (english, japanese) = if reason == "authentication_failed" {
            (
                "Check the default Keychain's lock state",
                "既定のキーチェーンのロック状態",
            )
        } else {
            ("macOS denied access", "macOS がアクセスを拒否しました")
        };
        let report = failure.report();
        assert!(report.message.contains(english), "{}", report.message);
        let localized = failure.terminal_report(Language::Japanese);
        assert!(
            localized.message.contains(japanese),
            "{}",
            localized.message
        );
        assert_eq!(
            serde_json::to_value(report).unwrap()["keychain"],
            serde_json::json!({"stage": stage.as_str(), "os_status": status, "reason": reason})
        );
    }
}

#[test]
fn missing_default_keychain_guides_registration_back_to_the_same_command() {
    let command = "azami node add https://fixture.example";
    let failure = Failure::NodeCredentialSave {
        error: azami_config::CredentialError::Keyring(azami_config::KeyringError::MacWrite {
            stage: azami_config::MacKeychainStage::Open,
            status: -25307,
        }),
        resume: Some(command.into()),
    };
    for (language, expected) in [
        (Language::English, "Could not save the Node credentials."),
        (
            Language::Japanese,
            "Node の資格情報を保存できませんでした。",
        ),
    ] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "node_credential_save_unconfirmed");
        assert_eq!(report.exit_code, 78);
        assert!(!report.retry_safe);
        assert_eq!(report.next_commands, [command]);
        assert!(report.message.contains("-25307"));
        assert!(report.message.contains("HOME"));
        assert!(report.message.contains(expected));
    }
}

#[test]
fn input_lease_retry_seconds_round_up_and_saturate_at_zero() {
    let now = UNIX_EPOCH + std::time::Duration::from_millis(1_000);
    assert_eq!(input_lease_remaining_seconds(6_001, now), Some(6));
    assert_eq!(input_lease_remaining_seconds(6_000, now), Some(5));
    assert_eq!(input_lease_remaining_seconds(999, now), Some(0));
}

#[test]
fn unknown_write_exact_retry_preserves_the_exit_and_json_contract() {
    let failure = || Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "report",
        command_id: Some("report-once".into()),
        inspect_command: Some("azami task read task:fixture --history".into()),
    };
    let original = serde_json::to_value(failure().report()).unwrap();
    assert!(original.get("retry_same_command").is_none());
    let command = "azami task write 'task:fixture' --team='run:fixture' -k result -c 'report-once'";
    let retry = failure().with_same_command_retry(command.into(), true);
    for (language, uncertain, history, duplicate, stdin) in [
        (
            Language::English,
            "may have recorded",
            "Task history",
            "not be recorded twice",
            "standard input",
        ),
        (
            Language::Japanese,
            "可能性があります",
            "Task の履歴",
            "二重には記録されません",
            "標準入力",
        ),
    ] {
        let report = retry.terminal_report(language);
        assert!(report.message.contains(duplicate), "{}", report.message);
        assert!(report.message.contains(stdin), "{}", report.message);
        let uncertainty = report.message.find(uncertain).unwrap();
        let inspect = report.message.find(history).unwrap();
        let repeat = report.message.find(stdin).unwrap();
        assert!(
            uncertainty < inspect && inspect < repeat,
            "{}",
            report.message
        );
        let terminal = report.to_string();
        assert!(
            terminal.contains(&format!(
                "next: azami task read task:fixture --history\nretry: {command}",
            )),
            "{terminal}"
        );
        let json = serde_json::to_value(report).unwrap();
        for field in ["code", "exit_code", "retry_safe"] {
            assert_eq!(json[field], original[field]);
        }
        assert_eq!(json["retry_same_command"], command);
        assert_eq!(json["next_commands"], original["next_commands"]);
    }
}

#[test]
fn temporary_member_observation_diagnostic_identifies_its_stage_in_both_languages() {
    use azami_client::MemberObservationStage;

    for (stage, english, japanese) in [
        (
            MemberObservationStage::LocalObservation,
            "local observation",
            "ローカルの観測",
        ),
        (
            MemberObservationStage::ServerPrepare,
            "while preparing",
            "準備する段階",
        ),
        (
            MemberObservationStage::ServerExecute,
            "when executing",
            "実行する段階",
        ),
    ] {
        let failure = Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::ObservationUnavailable(Some(stage)),
        ));
        for (language, phrase) in [(Language::English, english), (Language::Japanese, japanese)] {
            let report = failure.terminal_report(language);
            assert!(report.to_string().contains(phrase), "{report}");
            let json = serde_json::to_value(report).unwrap();
            assert_eq!(json["code"], "client_unavailable");
            assert_eq!(json["exit_code"], 8);
            assert_eq!(json["retry_safe"], true);
            assert_eq!(
                json["next_commands"],
                serde_json::json!(["azami node show"])
            );
            assert_eq!(
                json["diagnostic"]["reason"],
                "member_observation_unavailable"
            );
            assert_eq!(json["diagnostic"]["observation_stage"], stage.as_str());
            assert!(json["message"].as_str().unwrap().contains(phrase));
        }
    }
}

#[test]
fn pending_pane_list_points_to_the_same_read() {
    let failure = Failure::MemberConnection(ClientError::MemberBinding(
        MemberBindingFailure::ObservationUnavailable(Some(
            azami_client::MemberObservationStage::ServerPrepare,
        )),
    ))
    .for_window_read(WindowRead::PaneList);
    let report = serde_json::to_value(failure.report()).unwrap();
    assert_eq!(
        report["next_commands"],
        serde_json::json!(["azami pane list"])
    );
    assert_eq!(report["retry_safe"], true);
    assert_eq!(
        report["diagnostic"]["reason"],
        "member_observation_unavailable"
    );
}

#[test]
fn outcome_unknown_first_line_keeps_formation_command_ids() {
    let run = "run:fixture";
    let command_id = "original-command";
    let member = crate::MemberArgs {
        run: run.into(),
        as_member: "coordinator".into(),
    };
    for failure in [
        Failure::RunWrite {
            error: ClientError::OutcomeUnknown,
            subcommand: "report",
            command_id: Some(command_id.into()),
            inspect_command: Some("azami task list --team run:fixture".into()),
        }
        .for_member(&member),
        crate::formation::team_close_failure(ClientError::OutcomeUnknown, run, command_id)
            .for_member(&member),
    ] {
        let json = serde_json::to_value(failure.report()).unwrap();
        assert_eq!(json["code"], "client_outcome_unknown");
        assert_eq!(json["exit_code"], 9);
        assert_eq!(json["retry_safe"], false);
        assert!(json.get("command_id").is_none());

        for language in [Language::English, Language::Japanese] {
            let report = failure.terminal_report(language);
            let terminal = report.to_string();
            let first = terminal.lines().next().unwrap();
            assert!(
                first.starts_with("client_outcome_unknown: Command ID \"original-command\""),
                "{terminal}"
            );
            assert!(
                terminal
                    .lines()
                    .any(|line| line == format!("next: {}", report.next_commands[0]))
            );
        }
    }
}

#[test]
fn seating_window_occupied_guides_moving_or_freeing_the_seat() {
    let failure = || {
        crate::task_completion_failure(
            azami_client::TaskCompletionError::SeatingWindowOccupied {
                member: "first-member".into(),
                team: "run:scope-probe".into(),
            },
            "member-add",
            "command",
            "azami team show".into(),
        )
    };
    let member = failure();
    for language in [Language::English, Language::Japanese] {
        let report = member.terminal_report(language);
        assert_eq!(report.code, "seating_window_occupied");
        assert_eq!(report.exit_code, 5);
        assert!(!report.retry_safe);
        assert!(report.message.contains("first-member"));
        assert!(report.message.contains("member move"));
        assert!(report.message.contains("member delete"));
        assert!(report.message.contains(match language {
            Language::English => "close or cancel",
            Language::Japanese => "終了または取り消し",
        }));
        assert_eq!(
            report.next_commands,
            [
                "azami member move 'first-member' WINDOW --team 'run:scope-probe'",
                "azami member delete 'first-member' --team 'run:scope-probe'",
            ]
        );
    }
}

#[test]
fn write_refused_before_admission_preserves_the_observation_retry() {
    let failure = Failure::RunWrite {
        error: ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(Some(
            azami_client::MemberObservationStage::ServerExecute,
        ))),
        subcommand: "member-rebind",
        command_id: Some("original-command".into()),
        inspect_command: None,
    };
    let report = failure.report();
    assert_eq!(report.exit_code, 8);
    assert!(report.retry_safe);
}
