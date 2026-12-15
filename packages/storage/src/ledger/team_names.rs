use azami_formation::TeamName;

use super::*;

/// Immutable target and original intent for a Team rename.
pub struct TeamRename<'a> {
    pub run: &'a RunId,
    pub command_id: &'a str,
    pub occurred_at: i64,
    pub name: &'a TeamName,
    pub actor: &'a SeatingActor,
    pub member: Option<(&'a SeatBinding, &'a str)>,
}

fn projection(rows: &[LedgerEvent]) -> Result<Run, LedgerError> {
    let history: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
    Run::replay(&history).map_err(|_| LedgerError::InvalidEvent)
}

fn placement<'a>(
    current: &Run,
    rows: &'a [LedgerEvent],
    actor: &SeatingActor,
    binding: &SeatBinding,
) -> Result<&'a str, LedgerError> {
    if let SeatingActor::Member { member, .. } = actor
        && current.can_manage_seating(actor)
        && current.seat_binding(member) == Some(binding)
    {
        return member_entry::placement_event_id(rows, member)
            .ok_or(LedgerError::SeatBindingChanged);
    }
    Err(LedgerError::SeatBindingChanged)
}

impl Storage {
    /// Read an active Team's full history in the authenticated Operator's namespace.
    ///
    /// # Errors
    /// Returns a ledger read or decoding failure.
    pub async fn read_operator_team_by_name(
        &self,
        operator: &str,
        name: &TeamName,
    ) -> Result<Vec<LedgerEvent>, LedgerError> {
        const SQL: &str = "SELECT sequence, event_id, run_id, assignment_id, event_type,
            schema_version, occurred_at, source_at, actor_member_id, actor_role_id,
            actor_session_id, node_id, command_id, causation_id, transition, actor_kind,
            actor_operator_id FROM azami_ledger_events
            WHERE run_id = (SELECT run_id FROM azami_active_team_names
                            WHERE operator_id = $1 AND name = $2)
            ORDER BY sequence";
        let mut tx = self.begin_ledger_read().await?;
        let rows = match tx.connection() {
            LedgerConnection::Sqlite(connection) => {
                sqlx::query_as(SQL)
                    .bind(operator)
                    .bind(name.as_str())
                    .fetch_all(connection)
                    .await
            }
            LedgerConnection::Postgres(connection) => {
                sqlx::query_as(SQL)
                    .bind(operator)
                    .bind(name.as_str())
                    .fetch_all(connection)
                    .await
            }
        }
        .map_err(|_| LedgerError::Read)
        .and_then(decode_history);
        tx.finish(rows).await
    }

    /// Capture the ledger Event that placed the authenticated coordinator.
    ///
    /// # Errors
    /// Returns a ledger read failure or denies a stale or ineligible seat.
    pub async fn team_rename_placement(
        &self,
        run: &RunId,
        actor: &SeatingActor,
        binding: &SeatBinding,
    ) -> Result<String, LedgerError> {
        let rows = self.read_run_events(run).await?;
        if rows.is_empty() {
            return Err(LedgerError::SeatBindingChanged);
        }
        placement(&projection(&rows)?, &rows, actor, binding).map(str::to_owned)
    }

