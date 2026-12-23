//! Preview and commit the exact bindings of a Member recovery.

use std::collections::HashSet;

use azami_formation::{MemberId, RunId, SeatBinding, ShortReference};
use azami_protocol::azami::v1::{
    MemberRebindCandidate, MemberRebindPreview, MemberRebindResult, ObservedPane, PickerSeat,
    RebindCandidateSeat, RebindMember, RegisteredRebindDelivery,
};
use azami_protocol::owned_session::ExternalSession;
use azami_storage::RebindDelivery;
use azami_storage::{
    LedgerError, MemberRebind, RebindAuthority, RebindOutcome, RebindPreviewSeat,
    RebindReferenceTarget,
};
use connectrpc::ConnectError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::WorkerTransport;

#[derive(Serialize, Deserialize)]
struct Target {
    team: String,
    member: String,
    previous: String,
    node: String,
    target: String,
    session: String,
    revision: String,
}

fn seat_matches_observation(
    seat: &RebindPreviewSeat,
    target: &str,
    session: Option<&str>,
    window: Option<&str>,
) -> bool {
    match seat.window_id.as_deref() {
        Some(seated_window) => window == Some(seated_window),
        None => seat.pane_id == target && session == Some(seat.session_id.as_str()),
    }
}

fn candidate_rank(
    pane: &ObservedPane,
    verified_window: Option<&str>,
    previous_target: &str,
    previous_window: Option<&str>,
    role: &str,
    team_workspaces: &HashSet<&str>,
) -> u8 {
    if previous_window.is_some() && verified_window == previous_window {
        0
    } else if (previous_window.is_none() && pane.pane_id == previous_target)
        || pane.label.as_deref() == Some(role)
    {
        1
    } else if pane
        .workspace_id
        .as_deref()
        .is_some_and(|workspace| team_workspaces.contains(workspace))
    {
        2
    } else {
        3
    }
}

#[test]
fn rebind_candidate_rank_uses_window_role_and_workspace_evidence() {
    let workspaces = HashSet::from(["team-workspace"]);
    let rank =
        |target: &str, window: Option<&str>, label: Option<&str>, workspace: Option<&str>| {
            candidate_rank(
                &ObservedPane {
                    pane_id: target.into(),
                    label: label.map(str::to_owned),
                    workspace_id: workspace.map(str::to_owned),
                    ..Default::default()
                },
                window,
                "old-target",
                Some("old-window"),
                "review",
                &workspaces,
            )
        };
    assert_eq!(rank("moved", Some("old-window"), None, None), 0);
    assert_eq!(rank("other", None, Some("review"), Some("elsewhere")), 1);
    assert_eq!(
        rank("other", None, Some("reviewer"), Some("team-workspace")),
        2
    );
    assert_eq!(rank("old-target", Some("reused-window"), None, None), 3);
    assert_eq!(rank("other", None, None, Some("elsewhere")), 3);
    assert_eq!(
        candidate_rank(
            &ObservedPane {
                pane_id: "old-target".into(),
                ..Default::default()
            },
            None,
            "old-target",
            None,
            "review",
            &workspaces,
        ),
        1
    );
}

impl Target {
    fn reference(&self) -> Result<String, LedgerError> {
        let encoded = serde_json::to_vec(self).map_err(|_| LedgerError::Read)?;
        Ok(format!("rebind-v1-{}", hex::encode(encoded)))
    }

    fn binding(&self) -> SeatBinding {
        SeatBinding {
            window_id: None,
            node_id: self.node.clone(),
            pane_id: self.target.clone(),
            session_id: self.session.clone(),
        }
    }
}

