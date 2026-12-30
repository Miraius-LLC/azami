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
            return list_nodes(&config, origin, json, language, output).await;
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
    if let Response::NodeRevoked(revocation) = response {
        return write_revocation(
            output,
            json,
            language,
            origin,
            revocation.coordinator_teams.as_deref(),
        )
        .map_err(Failure::OutputFailed);
    }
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

fn write_revocation(
    mut output: impl io::Write,
    json: bool,
    language: Language,
    origin: &str,
    teams: Option<&[azami_storage::CoordinatorTeam]>,
) -> io::Result<()> {
    if json {
        return write_json(
            output,
            &serde_json::json!({
                "result": { "origin": origin, "status": "confirmed", "coordinator_teams": teams },
                "next_commands": teams.unwrap_or_default().iter().map(recovery_command).collect::<Vec<_>>(),
            }),
        );
    }
    writeln!(
        output,
        "{}",
        azami_cli::service_message(language, "server-node-revoked"),
    )?;
    match teams {
        Some([]) => Ok(()),
        Some(teams) => write_recovery_commands(output, language, teams),
        None => writeln!(
            output,
            "{}",
            azami_cli::service_message(language, "server-node-recovery-guidance-unavailable"),
        ),
    }
}

fn recovery_command(team: &azami_storage::CoordinatorTeam) -> String {
    format!(
        "azami member move --team {} -- {}",
        azami_cli::quote_shell_word(&team.run_id),
        azami_cli::quote_shell_word(&team.member_id),
    )
}

fn write_recovery_commands(
    mut output: impl io::Write,
    language: Language,
    teams: &[azami_storage::CoordinatorTeam],
) -> io::Result<()> {
    writeln!(
        output,
        "{}",
        azami_cli::service_message(language, "server-node-recover-coordinators"),
    )?;
    for team in teams {
        write_coordinator(&mut output, language, team)?;
        writeln!(
            output,
            "    {}",
            azami_cli::escape_terminal_text(&recovery_command(team), false)
        )?;
    }
    Ok(())
}

