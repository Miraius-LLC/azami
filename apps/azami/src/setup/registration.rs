//! Offer the standalone enrollment flow after the setup plan has run.

use std::{
    fmt,
    io::{self, Write as _},
    path::PathBuf,
};

use azami_cli::{EnrollmentFailure, Failure, Language, setup_message};
use azami_config::{
    CLIENT_TOKEN_ENV, CredentialScope, CredentialStore, CredentialTarget, Invocation, resolve,
};

use crate::code_enrollment::{self, Scopes};

#[derive(Clone, Copy)]
struct Choice {
    scope: Scopes,
    replace: bool,
    resume: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Inspection {
    Local,
    Server,
}

#[derive(Default)]
pub(super) struct Registration {
    choices: Vec<Choice>,
    pub(super) diagnostics: Vec<Failure>,
}

impl Registration {
    pub(super) fn without_origin() -> Self {
        Self::from_checks(
            None,
            code_enrollment::check_setup_registration(None, Scopes::Operator).map(|()| true),
            code_enrollment::check_setup_registration(None, Scopes::Worker).map(|()| true),
        )
    }

    fn from_checks(
        origin: Option<&str>,
        operator: Result<bool, Failure>,
        worker: Result<bool, Failure>,
    ) -> Self {
        let (operator_ok, worker_ok) = (matches!(operator, Ok(true)), matches!(worker, Ok(true)));
        let mut plan = Self {
            diagnostics: [operator, worker]
                .into_iter()
                .filter_map(Result::err)
                .collect(),
            ..Self::default()
        };
        for (enabled, scope) in [(operator_ok, Scopes::Operator), (worker_ok, Scopes::Worker)] {
            if enabled {
                plan.choices.push(Choice {
                    scope,
                    replace: false,
                    resume: false,
                });
            }
        }
        if operator_ok && worker_ok {
            match code_enrollment::check_setup_registration(origin, Scopes::Both) {
                Ok(()) => plan.choices.push(Choice {
                    scope: Scopes::Both,
                    replace: false,
                    resume: false,
                }),
                Err(error) => plan.diagnostics.push(error),
            }
        }
        plan
    }

    pub(super) async fn inspect(origin: &str, inspection: Inspection) -> Self {
        if !origin.starts_with("https://") {
            return Self {
                diagnostics: vec![Failure::Enrollment {
                    error: EnrollmentFailure::HttpsRequired,
                    next: "azami setup".into(),
                }],
                ..Self::default()
            };
        }
        match code_enrollment::pending_setup(origin) {
            Ok(Some(resume)) => {
                return Self {
                    choices: resume
                        .available
                        .then_some(Choice {
                            scope: resume.scopes,
                            replace: resume.replace,
                            resume: true,
                        })
                        .into_iter()
                        .collect(),
                    diagnostics: resume.diagnostics,
                };
            }
            Err(error) => {
                return Self {
                    diagnostics: vec![error],
                    ..Self::default()
                };
            }
            Ok(None) => {}
        }
        let (operator, worker) = tokio::join!(
            operator_missing(origin, inspection),
            worker_missing(origin, inspection),
        );
        Self::from_checks(Some(origin), operator, worker)
    }

    pub(super) fn commands(&self, origin: Option<&str>) -> Vec<String> {
        self.choices
            .iter()
            .map(|choice| {
                choice
                    .scope
                    .command(origin.unwrap_or("SERVER"), choice.replace)
            })
            .collect()
    }

    pub(super) async fn offer(default: Option<&str>, language: Language) -> Result<Offer, Failure> {
        let text = |key| setup_message(language, key);
        write_terminal(format_args!("\n{}\n", text("registration-title")))?;
        let origin_prompt = match default {
            Some(origin) => format!("{} [{origin}]", text("register-origin")),
            None => text("register-origin-empty"),
        };
        let input = prompt(&origin_prompt)?;
        if input == "-" {
            return Ok(Offer::Skipped);
        }
        let origin = if input.is_empty() {
            let Some(origin) = default else {
                let plan = Self::without_origin();
                for error in &plan.diagnostics {
                    write_terminal(format_args!("{}\n", error.terminal_report(language)))?;
                }
                return Ok(Offer::Commands(plan.commands(None)));
            };
            origin.to_owned()
        } else {
            canonical_origin(&input)?
        };

        let mut plan = Self::inspect(&origin, Inspection::Server).await;
        let blocking = plan
            .choices
            .is_empty()
            .then(|| plan.diagnostics.pop())
            .flatten();
        for error in &plan.diagnostics {
            write_terminal(format_args!("{}\n", error.terminal_report(language)))?;
        }
        if let Some(error) = blocking {
            return Err(error);
        }
        if plan.choices.is_empty() {
            write_terminal(format_args!("{}\n", text("register-complete")))?;
            return Ok(Offer::Skipped);
        }
        for (index, choice) in plan.choices.iter().enumerate() {
            let key = match choice.scope {
                Scopes::Operator => "register-operator",
                Scopes::Worker => "register-worker",
                Scopes::Both => "register-both",
            };
            let mut label = text(key);
            if choice.resume {
                label = format!("{} · {label}", text("register-resuming"));
            }
            write_terminal(format_args!("  {}. {label}\n", index + 1))?;
        }
        let choice = loop {
            let input = prompt(&text("register-choice"))?;
            if input.is_empty() {
                return Ok(Offer::Commands(plan.commands(Some(&origin))));
            }
            if let Some(choice) = input
                .parse::<usize>()
                .ok()
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| plan.choices.get(index))
            {
                break *choice;
            }
            write_terminal(format_args!("{}\n", text("register-invalid-choice")))?;
        };
        let command = choice.scope.command(&origin, choice.replace);
        let result = tokio::select! {
            result = code_enrollment::register(&origin, choice.scope, choice.replace, false, language) => result,
            signal = tokio::signal::ctrl_c() => {
                signal.map_err(Failure::OutputFailed)?;
                write_terminal(format_args!("{}\n", text("register-interrupted")))?;
                return Ok(Offer::Commands(vec![command]));
            }
        };
        if let Err(error) = result {
            write_terminal(format_args!("{}: {command}\n", text("register-resume")))?;
            return Err(error);
        }
        Ok(Offer::Registered(choice.scope))
    }
}

