//! Assemble the application libraries into the azami executable.

use std::{io, process::ExitCode};

use azami_cli::{Command, Failure, ServerCommand};
use azami_server::{ListenerConfigError, MigrationRemediation, StorageError};

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let report = failure.report();
            eprintln!("{report}");
            ExitCode::from(report.exit_code)
        }
    }
}

async fn run() -> Result<(), Failure> {
    let Some(command) = azami_cli::parse()?.command else {
        return Ok(());
    };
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
        Command::Worker => Err(Failure::NotImplemented {
            message: azami_worker::UNAVAILABLE_MESSAGE,
            next_command: "azami worker --help",
        }),
        Command::Mcp => Err(Failure::NotImplemented {
            message: azami_mcp::UNAVAILABLE_MESSAGE,
            next_command: "azami mcp --help",
        }),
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
