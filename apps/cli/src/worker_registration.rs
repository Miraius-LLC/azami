//! Public results for Worker recovery and revocation.

use std::io::{self, Write};

use crate::Language;

/// Render the Node registration invocation shown in CLI guidance.
#[must_use]
pub fn node_registration_command(origin: &str, replace: bool) -> String {
    let server = crate::quote_shell_word(origin);
    let option = if replace { " --replace" } else { "" };
    format!("azami node add {server}{option}")
}

/// Confirm removal of the local Node enrollment and login service.
///
/// # Errors
/// Returns an error if the confirmation cannot be written.
pub fn write_node_deleted(
    mut output: impl Write,
    json: bool,
    language: Language,
    origin: Option<&str>,
    retained_files: &[std::path::PathBuf],
) -> io::Result<()> {
    if json {
        let result = serde_json::json!({
            "origin": origin, "operation": "deleted", "retained_files": retained_files,
            "next_command": origin.map(|origin| node_registration_command(origin, false)),
        });
        return crate::write_json(output, &crate::SuccessReport { result });
    }
    let message = crate::diagnostics::render(language, "cli-node-deleted", &[]);
    writeln!(output, "{message}")?;
    for path in retained_files {
        writeln!(output, "{}", path.display())?;
    }
    if let Some(origin) = origin {
        writeln!(output, "{}", node_registration_command(origin, false))?;
    }
    Ok(())
}
