//! Transaction preconditions and envelope checks for seating batches.

use serde::{Deserialize, Serialize};

use azami_formation::{Run, RunEvent, RunTransition, SeatBinding, SeatingActor};

use super::{LedgerError, LedgerEvent, LedgerWriteTx, NewLedgerEvent, read_run_events_through, v1};

pub(super) const INTENT_VERSION: i64 = 3;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct IntentPayload {
    facts: serde_json::Value,
    intent_sha256: String,
}

pub(super) fn encode_intent(facts: &str, digest: &[u8; 32]) -> Result<String, LedgerError> {
    let facts = serde_json::from_str(facts).map_err(|_| LedgerError::Write)?;
    serde_json::to_string(&IntentPayload {
        facts,
        intent_sha256: hex::encode(digest),
    })
    .map_err(|_| LedgerError::Write)
}

pub(super) fn decode_intent(payload: &str) -> Result<(RunTransition, [u8; 32]), LedgerError> {
    let payload: IntentPayload =
        serde_json::from_str(payload).map_err(|_| LedgerError::InvalidEvent)?;
    let mut digest = [0; 32];
    hex::decode_to_slice(payload.intent_sha256, &mut digest)
        .map_err(|_| LedgerError::InvalidEvent)?;
    let facts = serde_json::to_string(&payload.facts).map_err(|_| LedgerError::InvalidEvent)?;
    let transition = v1::decode(&facts).map_err(|_| LedgerError::InvalidEvent)?;
    if !matches!(transition, RunTransition::SeatingPlanApplied { .. }) {
        return Err(LedgerError::InvalidEvent);
    }
    Ok((transition, digest))
}

pub(super) fn is_seating_event(transition: &RunTransition) -> bool {
    matches!(
        transition,
        RunTransition::StartWithSeating { .. }
            | RunTransition::SeatingPlanApplied { .. }
            | RunTransition::ChangeSeat(_)
            | RunTransition::SeatingHandover { .. }
    )
}

pub(super) struct SeatingPreconditions<'a> {
    pub(super) actor: &'a SeatingActor,
    pub(super) intent_digest: Option<[u8; 32]>,
    pub(super) expected_revision: Option<&'a [usize]>,
    pub(super) binding_is_current: Box<dyn FnMut(&SeatBinding) -> bool + Send + 'a>,
}

pub(super) async fn validate_seating(
    transaction: &mut LedgerWriteTx,
    entries: &[NewLedgerEvent],
    history: &[RunEvent],
    mut preconditions: SeatingPreconditions<'_>,
) -> Result<(), LedgerError> {
    match &entries[0].event.transition {
        RunTransition::StartWithSeating {
            start,
            operator_id,
            source_run,
            seats,
            ..
        } if preconditions.expected_revision.is_none()
            && history.is_empty()
            && seats.checked_add(1) == Some(entries.len()) =>
        {
            let authorized = match (preconditions.actor, source_run) {
                (
                    SeatingActor::Operator {
                        operator_id: authenticated,
                    },
                    None,
                ) => operator_id == authenticated && !authenticated.is_empty(),
                (SeatingActor::Member { .. }, Some(source)) => {
                    let source_history: Vec<_> =
                        read_run_events_through(transaction.connection(), source, i64::MAX)
                            .await?
                            .into_iter()
                            .map(|row| row.entry.event)
                            .collect();
                    Run::replay(&source_history).is_ok_and(|run| {
                        run.operator_id() == Some(operator_id)
                            && run.start_facts().definition.id == start.definition.id
                            && run.can_manage_seating(preconditions.actor)
                    })
                }
                _ => false,
            };
            if !authorized {
                return Err(LedgerError::RunActorRequired);
            }
        }
        RunTransition::SeatingPlanApplied { entries: count }
            if count.checked_add(1) == Some(entries.len()) =>
        {
            let run = Run::replay(history).map_err(|_| LedgerError::InvalidEvent)?;
            if !run.can_manage_seating(preconditions.actor) {
                return Err(LedgerError::RunActorRequired);
            }
            let changes = entries[1..]
                .iter()
                .filter_map(|entry| match &entry.event.transition {
                    RunTransition::ChangeSeat(change) => Some(change.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let current_revision = run.seating_revision(&changes);
            if preconditions.expected_revision != Some(current_revision.as_slice()) {
                return Err(LedgerError::SeatingPlanStale { current_revision });
            }
        }
        _ => return Err(LedgerError::InvalidCommand),
    }
    for entry in entries {
        if let RunTransition::ChangeSeat(change) = &entry.event.transition
            && let Some(binding) = change.target_binding()
            && !(preconditions.binding_is_current)(binding)
        {
            return Err(LedgerError::TargetSessionIneligible);
        }
    }
    Ok(())
}

pub(super) fn same_seating_actor(
    recorded: Option<&SeatingActor>,
    requested: Option<&SeatingActor>,
) -> bool {
    match (recorded, requested) {
        (
            Some(SeatingActor::Member { member, role, .. }),
            Some(SeatingActor::Member {
                member: other_member,
                role: other_role,
                ..
            }),
        ) => member == other_member && role == other_role,
        _ => recorded == requested,
    }
}

pub(super) fn validate_seating_envelopes(events: &[LedgerEvent]) -> Result<(), LedgerError> {
    let mut remaining = events;
    while let Some((first, rest)) = remaining.split_first() {
        let count = match &first.entry.event.transition {
            RunTransition::StartWithSeating { seats, .. } => *seats,
            RunTransition::SeatingPlanApplied { entries } => *entries,
            RunTransition::ChangeSeat(_) | RunTransition::SeatingHandover { .. } => {
                return Err(LedgerError::InvalidEvent);
            }
            _ => {
                remaining = rest;
                continue;
            }
        };
        let batch = rest.get(..count).ok_or(LedgerError::InvalidEvent)?;
        if first.entry.command_id.is_none()
            || batch.iter().any(|event| {
                !matches!(
                    event.entry.event.transition,
                    RunTransition::ChangeSeat(_) | RunTransition::SeatingHandover { .. }
                ) || event.entry.command_id != first.entry.command_id
                    || event.seating_actor != first.seating_actor
            })
        {
            return Err(LedgerError::InvalidEvent);
        }
        remaining = &rest[count..];
    }
    Ok(())
}

// Replay validates a batch in request order before the writer calls this.
pub(super) fn in_formation_order<'a>(
    entries: &'a [NewLedgerEvent],
    run: &Run,
) -> Vec<&'a NewLedgerEvent> {
    let roles = &run.start_facts().definition.roles;
    let mut groups = Vec::new();
    let mut first = 1;
    while first < entries.len() {
        let end = entries[first + 1..]
            .iter()
            .position(|entry| matches!(entry.event.transition, RunTransition::ChangeSeat(_)))
            .map_or(entries.len(), |offset| first + 1 + offset);
        let RunTransition::ChangeSeat(change) = &entries[first].event.transition else {
            unreachable!("validated seating batch");
        };
        let order = roles
            .iter()
            .position(|role| &role.id == change.ordering_role())
            .expect("validated seating Role");
        groups.push((order, &entries[first..end]));
        first = end;
    }
    groups.sort_by_key(|(order, _)| *order);
    std::iter::once(&entries[0])
        .chain(groups.into_iter().flat_map(|(_, entries)| entries))
        .collect()
}
