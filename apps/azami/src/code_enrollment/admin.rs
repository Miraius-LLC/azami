//! Interactive use of the server-local enrollment management endpoint.

use std::{cell::OnceCell, io, path::Path};

use azami_cli::{Failure, Language, ServerNodeCommand, SuccessReport, write_json};
use azami_server::{
    Config, ProcessAction,
    enrollment_admin::{self, Request, Response, SelectedEndpoint},
};
use azami_storage::code_enrollment::Refusal;

use super::{
    ApprovalRegistry, ClientError, CodeEnrollmentApprovalStatusRequest, CodeEnrollmentAttempt,
    CodeEnrollmentError, CodeEnrollmentPreview, DecideCodeEnrollmentRequest, Decision,
    PreviewCodeEnrollmentRequest, Result, Terminal, require_terminal, review_approval,
};

const HELP: &str = "azami server node --help";

pub(crate) async fn run(
    config: Option<&Path>,
    action: ServerNodeCommand,
    json: bool,
    language: Language,
    mut output: impl io::Write,
) -> std::result::Result<(), Failure> {
    if matches!(action, ServerNodeCommand::Add) {
        require_terminal(json).map_err(|error| error.failure(HELP.into()))?;
    }
    let config = Config::load(config, None, None).map_err(configuration)?;
    let origin = config
        .enrollment_admin_origin()
        .ok_or_else(|| configuration(enrollment_admin::Error::MissingConfiguration))?;

    let request = match action {
        ServerNodeCommand::Add => {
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
        ServerNodeCommand::List => {
            return list_nodes(&config, origin, json, output).await;
        }
        ServerNodeCommand::Delete {
            node: Some(node_id),
            all: false,
        } => Request::RevokeWorker { node_id },
        ServerNodeCommand::Delete {
            node: None,
            all: true,
        } => Request::Reset,
        ServerNodeCommand::Delete { .. } => return Err(Failure::InvalidArguments),
        ServerNodeCommand::Cancel { attempt } => Request::Cancel { attempt },
    };
    let response = call(&config, request)
        .await
        .map_err(|error| error.failure(HELP.into()))?;
    if !matches!(response, Response::Changed | Response::Attempt(_)) {
        return Err(Failure::OperatorConnection(
            ClientError::ProtocolIncompatible,
        ));
    }
    if json {
        write_json(
            output,
            &SuccessReport {
                result: serde_json::json!({ "origin": origin, "status": "confirmed" }),
            },
        )
    } else {
        writeln!(output, "{origin} confirmed")
    }
    .map_err(Failure::OutputFailed)
}

pub(crate) async fn control_process(
    path: Option<&Path>,
    action: ProcessAction,
    json: bool,
    language: Language,
    mut output: impl io::Write,
) -> std::result::Result<(), Failure> {
    let config = Config::load(path, None, None).map_err(configuration)?;
    let next = crate::readiness_retry_command(config.deployment_file());
    let response = call(&config, Request::Process(action))
        .await
        .map_err(|error| error.failure(next.clone()))?;
    if matches!(response, Response::RestartUnavailable) {
        return Err(Failure::ServerRestartUnavailable {
            check_command: next,
        });
    }
    if !matches!(response, Response::Changed) {
        return Err(configuration(ClientError::ProtocolIncompatible));
    }
    let (action, message) = match action {
        ProcessAction::Stop => ("stop", "server-stop-requested"),
        ProcessAction::Restart => ("restart", "server-restart-requested"),
    };
    if json {
        write_json(
            output,
            &SuccessReport {
                result: serde_json::json!({ "action": action, "status": "accepted" }),
            },
        )
    } else {
        writeln!(output, "{}", azami_cli::service_message(language, message))
    }
    .map_err(Failure::OutputFailed)
}

async fn list_nodes(
    config: &Config,
    origin: &str,
    json: bool,
    mut output: impl io::Write,
) -> std::result::Result<(), Failure> {
    let selected = SelectedEndpoint::select(config).map_err(configuration)?;
    let mut after = String::new();
    let mut nodes = Vec::new();
    let mut requests = Vec::new();
    loop {
        let response = decode_response(selected.request(Request::ListNodes { after }).await)
            .map_err(|error| error.failure(HELP.into()))?;
        let Response::Nodes(page) = response else {
            return Err(Failure::OperatorConnection(
                ClientError::ProtocolIncompatible,
            ));
        };
        if json {
            for entry in page.entries {
                if entry.kind == "node" {
                    nodes.push(entry);
                } else {
                    requests.push(entry);
                }
            }
        } else {
            for entry in page.entries {
                write!(
                    output,
                    "{} {} {}",
                    entry.kind,
                    entry.id.escape_debug(),
                    entry.state
                )
                .map_err(Failure::OutputFailed)?;
                if let Some(expiry) = entry.expires_at_ms.and_then(azami_cli::format_unix_millis) {
                    write!(output, " {expiry}").map_err(Failure::OutputFailed)?;
                }
                writeln!(output).map_err(Failure::OutputFailed)?;
            }
        }
        let Some(next) = page.next else {
            break;
        };
        after = next;
    }
    if json {
        write_json(output, &SuccessReport {
            result: serde_json::json!({ "origin": origin, "nodes": nodes, "requests": requests }),
        }).map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

fn approval_failure(error: super::Error) -> Failure {
    match error {
        super::Error::Registry(error) => Failure::CodeEnrollment {
            error,
            next: "azami server node add --help".into(),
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
