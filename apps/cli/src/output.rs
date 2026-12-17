use std::io::{self, Write};

use azami_i18n::Language;
use serde::Serialize;

use crate::catalog::cached_product_catalog;

/// Machine output from a successful command.
#[derive(Serialize)]
pub struct SuccessReport<T> {
    pub result: T,
}

/// Write one JSON record followed by a newline.
pub fn write_json(mut output: impl Write, report: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut output, report)?;
    output.write_all(b"\n")
}

pub(super) fn product_message(language: Language, key: &str) -> Option<String> {
    cached_product_catalog(language)?.render(key, &[]).ok()
}

/// Render fixed service-management prose through the product catalog.
pub fn service_message(language: Language, key: &str) -> String {
    let key = format!("cli-service-{key}");
    product_message(language, &key)
        .or_else(|| product_message(Language::English, &key))
        .unwrap_or(key)
}

/// Render setup labels using the shared product catalog.
pub fn setup_message(language: Language, key: &str) -> String {
    let key = format!("cli-setup-{key}");
    crate::diagnostics::render(language, &key, &[])
}
