use azami_cli::Failure;
use azami_client::ClientError;
use serde_json::{json, to_value};

#[test]
fn failure_kinds_have_stable_reports() {
    let review = "azami member add --help";
    let retry = "azami team show --team run-1";
    let cases = [
        (
            Failure::InvalidArguments,
            "invalid_arguments",
            false,
            "azami --help",
            2,
        ),
        (
            Failure::InvalidConfiguration {
                diagnostic: "config.toml:2:1: Correct the TOML syntax, key, or value.".into(),
            },
            "invalid_configuration",
            false,
            "azami config explain",
            78,
        ),
        (
            Failure::ServerFailed,
            "server_failed",
            false,
            "azami server --help",
            1,
        ),
        (
            Failure::ReadinessCheckFailed {
                cause: None,
                retry_command: "azami server --help".into(),
            },
            "readiness_check_failed",
            true,
            "azami server --help",
            4,
        ),
        (
            Failure::Worker {
                error: ClientError::WorkerPairingExpired,
                retry_command: None,
            },
            "client_worker_pairing_expired",
            false,
            "azami worker join --help",
            12,
        ),
        (
            Failure::OutputFailed(std::io::Error::from(std::io::ErrorKind::BrokenPipe)),
            "output_failed",
            false,
            "azami --help",
            74,
        ),
        (
            Failure::CheckFailed {
                next_command: review.into(),
            },
            "check_failed",
            false,
            review,
            3,
        ),
        (
            Failure::Timeout {
                retry_command: retry.into(),
            },
            "timeout",
            true,
            retry,
            124,
        ),
        (
            Failure::ResourceExhausted {
                retry_command: retry.into(),
            },
            "resource_exhausted",
            true,
            retry,
            75,
        ),
    ];

    for (failure, code, retry_safe, next, exit_code) in cases {
        let report = failure.report();
        let message = failure.to_string();
        assert_eq!(
            to_value(&report).unwrap(),
            json!({
                "code": code,
                "message": message,
                "retry_safe": retry_safe,
                "next_commands": [next],
                "exit_code": exit_code,
            })
        );
        assert_eq!(
            report.to_string(),
            format!("{code}: {message}\nretry_safe: {retry_safe}\nnext: {next}")
        );
    }
}

#[test]
fn formation_client_failures_share_the_exit_code_and_json_classification() {
    use ClientError::{
        AuthenticationFailed, DeadlineExceeded, EndpointRejected, InvalidConfiguration,
        MemberCredentialRejected, OutcomeUnknown, ProtocolIncompatible, ServerErrorUnknown,
        TlsFailed, Unavailable, WorkerPairingExpired, WorkerPairingInvalid, WorkerPairingRevoked,
        WorkerPairingScopeMismatch,
    };

    let retry = "azami report --command-id report-fixture";
    let inspect = "azami team show --team run-fixture";
    for (error, next) in [
        (InvalidConfiguration, "azami config explain"),
        (EndpointRejected, "azami config explain"),
        (TlsFailed, "azami config explain"),
        (AuthenticationFailed, "azami config explain"),
        (WorkerPairingInvalid, "azami config explain"),
        (WorkerPairingExpired, "azami config explain"),
        (WorkerPairingRevoked, "azami config explain"),
        (WorkerPairingScopeMismatch, "azami config explain"),
        (MemberCredentialRejected, "azami team show --help"),
        (ProtocolIncompatible, "azami --version"),
        (ServerErrorUnknown, "azami --version"),
        (DeadlineExceeded, retry),
        (Unavailable, retry),
        (OutcomeUnknown, inspect),
    ] {
        let failure = Failure::Client {
            error,
            retry_command: Some(retry.into()),
            inspect_command: Some(inspect.into()),
        };
        let report = failure.report();
        assert_eq!(report.exit_code, error.exit_code());
        let mut expected = json!({
            "code": error.code(),
            "message": failure.to_string(),
            "retry_safe": error.retry_safe(),
            "next_commands": [next],
            "exit_code": error.exit_code(),
        });
        if error == MemberCredentialRejected {
            expected["diagnostic"] = json!({"reason": "member_binding_rejected"});
        }
        assert_eq!(to_value(&report).unwrap(), expected);
    }
}
