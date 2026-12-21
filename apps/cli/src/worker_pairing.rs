//! Human presentation for the existing Worker enrollment flow.

use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use azami_i18n::MessageValue;

use crate::{Language, catalog::cached_product_catalog, quote_shell_word};

/// Prior local enrollment and its Server-verified impact, if available.
#[derive(Clone, Debug, serde::Serialize)]
pub struct EnrollmentImpact {
    pub origin: String,
    pub node_id: Option<String>,
    pub team_seat_counts: BTreeMap<String, u64>,
}

impl EnrollmentImpact {
    pub fn revoke_command(&self) -> Option<String> {
        let node = self.node_id.as_ref()?;
        Some(format!(
            "azami worker revoke {} {}",
            quote_shell_word(&self.origin),
            quote_shell_word(node)
        ))
    }
}

fn render(language: Language, key: &str, values: &[(&str, MessageValue<'_>)]) -> String {
    cached_product_catalog(language)
        .expect("validated product catalog")
        .render(key, values)
        .expect("Worker enrollment guidance")
}

/// Show the previous registration and the effect of replacing it.
pub fn replacement_guidance(language: Language, previous: &[EnrollmentImpact]) -> String {
    let mut lines = enrollment_context(language, previous);
    lines.push(render(
        language,
        "cli-error-worker-replacement-required",
        &[],
    ));
    lines.join("\n")
}

fn enrollment_context(language: Language, previous: &[EnrollmentImpact]) -> Vec<String> {
    let mut lines = Vec::new();
    for enrollment in previous {
        let origin = MessageValue::Text(&enrollment.origin);
        if let Some(node) = &enrollment.node_id {
            lines.push(render(
                language,
                "cli-join-existing-node",
                &[("origin", origin), ("node", MessageValue::Text(node))],
            ));
            if enrollment.team_seat_counts.is_empty() {
                lines.push(render(language, "cli-join-no-active-seats", &[]));
            }
            for (team, count) in &enrollment.team_seat_counts {
                lines.push(render(
                    language,
                    "cli-join-active-team",
                    &[
                        ("team", MessageValue::Text(team)),
                        ("count", MessageValue::Text(&count.to_string())),
                    ],
                ));
            }
        } else {
            lines.push(render(
                language,
                "cli-join-impact-unknown",
                &[("origin", origin)],
            ));
        }
    }
    lines
}

/// Ask for a literal affirmative answer before the pairing prompt.
pub fn replacement_prompt(language: Language, previous: &[EnrollmentImpact]) -> String {
    format!(
        "{}\n{}",
        replacement_guidance(language, previous),
        render(language, "cli-join-confirm-replacement", &[])
    )
}

/// Explain how the Operator can retire each old registration after cleanup.
pub fn replacement_completed(language: Language, previous: &[EnrollmentImpact]) -> String {
    let mut lines = vec![render(language, "cli-join-replacement-completed", &[])];
    lines.extend(enrollment_context(language, previous));
    for enrollment in previous {
        let line = if let Some(command) = enrollment.revoke_command() {
            render(
                language,
                "cli-join-revoke-old-node",
                &[("command", MessageValue::Text(&command))],
            )
        } else {
            render(
                language,
                "cli-join-revoke-unknown-node",
                &[("origin", MessageValue::Text(&enrollment.origin))],
            )
        };
        lines.push(line);
    }
    lines.join("\n")
}

/// Write the explicit terminal secret display, then secret-free instructions.
pub fn write_worker_pairing(
    mut output: impl Write,
    mut guidance: impl Write,
    language: Language,
    node_id: &str,
    pairing_input: &str,
    origin: &str,
) -> io::Result<()> {
    let catalog = cached_product_catalog(language).expect("validated product catalog");
    let node = catalog.render("cli-pairing-node", &[]).expect("Node label");
    let input = catalog
        .render("cli-pairing-input", &[])
        .expect("input label");
    writeln!(output, "{node}: {node_id}\n{input}:\n{pairing_input}")?;
    output.flush()?;
    let command = format!("azami worker join {}", quote_shell_word(origin));
    let next = catalog
        .render(
            "cli-pairing-next",
            &[("command", MessageValue::Text(&command))],
        )
        .expect("pairing guidance");
    writeln!(guidance, "{next}")?;
    guidance.flush()
}

/// Explain hidden terminal entry. Callers suppress this prompt in JSON mode.
pub fn worker_join_prompt(language: Language) -> String {
    render(language, "cli-join-prompt", &[])
}

/// Prompt for the Operator token after terminal echo is disabled.
pub fn worker_pairing_operator_prompt(language: Language) -> String {
    render(language, "cli-pairing-operator-prompt", &[])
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
    let message = render(
        language,
        "cli-worker-recovered",
        &[("origin", MessageValue::Text(&origin))],
    );
    writeln!(output, "{message}")
}

/// The confirmed outcome of a Worker registration command.
pub enum WorkerRegistrationStatus {
    Enrolled,
    Revoked,
}

impl WorkerRegistrationStatus {
    /// Write the confirmed registration outcome, using only public identifiers.
    ///
    /// # Errors
    /// Returns an error if the result cannot be written.
    pub fn write(
        self,
        mut output: impl Write,
        json: bool,
        language: Language,
        node: &str,
        origin: &str,
        previous: &[EnrollmentImpact],
    ) -> io::Result<()> {
        let (status, key) = match self {
            Self::Enrolled => ("enrolled", "cli-worker-enrolled"),
            Self::Revoked => ("revoked", "cli-worker-revoked"),
        };
        if json {
            let mut result =
                serde_json::json!({"status": status, "node_id": node, "server_url": origin});
            if !previous.is_empty() {
                result["previous_enrollments"] = serde_json::json!(previous);
                result["cleanup"] =
                    serde_json::json!(replacement_completed(Language::English, previous));
            }
            return crate::write_json(output, &crate::SuccessReport { result });
        }
        let node = node.escape_debug().to_string();
        let origin = origin.escape_debug().to_string();
        let message = crate::diagnostics::render(
            language,
            key,
            &[
                ("node", MessageValue::Text(&node)),
                ("origin", MessageValue::Text(&origin)),
            ],
        );
        writeln!(output, "{message}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_guidance_keep_the_secret_on_its_own_stdout_line() {
        for (language, label) in [
            (Language::English, "Pairing input"),
            (Language::Japanese, "ペアリング入力"),
        ] {
            let mut output = Vec::new();
            let mut guidance = Vec::new();
            write_worker_pairing(
                &mut output,
                &mut guidance,
                language,
                "fixture-node",
                "fixture-pairing",
                "https://example.test:7443",
            )
            .unwrap();
            assert_eq!(
                String::from_utf8(output).unwrap(),
                format!("Node ID: fixture-node\n{label}:\nfixture-pairing\n")
            );
            let guidance = String::from_utf8(guidance).unwrap();
            assert!(guidance.contains("azami worker join 'https://example.test:7443'"));
            assert!(!guidance.contains("fixture-pairing"));
        }
    }

    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    #[test]
    fn output_failures_stop_without_retry() {
        for fail_result in [true, false] {
            let mut output = Vec::new();
            let error = if fail_result {
                write_worker_pairing(
                    Broken,
                    &mut output,
                    Language::English,
                    "node",
                    "fixture-pairing",
                    "https://example.test",
                )
            } else {
                write_worker_pairing(
                    &mut output,
                    Broken,
                    Language::English,
                    "node",
                    "fixture-pairing",
                    "https://example.test",
                )
            }
            .unwrap_err();
            if fail_result {
                assert!(output.is_empty());
            }
            let failure = crate::Failure::OutputFailed(error);
            let report = failure.report();
            assert_eq!(report.code, "output_failed");
            assert_eq!(report.exit_code, 74);
            assert!(!report.retry_safe);
            assert!(!report.message.contains("fixture-pairing"));
        }
    }
}
