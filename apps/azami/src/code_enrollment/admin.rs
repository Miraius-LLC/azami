//! Interactive use of the server-local enrollment management endpoint.

use std::{
    cell::OnceCell,
    io::{self, BufRead as _, Write as _},
    path::Path,
};

use azami_cli::{
    CoordinatorRecoveryFailure, EnrollmentAdminCommand, Failure, Language, ServerMemberCommand,
    SuccessReport, quote_shell_word, write_json,
};
use azami_server::{
    Config,
    enrollment_admin::{self, RecoveryRefusal, Request, Response, SelectedEndpoint},
};
use azami_storage::code_enrollment::{ClientStatus, Refusal};

use super::{
    ApprovalRegistry, ClientError, CodeEnrollmentApprovalStatusRequest, CodeEnrollmentAttempt,
    CodeEnrollmentError, CodeEnrollmentPreview, DecideCodeEnrollmentRequest, Decision,
    PreviewCodeEnrollmentRequest, Result, Terminal, require_terminal, review_approval,
};

const HELP: &str = "azami server admin --help";

pub(crate) async fn run(
    config: Option<&Path>,
    action: EnrollmentAdminCommand,
    json: bool,
    language: Language,
    mut output: impl io::Write,
) -> std::result::Result<(), Failure> {
    if matches!(action, EnrollmentAdminCommand::Approve) {
        require_terminal(json).map_err(|error| error.failure(HELP.into()))?;
    }
    let config = Config::load(config, None, None).map_err(configuration)?;
    let origin = config
        .enrollment_admin_origin()
        .ok_or_else(|| configuration(enrollment_admin::Error::MissingConfiguration))?;

    let (request, credential_id) = match action {
        EnrollmentAdminCommand::Approve => {
            return review_approval(
                &LocalApproval {
                    config: &config,
                    endpoint: OnceCell::new(),
                },
                origin,
                &Terminal { language },
            )
            .await
            .map_err(approval_failure);
        }
        EnrollmentAdminCommand::ClientStatus {
            origin: supplied,
            credential_id,
        } => {
            if azami_config::canonical_worker_origin(&supplied).as_deref() != Some(origin) {
                return Err(configuration(enrollment_admin::Error::WrongInstance));
            }
            (
                Request::ClientStatus {
                    credential_id: credential_id.clone(),
                },
                Some(credential_id),
            )
        }
        EnrollmentAdminCommand::RevokeClient { credential_id } => (
            Request::RevokeClient {
                credential_id: credential_id.clone(),
            },
            Some(credential_id),
        ),
        EnrollmentAdminCommand::RevokeWorker { node_id } => {
            (Request::RevokeWorker { node_id }, None)
        }
        EnrollmentAdminCommand::Cancel { attempt_id } => (
            Request::Cancel {
                attempt: attempt_id,
            },
            None,
        ),
        EnrollmentAdminCommand::Reset => (Request::Reset, None),
    };
    let response = call(&config, request)
        .await
        .map_err(|error| error.failure(HELP.into()))?;
    let status = match response {
        Response::ClientStatus(ClientStatus::Active) => "active",
        Response::ClientStatus(ClientStatus::Revoked) => "revoked",
        Response::ClientStatus(ClientStatus::Unknown) => "unknown",
        Response::Changed | Response::Attempt(_) => "confirmed",
        _ => {
            return Err(Failure::OperatorConnection(
                ClientError::ProtocolIncompatible,
            ));
        }
    };
    if json {
        write_json(
            output,
            &SuccessReport {
                result: serde_json::json!({
                    "origin": origin, "credential_id": credential_id, "status": status,
                }),
            },
        )
    } else if let Some(id) = credential_id {
        writeln!(output, "{origin} {id} {status}")
    } else {
        writeln!(output, "{origin} {status}")
    }
    .map_err(Failure::OutputFailed)
}

