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
                serde_json::json!(["azami member current"])
            );
            assert!(
                result["guidance"]
                    .as_str()
                    .unwrap()
                    .contains("seat this agent")
            );
        } else {
            assert_eq!(result["next_commands"], serde_json::json!([]));
            assert_eq!(result["seats"][0]["run_id"], "run:a");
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
            0 => ("No active seat", "有効な席がありません"),
            1 => ("One active seat", "有効な席が1つ"),
            _ => ("Multiple active seats", "有効な席が複数"),
        };
        assert!(en.contains(english), "{en}");
        assert!(ja.contains(japanese), "{ja}");
        assert_eq!(en.matches("next:").count(), seats.len().max(1));
    }
}
#[test]
fn explicit_identity_has_no_selectors_while_member_commands_allow_omission() {
    assert!(crate::Cli::try_parse_from(["azami", "member", "current"]).is_ok());
    for extra in [
        vec!["--run", "run:x"],
        vec!["--as-member", "one"],
        vec!["pane:x"],
    ] {
        let mut args = vec!["azami", "member", "current"];
        args.extend(extra);
        assert!(crate::Cli::try_parse_from(args).is_err());
    }
    assert!(crate::Cli::try_parse_from(["azami", "task", "reports", "task:x"]).is_ok());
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
    assert_eq!(
        words,
        [
            "azami",
            "run",
            "status",
            "--run",
            run,
            "--as-member",
            member
        ]
    );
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
