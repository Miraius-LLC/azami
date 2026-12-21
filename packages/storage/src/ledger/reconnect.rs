//! Explicit same-pane recovery authorized by the current enrolled Worker.

use std::collections::{BTreeMap, BTreeSet};

use super::{rebind::append_rebind, *};
use crate::MemberRebind;
use azami_formation::TeamName;

/// The UUID recorded in a native Claude binding or a legacy provider binding.
pub fn claude_binding_uuid(binding: &str) -> Option<String> {
    let uuid = if let Some(native) = binding.strip_prefix("claude:tty:") {
        let mut fields = native.split(':');
        fields.next()?.parse::<std::num::NonZeroU32>().ok()?;
        fields.next()?.parse::<std::num::NonZeroU64>().ok()?;
        let uuid = fields.next()?;
        if fields.next().is_some() {
            return None;
        }
        uuid.to_owned()
    } else {
        let [provider, agent, uuid] = serde_json::from_str::<[String; 3]>(binding).ok()?;
        if provider != "herdr:claude" || agent != "claude" {
            return None;
        }
        uuid
    };
    is_claude_uuid(&uuid).then_some(uuid)
}

pub(super) fn is_claude_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, value)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                value == b'-'
            } else {
                value.is_ascii_hexdigit()
            }
        })
}

pub fn source_uuid(source: &str) -> Option<String> {
    if is_claude_uuid(source) {
        Some(source.to_owned())
    } else {
        claude_binding_uuid(source)
    }
}

