//! Explicit CLI recovery over the existing same-user Worker socket.

use std::{io, path::Path, time::Duration};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::claude::{
    ClaudeHost, ClaudeReconnect, ReconnectDestination, ReconnectRejection, ReconnectSource,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_client::{
    ClientError, ConnectedWorker, ContinuationBinding, ReconnectMemberSeatRequest,
    reconnect_member_seat_request::{ExitEvidence, Source},
    reconnect_member_seat_response::Outcome,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::{
    SessionId, TargetId,
    worker::{NativeSessionIdentity, TerminalPeer},
};
use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::num::NonZeroU64;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::timeout,
};

pub const REQUEST_BUDGET: Duration = Duration::from_secs(8);

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub command: String,
    pub team: Option<String>,
    pub lookup: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<Preview>,
}

/// Read-only eligibility for the same deployment and Team selected by the caller.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    pub origin: String,
    pub team_name: Option<String>,
}

impl Request {
    pub fn valid(&self) -> bool {
        !self.command.is_empty()
            && self.command.len() <= 128
            && self
                .command
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_:".contains(&byte))
            && self.team.as_deref().is_none_or(|team| {
                team.len() <= 512
                    && team.strip_prefix("run:").is_some_and(|id| !id.is_empty())
                    && !team.chars().any(char::is_control)
            })
            && (!self.lookup || (self.team.is_none() && self.preview.is_none()))
            && self.preview.as_ref().is_none_or(|preview| {
                preview.origin.len() <= 512
                    && preview.team_name.as_deref().is_none_or(|name| {
                        self.team.is_none()
                            && !name.is_empty()
                            && name.len() <= 512
                            && !name.chars().any(char::is_control)
                    })
            })
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Moved {
        team: String,
        member: String,
    },
    Ambiguous {
        teams: Vec<String>,
    },
    Eligible {
        team: String,
    },
    NoPlacement,
    MissingHistory,
    SourceAlive,
    SourceUnknown,
    #[serde(rename = "different_herdr")]
    DifferentTerminal,
    DestinationPending,
    CannotConfirm,
    CallerUnverified,
    WorkerUnavailable,
    Unsupported,
}

pub enum CallError {
    BeforeSend,
    NoResponse,
    Uncertain,
}

pub async fn call(path: &Path, request: &Request) -> Result<Reply, CallError> {
    #[derive(Serialize)]
    struct Envelope<'a> {
        reconnect: &'a Request,
    }
    let data =
        serde_json::to_vec(&Envelope { reconnect: request }).map_err(|_| CallError::BeforeSend)?;
    let mut peer = timeout(REQUEST_BUDGET, UnixStream::connect(path))
        .await
        .map_err(|_| CallError::BeforeSend)?
        .map_err(|_| CallError::BeforeSend)?;
    timeout(REQUEST_BUDGET, async {
        peer.write_all(&data).await?;
        peer.shutdown().await?;
        let mut response = Vec::new();
        peer.take(128 * 1024 + 1).read_to_end(&mut response).await?;
        if response.len() > 128 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if response.is_empty() {
            return Ok(None);
        }
        serde_json::from_slice(&response)
            .map(Some)
            .map_err(io::Error::other)
    })
    .await
    .map_err(|_| CallError::Uncertain)?
    .map_err(|_| CallError::Uncertain)?
    .ok_or(CallError::NoResponse)
}

