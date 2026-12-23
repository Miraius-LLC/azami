//! Localized terminal prompts. Only the requester renders both shared values.

#[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
use std::io::BufRead as _;
use std::io::{self, Write as _};

use azami_cli::Language;
#[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
use azami_client::code_enrollment::CodeEnrollmentPreview;
use azami_client::{
    ClientError,
    code_enrollment::{CodeEnrollmentAttempt, EnrollmentScope},
};
use azami_i18n::MessageValue::Text;
use secrecy::{ExposeSecret as _, SecretString};

use super::{EnrollmentTerminal, LocalError, Result};

pub(super) struct Terminal {
    pub(super) language: Language,
}

impl Terminal {
    fn render(&self, key: &str, values: &[(&str, azami_i18n::MessageValue<'_>)]) -> Result<String> {
        azami_cli::product_catalog(self.language)
            .and_then(|catalog| catalog.render(key, values))
            .map_err(|_| ClientError::InvalidConfiguration.into())
    }

    pub(super) fn line(
        &self,
        key: &str,
        values: &[(&str, azami_i18n::MessageValue<'_>)],
    ) -> Result<()> {
        let text = self.render(key, values)?;
        writeln!(io::stderr().lock(), "{text}").map_err(|_| LocalError::Terminal.into())
    }

    pub(super) fn effects(&self, attempt: &CodeEnrollmentAttempt) -> Result<()> {
        for effect in &attempt.effects {
            let key = match effect.scope.as_known() {
                Some(EnrollmentScope::Client) => "cli-enrollment-operator-effect",
                Some(EnrollmentScope::Worker) if effect.replaces_existing_node => {
                    "cli-enrollment-replace-effect"
                }
                Some(EnrollmentScope::Worker) => "cli-enrollment-worker-effect",
                _ => return Err(ClientError::ProtocolIncompatible.into()),
            };
            let node = effect
                .node_id
                .as_deref()
                .unwrap_or("-")
                .escape_debug()
                .to_string();
            self.line(key, &[("node", Text(&node))])?;
            if let Some(id) = &effect.credential_id {
                self.line(
                    "cli-enrollment-credential-id",
                    &[("id", Text(&id.escape_debug().to_string()))],
                )?;
            }
        }
        Ok(())
    }

    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    async fn hidden(&self, key: &str) -> Result<SecretString> {
        let prompt = self.render(key, &[])?;
        let mut cancellation =
            crate::worker_registration::Cancellation::new().map_err(|_| LocalError::Terminal)?;
        let input = crate::worker_registration::terminal_line(Some(&prompt), &mut cancellation)
            .await
            .map_err(|_| LocalError::Terminal)?;
        Ok(SecretString::from(input.trim()))
    }
}

impl EnrollmentTerminal for Terminal {
    fn request(&self, origin: &str, code: &SecretString, phrase: &SecretString) -> Result<()> {
        let code = code.expose_secret().escape_debug().to_string();
        let phrase = phrase.expose_secret().escape_debug().to_string();
        self.line(
            "cli-enrollment-request",
            &[
                ("origin", Text(origin)),
                ("code", Text(&code)),
                ("phrase", Text(&phrase)),
            ],
        )
    }

    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    async fn code(&self, origin: &str) -> Result<SecretString> {
        self.line("cli-enrollment-origin", &[("origin", Text(origin))])?;
        self.hidden("cli-enrollment-enter-code").await
    }

    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    fn preview(&self, preview: &CodeEnrollmentPreview) -> Result<()> {
        let attempt = preview
            .attempt
            .as_option()
            .ok_or(ClientError::ProtocolIncompatible)?;
        let label = preview
            .device_label
            .as_deref()
            .unwrap_or("-")
            .escape_debug()
            .to_string();
        let deadline = azami_cli::format_unix_millis(attempt.expires_at_unix_ms)
            .ok_or(ClientError::ProtocolIncompatible)?;
        self.line(
            "cli-enrollment-preview",
            &[
                ("origin", Text(&attempt.origin)),
                ("label", Text(&label)),
                ("deadline", Text(&deadline)),
            ],
        )?;
        self.effects(attempt)
    }

    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    async fn phrase(&self) -> Result<SecretString> {
        self.hidden("cli-enrollment-enter-phrase").await
    }

    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    async fn confirm(&self) -> Result<bool> {
        let text = self.render("cli-enrollment-confirm", &[])?;
        write!(io::stderr().lock(), "{text} ").map_err(|_| LocalError::Terminal)?;
        io::stderr()
            .lock()
            .flush()
            .map_err(|_| LocalError::Terminal)?;
        let mut line = String::new();
        io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|_| LocalError::Terminal)?;
        Ok(line.trim().eq_ignore_ascii_case("y") || line.trim().eq_ignore_ascii_case("yes"))
    }

    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    fn approved(&self) -> Result<()> {
        self.line("cli-enrollment-approved", &[])
    }
}
