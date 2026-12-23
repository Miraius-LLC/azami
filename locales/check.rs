//! Build-time checks for the shared product catalog.

use azami_i18n::{CatalogCheckError, check_catalogs};

const ENGLISH: &str = include_str!("en.ftl");
const JAPANESE: &str = include_str!("ja.ftl");
// Failure diagnostic requirements are checked by the CLI tests.
const REQUIRED_MESSAGES: &[(&str, &[&str])] = &[
    ("cli-about", &[]),
    ("cli-command-config", &[]),
    ("cli-command-config-show", &[]),
    ("cli-command-server", &[]),
    ("cli-command-worker", &[]),
    ("cli-worker-connected", &[]),
    ("cli-worker-waiting", &[]),
    ("cli-worker-interrupted", &[]),
    ("cli-worker-restored", &[]),
    ("cli-worker-stopping", &[]),
    ("cli-worker-keep-open", &[]),
    ("cli-command-migrate", &[]),
    ("cli-command-help", &[]),
    ("cli-command-reports", &[]),
    ("cli-option-page-token", &[]),
    ("cli-option-page-size", &[]),
    ("cli-task-reports-empty", &[]),
    ("cli-task-report-kind-progress", &[]),
    ("cli-task-report-kind-result", &[]),
    ("cli-task-report-kind-unknown", &[]),
    ("cli-task-report-no-body", &[]),
    ("cli-task-reports-more", &["token"]),
    ("cli-option-lang", &[]),
    ("cli-option-json", &[]),
    ("cli-option-config", &[]),
    ("cli-option-listen", &[]),
    ("cli-option-bind-address", &[]),
    ("cli-option-help", &[]),
    ("cli-option-version", &[]),
    ("cli-option-subcommand", &[]),
    ("cli-heading-usage", &[]),
    ("cli-heading-commands", &[]),
    ("cli-heading-arguments", &[]),
    ("cli-heading-options", &[]),
    ("cli-example", &[]),
    ("cli-example-task-create", &[]),
    ("cli-example-status", &[]),
    // The picker also renders this message directly.
    ("cli-error-seat-identity-pending", &[]),
    ("picker-new-run", &["formation"]),
    ("picker-active-run", &["formation", "time"]),
    ("picker-unassigned", &[]),
    ("picker-controls", &[]),
    ("worker-member-guidance", &["role"]),
];

pub fn check() -> Result<(), CatalogCheckError> {
    println!("cargo:rerun-if-changed=../../locales/check.rs");
    println!("cargo:rerun-if-changed=../../locales/en.ftl");
    println!("cargo:rerun-if-changed=../../locales/ja.ftl");
    check_catalogs(ENGLISH, JAPANESE, REQUIRED_MESSAGES)
}
