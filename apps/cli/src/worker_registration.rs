//! Public results for Worker recovery and revocation.

use std::io::{self, Write};

use azami_i18n::MessageValue;

use crate::Language;

/// Confirm local Worker credential removal and show the fresh join command.
///
/// # Errors
/// Returns an error if the confirmation cannot be written.
pub fn write_worker_forget(
    mut output: impl Write,
    json: bool,
    language: Language,
    origin: &str,
) -> io::Result<()> {
    let next_command = format!(
        "azami worker join {} --code",
        crate::quote_shell_word(origin)
    );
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

/// Confirm that the existing enrollment was verified and its server origin saved.
///
/// # Errors
/// Returns an error if the confirmation cannot be written.
pub fn write_worker_recovery(
    mut output: impl Write,
    language: Language,
    origin: &str,
) -> io::Result<()> {
    let origin = origin.escape_debug().to_string();
    let message = crate::diagnostics::render(
        language,
        "cli-worker-recovered",
        &[("origin", MessageValue::Text(&origin))],
    );
    writeln!(output, "{message}")
}

/// Write the confirmed revocation using only public identifiers.
///
/// # Errors
/// Returns an error if the result cannot be written.
pub fn write_worker_revocation(
    mut output: impl Write,
    json: bool,
    language: Language,
    node: &str,
    origin: &str,
) -> io::Result<()> {
    if json {
        let result =
            serde_json::json!({"status": "revoked", "node_id": node, "server_url": origin});
        return crate::write_json(output, &crate::SuccessReport { result });
    }
    let node = node.escape_debug().to_string();
    let origin = origin.escape_debug().to_string();
    let message = crate::diagnostics::render(
        language,
        "cli-worker-revoked",
        &[
            ("node", MessageValue::Text(&node)),
            ("origin", MessageValue::Text(&origin)),
        ],
    );
    writeln!(output, "{message}")
}
