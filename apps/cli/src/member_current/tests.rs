use super::*;
use clap::Parser;

fn seat(run: &str, member: &str) -> DiscoveredMemberSeat {
    DiscoveredMemberSeat {
        run_id: run.into(),
        member_id: member.into(),
        role: "reviewer".into(),
        ..Default::default()
    }
}
fn render(seats: Vec<DiscoveredMemberSeat>, json: bool, language: Language) -> String {
    let mut output = Vec::new();
    write_current(seats, &mut output, json, language).unwrap();
    String::from_utf8(output).unwrap()
}
#[test]
fn zero_one_many_and_language_independent_json() {
    for seats in [
        vec![],
        vec![seat("run:a", "one")],
        vec![seat("run:b", "one"), seat("run:a", "one")],
    ] {
        let en = render(seats.clone(), true, Language::English);
        assert_eq!(en, render(seats.clone(), true, Language::Japanese));
        let result: serde_json::Value = serde_json::from_str(&en).unwrap();
        let result = &result["result"];
        assert_eq!(result["seats"].as_array().unwrap().len(), seats.len());
        assert_eq!(result["guidance"].is_null(), !seats.is_empty());
        if seats.is_empty() {
            assert_eq!(
                result["next_commands"],
                serde_json::json!(["azami member show --help"])
            );
            assert!(
                result["guidance"]
                    .as_str()
                    .unwrap()
                    .contains("seat this agent")
            );
        } else {
            assert_eq!(result["next_commands"], serde_json::json!([]));
            assert_eq!(result["seats"][0]["team_id"], "run:a");
            assert_eq!(result["seats"][0]["member_id"], "one");
            assert_eq!(result["seats"][0]["role"], "reviewer");
            assert_eq!(result["seats"][0].as_object().unwrap().len(), 4);
        }
        let en = render(seats.clone(), false, Language::English);
        let ja = render(seats.clone(), false, Language::Japanese);
        eprintln!(
            "{} seats:\n{ja}JSON: {}",
            seats.len(),
            render(seats.clone(), true, Language::English)
        );
        let (english, japanese) = match seats.len() {
            0 => ("No active seat", "稼働中の席が見つかりません"),
            1 => ("One active seat", "有効な席が1つ"),
            _ => ("Several seats", "複数の席"),
        };
        assert!(en.contains(english), "{en}");
        assert!(ja.contains(japanese), "{ja}");
        assert_eq!(en.contains("azami member move"), seats.is_empty());
        assert_eq!(ja.contains("azami member move"), seats.is_empty());
        assert!(!render(seats.clone(), true, Language::English).contains("azami member move"));
        assert_eq!(en.matches("next:").count(), seats.len().max(1));
        if seats.is_empty() {
            assert!(en.contains("next: azami member show --help"), "{en}");
            assert!(ja.contains("next: azami member show --help"), "{ja}");
        }
    }
}
#[test]
fn identity_reads_accept_targets_but_never_actor_flags() {
    for args in [
        vec!["azami", "member", "show"],
        vec!["azami", "member", "show", "--team", "run:x"],
        vec!["azami", "member", "show", "member-3"],
        vec!["azami", "member", "show", "coordinator"],
    ] {
        assert!(crate::Cli::try_parse_from(args).is_ok());
    }
    assert!(crate::Cli::try_parse_from(["azami", "member", "show", "--as-member", "one"]).is_err());
    assert!(crate::Cli::try_parse_from(["azami", "task", "read", "task:x"]).is_ok());
}
#[cfg(unix)]
#[test]
fn emitted_status_commands_quote_ids_and_parse_without_dispatch() {
    let run = "run:a' $(false); space";
    let member = "member:'two";
    let rendered = render(vec![seat(run, member)], true, Language::English);
    let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
    let command = value["result"]["seats"][0]["next_commands"][0]
        .as_str()
        .unwrap();
    let home = tempfile::tempdir().unwrap();
    let output = std::process::Command::new("/bin/sh")
        .env_clear()
        .env("HOME", home.path())
        .current_dir(home.path())
        .args(["-c", &format!("set -- {command}; printf '%s\\0' \"$@\"")])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let words = text.trim_end_matches('\0').split('\0').collect::<Vec<_>>();
    assert_eq!(words, ["azami", "team", "show", run]);
    assert!(crate::Cli::try_parse_from(words).is_ok());
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn discovery_failures_preserve_typed_recovery_without_seat_output() {
    for error in [
        azami_client::ClientError::ProtocolIncompatible,
        azami_client::ClientError::MemberCredentialRejected,
        azami_client::ClientError::Unavailable,
    ] {
        let failure = Failure::MemberConnection(error);
        let report = failure.report();
        assert_eq!(report.code, error.code());
        assert_eq!(report.exit_code, error.exit_code());
        // Member connection preparation retains its existing non-replayable contract.
        assert!(!report.retry_safe);
        assert!(!report.next_commands.is_empty());
        if error == azami_client::ClientError::ProtocolIncompatible {
            assert_eq!(report.next_commands, ["azami --version"]);
            assert_eq!(report.exit_code, 13);
        }
        for language in [Language::English, Language::Japanese] {
            assert_eq!(failure.terminal_report(language).code, report.code);
        }
    }
}

#[test]
fn member_targets_never_expand_authorized_rows_or_guess_coordinator_roles() {
    use azami_client::{ClientError, ReadRunStatusResponse, RunMemberOverview, RunMemberStatus};
    let mut status = ReadRunStatusResponse {
        member_overview: RunMemberOverview {
            scope: "run".into(),
            members: vec![
                RunMemberStatus {
                    member_id: "member-2".into(),
                    role_id: "coordinator".into(),
                    is_coordinator: Some(false),
                    ..Default::default()
                },
                RunMemberStatus {
                    member_id: "member-1".into(),
                    role_id: "lead".into(),
                    is_coordinator: Some(true),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let own = super::select_overview(&status, Some("member-2"), Some("self")).unwrap();
    assert_eq!(own.members[0].member_id, "member-2");
    let lead = super::select_overview(&status, Some("member-2"), Some("coordinator")).unwrap();
    assert_eq!(lead.members[0].member_id, "member-1");
    assert_eq!(
        super::select_overview(&status, Some("member-2"), None)
            .unwrap()
            .members
            .len(),
        2
    );
    for legacy_member in ["self", "coordinator"] {
        let mut historical = status.clone();
        historical.member_overview.as_option_mut().unwrap().members[0].member_id =
            legacy_member.into();
        let own = super::select_overview(&historical, Some(legacy_member), Some("self")).unwrap();
        assert_eq!(own.members[0].member_id, legacy_member);
        let lead =
            super::select_overview(&historical, Some(legacy_member), Some("coordinator")).unwrap();
        assert_eq!(lead.members[0].member_id, "member-1");
    }
    let overview = status.member_overview.as_option_mut().unwrap();
    overview.scope = "self".into();
    overview.members.truncate(1);
    assert!(matches!(
        super::select_overview(&status, Some("member-2"), Some("coordinator")),
        Err(crate::Failure::MemberDisplayTargetNotFound { .. })
    ));
    assert!(matches!(
        super::select_overview(&status, Some("member-2"), Some("member-1")),
        Err(crate::Failure::MemberDisplayTargetNotFound { .. })
    ));
    status.member_overview.as_option_mut().unwrap().members[0].is_coordinator = None;
    assert!(matches!(
        super::select_overview(&status, Some("member-2"), Some("coordinator")),
        Err(crate::Failure::MemberConnection(
            ClientError::ProtocolIncompatible
        ))
    ));
}

#[test]
fn only_a_member_show_seat_mismatch_gets_the_recovery_hint() {
    use crate::failure::WindowRead;

    for (read, missing_pane, hint) in [
        (WindowRead::MemberShow, false, true),
        (WindowRead::MemberShow, true, false),
        (WindowRead::MemberList, false, false),
    ] {
        let failure = Failure::UnseatedRead {
            missing_pane,
            window_read: read,
        };
        for language in [Language::English, Language::Japanese] {
            let message = failure.terminal_report(language).to_string();
            assert_eq!(message.contains("azami member move"), hint);
            assert_eq!(message.contains("#restore-the-coordinators-seat"), hint);
            assert!(!message.contains("ask your coordinator to run"));
            assert!(!message.contains("司令塔に azami member move"));
        }
        assert!(
            !serde_json::to_string(&failure.report())
                .unwrap()
                .contains("azami member move")
        );
    }
}
