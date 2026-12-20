//! Preview and commit the exact bindings of a Member recovery.

use azami_formation::{MemberId, RunId, ShortReference};
use azami_protocol::azami::v1::{
    MemberRebindCandidate, MemberRebindPreview, MemberRebindResult, PickerSeat, RebindMember,
    RegisteredRebindDelivery,
};
use azami_protocol::owned_session::ExternalSession;
use azami_storage::{
    LedgerError, MemberRebind, RebindAuthority, RebindDelivery, RebindOutcome,
    RebindReferenceTarget,
};
use connectrpc::ConnectError;
use sha2::{Digest as _, Sha256};

use super::WorkerTransport;

impl WorkerTransport {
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
        let mut candidates = Vec::new();
        let mut confirmed = Vec::new();
        let epoch = self.rebind_epoch.as_ref().ok_or(LedgerError::Read)?;
        let owner = matches!(authority, RebindAuthority::Owner(_));
        for mut observation in self.connections.picker_observations() {
            let (Some(revision), Some(pane)) = (
                observation.binding_revision.take(),
                observation.pane.into_option(),
            ) else {
                continue;
            };
            let Some(session) = pane.session.into_option() else {
                continue;
            };
            let target = RebindReferenceTarget {
                previous: event.clone(),
                node: observation.node_id,
                pane: pane.pane_id,
                session: session.session_id,
                revision,
                server_epoch: epoch.clone(),
            };
            let binding = target.binding();
            if (ExternalSession::classify(&binding.session_id).is_native()
                || role != &run.start_facts().definition.coordinator)
                && (!owner || old.pane_id == binding.pane_id)
                && run.rebind_target_is_vacant(&member, &binding)
                && self
                    .connections
                    .check_rebind(old, &binding, &target.revision)
                    .is_ok()
            {
                candidates.push(MemberRebindCandidate {
                    short_session_id: short_session_id(&target.session),
                    node_id: target.node.clone(),
                    target_id: target.pane.clone(),
                    label: pane.label,
                    ..Default::default()
                });
                confirmed.push(target);
            }
        }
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

    pub(super) async fn execute_rebind(
        &self,
        request: RebindMember,
        authority: RebindAuthority<'_>,
    ) -> Result<MemberRebindResult, ConnectError> {
        let owner = matches!(authority, RebindAuthority::Owner(_));
        let team = RunId(request.team_id);
        let member = MemberId(request.member_id);
        let reference = ShortReference::parse(&request.target)
            .ok_or_else(|| rebind_error(LedgerError::TargetSessionIneligible))?;
        if owner {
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
        let target = self.confirm_saved_target(saved).map_err(rebind_error)?;
        let destination = target.binding();
        let delivery = match ExternalSession::classify(&destination.session_id) {
            ExternalSession::Native => RebindDelivery::Native,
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
            ExternalSession::InvalidOwned => {
                return Err(rebind_error(LedgerError::TargetSessionIneligible));
            }
        };
        let outcome = self
            .storage
            .rebind_member_with_reference(
                MemberRebind {
                    run: &team,
                    member: &member,
                    previous_placement: &target.previous,
                    destination: &destination,
                    binding_revision: &target.revision,
                    command_id: &request.command_id,
                    occurred_at: super::now_ms()?,
                },
                authority,
                Some(reference),
                delivery,
                async |old| {
                    let guard = self
                        .connections
                        .create_observations
                        .clone()
                        .read_owned()
                        .await;
                    let owned_gate = if delivery != RebindDelivery::Native {
                        Some(
                            self.connections
                                .authorization_gate(&destination.node_id)
                                .lock_owned()
                                .await,
                        )
                    } else {
                        None
                    };
                    let checked = self
                        .connections
                        .check_rebind(&old, &destination, &target.revision)
                        .and_then(|()| {
                            if delivery == RebindDelivery::OwnedTask
                                && !self.connections.owned_rebind_delivery_ready(&destination)
                            {
                                return Err(LedgerError::TargetSessionIneligible);
                            }
                            Ok(())
                        });
                    Ok(((guard, owned_gate), checked))
                },
            )
            .await
            .map_err(rebind_error)?;
        rebind_result(outcome, &member)
    }

    fn confirm_saved_target(
        &self,
        mut saved: RebindReferenceTarget,
    ) -> Result<RebindReferenceTarget, LedgerError> {
        let epoch = self.rebind_epoch.as_ref().ok_or(LedgerError::Read)?;
        saved.revision = self
            .connections
            .with_active_projection(&saved.node, |_, projection| {
                projection
                    .current_seating_binding_revision(&saved.binding())
                    .map(|revision| revision.opaque_token())
                    .filter(|revision| epoch != &saved.server_epoch || revision == &saved.revision)
            })
            .flatten()
            .ok_or(LedgerError::TargetSessionIneligible)?;
        Ok(saved)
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
    use azami_formation::{
        FormationDefinition, RoleId, RunStart, SeatBinding, SeatingActor, SeatingChange,
    };
    use azami_storage::{MigrationMode, Storage};

    use super::*;

    #[tokio::test]
    async fn owner_rebind_checks_authority_before_resolving_an_unobserved_target() {
        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let transport = WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(10),
            ServerCredentialLifetimes::resolve(None).unwrap(),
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
