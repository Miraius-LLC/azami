//! Repository tasks: `cargo xtask check` runs the same checks as CI.

mod command_surface;
mod decisions;
mod e2e;
mod experiments;
mod figures;
mod git_environment;
#[cfg(test)]
#[path = "../tests/support/git.rs"]
mod git_test_support;
mod release_version;
mod release_workflow;
mod skill_revisions;
mod trial;
mod windows_candidate;
mod windows_check;
mod windows_release;
#[cfg(windows)]
mod windows_test_temp;

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

fn run(args: &[&str]) -> bool {
    Command::new("cargo")
        .args(args)
        .status()
        .is_ok_and(|status| status.success())
}

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask must be inside the workspace")
}

fn check_tracked_fixture_sources(root: &Path) -> bool {
    let output = git_environment::command("git")
        .current_dir(root)
        .args(["ls-files", "--", "*.py"])
        .output();
    match output {
        Ok(output) if output.status.success() && output.stdout.is_empty() => true,
        Ok(output) if output.status.success() => {
            eprintln!(
                "Use Rust or POSIX shell for fixtures. Replace these tracked files:\n{}",
                String::from_utf8_lossy(&output.stdout),
            );
            false
        }
        Ok(output) => {
            eprintln!(
                "Could not list tracked fixture sources: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            false
        }
        Err(error) => {
            eprintln!("Could not list tracked fixture sources ({error}).");
            false
        }
    }
}

fn validate_openspec() -> bool {
    Command::new("sh")
        .current_dir(workspace_root())
        .args([".config/openspec-ci", "validate", "--all", "--strict"])
        .status()
        .inspect_err(|error| eprintln!("Could not run the OpenSpec validator ({error})."))
        .is_ok_and(|status| status.success())
}

fn main() -> ExitCode {
    if cfg!(unix) && std::env::var_os(windows_check::STUB).is_some() {
        return windows_check::stub();
    }
    let mut args = std::env::args().skip(1);
    let command = args.next();
    if command.as_deref() == Some("experiment") {
        return experiments::run(args);
    }
    if command.as_deref() == Some("e2e") {
        return e2e::run(args);
    }
    match (
        command.as_deref(),
        args.next().as_deref(),
        args.next().as_deref(),
        args.next(),
    ) {
        (Some("trial"), None, None, None) => trial::run(),
        (Some("skill-revisions"), write @ (None | Some("--write")), None, None) => {
            if check_skill_revisions(write.is_some()) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        (Some("check-command-surface"), None, None, None) => {
            if command_surface::check(workspace_root())
                && run(&[
                    "nextest",
                    "run",
                    "--locked",
                    "-p",
                    "azami",
                    "--test",
                    "rendered_help",
                ])
            {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        (Some("check-server-enrollment"), Some(container), Some(origin), None) => {
            trial::check_image_enrollment(container, origin)
        }
        (Some("check"), postgres @ (None | Some("--postgres")), None, None) => {
            let ok = (postgres.is_none() || check_postgres_test_targets())
                && check_tracked_fixture_sources(workspace_root())
                && check_workspace()
                && check_skill_revisions(false)
                && command_surface::check(workspace_root())
                && check_figures(false)
                && validate_openspec()
                && run(&["fmt", "--all", "--check"])
                && windows_check::run()
                && run(&[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--locked",
                    "--",
                    "-D",
                    "warnings",
                ])
                && run(&[
                    "check",
                    "--workspace",
                    "--all-targets",
                    "--locked",
                    "--no-default-features",
                ])
                && check_standalone_round_trip()
                && run_workspace_tests(postgres.is_some())
                && run(&["test", "--doc", "--workspace", "--locked"]);
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        (
            Some("check-release-version" | "require-release-version"),
            Some(tag),
            Some(object),
            None,
        ) => {
            let strict = command.as_deref() == Some("require-release-version");
            match release_version::check(tag, object, strict) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        (Some("release-workflow"), write @ (None | Some("--write")), None, None) => {
            match release_workflow::run(workspace_root(), write.is_some()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        (Some("package-windows-candidate"), Some(exe), Some(output), None) => {
            match windows_candidate::package(workspace_root(), Path::new(exe), Path::new(output)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        (Some("verify-windows-release"), Some(tag), Some(commit), Some(output)) => {
            match windows_release::verify(tag, commit, Path::new(&output)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        (Some("figures"), write @ (None | Some("--write")), None, None) => {
            if check_figures(write.is_some()) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        (Some("decisions"), write @ (None | Some("--write")), None, None) => {
            match decisions::run(workspace_root(), write.is_some()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("Could not generate the decisions index: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        (Some("check-plugin-compatibility"), None, None, None) => {
            match release_version::check_plugin_compatibility() {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        (Some("compare-release-tags"), Some(candidate), Some(current), None) => {
            match release_version::is_newer(candidate, current) {
                Ok(newer) => {
                    println!("{}", if newer { "update" } else { "skip" });
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("usage: cargo xtask check [--postgres]");
            eprintln!("       cargo xtask release-workflow [--write]");
            eprintln!("       cargo xtask package-windows-candidate EXE OUTPUT_DIRECTORY");
            eprintln!("       cargo xtask verify-windows-release TAG COMMIT OUTPUT_DIRECTORY");
            eprintln!("       cargo xtask trial");
            eprintln!("       cargo xtask experiment <name> [arguments...]");
            eprintln!("       cargo xtask check-command-surface");
            eprintln!("       cargo xtask check-server-enrollment CONTAINER ORIGIN");
            eprintln!("       cargo xtask figures [--write]");
            eprintln!("       cargo xtask decisions [--write]");
            eprintln!("       cargo xtask check-release-version <tag> <object>");
            eprintln!("       cargo xtask require-release-version <tag> <object>");
            eprintln!("       cargo xtask check-plugin-compatibility");
            eprintln!("       cargo xtask compare-release-tags <candidate> <current>");
            ExitCode::from(2)
        }
    }
}

fn check_figures(write: bool) -> bool {
    match figures::run(workspace_root(), write) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("Could not process figures: {error}");
            false
        }
    }
}

fn check_standalone_round_trip() -> bool {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        println!(
            "Skipping the standalone Task and Message round trip: the native seat fixture requires Linux or macOS."
        );
        return true;
    }
    let start = std::time::Instant::now();
    let passed = run(&[
        "nextest",
        "run",
        "--workspace",
        "--locked",
        "--profile",
        "ci",
        "--no-default-features",
        "--test",
        "shared_entry_compat",
        "--no-tests=fail",
        "-E",
        "test(=native_seats::native_seats_complete_task_and_recover_message_reply_without_terminal_plugin)",
    ]);
    println!(
        "Standalone Task and Message round trip: {:.3} seconds.",
        start.elapsed().as_secs_f64()
    );
    passed
}

fn run_workspace_tests(postgres: bool) -> bool {
    if !postgres {
        println!(
            "Skipping the PostgreSQL integration tests: it requires the disposable PostgreSQL service supplied by CI."
        );
    }
    let args = [
        "nextest",
        "run",
        "--workspace",
        "--locked",
        "--profile",
        "ci",
    ];
    #[cfg(windows)]
    let passed = windows_test_temp::run(Command::new("cargo").args(args))
        .inspect_err(|error| {
            eprintln!("Could not run or clean up the Windows workspace tests: {error}")
        })
        .is_ok_and(|status| status.success());
    #[cfg(not(windows))]
    let passed = run(&args);
    passed && (!postgres || run_postgres_test())
}

const POSTGRES_PREFLIGHT: &str = "postgres::target_tests::check_postgres_test_targets";

fn check_postgres_test_targets() -> bool {
    // Only opting into PostgreSQL builds storage for this preflight. Release
    // and metadata commands keep xtask independent of the database adapter.
    let filter = format!("test(={POSTGRES_PREFLIGHT})");
    run(&[
        "nextest",
        "run",
        "--locked",
        "--profile",
        "ci",
        "-p",
        "azami-storage",
        "--lib",
        "--run-ignored",
        "only",
        "--no-tests=fail",
        "-E",
        &filter,
    ])
}

// The Nextest group selects the PostgreSQL cases and shares the service's connection budget.
const POSTGRES_TEST_FILTER: &str = "group(postgres)";
const POSTGRES_TEST_ARGS: &[&str] = &[
    "--workspace",
    "--locked",
    "--profile",
    "ci",
    "--run-ignored",
    "only",
];
// Every other ignored case must be accounted for by its exact nextest identity.
const NON_POSTGRES_IGNORED: &[(&str, &str)] = &[
    // The alias compatibility trial requires a previous Server executable and uses SQLite.
    (
        "azami::shared_entry_compat",
        "claude_follow::previous_server_ignores_the_destination_alias",
    ),
    // The manual dispatch timing has a SQLite half beside its PostgreSQL case.
    (
        "azami-server",
        "workers::team_directory_tests::direct_delivery::sqlite_message_dispatch_reply_samples",
    ),
    // The reconnect trial needs native Codex and Herdr in the macOS sandbox, with either database.
    (
        "azami::owned_codex_terminal_round_trip",
        "owned_codex_recovers_after_server_and_link_reconnect",
    ),
    // The macOS Worker status trial requires two release binaries and a disposable LaunchAgent.
    (
        "azami::bin/azami",
        "worker_service::status_trial::paired_worker_status_on_an_isolated_launch_agent",
    ),
    // The Linux socket alias test runs systemd-tmpfiles and does not use a database.
    (
        "azami::bin/azami",
        "managed_codex::tests::tmpfiles_preserves_the_managed_codex_socket_alias",
    ),
    // The first Task trial needs native Codex and Herdr in the macOS sandbox with SQLite.
    (
        "azami::owned_codex_terminal_round_trip",
        "dedicated_codex_terminal_receives_the_first_task",
    ),
    // The busy-turn Message trial needs a native Codex binary in the macOS sandbox with SQLite.
    (
        "azami::owned_codex_terminal_round_trip",
        "message_reaches_busy_owned_codex_terminal",
    ),
    // The terminal round trip uses native Codex in the macOS sandbox with SQLite.
    (
        "azami::owned_codex_terminal_round_trip",
        "owned_codex_terminal_round_trip",
    ),
    // The seat recovery matrix requires a disposable controlling terminal and uses SQLite.
    (
        "azami::shared_entry_compat",
        "native_seat_acceptance::native_and_herdr_seats_keep_both_task_routes_after_recovery_and_worker_replacement",
    ),
    (
        "azami::shared_entry_compat",
        "native_seat_acceptance::tty_seat_receives_its_first_task_after_herdr_recovers",
    ),
    (
        "azami::shared_entry_compat",
        "native_seat_acceptance::worker_delivers_pending_work_to_a_stored_claude_binding",
    ),
    // The compatibility test launches this server in a child test process.
    (
        "azami::shared_entry_compat",
        "serve_fixture_with_bound_listeners",
    ),
    // This trial compares independently built Workers against disposable PostgreSQL.
    (
        "azami::shared_entry_compat",
        "measure_codex_queue_capability",
    ),
    // The burst trial is a manual measurement, separate from its normal assertions.
    (
        "azami-server",
        "workers::tests::capacity::twelve_task_capacity_burst_trial",
    ),
    (
        "azami-storage",
        "ledger::delivery_scan_tests::shared_window_task_creation_read_trial",
    ),
    // These native terminal cases require external PTY fixtures.
    (
        "azami-worker",
        "claude::terminal::tests::native_terminal_observer_requires_pty_master_hangup",
    ),
    (
        "azami-worker",
        "connection::direct::tests::a_reused_plugin_target_delivers_to_its_new_process_during_ambiguity",
    ),
    (
        "azami-worker",
        "connection::direct::tests::ambiguous_plugin_targets_cannot_receive_direct_delivery",
    ),
    (
        "azami-worker",
        "connection::direct::tests::ambiguous_plugin_targets_hide_a_saved_alias_that_is_absent",
    ),
    (
        "azami-worker",
        "connection::direct::tests::ambiguous_plugin_targets_hide_a_saved_alias_that_is_still_reported",
    ),
    (
        "azami-worker",
        "connection::direct::tests::an_unreadable_pin_delivers_once_to_the_current_conversation",
    ),
    (
        "azami-worker",
        "connection::direct::tests::unavailable_pin_storage_does_not_stop_delivery",
    ),
    // These process matrices require pinned binaries outside the CI checkout.
    (
        "azami::shared_entry_compat",
        "shared_entry_interoperates_with_preceding_binaries",
    ),
    (
        "azami::shared_entry_compat",
        "shared_entry_postgres_process_matrix_and_rollback",
    ),
    (
        "azami::shared_entry_compat",
        "shared_entry_sqlite_process_matrix_and_rollback",
    ),
    (
        "azami-storage",
        "ledger::messages::direct::waiting_tests::waiting_delivery_large_postgres_plan",
    ),
    (
        "azami::shared_entry_compat",
        "stock_claude_receives_reports_once_with_a_waiting_coordinator",
    ),
    (
        "azami-config::credentials",
        "disposable_native_credential_round_trip",
    ),
    (
        "azami::bin/azami",
        "worker_service::tests::disposable_launchd_lifecycle_and_binary_replacement",
    ),
    (
        "azami::bin/azami",
        "worker_service::tests::integrated_worker_build_identity_after_replacement",
    ),
    (
        "azami::bin/azami",
        "worker_service::tests::integrated_worker_identity_survives_log_retention",
    ),
    (
        "azami::shared_entry_compat",
        "stock_claude_round_trip_without_terminal_plugin",
    ),
    (
        "azami::shared_entry_compat",
        "stock_claude_round_trip_with_terminal_plugin",
    ),
    (
        "azami::shared_entry_compat",
        "stock_claude_round_trip_with_both_terminal_sources",
    ),
    (
        "azami::shared_entry_compat",
        "stock_claude_round_trip_after_worker_restart",
    ),
    (
        "azami::shared_entry_compat",
        "stock_claude_keeps_both_seat_addresses_after_server_and_worker_replacement",
    ),
    (
        "azami-worker",
        "claude::terminal::tests::live_terminal_identity_survives_foreground_process_replacement",
    ),
    (
        "azami-worker",
        "claude::plain::tests::measure_thirty_terminal_routes",
    ),
    ("azami-storage", POSTGRES_PREFLIGHT),
    (
        "azami::cli_smoke",
        "worker_connection::worker_connect_latency",
    ),
    (
        "azami::shared_entry_compat",
        "cutover_restores_each_sqlite_backup_with_its_matching_build",
    ),
    (
        "azami::shared_entry_compat",
        "cutover_restores_each_postgres_backup_with_its_matching_build",
    ),
    (
        "azami::shared_entry_compat",
        "first_deployment_server_reopens_on_candidate_sqlite",
    ),
    (
        "azami::shared_entry_compat",
        "first_deployment_server_reopens_on_candidate_pg",
    ),
    (
        "azami::shared_entry_compat",
        "previous_worker_delivers_messages_across_direct_delivery_upgrade",
    ),
    (
        "azami::shared_entry_compat",
        "previous_worker_receives_a_task_cancellation_body",
    ),
    (
        "azami::shared_entry_compat",
        "current_worker_delivers_on_the_previous_server",
    ),
    (
        "azami::cli_smoke",
        "worker_connection::previous_cli_reads_team_after_role_additions",
    ),
    ("azami::worker_receipts", "measure_server_replacement_drain"),
    (
        "azami::worker_receipts",
        "managed_e2e::managed_worker_e2e_process",
    ),
    ("azami-client", "tests::latency::connect_latency"),
    (
        "azami-storage",
        "ledger::member_discovery_tests::directory_trial::sqlite_directory_trial",
    ),
    (
        "azami-storage",
        "ledger::member_discovery_tests::sqlite_discovery_rows_trial",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::sqlite_prepared_write_replay_trial",
    ),
    (
        "azami-storage",
        "ledger::report_content::tests::measure_report_decoders",
    ),
    (
        "azami-storage",
        "ledger::member_discovery_tests::directory_trial::sqlite_directory_trial",
    ),
    (
        "azami-storage",
        "ledger::member_discovery_tests::sqlite_discovery_rows_trial",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::sqlite_idle_message_notice_replays",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::sqlite_prepared_write_replays_history_once",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::writer_trial::incremental_writer_trial_sqlite",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::writer_trial::incremental_writer_trial_postgres",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::writer_trial::shared_history_overlap_sqlite",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::writer_trial::shared_history_overlap_postgres",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::writer_history_keeps_nine_teams_sqlite",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::writer_history_keeps_nine_teams_postgres",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::delivery_history_trial::worker_delivery_history_trial_sqlite",
    ),
    (
        "azami-storage",
        "ledger::messages::tests::delivery_history_trial::worker_delivery_history_trial_postgres",
    ),
    (
        "azami-plugin-herdr",
        "observation::tests::measure_provider_snapshot",
    ),
    (
        "azami-worker::observations",
        "measure_worker_snapshot_to_current",
    ),
    (
        "xtask::bin/xtask",
        "trial::local::late_stop_tests::late_stop_fixture",
    ),
    (
        "xtask::bin/xtask",
        "trial::local::late_stop_tests::late_stop_services",
    ),
];

#[derive(Deserialize)]
struct NextestList {
    #[serde(rename = "rust-suites")]
    suites: BTreeMap<String, NextestSuite>,
}

#[derive(Deserialize)]
struct NextestSuite {
    testcases: BTreeMap<String, NextestCase>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct NextestCase {
    ignored: bool,
    filter_match: NextestFilterMatch,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "kebab-case")]
enum NextestFilterMatch {
    Matches,
    Mismatch,
}

type TestIdentity = (String, String);

fn postgres_selection_errors(inventory: &str, selection: &str) -> serde_json::Result<Vec<String>> {
    fn ignored_cases(list: &str) -> serde_json::Result<BTreeSet<TestIdentity>> {
        let mut cases = BTreeSet::new();
        for (binary, suite) in serde_json::from_str::<NextestList>(list)?.suites {
            for (name, case) in suite.testcases {
                if case.ignored && case.filter_match == NextestFilterMatch::Matches {
                    cases.insert((binary.clone(), name));
                }
            }
        }
        Ok(cases)
    }

    let mut expected = ignored_cases(inventory)?;
    for &(binary, test) in NON_POSTGRES_IGNORED {
        expected.remove(&(binary.to_owned(), test.to_owned()));
    }
    let selected = ignored_cases(selection)?;
    let missing = expected.difference(&selected).map(|(binary, name)| {
        format!("Ignored test {binary}::{name} is not selected. Use a postgres_ name for PostgreSQL cases or register an explicit non-PostgreSQL exception.")
    });
    let extra = selected.difference(&expected).map(|(binary, name)| {
        format!("Non-PostgreSQL test {binary}::{name} is unexpectedly selected.")
    });
    Ok(missing.chain(extra).collect())
}

fn nextest_listing(filter: &[&str]) -> io::Result<String> {
    let output = Command::new("cargo")
        .args(["nextest", "list", "--message-format", "json"])
        .args(POSTGRES_TEST_ARGS)
        .args(filter)
        .stderr(Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "nextest list exited with {}",
            output.status
        )));
    }
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

fn run_postgres_test() -> bool {
    let start = std::time::Instant::now();
    let filter = ["-E", POSTGRES_TEST_FILTER];
    let compare = || -> io::Result<Vec<String>> {
        let inventory = nextest_listing(&["--ignore-default-filter"])?;
        let selected = nextest_listing(&filter)?;
        postgres_selection_errors(&inventory, &selected).map_err(io::Error::other)
    };
    match compare() {
        Ok(errors) if errors.is_empty() => {}
        Ok(errors) => {
            for error in errors {
                eprintln!("{error}");
            }
            return false;
        }
        Err(error) => {
            eprintln!("Could not verify PostgreSQL test selection: {error}");
            return false;
        }
    }
    let mut args = vec!["nextest", "run"];
    args.extend_from_slice(POSTGRES_TEST_ARGS);
    args.extend(["--no-tests=fail", filter[0], filter[1]]);
    let passed = run(&args);
    println!(
        "PostgreSQL adapter check: {:.3} seconds.",
        start.elapsed().as_secs_f64()
    );
    passed
}

#[cfg(test)]
mod postgres_selection_tests {
    use super::*;

    #[test]
    fn inventories_new_targets_and_rejects_missing_cases() {
        let inventory = r#"{"rust-suites":{"new-target":{"testcases":{
            "new_module::postgres_new_test":{"ignored":true,"filter-match":{"status":"matches"}},
            "new_module::ordinary_test":{"ignored":false,"filter-match":{"status":"matches"}},
            "other::undeclared_experiment":{"ignored":true,"filter-match":{"status":"matches"}}
        }}}}"#;
        let selected = r#"{"rust-suites":{"new-target":{"testcases":{
            "new_module::postgres_new_test":{"ignored":true,"filter-match":{"status":"matches"}}
        }}}}"#;
        let errors = postgres_selection_errors(inventory, selected).unwrap();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("other::undeclared_experiment"));

        let errors = postgres_selection_errors(inventory, r#"{"rust-suites":{}}"#).unwrap();
        assert_eq!(errors.len(), 2);
        assert!(
            errors
                .iter()
                .any(|error| error.contains("new_module::postgres_new_test"))
        );
    }
}

struct DependencyRule {
    crates: &'static [&'static str],
    row: &'static str,
    // None permits all workspace crates and is reserved for the assembly binary.
    allowed: Option<&'static [&'static str]>,
}

const CLIENT_SURFACE_DEPENDENCIES: &[&str] = &["packages/client", "packages/protocol", "domain/"];
const LOCALIZED_SURFACE_DEPENDENCIES: &[&str] = &[
    "packages/client",
    "packages/i18n",
    "packages/protocol",
    "domain/",
];

// Canonical workspace dependency policy described in ADR 0002.
const DEPENDENCY_RULES: &[DependencyRule] = &[
    DependencyRule {
        crates: &["azami"],
        row: "apps/azami",
        allowed: None,
    },
    DependencyRule {
        crates: &["azami-server"],
        row: "apps/server",
        allowed: Some(&[
            "packages/application",
            "packages/config",
            "packages/storage",
            "packages/protocol",
            "packages/core",
            "domain/",
        ]),
    },
    DependencyRule {
        crates: &["azami-cli"],
        row: "apps/cli",
        allowed: Some(&[
            "packages/client",
            "packages/config",
            "packages/i18n",
            "packages/protocol",
            "domain/",
        ]),
    },
    DependencyRule {
        crates: &["azami-mcp"],
        row: "apps/mcp",
        allowed: Some(CLIENT_SURFACE_DEPENDENCIES),
    },
    DependencyRule {
        crates: &["azami-web"],
        row: "apps/web",
        allowed: Some(LOCALIZED_SURFACE_DEPENDENCIES),
    },
    DependencyRule {
        crates: &["azami-worker"],
        row: "apps/worker",
        allowed: Some(&[
            "packages/agent-runtime",
            "packages/client",
            "packages/config",
            "packages/i18n",
            "packages/message",
            "packages/protocol",
            "domain/",
            "packages/plugin",
        ]),
    },
    DependencyRule {
        crates: &["azami-agent-runtime"],
        row: "packages/agent-runtime",
        allowed: Some(&[]),
    },
    DependencyRule {
        crates: &["azami-message"],
        row: "packages/message",
        allowed: Some(&[]),
    },
    DependencyRule {
        crates: &["azami-application"],
        row: "packages/application",
        allowed: Some(&["packages/storage", "packages/core", "domain/"]),
    },
    DependencyRule {
        crates: &["azami-storage"],
        row: "packages/storage",
        allowed: Some(&["domain/"]),
    },
    DependencyRule {
        crates: &["azami-protocol"],
        row: "packages/protocol",
        allowed: Some(&["domain/"]),
    },
    DependencyRule {
        crates: &["azami-client"],
        row: "packages/client",
        allowed: Some(&["packages/origin", "packages/protocol"]),
    },
    DependencyRule {
        crates: &["azami-core"],
        row: "packages/core",
        allowed: Some(&["domain/", "packages/plugin"]),
    },
    DependencyRule {
        crates: &["azami-config"],
        row: "packages/config",
        allowed: Some(&["packages/origin"]),
    },
    DependencyRule {
        crates: &["azami-origin"],
        row: "packages/origin",
        allowed: Some(&[]),
    },
    DependencyRule {
        crates: &["azami-i18n"],
        row: "packages/i18n",
        allowed: Some(&[]),
    },
    DependencyRule {
        crates: &["azami-plugin"],
        row: "packages/plugin",
        allowed: Some(&[]),
    },
    DependencyRule {
        crates: &["azami-formation"],
        row: "domain/",
        allowed: Some(&["domain/"]),
    },
    DependencyRule {
        crates: &["azami-plugin-herdr"],
        row: "plugins/",
        allowed: Some(&["packages/plugin", "tests/e2e"]),
    },
    // The independent test harness uses Azami through its executable.
    DependencyRule {
        crates: &["azami-e2e"],
        row: "tests/e2e",
        allowed: Some(&[]),
    },
    // Workspace tooling is outside the product dependency table.
    DependencyRule {
        crates: &["xtask"],
        row: "xtask/",
        allowed: Some(&[]),
    },
];

fn dependency_rule(crate_name: &str) -> Option<&'static DependencyRule> {
    DEPENDENCY_RULES
        .iter()
        .find(|rule| rule.crates.contains(&crate_name))
}

fn dependency_violations(edges: &BTreeSet<(&str, &str)>) -> Vec<String> {
    let mut violations = Vec::new();
    for &(consumer, dependency) in edges {
        let (Some(rule), Some(target)) = (dependency_rule(consumer), dependency_rule(dependency))
        else {
            // Unlisted workspace crates are reported when checking the package list.
            continue;
        };
        if rule
            .allowed
            .is_some_and(|allowed| !allowed.contains(&target.row))
        {
            violations.push(format!(
                "Workspace rule {} forbids {consumer} -> {dependency}.",
                rule.row
            ));
        }
    }
    if depends_on(edges, "azami-server", "azami-i18n") {
        violations.push("The API server must not depend on azami-i18n, even transitively.".into());
    }
    for surface in ["azami-cli", "azami-mcp", "azami-web", "azami-worker"] {
        for server_internal in ["azami-application", "azami-storage"] {
            // The direct dependency rules already diagnose direct edges.
            if !edges.contains(&(surface, server_internal))
                && depends_on(edges, surface, server_internal)
            {
                violations.push(format!(
                    "Client surface {surface} must not depend on {server_internal} transitively."
                ));
            }
        }
    }
    violations
}

fn depends_on<'a>(edges: &BTreeSet<(&'a str, &'a str)>, from: &'a str, target: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut pending = vec![from];
    while let Some(crate_name) = pending.pop() {
        if crate_name == target {
            return true;
        }
        if seen.insert(crate_name) {
            pending.extend(
                edges
                    .range((crate_name, "")..)
                    .take_while(|(consumer, _)| *consumer == crate_name)
                    .map(|(_, dependency)| *dependency),
            );
        }
    }
    false
}

#[derive(Deserialize)]
struct WorkspaceMetadata {
    packages: Vec<WorkspacePackage>,
}

#[derive(Deserialize)]
struct WorkspacePackage {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<DeclaredDependency>,
}

#[derive(Deserialize)]
struct DeclaredDependency {
    name: String,
    path: Option<PathBuf>,
}

impl WorkspaceMetadata {
    fn dependency_edges(&self) -> BTreeSet<(&str, &str)> {
        let members: BTreeSet<_> = self
            .packages
            .iter()
            .map(|package| (package.name.as_str(), package.manifest_path.as_path()))
            .collect();
        let mut edges = BTreeSet::new();
        for package in &self.packages {
            for dependency in &package.dependencies {
                let Some(path) = &dependency.path else {
                    continue;
                };
                let manifest = path.join("Cargo.toml");
                if members.contains(&(dependency.name.as_str(), manifest.as_path())) {
                    edges.insert((package.name.as_str(), dependency.name.as_str()));
                }
            }
        }
        edges
    }
}

fn workspace_metadata(root: &Path) -> Option<WorkspaceMetadata> {
    // Read declared edges, including dev, build, optional, and target-specific dependencies.
    let output = Command::new("cargo")
        .current_dir(root)
        .args(["metadata", "--format-version=1", "--no-deps", "--locked"])
        .stderr(std::process::Stdio::inherit())
        .output();
    match output {
        Ok(output) if output.status.success() => {
            match serde_json::from_slice::<WorkspaceMetadata>(&output.stdout) {
                Ok(metadata) => Some(metadata),
                Err(error) => {
                    eprintln!("Could not read Cargo workspace metadata ({error}).");
                    None
                }
            }
        }
        Ok(output) => {
            eprintln!(
                "Could not read Cargo workspace metadata ({}).",
                output.status
            );
            None
        }
        Err(error) => {
            eprintln!("Could not run cargo metadata ({error}).");
            None
        }
    }
}

fn lint_inheritance_violation(package: &WorkspacePackage) -> Option<String> {
    let manifest = match std::fs::read_to_string(&package.manifest_path) {
        Ok(manifest) => manifest,
        Err(error) => {
            return Some(format!(
                "Could not read the manifest for workspace crate {} ({}): {error}",
                package.name,
                package.manifest_path.display()
            ));
        }
    };
    match manifest.parse::<toml::Table>() {
        Ok(manifest)
            if manifest
                .get("lints")
                .and_then(|lints| lints.get("workspace"))
                .and_then(toml::Value::as_bool)
                == Some(true) =>
        {
            None
        }
        Ok(_) => Some(format!(
            "Workspace crate {} must inherit workspace lints with `[lints] workspace = true`.",
            package.name
        )),
        Err(error) => Some(format!(
            "Could not parse the manifest for workspace crate {} ({}): {error}",
            package.name,
            package.manifest_path.display()
        )),
    }
}

fn workspace_violations(metadata: &WorkspaceMetadata) -> Vec<String> {
    let mut violations = dependency_violations(&metadata.dependency_edges());
    for package in &metadata.packages {
        if dependency_rule(&package.name).is_none() {
            violations.push(format!(
                "Workspace crate {} has no dependency rule. Add its crate name to DEPENDENCY_RULES in xtask/src/main.rs.",
                package.name
            ));
        }
        violations.extend(lint_inheritance_violation(package));
    }
    violations
}

fn check_workspace() -> bool {
    let Some(metadata) = workspace_metadata(workspace_root()) else {
        return false;
    };
    let violations = workspace_violations(&metadata);
    for violation in &violations {
        eprintln!("{violation}");
    }
    violations.is_empty()
}

fn check_skill_revisions(write: bool) -> bool {
    skill_revisions::run(workspace_root(), write)
        .inspect_err(|error| eprintln!("Could not verify bundled skill history ({error})."))
        .is_ok()
}

#[cfg(test)]
mod tests {

    #[test]
    fn source_check_rejects_tracked_experiment_fixtures() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let git = |args: &[&str]| {
            assert!(
                super::git_test_support::isolated_command("git")
                    .current_dir(root)
                    .args(args)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        };
        git(&["init", "-q"]);
        std::fs::create_dir_all(root.join("docs/experiments")).unwrap();
        std::fs::write(root.join("docs/experiments/existing.py"), b"").unwrap();
        assert!(super::check_tracked_fixture_sources(root));
        git(&["add", "-f", "docs/experiments/existing.py"]);
        assert!(!super::check_tracked_fixture_sources(root));
    }

    use super::*;

    #[test]
    fn rejects_new_dependency_violations() {
        let edges = BTreeSet::from([
            ("azami-cli", "azami-core"),
            ("azami-cli", "azami-plugin-herdr"),
            ("azami-cli", "azami-server"),
            ("azami-cli", "azami-storage"),
            ("azami-core", "azami-plugin-herdr"),
            ("azami-e2e", "azami-storage"),
            ("azami-plugin-herdr", "azami-core"),
            ("azami-plugin", "azami-formation"),
        ]);

        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule apps/cli forbids azami-cli -> azami-core.",
                "Workspace rule apps/cli forbids azami-cli -> azami-plugin-herdr.",
                "Workspace rule apps/cli forbids azami-cli -> azami-server.",
                "Workspace rule apps/cli forbids azami-cli -> azami-storage.",
                "Workspace rule packages/core forbids azami-core -> azami-plugin-herdr.",
                "Workspace rule tests/e2e forbids azami-e2e -> azami-storage.",
                "Workspace rule packages/plugin forbids azami-plugin -> azami-formation.",
                "Workspace rule plugins/ forbids azami-plugin-herdr -> azami-core.",
            ]
        );
    }

    #[test]
    fn client_depends_only_on_protocol_within_the_workspace() {
        let edges = BTreeSet::from([
            ("azami-client", "azami-config"),
            ("azami-client", "azami-formation"),
            ("azami-client", "azami-protocol"),
        ]);

        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule packages/client forbids azami-client -> azami-config.",
                "Workspace rule packages/client forbids azami-client -> azami-formation.",
            ]
        );
    }

    #[test]
    fn worker_can_use_config_and_runtime_without_linking_the_provider() {
        let edges = BTreeSet::from([
            ("azami-worker", "azami-agent-runtime"),
            ("azami-worker", "azami-config"),
            ("azami-worker", "azami-client"),
            ("azami-worker", "azami-message"),
            ("azami-worker", "azami-plugin"),
            ("azami-worker", "azami-plugin-herdr"),
        ]);

        assert_eq!(
            dependency_violations(&edges),
            ["Workspace rule apps/worker forbids azami-worker -> azami-plugin-herdr."]
        );
    }

    #[test]
    fn message_cannot_depend_on_application_or_provider_crates() {
        let edges = BTreeSet::from([
            ("azami-message", "azami-client"),
            ("azami-message", "azami-config"),
            ("azami-message", "azami-formation"),
            ("azami-message", "azami-i18n"),
            ("azami-message", "azami-plugin-herdr"),
        ]);

        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule packages/message forbids azami-message -> azami-client.",
                "Workspace rule packages/message forbids azami-message -> azami-config.",
                "Workspace rule packages/message forbids azami-message -> azami-formation.",
                "Workspace rule packages/message forbids azami-message -> azami-i18n.",
                "Workspace rule packages/message forbids azami-message -> azami-plugin-herdr.",
            ]
        );
    }

    #[test]
    fn agent_runtime_has_no_workspace_dependencies() {
        let edges = BTreeSet::from([
            ("azami-agent-runtime", "azami-formation"),
            ("azami-agent-runtime", "azami-plugin-herdr"),
        ]);

        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule packages/agent-runtime forbids azami-agent-runtime -> azami-formation.",
                "Workspace rule packages/agent-runtime forbids azami-agent-runtime -> azami-plugin-herdr.",
            ]
        );
    }

    #[test]
    fn config_has_no_workspace_dependencies() {
        let edges = BTreeSet::from([
            ("azami-config", "azami-formation"),
            ("azami-config", "azami-plugin-herdr"),
        ]);

        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule packages/config forbids azami-config -> azami-formation.",
                "Workspace rule packages/config forbids azami-config -> azami-plugin-herdr.",
            ]
        );
    }

    #[test]
    fn i18n_has_no_workspace_dependencies() {
        let edges = BTreeSet::from([
            ("azami-i18n", "azami-config"),
            ("azami-i18n", "azami-formation"),
            ("azami-i18n", "azami-plugin-herdr"),
        ]);
        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule packages/i18n forbids azami-i18n -> azami-config.",
                "Workspace rule packages/i18n forbids azami-i18n -> azami-formation.",
                "Workspace rule packages/i18n forbids azami-i18n -> azami-plugin-herdr.",
            ]
        );
    }

    #[test]
    fn server_cannot_reach_i18n_through_workspace_dependencies() {
        let edges = BTreeSet::from([
            ("azami-server", "azami-application"),
            ("azami-application", "azami-core"),
            ("azami-core", "azami-i18n"),
        ]);
        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule packages/core forbids azami-core -> azami-i18n.",
                "The API server must not depend on azami-i18n, even transitively.",
            ]
        );
    }

    #[test]
    fn client_surfaces_cannot_reach_server_internals_through_shared_crates() {
        let edges = BTreeSet::from([
            ("azami-cli", "azami-client"),
            ("azami-mcp", "azami-client"),
            ("azami-web", "azami-client"),
            ("azami-worker", "azami-client"),
            ("azami-client", "azami-protocol"),
            ("azami-protocol", "azami-application"),
            ("azami-application", "azami-storage"),
        ]);
        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule packages/protocol forbids azami-protocol -> azami-application.",
                "Client surface azami-cli must not depend on azami-application transitively.",
                "Client surface azami-cli must not depend on azami-storage transitively.",
                "Client surface azami-mcp must not depend on azami-application transitively.",
                "Client surface azami-mcp must not depend on azami-storage transitively.",
                "Client surface azami-web must not depend on azami-application transitively.",
                "Client surface azami-web must not depend on azami-storage transitively.",
                "Client surface azami-worker must not depend on azami-application transitively.",
                "Client surface azami-worker must not depend on azami-storage transitively.",
            ]
        );
    }

    #[test]
    fn workspace_check_rejects_a_member_missing_lint_inheritance() {
        let fixture = tempfile::Builder::new().prefix("azami-").tempdir().unwrap();
        let root = fixture.path();
        std::fs::write(
            root.join("Cargo.toml"),
            r#"[workspace]
members = ["crates/*"]
resolver = "3"

[workspace.lints.rust]
unsafe_code = "forbid"
"#,
        )
        .unwrap();

        let member = root.join("crates/core");
        let manifest = member.join("Cargo.toml");
        std::fs::create_dir_all(member.join("src")).unwrap();
        std::fs::write(member.join("src/lib.rs"), "").unwrap();
        let package = r#"[package]
name = "azami-core"
version = "0.0.0"
edition = "2024"
"#;

        std::fs::write(&manifest, package).unwrap();
        let metadata = workspace_metadata(root).unwrap();
        assert_eq!(
            workspace_violations(&metadata),
            [
                "Workspace crate azami-core must inherit workspace lints with `[lints] workspace = true`."
            ]
        );

        std::fs::write(&manifest, format!("{package}\n[lints]\nworkspace = true\n")).unwrap();
        let metadata = workspace_metadata(root).unwrap();
        assert!(workspace_violations(&metadata).is_empty());
    }

    #[test]
    fn workspace_check_accepts_the_current_workspace() {
        let metadata = workspace_metadata(workspace_root()).unwrap();

        assert_eq!(workspace_violations(&metadata), Vec::<String>::new());
    }

    #[test]
    fn metadata_tracks_renamed_and_target_specific_workspace_dependencies() {
        let metadata: WorkspaceMetadata = serde_json::from_value(serde_json::json!({
            "packages": [
                {
                    "name": "azami-cli",
                    "manifest_path": "/workspace/apps/cli/Cargo.toml",
                    "dependencies": [
                        {"name": "azami-server", "path": "/workspace/apps/server", "rename": "launcher"},
                        {"name": "azami-storage", "path": "/workspace/packages/storage", "kind": "dev", "target": "cfg(unix)", "optional": true},
                        {"name": "azami-core", "path": "/outside/core"},
                        {"name": "azami-core", "path": null, "source": "registry+https://example.invalid/index"}
                    ]
                },
                {"name": "azami-server", "manifest_path": "/workspace/apps/server/Cargo.toml", "dependencies": []},
                {"name": "azami-storage", "manifest_path": "/workspace/packages/storage/Cargo.toml", "dependencies": []},
                {"name": "azami-core", "manifest_path": "/workspace/packages/core/Cargo.toml", "dependencies": []}
            ]
        }))
        .unwrap();

        let edges = metadata.dependency_edges();
        assert_eq!(
            edges,
            BTreeSet::from([
                ("azami-cli", "azami-server"),
                ("azami-cli", "azami-storage")
            ])
        );
        assert_eq!(
            dependency_violations(&edges),
            [
                "Workspace rule apps/cli forbids azami-cli -> azami-server.",
                "Workspace rule apps/cli forbids azami-cli -> azami-storage.",
            ]
        );
    }

    #[test]
    fn assembly_binary_and_documented_dependencies_are_allowed() {
        let edges = BTreeSet::from([
            ("azami", "azami-cli"),
            ("azami", "azami-server"),
            ("azami", "azami-worker"),
            ("azami", "azami-plugin-herdr"),
            ("azami-cli", "azami-config"),
            ("azami-cli", "azami-i18n"),
            ("azami-web", "azami-i18n"),
            ("azami-worker", "azami-client"),
            ("azami-worker", "azami-i18n"),
            ("azami-worker", "azami-plugin"),
            ("azami-client", "azami-protocol"),
            ("azami-protocol", "azami-formation"),
            ("azami-core", "azami-plugin"),
            ("azami-plugin-herdr", "azami-plugin"),
            ("azami-plugin-herdr", "azami-e2e"),
            ("azami-server", "azami-application"),
            ("azami-server", "azami-config"),
            ("azami-application", "azami-formation"),
            ("azami-application", "azami-storage"),
        ]);

        assert!(dependency_violations(&edges).is_empty());
    }
}
