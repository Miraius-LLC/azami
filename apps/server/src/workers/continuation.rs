//! Worker-scoped continuation use and observation fencing.

use azami_formation::SeatBinding;
use azami_protocol::{
    WORKER_CONTINUATION_CAPABILITY,
    azami::v1::{
        ClaimContinuationSeatRequest, ClaimContinuationSeatResponse, ContinuationBinding,
        ContinuationDelivery, ContinuationSeatOutcome, claim_continuation_seat_request::Action,
    },
};
use azami_storage::{
    LedgerError,
    continuation::{ContinuationOutcome, ContinuationUse},
};
use connectrpc::{ConnectError, RequestContext};

use super::{WorkerConnections, WorkerTransport, now_ms, rebind::rebind_error, request_credential};
use crate::observations::PaneView;

impl WorkerTransport {
    pub(super) async fn claim_seat(
        &self,
        ctx: &RequestContext,
        request: ClaimContinuationSeatRequest,
    ) -> Result<ClaimContinuationSeatResponse, ConnectError> {
        let (origin, digest) = request_credential(ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let action = request.action.as_known().unwrap_or(Action::Unspecified);
        let generation = request.connection_generation.as_str();
        if action != Action::Lookup
            && !self
                .connections
                .capabilities(&node, generation)?
                .iter()
                .any(|capability| capability == WORKER_CONTINUATION_CAPABILITY)
        {
            return Err(ConnectError::failed_precondition(
                "worker_continuation_unsupported",
            ));
        }
        let destination = binding(&node, request.destination.as_option())?;
        let candidate = binding(&node, request.anchor.as_option())?;
        if action == Action::Unspecified
            || !uuid(&request.prompt_id)
            || request.use_order <= 0
            || !bounded(generation)
            || !digest_text(&request.foreground_launch)
            || !digest_text(&request.anchor_launch)
            || !digest_text(&request.anchor_transcript)
            || !digest_text(&request.destination_transcript)
            || request.prompt_expires_at_ms <= 0
            || (action != Action::Observe
                && (!digest_text(&request.destination_revision)
                    || !digest_text(&request.scope_revision)))
        {
            return Err(ConnectError::invalid_argument("invalid_continuation_use"));
        }
        let response = ClaimContinuationSeatResponse::default();
        let observed_anchor = || {
            self.connections
                .with_active_projection(&node, |active, observations| {
                    (active == generation && observations.is_current())
                        .then(|| {
                            observations
                                .observed_foreground(&candidate, &request.anchor_launch)
                                .cloned()
                        })
                        .flatten()
                })
                .flatten()
        };
        let anchor = if action == Action::Lookup {
            candidate.clone()
        } else {
            let now = now_ms()?;
            if request.prompt_expires_at_ms <= now
                || request.prompt_expires_at_ms > now.saturating_add(2_000)
            {
                return Err(rebind_error(LedgerError::TargetSessionIneligible));
            }
            let Some(anchor) = observed_anchor() else {
                return if action == Action::Observe {
                    Ok(response)
                } else {
                    Err(rebind_error(LedgerError::TargetSessionIneligible))
                };
            };
            anchor
        };
        let initial_revision = if action == Action::Observe {
            let Some(observed) = self.connections.continuation_observations(
                generation,
                &destination,
                &destination,
                &request.foreground_launch,
            ) else {
                return Ok(response);
            };
            observed.destination
        } else {
            request.destination_revision
        };
        let use_event = ContinuationUse {
            anchor: &anchor,
            destination: &destination,
            generation,
            order: request.use_order,
            prompt: &request.prompt_id,
            revision: &initial_revision,
            scope_revision: &request.scope_revision,
            expires_at_ms: request.prompt_expires_at_ms,
            anchor_launch: &request.anchor_launch,
            anchor_transcript: &request.anchor_transcript,
            destination_launch: &request.foreground_launch,
            destination_transcript: &request.destination_transcript,
        };
        let credential = (origin, &digest);
        if action == Action::Lookup {
            let result = self
                .storage
                .recorded_continuation(credential, &use_event)
                .await
                .map_err(rebind_error)?;
            return Ok(result.map_or(response, recorded_response));
        }
        let plan = self
            .storage
            .plan_continuation(credential, &use_event)
            .await
            .map_err(rebind_error)?;
        if !plan.has_scope() {
            return Err(rebind_error(LedgerError::TargetSessionIneligible));
        }
        let observation = || {
            self.connections.continuation_observations(
                generation,
                plan.source(),
                &destination,
                &request.foreground_launch,
            )
        };
        let Some(observed) =
            observation().filter(|snapshot| snapshot.destination == initial_revision)
        else {
            if action == Action::Observe {
                return Ok(response);
            }
            return Err(rebind_error(LedgerError::TargetSessionIneligible));
        };
        let scope_revision = plan
            .scope_revision(observed.source.as_deref())
            .map_err(rebind_error)?;
        if action == Action::Observe {
            return Ok(ClaimContinuationSeatResponse {
                destination_revision: initial_revision,
                scope_revision,
                ..response
            });
        }
        if scope_revision != request.scope_revision {
            return Err(rebind_error(LedgerError::SeatBindingChanged));
        }
        let result = self
            .storage
            .commit_continuation(credential, &use_event, &plan, now_ms()?, async || {
                let guard = self
                    .connections
                    .create_observations
                    .clone()
                    .read_owned()
                    .await;
                let checked = observation()
                    .filter(|snapshot| {
                        snapshot.source == observed.source
                            && snapshot.destination == observed.destination
                            && observed_anchor().as_ref() == Some(&anchor)
                    })
                    .map(|snapshot| {
                        self.connections.verified_continuation_window(
                            generation,
                            &destination,
                            snapshot.window,
                        )
                    })
                    .ok_or(LedgerError::TargetSessionIneligible);
                (guard, checked)
            })
            .await
            .map_err(rebind_error)?;
        for team in result.teams.iter().filter(|team| team.moved) {
            self.withdraw_moved_direct_offers(&azami_formation::RunId(team.team.clone()))
                .await;
        }
        self.push_direct_node(&destination.node_id, Some(&destination.pane_id))
            .await;
        Ok(recorded_response(result))
    }
}

struct ContinuationObservations {
    source: Option<String>,
    destination: String,
    window: Option<String>,
}

impl WorkerConnections {
    pub(super) fn verified_continuation_window(
        &self,
        generation: &str,
        destination: &SeatBinding,
        window: Option<String>,
    ) -> Option<String> {
        let binding = SeatBinding {
            window_id: Some(window?),
            ..destination.clone()
        };
        if self.window_session_is_current(&binding, generation, &destination.session_id) {
            binding.window_id
        } else {
            None
        }
    }

