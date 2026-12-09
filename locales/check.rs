//! Build-time checks for the shared product catalog.

use azami_i18n::{CatalogCheckError, check_catalogs};

const ENGLISH: &str = include_str!("en.ftl");
const JAPANESE: &str = include_str!("ja.ftl");
const REQUIRED_MESSAGES: &[(&str, &[&str])] = &[
    ("cli-about", &[]),
    ("cli-command-config", &[]),
    ("cli-command-explain", &[]),
    ("cli-command-server", &[]),
    ("cli-command-worker", &[]),
    ("cli-command-mcp", &[]),
    ("cli-command-migrate", &[]),
    ("cli-command-help", &[]),
    ("cli-option-lang", &[]),
    ("cli-option-json", &[]),
    ("cli-option-config", &[]),
    ("cli-option-listen", &[]),
    ("cli-option-bind-address", &[]),
    ("cli-option-check-ready", &[]),
    ("cli-option-help", &[]),
    ("cli-option-version", &[]),
    ("cli-option-subcommand", &[]),
    ("cli-heading-usage", &[]),
    ("cli-heading-commands", &[]),
    ("cli-heading-arguments", &[]),
    ("cli-heading-options", &[]),
    ("cli-example", &[]),
    ("cli-error-invalid-arguments", &[]),
    ("cli-error-invalid-migrate-arguments", &[]),
    ("cli-error-server-failed", &[]),
    ("cli-error-readiness-check-failed", &[]),
    ("cli-error-worker-not-implemented", &[]),
    ("cli-error-mcp-not-implemented", &[]),
    ("cli-error-output-failed", &[]),
    ("cli-error-check-failed", &[]),
    ("cli-error-timeout", &[]),
    ("cli-error-resource-exhausted", &[]),
    ("cli-error-invalid-configuration", &[]),
    ("cli-error-client-deadline-exceeded", &[]),
    ("cli-error-client-unavailable", &[]),
    ("cli-error-client-outcome-unknown", &[]),
    ("cli-error-client-endpoint-rejected", &[]),
    ("cli-error-client-tls-failed", &[]),
    ("cli-error-client-authentication-failed", &[]),
    ("cli-error-client-protocol-incompatible", &[]),
    ("cli-error-client-server-error-unknown", &[]),
    ("cli-error-client-member-credential-rejected", &[]),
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