    /// Rename an owned Team under the writer fence, or return its recorded result.
    ///
    /// # Errors
    /// Returns an authorization, command conflict, name conflict, or storage failure.
    pub async fn rename_team(
        &self,
        request: TeamRename<'_>,
        confirm_live: impl Fn() -> Result<(), LedgerError> + Send,
    ) -> Result<TeamName, LedgerError> {
        if request.command_id.trim().is_empty() {
            return Err(LedgerError::InvalidCommand);
        }
        let mut tx = self.begin_ledger_write().await?;
        let outcome = async {
            let rows = read_run_events_through(tx.connection(), request.run, i64::MAX).await?;
            if rows.is_empty() {
                return Err(LedgerError::RunActorRequired);
            }
            let current = projection(&rows)?;
            let owner = current.operator_id().ok_or(LedgerError::RunActorRequired)?;
            let placement_event_id = match (request.actor, request.member) {
                (SeatingActor::Operator { operator_id }, None) if operator_id == owner => None,
                (SeatingActor::Member { .. }, Some((binding, expected))) => {
                    if placement(&current, &rows, request.actor, binding)? != expected {
                        return Err(LedgerError::SeatBindingChanged);
                    }
                    Some(expected)
                }
                _ => return Err(LedgerError::RunActorRequired),
            };
            confirm_live()?;
            if let Some(range) = recorded_range(tx.connection(), request.command_id).await? {
                if range.run_id != request.run.0 || range.first_sequence != range.last_sequence {
                    return Err(LedgerError::CommandConflict);
                }
                let recorded = rows
                    .iter()
                    .find(|row| row.sequence == range.first_sequence)
                    .ok_or(LedgerError::InvalidEvent)?;
                let RunTransition::TeamRenamed {
                    name,
                    placement_event_id: prior_placement,
                    ..
                } = &recorded.entry.event.transition
                else {
                    return Err(LedgerError::CommandConflict);
                };
                if !same_seating_actor(recorded.seating_actor.as_ref(), Some(request.actor))
                    || recorded.entry.command_id.as_deref() != Some(request.command_id)
                {
                    return Err(LedgerError::CommandConflict);
                }
                if prior_placement.as_deref() != placement_event_id {
                    return Err(LedgerError::SeatBindingChanged);
                }
                if name != request.name {
                    return Err(LedgerError::CommandConflict);
                }
                confirm_live()?;
                return Ok((name.clone(), false));
            }
            if current.is_ended() {
                return Err(LedgerError::RunEnded);
            }
            let previous = current.name().ok_or(LedgerError::InvalidEvent)?;
            if previous == request.name {
                return Err(LedgerError::TeamNameUnchanged);
            }
            let entry = NewLedgerEvent {
                event_id: format!("team-rename:{}", request.command_id),
                occurred_at: request.occurred_at,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: Some(request.command_id.to_owned()),
                causation_id: None,
                event: RunEvent {
                    run: request.run.clone(),
                    transition: RunTransition::TeamRenamed {
                        operator_id: owner.to_owned(),
                        previous: previous.clone(),
                        name: request.name.clone(),
                        placement_event_id: placement_event_id.map(str::to_owned),
                    },
                },
            };
            let (kind, _) = transition_fields(&entry.event.transition);
            require_active(&mut tx, kind, SCHEMA_VERSION).await?;
            let sequence = append(tx.connection(), &entry, Some(request.actor), None, None).await?;
            record_command_range(
                tx.connection(),
                request.command_id,
                request.run,
                &[sequence],
            )
            .await?;
            confirm_live()?;
            Ok((request.name.clone(), true))
        }
        .await;
        match outcome {
            Ok((name, true)) => {
                tx.0.complete(true)
                    .await
                    .map_err(|_| LedgerError::CommitUnknown)?;
                Ok(name)
            }
            other => tx.finish(other.map(|(name, _)| name)).await,
        }
    }
}

#[cfg(test)]
pub(super) async fn team_name_storage_contract(
    storage: &Storage,
    start: &azami_formation::RunStart,
) {
    let owner = SeatingActor::Operator {
        operator_id: "names-owner".into(),
    };
    let first = RunId("run:names-first".into());
    let second = RunId("run:names-second".into());
    let old_name = TeamName::parse("team-reviews").unwrap();
    let new_name = TeamName::parse("team-releases").unwrap();
    let entry = |run: &RunId, command: &str, transition| NewLedgerEvent {
        event_id: command.into(),
        occurred_at: 1,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(command.into()),
        causation_id: None,
        event: RunEvent {
            run: run.clone(),
            transition,
        },
    };
    let _reader = storage.register_ledger_reader().await.unwrap();
    let start_team = |run: &RunId, command: &str| {
        [
            entry(
                run,
                command,
                RunTransition::StartWithSeating {
                    name: Some(old_name.clone()),
                    start: start.clone(),
                    operator_id: "names-owner".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: 1,
                },
            ),
            {
                let mut seat = entry(
                    run,
                    command,
                    RunTransition::ChangeSeat(SeatingChange::Add {
                        role: start.definition.coordinator.clone(),
                        member: MemberId("names-lead".into()),
                        binding: SeatBinding {
                            node_id: "names-node".into(),
                            pane_id: command.into(),
                            session_id: command.into(),
                        },
                    }),
                );
                seat.event_id = format!("{command}-seat");
                seat
            },
        ]
    };
    let a = start_team(&first, "start-names-first");
    let b = start_team(&second, "start-names-second");
    let create = storage
        .append_seating_command(&a, &owner, None, |_| true)
        .await
        .unwrap();
    assert_eq!(create.projection.name(), Some(&old_name));
    assert!(matches!(
        storage
            .append_seating_command(&b, &owner, None, |_| true)
            .await,
        Err(LedgerError::TeamNameConflict)
    ));
    assert!(storage.read_run_events(&second).await.unwrap().is_empty());
    assert!(
        storage
            .read_operator_team_by_name("foreign-owner", &old_name)
            .await
            .unwrap()
            .is_empty()
    );
    let selected = storage
        .read_operator_team_by_name("names-owner", &old_name)
        .await
        .unwrap();
    assert_eq!(projection(&selected).unwrap().id(), &first);

    let rename = || TeamRename {
        run: &first,
        command_id: "rename-names-first",
        occurred_at: 2,
        name: &new_name,
        actor: &owner,
        member: None,
    };
    assert_eq!(
        storage.rename_team(rename(), || Ok(())).await.unwrap(),
        new_name
    );
    assert_eq!(
        storage.rename_team(rename(), || Ok(())).await.unwrap(),
        new_name
    );
    assert_eq!(storage.read_run_events(&first).await.unwrap().len(), 3);
    storage
        .append_seating_command(&b, &owner, None, |_| true)
        .await
        .unwrap();
}
