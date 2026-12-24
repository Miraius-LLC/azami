//! Transaction preconditions and envelope checks for seating batches.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use azami_formation::{
    Run, RunTransition, SeatBinding, SeatingActor, SeatingChange, SeatingError, SeatingPlanError,
    is_reserved_member_id,
};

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
            | RunTransition::RolesAdded { .. }
            | RunTransition::SeatingPlanApplied { .. }
            | RunTransition::ChangeSeat(_)
            | RunTransition::SeatingHandover { .. }
    )
}

/// The final check for a new owned seating command, run with the Ledger writer held.
pub type SeatingCommitCheck<'a> = std::pin::Pin<
    Box<
        dyn std::future::Future<Output = Result<Vec<tokio::sync::OwnedMutexGuard<()>>, LedgerError>>
            + Send
            + 'a,
    >,
>;

/// A current window observed at the selected pane.
#[derive(Clone)]
pub struct ObservedSeatingWindow {
    pub id: String,
    /// Only unique windows can identify a placement again without its pane.
    pub unique: bool,
}

/// Validate the observed binding and return its current window, if known.
pub type SeatingBindingCheck<'a> =
    Box<dyn FnMut(&SeatBinding) -> Result<Option<ObservedSeatingWindow>, LedgerError> + Send + 'a>;

/// Initial binding validation and an optional final check for owned targets.
pub struct SeatingAdmission<'a> {
    /// The prepared source to revalidate inside the same writer.
    pub member: Option<super::MemberWriteAdmission<'a>>,
    /// The Worker credential that issued the Member bearer for a derived Team.
    pub derived_team_credential: Option<(&'a str, &'a [u8; 32])>,
    pub binding_window: SeatingBindingCheck<'a>,
    pub confirm_commit: Option<SeatingCommitCheck<'a>>,
}

impl<'a> SeatingAdmission<'a> {
    /// Use the ordinary binding check for a seating command with no owned targets.
    pub fn new(mut check: impl FnMut(&SeatBinding) -> bool + Send + 'a) -> Self {
        Self {
            member: None,
            derived_team_credential: None,
            binding_window: Box::new(move |binding| {
                check(binding)
                    .then_some(None)
                    .ok_or(LedgerError::TargetSessionIneligible)
            }),
            confirm_commit: None,
        }
    }
}

pub(super) struct SeatingPreconditions<'a> {
    pub(super) actor: &'a SeatingActor,
    pub(super) intent_digest: Option<[u8; 32]>,
    pub(super) expected_revision: Option<&'a [usize]>,
    pub(super) notice: Option<&'a super::FormationNotice>,
    pub(super) derived_team_credential: Option<(&'a str, &'a [u8; 32])>,
    pub(super) binding_window: SeatingBindingCheck<'a>,
}

