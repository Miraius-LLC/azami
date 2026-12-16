//! Same-Member placement changes under the shared Ledger writer.

use super::*;
use crate::MemberPlacement;
use sha2::{Digest, Sha256};

pub struct MemberRebind<'a> {
    pub run: &'a RunId,
    pub member: &'a MemberId,
    pub previous_placement: &'a str,
    pub destination: &'a SeatBinding,
    pub binding_revision: &'a str,
    pub command_id: &'a str,
    pub occurred_at: i64,
}

pub struct RebindOutcome {
    pub projection: Run,
    pub continued: Vec<TaskId>,
}

impl Storage {
    /// Read the target's exact placement for the active coordinator.
    /// # Errors
    /// Returns an authorization, scope or ledger failure.
    pub async fn read_rebind_placement(
        &self,
        coordinator: &MemberPlacement,
        target: &MemberId,
    ) -> Result<(Run, String), LedgerError> {
        let rows = self.read_run_events(&coordinator.seat.run).await?;
        let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
        if run.is_ended()
            || coordinator.seat.role != run.start_facts().definition.coordinator
            || run.occupant(&coordinator.seat.role) != Some(&coordinator.seat.member)
            || &coordinator.seat.member == target
            || member_entry::placement_event_id(&rows, &coordinator.seat.member)
                != Some(coordinator.event_id.as_str())
        {
            return Err(LedgerError::RunActorRequired);
        }
        if run.seat_binding(target).is_none() {
            return Err(LedgerError::TargetSessionIneligible);
        }
        let event =
            member_entry::placement_event_id(&rows, target).ok_or(LedgerError::InvalidEvent)?;
        Ok((run, event.into()))
    }