fn matches_source(source: &str, binding: &str) -> bool {
    match source_uuid(source) {
        Some(uuid) => claude_binding_uuid(binding).as_ref() == Some(&uuid),
        None => source == binding,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_uuid_matches_both_recorded_forms_and_only_the_exact_conversation() {
        let uuid = "c7a08a8d-7489-4367-b615-57380a386f5a";
        assert!(matches_source(uuid, &format!("claude:tty:42:1000:{uuid}")));
        assert!(matches_source(
            uuid,
            &serde_json::json!(["herdr:claude", "claude", uuid]).to_string()
        ));
        assert!(!matches_source(uuid, uuid));
        assert!(!matches_source(uuid, &format!("claude:tty:0:1000:{uuid}")));
        assert!(!matches_source(
            uuid,
            &format!("claude:tty:42:1000:{uuid}:extra")
        ));
        assert!(!matches_source(
            uuid,
            &serde_json::json!(["herdr:codex", "codex", uuid]).to_string()
        ));
        assert!(!matches_source(
            uuid,
            "claude:tty:42:1000:e167dc6e-e24b-4eef-ada8-b2d26d78e56e"
        ));
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SourceState {
    Ended,
    SameConversation,
    DifferentHerdr,
    Unknown,
    Alive,
}

pub struct ReconnectWrite<'a> {
    pub command: &'a str,
    pub team: Option<&'a RunId>,
    pub destination: &'a SeatBinding,
    pub revision: &'a str,
    pub sources: &'a BTreeMap<String, SourceState>,
    pub allow_replaced_window: bool,
    pub occurred_at: i64,
}

#[derive(Debug, Eq, PartialEq)]
pub enum ReconnectOutcome {
    Moved { team: RunId, member: MemberId },
    Ambiguous(Vec<RunId>),
    NoPlacement,
    MissingHistory,
    Source(SourceState),
}

async fn reconnect_candidates(
    tx: &mut LedgerTransaction,
    node: &str,
    source: &str,
    team: Option<&RunId>,
    same_pane: Option<&SeatBinding>,
    team_name: Option<&TeamName>,
) -> Result<Vec<enrolled_seats::CurrentSeat>, LedgerError> {
    let uuid = source_uuid(source);
    let mut seats =
        enrolled_seats::reconnect_source_seats(tx, node, source, team, same_pane, uuid.as_deref())
            .await?;
    seats.retain(|seat| {
        (if same_pane.is_some() {
            claude_binding_uuid(&seat.session_id).is_some()
        } else {
            matches_source(source, &seat.session_id)
        }) && team_name.is_none_or(|name| seat.team_name.as_deref() == Some(name.as_str()))
    });
    Ok(seats)
}

impl Storage {
    /// Check whether a Task list has matching seats only at a different known window.
    pub async fn task_list_has_only_old_windows(
        &self,
        credential: (&str, &[u8; 32]),
        binding: &SeatBinding,
        team: Option<&RunId>,
        team_name: Option<&TeamName>,
    ) -> Result<bool, LedgerError> {
        let Some(window) = &binding.window_id else {
            return Ok(false);
        };
        let mut tx = self.begin_ledger_read().await?;
        let found = async {
            authenticate(&mut tx.0, credential, binding).await?;
            let seats = enrolled_seats::current_seats_at(&mut tx.0, binding).await?;
            let mut eligible = seats
                .iter()
                .filter(|seat| {
                    team.is_none_or(|team| team.0 == seat.team_id)
                        && team_name
                            .is_none_or(|name| seat.team_name.as_deref() == Some(name.as_str()))
                })
                .peekable();
            Ok(eligible.peek().is_some()
                && eligible.all(|seat| seat.window_id.as_ref().is_some_and(|old| old != window)))
        }
        .await;
        tx.finish(found).await
    }

    /// Read candidate seats without creating a placement or a command.
    pub async fn preview_reconnect_window(
        &self,
        credential: (&str, &[u8; 32]),
        node: &str,
        session: &str,
        team: Option<&RunId>,
        same_pane: Option<&SeatBinding>,
        team_name: Option<&TeamName>,
    ) -> Result<Vec<(RunId, MemberId, String)>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let found = async {
            crate::workers::require_worker_on_connection(
                tx.0.connection(),
                node,
                credential.0,
                credential.1,
            )
            .await?;
            reconnect_candidates(&mut tx.0, node, session, team, same_pane, team_name).await
        }
        .await;
        tx.finish(found).await.map(|seats| {
            seats
                .into_iter()
                .filter_map(|seat| {
                    Some((
                        RunId(seat.team_id),
                        MemberId(seat.member_id),
                        seat.window_id?,
                    ))
                })
                .collect()
        })
    }

    /// Restore one stale placement after the Worker proves same-pane recovery.
    pub async fn reconnect_member<G: Send + 'static>(
        &self,
        credential: (&str, &[u8; 32]),
        request: ReconnectWrite<'_>,
        confirm: impl AsyncFnOnce(Option<String>) -> (G, Result<(), LedgerError>),
    ) -> Result<ReconnectOutcome, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            authenticate(&mut tx.0, credential, request.destination).await?;
            if recorded_range(tx.connection(), request.command)
                .await?
                .is_some()
            {
                return Err(LedgerError::CommandConflict);
            }
            let mut eligible = Vec::new();
            let continuity = request.sources.iter().find_map(|(session, state)| {
                (*state == SourceState::SameConversation).then_some(session)
            });
            if let Some(session) = continuity {
                let window = request.destination.window_id.as_deref();
                if request.sources.len() != 1 || window.is_none() {
                    return Err(LedgerError::TargetSessionIneligible);
                }
                for seat in reconnect_candidates(
                    &mut tx.0,
                    &request.destination.node_id,
                    session,
                    request.team,
                    request.allow_replaced_window.then_some(request.destination),
                    None,
                )
                .await?
                {
                    if seat.window_id.as_deref() != window {
                        eligible.push((
                            RunId(seat.team_id),
                            MemberId(seat.member_id),
                            seat.placement_event_id,
                            seat.window_id,
                        ));
                    }
                }
            }

            let mut blocked = None;
            let mut missing = false;
            let inspect = |rows: &mut Vec<LedgerEvent>| {
                let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
                let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
                if run.is_ended() {
                    return Ok(());
                }
                for role in run.effective_roles() {
                    let Some(member) = run.occupant(&role.id) else {
                        continue;
                    };
                    let Some(source) = run.seat_binding(member) else {
                        continue;
                    };
                    if source.node_id != request.destination.node_id
                        || source.pane_id != request.destination.pane_id
                        || source.session_id == request.destination.session_id
                    {
                        continue;
                    }
                    match request.sources.get(&source.session_id) {
                        Some(SourceState::Ended) => eligible.push((
                            run.id().clone(),
                            member.clone(),
                            member_entry::placement_event_id(rows, member)
                                .ok_or(LedgerError::InvalidEvent)?
                                .to_owned(),
                            None,
                        )),
                        Some(state) => blocked = blocked.max(Some(*state)),
                        None => missing = true,
                    }
                }
                Ok(())
            };
            if continuity.is_none() {
                visit_member_histories(
                    tx.connection(),
                    request.destination,
                    request.team,
                    None,
                    false,
                    inspect,
                )
                .await?;
            }
            let [(team, member, previous, old_window)] = eligible.as_slice() else {
                let outcome = if eligible.is_empty() {
                    blocked.map_or(
                        if missing {
                            ReconnectOutcome::MissingHistory
                        } else {
                            ReconnectOutcome::NoPlacement
                        },
                        ReconnectOutcome::Source,
                    )
                } else {
                    let teams = eligible
                        .into_iter()
                        .map(|(team, _, _, _)| team.0)
                        .collect::<BTreeSet<_>>();
                    ReconnectOutcome::Ambiguous(teams.into_iter().map(RunId).collect())
                };
                return Ok((Ok(outcome), None));
            };
            let rows = read_run_events_through(tx.connection(), team, i64::MAX).await?;
            let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
            let mut run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
            let old = run
                .seat_binding(member)
                .ok_or(LedgerError::SeatBindingChanged)?;
            if run.is_ended()
                || member_entry::placement_event_id(&rows, member) != Some(previous.as_str())
                || old.node_id != request.destination.node_id
                || if let Some(session) = continuity {
                    (if request.allow_replaced_window {
                        old.pane_id != request.destination.pane_id
                            || old.session_id == request.destination.session_id
                    } else {
                        !matches_source(session, &old.session_id)
                    }) || old
                        .window_id
                        .as_ref()
                        .is_some_and(|window| Some(window) != old_window.as_ref())
                } else {
                    old.pane_id != request.destination.pane_id
                        || request.sources.get(&old.session_id) != Some(&SourceState::Ended)
                }
            {
                return Err(LedgerError::SeatBindingChanged);
            }
            let entry = NewLedgerEvent {
                event_id: event_id(request.command),
                occurred_at: request.occurred_at,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(old.node_id.clone()),
                command_id: Some(request.command.into()),
                causation_id: Some(previous.clone()),
                event: RunEvent {
                    run: team.clone(),
                    transition: RunTransition::MemberRebound {
                        member: member.clone(),
                        previous_placement: previous.clone(),
                        coordinator_placement: run
                            .occupant(&run.start_facts().definition.coordinator)
                            .and_then(|coordinator| {
                                member_entry::placement_event_id(&rows, coordinator)
                            })
                            .unwrap_or_default()
                            .into(),
                        destination: request.destination.clone(),
                        binding_revision: request.revision.into(),
                    },
                },
            };
            append_rebind(
                &mut tx,
                &MemberRebind {
                    run: team,
                    member,
                    previous_placement: previous,
                    destination: request.destination,
                    binding_revision: request.revision,
                    command_id: request.command,
                    occurred_at: request.occurred_at,
                },
                entry,
                &SeatingActor::EnrolledWorker {
                    node_id: request.destination.node_id.clone(),
                },
                &mut run,
                &rows,
                (
                    rebind::RebindDelivery::Native,
                    true,
                    request.destination.window_id.as_deref(),
                ),
            )
            .await?;
            if continuity.is_some() {
                messages::direct::record_moved_message_notices(
                    &mut tx,
                    team,
                    Some(member),
                    request.destination.window_id.as_deref(),
                )
                .await?;
            }
            let (guard, checked) = confirm(old_window.clone()).await;
            Ok((
                checked.map(|()| ReconnectOutcome::Moved {
                    team: team.clone(),
                    member: member.clone(),
                }),
                Some(guard),
            ))
        }
        .await;
        let (outcome, guard) = result.unwrap_or_else(|error| (Err(error), None));
        let commit = outcome.is_ok() && guard.is_some();
        let completion = if let Some(guard) = guard {
            rebind::finish_observed(guard, tx.0.complete(commit))
                .await
                .unwrap_or(Err(LedgerError::Write))
        } else {
            tx.0.complete(false).await
        };
        if commit && completion.is_err() {
            return Err(LedgerError::CommitUnknown);
        }
        completion?;
        outcome
    }

    /// Look up only the reconnect whose recorded placement still belongs to this caller.
    pub async fn recorded_reconnect(
        &self,
        credential: (&str, &[u8; 32]),
        command: &str,
        destination: &SeatBinding,
    ) -> Result<Option<ReconnectOutcome>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            authenticate(&mut tx.0, credential, destination).await?;
            let range = match recorded_range(tx.0.connection(), command).await {
                Ok(Some(range)) => range,
                Ok(None) | Err(LedgerError::CommandConflict) => return Ok(None),
                Err(error) => return Err(error),
            };
            let team = RunId(range.run_id);
            let rows = read_run_events_through(tx.0.connection(), &team, i64::MAX).await?;
            let expected = event_id(command);
            let Some(recorded) = rows.iter().find(|row| {
                row.sequence == range.first_sequence
                    && row.entry.event_id == expected
                    && row.seating_actor.as_ref()
                        == Some(&SeatingActor::EnrolledWorker {
                            node_id: destination.node_id.clone(),
                        })
            }) else {
                return Ok(None);
            };
            let RunTransition::MemberRebound {
                member,
                destination: saved,
                ..
            } = &recorded.entry.event.transition
            else {
                return Ok(None);
            };
            if saved.node_id != destination.node_id
                || saved.pane_id != destination.pane_id
                || saved.session_id != destination.session_id
                || (saved.window_id.is_some() && saved.window_id != destination.window_id)
                || member_entry::placement_event_id(&rows, member) != Some(expected.as_str())
            {
                return Ok(None);
            }
            let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
            let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
            Ok(
                (!run.is_ended() && run.seat_binding(member) == Some(saved)).then(|| {
                    ReconnectOutcome::Moved {
                        team,
                        member: member.clone(),
                    }
                }),
            )
        }
        .await;
        tx.finish(result).await
    }
}

fn event_id(command: &str) -> String {
    format!("member-reconnect:{command}")
}

async fn authenticate(
    tx: &mut LedgerTransaction,
    (origin, digest): (&str, &[u8; 32]),
    destination: &SeatBinding,
) -> Result<(), LedgerError> {
    crate::workers::require_worker_on_connection(
        tx.connection(),
        &destination.node_id,
        origin,
        digest,
    )
    .await
}
