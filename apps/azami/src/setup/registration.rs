//! Offer the standalone enrollment flow after the setup plan has run.

use std::io::{self, Write as _};

use azami_cli::{Failure, Language, setup_message};
use azami_config::{
    CLIENT_TOKEN_ENV, CredentialScope, CredentialStore, CredentialTarget, Invocation, resolve,
};

use crate::code_enrollment::{self, Scopes};

#[derive(Default)]
pub(super) struct Registration {
    origin: Option<String>,
    choices: Vec<Scopes>,
}

impl Registration {
    pub(super) fn detect() -> Self {
        Self::detect_local().unwrap_or_default()
    }

    fn detect_local() -> Result<Self, Failure> {
        let (local, environment) = crate::operator_configuration()?;
        let settings = resolve(local.inputs(), &environment, &Invocation::default())
            .map_err(crate::formation_configuration_failure)?;
        let configured = settings
            .server_url
            .map(|origin| origin.value.origin().ascii_serialization());

        // The Worker may already have its own saved origin, independently of login.
        let (worker_origin, worker) = super::worker_enrollment_status().unwrap_or_default();
        let token = std::env::var_os(CLIENT_TOKEN_ENV);
        let origin = configured.or(worker_origin);
        let operator = if let Some(origin) = &origin {
            let target = CredentialTarget::new(origin, CredentialScope::Client)
                .map_err(crate::formation_configuration_failure)?;
            CredentialStore::from_environment()
                .resolve(&target, None, token, true)
                .is_ok_and(|credential| credential.is_none())
        } else {
            token.is_none()
        };

        let mut choices = Vec::new();
        if operator {
            choices.push(Scopes::Operator);
        }
        if worker {
            choices.push(Scopes::Worker);
        }
        if operator && worker {
            choices.push(Scopes::Both);
        }
        Ok(Self { origin, choices })
    }

    pub(super) fn commands(&self) -> Vec<String> {
        self.choices
            .iter()
            .map(|scope| scope.command(self.origin.as_deref().unwrap_or("SERVER"), false))
            .collect()
    }

    pub(super) async fn offer(&self, language: Language) -> Result<Option<Scopes>, Failure> {
        if self.choices.is_empty() {
            return Ok(None);
        }
        let text = |key| setup_message(language, key);
        eprintln!("\n{}", text("registration-title"));
        for (index, scope) in self.choices.iter().enumerate() {
            let key = match scope {
                Scopes::Operator => "register-operator",
                Scopes::Worker => "register-worker",
                Scopes::Both => "register-both",
            };
            eprintln!("  {}. {}", index + 1, text(key));
        }
        let scope = loop {
            let Some(choice) = prompt(&text("register-choice"))? else {
                return Ok(None);
            };
            if choice.is_empty() {
                return Ok(None);
            }
            if let Some(scope) = choice
                .parse::<usize>()
                .ok()
                .and_then(|choice| choice.checked_sub(1))
                .and_then(|index| self.choices.get(index))
            {
                break *scope;
            }
            eprintln!("{}", text("register-invalid-choice"));
        };
        let origin_prompt = match &self.origin {
            Some(origin) => format!("{} [{origin}]", text("register-origin")),
            None => text("register-origin-empty"),
        };
        let Some(input) = prompt(&origin_prompt)? else {
            return Ok(None);
        };
        let origin = if input.is_empty() {
            let Some(origin) = &self.origin else {
                return Ok(None);
            };
            origin.clone()
        } else {
            let target = CredentialTarget::new(&input, CredentialScope::Client).map_err(|_| {
                Failure::Enrollment {
                    error: azami_cli::EnrollmentFailure::Origin,
                    next: scope.command("SERVER", false),
                }
            })?;
            target.origin().origin().ascii_serialization()
        };
        let command = scope.command(&origin, false);
        // Print the exact standalone command before starting. It remains
        // available if the terminal closes or the enrollment is interrupted.
        eprintln!("{}: {command}", text("register-resume"));
        tokio::select! {
            result = code_enrollment::register(&origin, scope, false, false, language) => {
                result.map(|()| Some(scope))
            }
            signal = tokio::signal::ctrl_c() => {
                signal.map_err(Failure::OutputFailed)?;
                eprintln!("{}", text("register-interrupted"));
                Ok(None)
            }
        }
    }
}

fn prompt(label: &str) -> Result<Option<String>, Failure> {
    let mut output = io::stderr().lock();
    write!(output, "{label} ")
        .and_then(|()| output.flush())
        .map_err(Failure::OutputFailed)?;
    drop(output);
    let mut line = String::new();
    let read = io::stdin()
        .read_line(&mut line)
        .map_err(Failure::OutputFailed)?;
    Ok((read != 0).then(|| line.trim().to_owned()))
}