    /// Replace the confirmed placement while retaining the Member's work.
    /// # Errors
    /// Rejects changed placements, ineligible observations, and conflicting commands.
    pub async fn rebind_member<G>(
        &self,
        request: MemberRebind<'_>,
        actor: &SeatingActor,
        coordinator: &MemberPlacement,
        admission: MemberWriteAdmission<'_>,
        confirm: impl AsyncFnOnce(SeatBinding) -> Result<(G, Result<(), LedgerError>), LedgerError>,
    ) -> Result<RebindOutcome, LedgerError> {
        let SeatingActor::Member { member, .. } = actor else {
            return Err(LedgerError::RunActorRequired);
        };
        if member == request.member || request.command_id.trim().is_empty() {
            return Err(LedgerError::InvalidCommand);
        }
        let mut tx = self.begin_ledger_write().await?;
        let result = async {
            admit_member_write_in_transaction(&mut tx, &admission).await?;
            let rows = read_run_events_through(tx.connection(), request.run, i64::MAX).await?;
            if rows.is_empty() {
                return Err(LedgerError::RunActorRequired);
            }
            let mut events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
            let mut run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
            if run.is_ended()
                || coordinator.seat.run != *request.run
                || coordinator.seat.member != *member
                || !run.can_manage_seating(actor)
                || member_entry::placement_event_id(&rows, member)
                    != Some(coordinator.event_id.as_str())
            {
                return Err(LedgerError::RunActorRequired);
            }
            let transition = RunTransition::MemberRebound {
                member: request.member.clone(),
                previous_placement: request.previous_placement.into(),
                coordinator_placement: coordinator.event_id.clone(),
                destination: request.destination.clone(),
                binding_revision: request.binding_revision.into(),
            };
            if let Some(range) = recorded_range(tx.connection(), request.command_id).await? {
                if range.run_id != request.run.0 {
                    return Err(LedgerError::CommandConflict);
                }
                let index = rows
                    .iter()
                    .position(|row| row.sequence == range.first_sequence)
                    .ok_or(LedgerError::InvalidEvent)?;
                let row = &rows[index];
                if row.entry.event.transition != transition
                    || !same_seating_actor(row.seating_actor.as_ref(), Some(actor))
                {
                    return Err(LedgerError::CommandConflict);
                }
                (admission.confirm_live)()?;
                let end = rows.partition_point(|row| row.sequence <= range.last_sequence);
                events.truncate(end);
                let recorded = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
                let continued = events[index + 1..]
                    .iter()
                    .map(|event| {
                        let RunTransition::RegisterReboundDelivery { delivery, .. } =
                            &event.transition
                        else {
                            return Err(LedgerError::InvalidEvent);
                        };
                        recorded
                            .delivery_binding(delivery)
                            .map(|(task, _)| task.clone())
                            .ok_or(LedgerError::InvalidEvent)
                    })
                    .collect::<Result<_, _>>()?;
                return Ok((
                    Ok(RebindOutcome {
                        projection: recorded,
                        continued,
                    }),
                    None,
                ));
            }

            if member_entry::placement_event_id(&rows, request.member)
                != Some(request.previous_placement)
            {
                return Err(LedgerError::SeatBindingChanged);
            }
            let old = run
                .seat_binding(request.member)
                .cloned()
                .ok_or(LedgerError::SeatBindingChanged)?;
            if old.node_id != request.destination.node_id
                || !crate::workers::active_enrolled_node(
                    tx.connection(),
                    admission.credential.0,
                    &old.node_id,
                )
                .await?
            {
                return Err(LedgerError::TargetSessionIneligible);
            }
            let entry = NewLedgerEvent {
                event_id: format!("member-rebind:{}", request.command_id),
                occurred_at: request.occurred_at,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(old.node_id.clone()),
                command_id: Some(request.command_id.into()),
                causation_id: Some(request.previous_placement.into()),
                event: RunEvent {
                    run: request.run.clone(),
                    transition,
                },
            };
            let heads = run.rebind_delivery_heads(request.member);
            run.apply(&entry.event)
                .map_err(|_| LedgerError::TargetSessionIneligible)?;
            require_active(
                &mut tx,
                GatedEventKind::MemberRebound.name(),
                SCHEMA_VERSION,
            )
            .await?;
            let mut sequences =
                vec![append(tx.connection(), &entry, Some(actor), None, None).await?];
            if !heads.is_empty() {
                require_active(
                    &mut tx,
                    GatedEventKind::DeliveryReboundRegistered.name(),
                    SCHEMA_VERSION,
                )
                .await?;
            }
            let mut continued = Vec::new();
            for predecessor in heads {
                if !has_exact_non_submission(&rows, &predecessor) {
                    continue;
                }
                let id = format!(
                    "delivery:rebind-{}",
                    hex::encode(Sha256::digest(predecessor.0.as_bytes()))
                );
                let task = run
                    .delivery_binding(&predecessor)
                    .ok_or(LedgerError::InvalidEvent)?
                    .0
                    .clone();
                let successor = NewLedgerEvent {
                    event_id: id.clone(),
                    occurred_at: request.occurred_at,
                    source_at: None,
                    actor: LedgerActor::default(),
                    node_id: Some(old.node_id.clone()),
                    command_id: Some(request.command_id.into()),
                    causation_id: Some(entry.event_id.clone()),
                    event: RunEvent {
                        run: request.run.clone(),
                        transition: RunTransition::RegisterReboundDelivery {
                            delivery: DeliveryId(id),
                            predecessor,
                            destination: request.destination.clone(),
                        },
                    },
                };
                run.apply(&successor.event)
                    .map_err(LedgerError::DeliveryTransition)?;
                sequences.push(append(tx.connection(), &successor, None, None, None).await?);
                continued.push(task);
            }
            record_command_range(tx.connection(), request.command_id, request.run, &sequences)
                .await?;
            let (guard, checked) = confirm(old).await?;
            if let Err(error) = checked.and_then(|()| (admission.confirm_live)()) {
                return Ok((Err(error), Some(guard)));
            }
            Ok((
                Ok(RebindOutcome {
                    projection: run,
                    continued,
                }),
                Some(guard),
            ))
        }
        .await;
        match result {
            Ok((result, guard)) => {
                let outcome = match (result, guard.is_some()) {
                    (Ok(run), true) => {
                        tx.0.complete(true)
                            .await
                            .map(|()| run)
                            .map_err(|_| LedgerError::CommitUnknown)
                    }
                    (result, _) => tx.finish(result).await,
                };
                drop(guard);
                outcome
            }
            Err(error) => tx.finish(Err(error)).await,
        }
    }
}

fn has_exact_non_submission(rows: &[LedgerEvent], head: &DeliveryId) -> bool {
    let admission = rows.iter().find(|row| {
        matches!(
            &row.entry.event.transition,
            RunTransition::AdmitDeliveryInput { delivery, .. } if delivery == head
        )
    });
    admission.is_some_and(|admission| {
        rows.iter().any(|row| {
            matches!(
                &row.entry.event.transition,
                RunTransition::ConfirmDeliveryNoInput { delivery, admission_event_id: Some(id), .. }
                    if delivery == head && id == &admission.entry.event_id
            )
        })
    })
}