impl WorkerTransport {
    pub(super) async fn rebind_observed_window(
        &self,
        node: &str,
        generation: &str,
        pane: &str,
        session: &str,
        credential: (&str, &[u8; 32]),
    ) {
        let destination = SeatBinding {
            node_id: node.into(),
            pane_id: pane.into(),
            session_id: session.into(),
            window_id: None,
        };
        let Some(observation) = self
            .connections
            .observed_seat_identity(&destination)
            .filter(|(current, _, _)| current == generation)
        else {
            return;
        };
        let (_, revision, window) = &observation;
        let verified = self
            .connections
            .observed_window_rebind_verified(&destination);
        let result = self
            .storage
            .rebind_observed_window(
                &destination,
                (window.as_deref(), revision, verified),
                credential,
                async {
                    let guard = self
                        .connections
                        .create_observations
                        .clone()
                        .read_owned()
                        .await;
                    (self
                        .connections
                        .observed_seat_identity(&destination)
                        .as_ref()
                        == Some(&observation)
                        && self
                            .connections
                            .observed_window_rebind_verified(&destination)
                            == verified)
                        .then_some(guard)
                },
            )
            .await;
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                tracing::warn!(%error, "Could not rebind the observed window");
                return;
            }
        };
        for outcome in &result.moved {
            self.withdraw_moved_direct_offers(outcome.projection.id())
                .await;
        }
        for recipient in &result.notices {
            self.push_direct_to(recipient).await;
        }
    }

    pub(super) async fn preview_rebind(
        &self,
        team: &RunId,
        authority: &RebindAuthority<'_>,
        member: String,
    ) -> Result<MemberRebindPreview, LedgerError> {
        let member = MemberId(member);
        let (run, event) = self
            .storage
            .read_rebind_placement(team, authority, &member)
            .await?;
        let old = run.seat_binding(&member).ok_or(LedgerError::InvalidEvent)?;
        let role = run.member_role(&member).ok_or(LedgerError::InvalidEvent)?;
        let seats = self
            .storage
            .read_rebind_preview_seats(team, &old.node_id, run.operator_id())
            .await?;
        let team_seats: Vec<_> = seats.iter().filter(|seat| seat.team_id == team.0).collect();
        let previous_window = team_seats
            .iter()
            .find(|seat| seat.member_id == member.0 && seat.pane_id == old.pane_id)
            .and_then(|seat| seat.window_id.as_deref())
            .or(old.window_id.as_deref());
        let observations = self.connections.rebind_observations(&old.node_id);
        let team_workspaces: HashSet<_> = observations
            .iter()
            .filter_map(|observation| observation.pane.as_option())
            .filter(|pane| {
                team_seats.iter().any(|seat| {
                    seat_matches_observation(
                        seat,
                        &pane.pane_id,
                        pane.session
                            .as_option()
                            .map(|session| session.session_id.as_str()),
                        pane.window_id.as_deref(),
                    )
                })
            })
            .filter_map(|pane| pane.workspace_id.as_deref())
            .collect();
        let mut candidates = Vec::new();
        let epoch = self.rebind_epoch.as_ref().ok_or(LedgerError::Read)?;
        let same_pane = authority.requires_same_pane();
        for observation in &observations {
            let (Some(revision), Some(pane)) = (
                observation.binding_revision.as_ref(),
                observation.pane.as_option(),
            ) else {
                continue;
            };
            let Some(session) = pane.session.as_option() else {
                continue;
            };
            let target = RebindReferenceTarget {
                previous: event.clone(),
                node: observation.node_id.clone(),
                pane: pane.pane_id.clone(),
                session: session.session_id.clone(),
                revision: revision.clone(),
                server_epoch: epoch.clone(),
            };
            let binding = target.binding();
            if (!same_pane || old.pane_id == binding.pane_id)
                && run.rebind_target_is_vacant(&member, &binding)
                && let Ok(window) = self.check_replacement(
                    authority.relocates_coordinator(),
                    old,
                    &binding,
                    &target.revision,
                )
            {
                let other_team_seats = seats
                    .iter()
                    .filter(|seat| seat.team_id != team.0)
                    .filter(|seat| {
                        seat_matches_observation(
                            seat,
                            &target.pane,
                            Some(&target.session),
                            window.as_deref(),
                        )
                    })
                    .map(|seat| RebindCandidateSeat {
                        team_id: seat.team_id.clone(),
                        team_name: seat.team_name.clone(),
                        member_id: seat.member_id.clone(),
                        ..Default::default()
                    })
                    .collect();
                candidates.push((
                    candidate_rank(
                        pane,
                        window.as_deref(),
                        &old.pane_id,
                        previous_window,
                        &role.0,
                        &team_workspaces,
                    ),
                    MemberRebindCandidate {
                        short_session_id: short_session_id(&target.session),
                        node_id: target.node.clone(),
                        target_id: target.pane.clone(),
                        label: pane.label.clone(),
                        other_team_seats,
                        ..Default::default()
                    },
                    target,
                ));
            }
        }
        candidates.sort_by(|(left_rank, left, _), (right_rank, right, _)| {
            (left_rank, &left.target_id).cmp(&(right_rank, &right.target_id))
        });
        let (mut candidates, confirmed): (Vec<_>, Vec<_>) = candidates
            .into_iter()
            .map(|(_, candidate, target)| (candidate, target))
            .unzip();
        let references = self
            .storage
            .save_rebind_references(team, &member, authority, &confirmed)
            .await?;
        for (candidate, reference) in candidates.iter_mut().zip(references) {
            candidate.target = reference.to_string();
        }
        Ok(MemberRebindPreview {
            previous: Some(PickerSeat {
                member_id: member.0,
                role_id: role.0.clone(),
                node_id: old.node_id.clone(),
                pane_id: old.pane_id.clone(),
                session_id: short_session_id(&old.session_id),
                ..Default::default()
            })
            .into(),
            candidates,
            ..Default::default()
        })
    }

    fn check_replacement(
        &self,
        relocate: bool,
        old: &SeatBinding,
        destination: &SeatBinding,
        revision: &str,
    ) -> Result<Option<String>, LedgerError> {
        if relocate {
            return self
                .connections
                .check_recovery_target(old, destination, revision);
        }
        self.connections.check_rebind(old, destination, revision)
    }

    pub(super) async fn execute_rebind(
        &self,
        request: RebindMember,
        authority: RebindAuthority<'_>,
    ) -> Result<MemberRebindResult, ConnectError> {
        let same_pane = authority.requires_same_pane();
        let team = RunId(request.team_id);
        let member = MemberId(request.member_id);
        let reference = ShortReference::parse(&request.target)
            .ok_or_else(|| rebind_error(LedgerError::TargetSessionIneligible))?;
        if same_pane {
            self.storage
                .read_rebind_placement(&team, &authority, &member)
                .await
                .map_err(rebind_error)?;
        }
        let saved = self
            .storage
            .read_rebind_reference(&team, &member, &authority, reference)
            .await
            .map_err(rebind_error)?;
        let target = self
            .confirm_saved_target(&team, &member, saved)
            .map_err(rebind_error)?;
        self.commit_rebind(
            &team,
            &member,
            &request.command_id,
            authority,
            Some(reference),
            target,
        )
        .await
    }

    async fn commit_rebind(
        &self,
        team: &RunId,
        member: &MemberId,
        command: &str,
        authority: RebindAuthority<'_>,
        reference: Option<ShortReference>,
        target: Target,
    ) -> Result<MemberRebindResult, ConnectError> {
        let relocate = authority.relocates_coordinator();
        let destination = target.binding();
        let delivery = match ExternalSession::classify(&destination.session_id) {
            ExternalSession::Native => RebindDelivery::Native,
            ExternalSession::Owned { .. } if authority.relocates_coordinator() => {
                RebindDelivery::OwnedManual
            }
            ExternalSession::Owned { .. } => {
                self.connections
                    .refresh_owned_delivery_events(&self.storage)
                    .await
                    .map_err(rebind_error)?;
                if self.connections.owned_rebind_delivery_ready(&destination) {
                    RebindDelivery::OwnedTask
                } else {
                    RebindDelivery::OwnedManual
                }
            }
            _ => return Err(rebind_error(LedgerError::TargetSessionIneligible)),
        };
        let outcome = self
            .storage
            .rebind_member_with_reference(
                MemberRebind {
                    run: team,
                    member,
                    previous_placement: &target.previous,
                    destination: &destination,
                    binding_revision: &target.revision,
                    command_id: command,
                    occurred_at: super::now_ms()?,
                },
                authority,
                reference,
                delivery,
                async |old| {
                    let guard = self
                        .connections
                        .create_observations
                        .clone()
                        .read_owned()
                        .await;
                    let owned_gate = if delivery == RebindDelivery::Native {
                        None
                    } else {
                        Some(
                            self.connections
                                .authorization_gate(&destination.node_id)
                                .lock_owned()
                                .await,
                        )
                    };
                    let checked = self
                        .check_replacement(relocate, &old, &destination, &target.revision)
                        .and_then(|window| {
                            if delivery == RebindDelivery::OwnedTask
                                && !self.connections.owned_rebind_delivery_ready(&destination)
                            {
                                return Err(LedgerError::TargetSessionIneligible);
                            }
                            Ok(window)
                        });
                    Ok(((guard, owned_gate), checked))
                },
            )
            .await
            .map_err(rebind_error)?;
        self.withdraw_moved_direct_offers(team).await;
        self.push_direct_node(&destination.node_id, Some(&destination.pane_id))
            .await;
        rebind_result(outcome, member)
    }

    pub(super) async fn move_enrolled_coordinator(
        &self,
        context: &connectrpc::RequestContext,
        request: azami_protocol::azami::v1::MoveCoordinatorRequest,
    ) -> Result<MemberRebindResult, ConnectError> {
        let invalid = || ConnectError::invalid_argument("invalid_arguments");
        if !request
            .team_id
            .strip_prefix("run:")
            .is_some_and(|id| !id.is_empty())
            || [
                &request.team_id,
                &request.member_id,
                &request.pane_id,
                &request.session_id,
                &request.command_id,
            ]
            .iter()
            .any(|value| {
                value.trim().is_empty() || value.len() > 512 || value.chars().any(char::is_control)
            })
        {
            return Err(invalid());
        }
        let (origin, digest) = super::request_credential(context)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let team = RunId(request.team_id);
        let member = MemberId(request.member_id);
        let destination = SeatBinding {
            node_id: node,
            pane_id: request.pane_id,
            session_id: request.session_id,
            window_id: None,
        };
        let unobserved = || rebind_error(LedgerError::TargetSessionIneligible);
        let observation = self
            .connections
            .enrolled_directory_binding(&destination)
            .ok_or_else(unobserved)?;
        if request.lookup {
            let outcome = self
                .storage
                .recorded_coordinator_move(
                    &team,
                    &member,
                    (origin, &digest),
                    &destination,
                    &request.command_id,
                )
                .await
                .map_err(rebind_error)?;
            let _guard = self.connections.create_observations.read().await;
            if self
                .connections
                .enrolled_directory_binding(&destination)
                .as_ref()
                != Some(&observation)
            {
                return Err(unobserved());
            }
            return rebind_result(outcome, &member);
        }
        let authority = RebindAuthority::EnrolledCoordinator {
            origin,
            digest: &digest,
        };
        let (_, previous) = self
            .storage
            .read_rebind_placement(&team, &authority, &member)
            .await
            .map_err(rebind_error)?;
        let target = Target {
            team: team.0.clone(),
            member: member.0.clone(),
            previous,
            node: destination.node_id,
            target: destination.pane_id,
            session: destination.session_id,
            revision: observation.1,
        };
        self.commit_rebind(&team, &member, &request.command_id, authority, None, target)
            .await
    }

    fn confirm_saved_target(
        &self,
        team: &RunId,
        member: &MemberId,
        saved: RebindReferenceTarget,
    ) -> Result<Target, LedgerError> {
        let epoch = self.rebind_epoch.as_ref().ok_or(LedgerError::Read)?;
        let binding = saved.binding();
        let revision = self
            .connections
            .with_active_projection(&saved.node, |_, projection| {
                projection
                    .current_seating_binding_revision(&binding)
                    .map(|revision| revision.opaque_token())
                    .filter(|revision| epoch != &saved.server_epoch || revision == &saved.revision)
            })
            .flatten()
            .ok_or(LedgerError::TargetSessionIneligible)?;
        Ok(Target {
            team: team.0.clone(),
            member: member.0.clone(),
            previous: saved.previous,
            node: saved.node,
            target: saved.pane,
            session: saved.session,
            revision,
        })
    }
}

