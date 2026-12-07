use super::*;

#[test]
fn classifies_connection_failures_with_stable_cli_exit_codes() {
    use ClientError::*;

    for (error, exit_code, next) in [
        (InvalidConfiguration, 78, "azami config explain"),
        (EndpointRejected, 10, "azami config explain"),
        (TlsFailed, 11, "azami config explain"),
        (AuthenticationFailed, 12, "azami setup"),
        (ProtocolIncompatible, 13, "azami update"),
        (ServerErrorUnknown, 14, "azami --version"),
        (MemberCredentialRejected, 15, "azami status"),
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
        assert!(!report.retry_safe);
        assert!(!report.message.is_empty());
    }
}

#[test]
fn only_offers_a_retry_when_the_caller_can_preserve_the_original_operation() {
    for (error, exit_code) in [
        (ClientError::DeadlineExceeded, 7),
        (ClientError::Unavailable, 8),
        (ClientError::OutcomeUnknown, 9),
    ] {
        let retry = "azami run start";
        let inspect = "azami status";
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
        inspect_command: Some("azami status".to_owned()),
    };
    let report = failure.report();
    assert!(!report.retry_safe);
    assert_eq!(report.next_commands, ["azami status"]);
}
