//! Human presentation for the existing Worker enrollment flow.

use std::io::{self, Write};

use azami_i18n::MessageValue;

use crate::{Language, catalog::cached_product_catalog, quote_shell_word};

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
    cached_product_catalog(language)
        .expect("validated product catalog")
        .render("cli-join-prompt", &[])
        .expect("join prompt")
}

/// The completed change to a Worker registration.
pub enum WorkerRegistrationStatus {
    Enrolled,
    Revoked,
}

impl WorkerRegistrationStatus {
    /// Write the confirmed registration change, using only public identifiers.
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
    ) -> io::Result<()> {
        let (status, key) = match self {
            Self::Enrolled => ("enrolled", "cli-worker-enrolled"),
            Self::Revoked => ("revoked", "cli-worker-revoked"),
        };
        if json {
            return crate::write_json(
                output,
                &crate::SuccessReport {
                    result: serde_json::json!({"status": status, "node_id": node, "server_url": origin}),
                },
            );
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
