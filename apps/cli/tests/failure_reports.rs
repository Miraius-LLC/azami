use azami_cli::Failure;
use serde_json::{json, to_value};

#[test]
fn failure_kinds_have_stable_reports() {
    let review = "azami review --help";
    let retry = "azami run retry run-1";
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
            Failure::ServerFailed {
                migration_required: false,
            },
            "server_failed",
            false,
            "azami server --help",
            1,
        ),
        (
            Failure::ServerFailed {
                migration_required: true,
            },
            "server_failed",
            false,
            "azami server migrate",
            1,
        ),
        (
            Failure::ReadinessCheckFailed,
            "readiness_check_failed",
            true,
            "azami server --help",
            4,
        ),
        (
            Failure::WorkerUnavailable,
            "not_implemented",
            false,
            "azami worker --help",
            69,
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
