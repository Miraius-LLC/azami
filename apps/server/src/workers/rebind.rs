//! Preview and commit the exact bindings of a Member recovery.

use azami_formation::{MemberId, SeatBinding, SeatingActor};
use azami_protocol::azami::v1::{
    MemberRebindCandidate, MemberRebindPreview, MemberRebindResult, PickerSeat, RebindMember,
};
use azami_storage::{LedgerError, MemberPlacement, MemberRebind, MemberWriteAdmission};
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

impl Target {
    fn decode(reference: &str) -> Option<Self> {
        let bytes = hex::decode(reference.strip_prefix("rebind-v1-")?).ok()?;
        serde_json::from_slice(&bytes).ok()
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
        coordinator: &MemberPlacement,
        member: String,
    ) -> Result<MemberRebindPreview, LedgerError> {
        let member = MemberId(member);
        let (run, event) = self
            .storage
            .read_rebind_placement(coordinator, &member)
            .await?;
        let old = run.seat_binding(&member).ok_or(LedgerError::InvalidEvent)?;
        let role = run.member_role(&member).ok_or(LedgerError::InvalidEvent)?;
        let mut candidates = Vec::new();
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
            let target = Target {
                team: coordinator.seat.run.0.clone(),
                member: member.0.clone(),
                previous: event.clone(),
                node: observation.node_id,
                target: pane.pane_id,
                session: session.session_id,
                revision,
            };
            let binding = target.binding();
            if run.rebind_target_is_vacant(&member, &binding)
                && self
                    .connections
                    .check_rebind(old, &binding, &target.revision)
                    .is_ok()
            {
                let encoded = serde_json::to_vec(&target).map_err(|_| LedgerError::Read)?;
                candidates.push(MemberRebindCandidate {
                    short_session_id: short_session_id(&target.session),
                    target: format!("rebind-v1-{}", hex::encode(encoded)),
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
        coordinator: &MemberPlacement,
        admission: MemberWriteAdmission<'_>,
    ) -> Result<MemberRebindResult, ConnectError> {
        let target = Target::decode(&request.target)
            .filter(|target| target.team == request.team_id && target.member == request.member_id)
            .ok_or_else(|| rebind_error(LedgerError::TargetSessionIneligible))?;
        let member = MemberId(request.member_id);
        let destination = target.binding();
        let outcome = self
            .storage
            .rebind_member(
                MemberRebind {
                    run: &coordinator.seat.run,
                    member: &member,
                    previous_placement: &target.previous,
                    destination: &destination,
                    binding_revision: &target.revision,
                    command_id: &request.command_id,
                    occurred_at: super::now_ms()?,
                },
                &SeatingActor::Member {
                    member: coordinator.seat.member.clone(),
                    role: coordinator.seat.role.clone(),
                    session_id: admission.query.binding.session_id.clone(),
                },
                coordinator,
                admission,
                async |old| {
                    let guard = self.connections.create_observations.read().await;
                    let checked =
                        self.connections
                            .check_rebind(&old, &destination, &target.revision);
                    Ok((guard, checked))
                },
            )
            .await
            .map_err(rebind_error)?;
        let role = outcome
            .projection
            .member_role(&member)
            .ok_or_else(|| rebind_error(LedgerError::InvalidEvent))?;
        Ok(MemberRebindResult {
            restored: Some(PickerSeat {
                member_id: member.0.clone(),
                role_id: role.0.clone(),
                node_id: target.node,
                pane_id: target.target,
                session_id: short_session_id(&target.session),
                ..Default::default()
            })
            .into(),
            unsent_task_ids: outcome
                .projection
                .open_tasks_for(&member)
                .into_iter()
                .filter(|id| !outcome.continued.contains(id))
                .map(|id| id.0.clone())
                .collect(),
            ..Default::default()
        })
    }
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
