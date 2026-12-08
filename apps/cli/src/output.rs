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