pub(super) fn recorded_rebind_reference(
    team: &str,
    member: &MemberId,
    previous: &str,
    binding: &SeatBinding,
    revision: &str,
) -> Result<String, ConnectError> {
    Target {
        team: team.into(),
        member: member.0.clone(),
        previous: previous.into(),
        node: binding.node_id.clone(),
        target: binding.pane_id.clone(),
        session: binding.session_id.clone(),
        revision: revision.into(),
    }
    .reference()
    .map_err(rebind_error)
}

pub(super) fn rebind_result(
    outcome: RebindOutcome,
    member: &MemberId,
) -> Result<MemberRebindResult, ConnectError> {
    let role = outcome
        .projection
        .member_role(member)
        .ok_or_else(|| rebind_error(LedgerError::InvalidEvent))?;
    let target = outcome
        .projection
        .seat_binding(member)
        .ok_or_else(|| rebind_error(LedgerError::InvalidEvent))?;
    Ok(MemberRebindResult {
        restored: Some(PickerSeat {
            member_id: member.0.clone(),
            role_id: role.0.clone(),
            node_id: target.node_id.clone(),
            pane_id: target.pane_id.clone(),
            session_id: short_session_id(&target.session_id),
            ..Default::default()
        })
        .into(),
        unsent_task_ids: outcome
            .projection
            .open_tasks_for(member)
            .into_iter()
            .filter(|id| !outcome.continued.iter().any(|(task, _)| task == *id))
            .map(|id| id.0.clone())
            .collect(),
        registered_deliveries: outcome
            .continued
            .into_iter()
            .map(|(task, delivery)| RegisteredRebindDelivery {
                task_id: task.0,
                delivery_id: delivery.0,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    })
}

fn short_session_id(session: &str) -> String {
    hex::encode(&Sha256::digest(session.as_bytes())[..4])
}

pub(super) fn rebind_error(error: LedgerError) -> ConnectError {
    match error {
        LedgerError::TargetSessionIneligible
        | LedgerError::SeatBindingChanged
        | LedgerError::EventKindUnavailable => ConnectError::failed_precondition(error.code()),
        LedgerError::RunActorRequired => ConnectError::permission_denied(error.code()),
        _ => super::formation_entry::entry_storage_error(error),
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use azami_application::{InitialSeating, RunLifecycle, SeatingCommand};
    use azami_config::ServerCredentialLifetimes;
    use azami_formation::{FormationDefinition, RoleId, RunStart, SeatingActor, SeatingChange};
    use azami_storage::{MigrationMode, Storage};

    use super::*;

    #[tokio::test]
    async fn owner_rebind_checks_authority_before_resolving_an_unobserved_target() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let transport = WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(10),
            ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes {
                client: Some([17; 32]),
                worker: None,
            },
        );
        let team = RunId("run:owned".into());
        RunLifecycle::new(storage)
            .start_with_seating(
                &SeatingCommand {
                    run: &team,
                    actor: &SeatingActor::Operator { operator_id: "owner".into() },
                    command_id: "create-owned",
                    occurred_at: 1,
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                        ).unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "0.0.3".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "owner".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![SeatingChange::Add {
                        role: RoleId("lead".into()),
                        member: MemberId("leader".into()),
                        binding: SeatBinding {
                            window_id: None,
                            node_id: "node".into(),
                            pane_id: "pane".into(),
                            session_id: "old".into(),
                        },
                    }],
                },
                |_| true,
            ).await.unwrap();
        let request = RebindMember {
            team_id: team.0,
            member_id: "leader".into(),
            command_id: "rebind".into(),
            target: "aabbccdd".into(),
            ..Default::default()
        };
        for (owner, expected) in [
            ("another-owner", LedgerError::RunActorRequired),
            ("owner", LedgerError::TargetSessionIneligible),
        ] {
            let error = transport
                .execute_rebind(request.clone(), RebindAuthority::Owner(owner))
                .await
                .unwrap_err();
            let expected = rebind_error(expected);
            assert_eq!(error.code, expected.code);
            assert_eq!(error.message, expected.message);
        }
        for target in ["rebind-v1-00", "rebind-owner-v1-00.00"] {
            let mut legacy = request.clone();
            legacy.target = target.into();
            let error = transport
                .execute_rebind(legacy, RebindAuthority::Owner("owner"))
                .await
                .unwrap_err();
            let expected = rebind_error(LedgerError::TargetSessionIneligible);
            assert_eq!(error.code, expected.code);
            assert_eq!(error.message, expected.message);
        }
    }
}