pub(super) async fn validate_seating(
    transaction: &mut LedgerWriteTx,
    entries: &[NewLedgerEvent],
    current: Option<&Run>,
    mut preconditions: SeatingPreconditions<'_>,
) -> Result<HashMap<String, String>, LedgerError> {
    match &entries[0].event.transition {
        RunTransition::StartWithSeating {
            start,
            operator_id,
            source_run,
            seats,
            ..
        } if preconditions.expected_revision.is_none()
            && current.is_none()
            && seats.checked_add(1) == Some(entries.len()) =>
        {
            let authorized = match (preconditions.actor, source_run) {
                (
                    SeatingActor::Operator {
                        operator_id: authenticated,
                    },
                    None,
                ) => {
                    operator_id == authenticated
                        && !authenticated.is_empty()
                        && start.enrolled_create.is_none()
                }
                (SeatingActor::EnrolledWorker { node_id }, None) => {
                    operator_id == "operator"
                        && start.enrolled_create.as_ref().is_some_and(|source| {
                            &source.node_id == node_id && !source.pane_id.is_empty()
                        })
                }
                (SeatingActor::Member { member, .. }, Some(source)) => {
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
                            && start.enrolled_create.as_ref().is_none_or(|creator| {
                                run.seat_binding(member).is_some_and(|binding| {
                                    creator.node_id == binding.node_id
                                        && creator.pane_id == binding.pane_id
                                }) && entries[0].node_id.as_ref() == Some(&creator.node_id)
                            })
                    })
                }
                _ => false,
            };
            if !authorized {
                return Err(LedgerError::RunActorRequired);
            }
        }
        RunTransition::RolesAdded {
            roles,
            actor_binding,
            ..
        } => {
            let run = current.ok_or(LedgerError::InvalidEvent)?;
            super::check_current_role_actor(run, preconditions.actor, actor_binding.as_ref())?;
            let count = roles.len();
            let [_, header, seats @ ..] = entries else {
                return Err(LedgerError::InvalidCommand);
            };
            if count == 0
                || seats.len() != count
                || !matches!(header.event.transition, RunTransition::SeatingPlanApplied { entries } if entries == count)
            {
                return Err(LedgerError::InvalidCommand);
            }
            let mut panes = std::collections::HashSet::new();
            for (index, (id, seat)) in roles.iter().zip(seats).enumerate() {
                let RunTransition::ChangeSeat(SeatingChange::Add { role, binding, .. }) =
                    &seat.event.transition
                else {
                    return Err(LedgerError::InvalidCommand);
                };
                if role != id {
                    return Err(LedgerError::InvalidCommand);
                }
                if run.effective_roles().any(|existing| existing.id == *id)
                    || !panes.insert((&binding.node_id, &binding.pane_id))
                {
                    return Err(LedgerError::InvalidSeatingPlan(SeatingPlanError {
                        entry: Some(index),
                        role: Some(id.clone()),
                        task: None,
                        blocking_delivery: None,
                        reason: SeatingError::Conflict,
                    }));
                }
            }
        }
        RunTransition::SeatingPlanApplied { entries: count }
            if count.checked_add(1) == Some(entries.len()) =>
        {
            let run = current.ok_or(LedgerError::InvalidEvent)?;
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
            // Additions are validated against current Role and target availability
            // in this writer. A withdrawal also depends on the reviewed plan.
            if changes
                .iter()
                .any(|change| !matches!(change, SeatingChange::Add { .. }))
            {
                let current_revision = run.seating_revision(&changes);
                if preconditions.expected_revision != Some(current_revision.as_slice()) {
                    return Err(LedgerError::SeatingPlanStale { current_revision });
                }
            }
        }
        _ => return Err(LedgerError::InvalidCommand),
    }
    // This is a new-write precondition. Recorded seats and exact retries
    // retain their original IDs, including when moving or vacating them.
    if entries.iter().any(|entry| match &entry.event.transition {
        RunTransition::ChangeSeat(
            SeatingChange::Add { member, .. }
            | SeatingChange::Transfer {
                successor: member, ..
            },
        ) => is_reserved_member_id(&member.0),
        _ => false,
    }) {
        return Err(LedgerError::ReservedMemberId);
    }
    let removed: HashSet<_> = entries
        .iter()
        .filter_map(|entry| match &entry.event.transition {
            RunTransition::ChangeSeat(
                SeatingChange::Vacate { member, .. }
                | SeatingChange::Transfer {
                    outgoing: member, ..
                },
            ) => Some(member.0.as_str()),
            _ => None,
        })
        .collect();
    let mut seating_windows = HashMap::new();
    let mut occupied = None;
    for entry in entries {
        let RunTransition::ChangeSeat(change) = &entry.event.transition else {
            continue;
        };
        let Some((_, member, binding)) = change.placement() else {
            continue;
        };
        let observed = (preconditions.binding_window)(binding)?;
        if !matches!(
            change,
            SeatingChange::Add { .. } | SeatingChange::Reseat { .. }
        ) {
            continue;
        }
        if let Some(run) = current
            && occupied.is_none()
            && (observed.is_some() || matches!(change, SeatingChange::Reseat { .. }))
        {
            occupied = Some(
                super::enrolled_seats::current_team_seats(&mut transaction.0, run.id()).await?,
            );
        }
        let seats = occupied.as_deref().unwrap_or_default();
        if let (SeatingChange::Add { .. }, Some(run), Some(window)) = (change, current, &observed)
            && let Some(seat) = seats.iter().find(|seat| {
                seat.member_id != member.0
                    && !removed.contains(seat.member_id.as_str())
                    && seat.node_id == binding.node_id
                    && seat.pane_id == binding.pane_id
                    && seat.window_id.as_deref() == Some(window.id.as_str())
            })
        {
            return Err(LedgerError::SeatingWindowOccupied {
                member: seat.member_id.clone(),
                team: run.id().clone(),
            });
        }
        // A Role move leaves the binding intact. Carry its durable window across
        // the projection update. A newly verified window can fill a missing one.
        let previous = if matches!(change, SeatingChange::Reseat { .. }) {
            seats
                .iter()
                .find(|seat| {
                    seat.member_id == member.0
                        && seat.node_id == binding.node_id
                        && seat.pane_id == binding.pane_id
                        && seat.session_id == binding.session_id
                })
                .and_then(|seat| seat.window_id.clone())
        } else {
            None
        };
        if !binding.awaiting_session()
            && let Some(window) = previous.or_else(|| {
                observed
                    .filter(|window| window.unique)
                    .map(|window| window.id)
            })
        {
            seating_windows.insert(entry.event_id.clone(), window);
        }
    }
    Ok(seating_windows)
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
        if let RunTransition::RolesAdded { roles, .. } = &first.entry.event.transition {
            let (header, rest) = rest.split_first().ok_or(LedgerError::InvalidEvent)?;
            let count = roles.len();
            let Some(batch) = rest.get(..count) else {
                return Err(LedgerError::InvalidEvent);
            };
            if first.entry.command_id.is_none()
                || !matches!(header.entry.event.transition, RunTransition::SeatingPlanApplied { entries } if entries == count)
                || std::iter::once(header).chain(batch).any(|row| row.entry.command_id != first.entry.command_id || row.seating_actor != first.seating_actor)
                || roles.iter().zip(batch).any(|(id, row)| !matches!(&row.entry.event.transition, RunTransition::ChangeSeat(azami_formation::SeatingChange::Add { role, .. }) if id == role)) {
                return Err(LedgerError::InvalidEvent);
            }
            remaining = &rest[count..];
            continue;
        }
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
    let roles: Vec<_> = run.effective_roles().collect();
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
