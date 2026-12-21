//! Public results for Worker recovery and revocation.

use std::io::{self, Write};

use azami_i18n::MessageValue;

use crate::Language;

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
