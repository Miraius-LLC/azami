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

pub(super) fn projection(rows: &[LedgerEvent]) -> Result<Run, LedgerError> {
    let history: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
    Run::replay(&history).map_err(|_| LedgerError::InvalidEvent)
}

#[cfg(any(test, feature = "test-fixtures"))]
#[derive(sqlx::FromRow)]
struct NamedEventRow {
    #[sqlx(flatten)]
    event: EventRow,
    allocation_event_id: String,
}

#[cfg(any(test, feature = "test-fixtures"))]
pub(super) async fn active_team_by_name(
    connection: LedgerConnection<'_>,
    operator: &str,
    name: &TeamName,
) -> Result<Option<(String, Vec<LedgerEvent>)>, LedgerError> {
    const SQL: &str = "SELECT e.sequence, e.event_id, e.run_id, e.assignment_id, e.event_type,
        e.schema_version, e.occurred_at, e.source_at, e.actor_member_id, e.actor_role_id,
        e.actor_session_id, e.node_id, e.command_id, e.causation_id, e.transition, e.actor_kind,
        e.actor_operator_id, n.allocation_event_id
        FROM azami_active_team_names n JOIN azami_ledger_events e ON e.run_id = n.run_id
        WHERE n.operator_id = $1 AND n.name = $2 ORDER BY e.sequence";
    let rows: Vec<NamedEventRow> = match connection {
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
    .map_err(|_| LedgerError::Read)?;
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    let allocation = first.allocation_event_id.clone();
    let history = decode_history(rows.into_iter().map(|row| row.event).collect())?;
    Ok(Some((allocation, history)))
}

fn placement<'a>(
    current: &Run,
    rows: HistoryEvents<'a>,
    actor: &SeatingActor,
    binding: &SeatBinding,
) -> Result<&'a str, LedgerError> {
    if let SeatingActor::Member { member, .. } = actor
        && current.can_manage_seating(actor)
        && current.seat_binding(member) == Some(binding)
    {
        return member_entry::placement_event_id_in(rows, member)
            .ok_or(LedgerError::SeatBindingChanged);
    }
    Err(LedgerError::SeatBindingChanged)
}