    fn continuation_observations(
        &self,
        generation: &str,
        source: &SeatBinding,
        destination: &SeatBinding,
        launch: &str,
    ) -> Option<ContinuationObservations> {
        self.confirm_input_subscription(&destination.node_id, generation)
            .ok()?;
        self.with_active_projection(&destination.node_id, |active, observations| {
            if active != generation || !observations.is_current() {
                return None;
            }
            let PaneView::Current(target_pane) = observations.pane(&destination.pane_id) else {
                return None;
            };
            if target_pane.observation.foreground_launch() != Some(launch) {
                return None;
            }
            let target = observations.current_input_binding_revision(
                &destination.node_id,
                &destination.pane_id,
                &destination.session_id,
            )?;
            let source = match observations.pane(&source.pane_id) {
                PaneView::Current(pane) => Some(pane.revision.opaque_token()),
                PaneView::Unavailable => None,
                PaneView::Stale(_) => return None,
            };
            Some(ContinuationObservations {
                source,
                destination: target.opaque_token(),
                window: target_pane.observation.window_id.clone(),
            })
        })?
    }
}

fn recorded_response(result: ContinuationOutcome) -> ClaimContinuationSeatResponse {
    ClaimContinuationSeatResponse {
        recorded: true,
        outcomes: result
            .teams
            .into_iter()
            .map(|team| ContinuationSeatOutcome {
                team_id: team.team,
                member_id: team.member,
                moved: team.moved,
                continued: team
                    .continued
                    .into_iter()
                    .map(|(task_id, delivery_id)| ContinuationDelivery {
                        task_id,
                        delivery_id,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

fn binding(node: &str, wire: Option<&ContinuationBinding>) -> Result<SeatBinding, ConnectError> {
    let wire = wire
        .filter(|wire| bounded(&wire.pane_id) && bounded(&wire.session_id))
        .ok_or_else(|| ConnectError::invalid_argument("invalid_continuation_binding"))?;
    Ok(SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: wire.pane_id.clone(),
        session_id: wire.session_id.clone(),
    })
}

fn bounded(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && !value.contains(char::is_control)
}

fn digest_text(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
        })
}
