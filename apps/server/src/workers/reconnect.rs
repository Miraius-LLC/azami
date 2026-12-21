//! Explicit same-pane recovery from a verified Worker caller.

use std::collections::BTreeMap;

use azami_formation::{RunId, SeatBinding};
use azami_protocol::azami::v1::{
    ReconnectMemberSeatRequest, ReconnectMemberSeatResponse,
    reconnect_member_seat_request::ExitEvidence, reconnect_member_seat_response::Outcome,
};
use azami_storage::{
    LedgerError,
    reconnect::{ReconnectOutcome, ReconnectWrite, SourceState, claude_binding_uuid},
};
use connectrpc::{ConnectError, RequestContext};

use super::{WorkerTransport, now_ms, rebind::rebind_error, request_credential};
use crate::observations::PaneView;

impl WorkerTransport {
    pub(super) async fn reconnect_observed_seat(
        &self,
        context: &RequestContext,
        request: ReconnectMemberSeatRequest,
    ) -> Result<(), ConnectError> {
        let (origin, digest) = request_credential(context)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let ([source], Some(window)) = (
            request.sources.as_slice(),
            request.destination_window_id.as_deref(),
        ) else {
            return Ok(());
        };
        if !bounded(&source.session_id) || !bounded(window) {
            return Ok(());
        }
        use sha2::{Digest as _, Sha256};
        let candidates = self
            .storage
            .preview_reconnect_window((origin, &digest), &node, &source.session_id, None, None)
            .await
            .map_err(rebind_error)?;
        for (team, _, old_window) in candidates {
            if old_window != *window {
                let command_id = format!(
                    "{}-{}",
                    request.command_id,
                    hex::encode(Sha256::digest(team.0.as_bytes()))
                );
                self.reconnect_seat(
                    context,
                    ReconnectMemberSeatRequest {
                        team_id: team.0,
                        command_id,
                        ..request.clone()
                    },
                )
                .await?;
            }
        }
        Ok(())
    }