pub(crate) async fn run_member(
    config: Option<&Path>,
    action: ServerMemberCommand,
    json: bool,
    language: Language,
    mut output: impl io::Write,
) -> std::result::Result<(), Failure> {
    let ServerMemberCommand::Move {
        team,
        member,
        node,
        pane,
        command_id: lookup,
    } = action;
    let replacement = node.zip(pane);
    let config = Config::load(config, None, None).map_err(configuration)?;
    let command = "azami server member move";
    let mut review_command = format!(
        "{command} {} {}",
        quote_shell_word(&team),
        quote_shell_word(&member),
    );
    if let Some(path) = config.deployment_file() {
        review_command.push_str(&format!(
            " --config {}",
            quote_shell_word(&path.to_string_lossy())
        ));
    }
    if lookup.is_none() {
        require_terminal(json).map_err(|error| error.failure(format!("{command} --help")))?;
    }
    let selected = SelectedEndpoint::select(&config).map_err(configuration)?;
    let id = lookup
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let inspect = format!("{review_command} --command-id {}", quote_shell_word(&id));
    if let Some((node, pane)) = &replacement {
        review_command.push_str(&format!(
            " --node {} --pane {}",
            quote_shell_word(node),
            quote_shell_word(pane)
        ));
    }
    let failure = |error| Failure::CoordinatorRecovery {
        next: if matches!(error, CoordinatorRecoveryFailure::Unknown) {
            inspect.clone()
        } else {
            review_command.clone()
        },
        command_id: Some(id.clone()),
        error,
    };
    let relocate = replacement.is_some();
    let response = if lookup.is_some() {
        selected
            .request(Request::CoordinatorRecoveryLookup {
                team,
                member,
                command: id.clone(),
            })
            .await
    } else {
        let preview = selected
            .request(Request::CoordinatorRecoveryPreview {
                team: team.clone(),
                member: member.clone(),
                replacement,
            })
            .await
            .map_err(configuration)?;
        let Response::CoordinatorRecoveryReview(preview) = preview else {
            return Err(failure(CoordinatorRecoveryFailure::Ineligible));
        };
        {
            let mut terminal = io::stderr().lock();
            writeln!(
                terminal,
                "{} {team}",
                azami_cli::service_message(language, "coordinator-recovery-review")
            )
            .map_err(Failure::OutputFailed)?;
            writeln!(
                terminal,
                "{} / {}: {} / {} ({:?}) → {} / {} ({:?})",
                preview.member.escape_debug(),
                preview.role.escape_debug(),
                preview.node.escape_debug(),
                preview.pane.escape_debug(),
                preview.before_session,
                preview.replacement_node.escape_debug(),
                preview.replacement_pane.escape_debug(),
                preview.after_session
            )
            .map_err(Failure::OutputFailed)?;
            writeln!(terminal, "Command ID: {id}").map_err(Failure::OutputFailed)?;
            write!(
                terminal,
                "{} ",
                azami_cli::service_message(language, "coordinator-recovery-confirm")
            )
            .and_then(|()| terminal.flush())
            .map_err(Failure::OutputFailed)?;
        }
        let mut confirmation = String::new();
        io::stdin()
            .lock()
            .read_line(&mut confirmation)
            .map_err(Failure::OutputFailed)?;
        if !confirmation.trim().eq_ignore_ascii_case("y") {
            return Ok(());
        }
        selected
            .request(Request::CoordinatorRecoveryConfirm {
                team,
                member,
                reference: preview.reference,
                command: id.clone(),
                relocate,
            })
            .await
    };
    let response = match response {
        Ok(response) => response,
        Err(enrollment_admin::Error::ResponseLost) => {
            return Err(failure(CoordinatorRecoveryFailure::Unknown));
        }
        Err(error) => return Err(configuration(error)),
    };
    let recorded = match response {
        Response::CoordinatorRecoveryRecorded(recorded) => recorded,
        Response::CoordinatorRecoveryRefused(refusal) => {
            return Err(failure(match refusal {
                RecoveryRefusal::Ineligible => CoordinatorRecoveryFailure::Ineligible,
                RecoveryRefusal::Changed => CoordinatorRecoveryFailure::Changed,
                RecoveryRefusal::Unknown => CoordinatorRecoveryFailure::Unknown,
            }));
        }
        _ => return Err(failure(CoordinatorRecoveryFailure::Unknown)),
    };
    if json {
        write_json(
            output,
            &SuccessReport {
                result: serde_json::json!({
                    "command_id": id, "restored": recorded,
                }),
            },
        )
        .map_err(Failure::OutputFailed)
    } else {
        writeln!(
            output,
            "{} {} @ {} ({}), Command ID: {id}",
            azami_cli::service_message(language, "coordinator-recovery-recorded"),
            recorded.member.escape_debug(),
            recorded.pane.escape_debug(),
            recorded.session.escape_debug(),
        )
        .map_err(Failure::OutputFailed)
    }
}

