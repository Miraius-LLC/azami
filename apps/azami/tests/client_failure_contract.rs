use azami_cli::Failure;
use azami_mcp::{RecoveryAction, ServerFailure};

#[test]
fn cli_mcp_and_worker_share_server_failure_classification() {
    const RETRY: &str = "azami run start";
    const INSPECT: &str = "azami status";

    for (worker_failure, exit_code, action, retry_safe, next) in [
        (
            azami_worker::ServerFailure::DeadlineExceeded,
            7,
            RecoveryAction::RetrySameOperation,
            true,
            RETRY,
        ),
        (
            azami_worker::ServerFailure::Unavailable,
            8,
            RecoveryAction::RetrySameOperation,
            true,
            RETRY,
        ),
        (
            azami_worker::ServerFailure::OutcomeUnknown,
            9,
            RecoveryAction::InspectOutcome,
            false,
            INSPECT,
        ),
        (
            azami_worker::ServerFailure::ServerErrorUnknown,
            14,
            RecoveryAction::CheckVersion,
            false,
            "azami --version",
        ),
    ] {
        let mcp_failure: ServerFailure = worker_failure;
        let cli_failure = Failure::Client {
            error: mcp_failure,
            retry_command: Some(RETRY.to_owned()),
            inspect_command: Some(INSPECT.to_owned()),
        };

        let report = cli_failure.report();
        assert_eq!(report.code, mcp_failure.code());
        assert_eq!(report.exit_code, exit_code);
        assert_eq!(mcp_failure.exit_code(), exit_code);
        assert_eq!(report.retry_safe, retry_safe);
        assert_eq!(mcp_failure.retry_safe(), retry_safe);
        assert_eq!(mcp_failure.next_action(), action);
        assert_eq!(report.next_commands, [next]);
    }
}
