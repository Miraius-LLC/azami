use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use azami_formation::SeatBinding;
use azami_protocol::azami::v1::{
    ManagedClaudePhase, ManagedRestartStatus, ReportManagedClaudeRequest,
    RequestManagedRestartRequest,
};
use azami_storage::managed_restart::{ExitedLaunch, RestartIntent, RestartReservation};
use uuid::Uuid;

use super::*;
use crate::{observations::PaneView, run_commands::ledger_error};

const EXIT_LEASE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct ManagedLaunches {
    by_pane: HashMap<(String, String), Launch>,
}

struct Launch {
    parent: String,
    session: String,
    exited_at: Option<Instant>,
}

impl ManagedLaunches {
    fn exited(&self, binding: &SeatBinding) -> Result<ExitedLaunch, LedgerError> {
        let key = (binding.node_id.clone(), binding.pane_id.clone());
        let launch = self
            .by_pane
            .get(&key)
            .filter(|launch| launch.session == binding.session_id)
            .ok_or(LedgerError::ManagedParentUnavailable)?;
        let exited = launch.exited_at.ok_or(LedgerError::ManagedChildRunning)?;
        if exited.elapsed() >= EXIT_LEASE {
            return Err(LedgerError::ManagedParentUnavailable);
        }
        Ok(ExitedLaunch {
            parent: launch.parent.clone(),
            session: launch.session.clone(),
        })
    }
}

fn phase(name: &str) -> ManagedRestartStatus {
    ManagedRestartStatus {
        phase: name.into(),
        ..Default::default()
    }
}

fn status(saved: RestartReservation) -> ManagedRestartStatus {
    let successor_member_id = if saved.phase == "seated" {
        saved.successor_id
    } else {
        String::new()
    };
    ManagedRestartStatus {
        command_id: saved.command_id,
        team_id: saved.run_id,
        member_id: saved.member_id,
        phase: saved.phase,
        successor_member_id,
        role_id: saved.role_id,
        ..Default::default()
    }
}