fn write_coordinator(
    mut output: impl io::Write,
    language: Language,
    team: &azami_storage::CoordinatorTeam,
) -> io::Result<()> {
    write!(
        output,
        "  {} ",
        azami_cli::service_message(language, "server-node-coordinator"),
    )?;
    if let Some(name) = &team.team_name {
        write!(output, "{} ", name.escape_debug())?;
    }
    writeln!(
        output,
        "{} / {}",
        team.run_id.escape_debug(),
        team.member_id.escape_debug()
    )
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
    language: Language,
    mut output: impl io::Write,
) -> std::result::Result<(), Failure> {
    let selected = SelectedEndpoint::select(config).map_err(configuration)?;
    let mut after = String::new();
    let mut nodes = Vec::new();
    let mut requests = Vec::new();
    let mut next_commands = Vec::new();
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
                    if entry.state == "revoked_recovery_pending" {
                        next_commands.extend(entry.coordinator_teams.iter().map(recovery_command));
                    }
                    nodes.push(entry);
                } else {
                    requests.push(entry);
                }
            }
        } else {
            for entry in page.entries {
                let pending = entry.state == "revoked_recovery_pending";
                let state = if pending {
                    azami_cli::service_message(language, "server-node-recovery-pending")
                } else {
                    entry.state
                };
                write!(
                    output,
                    "{} {} {}",
                    entry.kind,
                    entry.id.escape_debug(),
                    state
                )
                .map_err(Failure::OutputFailed)?;
                if let Some(name) = entry.display_name {
                    write!(output, " {}", name.escape_debug()).map_err(Failure::OutputFailed)?;
                }
                if let Some(expiry) = entry.expires_at_ms.and_then(azami_cli::format_unix_millis) {
                    write!(output, " {expiry}").map_err(Failure::OutputFailed)?;
                }
                writeln!(output).map_err(Failure::OutputFailed)?;
                if pending {
                    write_recovery_commands(&mut output, language, &entry.coordinator_teams)
                        .map_err(Failure::OutputFailed)?;
                } else {
                    for team in &entry.coordinator_teams {
                        write_coordinator(&mut output, language, team)
                            .map_err(Failure::OutputFailed)?;
                    }
                }
            }
        }
        let Some(next) = page.next else {
            break;
        };
        after = next;
    }
    if json {
        write_json(
            output,
            &serde_json::json!({
                "result": { "origin": origin, "nodes": nodes, "requests": requests },
                "next_commands": next_commands,
            }),
        )
        .map_err(Failure::OutputFailed)?;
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
        let approve = match request.decision.as_known() {
            Some(Decision::Approve) => true,
            Some(Decision::Deny) => false,
            _ => return Err(ClientError::ProtocolIncompatible.into()),
        };
        let response = self
            .selected()?
            .request(Request::Decide {
                handle: request.approval_handle,
                approve,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_revocation_output_gives_the_same_recovery_commands_in_both_languages_and_json() {
        let team = azami_storage::CoordinatorTeam {
            team_name: Some("field-notes".into()),
            run_id: "run:notes".into(),
            member_id: "-lead-member".into(),
        };
        let teams = [team];
        let command = "azami member move --team 'run:notes' -- '-lead-member'";
        let origin = "https://server.example";
        for (language, guidance) in [
            (Language::English, "registered with this same Server"),
            (Language::Japanese, "同じ Server に登録した Node の新しい窓"),
        ] {
            let mut output = Vec::new();
            write_revocation(&mut output, false, language, origin, Some(&teams)).unwrap();
            let human = String::from_utf8(output).unwrap();
            assert!(human.contains(guidance), "{human}");
            let confirmed = azami_cli::service_message(language, "server-node-revoked");
            let recovery = azami_cli::service_message(language, "server-node-recover-coordinators");
            let coordinator = azami_cli::service_message(language, "server-node-coordinator");
            assert_eq!(
                human,
                format!(
                    "{confirmed}\n{recovery}\n  {coordinator} field-notes run:notes / -lead-member\n    {command}\n"
                )
            );
        }
        let mut output = Vec::new();
        write_revocation(&mut output, true, Language::Japanese, origin, Some(&teams)).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "result": {
                    "origin": origin,
                    "status": "confirmed",
                    "coordinator_teams": [{
                        "team_name": "field-notes",
                        "run_id": "run:notes",
                        "member_id": "-lead-member"
                    }],
                },
                "next_commands": [command],
            })
        );
    }

    #[test]
    fn node_revocation_output_distinguishes_unavailable_from_empty_guidance() {
        let origin = "https://server.example";
        for (teams, expected) in [
            (None, serde_json::Value::Null),
            (Some(&[][..]), serde_json::json!([])),
        ] {
            let mut output = Vec::new();
            write_revocation(&mut output, true, Language::English, origin, teams).unwrap();
            let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
            assert_eq!(json["result"]["status"], "confirmed");
            assert_eq!(json["result"]["coordinator_teams"], expected);
            assert_eq!(json["next_commands"], serde_json::json!([]));
        }
        for language in [Language::English, Language::Japanese] {
            let mut empty = Vec::new();
            let mut unavailable = Vec::new();
            write_revocation(&mut empty, false, language, origin, Some(&[])).unwrap();
            write_revocation(&mut unavailable, false, language, origin, None).unwrap();
            let confirmed = azami_cli::service_message(language, "server-node-revoked");
            assert_eq!(empty, format!("{confirmed}\n").into_bytes());
            let unavailable = String::from_utf8(unavailable).unwrap();
            assert_eq!(unavailable.lines().count(), 2);
            assert!(unavailable.starts_with(&format!("{confirmed}\n")));
            assert!(
                unavailable
                    .lines()
                    .nth(1)
                    .unwrap()
                    .contains("azami server node list")
            );
        }
    }
}
