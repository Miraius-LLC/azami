//! Build-time checks for the shared product catalog.

use azami_i18n::{CatalogCheckError, check_catalogs};

const ENGLISH: &str = include_str!("en.ftl");
const JAPANESE: &str = include_str!("ja.ftl");
const REQUIRED_MESSAGES: &[(&str, &[&str])] = &[
    ("cli-about", &[]),
    ("cli-command-server", &[]),
    ("cli-command-worker", &[]),
    ("cli-command-mcp", &[]),
    ("cli-command-migrate", &[]),
    ("cli-command-help", &[]),
    ("cli-option-lang", &[]),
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
