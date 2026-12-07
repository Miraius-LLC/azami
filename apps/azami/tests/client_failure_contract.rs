use azami_cli::Failure;
use azami_mcp::{RecoveryAction, ServerFailure};

#[test]
fn cli_mcp_and_worker_share_server_failure_classification() {
    let worker_failure = azami_worker::ServerFailure::OutcomeUnknown;
    let mcp_failure: ServerFailure = worker_failure;
    let cli_failure = Failure::Client {
        error: mcp_failure,
        retry_command: Some("azami run start".to_owned()),
        inspect_command: Some("azami status".to_owned()),
    };

    let report = cli_failure.report();
    assert_eq!(report.code, mcp_failure.code());
    assert_eq!(report.exit_code, mcp_failure.exit_code());
    assert_eq!(report.retry_safe, mcp_failure.retry_safe());
    assert_eq!(mcp_failure.next_action(), RecoveryAction::InspectOutcome);
    assert_eq!(report.next_commands, ["azami status"]);
}