    pub(super) async fn reconnect_seat(
        &self,
        context: &RequestContext,
        request: ReconnectMemberSeatRequest,
    ) -> Result<ReconnectMemberSeatResponse, ConnectError> {
        let (origin, digest) = request_credential(context)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let invalid = || ConnectError::invalid_argument("invalid_reconnect_request");
        let team_name = request
            .team_name
            .as_deref()
            .map(azami_formation::TeamName::parse)
            .transpose()
            .map_err(|_| invalid())?;
        if team_name.is_some() && (!request.preview || !request.team_id.is_empty()) {
            return Err(invalid());
        }
        let binding = request.destination.as_option().ok_or_else(invalid)?;
        let mut destination = SeatBinding {
            node_id: node,
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
            window_id: request.destination_window_id,
        };
        let mut generation = request.connection_generation.clone();
        let verified_recovery = matches!(request.sources.as_slice(), [source]
            if source.evidence.as_known() == Some(ExitEvidence::SameConversation));
        if request.lookup || verified_recovery {
            let Some((current, _, window)) = self.connections.observed_seat_identity(&destination)
            else {
                return Ok(response(if request.lookup {
                    Outcome::CannotConfirm
                } else {
                    Outcome::DestinationPending
                }));
            };
            if !generation.is_empty() && generation != current {
                return Ok(response(Outcome::DestinationPending));
            }
            if destination
                .window_id
                .as_ref()
                .is_some_and(|requested| window.as_ref() != Some(requested))
            {
                return Ok(response(Outcome::DestinationPending));
            }
            generation = current;
            destination.window_id = window;
            if verified_recovery && destination.window_id.is_none() {
                return Ok(response(Outcome::NoPlacement));
            }
        }
        let generation = &generation;
        let uuid = request
            .sources
            .first()
            .filter(|_| verified_recovery)
            .and_then(|source| azami_storage::reconnect::source_uuid(&source.session_id));
        if !bounded(generation)
            || !bounded(&request.command_id)
            || !bounded(&destination.pane_id)
            || !bounded(&destination.session_id)
            || destination
                .window_id
                .as_deref()
                .is_some_and(|window| !bounded(window))
            || request.foreground_launch.len() != 64
            || !request
                .foreground_launch
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || request.sources.len() > 512
            || (!request.team_id.is_empty() && !bounded(&request.team_id))
            || (request.lookup
                && (request.preview || !request.team_id.is_empty() || !request.sources.is_empty()))
            || (request.allow_replaced_window
                && (!matches!(request.sources.as_slice(), [source]
                        if source.evidence.as_known() == Some(ExitEvidence::SameConversation))))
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
                    if destination.window_id.as_ref().is_some_and(|window| {
                        pane.observation.window_id.as_ref() != Some(window)
                            || observations
                                .panes()
                                .filter(|p| p.observation.window_id.as_ref() == Some(window))
                                .take(2)
                                .count()
                                != 1
                    }) {
                        return None;
                    }
                    if pane.observation.foreground_launch()
                        != Some(request.foreground_launch.as_str())
                    {
                        return None;
                    }
                    if verified_recovery {
                        let uuid = uuid.as_ref()?;
                        let observed_uuid = |session: &crate::observations::SessionObservation| {
                            session
                                .reconnect_source
                                .clone()
                                .or_else(|| claude_binding_uuid(&session.session_id))
                        };
                        if pane
                            .observation
                            .session
                            .as_ref()
                            .and_then(observed_uuid)
                            .as_ref()
                            != Some(uuid)
                            || observations.panes().any(|other| {
                                other.observation.pane_id != destination.pane_id
                                    && other
                                        .observation
                                        .session
                                        .as_ref()
                                        .and_then(observed_uuid)
                                        .as_ref()
                                        == Some(uuid)
                            })
                        {
                            return None;
                        }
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
        if request.lookup {
            let Some(revision) = current_revision() else {
                return Ok(response(Outcome::CannotConfirm));
            };
            let recorded = self
                .storage
                .recorded_reconnect((origin, &digest), &request.command_id, &destination)
                .await
                .map_err(rebind_error)?;
            let _observations = self.connections.create_observations.read().await;
            if current_revision().as_ref() != Some(&revision) {
                return Ok(response(Outcome::CannotConfirm));
            }
            return Ok(recorded.map_or_else(|| response(Outcome::CannotConfirm), outcome));
        }
        let mut sources = BTreeMap::new();
        for source in request.sources {
            let state = match source.evidence.as_known() {
                Some(ExitEvidence::Ended) => SourceState::Ended,
                Some(ExitEvidence::SameConversation) => SourceState::SameConversation,
                Some(ExitEvidence::Alive) => SourceState::Alive,
                Some(ExitEvidence::Unknown) => SourceState::Unknown,
                Some(ExitEvidence::DifferentHerdr) => SourceState::DifferentHerdr,
                _ => return Err(invalid()),
            };
            if !bounded(&source.session_id)
                || (source.session_id == destination.session_id
                    && state != SourceState::SameConversation)
                || sources.insert(source.session_id, state).is_some()
            {
                return Err(invalid());
            }
        }
        let Some(revision) = current_revision() else {
            return Ok(response(Outcome::DestinationPending));
        };
        // Older candidates sent this flag to associate windows by a reusable
        // pane ID. That ID cannot authorize recovery of a different conversation.
        if request.allow_replaced_window {
            return Ok(response(Outcome::NoPlacement));
        }
        let team = (!request.team_id.is_empty()).then_some(RunId(request.team_id));
        let source_absent = |old_window: &str| {
            self.connections
                .with_active_projection(&destination.node_id, |active, projection| {
                    active == generation
                        && projection.is_current()
                        && projection.panes().all(|pane| {
                            !pane.observation.may_hide_window()
                                && pane.observation.window_id.as_deref() != Some(old_window)
                        })
                })
                == Some(true)
        };
        if request.preview {
            let Some((source, SourceState::SameConversation)) = sources
                .iter()
                .next()
                .filter(|_| sources.len() == 1 && destination.window_id.is_some())
            else {
                return Err(invalid());
            };
            let mut candidates = self
                .storage
                .preview_reconnect_window(
                    (origin, &digest),
                    &destination.node_id,
                    source,
                    team.as_ref(),
                    team_name.as_ref(),
                )
                .await
                .map_err(rebind_error)?;
            let _observations = self.connections.create_observations.read().await;
            if current_revision().as_ref() != Some(&revision) {
                return Ok(response(Outcome::DestinationPending));
            }
            candidates.retain(|(_, _, window)| source_absent(window));
            return Ok(match candidates.as_slice() {
                [(team, member, _)] => ReconnectMemberSeatResponse {
                    team_id: team.0.clone(),
                    member_id: member.0.clone(),
                    ..response(Outcome::Eligible)
                },
                _ => response(Outcome::NoPlacement),
            });
        }
        let result = self
            .storage
            .reconnect_member(
                (origin, &digest),
                ReconnectWrite {
                    command: &request.command_id,
                    team: team.as_ref(),
                    destination: &destination,
                    revision: &revision,
                    sources: &sources,
                    occurred_at: now_ms()?,
                },
                async |old_window: Option<String>| {
                    let guard = self
                        .connections
                        .create_observations
                        .clone()
                        .read_owned()
                        .await;
                    let checked = if old_window.as_deref().is_none_or(source_absent)
                        && current_revision().as_ref() == Some(&revision)
                    {
                        Ok(())
                    } else {
                        Err(LedgerError::SeatBindingChanged)
                    };
                    (guard, checked)
                },
            )
            .await;
        match result {
            Ok(result) => {
                if let ReconnectOutcome::Moved { team, .. } = &result {
                    self.withdraw_moved_direct_offers(team).await;
                    self.push_direct_node(&destination.node_id, Some(&destination.pane_id))
                        .await;
                }
                Ok(outcome(result))
            }
            Err(LedgerError::SeatBindingChanged) => Ok(response(Outcome::NoPlacement)),
            Err(error) => Err(rebind_error(error)),
        }
    }
}

pub(super) fn observed_reconnect(
    pane: &azami_protocol::azami::v1::ObservedPane,
) -> Option<ReconnectMemberSeatRequest> {
    use azami_protocol::azami::v1::{ContinuationBinding, reconnect_member_seat_request::Source};
    use sha2::{Digest as _, Sha256};

    let window = pane.window_id.as_ref()?;
    let session = pane.session.as_option()?;
    let source = session.reconnect_source.as_ref()?;
    let launch = session.foreground_launch.as_ref()?;
    if session.continuity_only {
        return None;
    }
    let command_id = format!(
        "observed-reconnect-{}",
        hex::encode(Sha256::digest(
            serde_json::to_vec(&(window, &session.session_id, source, launch)).ok()?
        ))
    );
    Some(ReconnectMemberSeatRequest {
        command_id,
        destination: ContinuationBinding {
            pane_id: pane.pane_id.clone(),
            session_id: session.session_id.clone(),
            ..Default::default()
        }
        .into(),
        foreground_launch: launch.clone(),
        destination_window_id: Some(window.clone()),
        sources: vec![Source {
            session_id: source.clone(),
            evidence: ExitEvidence::SameConversation.into(),
            ..Default::default()
        }],
        ..Default::default()
    })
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
            SourceState::Ended | SourceState::SameConversation | SourceState::Unknown => {
                Outcome::SourceUnknown
            }
            SourceState::Alive => Outcome::SourceAlive,
            SourceState::DifferentHerdr => Outcome::DifferentHerdr,
        }),
    }
}
