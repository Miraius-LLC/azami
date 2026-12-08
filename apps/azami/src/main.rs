//! Assemble the application libraries into the azami executable.

use std::{
    ffi::OsString,
    io::{self, Write},
    process::ExitCode,
};

use azami_cli::{
    Command, ConfigCommand, Failure, ServerCommand, SuccessReport, explain_config, write_json,
};
use azami_server::{ListenerConfigError, MigrationRemediation, StorageError};

#[tokio::main]
async fn main() -> ExitCode {
    let invocation = azami_cli::parse();
    let writes_result = matches!(invocation.command, Ok(Some(Command::Config { .. })));
    let result = match invocation.command {
        Ok(None) => return ExitCode::SUCCESS,
        Ok(Some(command)) => run(command, invocation.json, invocation.language_option).await,
        Err(failure) => Err(failure),
    };
    let result = result.and_then(|()| {
        if invocation.json && !writes_result {
            let report = SuccessReport { result: () };
            write_json(io::stdout().lock(), &report).map_err(Failure::OutputFailed)?;
        }
        Ok(())
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let report = if invocation.json {
                let report = failure.report();
                let _ = write_json(io::stderr().lock(), &report);
                report
            } else {
                let report = failure.terminal_report(invocation.language);
                let _ = writeln!(io::stderr().lock(), "{report}");
                report
            };
            ExitCode::from(report.exit_code)
        }
    }
}

async fn run(
    command: Command,
    json: bool,
    language_option: Option<OsString>,
) -> Result<(), Failure> {
    match command {
        Command::Server {
            config,
            listen,
            bind_address,
            check_ready,
            action,
        } => {
            tracing_subscriber::fmt()
                .json()
                .with_writer(std::io::stdout)
                .with_current_span(false)
                .with_span_list(false)
                .log_internal_errors(!json)
                .init();
            let config = azami_server::Config::load(config.as_deref(), listen, bind_address)
                .map_err(|error| log_server_failure(error, false))?;
            if let Some(ServerCommand::Migrate) = action {
                azami_server::migrate(config)
                    .await
                    .map_err(|error| log_server_failure(error, false))?;
                tracing::info!("Ledger migrations are complete");
                return Ok(());
            }
            if check_ready {
                return azami_server::check_ready(&config)
                    .await
                    .map_err(|error| log_server_failure(error, true));
            }

            let herdr = azami_plugin_herdr::HerdrPlugin;
            let hooks = azami_core::Hooks::with_plugins(&[&herdr]);
            azami_server::serve(config, &hooks)
                .await
                .map_err(|error| log_server_failure(error, false))
        }
        Command::Config {
            action: ConfigCommand::Explain,
        } => explain_config(json, language_option, io::stdout().lock()),
        Command::Worker => Err(Failure::WorkerUnavailable),
        Command::Mcp => Err(Failure::McpUnavailable),
    }
}

fn log_server_failure(error: io::Error, readiness_probe: bool) -> Failure {
    let cause = error.get_ref();
    let migration = match cause.and_then(|cause| cause.downcast_ref::<StorageError>()) {
        Some(StorageError::Migrate(_, failure)) => Some(failure),
        _ => None,
    };
    let failure = if readiness_probe {
        Failure::ReadinessCheckFailed
    } else {
        Failure::ServerFailed {
            migration_required: migration
                .is_some_and(|failure| failure.remediation() == MigrationRemediation::RunMigration),
        }
    };
    let report = failure.report();
    let code = if let Some(migration) = migration {
        migration.code()
    } else {
        cause
            .and_then(|cause| cause.downcast_ref::<ListenerConfigError>())
            .map_or(report.code, ListenerConfigError::code)
    };
    tracing::error!(%code, %error, retryable = report.retry_safe, next = report.next_commands[0]);
    failure
}