pub(super) enum Offer {
    Skipped,
    Commands(Vec<String>),
    Registered(Scopes),
}

pub(super) fn default_origin() -> Result<Option<String>, Failure> {
    let (local, environment) = crate::operator_configuration()?;
    let settings = resolve(local.inputs(), &environment, &Invocation::default())
        .map_err(crate::formation_configuration_failure)?;
    if let Some(origin) = settings.server_url {
        return Ok(Some(origin.value.origin().ascii_serialization()));
    }
    saved_worker_origin()
}

fn saved_worker_origin() -> Result<Option<String>, Failure> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let Some(path) = crate::worker_origin_path(xdg.as_deref(), home.as_deref()) else {
        return Ok(None);
    };
    match azami_config::load_worker_origin(&path) {
        Ok(origin) => Ok(Some(canonical_origin(&origin)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(crate::formation_configuration_failure(format!(
            "{path:?}: {error}"
        ))),
    }
}

fn canonical_origin(value: &str) -> Result<String, Failure> {
    CredentialTarget::new(value, CredentialScope::Client)
        .map(|target| target.origin().origin().ascii_serialization())
        .map_err(|_| Failure::Enrollment {
            error: EnrollmentFailure::Origin,
            next: "azami setup".into(),
        })
}

async fn operator_missing(origin: &str, inspection: Inspection) -> Result<bool, Failure> {
    let (local, environment) = crate::operator_configuration()?;
    // An environment bearer belongs to the resolved Operator origin, not
    // the origin typed into this registration prompt or a saved Worker origin.
    let configured = resolve(local.inputs(), &environment, &Invocation::default())
        .map_err(crate::formation_configuration_failure)?;
    let token = configured
        .server_url
        .filter(|configured| configured.value.origin().ascii_serialization() == origin)
        .and_then(|_| std::env::var_os(CLIENT_TOKEN_ENV));
    let invocation = Invocation {
        server_url: Some(origin.into()),
        ..Invocation::default()
    };
    let settings = resolve(local.inputs(), &environment, &invocation)
        .map_err(crate::formation_configuration_failure)?;
    match azami_cli::operator_client(
        &settings,
        &CredentialStore::from_environment(),
        None,
        token,
        true,
    ) {
        Ok(_) if matches!(inspection, Inspection::Local) => Ok(false),
        Ok(client) => client
            .connect()
            .await
            .map(|_| false)
            .map_err(Failure::OperatorConnection),
        Err(Failure::MissingOperatorCredential) => {
            code_enrollment::check_setup_registration(Some(origin), Scopes::Operator).map(|()| true)
        }
        Err(error) => Err(error),
    }
}

async fn worker_missing(origin: &str, inspection: Inspection) -> Result<bool, Failure> {
    code_enrollment::check_setup_registration(Some(origin), Scopes::Worker)?;
    let (_, budget) = super::worker_registration_settings()?;
    match crate::enrolled_worker_client(origin, budget) {
        Ok(_) if matches!(inspection, Inspection::Local) => Ok(false),
        Ok(client) => client
            .inspect_worker_enrollment()
            .await
            .map(|_| false)
            .map_err(crate::worker_failure),
        Err(Failure::WorkerEnrollmentMissing) => Ok(true),
        Err(error) => Err(error),
    }
}

// These are registration prerequisites users can address separately. They
// do not change the result of non-interactive local installation.
pub(super) fn blocks_registration(error: &Failure) -> bool {
    matches!(
        error,
        Failure::Enrollment {
            error: EnrollmentFailure::Override
                | EnrollmentFailure::HttpsRequired
                | EnrollmentFailure::Origin
                | EnrollmentFailure::WorkerOrigin,
            ..
        }
    )
}

fn write_terminal(text: fmt::Arguments<'_>) -> Result<(), Failure> {
    let mut output = io::stderr().lock();
    output
        .write_fmt(text)
        .and_then(|()| output.flush())
        .map_err(|error| super::input_failure(error, None))
}

fn prompt(label: &str) -> Result<String, Failure> {
    write_terminal(format_args!("{label} "))?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|error| super::input_failure(error, None))?;
    if !line.ends_with('\n') {
        return Err(Failure::SetupInputClosed { next: None });
    }
    Ok(line.trim().to_owned())
}