fn approval_failure(error: super::Error) -> Failure {
    match error {
        super::Error::Registry(error) => Failure::CodeEnrollment {
            error,
            next: "azami server admin approve --help".into(),
            approving: true,
        },
        error => error.failure(HELP.into()),
    }
}

fn configuration(error: impl std::fmt::Display) -> Failure {
    Failure::InvalidConfiguration {
        diagnostic: error.to_string(),
    }
}

async fn call(config: &Config, request: Request) -> Result<Response> {
    decode_response(enrollment_admin::request(config, request).await)
}

fn decode_response(
    response: std::result::Result<Response, enrollment_admin::Error>,
) -> Result<Response> {
    use enrollment_admin::Error;
    match response {
        Ok(Response::Refused(refusal)) => {
            use azami_client::code_enrollment::Refusal as Reason;
            let reason = match refusal {
                Refusal::InvalidRequest => Reason::InvalidRequest,
                Refusal::LookupRejected => Reason::LookupRejected,
                Refusal::AuthorityRejected => Reason::AuthorityRejected,
                _ => return Err(ClientError::Unavailable.into()),
            };
            Err(CodeEnrollmentError::Refused {
                reason,
                retry_after_ms: None,
            }
            .into())
        }
        Ok(Response::OutcomeUnknown) | Err(Error::ResponseLost) => {
            Err(ClientError::OutcomeUnknown.into())
        }
        Ok(response) => Ok(response),
        Err(error) => Err(super::Error::Administration(error)),
    }
}

struct LocalApproval<'a> {
    config: &'a Config,
    endpoint: OnceCell<SelectedEndpoint>,
}

impl LocalApproval<'_> {
    fn selected(&self) -> Result<&SelectedEndpoint> {
        self.endpoint
            .get()
            .ok_or_else(|| ClientError::ProtocolIncompatible.into())
    }
}

impl ApprovalRegistry for LocalApproval<'_> {
    async fn preview(
        &self,
        request: PreviewCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentPreview> {
        let endpoint =
            SelectedEndpoint::select(self.config).map_err(super::Error::Administration)?;
        let preview = decode_response(
            endpoint
                .request(Request::Preview { code: request.code })
                .await,
        )?;
        self.endpoint
            .set(endpoint)
            .map_err(|_| ClientError::ProtocolIncompatible)?;
        match preview {
            Response::Preview(preview) => Ok(CodeEnrollmentPreview {
                approval_handle: preview.handle,
                attempt: enrollment_admin::approval_attempt(preview.attempt).into(),
                device_label: preview.label,
                ..Default::default()
            }),
            _ => Err(ClientError::ProtocolIncompatible.into()),
        }
    }

    async fn decide(&self, request: DecideCodeEnrollmentRequest) -> Result<CodeEnrollmentAttempt> {
        let phrase = match request.decision.as_known() {
            Some(Decision::Approve) => Some(
                request
                    .verification_phrase
                    .ok_or(ClientError::ProtocolIncompatible)?,
            ),
            Some(Decision::Deny) => None,
            _ => return Err(ClientError::ProtocolIncompatible.into()),
        };
        let response = self
            .selected()?
            .request(Request::Decide {
                handle: request.approval_handle,
                phrase,
            })
            .await
            .map_err(|error| match error {
                enrollment_admin::Error::ResponseLost => error,
                _ => enrollment_admin::Error::ApprovalEndpointChanged,
            });
        let response = decode_response(response)?;
        projection(response)
    }

    async fn approval_status(
        &self,
        request: CodeEnrollmentApprovalStatusRequest,
    ) -> Result<CodeEnrollmentAttempt> {
        // A lost Decide response may have committed. Keep that classification
        // if its exact Server is no longer available for read-only confirmation.
        let response = self
            .selected()?
            .request(Request::ApprovalStatus {
                handle: request.approval_handle,
            })
            .await
            .map_err(|_| enrollment_admin::Error::ResponseLost);
        let response = decode_response(response)?;
        projection(response)
    }
}

fn projection(response: Response) -> Result<CodeEnrollmentAttempt> {
    match response {
        Response::Attempt(attempt) => Ok(enrollment_admin::approval_attempt(attempt)),
        _ => Err(ClientError::ProtocolIncompatible.into()),
    }
}
