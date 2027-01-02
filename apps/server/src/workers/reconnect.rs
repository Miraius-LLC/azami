//! Explicit same-pane recovery from a verified Worker caller.

use std::collections::BTreeMap;

use azami_formation::{RunId, SeatBinding};
use azami_protocol::azami::v1::{
    ReconnectMemberSeatRequest, ReconnectMemberSeatResponse,
    reconnect_member_seat_request::ExitEvidence, reconnect_member_seat_response::Outcome,
};
use azami_storage::{
    LedgerError,
    reconnect::{ReconnectOutcome, ReconnectWrite, SourceState},
};
use connectrpc::{ConnectError, RequestContext};

use super::{WorkerTransport, now_ms, rebind::rebind_error, request_credential};
use crate::observations::PaneView;

impl WorkerTransport {
    pub(super) async fn reconnect_seat(
        &self,
        context: &RequestContext,
        request: ReconnectMemberSeatRequest,
    ) -> Result<ReconnectMemberSeatResponse, ConnectError> {
        let (origin, digest) = request_credential(context)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let invalid = || ConnectError::invalid_argument("invalid_reconnect_request");
        let binding = request.destination.as_option().ok_or_else(invalid)?;
        let destination = SeatBinding {
            node_id: node,
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
            window_id: None,
        };
        let generation = &request.connection_generation;
        if !bounded(generation)
            || !bounded(&request.command_id)
            || !bounded(&destination.pane_id)
            || !bounded(&destination.session_id)
            || request.foreground_launch.len() != 64
            || !request
                .foreground_launch
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || request.sources.len() > 512
            || (!request.team_id.is_empty() && !bounded(&request.team_id))
            || !bounded(&request.member_id)
            || (request.lookup && !request.sources.is_empty())
        {
            return Err(invalid());
        }
        let current_revision = || {
            self.connections
                .confirm_input_subscription(&destination.node_id, generation)
                .ok()?;
            self.connections.with_active_projection(
                &destination.node_id,
                |active, observations| {
                    if active != generation || !observations.is_current() {
                        return None;
                    }
                    let PaneView::Current(pane) = observations.pane(&destination.pane_id) else {
                        return None;
                    };
                    if pane.observation.foreground_launch()
                        != Some(request.foreground_launch.as_str())
                    {
                        return None;
                    }
                    observations
                        .current_input_binding_revision(
                            &destination.node_id,
                            &destination.pane_id,
                            &destination.session_id,
                        )
                        .map(|revision| revision.opaque_token())
                },
            )?
        };
        let team = (!request.team_id.is_empty()).then_some(RunId(request.team_id));
        let member = azami_formation::MemberId(request.member_id);
        if request.lookup {
            let Some(revision) = current_revision() else {
                return Ok(response(Outcome::CannotConfirm));
            };
            let recorded = self
                .storage
                .recorded_reconnect(
                    (origin, &digest),
                    &request.command_id,
                    &destination,
                    team.as_ref(),
                    &member,
                )
                .await
                .map_err(rebind_error)?;
            // A writer can hold the Ledger connection while waiting for observations.
            let _observations = self.connections.create_observations.read().await;
            if current_revision().as_ref() != Some(&revision) {
                return Ok(response(Outcome::CannotConfirm));
            }
            if recorded.is_some() {
                // The commit reply was lost, so the move has not woken any delivery yet.
                self.wake_seat_changes(tokio::time::Instant::now());
            }
            return Ok(recorded.map_or_else(|| response(Outcome::CannotConfirm), outcome));
        }
        let mut sources = BTreeMap::new();
        for source in request.sources {
            let state = match source.evidence.as_known() {
                Some(ExitEvidence::Ended) => SourceState::Ended,
                Some(ExitEvidence::Alive) => SourceState::Alive,
                Some(ExitEvidence::Unknown) => SourceState::Unknown,
                Some(ExitEvidence::DifferentTerminal) => SourceState::DifferentTerminal,
                _ => return Err(invalid()),
            };
            if !bounded(&source.session_id)
                || source.session_id == destination.session_id
                || sources.insert(source.session_id, state).is_some()
            {
                return Err(invalid());
            }
        }
        let Some(revision) = current_revision() else {
            return Ok(response(Outcome::DestinationPending));
        };
        let result = self
            .storage
            .reconnect_member(
                (origin, &digest),
                ReconnectWrite {
                    command: &request.command_id,
                    team: team.as_ref(),
                    member: &member,
                    destination: &destination,
                    revision: &revision,
                    sources: &sources,
                    occurred_at: now_ms()?,
                },
                async |seat| {
                    let guard = self
                        .connections
                        .create_observations
                        .clone()
                        .read_owned()
                        .await;
                    let checked = if current_revision().as_ref() != Some(&revision) {
                        Err(LedgerError::SeatBindingChanged)
                    } else if seat.session_id == destination.session_id {
                        self.connections
                            .check_rebind(&seat, &destination, &revision)
                            .map_err(|_| LedgerError::SeatBindingChanged)
                    } else {
                        Ok(None)
                    };
                    (guard, checked)
                },
            )
            .await;
        match result {
            Ok(result) => {
                if matches!(result, ReconnectOutcome::Moved { .. }) {
                    self.wake_seat_changes(tokio::time::Instant::now());
                }
                Ok(outcome(result))
            }
            Err(LedgerError::SeatBindingChanged)
                if current_revision().as_ref() != Some(&revision) =>
            {
                Ok(response(Outcome::DestinationPending))
            }
            Err(LedgerError::SeatBindingChanged) => Ok(response(Outcome::NoPlacement)),
            Err(error) => Err(rebind_error(error)),
        }
    }
}

fn bounded(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

fn response(reason: Outcome) -> ReconnectMemberSeatResponse {
    ReconnectMemberSeatResponse {
        outcome: reason.into(),
        ..Default::default()
    }
}

fn outcome(result: ReconnectOutcome) -> ReconnectMemberSeatResponse {
    match result {
        ReconnectOutcome::Moved { team, member } => ReconnectMemberSeatResponse {
            team_id: team.0,
            member_id: member.0,
            ..response(Outcome::Moved)
        },
        ReconnectOutcome::Ambiguous(teams) => ReconnectMemberSeatResponse {
            candidate_teams: teams.into_iter().map(|team| team.0).collect(),
            ..response(Outcome::Ambiguous)
        },
        ReconnectOutcome::NoPlacement => response(Outcome::NoPlacement),
        ReconnectOutcome::MissingHistory => response(Outcome::MissingHistory),
        ReconnectOutcome::Source(state) => response(match state {
            SourceState::Ended | SourceState::Unknown => Outcome::SourceUnknown,
            SourceState::Alive => Outcome::SourceAlive,
            SourceState::DifferentTerminal => Outcome::DifferentTerminal,
        }),
    }
}
