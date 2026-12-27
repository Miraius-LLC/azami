//! Preview and commit the exact bindings of a Member recovery.

use azami_formation::{MemberId, PlainClaudeSession, RunId, SeatBinding};
use azami_protocol::azami::v1::{
    MemberRebindResult, PickerSeat, RebindMember, RegisteredRebindDelivery,
};
use azami_protocol::owned_session::ExternalSession;
use azami_storage::{LedgerError, MemberRebind, RebindAuthority, RebindDelivery, RebindOutcome};
use connectrpc::ConnectError;
use sha2::{Digest, Sha256};

use super::WorkerTransport;

struct Target {
    previous: String,
    node: String,
    target: String,
    session: String,
    revision: String,
}

impl Target {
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
    fn ended_predecessor(&self, destination: &SeatBinding) -> Option<SeatBinding> {
        let current = PlainClaudeSession::parse(&destination.session_id)?;
        self.connections
            .with_active_projection(&destination.node_id, |_, view| {
                let crate::observations::PaneView::Current(pane) = view.pane(&destination.pane_id)
                else {
                    return None;
                };
                let session = pane.observation.session.as_ref()?;
                let (pane_id, session_id) = session.ended_predecessor.as_deref()?;
                let old = PlainClaudeSession::parse(session_id)?;
                (session.window_rebind_verified
                    && pane.observation.target_kind
                        == azami_protocol::azami::v1::ObservedTargetKind::NativeTerminal
                    && pane_id != &destination.pane_id
                    && old.conversation == current.conversation
                    && old != current)
                    .then(|| SeatBinding {
                        node_id: destination.node_id.clone(),
                        pane_id: pane_id.clone(),
                        session_id: session_id.clone(),
                        window_id: None,
                    })
            })?
    }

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
        if ExternalSession::classify(session).is_owned_codex() {
            self.rebind_observed_owned_window(&destination, generation, credential)
                .await;
            return;
        }
        let Some(observation) = self
            .connections
            .observed_seat_identity(&destination)
            .filter(|(current, _, _)| current == generation)
        else {
            return;
        };
        let (_, revision, window) = &observation;
        let current_windows = window
            .as_ref()
            .and_then(|_| self.connections.observed_window_ids(node, generation));
        let verified = self
            .connections
            .observed_window_rebind_verified(&destination);
        let predecessor = self.ended_predecessor(&destination);
        #[cfg(test)]
        if predecessor.is_some() {
            self.window_follow_reads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let result = self
            .storage
            .rebind_observed_window(
                &destination,
                (
                    window.as_deref(),
                    revision,
                    predecessor.as_ref().map_or(
                        azami_storage::ObservedRebindSource::Native {
                            verified,
                            current_windows: current_windows.as_ref(),
                        },
                        azami_storage::ObservedRebindSource::Ended,
                    ),
                ),
                credential,
                async |restored_window| {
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
                            == verified
                        && predecessor.as_ref().is_none_or(|old| {
                            self.ended_predecessor(&destination).as_ref() == Some(old)
                        })
                        && (!restored_window
                            || self.connections.observed_window_ids(node, generation)
                                == current_windows))
                        .then_some(guard)
                },
            )
            .await;
        self.finish_observed_window_rebind(result).await;
    }

    async fn rebind_observed_owned_window(
        &self,
        destination: &SeatBinding,
        generation: &str,
        credential: (&str, &[u8; 32]),
    ) {
        let Some(observation) = self
            .connections
            .owned_window_rebind(destination)
            .filter(|(current, ..)| current == generation)
        else {
            return;
        };
        if let Err(error) = self
            .connections
            .refresh_owned_delivery_events(&self.storage)
            .await
        {
            tracing::warn!(%error, "Could not check owned rebind delivery");
            return;
        }
        let (_, revision, window, ended_session) = &observation;
        let delivery = if self.connections.owned_rebind_delivery_ready(destination) {
            RebindDelivery::OwnedTask
        } else {
            RebindDelivery::OwnedManual
        };
        let result = self
            .storage
            .rebind_observed_window(
                destination,
                (
                    Some(window),
                    revision,
                    azami_storage::ObservedRebindSource::Owned {
                        ended_session,
                        delivery,
                    },
                ),
                credential,
                |_| async {
                    let observations = self
                        .connections
                        .create_observations
                        .clone()
                        .read_owned()
                        .await;
                    let gate = self
                        .connections
                        .authorization_gate(&destination.node_id)
                        .lock_owned()
                        .await;
                    (self.connections.owned_window_rebind(destination).as_ref()
                        == Some(&observation)
                        && (delivery != RebindDelivery::OwnedTask
                            || self.connections.owned_rebind_delivery_ready(destination)))
                    .then_some((observations, gate))
                },
            )
            .await;
        self.finish_observed_window_rebind(result).await;
    }

    async fn finish_observed_window_rebind(
        &self,
        result: Result<azami_storage::ObservedWindowRebind, LedgerError>,
    ) {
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

    fn check_replacement(
        &self,
        relocate: bool,
        old: &SeatBinding,
        destination: &SeatBinding,
        revision: &str,
        source_revoked: bool,
    ) -> Result<Option<String>, LedgerError> {
        if relocate {
            return self.connections.check_recovery_target(
                old,
                destination,
                revision,
                source_revoked,
            );
        }
        self.connections.check_rebind(old, destination, revision)
    }

    pub(super) async fn execute_rebind(
        &self,
        request: RebindMember,
        authority: RebindAuthority<'_>,
    ) -> Result<MemberRebindResult, ConnectError> {
        let team = RunId(request.team_id);
        let member = MemberId(request.member_id);
        let (run, previous) = self
            .storage
            .read_rebind_placement(&team, &authority, &member)
            .await
            .map_err(rebind_error)?;
        let old = run
            .seat_binding(&member)
            .ok_or_else(|| rebind_error(LedgerError::SeatBindingChanged))?;
        let (session, revision) = self
            .connections
            .current_move_target(&old.node_id, &request.target)
            .ok_or_else(|| rebind_error(LedgerError::TargetSessionIneligible))?;
        let target = Target {
            previous,
            node: old.node_id.clone(),
            target: request.target,
            session,
            revision,
        };
        self.commit_rebind(&team, &member, &request.command_id, authority, target)
            .await
    }

    async fn commit_rebind(
        &self,
        team: &RunId,
        member: &MemberId,
        command: &str,
        authority: RebindAuthority<'_>,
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
            .rebind_member_with_delivery(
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
                delivery,
                async |old, source_revoked| {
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
                        .check_replacement(
                            relocate,
                            &old,
                            &destination,
                            &target.revision,
                            source_revoked,
                        )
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
            previous,
            node: destination.node_id,
            target: destination.pane_id,
            session: destination.session_id,
            revision: observation.1,
        };
        self.commit_rebind(&team, &member, &request.command_id, authority, target)
            .await
    }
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
