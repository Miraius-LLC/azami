//! Build-time checks for the shared product catalog.

use azami_i18n::{CatalogCheckError, check_catalogs};

const ENGLISH: &str = include_str!("en.ftl");
const JAPANESE: &str = include_str!("ja.ftl");
const REQUIRED_MESSAGES: &[(&str, &[&str])] =
    &[("cli-about", &[]), ("worker-member-guidance", &["role"])];

pub fn check() -> Result<(), CatalogCheckError> {
    println!("cargo:rerun-if-changed=../../locales/check.rs");
    println!("cargo:rerun-if-changed=../../locales/en.ftl");
    println!("cargo:rerun-if-changed=../../locales/ja.ftl");
    check_catalogs(ENGLISH, JAPANESE, REQUIRED_MESSAGES)
}
