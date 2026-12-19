//! Interactive use of the server-local enrollment management endpoint.

use std::{io, path::Path};

use azami_cli::{EnrollmentAdminCommand, Failure, Language, SuccessReport, write_json};
use azami_server::{
    Config,
    enrollment_admin::{self, Request, Response},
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
            return review_approval(&LocalApproval(&config), origin, &Terminal { language })
                .await
                .map_err(|error| error.failure(HELP.into()));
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

fn configuration(error: impl std::fmt::Display) -> Failure {
    Failure::InvalidConfiguration {
        diagnostic: error.to_string(),
    }
}

async fn call(config: &Config, request: Request) -> Result<Response> {
    use enrollment_admin::Error;
    match enrollment_admin::request(config, request).await {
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

struct LocalApproval<'a>(&'a Config);

impl ApprovalRegistry for LocalApproval<'_> {
    async fn preview(
        &self,
        request: PreviewCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentPreview> {
        match call(self.0, Request::Preview { code: request.code }).await? {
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
        let response = call(
            self.0,
            Request::Decide {
                handle: request.approval_handle,
                phrase,
            },
        )
        .await?;
        projection(response)
    }

    async fn approval_status(
        &self,
        request: CodeEnrollmentApprovalStatusRequest,
    ) -> Result<CodeEnrollmentAttempt> {
        let response = call(
            self.0,
            Request::ApprovalStatus {
                handle: request.approval_handle,
            },
        )
        .await?;
        projection(response)
    }
}

fn projection(response: Response) -> Result<CodeEnrollmentAttempt> {
    match response {
        Response::Attempt(attempt) => Ok(enrollment_admin::approval_attempt(attempt)),
        _ => Err(ClientError::ProtocolIncompatible.into()),
    }
}