impl WorkerTransport {
    pub(super) async fn request_managed_restart(
        &self,
        ctx: RequestContext,
        request: RequestManagedRestartRequest,
    ) -> Result<ManagedRestartStatus, ConnectError> {
        if Uuid::parse_str(&request.command_id).is_err()
            || request.member_id.is_empty()
            || request.member_id.chars().any(char::is_control)
        {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        let RunPrincipal::Member {
            run,
            member,
            binding,
            ..
        } = self
            .authenticate_member(ctx.headers(), false)
            .await
            .map_err(MemberAuthFailure::rpc_error)?
        else {
            return Err(ConnectError::permission_denied("run_actor_required"));
        };
        if !request.team_id.is_empty() && request.team_id != run.0 {
            return Err(ConnectError::permission_denied("run_actor_required"));
        }
        let (origin, _) = request_credential(&ctx)?;
        let seat = MemberBinding {
            run_id: run.0.clone(),
            member_id: member.0.clone(),
            node_id: binding.node_id.clone(),
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
        };
        let successor_session = Uuid::new_v4().to_string();
        let successor_member = format!("member-{}", Uuid::new_v4());
        let target = MemberId(request.member_id);
        let saved = self
            .storage
            .managed_restart_request(
                &request.command_id,
                &target,
                (&run, &member, &binding),
                request.fresh.then_some(RestartIntent {
                    origin,
                    successor_session: &successor_session,
                    successor_member: &successor_member,
                }),
                |binding| {
                    self.managed_launches
                        .lock()
                        .expect("managed launch registry")
                        .exited(binding)
                },
                || {
                    self.recheck_member_credential(ctx.headers(), &seat)
                        .then_some(())
                        .ok_or(LedgerError::RunActorRequired)
                },
            )
            .await
            .map_err(ledger_error)?;
        let mut response = saved.map_or_else(|| phase("missing"), status);
        response.team_id = run.0;
        response.member_id = target.0;
        response.command_id = request.command_id;
        Ok(response)
    }

    fn managed_claude_revision(&self, binding: &SeatBinding) -> Option<(String, String)> {
        self.connections
            .with_active_projection(&binding.node_id, |generation, projection| {
                let PaneView::Current(pane) = projection.pane(&binding.pane_id) else {
                    return None;
                };
                let session = pane.observation.session.as_ref()?;
                (session.session_id == binding.session_id
                    && session.agent_runtime_id.as_deref() == Some("claude-code"))
                .then(|| (generation.to_owned(), pane.revision.opaque_token()))
            })
            .flatten()
    }

    pub(super) async fn report_managed_claude(
        &self,
        ctx: RequestContext,
        request: ReportManagedClaudeRequest,
    ) -> Result<ManagedRestartStatus, ConnectError> {
        if request.pane_id.is_empty()
            || Uuid::parse_str(&request.parent_id).is_err()
            || Uuid::parse_str(&request.session_id).is_err()
            || request.binding_session_id.is_empty()
        {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let binding = SeatBinding {
            node_id: node.clone(),
            pane_id: request.pane_id,
            session_id: request.binding_session_id,
        };
        let pane = (node.clone(), binding.pane_id.clone());
        let key = ExitedLaunch {
            parent: request.parent_id,
            session: binding.session_id.clone(),
        };
        match request.phase.as_known() {
            Some(ManagedClaudePhase::Running) => {
                if self.managed_claude_revision(&binding).is_none() {
                    return Ok(phase("unobserved"));
                }
                let mut launches = self
                    .managed_launches
                    .lock()
                    .expect("managed launch registry");
                let launch = launches.by_pane.entry(pane).or_insert_with(|| Launch {
                    parent: key.parent.clone(),
                    session: key.session.clone(),
                    exited_at: None,
                });
                if launch.session != key.session {
                    *launch = Launch {
                        parent: key.parent,
                        session: key.session,
                        exited_at: None,
                    };
                } else if launch.parent != key.parent || launch.exited_at.is_some() {
                    return Ok(phase("unobserved"));
                }
                Ok(phase("running"))
            }
            Some(ManagedClaudePhase::Exited) => {
                {
                    let mut launches = self
                        .managed_launches
                        .lock()
                        .expect("managed launch registry");
                    let Some(launch) = launches.by_pane.get_mut(&pane).filter(|launch| {
                        launch.parent == key.parent && launch.session == key.session
                    }) else {
                        return Ok(phase("unobserved"));
                    };
                    launch.exited_at = Some(Instant::now());
                }
                let saved = self
                    .storage
                    .claim_managed_restart(&node, (origin, &digest), &key, |parent, coordinator| {
                        let node = &node;
                        let key = &key;
                        let binding = &binding;
                        async move {
                            let guard = self.connections.create_observations.read().await;
                            (discovery_revision(&self.connections, &coordinator).is_some()
                                && self
                                    .managed_launches
                                    .lock()
                                    .expect("managed launch registry")
                                    .exited(binding)
                                    .is_ok_and(|launch| launch.parent == parent)
                                && self.connections.with_active_projection(
                                    node,
                                    |_, projection| match projection.pane(&binding.pane_id) {
                                        PaneView::Current(pane) => {
                                            pane.observation.session.as_ref().is_none_or(
                                                |session| session.session_id == key.session,
                                            )
                                        }
                                        PaneView::Stale(_) | PaneView::Unavailable => false,
                                    },
                                ) == Some(true))
                            .then_some(guard)
                        }
                    })
                    .await
                    .map_err(ledger_error)?;
                Ok(saved.map_or_else(
                    || phase("waiting"),
                    |saved| ManagedRestartStatus {
                        successor_session_id: saved.successor_session.clone(),
                        ..status(saved)
                    },
                ))
            }
            Some(ManagedClaudePhase::Started) => {
                let Some(revision) = self.managed_claude_revision(&binding) else {
                    return Ok(phase("unobserved"));
                };
                let original = ExitedLaunch {
                    parent: key.parent,
                    session: request.exited_session_id,
                };
                let observed_binding = &binding;
                let result = self
                    .storage
                    .complete_managed_restart(
                        &node,
                        (origin, &digest),
                        (&request.command_id, &original),
                        (&binding, &request.session_id),
                        |coordinator| async move {
                            let guard = self.connections.create_observations.read().await;
                            (self.managed_claude_revision(observed_binding).as_ref()
                                == Some(&revision)
                                && discovery_revision(&self.connections, &coordinator).is_some())
                            .then_some(guard)
                            .ok_or(LedgerError::TargetSessionIneligible)
                        },
                    )
                    .await
                    .map_err(ledger_error)?;
                Ok(status(result))
            }
            Some(ManagedClaudePhase::NoStart | ManagedClaudePhase::Unseated) => {
                let original = ExitedLaunch {
                    parent: key.parent,
                    session: request.exited_session_id,
                };
                self.storage
                    .finish_managed_restart_unseated(
                        &node,
                        (origin, &digest),
                        (&request.command_id, &original, &request.session_id),
                        request.phase.as_known() == Some(ManagedClaudePhase::NoStart),
                    )
                    .await
                    .map(status)
                    .map_err(ledger_error)
            }
            _ => Err(ConnectError::invalid_argument("invalid_arguments")),
        }
    }
}