pub async fn reply(mut peer: UnixStream, reply: Reply) {
    if let Ok(bytes) = serde_json::to_vec(&reply) {
        let _ = timeout(REQUEST_BUDGET, peer.write_all(&bytes)).await;
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VerifiedReconnect {
    pub command: String,
    pub generation: String,
    team: Option<String>,
    lookup: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preview: Option<Preview>,
    pane: String,
    binding: String,
    native_session: String,
    claude: (u32, NonZeroU64),
    #[serde(rename = "herdr")]
    terminal: (u32, u32, NonZeroU64),
    sources: Vec<(String, i32)>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl VerifiedReconnect {
    pub async fn capture(
        request: Request,
        peer: &UnixStream,
        provider: &ClaudeHost,
        generation: String,
    ) -> Result<Self, Reply> {
        let pid = crate::hook_receipts::local_caller_pid(peer).ok_or(Reply::CallerUnverified)?;
        let ClaudeReconnect {
            destination,
            sources,
        } = timeout(
            REQUEST_BUDGET,
            provider.claude_reconnect(pid, request.lookup || request.preview.is_some()),
        )
        .await
        .map_err(|_| Reply::CallerUnverified)?
        .map_err(|error| match error {
            ReconnectRejection::Unsupported => Reply::Unsupported,
            ReconnectRejection::CallerUnverified => Reply::CallerUnverified,
            ReconnectRejection::HistoryIncomplete => Reply::SourceUnknown,
        })?;
        Ok(Self {
            command: request.command,
            generation,
            team: request.team,
            lookup: request.lookup,
            preview: request.preview,
            pane: destination.identity.target.0,
            binding: destination.identity.binding.0,
            native_session: destination.identity.id,
            claude: destination.claude,
            terminal: (
                destination.terminal.uid,
                destination.terminal.pid,
                destination.terminal.start,
            ),
            sources: sources
                .into_iter()
                .map(|(binding, state)| {
                    let state = match state {
                        ReconnectSource::Ended => ExitEvidence::Ended,
                        ReconnectSource::Alive => ExitEvidence::Alive,
                        ReconnectSource::Unknown => ExitEvidence::Unknown,
                        ReconnectSource::DifferentTerminal => ExitEvidence::DifferentHerdr,
                    };
                    (binding.0, state as i32)
                })
                .collect(),
        })
    }

    pub async fn submit(self, worker: &ConnectedWorker, provider: &ClaudeHost) -> Reply {
        if worker.generation() != self.generation {
            return Reply::WorkerUnavailable;
        }
        if self.preview.is_some() && !worker.supports_window_reconnect() {
            return Reply::Unsupported;
        }
        if self.preview.as_ref().is_some_and(|preview| {
            worker.origin().to_string().trim_end_matches('/')
                != preview.origin.trim_end_matches('/')
        }) {
            return Reply::NoPlacement;
        }
        let destination = ReconnectDestination {
            identity: NativeSessionIdentity {
                target: TargetId(self.pane),
                binding: SessionId(self.binding),
                agent_label: "claude".into(),
                id: self.native_session,
            },
            claude: self.claude,
            terminal: TerminalPeer {
                uid: self.terminal.0,
                pid: self.terminal.1,
                start: self.terminal.2,
            },
        };
        let Some(foreground_launch) = crate::host::foreground_launch(destination.claude) else {
            return Reply::CallerUnverified;
        };
        if !matches!(
            timeout(
                REQUEST_BUDGET,
                provider.confirm_claude_reconnect(&destination)
            )
            .await,
            Ok(true),
        ) {
            return Reply::CallerUnverified;
        }
        let request = ReconnectMemberSeatRequest {
            command_id: self.command,
            team_id: self.team.unwrap_or_default(),
            lookup: self.lookup,
            preview: self.preview.is_some(),
            team_name: self.preview.and_then(|preview| preview.team_name),
            foreground_launch,
            destination: ContinuationBinding {
                pane_id: destination.identity.target.0.clone(),
                session_id: destination.identity.binding.0.clone(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let request_preview = request.preview;
        let legacy = || ReconnectMemberSeatRequest {
            sources: self
                .sources
                .into_iter()
                .map(|(session_id, evidence)| Source {
                    session_id,
                    evidence: evidence.into(),
                    ..Default::default()
                })
                .collect(),
            ..request.clone()
        };
        let submit = async {
            if self.lookup {
                return worker.reconnect_member_seat(request.clone()).await;
            }
            if !worker.supports_window_reconnect() {
                return worker.reconnect_member_seat(legacy()).await;
            }
            let mut request = ReconnectMemberSeatRequest {
                sources: vec![Source {
                    session_id: destination.identity.id.clone(),
                    evidence: ExitEvidence::SameConversation.into(),
                    ..Default::default()
                }],
                ..request.clone()
            };
            if crate::claude::uses_account_claude_store(destination.claude) {
                let exact = worker.reconnect_member_seat(request.clone()).await;
                let Ok(mut response) = exact else {
                    return exact;
                };
                if response.outcome.as_known() != Some(Outcome::NoPlacement) {
                    return Ok(response);
                }
                if !provider.confirm_claude_reconnect(&destination).await {
                    response.outcome = Outcome::DestinationPending.into();
                    return Ok(response);
                }
            }
            request.allow_replaced_window = true;
            let same_pane = worker.reconnect_member_seat(request).await;
            if !request_preview
                && matches!(&same_pane, Ok(reply) if reply.outcome.as_known() == Some(Outcome::NoPlacement))
            {
                return worker.reconnect_member_seat(legacy()).await;
            }
            same_pane
        };
        let Ok(result) = timeout(REQUEST_BUDGET, submit).await else {
            return Reply::CannotConfirm;
        };
        let response = match result {
            Ok(response) => response,
            Err(ClientError::ProtocolIncompatible) => return Reply::Unsupported,
            Err(_) => return Reply::CannotConfirm,
        };
        match response.outcome.as_known() {
            Some(Outcome::Moved) => Reply::Moved {
                team: response.team_id,
                member: response.member_id,
            },
            Some(Outcome::Ambiguous) => Reply::Ambiguous {
                teams: response.candidate_teams,
            },
            Some(Outcome::Eligible) if request_preview => Reply::Eligible {
                team: response.team_id,
            },
            Some(Outcome::NoPlacement) => Reply::NoPlacement,
            Some(Outcome::MissingHistory) => Reply::MissingHistory,
            Some(Outcome::SourceAlive) => Reply::SourceAlive,
            Some(Outcome::SourceUnknown) => Reply::SourceUnknown,
            Some(Outcome::DifferentHerdr) => Reply::DifferentTerminal,
            Some(Outcome::DestinationPending) => Reply::DestinationPending,
            _ => Reply::CannotConfirm,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook_receipts::{Listener, LocalHookReport};

    #[test]
    fn different_terminal_reply_preserves_its_ipc_status() {
        let original = r#"{"status":"different_herdr"}"#;
        let reply = serde_json::from_str::<Reply>(original).unwrap();
        assert!(matches!(reply, Reply::DifferentTerminal));
        assert_eq!(serde_json::to_string(&reply).unwrap(), original);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn reconnect_evidence_preserves_the_legacy_terminal_tuple() {
        let original = serde_json::json!({
            "command": "resume", "generation": "worker", "team": null, "lookup": false,
            "pane": "pane", "binding": "binding", "native_session": "session",
            "claude": [1, 2], "herdr": [3, 4, 5], "sources": [],
        });
        let proof = serde_json::from_value::<VerifiedReconnect>(original.clone()).unwrap();
        assert_eq!(proof.terminal, (3, 4, NonZeroU64::new(5).unwrap()));
        assert_eq!(serde_json::to_value(&proof).unwrap(), original);
    }

    #[tokio::test]
    async fn lost_local_reply_keeps_the_original_command_for_lookup() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let path = directory.path().join("private/reconnect.sock");
        let listener = Listener::bind(&path).unwrap();
        let request = Request {
            command: "reconnect-original".into(),
            team: Some("run:sample".into()),
            lookup: false,
            preview: None,
        };
        let server = async {
            let (report, peer) = listener.receive_hook(REQUEST_BUDGET).await.unwrap();
            let LocalHookReport::Reconnect(captured) = report else {
                panic!("expected reconnect")
            };
            assert_eq!(captured.command, request.command);
            assert!(!captured.lookup);
            drop(peer);
            let (report, peer) = listener.receive_hook(REQUEST_BUDGET).await.unwrap();
            let LocalHookReport::Reconnect(captured) = report else {
                panic!("expected lookup")
            };
            assert_eq!(captured.command, request.command);
            assert!(captured.lookup);
            reply(
                peer,
                Reply::Moved {
                    team: "run:sample".into(),
                    member: "lead".into(),
                },
            )
            .await;
        };
        let client = async {
            assert!(matches!(
                call(&path, &request).await,
                Err(CallError::NoResponse)
            ));
            let lookup = Request {
                command: request.command.clone(),
                team: None,
                lookup: true,
                preview: None,
            };
            assert!(matches!(
                call(&path, &lookup).await,
                Ok(Reply::Moved { .. })
            ));
        };
        tokio::join!(server, client);
    }
}
