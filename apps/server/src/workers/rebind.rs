//! Preview and commit the exact bindings of a Member recovery.

use azami_formation::{MemberId, RunId, SeatBinding};
use azami_protocol::azami::v1::{
    MemberRebindCandidate, MemberRebindPreview, MemberRebindResult, PickerSeat, RebindMember,
    RegisteredRebindDelivery,
};
use azami_storage::{LedgerError, MemberRebind, RebindAuthority, RebindOutcome};
use connectrpc::ConnectError;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::WorkerTransport;
use crate::observations::PaneView;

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

impl Target {
    fn decode(reference: &str) -> Option<Self> {
        let bytes = hex::decode(reference.strip_prefix("rebind-v1-")?).ok()?;
        let target: Self = serde_json::from_slice(&bytes).ok()?;
        (target.reference().ok()?.as_str() == reference).then_some(target)
    }

    fn reference(&self) -> Result<String, LedgerError> {
        let encoded = serde_json::to_vec(self).map_err(|_| LedgerError::Read)?;
        Ok(format!("rebind-v1-{}", hex::encode(encoded)))
    }

    fn binding(&self) -> SeatBinding {
        SeatBinding {
            node_id: self.node.clone(),
            pane_id: self.target.clone(),
            session_id: self.session.clone(),
        }
    }
}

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
            let mut target = Target {
                team: team.0.clone(),
                member: member.0.clone(),
                previous: event.clone(),
                node: observation.node_id,
                target: pane.pane_id,
                session: session.session_id,
                revision,
            };
            let binding = target.binding();
            if (!owner || old.pane_id == binding.pane_id)
                && run.rebind_target_is_vacant(&member, &binding)
                && self
                    .connections
                    .check_rebind(old, &binding, &target.revision)
                    .is_ok()
            {
                let short_session = short_session_id(&target.session);
                let reference = if owner {
                    // The revision pins the session. Keep its raw ID out of the owner reference.
                    target.session.clear();
                    let encoded = serde_json::to_vec(&target).map_err(|_| LedgerError::Read)?;
                    let tag = self
                        .owner_reference_mac(&encoded)
                        .ok_or(LedgerError::RunActorRequired)?;
                    format!(
                        "rebind-owner-v1-{}.{}",
                        hex::encode(encoded),
                        hex::encode(tag.finalize().into_bytes())
                    )
                } else {
                    target.reference()?
                };
                candidates.push(MemberRebindCandidate {
                    short_session_id: short_session,
                    target: reference,
                    node_id: target.node,
                    target_id: target.target,
                    label: pane.label,
                    ..Default::default()
                });
            }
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
        let mut target = if owner {
            self.decode_owner_reference(&request.target)
        } else {
            Target::decode(&request.target)
        }
        .filter(|target| target.team == request.team_id && target.member == request.member_id)
        .ok_or_else(|| rebind_error(LedgerError::TargetSessionIneligible))?;
        let team = RunId(request.team_id);
        let member = MemberId(request.member_id);
        if owner {
            self.storage
                .read_rebind_placement(&team, &authority, &member)
                .await
                .map_err(rebind_error)?;
            target.session = self
                .connections
                .with_active_projection(&target.node, |_, projection| {
                    let PaneView::Current(pane) = projection.pane(&target.target) else {
                        return None;
                    };
                    let session = pane.observation.session.as_ref()?;
                    (pane.revision.opaque_token() == target.revision)
                        .then(|| session.session_id.clone())
                })
                .flatten()
                .ok_or_else(|| rebind_error(LedgerError::TargetSessionIneligible))?;
        }
        let destination = target.binding();
        let outcome = self
            .storage
            .rebind_member(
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
                async |old| {
                    let guard = self
                        .connections
                        .create_observations
                        .clone()
                        .read_owned()
                        .await;
                    let checked =
                        self.connections
                            .check_rebind(&old, &destination, &target.revision);
                    Ok((guard, checked))
                },
            )
            .await
            .map_err(rebind_error)?;
        rebind_result(outcome, &member)
    }

    fn owner_reference_mac(&self, encoded: &[u8]) -> Option<Hmac<Sha256>> {
        let mut mac = Hmac::new_from_slice(&self.hashes.client?).ok()?;
        mac.update(b"azami-owner-coordinator-rebind-v1\0");
        mac.update(encoded);
        Some(mac)
    }

    fn decode_owner_reference(&self, reference: &str) -> Option<Target> {
        let (encoded, tag) = reference
            .strip_prefix("rebind-owner-v1-")?
            .split_once('.')?;
        let encoded = hex::decode(encoded).ok()?;
        self.owner_reference_mac(&encoded)?
            .verify_slice(&hex::decode(tag).ok()?)
            .ok()?;
        serde_json::from_slice(&encoded).ok()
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
        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let transport = WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(10),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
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
                            node_id: "node".into(),
                            pane_id: "pane".into(),
                            session_id: "old".into(),
                        },
                    }],
                },
                |_| true,
            ).await.unwrap();
        let encoded = serde_json::to_vec(&Target {
            team: team.0.clone(),
            member: "leader".into(),
            previous: "previous".into(),
            node: "node".into(),
            target: "pane".into(),
            session: String::new(),
            revision: "unobserved".into(),
        })
        .unwrap();
        let tag = transport.owner_reference_mac(&encoded).unwrap().finalize();
        let request = RebindMember {
            team_id: team.0,
            member_id: "leader".into(),
            command_id: "rebind".into(),
            target: format!(
                "rebind-owner-v1-{}.{}",
                hex::encode(encoded),
                hex::encode(tag.into_bytes())
            ),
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
    }
}
