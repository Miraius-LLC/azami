//! Public results for Worker recovery and revocation.

use std::io::{self, Write};

use azami_i18n::MessageValue;

use crate::Language;

/// Render the Node registration invocation shown in CLI guidance.
#[must_use]
pub fn node_registration_command(origin: &str, replace: bool) -> String {
    let server = crate::quote_shell_word(origin);
    let option = if replace { " --replace" } else { "" };
    format!("azami node add {server}{option}")
}

/// Confirm local Worker credential removal and show the fresh registration command.
///
/// # Errors
/// Returns an error if the confirmation cannot be written.
pub fn write_worker_forget(
    mut output: impl Write,
    json: bool,
    language: Language,
    origin: &str,
) -> io::Result<()> {
    let next_command = node_registration_command(origin, false);
    if json {
        let result = serde_json::json!({
            "origin": origin, "operation": "forgotten", "next_command": next_command,
        });
        return crate::write_json(output, &crate::SuccessReport { result });
    }
    let message = crate::diagnostics::render(
        language,
        "cli-worker-forgotten",
        &[("origin", MessageValue::Text(origin))],
    );
    writeln!(output, "{message}\n{next_command}")
}