impl Storage {
    /// Read an active Team's full history in the authenticated Operator's namespace.
    ///
    /// # Errors
    /// Returns a ledger read or decoding failure.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub async fn read_operator_team_by_name(
        &self,
        operator: &str,
        name: &TeamName,
    ) -> Result<Vec<LedgerEvent>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let rows = active_team_by_name(tx.connection(), operator, name)
            .await
            .map(|team| team.map_or_default(|(_, rows)| rows));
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
        placement(
            &projection(&rows)?,
            HistoryEvents::from_slice(&rows),
            actor,
            binding,
        )
        .map(str::to_owned)
    }

    /// Rename with the proof admitted under the Team name writer fence.
    ///
    /// # Errors
    /// Rejects invalid authority, occupied names, and failed writes.
    pub async fn rename_team_with_admission(
        &self,
        request: TeamRename<'_>,
        confirm_live: impl Fn() -> Result<(), LedgerError> + Send,
        admission: Option<MemberWriteAdmission<'_>>,
    ) -> Result<TeamName, LedgerError> {
        if request.command_id.trim().is_empty() {
            return Err(LedgerError::InvalidCommand);
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let confirm_live = || {
            confirm_live()?;
            if let Some(admission) = &admission {
                (admission.confirm_live)()?;
            }
            Ok(())
        };
        let outcome = async {
            if let Some(admission) = &admission {
                admit_member_write_in_transaction(&mut tx, admission).await?;
            }
            let history = tx.0.current_writer_history(request.run).await?;
            let rows = history.events();
            if rows.iter().next().is_none() {
                return Err(LedgerError::RunActorRequired);
            }
            let current = history.projection()?;
            let owner = current.operator_id().ok_or(LedgerError::RunActorRequired)?;
            let placement_event_id = match (request.actor, request.member) {
                (SeatingActor::Operator { operator_id }, None) if operator_id == owner => None,
                (SeatingActor::Member { .. }, Some((binding, expected))) => {
                    if placement(current, rows, request.actor, binding)? != expected {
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
            let previous = current.name();
            if previous == Some(request.name) {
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
                        previous: previous.cloned(),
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
                    start: Box::new(start.clone()),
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
                            window_id: None,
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
        .append_seating_with_notice(
            &a,
            &owner,
            None,
            None,
            crate::SeatingAdmission::new(|_| true),
            None,
        )
        .await
        .unwrap();
    assert_eq!(create.projection.name(), Some(&old_name));
    assert!(matches!(
        storage
            .append_seating_with_notice(
                &b,
                &owner,
                None,
                None,
                crate::SeatingAdmission::new(|_| true),
                None
            )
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

    let task = Task {
        id: TaskId("task:names-live".into()),
        member: MemberId("names-lead".into()),
        summary: "Keep the same work while changing the name".into(),
        touching: vec![],
        acceptance: vec!["Keep the original Delivery".into()],
    };
    let mut issue = entry(
        &first,
        "issue-names-task",
        RunTransition::IssueTask {
            by: task.member.clone(),
            task: task.clone(),
        },
    );
    issue.actor = LedgerActor {
        expected_placement_event: None,
        member: Some(task.member.clone()),
        role: Some(start.definition.coordinator.clone()),
        session_id: Some("start-names-first".into()),
    };
    let live = storage
        .append_task_fenced_delivery_ordered(
            &issue,
            create.projection.seat_binding(&task.member).unwrap(),
            crate::TaskOfferChecks::default(),
            |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
        )
        .await
        .unwrap();
    let original_history = storage.read_run_events(&first).await.unwrap();

    let rename = || TeamRename {
        run: &first,
        command_id: "rename-names-first",
        occurred_at: 2,
        name: &new_name,
        actor: &owner,
        member: None,
    };
    let mut warm = storage.begin_ledger_write().await.unwrap();
    warm.0.current_writer_history(&first).await.unwrap();
    warm.finish(Ok(())).await.unwrap();
    for _ in 0..2 {
        let (renamed, _, rows) = member_discovery_tests::counted_rows(
            storage.rename_team_with_admission(rename(), || Ok(()), None),
        )
        .await;
        assert_eq!(renamed.unwrap(), new_name);
        assert!(rows <= 1, "rename decoded {rows} history rows");
    }
    let renamed_history = storage.read_run_events(&first).await.unwrap();
    assert_eq!(renamed_history.len(), original_history.len() + 1);
    assert_eq!(
        &renamed_history[..original_history.len()],
        original_history.as_slice()
    );
    let renamed = projection(&renamed_history).unwrap();
    assert_eq!(renamed.task(&task.id), live.projection.task(&task.id));
    let delivery = DeliveryId("delivery:issue-names-task".into());
    assert_eq!(
        renamed.delivery_binding(&delivery),
        live.projection.delivery_binding(&delivery)
    );
    assert!(renamed.delivery_binding(&delivery).is_some());
    let rebuilt = storage.read_team_directory_snapshot().await.unwrap();
    assert!(
        rebuilt
            .iter()
            .any(|team| team.id() == &first && team.name() == Some(&new_name))
    );
    storage
        .append_seating_with_notice(
            &b,
            &owner,
            None,
            None,
            crate::SeatingAdmission::new(|_| true),
            None,
        )
        .await
        .unwrap();
}

#[cfg(test)]
pub(super) async fn team_name_conflicts_and_replay(
    storage: &Storage,
    start: &azami_formation::RunStart,
) {
    let _reader = storage.register_ledger_reader().await.unwrap();
    let owner = SeatingActor::Operator {
        operator_id: "names-race".into(),
    };
    let foreign = SeatingActor::Operator {
        operator_id: "names-foreign".into(),
    };
    let lead = MemberId("lead-names".into());
    let other = MemberId("worker-names".into());
    let lead_role = start.definition.coordinator.clone();
    let other_role = start
        .definition
        .roles
        .iter()
        .find(|role| role.id != lead_role)
        .unwrap()
        .id
        .clone();
    let binding = |pane: &str| SeatBinding {
        window_id: None,
        node_id: "names-node".into(),
        pane_id: pane.into(),
        session_id: format!("session-{pane}"),
    };
    let lead_binding = binding("left");
    let other_binding = binding("right");
    let name = |text| TeamName::parse(text).unwrap();
    let original = name("original");
    let second_name = name("second");
    let final_name = name("final");
    let replacement = name("replacement");
    let entry = |run: &RunId, command: &str, suffix: &str, transition| NewLedgerEvent {
        event_id: format!("{command}-{suffix}"),
        occurred_at: 10,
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
    let batch = |run: &RunId, id: &str, owner: &str, name: &TeamName| {
        [
            entry(
                run,
                id,
                "start",
                RunTransition::StartWithSeating {
                    start: Box::new(start.clone()),
                    operator_id: owner.into(),
                    communication_tag: None,
                    source_run: None,
                    seats: 2,
                    name: Some(name.clone()),
                },
            ),
            entry(
                run,
                id,
                "lead",
                RunTransition::ChangeSeat(SeatingChange::Add {
                    role: lead_role.clone(),
                    member: lead.clone(),
                    binding: lead_binding.clone(),
                }),
            ),
            entry(
                run,
                id,
                "worker",
                RunTransition::ChangeSeat(SeatingChange::Add {
                    role: other_role.clone(),
                    member: other.clone(),
                    binding: other_binding.clone(),
                }),
            ),
        ]
    };
    let a = RunId("run:names-race-a".into());
    let b = RunId("run:names-race-b".into());
    let cross = RunId("run:names-race-cross".into());
    let a_events = batch(&a, "create-race-a", "names-race", &original);
    let b_conflict = batch(&b, "create-race-b", "names-race", &original);
    let (left, right) = tokio::join!(
        storage.append_seating_with_notice(
            &a_events,
            &owner,
            None,
            None,
            crate::SeatingAdmission::new(|_| true),
            None
        ),
        storage.append_seating_with_notice(
            &b_conflict,
            &owner,
            None,
            None,
            crate::SeatingAdmission::new(|_| true),
            None
        ),
    );
    let (first, second, second_id) = match (left, right) {
        (Ok(_), Err(LedgerError::TeamNameConflict)) => (&a, &b, "create-race-b"),
        (Err(LedgerError::TeamNameConflict), Ok(_)) => (&b, &a, "create-race-a"),
        results => panic!("expected one Team to reserve the name: {results:?}"),
    };
    assert!(storage.read_run_events(second).await.unwrap().is_empty());
    storage
        .append_seating_with_notice(
            &batch(second, second_id, "names-race", &second_name),
            &owner,
            None,
            None,
            crate::SeatingAdmission::new(|_| true),
            None,
        )
        .await
        .unwrap();
    storage
        .append_seating_with_notice(
            &batch(&cross, "create-race-cross", "names-foreign", &original),
            &foreign,
            None,
            None,
            crate::SeatingAdmission::new(|_| true),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        projection(
            &storage
                .read_operator_team_by_name("names-foreign", &original)
                .await
                .unwrap()
        )
        .unwrap()
        .id(),
        &cross
    );

    let rename = |run, command_id, name| TeamRename {
        run,
        command_id,
        occurred_at: 11,
        name,
        actor: &owner,
        member: None,
    };
    let (left, right) = tokio::join!(
        storage.rename_team_with_admission(
            rename(first, "rename-race-first", &final_name),
            || Ok(()),
            None
        ),
        storage.rename_team_with_admission(
            rename(second, "rename-race-second", &final_name),
            || Ok(()),
            None
        ),
    );
    let (winner, loser, winning_id, losing_id) = match (left, right) {
        (Ok(_), Err(LedgerError::TeamNameConflict)) => {
            (first, second, "rename-race-first", "rename-race-second")
        }
        (Err(LedgerError::TeamNameConflict), Ok(_)) => {
            (second, first, "rename-race-second", "rename-race-first")
        }
        results => panic!("expected one Team rename to reserve the name: {results:?}"),
    };
    assert_eq!(storage.read_run_events(loser).await.unwrap().len(), 3);
    assert_eq!(
        storage
            .rename_team_with_admission(rename(loser, winning_id, &replacement), || Ok(()), None)
            .await,
        Err(LedgerError::CommandConflict)
    );

    let coordinator = SeatingActor::Member {
        member: lead.clone(),
        role: lead_role.clone(),
        session_id: lead_binding.session_id.clone(),
    };
    let original_placement = storage
        .team_rename_placement(winner, &coordinator, &lead_binding)
        .await
        .unwrap();
    let member_rename = |command_id, name, placement| TeamRename {
        run: winner,
        command_id,
        occurred_at: 12,
        name,
        actor: &coordinator,
        member: Some((&lead_binding, placement)),
    };
    assert_eq!(
        storage
            .rename_team_with_admission(
                member_rename("rename-by-member", &replacement, &original_placement),
                || Ok(()),
                None
            )
            .await
            .unwrap(),
        replacement
    );
    assert_eq!(
        storage
            .rename_team_with_admission(
                member_rename("rename-by-member", &replacement, &original_placement),
                || Ok(()),
                None
            )
            .await
            .unwrap(),
        replacement
    );

    let swaps = |back| {
        let (from, to) = if back {
            (&other_role, &lead_role)
        } else {
            (&lead_role, &other_role)
        };
        [
            SeatingChange::Reseat {
                source: from.clone(),
                destination: to.clone(),
                member: lead.clone(),
                binding: lead_binding.clone(),
            },
            SeatingChange::Reseat {
                source: to.clone(),
                destination: from.clone(),
                member: other.clone(),
                binding: other_binding.clone(),
            },
        ]
    };
    for (command, back) in [("roles-away", false), ("roles-back", true)] {
        let changes = swaps(back);
        let current = projection(&storage.read_run_events(winner).await.unwrap()).unwrap();
        let revision = current.seating_revision(&changes);
        let events = [
            entry(
                winner,
                command,
                "batch",
                RunTransition::SeatingPlanApplied { entries: 2 },
            ),
            entry(
                winner,
                command,
                "lead",
                RunTransition::ChangeSeat(changes[0].clone()),
            ),
            entry(
                winner,
                command,
                "worker",
                RunTransition::ChangeSeat(changes[1].clone()),
            ),
        ];
        storage
            .append_seating_with_notice(
                &events,
                &owner,
                Some(&revision),
                None,
                crate::SeatingAdmission::new(|_| true),
                None,
            )
            .await
            .unwrap();
        if !back {
            assert_eq!(
                storage
                    .rename_team_with_admission(
                        member_rename("rename-by-member", &replacement, &original_placement),
                        || Ok(()),
                        None
                    )
                    .await,
                Err(LedgerError::SeatBindingChanged)
            );
        }
    }
    let changed_placement = storage
        .team_rename_placement(winner, &coordinator, &lead_binding)
        .await
        .unwrap();
    assert_ne!(changed_placement, original_placement);
    assert_eq!(
        storage
            .rename_team_with_admission(
                member_rename("stale-new-rename", &final_name, &original_placement),
                || Ok(()),
                None
            )
            .await,
        Err(LedgerError::SeatBindingChanged)
    );
    assert_eq!(
        storage
            .rename_team_with_admission(
                member_rename("rename-by-member", &replacement, &changed_placement),
                || Ok(()),
                None
            )
            .await,
        Err(LedgerError::SeatBindingChanged)
    );
    let unchanged = projection(&storage.read_run_events(winner).await.unwrap()).unwrap();
    assert_eq!(unchanged.name(), Some(&replacement));
    assert_eq!(unchanged.seat_binding(&lead), Some(&lead_binding));
    storage
        .append_run_end_with_admission(
            &entry(winner, "close-names", "end", RunTransition::End),
            &owner,
            None,
            None,
            None,
        )
        .await
        .unwrap();
    assert!(
        storage
            .read_operator_team_by_name("names-race", &replacement)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        storage
            .rename_team_with_admission(rename(loser, losing_id, &replacement), || Ok(()), None)
            .await
            .unwrap(),
        replacement
    );
    assert_eq!(
        storage
            .rename_team_with_admission(rename(winner, winning_id, &final_name), || Ok(()), None)
            .await
            .unwrap(),
        final_name
    );
    assert_eq!(
        storage
            .rename_team_with_admission(
                rename(winner, "uncommitted-rename-retry", &final_name),
                || Ok(()),
                None
            )
            .await,
        Err(LedgerError::RunEnded)
    );
    assert_eq!(
        storage
            .rename_team_with_admission(
                member_rename("rename-by-member", &replacement, &changed_placement),
                || Ok(()),
                None
            )
            .await,
        Err(LedgerError::SeatBindingChanged)
    );
    let visible = storage
        .read_operator_team_by_name("names-race", &replacement)
        .await
        .unwrap();
    assert_eq!(projection(&visible).unwrap().id(), loser);
}
