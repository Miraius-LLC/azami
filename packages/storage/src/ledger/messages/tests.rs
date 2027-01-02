use std::sync::atomic::{AtomicUsize, Ordering};

use azami_formation::{RoleId, SeatingActor, SeatingChange};

use super::*;
use crate::{ActiveMemberSeat, MemberPlacement, MigrationMode, Pool, ledger::v1};

mod delivery_history_trial;
mod writer_trial;

#[tokio::test]
#[ignore = "structural trial uses nine long Team histories"]
async fn writer_history_keeps_nine_teams_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    Box::pin(writer_history_keeps_nine_teams(&format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("working-set.sqlite").display()
    )))
    .await;
}

#[tokio::test]
#[ignore = "structural trial requires a disposable PostgreSQL database"]
async fn writer_history_keeps_nine_teams_postgres() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    Box::pin(writer_history_keeps_nine_teams(url)).await;
}

async fn writer_history_keeps_nine_teams(url: &str) {
    use crate::ledger::member_discovery_tests::counted_rows;
    let seed = Storage::connect(url).await.unwrap();
    seed.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = seed.register_ledger_reader().await.unwrap();
    worker(&seed, "working-set-node", 42).await;
    let mut teams = Vec::new();
    for index in 0..9 {
        let name = format!("run:working-set-{index}");
        let [_, member] = seed_team(&seed, &name, "owner", "working-set-node", 42).await;
        let team = member.team();
        let total = if index == 0 { 40_000 } else { 5_000 };
        writer_trial::fill_history(&seed, &team, total, &format!("working-set-{index}-fill-"))
            .await;
        teams.push((team, member.placement.seat.member));
    }
    let storage = Storage::connect(url).await.unwrap();
    for (team, _) in &teams {
        let mut writer = storage.begin_ledger_write().await.unwrap();
        writer.0.current_writer_history(team).await.unwrap();
        writer.finish(Ok(())).await.unwrap();
    }
    for round in 0..2 {
        for (team, member) in &teams {
            let mut writer = storage.begin_ledger_write().await.unwrap();
            let (history, _, rows) = counted_rows(writer.0.current_writer_history(team)).await;
            history.unwrap();
            assert_eq!(
                rows, round,
                "every Team should keep its previously read prefix"
            );
            let event = NewLedgerEvent {
                event_id: format!("working-set:{}:{round}", team.0),
                occurred_at: 9,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: None,
                causation_id: None,
                event: RunEvent {
                    run: team.clone(),
                    transition: RunTransition::RecordMessage { by: member.clone() },
                },
            };
            append(writer.connection(), &event, None, None, None)
                .await
                .unwrap();
            writer.finish(Ok(())).await.unwrap();
        }
    }
    let (teams, weight) = storage.writer_histories.retained_weight();
    assert_eq!(teams, 9);
    println!("writer_working_set teams={teams} weight_bytes={weight} history_rows_each_round=0,1");
}

#[tokio::test]
async fn sqlite_shared_history_retains_two_large_teams_and_their_neighbours() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    use crate::ledger::member_discovery_tests::counted_rows;

    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "history-budget-node", 33).await;
    // Model the Event counts and encoded text volume, without using real data.
    let cohorts = [(45_865, 697), (24_903, 682)]
        .into_iter()
        .chain(std::iter::repeat_n((824, 680), 26))
        .chain([(808, 680)]);
    let mut teams = Vec::new();
    let mut generated_weight = 0;
    for (index, (size, text_bytes)) in cohorts.enumerate() {
        let [lead, _] = seed_team(
            &storage,
            &format!("run:history-budget-{index}"),
            "owner",
            "history-budget-node",
            33,
        )
        .await;
        let team = lead.team();
        let before = storage.read_run_events(&team).await.unwrap().len();
        let encoded_bytes = usize::try_from(text_bytes).unwrap();
        let padding = "x".repeat(encoded_bytes);
        generated_weight += (size - before) * (size_of::<crate::LedgerEvent>() + 2 * encoded_bytes);
        let mut writer = storage.begin_ledger_write().await.unwrap();
        let inserted = execute!(&mut writer, |conn| {
            sqlx::query(
                "WITH RECURSIVE ordinal(n) AS (
                    VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < $2
                 ), rows AS (
                    SELECT $1 || '-budget-' || n AS id,
                           '{\"message_recorded\":{\"by\":\"worker\"}}' AS payload
                    FROM ordinal
                 )
                 INSERT INTO azami_ledger_events (
                    event_id, run_id, event_type, schema_version, occurred_at,
                    transition, actor_session_id
                 )
                 SELECT id, $1, 'message_recorded', 1, 5, payload,
                    substr($3, 1, $4 - length(id) - length($1) - length(payload) -
                        length('message_recorded'))
                 FROM rows",
            )
            .bind(&team.0)
            .bind(i32::try_from(size - before).unwrap())
            .bind(&padding)
            .bind(text_bytes)
            .execute(conn)
        })
        .unwrap();
        assert_eq!(inserted, u64::try_from(size - before).unwrap());
        writer.finish(Ok(())).await.unwrap();
        teams.push((team, size));
    }

    let mut original = Vec::new();
    let mut rows_per_round = Vec::new();
    for round in 0..3 {
        let mut fetched = 0;
        for (index, (team, size)) in teams.iter().enumerate() {
            let (outcome, _, decoded) = Box::pin(counted_rows(storage.with_run_history(
                team,
                |run, events| {
                    (
                        run.id().clone(),
                        run.occupant(&run.start_facts().definition.coordinator)
                            .cloned(),
                        events.iter().count(),
                        events.iter().next_back().map(|row| row.sequence),
                    )
                },
            )))
            .await;
            let outcome = outcome.unwrap().unwrap();
            assert_eq!(outcome.2, *size);
            if round == 0 {
                original.push(outcome);
            } else {
                assert_eq!(outcome, original[index]);
            }
            fetched += decoded;
        }
        rows_per_round.push(fetched);
    }
    assert_eq!(
        rows_per_round,
        [93_000, 0, 0],
        "decoded full-history rows per round"
    );

    let (retained, weight) = storage.writer_histories.retained_weight();
    assert_eq!(retained, teams.len());
    // The setup Events account for the difference from the synthetic rows' weight.
    assert!(
        (generated_weight..generated_weight + 1024 * 1024).contains(&weight),
        "retained weight {weight} falls outside the allowance around {generated_weight} generated bytes"
    );
}

#[tokio::test]
async fn sqlite_writer_history_observes_commits_but_discards_rollback() {
    let dir = tempfile::tempdir().unwrap();
    Box::pin(writer_history_transactions(&format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("history.sqlite").display()
    )))
    .await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_writer_history_observes_commits_but_discards_rollback() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    Box::pin(writer_history_transactions(url)).await;
}

async fn writer_history_transactions(url: &str) {
    use azami_formation::{Task, TaskId};
    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "history-node", 41).await;
    let [lead, member] =
        seed_team(&storage, "run:writer-history", "owner", "history-node", 41).await;
    let peer = Storage::connect(url).await.unwrap();
    let team = lead.team();
    let new_task = |id: &str| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 5,
        source_at: None,
        actor: LedgerActor {
            expected_placement_event: None,
            member: Some(lead.placement.seat.member.clone()),
            role: Some(lead.placement.seat.role.clone()),
            session_id: Some(lead.binding.session_id.clone()),
        },
        node_id: None,
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::IssueTask {
                by: lead.placement.seat.member.clone(),
                task: Task {
                    id: TaskId(format!("task:{id}")),
                    member: member.placement.seat.member.clone(),
                    summary: "Record a Result".into(),
                    touching: vec![],
                    acceptance: vec!["Task appears on the Ledger".into()],
                },
            },
        },
    };
    let mut writer = storage.begin_ledger_write().await.unwrap();
    let prefix = writer.0.current_writer_history(&team).await.unwrap();
    assert!(
        prefix
            .projection()
            .unwrap()
            .task(&TaskId("task:peer-task".into()))
            .is_none()
    );
    drop(prefix);
    writer.finish(Ok(())).await.unwrap();

    peer.append_bound_member_command(&new_task("peer-task"), &lead.binding)
        .await
        .unwrap();
    let mut writer = storage.begin_ledger_write().await.unwrap();
    let (history, _, rows) =
        crate::ledger::member_discovery_tests::counted_rows(writer.0.current_writer_history(&team))
            .await;
    assert_eq!(rows, 1);
    assert!(
        history
            .unwrap()
            .projection()
            .unwrap()
            .task(&TaskId("task:peer-task".into()))
            .is_some()
    );

    let rolled_back = new_task("rolled-back-task");
    append(writer.connection(), &rolled_back, None, None, None)
        .await
        .unwrap();
    let speculative = writer.0.current_writer_history(&team).await.unwrap();
    assert!(
        speculative
            .projection()
            .unwrap()
            .task(&TaskId("task:rolled-back-task".into()))
            .is_some()
    );
    drop(speculative);
    writer.0.complete(false).await.unwrap();

    let mut writer = storage.begin_ledger_write().await.unwrap();
    let (recovered, _, rows) =
        crate::ledger::member_discovery_tests::counted_rows(writer.0.current_writer_history(&team))
            .await;
    assert_eq!(rows, 1, "rollback must keep the previously cached prefix");
    let recovered = recovered.unwrap();
    assert!(
        recovered
            .projection()
            .unwrap()
            .task(&TaskId("task:rolled-back-task".into()))
            .is_none()
    );
    assert!(
        recovered
            .projection()
            .unwrap()
            .task(&TaskId("task:peer-task".into()))
            .is_some()
    );
    writer.finish(Ok(())).await.unwrap();

    let (ready, abandoned_at_write) = tokio::sync::oneshot::channel();
    let mut abandoned = Box::pin(async {
        let mut writer = storage.begin_ledger_write().await.unwrap();
        let event = new_task("canceled-future-task");
        append(writer.connection(), &event, None, None, None)
            .await
            .unwrap();
        let history = writer.0.current_writer_history(&team).await.unwrap();
        assert!(
            history
                .projection()
                .unwrap()
                .task(&TaskId("task:canceled-future-task".into()))
                .is_some()
        );
        ready.send(()).unwrap();
        std::future::pending::<()>().await;
    });
    tokio::select! {
        _ = &mut abandoned => unreachable!("the write is suspended before commit"),
        ready = abandoned_at_write => ready.unwrap(),
    }
    drop(abandoned);
    let mut writer = storage.begin_ledger_write().await.unwrap();
    let (history, _, rows) =
        crate::ledger::member_discovery_tests::counted_rows(writer.0.current_writer_history(&team))
            .await;
    assert_eq!(rows, 0, "cancellation must keep the committed prefix");
    assert!(
        history
            .unwrap()
            .projection()
            .unwrap()
            .task(&TaskId("task:canceled-future-task".into()))
            .is_none()
    );
    writer.finish(Ok(())).await.unwrap();

    let role = RoleId("peer-role".into());
    let change = SeatingChange::Add {
        role: role.clone(),
        member: MemberId("peer-member".into()),
        binding: SeatBinding {
            node_id: lead.binding.node_id.clone(),
            pane_id: "peer-pane".into(),
            session_id: "peer-session".into(),
            window_id: None,
        },
    };
    let entries = [
        RunTransition::RolesAdded {
            roles: vec![role],
            intent_digest: [19; 32],
            actor_binding: Some(lead.binding.clone()),
        },
        RunTransition::SeatingPlanApplied { entries: 1 },
        RunTransition::ChangeSeat(change.clone()),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, transition)| {
        let mut event = new_task("peer-role-add");
        event.event_id = format!("peer-role-add-{index}");
        event.actor = LedgerActor::default();
        event.event.transition = transition;
        event
    })
    .collect::<Vec<_>>();
    let actor = SeatingActor::Member {
        member: lead.placement.seat.member.clone(),
        role: lead.placement.seat.role.clone(),
        session_id: lead.binding.session_id.clone(),
    };
    let revision = recovered.projection().unwrap().seating_revision(&[change]);
    drop(recovered);
    peer.append_role_add_with_notice(
        &entries,
        &actor,
        &revision,
        crate::SeatingAdmission::new(|_| true),
        (|| Ok(()), None),
    )
    .await
    .unwrap();
    let expected = Run::replay(
        &storage
            .read_run_events(&team)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let mut writer = storage.begin_ledger_write().await.unwrap();
    let (history, _, rows) =
        crate::ledger::member_discovery_tests::counted_rows(writer.0.current_writer_history(&team))
            .await;
    assert_eq!(rows, entries.len());
    assert_eq!(history.unwrap().projection().unwrap(), &expected);
    writer.finish(Ok(())).await.unwrap();
}

const ORIGIN: &str = "https://messages.example.test";

#[derive(Clone)]
pub(in crate::ledger) struct Seat {
    pub(in crate::ledger) placement: MemberPlacement,
    pub(in crate::ledger) binding: SeatBinding,
    digest: [u8; 32],
}

impl Seat {
    fn actor(&self) -> SeatingActor {
        SeatingActor::Member {
            member: self.placement.seat.member.clone(),
            role: self.placement.seat.role.clone(),
            session_id: self.binding.session_id.clone(),
        }
    }

    fn scope(&self) -> MessageScope<'_> {
        MessageScope {
            team: &self.placement.seat.run,
            member: &self.placement.seat.member,
            binding: &self.binding,
            credential: (ORIGIN, &self.digest),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        }
    }

    fn team(&self) -> RunId {
        self.placement.seat.run.clone()
    }
}

async fn worker(storage: &Storage, node: &str, id: u8) {
    crate::test_fixtures::seed_enrolled_worker(storage, node, ORIGIN, &[id + 64; 32])
        .await
        .unwrap();
}

#[tokio::test]
async fn ambiguous_message_team_reference_is_unavailable() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    check_ambiguous_message_team_reference(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_ambiguous_message_team_reference_is_unavailable() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    check_ambiguous_message_team_reference(database.url()).await;
}

async fn check_ambiguous_message_team_reference(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "node-a", 1).await;
    let [sender, _] = seed_team(&storage, "run:sender", "owner", "node-a", 1).await;
    let first = "run:start-1234abcd000000000000000000000001";
    seed_team_with_name(
        &storage,
        first,
        "owner",
        "node-a",
        1,
        Some(TeamName::parse("first").unwrap()),
    )
    .await;
    let route = || MessageDestination::TeamName(TeamName::parse_selector("1234ABCD").unwrap());
    let prepared = storage
        .prepare_message(sender.scope(), route(), [0; 32])
        .await
        .unwrap();
    assert_eq!(prepared.recipient.team, RunId(first.into()));

    seed_team_with_name(
        &storage,
        "run:start-1234abcd000000000000000000000002",
        "owner",
        "node-a",
        1,
        Some(TeamName::parse("second").unwrap()),
    )
    .await;
    assert_eq!(
        storage
            .prepare_message(sender.scope(), route(), [0; 32])
            .await,
        Err(MessageError::DestinationUnavailable)
    );
    drop(reader);
    crate::test_fixtures::close_pool(&storage).await;
}

async fn seed_team(
    storage: &Storage,
    id: &str,
    owner: &str,
    node: &str,
    worker_id: u8,
) -> [Seat; 2] {
    seed_team_with_name(storage, id, owner, node, worker_id, None).await
}

#[tokio::test]
async fn exact_member_id_takes_precedence_and_role_selection_pins_the_placement() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    check_role_selector(sqlite_fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_exact_member_id_takes_precedence_and_role_selection_pins_the_placement() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    check_role_selector(url).await;
}

#[tokio::test]
async fn role_fanout_resolution_avoids_placement_point_reads() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    check_role_fanout(fixture.url(), "sqlite").await;
    fixture.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_role_fanout_resolution_avoids_placement_point_reads() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    check_role_fanout(database.url(), "postgres").await;
}

async fn check_role_fanout(url: &str, backend: &str) {
    let storage = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "role-node", 7).await;
    let mut point_reads = 0;
    for count in [3, 25] {
        let team = RunId(format!("run:role-fanout-{count}"));
        let seats = (0..count)
            .map(|index| {
                let member = format!("member-{count}-{index}");
                Seat {
                    placement: MemberPlacement {
                        seat: ActiveMemberSeat {
                            run: team.clone(),
                            member: MemberId(member.clone()),
                            role: RoleId(format!("role-{index}")),
                            team_name: None,
                        },
                        event_id: format!("role-fanout-{member}"),
                        ended: false,
                        inferred_task: None,
                    },
                    binding: SeatBinding {
                        node_id: "role-node".into(),
                        pane_id: member.clone(),
                        session_id: member,
                        window_id: None,
                    },
                    digest: [71; 32],
                }
            })
            .collect::<Vec<_>>();
        seed_team_seats(&storage, &team, "owner", None, &seats).await;
        let selector = MemberId(format!("role-{}", count - 1));
        for sample in 1..=7 {
            let mut read = storage.begin_ledger_read().await.unwrap();
            REPLAY_SAMPLE.replace(Some(ReplaySample::default()));
            let start = std::time::Instant::now();
            let seat = member_selector(&mut read.0, &team, &selector)
                .await
                .unwrap();
            let elapsed = start.elapsed();
            let measured = REPLAY_SAMPLE.take().unwrap();
            assert_eq!(
                seat.member_id,
                seats.last().unwrap().placement.seat.member.0
            );
            point_reads += measured.point_events;
            println!(
                "backend={backend} seats={count} sample={sample} elapsed_us={} point_reads={}",
                elapsed.as_micros(),
                measured.point_events
            );
            read.finish(Ok(())).await.unwrap();
        }
    }
    drop(reader);
    crate::test_fixtures::close_pool(&storage).await;
    assert_eq!(
        point_reads, 0,
        "ordinary placements must arrive with the seat list"
    );
}

#[tokio::test]
async fn coordinator_route_resolution_avoids_placement_point_reads() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    check_coordinator_route_fanout(fixture.url(), "sqlite").await;
    fixture.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_coordinator_route_resolution_avoids_placement_point_reads() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    check_coordinator_route_fanout(database.url(), "postgres").await;
}

async fn check_coordinator_route_fanout(url: &str, backend: &str) {
    let cohort = std::env::var("J28_COORDINATOR_ROUTE_MEASURE").ok();
    let warmups = if cohort.is_some() { 2 } else { 0 };
    let samples = if cohort.is_some() { 15 } else { 7 };

    let storage = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "coordinator-route-node", 7).await;
    let mut extra_point_reads = 0;

    for count in [3, 25] {
        let team = RunId(format!("run:coordinator-fanout-{count}"));
        let seats = (0..count)
            .map(|index| {
                let is_coordinator = index + 1 == count;
                let role_name = if is_coordinator {
                    "lead".to_owned()
                } else {
                    format!("role-{index}")
                };
                let member = format!("member-{count}-{index}");
                Seat {
                    placement: MemberPlacement {
                        seat: ActiveMemberSeat {
                            run: team.clone(),
                            member: MemberId(member.clone()),
                            role: RoleId(role_name),
                            team_name: None,
                        },
                        event_id: format!("coordinator-fanout-{member}"),
                        ended: false,
                        inferred_task: None,
                    },
                    binding: SeatBinding {
                        node_id: "coordinator-route-node".into(),
                        pane_id: member.clone(),
                        session_id: member,
                        window_id: None,
                    },
                    digest: [71; 32],
                }
            })
            .collect::<Vec<_>>();
        seed_team_seats(&storage, &team, "owner", None, &seats).await;
        let sender = MessagePlacement {
            endpoint: MessageEndpoint {
                team: team.clone(),
                member: seats[0].placement.seat.member.clone(),
            },
            role: seats[0].placement.seat.role.clone(),
            epoch: seats[0].placement.event_id.clone(),
        };
        let expected_coordinator = &seats[count - 1];
        for step in 1..=(warmups + samples) {
            let mut read = storage.begin_ledger_read().await.unwrap();
            REPLAY_SAMPLE.replace(Some(ReplaySample::default()));
            let start = std::time::Instant::now();
            let (destination, binding) =
                projected_destination(&mut read.0, &sender, &MessageRoute::OwnCoordinator)
                    .await
                    .unwrap();
            let elapsed = start.elapsed();
            let measured = REPLAY_SAMPLE.take().unwrap();
            assert_eq!(
                destination.endpoint.member,
                expected_coordinator.placement.seat.member
            );
            assert_eq!(destination.role, RoleId("lead".into()));
            assert_eq!(binding, expected_coordinator.binding);
            let extra = measured.point_events.saturating_sub(1);
            if step > warmups {
                let sample = step - warmups;
                extra_point_reads += extra;
                if let Some(label) = &cohort {
                    println!(
                        "coordinator_route_sample\t{backend}\t{label}\t{count}\t{sample}\t{}\t{extra}",
                        elapsed.as_micros()
                    );
                }
            }
            read.finish(Ok(())).await.unwrap();
        }
    }

    if cohort.is_none() {
        let source_team = RunId("run:coordinator-fanout-3".into());
        let target_team = RunId("run:coordinator-fanout-25".into());
        let source_coordinator = MessagePlacement {
            endpoint: MessageEndpoint {
                team: source_team,
                member: MemberId("member-3-2".into()),
            },
            role: RoleId("lead".into()),
            epoch: "coordinator-fanout-member-3-2".into(),
        };
        let mut read = storage.begin_ledger_read().await.unwrap();
        REPLAY_SAMPLE.replace(Some(ReplaySample::default()));
        let (destination, _) = projected_destination(
            &mut read.0,
            &source_coordinator,
            &MessageRoute::TeamCoordinator(target_team),
        )
        .await
        .unwrap();
        let measured = REPLAY_SAMPLE.take().unwrap();
        assert_eq!(destination.endpoint.member, MemberId("member-25-24".into()));
        extra_point_reads += measured.point_events.saturating_sub(2);
        read.finish(Ok(())).await.unwrap();
    }

    drop(reader);
    crate::test_fixtures::close_pool(&storage).await;
    assert_eq!(
        extra_point_reads, 0,
        "coordinator route resolution must reuse joined seat placements on {backend}"
    );
}

async fn check_role_selector(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "role-node", 7).await;
    let team = RunId("run:recipient-roles".into());
    let seats = [
        ("coordinator", "lead"),
        ("reviewer", "worker"),
        ("worker", "qa"),
    ]
    .map(|(member, role)| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: team.clone(),
                member: MemberId(member.into()),
                role: RoleId(role.into()),
                team_name: None,
            },
            event_id: format!("recipient-roles-{member}"),
            ended: false,
            inferred_task: None,
        },
        binding: SeatBinding {
            node_id: "role-node".into(),
            pane_id: member.into(),
            session_id: member.into(),
            window_id: None,
        },
        digest: [71; 32],
    });
    seed_team_seats(&storage, &team, "owner", None, &seats).await;
    let [lead, reviewer, worker_member] = &seats;
    let exact = send(
        &storage,
        lead,
        MessageRoute::OwnMember(MemberId("worker".into())),
        "The exact Member ID wins.",
    )
    .await;
    assert_eq!(exact.recipient.member, worker_member.placement.seat.member);

    let route = MessageRoute::OwnMember(MemberId("qa".into()));
    let pending = existing_prepare(&storage, lead, route.clone(), "The prepared Role moved.").await;
    assert_eq!(
        pending.recipient.member,
        worker_member.placement.seat.member
    );
    swap(&storage, worker_member, reviewer, "recipient-roles-move").await;
    assert_eq!(
        storage
            .submit_message(
                lead.scope(),
                &pending.command_id,
                "The prepared Role moved."
            )
            .await,
        Err(MessageError::DestinationChanged),
    );
    let fresh = send(&storage, lead, route, "A fresh send uses the new occupant.").await;
    assert_eq!(fresh.recipient.member, reviewer.placement.seat.member);

    let member = worker_member.placement.seat.member.clone();
    let successor = MemberId("successor".into());
    let operator = SeatingActor::Operator {
        operator_id: "owner".into(),
    };
    let mut tx = storage.begin_ledger_write().await.unwrap();
    for (id, transition) in [
        (
            "replace-sender",
            RunTransition::SeatingPlanApplied { entries: 1 },
        ),
        (
            "replace-sender-seat",
            RunTransition::ChangeSeat(SeatingChange::Transfer {
                role: RoleId(member.0.clone()),
                outgoing: member.clone(),
                successor: successor.clone(),
                binding: worker_member.binding.clone(),
                tasks: Vec::new(),
            }),
        ),
    ] {
        append(
            tx.connection(),
            &NewLedgerEvent {
                event_id: id.into(),
                occurred_at: 3,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: Some("replace-sender".into()),
                causation_id: None,
                event: RunEvent {
                    run: team.clone(),
                    transition,
                },
            },
            Some(&operator),
            None,
            None,
        )
        .await
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();

    assert_eq!(
        storage
            .prepare_message(
                lead.scope(),
                MessageDestination::ExactOwnMember(member.clone()),
                [0; 32],
            )
            .await,
        Err(MessageError::DestinationUnavailable)
    );
    let ordinary = send(
        &storage,
        lead,
        MessageRoute::OwnMember(member),
        "An ordinary Role selector still reaches its current occupant.",
    )
    .await;
    assert_eq!(ordinary.recipient.member, successor);
}

async fn seed_team_with_name(
    storage: &Storage,
    id: &str,
    owner: &str,
    node: &str,
    worker_id: u8,
    name: Option<TeamName>,
) -> [Seat; 2] {
    seed_team_with_roles(
        storage,
        id,
        owner,
        name,
        [("lead", node, worker_id), ("worker", node, worker_id)],
    )
    .await
}

async fn seed_team_with_roles<const N: usize>(
    storage: &Storage,
    id: &str,
    owner: &str,
    name: Option<TeamName>,
    roles: [(&str, &str, u8); N],
) -> [Seat; N] {
    let seats = team_seats(id, name.as_ref(), roles);
    seed_team_seats(storage, &RunId(id.into()), owner, name, &seats).await;
    seats
}

pub(in crate::ledger) fn team_seats<const N: usize>(
    id: &str,
    name: Option<&TeamName>,
    roles: [(&str, &str, u8); N],
) -> [Seat; N] {
    let team = RunId(id.into());
    roles.map(|(role, node, worker_id)| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: team.clone(),
                member: MemberId(role.into()),
                role: RoleId(role.into()),
                team_name: name.cloned(),
            },
            event_id: format!("{id}-{role}"),
            ended: false,
            inferred_task: None,
        },
        binding: SeatBinding {
            window_id: None,
            node_id: node.into(),
            pane_id: format!("{id}-{role}"),
            session_id: format!("session-{id}-{role}"),
        },
        digest: [worker_id + 64; 32],
    })
}

pub(in crate::ledger) async fn seed_team_seats(
    storage: &Storage,
    team: &RunId,
    owner: &str,
    name: Option<TeamName>,
    seats: &[Seat],
) {
    let RunTransition::Start(mut start) = v1::decode(
        include_str!("../../../tests/fixtures/ledger-v1.jsonl")
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap() else {
        unreachable!()
    };
    start.definition.roles = seats
        .iter()
        .map(|seat| azami_formation::Role {
            id: seat.placement.seat.role.clone(),
        })
        .collect();
    let operator = SeatingActor::Operator {
        operator_id: owner.into(),
    };
    let start_id = format!("{}-start", team.0);
    let entry = |event_id: &str, transition| NewLedgerEvent {
        event_id: event_id.into(),
        occurred_at: 1,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(start_id.clone()),
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition,
        },
    };
    let mut tx = storage.begin_ledger_write().await.unwrap();
    append(
        tx.connection(),
        &entry(
            &start_id,
            RunTransition::StartWithSeating {
                name,
                start,
                operator_id: owner.into(),
                communication_tag: None,
                source_run: None,
                seats: seats.len(),
            },
        ),
        Some(&operator),
        None,
        None,
    )
    .await
    .unwrap();
    for seat in seats {
        append(
            tx.connection(),
            &entry(
                &seat.placement.event_id,
                RunTransition::ChangeSeat(SeatingChange::Add {
                    role: seat.placement.seat.role.clone(),
                    member: seat.placement.seat.member.clone(),
                    binding: seat.binding.clone(),
                }),
            ),
            Some(&operator),
            None,
            None,
        )
        .await
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();
}

async fn existing_prepare(
    storage: &Storage,
    seat: &Seat,
    route: impl Into<MessageDestination> + Send,
    body: &str,
) -> MessagePreparation {
    storage
        .prepare_message(seat.scope(), route, Sha256::digest(body.as_bytes()).into())
        .await
        .unwrap()
}

async fn send(storage: &Storage, seat: &Seat, route: MessageRoute, body: &str) -> MessageReceipt {
    let prepared = existing_prepare(storage, seat, route, body).await;
    storage
        .submit_message(seat.scope(), &prepared.command_id, body)
        .await
        .unwrap()
        .receipt
}

#[tokio::test]
async fn sqlite_a_new_conversation_cannot_take_input_offered_to_the_previous_one() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    a_new_conversation_cannot_take_input_offered_to_the_previous_one(&storage).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_a_new_conversation_cannot_take_input_offered_to_the_previous_one() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let storage = Storage::connect(database.url()).await.unwrap();
    a_new_conversation_cannot_take_input_offered_to_the_previous_one(&storage).await;
}

async fn a_new_conversation_cannot_take_input_offered_to_the_previous_one(storage: &Storage) {
    use direct::DirectMessageOutcome;

    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "new-conversation-node";
    worker(storage, node, 3).await;
    let [lead, recipient] =
        seed_team_with_name(storage, "run:new-conversation", "owner", node, 3, None).await;
    let member = &recipient.placement.seat.member;
    let previous = SeatBinding {
        window_id: Some("window".into()),
        ..recipient.binding.clone()
    };
    let next = SeatBinding {
        session_id: "next-conversation".into(),
        ..previous.clone()
    };
    let occupy = async |binding: &SeatBinding| {
        crate::test_fixtures::place_direct_notice_sender(
            storage,
            &recipient.team().0,
            &member.0,
            binding,
        )
        .await
        .unwrap();
    };
    let claim = async |delivery: &str, binding: &SeatBinding, reference: &str| {
        storage
            .claim_direct_offer(
                delivery,
                node,
                "window",
                &binding.session_id,
                member,
                reference,
            )
            .await
            .unwrap()
    };
    for (index, outcome, moves) in [
        // Codex still holds this input in the previous conversation's queue.
        (1, DirectMessageOutcome::CodexAwaitingPickup, false),
        (2, DirectMessageOutcome::InputUnknown("No reply"), false),
        (3, DirectMessageOutcome::NotHandedOff("Refused"), true),
    ] {
        occupy(&previous).await;
        let body = format!("Input {index}");
        let route = MessageRoute::OwnMember(member.clone());
        let prepared = existing_prepare(storage, &lead, route, &body).await;
        let sent = storage
            .submit_direct_message(lead.scope(), &prepared.command_id, body.as_bytes(), || {
                Ok(())
            })
            .await
            .unwrap();
        let delivery = format!("delivery:{}", sent.receipt.id);
        let reference = format!("aabbcc0{index}");
        assert_eq!(
            claim(&delivery, &previous, &reference).await,
            Some((reference.clone(), false))
        );
        let recorded = storage
            .record_direct_message_outcome(
                &delivery,
                node,
                ("window", None),
                (ORIGIN, &recipient.digest),
                outcome,
            )
            .await
            .unwrap();
        assert!(recorded.0);

        // The user starts another conversation in the same window.
        occupy(&next).await;
        let offered = claim(&delivery, &next, &format!("aabbdd0{index}")).await;
        assert_eq!(offered.is_some(), moves, "input {index}");
        // Returning allows the Worker to check the original input, not to send it again.
        if !moves {
            occupy(&previous).await;
            assert_eq!(
                claim(&delivery, &previous, "aabbee00").await,
                Some((reference, true))
            );
        }
    }
}

#[tokio::test]
async fn a_message_with_unknown_window_input_does_not_block_team_close() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "close-notice-node";
    worker(&storage, node, 3).await;
    let [lead, recipient] = seed_team_with_name(
        &storage,
        "run:close-notice",
        "owner",
        node,
        3,
        Some(TeamName::parse("close-notice").unwrap()),
    )
    .await;
    let window = "close-notice-window";
    storage
        .remember_direct_window(
            node,
            &recipient.binding.pane_id,
            &recipient.binding.session_id,
            window,
        )
        .await
        .unwrap();
    let run = Run::replay(
        &storage
            .read_run_events(&lead.team())
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let member = &recipient.placement.seat.member;
    let mut tx = storage.begin_ledger_write().await.unwrap();
    try_formation_notices(
        &mut tx,
        "notice-before-close",
        &run,
        [(member.clone(), "The Team will close".into())].into(),
    )
    .await
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let delivery = format!(
        "delivery:{}",
        message_id(&formation_notice_command("notice-before-close", member))
    );
    storage
        .claim_direct_offer(
            &delivery,
            node,
            window,
            &recipient.binding.session_id,
            member,
            "abcdef12",
        )
        .await
        .unwrap()
        .expect("the notice can be offered through the existing direct route");
    assert!(
        storage
            .record_direct_message_outcome(
                &delivery,
                node,
                (window, None),
                (ORIGIN, &recipient.digest),
                direct::DirectMessageOutcome::InputUnknown("The outcome was lost"),
            )
            .await
            .unwrap()
            .0
    );
    let end = NewLedgerEvent {
        event_id: "close-notice".into(),
        occurred_at: 10,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some("close-notice".into()),
        causation_id: None,
        event: RunEvent {
            run: lead.team(),
            transition: RunTransition::End,
        },
    };
    assert!(
        storage
            .append_run_end_with_admission(&end, &lead.actor(), &lead.binding, None, None)
            .await
            .unwrap()
            .projection
            .is_ended()
    );
}

#[tokio::test]
async fn sqlite_closure_notice_is_atomic_and_pinned_to_its_original_window() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    closure_notice_is_atomic_and_pinned_to_its_original_window(sqlite_fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database"]
async fn postgres_closure_notice_is_atomic_and_pinned_to_its_original_window() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    closure_notice_is_atomic_and_pinned_to_its_original_window(url).await;
}

async fn closure_notice_is_atomic_and_pinned_to_its_original_window(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "closure-review-node";
    worker(&storage, node, 42).await;
    let [lead, review, idle, unverified, full] = seed_team_with_roles(
        &storage,
        "run:closure-review",
        "owner",
        Some(TeamName::parse("closure-review").unwrap()),
        [
            ("lead", node, 42),
            ("review", node, 42),
            ("idle", node, 42),
            ("unverified", node, 42),
            ("full", node, 42),
        ],
    )
    .await;
    let team = lead.team();
    let command = "closure-review-end";
    let end = NewLedgerEvent {
        event_id: command.into(),
        occurred_at: 10,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(command.into()),
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::End,
        },
    };
    let events = storage.read_run_events(&team).await.unwrap();
    let original = Run::replay(
        &events
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let revision = u64::try_from(original.seating_revision_snapshot().0).unwrap();
    let (lead_member, pane, session) = (
        &lead.placement.seat.member,
        &lead.binding.pane_id,
        &lead.binding.session_id,
    );
    let [review, idle] = swap(&storage, &review, &idle, "closure-review-swap").await;
    for (seat, window) in [
        (&lead, "lead-window"),
        (&review, "review-window"),
        (&idle, "idle-window"),
        (&full, "full-window"),
    ] {
        storage
            .remember_direct_window(
                node,
                &seat.binding.pane_id,
                &seat.binding.session_id,
                window,
            )
            .await
            .unwrap();
    }
    let mut capacity = storage.begin_ledger_write().await.unwrap();
    execute!(&mut capacity, |conn| {
        sqlx::query(
            "INSERT INTO azami_message_body_usage (team, member, bytes) VALUES ($1, $2, 67108864)",
        )
        .bind(&team.0)
        .bind(&full.placement.seat.member.0)
        .execute(conn)
    })
    .unwrap();
    capacity.finish(Ok(())).await.unwrap();
    let render = |_: &Run| Some("Team closed".into());
    let before = storage.read_run_events(&team).await.unwrap();
    assert!(matches!(
        storage
            .append_run_end_with_admission(
                &end,
                &lead.actor(),
                &lead.binding,
                None,
                Some(super::super::ClosingNotice {
                    confirmed_seating_revision: Some(revision),
                    render: &render,
                    details: &std::sync::Mutex::default(),
                })
            )
            .await,
        Err(LedgerError::ClosureSeatsChanged)
    ));
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
    assert_eq!(
        storage.closing_notice_status(command, lead_member).await,
        "not_registered"
    );
    let details = std::sync::Mutex::default();
    for _ in 0..2 {
        assert!(
            storage
                .append_run_end_with_admission(
                    &end,
                    &lead.actor(),
                    &lead.binding,
                    None,
                    Some(super::super::ClosingNotice {
                        confirmed_seating_revision: None,
                        render: &render,
                        details: &details,
                    })
                )
                .await
                .unwrap()
                .projection
                .is_ended()
        );
    }
    let details = details.into_inner().unwrap().unwrap();
    assert_eq!(details.pending, ["idle", "lead", "review"]);
    assert_eq!(details.no_window, ["unverified"]);
    assert_eq!(details.capacity, ["full"]);
    assert_eq!(
        storage
            .closing_notice_status(command, &full.placement.seat.member)
            .await,
        "not_registered"
    );
    let member = &unverified.placement.seat.member;
    assert_eq!(
        storage.closing_notice_status(command, member).await,
        "suppressed"
    );
    let unverified_delivery = format!(
        "delivery:{}",
        message_id(&closing_notice_command(command, member))
    );
    assert!(
        storage
            .claim_direct_offer_with_body(
                &unverified_delivery,
                node,
                (
                    Some(&unverified.binding.pane_id),
                    "late-window",
                    &unverified.binding.session_id
                ),
                (member, DirectWindowKind::Adapter),
                "abcdef34",
                false,
            )
            .await
            .unwrap()
            .is_none()
    );
    let waiting = storage.waiting_direct_messages(node, None).await.unwrap();
    assert_eq!(
        waiting
            .iter()
            .filter(|item| direct::is_closing_notice(&item.delivery_id))
            .count(),
        3
    );
    let delivery = waiting
        .iter()
        .find(|item| &item.recipient.member == lead_member)
        .unwrap();
    assert_eq!(delivery.body, "Team closed");
    let delivery = &delivery.delivery_id;
    for (wrong_pane, wrong_window, wrong_session) in [
        (None, "lead-window", session.as_str()),
        (Some(pane.as_str()), "another-window", session.as_str()),
        (Some(pane.as_str()), "lead-window", "another-session"),
    ] {
        assert!(
            storage
                .claim_direct_offer_with_body(
                    delivery,
                    node,
                    (wrong_pane, wrong_window, wrong_session),
                    (lead_member, DirectWindowKind::Adapter),
                    "abcdef12",
                    false,
                )
                .await
                .unwrap()
                .is_none()
        );
    }
    assert!(
        storage
            .claim_direct_offer_with_body(
                delivery,
                node,
                (Some("renumbered-pane"), "lead-window", session),
                (lead_member, DirectWindowKind::Adapter),
                "abcdef12",
                false,
            )
            .await
            .unwrap()
            .is_some()
    );
    // The first reservation never reached the stream. Recover the same
    // delivery for reconciliation without sending its body a second time.
    let after_reservation = storage.waiting_direct_messages(node, None).await.unwrap();
    let recovered = after_reservation
        .iter()
        .any(|item| &item.delivery_id == delivery);
    // A different recipient has never been connected or offered this notice.
    storage.sweep_messages_dispatching(|_| {}).await.unwrap();
    let after_sweep = storage.waiting_direct_messages(node, None).await.unwrap();
    let waiting_before_first_offer = after_sweep.iter().any(|item| {
        item.recipient.member == review.placement.seat.member
            && direct::is_closing_notice(&item.delivery_id)
    });
    assert_eq!(
        (recovered, waiting_before_first_offer),
        (true, true),
        "closure recovery after a claim without publication and after cleanup"
    );
    let (reference, retransmission, _, _) = storage
        .claim_direct_offer_with_body(
            delivery,
            node,
            (Some(pane), "lead-window", session),
            (lead_member, DirectWindowKind::Adapter),
            "different-reference",
            false,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reference, "abcdef12");
    assert!(
        retransmission,
        "an uncertain offer must reconcile without re-input"
    );
    let digest = Sha256::digest("abcdef12").into();
    assert!(matches!(
        storage
            .record_direct_start(
                &digest,
                node,
                "another-session",
                (ORIGIN, &lead.digest),
                |_| Some("another-session".into())
            )
            .await,
        Err(MessageError::Source)
    ));
    assert_eq!(
        storage
            .record_direct_start(&digest, node, session, (ORIGIN, &lead.digest), |_| None)
            .await
            .unwrap(),
        Some((delivery.to_owned(), true))
    );
    assert_eq!(
        storage.closing_notice_status(command, lead_member).await,
        "received"
    );
}

#[tokio::test]
async fn sqlite_message_move_uses_only_committed_non_submission() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    message_move_uses_only_committed_non_submission(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_message_move_uses_only_committed_non_submission() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    message_move_uses_only_committed_non_submission(database.url()).await;
}

async fn message_move_uses_only_committed_non_submission(url: &str) {
    use crate::test_fixtures::{direct_input_evidence, fixture_direct_message_notice_count};
    use direct::DirectMessageOutcome;

    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "move-message-node";
    worker(&storage, node, 3).await;
    let team_name = "run:move-message";
    let [sender, recipient] = seed_team(&storage, team_name, "owner", node, 3).await;
    let team = recipient.team();
    let member = &recipient.placement.seat.member;
    let placement = &recipient.placement.event_id;
    storage
        .remember_seating_windows(
            &team,
            &[(member.clone(), placement.clone(), "old-window".into())],
        )
        .await
        .unwrap();
    let claim = async |delivery: &str, window: &str, session: &str, reference: &str| {
        storage
            .claim_direct_offer(delivery, node, window, session, member, reference)
            .await
            .unwrap()
    };
    let report = async |delivery: &str, outcome| {
        assert!(
            storage
                .record_direct_message_outcome(
                    delivery,
                    node,
                    ("old-window", Some(placement)),
                    recipient.scope().credential,
                    outcome,
                )
                .await
                .unwrap()
                .0
        );
    };
    let send = async |body: &str, reference: &str| {
        let pending = existing_prepare(
            &storage,
            &sender,
            MessageRoute::OwnMember(member.clone()),
            body,
        )
        .await;
        let recorded = storage
            .submit_direct_message(sender.scope(), &pending.command_id, body.as_bytes(), || {
                Ok(())
            })
            .await
            .unwrap();
        let delivery = format!("delivery:{}", recorded.receipt.id);
        assert!(
            claim(
                &delivery,
                "old-window",
                &recipient.binding.session_id,
                reference
            )
            .await
            .is_some()
        );
        delivery
    };
    let ready = send("Refusal committed before move", "abc00001").await;
    let unavailable = send("Agent unavailable before input", "abc00009").await;
    let late = send("Refusal commits after move", "abc00002").await;
    let late_busy = send("Busy refusal commits after move", "abc0000b").await;
    let late_unidentified = send("Unidentified refusal commits after move", "abc0000c").await;
    let queued = send("Accepted by the old agent queue", "abc00003").await;
    let notified = send("Sender already notified", "abc00004").await;
    report(&ready, DirectMessageOutcome::BeforeInput(None)).await;
    report(
        &unavailable,
        DirectMessageOutcome::BeforeInput(Some(azami_formation::message::DIRECT_AGENT_UNAVAILABLE)),
    )
    .await;
    report(&queued, DirectMessageOutcome::CodexQueued).await;
    report(&notified, DirectMessageOutcome::BeforeInput(None)).await;
    report(&notified, DirectMessageOutcome::CodexStillNotLoaded).await;
    assert_eq!(direct_input_evidence(&storage, &ready).await.unwrap().0, 2);
    assert_eq!(direct_input_evidence(&storage, &late).await.unwrap().0, 0);
    let notice_count = async |delivery: &str| {
        fixture_direct_message_notice_count(&storage, delivery)
            .await
            .unwrap()
    };
    assert_eq!(notice_count(&notified).await, 1);
    let destination = SeatBinding {
        pane_id: "new-pane".into(),
        session_id: "new-conversation".into(),
        window_id: Some("new-window".into()),
        ..recipient.binding.clone()
    };
    storage
        .rebind_member_with_delivery(
            crate::MemberRebind {
                run: &team,
                member,
                previous_placement: placement,
                destination: &destination,
                binding_revision: "move-held",
                command_id: "move-held",
                occurred_at: 2,
            },
            crate::RebindAuthority::Coordinator {
                placement: &sender.placement,
                admission: Some(crate::MemberWriteAdmission {
                    query: crate::MemberEntryQuery {
                        binding: &sender.binding,
                        team: Some(&team),
                        team_name: None,
                        authorize: None,
                        allow_ended_coordinator: false,
                        infer_task: false,
                    },
                    credential: sender.scope().credential,
                    consume: &|_| Ok(()),
                    confirm_live: &|| Ok(()),
                    commit_gate: None,
                    record_outcome: &|_| {},
                }),
            },
            crate::RebindDelivery::Native,
            async |_, _| Ok(((), Ok(destination.window_id.clone()))),
        )
        .await
        .unwrap();
    assert!(
        claim(&late, "new-window", "new-conversation", "abc00005")
            .await
            .is_none()
    );
    // Whatever the old window refused with, the sender needs to hear that the
    // seat moved.
    let moved = "The recipient's seat changed before delivery was confirmed.";
    for (delivery, refusal) in [
        (&late, None),
        (
            &late_busy,
            Some(azami_formation::message::DIRECT_RECEIVER_BUSY),
        ),
        (
            &late_unidentified,
            Some(azami_formation::message::DIRECT_AGENT_UNAVAILABLE),
        ),
    ] {
        report(delivery, DirectMessageOutcome::BeforeInput(refusal)).await;
        assert_eq!(notice_count(delivery).await, 1);
        let sent = storage.sent_messages(sender.scope(), false).await.unwrap();
        let row = sent
            .messages
            .iter()
            .find(|row| &format!("delivery:{}", row.message_id) == delivery)
            .unwrap();
        assert_eq!(
            (row.stage.as_str(), row.reason.as_deref()),
            ("not_delivered", Some(moved)),
            "refusal {refusal:?}"
        );
        let waiting = storage.waiting_direct_messages(node, None).await.unwrap();
        let notice = waiting
            .iter()
            .find(|row| row.delivery_id == format!("non-delivery:{delivery}"))
            .and_then(|row| row.notice.as_ref())
            .unwrap();
        assert_eq!(notice.reason, moved, "refusal {refusal:?}");
    }
    assert_eq!(
        direct_input_evidence(&storage, &late)
            .await
            .unwrap()
            .2
            .as_deref(),
        Some("retired")
    );
    assert!(
        claim(&queued, "new-window", "new-conversation", "abc00006")
            .await
            .is_none()
    );
    assert_eq!(notice_count(&queued).await, 0);
    assert_eq!(notice_count(&notified).await, 1);

    let waiting = storage
        .waiting_direct_messages(node, Some("new-pane"))
        .await
        .unwrap();
    let offer = waiting.iter().find(|row| row.delivery_id == ready).unwrap();
    assert!(
        !offer.require_loaded_codex,
        "the old conversation must not gate the new placement"
    );
    assert_eq!(notice_count(&ready).await, 0);
    assert_eq!(notice_count(&unavailable).await, 0);
    assert!(
        claim(&unavailable, "new-window", "new-conversation", "abc0000a")
            .await
            .is_some()
    );
    assert!(
        claim(
            &ready,
            "old-window",
            &recipient.binding.session_id,
            "abc00007"
        )
        .await
        .is_none()
    );
    assert!(
        claim(&ready, "new-window", "new-conversation", "abc00008")
            .await
            .is_some()
    );
}

#[tokio::test]
async fn sqlite_expired_legacy_fallback_queues_one_sender_notice() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    expired_legacy_fallback_queues_one_sender_notice(storage).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_expired_legacy_fallback_queues_one_sender_notice() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    let storage = Storage::connect(url).await.unwrap();
    expired_legacy_fallback_queues_one_sender_notice(storage).await;
}

async fn expired_legacy_fallback_queues_one_sender_notice(storage: Storage) {
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "legacy-fallback-node";
    worker(&storage, node, 3).await;
    let [sender, _] = seed_team(&storage, "run:legacy-sender", "owner", node, 3).await;
    let [recipient, _] = seed_team(&storage, "run:legacy-recipient", "owner", node, 3).await;
    let body = "Waiting for the recipient's window\nSecond line";
    let prepared = existing_prepare(
        &storage,
        &sender,
        MessageRoute::TeamCoordinator(recipient.team()),
        body,
    )
    .await;
    let recorded = storage
        .submit_direct_message(
            sender.scope(),
            &prepared.command_id,
            body.as_bytes(),
            || Ok(()),
        )
        .await
        .unwrap();
    let delivery = format!("delivery:{}", recorded.receipt.id);

    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_notices SET deadline_ms = 1 WHERE delivery_id = $1")
            .bind(&delivery)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let mut notified = Vec::new();
    let failed = message_notices::FAIL_NOTICE_SWEEP
        .scope(
            (),
            storage.sweep_messages_dispatching(|senders| notified.extend(senders)),
        )
        .await;
    assert!(failed.is_err());
    assert_eq!(
        notified,
        vec![MessageEndpoint {
            team: sender.team(),
            member: sender.placement.seat.member.clone(),
        }]
    );
    let mut second = Vec::new();
    storage
        .sweep_messages_dispatching(|batch| second.extend(batch))
        .await
        .unwrap();
    assert!(second.is_empty());
    let rows = storage.waiting_direct_messages(node, None).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .any(|item| item.delivery_id == delivery && item.body == body)
    );
    let item = rows
        .iter()
        .find(|item| item.delivery_id == format!("non-delivery:{delivery}"))
        .unwrap();
    let notice = item.notice.as_ref().unwrap();
    assert_eq!(notice.reason, LEGACY_EXPIRED_WAITING);
    assert_eq!(notice.issue, Some(DeliveryIssue::WaitingForWindow));
    assert!(!notice.input_unknown);
    let sent = storage.sent_messages(sender.scope(), false).await.unwrap();
    assert_eq!(sent.messages[0].stage, "waiting");
    assert_eq!(
        sent.messages[0].reason.as_deref(),
        Some(LEGACY_EXPIRED_WAITING)
    );
    assert_eq!(notice.excerpt, "Waiting for the recipient's window");
    assert_eq!(notice.written_ms, recorded.receipt.accepted_ms);
    assert_eq!(notice.recipient_member, recipient.placement.seat.member.0);
    assert_eq!(notice.sender_member, sender.placement.seat.member.0);
    assert_eq!(notice.sender_team, sender.team().0);
    assert_eq!(notice.recipient_team, recipient.team().0);
    assert!(!notice.report);

    let window = "recipient-reconnected";
    storage
        .remember_direct_window(
            node,
            &recipient.binding.pane_id,
            &recipient.binding.session_id,
            window,
        )
        .await
        .unwrap();
    assert_eq!(
        storage
            .claim_direct_offer(
                &delivery,
                node,
                window,
                &recipient.binding.session_id,
                &recipient.placement.seat.member,
                "ff445566",
            )
            .await
            .unwrap(),
        Some(("ff445566".into(), false))
    );
    let sent = storage.sent_messages(sender.scope(), false).await.unwrap();
    assert_eq!(sent.messages[0].stage, "unknown");
    let rows = storage.waiting_direct_messages(node, None).await.unwrap();
    assert!(
        rows.iter()
            .any(|row| row.notice.as_ref().is_some_and(|notice| {
                notice.reason == LEGACY_EXPIRED_WAITING
                    && notice.issue == Some(DeliveryIssue::WaitingForWindow)
                    && notice.input_unknown
            }))
    );

    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query(
            "UPDATE azami_messages SET expires_ms = 1 WHERE command_id = $1 AND body_swept = 0",
        )
        .bind(&prepared.command_id)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let lookup = async || {
        let MessageOutcome::Recorded(receipt) = storage
            .lookup_message(sender.scope(), &prepared.command_id)
            .await
            .unwrap()
        else {
            panic!("expected the saved Message");
        };
        receipt.notice
    };
    assert_eq!(
        lookup().await,
        MessageNotice::Direct {
            compatibility: "expired",
            stage: "unknown",
            detail: None,
            unoffered_node: None,
            unoffered_window: None,
            awaiting_outcome: None,
        },
        "the sender sees expiry even before a cleanup transaction runs"
    );
    storage
        .record_direct_message_outcome(
            &delivery,
            node,
            (window, None),
            (ORIGIN, &[67; 32]),
            crate::messages::DirectMessageOutcome::HandedOff,
        )
        .await
        .unwrap();
    assert_eq!(
        lookup().await,
        MessageNotice::Direct {
            compatibility: "received",
            stage: "handed_off",
            detail: None,
            unoffered_node: None,
            unoffered_window: None,
            awaiting_outcome: None,
        },
        "positive evidence takes precedence over expiry"
    );
}

#[test]
fn sqlite_message_storage_contract() {
    run_message_contract(|| async {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::connect(&format!(
            "sqlite://{}?mode=rwc",
            dir.path().join("message.sqlite").display()
        ))
        .await
        .unwrap();
        Box::pin(contract(storage)).await;
    });
}

#[test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
fn postgres_message_storage_contract() {
    run_message_contract(|| async {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        let control = Storage::connect(&url).await.unwrap();
        let Pool::Postgres(pool) = &control.pool else {
            unreachable!()
        };
        sqlx::query("CREATE SCHEMA azami_message_fixture")
            .execute(pool)
            .await
            .unwrap();
        let options = url
            .parse::<sqlx::postgres::PgConnectOptions>()
            .unwrap()
            .options([("search_path", "azami_message_fixture")]);
        #[expect(
            clippy::disallowed_methods,
            reason = "Storage test uses an isolated disposable schema."
        )]
        let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
        Box::pin(contract(Storage::from_pool(Pool::Postgres(fixture)))).await;
        sqlx::query("DROP SCHEMA azami_message_fixture CASCADE")
            .execute(pool)
            .await
            .unwrap();
    });
}

async fn short_message_references(storage: &Storage) {
    async fn relocate(storage: &Storage, seat: &mut Seat, destination: SeatBinding, command: &str) {
        let team = seat.team();
        let member = &seat.placement.seat.member;
        storage
            .rebind_member_with_delivery(
                crate::MemberRebind {
                    run: &team,
                    member,
                    previous_placement: &seat.placement.event_id,
                    destination: &destination,
                    binding_revision: command,
                    command_id: command,
                    occurred_at: 2,
                },
                crate::RebindAuthority::Owner("owner"),
                crate::RebindDelivery::Native,
                {
                    let confirm = async |_| Ok(((), Ok(())));
                    async move |binding, _| {
                        let (guard, checked) = confirm(binding).await?;
                        Ok((guard, checked.map(|()| None)))
                    }
                },
            )
            .await
            .unwrap();
        let (_, placement) = storage
            .read_rebind_placement(&team, &crate::RebindAuthority::Owner("owner"), member)
            .await
            .unwrap();
        seat.placement.event_id = placement;
        seat.binding = destination;
    }

    worker(storage, "node-short-a", 41).await;
    worker(storage, "node-short-b", 42).await;
    let [sender, local] = seed_team(storage, "run:short-source", "owner", "node-short-a", 41).await;
    let [mut recipient, _] = seed_team(
        storage,
        "run:short-destination",
        "owner",
        "node-short-b",
        42,
    )
    .await;
    let cross_team = MessageRoute::TeamCoordinator(recipient.team());
    let first = send(
        storage,
        &sender,
        cross_team.clone(),
        "Original short Message",
    )
    .await;
    let original = first.id.strip_prefix("message:").unwrap();
    let reference = original
        .strip_prefix("message-write-")
        .unwrap()
        .get(..8)
        .unwrap();
    let mut offers = storage
        .message_notice_candidates(&recipient.binding.node_id, "generation")
        .await
        .unwrap();
    let mut offer = offers.pop().expect("original native Message notice");
    assert_eq!(offer.message_id, first.id);
    assert_eq!(
        storage
            .message_notice_reference(&offer)
            .await
            .unwrap()
            .unwrap()
            .to_string(),
        reference
    );
    let original_destination = offer.destination.clone();
    offer.destination.pane_id = "unseated-pane".into();
    assert_eq!(
        storage.message_notice_reference(&offer).await.unwrap(),
        None
    );
    offer.destination = sender.binding.clone();
    assert_eq!(
        storage.message_notice_reference(&offer).await.unwrap(),
        None
    );
    offer.destination = original_destination;
    for seat in [&sender, &recipient] {
        let short = storage
            .read_message(seat.scope(), &reference.to_ascii_uppercase())
            .await
            .unwrap();
        assert_eq!(short.receipt, first);
    }
    assert!(matches!(
        storage.read_message(local.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    assert!(matches!(
        storage.lookup_message(sender.scope(), reference).await.unwrap(),
        MessageOutcome::Recorded(result) if result.receipt == first
    ));
    assert!(matches!(
        storage.lookup_message(recipient.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    let later = send(storage, &sender, cross_team, "A later Message").await;
    let body = "A colliding Message for a different recipient";
    let prepared = existing_prepare(
        storage,
        &sender,
        MessageRoute::OwnMember(local.placement.seat.member.clone()),
        body,
    )
    .await;
    let fill = if original.ends_with(&"f".repeat(56)) {
        "0"
    } else {
        "f"
    };
    let collision = format!("message-write-{reference}{}", fill.repeat(56));
    let mut writer = storage.begin_ledger_write().await.unwrap();
    let mut intent = decode_intent(
        &preparation(&mut writer.0, &prepared.command_id)
            .await
            .unwrap()
            .unwrap()
            .intent,
    )
    .unwrap();
    intent.digest = intent_digest(&collision, Sha256::digest(body.as_bytes()).into());
    let sealed = encode(&intent).unwrap();
    execute!(&mut writer.0, |conn| sqlx::query(
        "UPDATE azami_message_preparations SET command_id = $1, intent = $2 WHERE command_id = $3"
    )
    .bind(&collision)
    .bind(&sealed)
    .bind(&prepared.command_id)
    .execute(conn))
    .unwrap();
    writer.finish(Ok(())).await.unwrap();
    storage
        .submit_message(sender.scope(), &collision, body)
        .await
        .unwrap();
    let mut writer = storage.begin_ledger_write().await.unwrap();
    execute!(&mut writer.0, |conn| sqlx::query(
        "UPDATE azami_messages SET expires_ms = accepted_ms WHERE command_id = $1"
    )
    .bind(&collision)
    .execute(conn))
    .unwrap();
    writer.finish(Ok(())).await.unwrap();
    assert!(matches!(
        storage.read_message(recipient.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    assert_eq!(
        storage.message_notice_reference(&offer).await.unwrap(),
        None
    );
    let also_pending = storage
        .message_notice_candidates(&recipient.binding.node_id, "generation")
        .await
        .unwrap()
        .into_iter()
        .find(|offer| offer.message_id == later.id)
        .expect("later native Message notice");
    assert!(
        storage
            .message_notice_reference(&also_pending)
            .await
            .unwrap()
            .is_some()
    );
    let other_team = RunId("run:short-second-seat".into());
    let mut placement = recipient.placement.clone();
    placement.seat.run = other_team.clone();
    placement.event_id = "short-second-seat-lead".into();
    let other = Seat {
        placement,
        binding: recipient.binding.clone(),
        digest: recipient.digest,
    };
    seed_team_seats(
        storage,
        &other_team,
        "owner",
        None,
        std::slice::from_ref(&other),
    )
    .await;
    assert_eq!(
        storage
            .message_notice_reference(&also_pending)
            .await
            .unwrap(),
        None
    );
    assert!(matches!(
        storage.lookup_message(sender.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    let original_binding = recipient.binding.clone();
    let moved = SeatBinding {
        window_id: None,
        session_id: "short-destination-other-session".into(),
        ..original_binding.clone()
    };
    relocate(storage, &mut recipient, moved, "move-short-destination").await;
    assert!(matches!(
        storage.read_message(other.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    assert!(matches!(
        storage.read_message(other.scope(), &first.id).await,
        Err(MessageError::NotFound)
    ));
    relocate(
        storage,
        &mut recipient,
        original_binding,
        "restore-short-destination",
    )
    .await;
    let page = storage
        .message_inbox(recipient.scope(), None, Some(1))
        .await
        .unwrap();
    let next = storage
        .message_inbox(recipient.scope(), page.next.as_deref(), Some(1))
        .await
        .unwrap();
    assert_eq!(next.messages[0].receipt.id, first.id);
    assert_eq!(
        storage
            .read_message(recipient.scope(), &first.id)
            .await
            .unwrap()
            .receipt,
        first
    );
    assert!(
        matches!(storage.lookup_message(sender.scope(), original).await.unwrap(),
        MessageOutcome::Recorded(receipt) if receipt.receipt == first)
    );
}

async fn formation_messages_use_each_committed_seat(storage: &Storage) {
    let node = "formation-notice-node";
    worker(storage, node, 27).await;
    let [lead, invalid, reviewer] = seed_team_with_roles(
        storage,
        "run:formation-messages",
        "owner",
        Some(TeamName::parse("formation-messages").unwrap()),
        [
            ("lead", node, 27),
            ("invalid", node, 27),
            ("reviewer", node, 27),
        ],
    )
    .await;
    let run = Run::replay(
        &storage
            .read_run_events(&lead.team())
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let command = "confirmed-formation";
    let mut tx = storage.begin_ledger_write().await.unwrap();
    try_formation_notices(
        &mut tx,
        command,
        &run,
        [
            (
                lead.placement.seat.member.clone(),
                "Coordinate this Team.".into(),
            ),
            (
                reviewer.placement.seat.member.clone(),
                "You are the reviewer.".into(),
            ),
            (invalid.placement.seat.member.clone(), String::new()),
            (
                MemberId("unseated".into()),
                "No seat for this recipient.".into(),
            ),
        ]
        .into(),
    )
    .await
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    for (recipient, expected) in [
        (&lead, "Coordinate this Team."),
        (&reviewer, "You are the reviewer."),
    ] {
        let member = &recipient.placement.seat.member;
        let id = message_id(&formation_notice_command(command, member));
        let recorded = storage.read_message(recipient.scope(), &id).await.unwrap();
        assert_eq!(recorded.body.as_deref(), Some(expected));
        assert_eq!(
            storage.formation_notice_status(command, member).await,
            "pending"
        );
    }
    for member in [&invalid.placement.seat.member, &MemberId("unseated".into())] {
        assert_eq!(
            storage.formation_notice_status(command, member).await,
            "not_registered"
        );
    }
    let reviewer_id = message_id(&formation_notice_command(
        command,
        &reviewer.placement.seat.member,
    ));
    assert!(matches!(
        storage.read_message(lead.scope(), &reviewer_id).await,
        Err(MessageError::NotFound)
    ));
}

async fn contract(storage: Storage) {
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    Box::pin(async {
        let writer = storage.begin_ledger_write().await.unwrap();
        let notices = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            storage.notice_disconnected_messages(
                &[],
                30_000,
                std::future::ready(None::<((), Vec<String>)>),
            ),
        )
        .await
        .expect("an empty sweep must not wait for the writer")
        .unwrap();
        assert!(notices.is_empty());
        writer.finish(Ok(())).await.unwrap();
    })
    .await;
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "node-a", 1).await;
    worker(&storage, "node-b", 2).await;
    same_team_members_exchange_messages(&storage).await;
    let [lead, member] = seed_team(&storage, "run:a", "owner", "node-a", 1).await;
    let [other, bystander] = seed_team(&storage, "run:b", "owner", "node-b", 2).await;
    let entry = crate::MemberEntryQuery {
        binding: &lead.binding,
        team: Some(&lead.placement.seat.run),
        team_name: None,
        authorize: None,
        allow_ended_coordinator: false,
        infer_task: false,
    };
    let select = |seats: Vec<crate::MemberPlacement>| {
        let [seat] = seats.try_into().map_err(|_| "expected one sender")?;
        Ok((seat, ()))
    };
    let mut abandoned = None;
    let refused: Result<(), _> = storage
        .prepare_entry_message(
            entry,
            lead.scope().credential,
            MessageEntryIntent::Fresh(MessageRoute::OwnCoordinator.into()),
            [0; 32],
            select,
            |_, (), id| {
                abandoned = Some(id);
                Err("proof could not be issued")
            },
        )
        .await
        .unwrap();
    assert_eq!(refused, Err("proof could not be issued"));
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &abandoned.unwrap())
            .await
            .unwrap(),
        MessageOutcome::NotRecorded
    );
    let [foreign, _] = seed_team_with_name(
        &storage,
        "run:foreign",
        "different-owner",
        "node-b",
        2,
        Some(TeamName::parse("foreign").unwrap()),
    )
    .await;

    for (sender, route, expected) in [
        (
            &member,
            MessageRoute::TeamCoordinator(other.team()),
            MessageError::CrossTeamCoordinatorRequired,
        ),
        (
            &lead,
            MessageRoute::TeamCoordinator(foreign.team()),
            MessageError::DestinationUnavailable,
        ),
        (
            &lead,
            MessageRoute::TeamCoordinator(RunId("run:missing".into())),
            MessageError::DestinationUnavailable,
        ),
    ] {
        assert_eq!(
            storage
                .prepare_message(sender.scope(), route, [0; 32])
                .await,
            Err(expected)
        );
    }
    for address in ["foreign", "missing"] {
        assert_eq!(
            storage
                .prepare_message(
                    lead.scope(),
                    MessageDestination::TeamName(TeamName::parse(address).unwrap()),
                    [0; 32],
                )
                .await,
            Err(MessageError::DestinationUnavailable)
        );
    }
    let unauthorized = MessageScope {
        credential: (ORIGIN, &[0; 32]),
        ..lead.scope()
    };
    assert_eq!(
        storage
            .prepare_message(unauthorized, MessageRoute::OwnCoordinator, [0; 32])
            .await,
        Err(MessageError::Source)
    );

    let question = send(
        &storage,
        &member,
        MessageRoute::OwnCoordinator,
        "Request a decision",
    )
    .await;
    assert_eq!(
        storage
            .read_message(lead.scope(), &question.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Request a decision")
    );
    let reply = send(
        &storage,
        &lead,
        MessageRoute::OwnMember(member.placement.seat.member.clone()),
        "Yes",
    )
    .await;
    assert_eq!(
        storage
            .read_message(member.scope(), &reply.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Yes")
    );

    let route = MessageRoute::TeamCoordinator(other.team());
    let prepared =
        existing_prepare(&storage, &lead, route.clone(), "First cross-Team Message").await;
    assert!(matches!(
        storage
            .lookup_message(lead.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Pending { .. }
    ));
    assert_eq!(
        storage
            .lookup_message(other.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );
    let checks = AtomicUsize::new(0);
    let fail_after_insert = |_: &MessagePlacement| {
        if checks.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(())
        } else {
            Err(LedgerError::SeatBindingChanged)
        }
    };
    let source = MessageScope {
        confirm_live: &fail_after_insert,
        ..lead.scope()
    };
    assert_eq!(
        storage.lookup_message(source, &prepared.command_id).await,
        Err(MessageError::Source),
        "a pending status must be withheld if the observation changes during lookup"
    );
    checks.store(0, Ordering::SeqCst);
    assert_eq!(
        storage
            .submit_message(source, &prepared.command_id, "First cross-Team Message")
            .await,
        Err(MessageError::Source)
    );
    assert!(
        storage
            .message_inbox(other.scope(), None, None)
            .await
            .unwrap()
            .messages
            .is_empty()
    );
    assert!(matches!(
        storage
            .lookup_message(lead.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Pending { .. }
    ));

    let consumed = std::sync::atomic::AtomicUsize::new(0);
    let consume = || {
        consumed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    };
    let (first, replay) = tokio::join!(
        storage.submit_entry_message(
            lead.scope(),
            &prepared.command_id,
            "First cross-Team Message",
            consume,
        ),
        storage.submit_entry_message(
            lead.scope(),
            &prepared.command_id,
            "First cross-Team Message",
            consume,
        ),
    );
    let first_write = first.unwrap();
    assert!(matches!(
        first_write.notice,
        MessageNotice::Pending {
            retrying: false,
            ..
        }
    ));
    assert_eq!(replay.unwrap(), first_write);
    let first = first_write.receipt.clone();
    assert_eq!(consumed.load(std::sync::atomic::Ordering::Relaxed), 2);
    let occurrences = |events: Vec<crate::LedgerEvent>, keep: fn(&RunTransition) -> bool| {
        events
            .iter()
            .filter(|row| {
                keep(&row.entry.event.transition)
                    && (row.entry.event_id == first.id
                        || row.entry.causation_id.as_deref() == Some(first.id.as_str()))
            })
            .count()
    };
    assert_eq!(
        occurrences(
            storage.read_run_events(&lead.team()).await.unwrap(),
            |transition| matches!(transition, RunTransition::RecordMessage { .. })
        ),
        1
    );
    assert_eq!(
        occurrences(
            storage.read_run_events(&other.team()).await.unwrap(),
            |transition| matches!(transition, RunTransition::RegisterMessageNotice { .. })
        ),
        1
    );
    let writer = storage.begin_ledger_write().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let exact = storage
            .read_message(other.scope(), &first.id)
            .await
            .unwrap();
        let page = storage
            .message_inbox(other.scope(), None, None)
            .await
            .unwrap();
        assert_eq!(exact.body.as_deref(), Some("First cross-Team Message"));
        assert_eq!(page.messages[0].receipt, exact.receipt);
    })
    .await
    .expect("both reads must finish while the writer fence is held");
    assert_eq!(
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            storage.lookup_message(lead.scope(), &prepared.command_id),
        )
        .await
        .expect("lookup must finish while the writer fence is held")
        .unwrap(),
        MessageOutcome::Recorded(Box::new(first_write.clone()))
    );
    assert_eq!(
        storage
            .lookup_message(other.scope(), &prepared.command_id)
            .await
            .unwrap(),
        storage
            .lookup_message(other.scope(), "unknown")
            .await
            .unwrap(),
        "a foreign receipt must be indistinguishable from an unknown command"
    );
    writer.finish(Ok(())).await.unwrap();
    let checks = AtomicUsize::new(0);
    let reject_after_source = |_: &MessagePlacement| {
        (checks.fetch_add(1, Ordering::Relaxed) == 0)
            .then_some(())
            .ok_or(LedgerError::SeatBindingChanged)
    };
    let changed = MessageScope {
        confirm_live: &reject_after_source,
        ..other.scope()
    };
    assert!(matches!(
        storage.read_message(changed, &first.id).await,
        Err(MessageError::Source)
    ));
    checks.store(0, Ordering::Relaxed);
    assert!(matches!(
        storage.message_inbox(changed, None, None).await,
        Err(MessageError::Source)
    ));
    storage
        .seal_message(lead.scope(), &prepared.command_id)
        .await
        .unwrap();
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Recorded(Box::new(first_write.clone()))
    );
    assert_eq!(
        storage
            .submit_message(lead.scope(), &prepared.command_id, "changed body")
            .await,
        Err(MessageError::Conflict)
    );
    assert_eq!(
        storage
            .submit_message(
                other.scope(),
                &prepared.command_id,
                "First cross-Team Message"
            )
            .await,
        Err(MessageError::OutcomeUnavailable)
    );
    for outsider in [&bystander, &foreign] {
        assert!(matches!(
            storage.read_message(outsider.scope(), &first.id).await,
            Err(MessageError::NotFound)
        ));
    }

    let second = send(&storage, &lead, route.clone(), "Second cross-Team Message").await;
    let first_page = storage
        .message_inbox(other.scope(), None, Some(1))
        .await
        .unwrap();
    assert_eq!(first_page.messages[0].receipt, second);
    let cursor = first_page.next.unwrap();
    let third = send(&storage, &lead, route.clone(), "Third cross-Team Message").await;
    let next_page = storage
        .message_inbox(other.scope(), Some(&cursor), Some(1))
        .await
        .unwrap();
    assert_eq!(next_page.messages[0].receipt, first);
    assert!(next_page.next.is_none());
    assert!(matches!(
        storage
            .message_inbox(bystander.scope(), Some(&cursor), None)
            .await,
        Err(MessageError::Page)
    ));
    assert_eq!(
        storage
            .message_inbox(other.scope(), None, Some(1))
            .await
            .unwrap()
            .messages[0]
            .receipt,
        third
    );

    // Simulate a restore that lost a body without losing its durable receipt.
    let original_body = "First cross-Team Message";
    let command = first.id.strip_prefix("message:").unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let sequence = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>("SELECT sequence FROM azami_messages WHERE command_id = $1")
            .bind(command)
            .fetch_one(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("DELETE FROM azami_message_bodies WHERE sequence = $1")
            .bind(sequence)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert!(matches!(
        storage.read_message(other.scope(), &first.id).await,
        Err(MessageError::BodyMissing)
    ));
    assert!(matches!(
        storage.message_inbox(other.scope(), None, None).await,
        Err(MessageError::BodyMissing)
    ));
    assert!(matches!(
        storage.read_message(foreign.scope(), &first.id).await,
        Err(MessageError::NotFound)
    ));
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("INSERT INTO azami_message_bodies (body, sequence) VALUES ($1, $2)")
            .bind(original_body.as_bytes())
            .bind(sequence)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let expired = existing_prepare(&storage, &lead, route.clone(), "Try after expiry").await;
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_preparations SET deadline_ms = 1 WHERE command_id = $1")
            .bind(&expired.command_id)
            .execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_messages SET expires_ms = 1 WHERE recipient_team = $1")
            .bind(&other.placement.seat.run.0)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage
            .lookup_message(member.scope(), &expired.command_id)
            .await
            .unwrap(),
        MessageOutcome::Unavailable,
    );
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &expired.command_id)
            .await
            .unwrap(),
        MessageOutcome::NotRecorded
    );
    assert_eq!(
        storage
            .submit_message(lead.scope(), &expired.command_id, "Try after expiry")
            .await,
        Err(MessageError::NotRecorded)
    );
    assert_eq!(
        storage
            .prepare_entry_message(
                entry,
                lead.scope().credential,
                MessageEntryIntent::Resume(expired.command_id.clone()),
                Sha256::digest(b"Try after expiry").into(),
                select,
                |_, (), id| Ok(id),
            )
            .await,
        Err(MessageError::OutcomeUnavailable)
    );
    assert!(
        storage
            .read_message(other.scope(), &first.id)
            .await
            .unwrap()
            .body
            .is_none()
    );
    assert_eq!(
        storage.sweep_messages_dispatching(|_| {}).await.unwrap(),
        (0, 3)
    );
    assert_eq!(
        storage
            .submit_message(lead.scope(), &expired.command_id, "Try after expiry")
            .await,
        Err(MessageError::NotRecorded)
    );
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Recorded(Box::new(first_write.clone()))
    );
    assert!(
        storage
            .read_message(other.scope(), &first.id)
            .await
            .unwrap()
            .body
            .is_none()
    );

    Box::pin(sweep_full_batch(&storage, &lead, route.clone())).await;

    let unused = existing_prepare(&storage, &lead, route.clone(), "Seal first").await;
    storage
        .seal_message(lead.scope(), &unused.command_id)
        .await
        .unwrap();
    assert_eq!(
        storage
            .submit_message(lead.scope(), &unused.command_id, "Seal first")
            .await,
        Err(MessageError::NotRecorded)
    );
    let secret = "Bearer aSyntheticFixtureValue123456";
    let rejected = existing_prepare(&storage, &lead, route.clone(), secret).await;
    assert_eq!(
        storage
            .submit_message(lead.scope(), &rejected.command_id, secret)
            .await,
        Err(MessageError::Secret)
    );

    notice_reservations(&storage, &lead, &other, &prepared).await;
    Box::pin(placement_changes(
        &storage,
        &lead,
        &other,
        &bystander,
        &first,
        route.clone(),
    ))
    .await;
    Box::pin(quotas(&storage, &lead, &other, route.clone())).await;
    let [closing, _] = seed_team(&storage, "run:closing", "owner", "node-a", 1).await;
    let closing_route = MessageRoute::TeamCoordinator(closing.team());
    let pending = existing_prepare(&storage, &lead, closing_route.clone(), "Before close").await;
    let committed = send(&storage, &lead, closing_route.clone(), "Commit first").await;
    storage
        .append_run_end_with_admission(
            &NewLedgerEvent {
                event_id: "close-message-fixture".into(),
                occurred_at: 2,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: Some("close-message-fixture".into()),
                causation_id: None,
                event: RunEvent {
                    run: closing.team(),
                    transition: RunTransition::End,
                },
            },
            &closing.actor(),
            &closing.binding,
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        storage
            .prepare_message(lead.scope(), closing_route, [0; 32])
            .await,
        Err(MessageError::DestinationUnavailable)
    );
    #[expect(
        clippy::disallowed_methods,
        reason = "reopen the same isolated fixture schema"
    )]
    let replacement = match &storage.pool {
        Pool::Sqlite(pool) => Storage::from_pool(Pool::Sqlite(
            sqlx::SqlitePool::connect_with(pool.connect_options().as_ref().clone())
                .await
                .unwrap(),
        )),
        Pool::Postgres(pool) => Storage::from_pool(Pool::Postgres(
            sqlx::PgPool::connect_with(pool.connect_options().as_ref().clone())
                .await
                .unwrap(),
        )),
    };
    let before = replacement.read_run_events(&lead.team()).await.unwrap();
    let destination_before = replacement.read_run_events(&closing.team()).await.unwrap();
    // The original command remains unrecorded after the replacement rejects it.
    assert_eq!(
        replacement
            .submit_message(lead.scope(), &pending.command_id, "Before close")
            .await,
        Err(MessageError::DestinationUnavailable)
    );
    assert_eq!(
        replacement
            .lookup_message(lead.scope(), &pending.command_id)
            .await
            .unwrap(),
        MessageOutcome::NotRecorded,
        "the closed destination must retire its uncommitted preparation"
    );
    assert_eq!(
        replacement.read_run_events(&lead.team()).await.unwrap(),
        before
    );
    assert_eq!(
        replacement.read_run_events(&closing.team()).await.unwrap(),
        destination_before,
    );
    assert_eq!(
        storage
            .read_message(lead.scope(), &committed.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Commit first")
    );
    assert!(matches!(
        storage.read_message(closing.scope(), &committed.id).await,
        Err(MessageError::Source)
    ));
    assert_eq!(
        storage
            .prepare_message(
                closing.scope(),
                MessageRoute::OwnMember(MemberId("worker".into())),
                [0; 32]
            )
            .await,
        Err(MessageError::Source)
    );
    let before_revocation = existing_prepare(&storage, &lead, route, "No replacement").await;
    storage.revoke_worker_registration("node-b").await.unwrap();
    assert_eq!(
        storage
            .submit_message(
                lead.scope(),
                &before_revocation.command_id,
                "No replacement"
            )
            .await,
        Err(MessageError::DestinationUnavailable)
    );
    assert!(matches!(
        storage.read_message(other.scope(), &first.id).await,
        Err(MessageError::Source)
    ));
    assert!(matches!(
        storage
            .message_inbox(other.scope(), Some(&cursor), None)
            .await,
        Err(MessageError::Source)
    ));
    assert!(
        storage
            .read_message(lead.scope(), &first.id)
            .await
            .unwrap()
            .body
            .is_none()
    );
    notice_scan_restores_each_team_once(&storage).await;
    Box::pin(prepare_entry_message_with_multiple_teams(&storage)).await;
    // Keep the rebind transaction futures off the stack of this shared contract.
    Box::pin(coordinator_notice_rebind_preserves_schedule(&storage)).await;
    Box::pin(rebind_writer_order(&storage)).await;
    Box::pin(short_message_references(&storage)).await;
    Box::pin(formation_messages_use_each_committed_seat(&storage)).await;
    Box::pin(cross_team_notice_receipt(&storage)).await;
    Box::pin(lookup_waits_for_a_staged_commit(&storage)).await;
    Box::pin(named_message_does_not_follow_reused_names(&storage, &lead)).await;
}

async fn named_message_does_not_follow_reused_names(storage: &Storage, lead: &Seat) {
    const BODY: &str = "Private Message for the original Team.";
    let seed = async |id: &str, name| {
        seed_team_with_name(storage, id, "owner", "node-a", 1, Some(name)).await
    };
    for selector in ["review", "coordinator", "member"] {
        let name = TeamName::parse_selector(selector).unwrap();
        let route = || MessageDestination::TeamName(name.clone());
        let original_id = format!("run:original-{selector}");
        let [coordinator, _] = seed(&original_id, name.clone()).await;
        let record = existing_prepare(storage, lead, route(), BODY).await;
        storage
            .submit_message(lead.scope(), &record.command_id, BODY)
            .await
            .unwrap();
        let pending = existing_prepare(storage, lead, route(), BODY).await;
        assert_eq!(pending.recipient.team.0, original_id, "{selector}");
        let rename = crate::TeamRename {
            run: &RunId(original_id),
            command_id: &format!("release-{selector}"),
            occurred_at: 2,
            name: &TeamName::parse(&format!("released-{selector}")).unwrap(),
            actor: &coordinator.actor(),
            seat: &coordinator.binding,
            placement_event_id: &coordinator.placement.event_id,
        };
        storage
            .rename_team_with_admission(rename, || Ok(()), None)
            .await
            .unwrap();
        let successor_id = format!("run:successor-{selector}");
        let [successor, _] = seed(&successor_id, name.clone()).await;
        let stale = storage
            .submit_message(lead.scope(), &pending.command_id, BODY)
            .await;
        assert_eq!(stale, Err(MessageError::DestinationChanged), "{selector}");
        let fresh = existing_prepare(storage, lead, route(), BODY).await;
        assert_eq!(fresh.recipient.team.0, successor_id, "{selector}");
        let inbox = storage
            .message_inbox(successor.scope(), None, None)
            .await
            .unwrap();
        assert!(inbox.messages.is_empty(), "{selector}");
    }
}

async fn prepare_entry_message_with_multiple_teams(storage: &Storage) {
    const OWNER: &str = "replay-candidate-owner";
    let [lead, peer] = seed_team(storage, "run:replay-candidate-a", OWNER, "node-a", 1).await;
    let alternate = RunId("run:replay-candidate-b".into());
    let last = RunId("run:replay-candidate-c".into());
    for team in [&alternate, &last] {
        let seats = [&lead, &peer].map(|seat| Seat {
            placement: MemberPlacement {
                seat: ActiveMemberSeat {
                    run: team.clone(),
                    ..seat.placement.seat.clone()
                },
                event_id: format!("{}-{}", team.0, seat.placement.seat.role.0),
                ..seat.placement.clone()
            },
            binding: seat.binding.clone(),
            digest: seat.digest,
        });
        seed_team_seats(storage, team, OWNER, None, &seats).await;
    }

    let first = lead.team();
    let body = "A message for the selected Team";
    let mut prepared = Vec::new();
    for (scope, chosen, candidates) in [
        (None, None, 3),
        (None, Some(&first), 3),
        (None, Some(&last), 3),
        (Some(&first), Some(&first), 1),
    ] {
        REPLAY_SAMPLE.replace(Some(ReplaySample::default()));
        let result = storage
            .prepare_entry_message(
                crate::MemberEntryQuery {
                    binding: &lead.binding,
                    team: scope,
                    team_name: None,
                    authorize: None,
                    allow_ended_coordinator: false,
                    infer_task: false,
                },
                lead.scope().credential,
                MessageEntryIntent::Fresh(
                    MessageRoute::OwnMember(peer.placement.seat.member.clone()).into(),
                ),
                Sha256::digest(body.as_bytes()).into(),
                |placements| {
                    assert_eq!(placements.len(), candidates);
                    let selected = chosen.ok_or("ambiguous senders")?;
                    let placement = placements
                        .into_iter()
                        .find(|placement| &placement.seat.run == selected)
                        .expect("the explicitly selected sender is among the verified seats");
                    Ok((placement, ()))
                },
                |placement, (), command| {
                    assert_eq!(Some(&placement.seat.run), chosen);
                    Ok(command)
                },
            )
            .await
            .unwrap();
        let sample = REPLAY_SAMPLE.take().unwrap();
        assert_eq!(sample.histories, 0);
        assert_eq!(sample.rows, 0);
        if let Some(team) = chosen {
            prepared.push((team, result.unwrap()));
        } else {
            assert_eq!(result, Err("ambiguous senders"));
        }
    }
    for (team, command) in prepared {
        let receipt = storage
            .submit_message(
                MessageScope {
                    team,
                    ..lead.scope()
                },
                &command,
                body,
            )
            .await
            .unwrap();
        assert_eq!(&receipt.receipt.recipient.team, team);
        assert_eq!(receipt.receipt.recipient.member, peer.placement.seat.member);
    }
}

async fn lookup_waits_for_a_staged_commit(storage: &Storage) {
    const BODY: &str = "A Message whose commit is still in flight";
    let node = "node-inflight-lookup";
    worker(storage, node, 96).await;
    let [sender, recipient] = seed_team(storage, "run:lookup-inflight", "owner", node, 96).await;
    let preparation = existing_prepare(
        storage,
        &sender,
        MessageRoute::OwnMember(recipient.placement.seat.member.clone()),
        BODY,
    )
    .await;
    let command = &preparation.command_id;
    let mut expire = storage.begin_ledger_write().await.unwrap();
    execute!(&mut expire, |conn| {
        sqlx::query("UPDATE azami_message_preparations SET deadline_ms = 1 WHERE command_id = $1")
            .bind(command)
            .execute(conn)
    })
    .unwrap();
    expire.finish(Ok(())).await.unwrap();

    // Stage the write as if its admission preceded expiry, while an ordinary read
    // can still see only the expired preparation.
    let mut writer = storage.begin_ledger_write().await.unwrap();
    let saved = super::preparation(&mut writer.0, command)
        .await
        .unwrap()
        .unwrap();
    let intent = decode_intent(&saved.intent).unwrap();
    let event = NewLedgerEvent {
        event_id: message_id(command),
        occurred_at: 1,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(sender.binding.node_id.clone()),
        command_id: Some(command.clone()),
        causation_id: None,
        event: RunEvent {
            run: sender.team(),
            transition: RunTransition::RecordMessage {
                by: sender.placement.seat.member.clone(),
            },
        },
    };
    record_message(
        &mut writer,
        &event,
        None,
        MessageRecord {
            command,
            now: 1,
            sender: SenderColumns::member(&intent.source.endpoint),
            recipient: &intent.recipient.endpoint,
            encoded: &saved.intent,
            body: BODY.as_bytes(),
        },
    )
    .await
    .unwrap();
    remove_preparation(&mut writer, command).await.unwrap();

    let pool = match &storage.pool {
        Pool::Sqlite(pool) => Pool::Sqlite(pool.clone()),
        Pool::Postgres(pool) => Pool::Postgres(pool.clone()),
    };
    let mut lookup_storage = Storage::from_pool(pool);
    let (diagnostics, _records, mut acquisition_started) =
        crate::writer_diagnostics::tests::recorder(4);
    lookup_storage.writer_diagnostics = diagnostics;
    let mut lookup = std::pin::pin!(lookup_storage.lookup_message(sender.scope(), command));
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::select! {
            result = &mut lookup => panic!("lookup returned before the writer resolved: {result:?}"),
            started = acquisition_started.recv() => assert!(started.is_some()),
        }
        writer.finish(Ok(())).await.unwrap();
        let MessageOutcome::Recorded(receipt) = lookup.await.unwrap() else {
            panic!("the waiting lookup must see the committed Message");
        };
        assert_eq!(receipt.receipt.id, event.event_id);
    }).await.expect("lookup must acquire the writer fence and observe the committed result");
}

async fn same_team_members_exchange_messages(storage: &Storage) {
    let [lead, sender, recipient] = seed_team_with_roles(
        storage,
        "run:peer",
        "owner",
        None,
        [
            ("lead", "node-a", 1),
            ("worker", "node-a", 1),
            ("peer", "node-a", 1),
        ],
    )
    .await;
    let notice = send(
        storage,
        &sender,
        MessageRoute::OwnMember(recipient.placement.seat.member.clone()),
        "Peer question",
    )
    .await;
    assert_eq!(notice.recipient.member, recipient.placement.seat.member);
    assert_eq!(
        storage
            .read_message(recipient.scope(), &notice.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Peer question")
    );
    assert!(matches!(
        storage.read_message(lead.scope(), &notice.id).await,
        Err(MessageError::NotFound)
    ));
    for member in [
        sender.placement.seat.member.clone(),
        MemberId("missing".into()),
    ] {
        assert_eq!(
            storage
                .prepare_message(sender.scope(), MessageRoute::OwnMember(member), [0; 32])
                .await,
            Err(MessageError::DestinationUnavailable)
        );
    }
    let own = send(
        storage,
        &lead,
        MessageRoute::OwnMember(lead.placement.seat.member.clone()),
        "Coordinator note",
    )
    .await;
    assert_eq!(MessageAuthor::Member(own.recipient), own.source);
}

async fn swap(storage: &Storage, first: &Seat, second: &Seat, command: &str) -> [Seat; 2] {
    let operator = SeatingActor::Operator {
        operator_id: "owner".into(),
    };
    let entry = |event_id: String, transition| NewLedgerEvent {
        event_id,
        occurred_at: 2,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(command.into()),
        causation_id: None,
        event: RunEvent {
            run: first.team(),
            transition,
        },
    };
    let mut tx = storage.begin_ledger_write().await.unwrap();
    append(
        tx.connection(),
        &entry(
            command.into(),
            RunTransition::SeatingPlanApplied { entries: 2 },
        ),
        Some(&operator),
        None,
        None,
    )
    .await
    .unwrap();
    let mut updated = Vec::new();
    for (from, to) in [(first, second), (second, first)] {
        let mut placement = from.placement.clone();
        let source = placement.seat.role.clone();
        placement.seat.role = to.placement.seat.role.clone();
        placement.event_id = format!("{command}-{}", placement.seat.member.0);
        append(
            tx.connection(),
            &entry(
                placement.event_id.clone(),
                RunTransition::ChangeSeat(SeatingChange::Reseat {
                    source,
                    destination: placement.seat.role.clone(),
                    member: placement.seat.member.clone(),
                    binding: from.binding.clone(),
                }),
            ),
            Some(&operator),
            None,
            None,
        )
        .await
        .unwrap();
        updated.push(Seat {
            placement,
            binding: from.binding.clone(),
            digest: from.digest,
        });
    }
    tx.finish(Ok(())).await.unwrap();
    updated.try_into().ok().unwrap()
}

async fn placement_changes(
    storage: &Storage,
    lead: &Seat,
    other: &Seat,
    bystander: &Seat,
    previous: &MessageReceipt,
    route: MessageRoute,
) {
    let pinned = existing_prepare(storage, lead, route.clone(), "Pinned to the old epoch").await;
    let notice = existing_prepare(storage, lead, route, "Optional notice before the move").await;
    let committed = storage
        .submit_message(
            lead.scope(),
            &notice.command_id,
            "Optional notice before the move",
        )
        .await
        .unwrap();
    assert!(matches!(
        committed.notice,
        MessageNotice::Pending {
            retrying: false,
            ..
        }
    ));
    let [moved, successor] = swap(storage, other, bystander, "fixture-move").await;
    let verify_old = |current: &MessagePlacement| {
        (current.epoch == other.placement.event_id && current.role == other.placement.seat.role)
            .then_some(())
            .ok_or(LedgerError::SeatBindingChanged)
    };
    let old = MessageScope {
        confirm_live: &verify_old,
        ..other.scope()
    };

    assert!(matches!(
        storage.read_message(old, &previous.id).await,
        Err(MessageError::Source)
    ));
    assert!(matches!(
        storage.read_message(successor.scope(), &previous.id).await,
        Err(MessageError::NotFound)
    ));
    assert_eq!(
        storage
            .read_message(moved.scope(), &previous.id)
            .await
            .unwrap()
            .receipt,
        *previous
    );

    let [returned, _] = swap(storage, &moved, &successor, "fixture-return").await;
    storage.sweep_messages_dispatching(|_| {}).await.unwrap();
    let mut suppressed = committed;
    suppressed.notice = MessageNotice::State("suppressed");
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &notice.command_id)
            .await
            .unwrap(),
        MessageOutcome::Recorded(Box::new(suppressed.clone())),
    );
    let delivery = format!("delivery:{}", suppressed.receipt.id);
    let offers = storage
        .message_notice_candidates(&returned.binding.node_id, "after-seat-return")
        .await
        .unwrap();
    assert!(offers.iter().all(|offer| offer.delivery.0 != delivery));
    assert_eq!(
        storage
            .read_message(returned.scope(), &suppressed.receipt.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Optional notice before the move")
    );
    assert_eq!(
        storage
            .submit_message(lead.scope(), &pinned.command_id, "Pinned to the old epoch")
            .await,
        Err(MessageError::DestinationChanged)
    );
    assert_eq!(
        storage
            .read_message(returned.scope(), &previous.id)
            .await
            .unwrap()
            .receipt,
        *previous
    );
    assert!(matches!(
        storage.read_message(old, &previous.id).await,
        Err(MessageError::Source)
    ));
    storage
        .seal_message(lead.scope(), &pinned.command_id)
        .await
        .unwrap();
}

async fn quotas(storage: &Storage, lead: &Seat, other: &Seat, route: MessageRoute) {
    // Fixture rows exercise the storage bounds without changing production values.
    for (cap, team, member) in [
        (
            64_i64,
            lead.placement.seat.run.0.as_str(),
            lead.placement.seat.member.0.as_str(),
        ),
        (4096, "fixture-team", "fixture-member"),
    ] {
        let mut tx = storage.begin_ledger_write().await.unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query("DELETE FROM azami_message_preparations").execute(conn)
        })
        .unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query(
                "WITH RECURSIVE numbers(n) AS (
                     SELECT CAST(1 AS BIGINT) UNION ALL SELECT n + 1 FROM numbers WHERE n < $1
                 ) INSERT INTO azami_message_preparations (command_id, source_team, source_member, deadline_ms, intent)
                   SELECT 'fixture-' || CAST(n AS TEXT), $2, $3, 0, '{}' FROM numbers"
            ).bind(cap - 1).bind(team).bind(member).execute(conn)
        }).unwrap();
        tx.finish(Ok(())).await.unwrap();
        let last = existing_prepare(storage, lead, route.clone(), "Last slot").await;
        assert_eq!(
            storage
                .prepare_message(lead.scope(), route.clone(), [0; 32])
                .await,
            Err(MessageError::Capacity)
        );
        storage
            .seal_message(lead.scope(), &last.command_id)
            .await
            .unwrap();
        existing_prepare(storage, lead, route.clone(), "Freed slot").await;
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("DELETE FROM azami_message_preparations").execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_body_usage SET bytes = 1073741823 WHERE team = '' AND member = ''")
            .execute(conn)
    }).unwrap();
    tx.finish(Ok(())).await.unwrap();

    let a = existing_prepare(storage, lead, route.clone(), "a").await;
    let b = existing_prepare(storage, lead, route.clone(), "b").await;
    let (a, b) = tokio::join!(
        storage.submit_message(lead.scope(), &a.command_id, "a"),
        storage.submit_message(lead.scope(), &b.command_id, "b"),
    );
    assert!(matches!(
        (a, b),
        (Ok(_), Err(MessageError::Capacity)) | (Err(MessageError::Capacity), Ok(_))
    ));
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_body_usage SET bytes = 0 WHERE team = '' AND member = ''")
            .execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query(
            "UPDATE azami_message_body_usage SET bytes = 67108864 WHERE team = $1 AND member = $2",
        )
        .bind(&other.placement.seat.run.0)
        .bind(&other.placement.seat.member.0)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let cap = existing_prepare(storage, lead, route.clone(), "Recipient full").await;
    let sealing = tokio::sync::Notify::new();
    let checks = AtomicUsize::new(0);
    let confirm = |_: &MessagePlacement| {
        if checks.fetch_add(1, Ordering::SeqCst) == 1 {
            sealing.notify_one();
        }
        Ok(())
    };
    let reject = storage.submit_message(
        MessageScope {
            confirm_live: &confirm,
            ..lead.scope()
        },
        &cap.command_id,
        "Recipient full",
    );
    let delayed = async {
        sealing.notified().await;
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let server_bytes = query!(&mut tx, |conn| {
            sqlx::query_scalar::<_, i64>(
                "SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = ''",
            )
            .fetch_one(conn)
        })
        .unwrap();
        assert_eq!(
            server_bytes, 0,
            "recipient rejection must roll back the Server charge"
        );
        execute!(&mut tx, |conn| {
            sqlx::query(
                "UPDATE azami_message_body_usage SET bytes = 0 WHERE team = $1 AND member = $2",
            )
            .bind(&other.placement.seat.run.0)
            .bind(&other.placement.seat.member.0)
            .execute(conn)
        })
        .unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query("UPDATE azami_messages SET accepted_ms = 1").execute(conn)
        })
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
        storage
            .submit_message(lead.scope(), &cap.command_id, "Recipient full")
            .await
    };
    let (rejected, delayed) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(reject, delayed)
    })
    .await
    .expect("the rejected write must release its writer fence");
    assert_eq!(rejected, Err(MessageError::Capacity));
    assert_eq!(delayed, Err(MessageError::NotRecorded));
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &cap.command_id)
            .await
            .unwrap(),
        MessageOutcome::NotRecorded,
    );
    // Ordinary coordination sends bursts. None may be refused or lose its notice.
    for _ in 0..70 {
        let prepared = existing_prepare(storage, lead, route.clone(), "Burst").await;
        let written = storage
            .submit_message(lead.scope(), &prepared.command_id, "Burst")
            .await
            .unwrap();
        assert!(
            matches!(written.notice, MessageNotice::Pending { .. }),
            "{written:?}"
        );
    }
}

async fn notice_scan_restores_each_team_once(storage: &Storage) {
    use crate::ledger::member_discovery_tests::counted;

    let node = "notice-scan-node";
    worker(storage, node, 3).await;
    let [a, _] = seed_team(storage, "run:notice-a", "owner", node, 3).await;
    let [b, _] = seed_team(storage, "run:notice-b", "owner", node, 3).await;
    let mut messages = Vec::new();
    for (source, recipient) in [(&b, &a), (&a, &b), (&b, &a)] {
        messages.push(
            send(
                storage,
                source,
                MessageRoute::TeamCoordinator(recipient.team()),
                "Notice",
            )
            .await
            .id,
        );
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let deadline = database_time_ms(&mut tx).await.unwrap() + 300_000;
    for (offset, id) in messages.iter().enumerate() {
        execute!(&mut tx, |conn| {
            sqlx::query("UPDATE azami_message_notices SET deadline_ms = $1 WHERE delivery_id = $2")
                .bind(deadline + offset as i64)
                .bind(format!("delivery:{id}"))
                .execute(conn)
        })
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();

    let (offers, restores) = counted(storage.message_notice_candidates(node, "generation")).await;
    let offers = offers.unwrap();
    assert_eq!(restores, 2);
    assert_eq!(
        offers
            .iter()
            .map(|offer| &offer.message_id)
            .collect::<Vec<_>>(),
        messages.iter().collect::<Vec<_>>()
    );
    assert!(offers.iter().all(|offer| offer.attempt == 1));

    let scan = || storage.message_notice_candidates(node, "generation");
    let (same, restores) = counted(scan()).await;
    assert_eq!(restores, 0);
    assert_eq!(same.unwrap().len(), 3);

    // The projection deadline can change without an Event advancing the Team.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_notices SET deadline_ms = 1 WHERE delivery_id = $1")
            .bind(&offers[0].delivery.0)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let (remaining, restores) = counted(scan()).await;
    assert_eq!(restores, 0);
    assert_eq!(
        remaining
            .unwrap()
            .into_iter()
            .map(|offer| offer.message_id)
            .collect::<Vec<_>>(),
        messages[1..]
    );

    let mut tx = storage.begin_ledger_write().await.unwrap();
    append(
        tx.connection(),
        &NewLedgerEvent {
            event_id: "notice-scan-new-event".into(),
            occurred_at: deadline,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: None,
            causation_id: None,
            event: RunEvent {
                run: a.team(),
                transition: RunTransition::RecordMessage {
                    by: a.placement.seat.member.clone(),
                },
            },
        },
        None,
        None,
        None,
    )
    .await
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let (remaining, restores) = counted(scan()).await;
    assert_eq!(restores, 1);
    assert_eq!(remaining.unwrap().len(), 2);

    storage.revoke_worker_registration(node).await.unwrap();
    let (none, restores) = counted(scan()).await;
    assert_eq!(restores, 0);
    assert!(none.unwrap().is_empty());
    storage.sweep_messages_dispatching(|_| {}).await.unwrap();
    let mut tx = storage.begin_ledger_read().await.unwrap();
    for (offer, state) in offers.iter().zip(["expired", "suppressed", "suppressed"]) {
        let actual: String = query!(&mut tx, |conn| {
            sqlx::query_scalar("SELECT state FROM azami_message_notices WHERE delivery_id = $1")
                .bind(&offer.delivery.0)
                .fetch_one(conn)
        })
        .unwrap();
        assert_eq!(actual, state);
    }
    tx.finish(Ok(())).await.unwrap();
}

async fn cross_team_notice_receipt(storage: &Storage) {
    use azami_formation::{
        DeliveryBindEvidence, DeliveryHookEvidence, DeliveryId, DeliveryInputBinding,
        DeliveryReceiptRecord, DeliveryReceiptSource, DeliveryReceiptStage, TransitionError,
    };

    const BODY: &str = "Cross-Team Message with a delayed receipt";
    const GENERATION: &str = "cross-team-generation";
    worker(storage, "node-notice-source", 94).await;
    worker(storage, "node-notice-target", 95).await;
    let [sender, _] = seed_team(
        storage,
        "run:notice-source",
        "owner",
        "node-notice-source",
        94,
    )
    .await;
    let [recipient, _] = seed_team(
        storage,
        "run:notice-target",
        "owner",
        "node-notice-target",
        95,
    )
    .await;
    let prepared = existing_prepare(
        storage,
        &sender,
        MessageRoute::TeamCoordinator(recipient.team()),
        BODY,
    )
    .await;
    let command = &prepared.command_id;
    let first = storage
        .submit_message(sender.scope(), command, BODY)
        .await
        .unwrap();
    assert!(matches!(first.notice, MessageNotice::Pending { .. }));
    let submit = || storage.submit_message(sender.scope(), command, BODY);
    let lookup = || storage.lookup_message(sender.scope(), command);
    let recorded_range = || async {
        let mut read = storage.begin_ledger_read().await.unwrap();
        let range = crate::ledger::recorded_range(read.connection(), command).await;
        read.finish(range).await.unwrap().unwrap()
    };

    let range = recorded_range().await;
    assert_eq!(range.run_id, sender.team().0);
    let delivery = DeliveryId(format!("delivery:{}", first.receipt.id));
    let recipient_history = || {
        let team = recipient.team();
        async move { storage.read_run_events(&team).await.unwrap() }
    };
    let node = &recipient.binding.node_id;
    let session = &recipient.binding.session_id;
    let credential = (ORIGIN, &recipient.digest);
    let offer = storage
        .message_notice_candidates(node, GENERATION)
        .await
        .unwrap()
        .into_iter()
        .find(|offer| offer.delivery == delivery)
        .unwrap();
    assert!(
        storage
            .reserve_message_notice(&offer, GENERATION, credential, || Ok(()))
            .await
            .unwrap()
    );
    let evidence = |id: &str, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 5,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(node.clone()),
        command_id: Some(id.into()),
        causation_id: Some(delivery.0.clone()),
        event: RunEvent {
            run: recipient.team(),
            transition,
        },
    };
    let bind = evidence(
        &format!("worker-bind:{}:{GENERATION}:{}", delivery.0, offer.attempt),
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: DeliveryBindEvidence::NativeHook {
                session_id: session.clone(),
                token_digest: [23; 32],
                native_session_id: Some("cross-team-native".into()),
            },
        },
    );
    storage
        .append_worker_delivery_evidence_with_reference(
            &bind,
            Some(GENERATION),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    let begin = |confirm: fn(Option<&SeatBinding>) -> Result<(), LedgerError>| {
        storage.append_delivery_input_with_guard(
            &delivery,
            node,
            DeliveryInputBinding {
                generation: GENERATION,
                expected_session_id: session,
                bind_event_id: &bind.event_id,
            },
            (1_000, 0),
            Some(credential),
            move |destination, _| async move {
                confirm(destination.as_ref())?;
                Ok(Some(()))
            },
        )
    };

    // Reject at the final guard, after the admission and queue update were staged.
    let before_begin = recipient_history().await;
    assert_eq!(
        begin(|_| Err(LedgerError::SeatBindingChanged)).await,
        Err(LedgerError::SeatBindingChanged)
    );
    assert_eq!(recipient_history().await, before_begin);
    assert_eq!(
        lookup().await.unwrap(),
        MessageOutcome::Recorded(Box::new(first.clone()))
    );

    // Discard the successful reply. The durable grant alone identifies the outcome.
    let _lost_reply = begin(|_| Ok(())).await.unwrap().unwrap();
    let after_begin = recipient_history().await;
    let admission = after_begin.last().unwrap();
    assert_eq!(after_begin.len(), before_begin.len() + 1);
    assert_eq!(
        admission.entry.event_id,
        format!("delivery-input:{}", delivery.0)
    );
    assert_eq!(admission.entry.command_id, None);
    assert_eq!(
        admission.entry.causation_id.as_deref(),
        Some(bind.event_id.as_str())
    );
    assert!(matches!(
        &admission.entry.event.transition,
        RunTransition::AdmitDeliveryInput { delivery: admitted, admission }
            if admitted == &delivery
                && admission.generation == GENERATION
                && admission.bind_event_id == bind.event_id
    ));
    assert_eq!(
        begin(|_| panic!("an existing admission cannot issue another grant")).await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputAlreadyAdmitted
        ))
    );
    assert_eq!(recipient_history().await, after_begin);
    let mut expected = first.clone();
    expected.notice = MessageNotice::State("input_unknown");
    assert_eq!(
        lookup().await.unwrap(),
        MessageOutcome::Recorded(Box::new(expected.clone()))
    );
    assert_eq!(submit().await.unwrap(), expected);

    let receipt_id = "cross-team-notice-late-receipt";
    let receipt = evidence(
        receipt_id,
        RunTransition::RecordDeliveryReceipt {
            delivery: delivery.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: receipt_id.into(),
                occurred_at: 5,
                source_at: None,
                stage: DeliveryReceiptStage::TurnStarted,
                source: DeliveryReceiptSource::AgentHook,
                after_run_end: false,
            },
            hook_evidence: Some(DeliveryHookEvidence {
                session_id: "cross-team-native".into(),
                token_digest: [23; 32],
            }),
            owned_evidence: None,
        },
    );
    storage
        .append_worker_delivery_evidence_with_reference(
            &receipt,
            Some(GENERATION),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    let with_receipt = recipient_history().await;
    assert_eq!(with_receipt.len(), after_begin.len() + 1);
    expected.notice = MessageNotice::State("turn_started");
    assert_eq!(
        lookup().await.unwrap(),
        MessageOutcome::Recorded(Box::new(expected.clone()))
    );
    assert_eq!(submit().await.unwrap(), expected);
    assert_eq!(recipient_history().await, with_receipt);
    let retried = recorded_range().await;
    assert_eq!(
        (
            retried.run_id,
            retried.first_sequence,
            retried.last_sequence
        ),
        (range.run_id, range.first_sequence, range.last_sequence)
    );
}

async fn notice_reservations(
    storage: &Storage,
    lead: &Seat,
    recipient: &Seat,
    prepared: &MessagePreparation,
) {
    let message = message_id(&prepared.command_id);
    let delivery = format!("delivery:{message}");
    let delivery_id = &delivery;
    let find_offer = |generation| async move {
        storage
            .message_notice_candidates(&recipient.binding.node_id, generation)
            .await
            .unwrap()
            .into_iter()
            .find(|candidate| &candidate.delivery.0 == delivery_id)
    };
    let first = find_offer("round-one").await.unwrap();
    assert_eq!(first.message_id, message);
    assert_eq!(first.destination, recipient.binding);
    let reserve =
        || storage.reserve_message_notice(&first, "round-one", (ORIGIN, &[66; 32]), || Ok(()));
    let (left, right) = tokio::join!(reserve(), reserve());
    assert_ne!(
        left.unwrap(),
        right.unwrap(),
        "only one first reservation can commit"
    );
    assert!(find_offer("round-one").await.is_none());
    let recovered = find_offer("round-two")
        .await
        .expect("unadmitted notice is rediscovered");
    assert_eq!(first.delivery, recovered.delivery);
    assert!(
        storage
            .reserve_message_notice(&recovered, "round-two", (ORIGIN, &[66; 32]), || Ok(()))
            .await
            .unwrap()
    );

    let mut warm = storage.begin_ledger_write().await.unwrap();
    warm.0
        .current_writer_history(&recipient.team())
        .await
        .unwrap();
    warm.finish(Ok(())).await.unwrap();
    let retry = || {
        storage.retry_message_notice(
            &recovered.delivery,
            (&recipient.binding.node_id, "round-two"),
            recovered.attempt,
            true,
            (ORIGIN, &[66; 32]),
            || Ok(()),
        )
    };
    let before_retry = storage.read_run_events(&recipient.team()).await.unwrap();
    let (retried, _, rows) = crate::ledger::member_discovery_tests::counted_rows(retry()).await;
    let retried = retried
        .unwrap()
        .expect("unadmitted notice records the store failure");
    assert!(rows <= 1, "notice retry decoded {rows} history rows");
    let (repeated, _, rows) = crate::ledger::member_discovery_tests::counted_rows(retry()).await;
    assert_eq!(repeated, Ok(Some(retried.clone())));
    assert!(
        rows <= 1,
        "repeated notice retry decoded {rows} history rows"
    );
    let after_retry = storage.read_run_events(&recipient.team()).await.unwrap();
    assert_eq!(&after_retry[..before_retry.len()], before_retry.as_slice());
    assert_eq!(after_retry.len(), before_retry.len() + 1);
    assert_eq!(after_retry.last().unwrap().entry.event_id, retried);
    let MessageOutcome::Recorded(waiting) = storage
        .lookup_message(lead.scope(), &prepared.command_id)
        .await
        .unwrap()
    else {
        panic!("retry must preserve the Message receipt");
    };
    assert!(matches!(
        waiting.notice,
        MessageNotice::Pending {
            retrying: true,
            codex_thread_missing: true,
            ..
        }
    ));

    let before = storage.read_run_events(&recipient.team()).await.unwrap();
    let run = Run::replay(
        &before
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let (attempt, retry_at) = run.message_notice_attempt(&recovered.delivery).unwrap();
    let offer = message_notices::NOTICE_TEST_CLOCK
        .scope(retry_at - 1, find_offer("round-three"))
        .await
        .expect("discovery must retain a notice that becomes due before reservation");
    assert_eq!(offer.attempt, attempt);
    assert!(
        !message_notices::NOTICE_TEST_CLOCK
            .scope(
                retry_at - 1,
                storage.reserve_message_notice(&offer, "round-three", (ORIGIN, &[66; 32]), || {
                    panic!("an early reservation must not reach the live check")
                }),
            )
            .await
            .unwrap()
    );
    assert_eq!(
        message_notices::NOTICE_TEST_CLOCK
            .scope(
                retry_at,
                storage.reserve_message_notice(&offer, "round-three", (ORIGIN, &[66; 32]), || {
                    // Observe the admitted reservation path and roll it back so
                    // the same notice can still exercise expiry below.
                    Err(LedgerError::WorkerDeliveryConnectionExpired)
                }),
            )
            .await,
        Err(LedgerError::WorkerDeliveryConnectionExpired)
    );
    assert_eq!(
        storage.read_run_events(&recipient.team()).await.unwrap(),
        before
    );

    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_notices SET deadline_ms = 1 WHERE delivery_id = $1")
            .bind(&delivery)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    storage.sweep_messages_dispatching(|_| {}).await.unwrap();
    assert!(find_offer("round-three").await.is_none());
    let MessageOutcome::Recorded(current) = storage
        .lookup_message(lead.scope(), &prepared.command_id)
        .await
        .unwrap()
    else {
        panic!("expiry must preserve the Message receipt");
    };
    assert_eq!(current.receipt.id, message);
    assert_eq!(
        current.notice,
        MessageNotice::State("expired_codex_thread_missing")
    );
}

async fn sweep_full_batch(storage: &Storage, lead: &Seat, route: MessageRoute) {
    let live = send(storage, lead, route.clone(), "keep this").await;
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let source = current_message_source(&mut tx.0, lead.scope())
        .await
        .unwrap();
    let body = "é".as_bytes();
    for index in 0..CLEANUP_BATCH + 2 {
        let command = format!("sweep-full-{index}");
        let intent = Intent {
            recipient: MessagePlacement {
                endpoint: MessageEndpoint {
                    team: RunId("run:sweep-fixture".into()),
                    member: MemberId(format!("recipient-{index}")),
                },
                ..source.clone()
            },
            source: source.clone(),
            route: route.clone(),
            name: None,
            digest: intent_digest(&command, Sha256::digest(body).into()),
        };
        let event = NewLedgerEvent {
            event_id: message_id(&command),
            occurred_at: 1,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: Some(command.clone()),
            causation_id: None,
            event: RunEvent {
                run: lead.team(),
                transition: RunTransition::RecordMessage {
                    by: source.endpoint.member.clone(),
                },
            },
        };
        let sequence = append(tx.connection(), &event, None, None, None)
            .await
            .unwrap();
        record_command_range(tx.connection(), &command, &event.event.run, &[sequence])
            .await
            .unwrap();
        charge_body(&mut tx, &intent.recipient.endpoint, body.len() as i64)
            .await
            .unwrap();
        insert_message(
            &mut tx,
            sequence,
            MessageRecord {
                command: &command,
                now: 1,
                sender: SenderColumns::member(&intent.source.endpoint),
                recipient: &intent.recipient.endpoint,
                encoded: &encode(&intent).unwrap(),
                body,
            },
        )
        .await
        .unwrap();
    }
    // Force a refund failure after expiry selection. The whole batch must
    // remain available when the transaction rolls back.
    execute!(&mut tx, |conn| {
        sqlx::query(
            "UPDATE azami_message_body_usage SET bytes = 0
                     WHERE team = 'run:sweep-fixture' AND member = 'recipient-0'",
        )
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage.sweep_messages_dispatching(|_| {}).await,
        Err(MessageError::Storage)
    );

    let mut tx = storage.begin_ledger_write().await.unwrap();
    let rows = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM azami_message_bodies b
            JOIN azami_messages m ON b.sequence = m.sequence WHERE m.recipient_team = 'run:sweep-fixture'")
            .fetch_one(conn)
    }).unwrap();
    assert_eq!(rows, CLEANUP_BATCH + 2);
    assert_eq!(pending_sweep(&mut tx).await, CLEANUP_BATCH + 2);
    execute!(&mut tx, |conn| {
        sqlx::query(
            "UPDATE azami_message_body_usage SET bytes = $1
                     WHERE team = 'run:sweep-fixture' AND member = 'recipient-0'",
        )
        .bind(body.len() as i64)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    assert_eq!(
        storage.sweep_messages_dispatching(|_| {}).await.unwrap(),
        (0, CLEANUP_BATCH as u64)
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert_eq!(pending_sweep(&mut tx).await, 2);
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage.sweep_messages_dispatching(|_| {}).await.unwrap(),
        (0, 2)
    );
    assert_eq!(
        storage.sweep_messages_dispatching(|_| {}).await.unwrap(),
        (0, 0)
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert_eq!(pending_sweep(&mut tx).await, 0);
    let outstanding = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM azami_message_body_usage
            WHERE team = 'run:sweep-fixture' AND bytes <> 0",
        )
        .fetch_one(conn)
    })
    .unwrap();
    let total = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = ''",
        )
        .fetch_one(conn)
    })
    .unwrap();
    let bytes = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT CAST(COALESCE(SUM(length(body)), 0) AS BIGINT) FROM azami_message_bodies",
        )
        .fetch_one(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(outstanding, 0);
    assert_eq!(total, bytes);

    assert_eq!(
        storage
            .read_message(lead.scope(), &live.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("keep this")
    );
}

async fn pending_sweep(tx: &mut LedgerWriteTx) -> i64 {
    let sql = format!("SELECT COUNT(*) FROM ({MESSAGE_SWEEP_BATCH}) AS batch");
    query!(tx, |conn| {
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(BODY_MS + 1)
            .bind(i64::MAX)
            .fetch_one(conn)
    })
    .unwrap()
}

// The debug build polls several nested ledger futures on this test thread.
fn run_message_contract<F: Future<Output = ()>>(work: impl FnOnce() -> F + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(work());
        })
        .unwrap()
        .join()
        .unwrap();
}

async fn coordinator_notice_rebind_preserves_schedule(storage: &Storage) {
    use crate::{MemberRebind, RebindAuthority, ledger::append_worker_event_in_write};
    use azami_formation::{
        DeliveryHookEvidence, DeliveryId, DeliveryInputBinding, DeliveryReceiptRecord,
        DeliveryReceiptSource, DeliveryReceiptStage,
    };

    let node = "node-coordinator-rebind";
    worker(storage, node, 91).await;
    let [lead, member] = seed_team(storage, "run:rebound-notices", "owner", node, 91).await;
    let pending = send(storage, &member, MessageRoute::OwnCoordinator, "Pending").await;
    let expired = send(storage, &member, MessageRoute::OwnCoordinator, "Expired").await;
    let bodyless = send(storage, &member, MessageRoute::OwnCoordinator, "Bodyless").await;
    // Use a multibyte body at the Message size limit.
    let admitted_body = "é".repeat(azami_formation::message::MESSAGE_BODY_LIMIT / 2);
    let admitted = send(
        storage,
        &member,
        MessageRoute::OwnCoordinator,
        &admitted_body,
    )
    .await;
    let delivery = |message: &MessageReceipt| DeliveryId(format!("delivery:{}", message.id));
    let pending_id = delivery(&pending);
    let admitted_id = delivery(&admitted);
    let offers = storage
        .message_notice_candidates(node, "old-generation")
        .await
        .unwrap();
    let offer = offers
        .iter()
        .find(|offer| offer.delivery == pending_id)
        .unwrap();
    assert!(
        storage
            .reserve_message_notice(offer, "old-generation", (ORIGIN, &member.digest), || Ok(()))
            .await
            .unwrap()
    );
    let team = lead.team();
    let evidence = DeliveryHookEvidence {
        session_id: lead.binding.session_id.clone(),
        token_digest: [19; 32],
    };
    let fixture_event = |id: &str, delivery: &DeliveryId, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 5,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(lead.binding.node_id.clone()),
        command_id: Some(id.into()),
        causation_id: Some(delivery.0.clone()),
        event: RunEvent {
            run: team.clone(),
            transition,
        },
    };
    // Seed an elapsed retry so the handoff preserves its schedule without
    // waiting for a real database clock.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    append_worker_event_in_write(
        &mut tx,
        &fixture_event(
            "elapsed-notice-retry",
            &pending_id,
            RunTransition::RetryMessageNotice {
                delivery: pending_id.clone(),
                generation: "old-generation".into(),
                attempt: 1,
                retry_at_ms: 1,
                codex_thread_missing: false,
            },
        ),
    )
    .await
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let admitted_offer = offers
        .iter()
        .find(|offer| offer.delivery == admitted_id)
        .unwrap();
    assert!(
        storage
            .reserve_message_notice(
                admitted_offer,
                "old-generation",
                (ORIGIN, &member.digest),
                || Ok(())
            )
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .admitted_message_notice_body(&admitted_id, node)
            .await
            .unwrap(),
        None
    );
    let bind = fixture_event(
        &format!("worker-bind:{}:old-generation:1", admitted_id.0),
        &admitted_id,
        RunTransition::BindDeliverySession {
            delivery: admitted_id.clone(),
            evidence: azami_formation::DeliveryBindEvidence::native(
                evidence.clone(),
                Some("fixture-native-session".into()),
            ),
        },
    );
    storage
        .append_worker_delivery_evidence_with_reference(
            &bind,
            Some("old-generation"),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let deadline: i64 = query!(&mut tx, |connection| sqlx::query_scalar::<_, i64>(
        "SELECT deadline_ms FROM azami_message_notices WHERE delivery_id = $1"
    )
    .bind(&admitted_id.0)
    .fetch_one(connection))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let admission = storage
        .append_delivery_input_with_credential(
            &admitted_id,
            &lead.binding.node_id,
            DeliveryInputBinding {
                generation: "old-generation",
                expected_session_id: &lead.binding.session_id,
                bind_event_id: &bind.event_id,
            },
            (600_000, 0),
            Some((ORIGIN, &member.digest)),
            |_| Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
    let admitted_at = storage
        .read_run_events(&team)
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.entry.event_id == admission.event_id)
        .unwrap()
        .entry
        .occurred_at;
    assert_eq!(
        admission.validity_ms,
        u64::try_from(deadline - admitted_at).unwrap()
    );

    assert_eq!(
        storage
            .admitted_message_notice_body(&admitted_id, node)
            .await
            .unwrap()
            .map(|(body, _)| body)
            .as_deref(),
        Some(admitted_body.as_str())
    );
    assert_eq!(
        storage
            .admitted_message_notice_body(&admitted_id, "different-node")
            .await
            .unwrap(),
        None
    );
    for (set_expiry, reset_expiry) in [
        (
            "UPDATE azami_message_notices SET deadline_ms = $1 WHERE delivery_id = $2",
            "SELECT deadline_ms FROM azami_message_notices WHERE delivery_id = $1",
        ),
        (
            "UPDATE azami_messages SET expires_ms = $1 WHERE command_id = (SELECT command_id FROM azami_message_notices WHERE delivery_id = $2)",
            "SELECT expires_ms FROM azami_messages WHERE command_id = (SELECT command_id FROM azami_message_notices WHERE delivery_id = $1)",
        ),
    ] {
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let original: i64 = query!(&mut tx, |connection| sqlx::query_scalar::<_, i64>(
            sqlx::AssertSqlSafe(reset_expiry)
        )
        .bind(&admitted_id.0)
        .fetch_one(connection))
        .unwrap();
        let now = crate::ledger::database_time_ms(&mut tx).await.unwrap();
        execute!(&mut tx, |connection| sqlx::query(sqlx::AssertSqlSafe(
            set_expiry
        ))
        .bind(now + 10_000)
        .bind(&admitted_id.0)
        .execute(connection))
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
        let (_, remaining) = storage
            .admitted_message_notice_body(&admitted_id, node)
            .await
            .unwrap()
            .unwrap();
        assert!(
            (1..=10_000).contains(&remaining),
            "unexpected private body lease {remaining}"
        );
        let mut tx = storage.begin_ledger_write().await.unwrap();
        execute!(&mut tx, |connection| sqlx::query(sqlx::AssertSqlSafe(
            set_expiry
        ))
        .bind(1_i64)
        .bind(&admitted_id.0)
        .execute(connection))
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
        assert!(
            storage
                .admitted_message_notice_body(&admitted_id, node)
                .await
                .unwrap()
                .is_none()
        );
        let mut tx = storage.begin_ledger_write().await.unwrap();
        execute!(&mut tx, |connection| sqlx::query(sqlx::AssertSqlSafe(
            set_expiry
        ))
        .bind(original)
        .bind(&admitted_id.0)
        .execute(connection))
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    for (sql, arg) in [
        (
            "UPDATE azami_message_notices SET deadline_ms = 1 WHERE delivery_id = $1",
            delivery(&expired).0,
        ),
        (
            "DELETE FROM azami_message_bodies WHERE sequence IN (SELECT m.sequence FROM azami_messages m JOIN azami_message_notices n USING (command_id) WHERE n.delivery_id = $1)",
            delivery(&bodyless).0,
        ),
    ] {
        execute!(&mut tx, |connection| sqlx::query(sql)
            .bind(&arg)
            .execute(connection))
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();

    let recipient = &lead.placement.seat.member;
    let authority = || RebindAuthority::EnrolledCoordinator {
        origin: ORIGIN,
        digest: &lead.digest,
    };
    let destination = SeatBinding {
        window_id: None,
        session_id: "replacement".into(),
        ..lead.binding.clone()
    };
    assert!(matches!(
        storage
            .read_rebind_placement(&team, &authority(), &member.placement.seat.member)
            .await,
        Err(LedgerError::RunActorRequired)
    ));
    let (before, _) = storage
        .read_rebind_placement(&team, &authority(), recipient)
        .await
        .unwrap();
    let retry = before.message_notice_attempt(&pending_id).unwrap();
    assert_eq!(retry.0, 2);
    let command = |command_id| MemberRebind {
        run: &team,
        member: recipient,
        previous_placement: &lead.placement.event_id,
        destination: &destination,
        binding_revision: "replacement-revision",
        command_id,
        occurred_at: 10,
    };
    assert!(matches!(
        storage
            .rebind_member_with_delivery(
                command("rejected-rebind"),
                authority(),
                crate::RebindDelivery::Native,
                {
                    let confirm = async |_| Ok(((), Err(LedgerError::TargetSessionIneligible)));
                    async move |binding, _| {
                        let (guard, checked) = confirm(binding).await?;
                        Ok((guard, checked.map(|()| None)))
                    }
                }
            )
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    let outcome = storage
        .rebind_member_with_delivery(
            command("confirmed-rebind"),
            authority(),
            crate::RebindDelivery::Native,
            async |_, _| Ok(((), Ok(None))),
        )
        .await
        .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let handoffs: Vec<_> = rows
        .iter()
        .filter_map(|row| match &row.entry.event.transition {
            RunTransition::RebindMessageNotice {
                delivery,
                predecessor,
                ..
            } => Some((delivery, predecessor)),
            _ => None,
        })
        .collect();
    let [(successor, predecessor)] = handoffs.as_slice() else {
        panic!("exactly one notice remains eligible");
    };
    assert_eq!(*predecessor, &pending_id);
    assert_eq!(
        outcome.projection.message_notice_attempt(successor),
        Some(retry)
    );
    assert_eq!(
        outcome.projection.message_notice_destination(successor),
        Some(&destination)
    );
    assert!(
        !storage
            .reserve_message_notice(offer, "stale-generation", (ORIGIN, &member.digest), || Ok(
                ()
            ))
            .await
            .unwrap()
    );
    let late = fixture_event(
        "late-original-notice-receipt",
        &admitted_id,
        RunTransition::RecordDeliveryReceipt {
            delivery: admitted_id.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: "late-original-notice-receipt".into(),
                occurred_at: 5,
                source_at: None,
                stage: DeliveryReceiptStage::TurnStarted,
                source: DeliveryReceiptSource::AgentHook,
                after_run_end: false,
            },
            owned_evidence: None,
            hook_evidence: Some(DeliveryHookEvidence {
                session_id: "fixture-native-session".into(),
                ..evidence
            }),
        },
    );
    let mut wrong = late.clone();
    let RunTransition::RecordDeliveryReceipt {
        hook_evidence: Some(wrong_hook),
        ..
    } = &mut wrong.event.transition
    else {
        unreachable!("fixture requires a native hook Receipt");
    };
    wrong_hook.session_id.clone_from(&destination.session_id);
    assert!(matches!(
        storage
            .append_worker_delivery_evidence_with_reference(
                &wrong,
                Some("old-generation"),
                None,
                true,
                (false, None, None),
                || Ok(())
            )
            .await,
        Err(LedgerError::DeliveryTransition(
            azami_formation::TransitionError::InvalidReceiptEvidence
        ))
    ));
    for _ in 0..2 {
        storage
            .append_worker_delivery_evidence_with_reference(
                &late,
                Some("old-generation"),
                None,
                true,
                (false, None, None),
                || Ok(()),
            )
            .await
            .unwrap();
    }
    let current = Run::replay(
        &storage
            .read_run_events(&team)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(current.delivery_receipts(&admitted_id).len(), 1);
    assert!(current.delivery_receipts(successor).is_empty());

    let reserve_and_bind = async |id: &DeliveryId, generation: &str, binding: &SeatBinding| {
        let offer = storage
            .message_notice_candidates(node, generation)
            .await
            .unwrap()
            .into_iter()
            .find(|offer| &offer.delivery == id)
            .unwrap();
        assert_eq!(offer.message_id, pending.id);
        assert_eq!(&offer.destination, binding);
        assert!(
            storage
                .reserve_message_notice(&offer, generation, (ORIGIN, &member.digest), || Ok(()))
                .await
                .unwrap()
        );
        let bind = fixture_event(
            &format!("worker-bind:{}:{generation}:{}", id.0, offer.attempt),
            id,
            RunTransition::BindDeliverySession {
                delivery: id.clone(),
                evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                    session_id: binding.session_id.clone(),
                    token_digest: [23; 32],
                    native_session_id: Some(generation.into()),
                },
            },
        );
        storage
            .append_worker_delivery_evidence_with_reference(
                &bind,
                Some(generation),
                None,
                false,
                (false, None, None),
                || Ok(()),
            )
            .await
            .unwrap();
        bind.event_id
    };
    let middle_bind = reserve_and_bind(successor, "middle-generation", &destination).await;
    let (_, current_event) = storage
        .read_rebind_placement(&team, &authority(), recipient)
        .await
        .unwrap();
    let final_destination = SeatBinding {
        window_id: None,
        session_id: "final-session".into(),
        ..destination.clone()
    };
    storage
        .rebind_member_with_delivery(
            MemberRebind {
                previous_placement: &current_event,
                destination: &final_destination,
                binding_revision: "final-revision",
                ..command("final-rebind")
            },
            authority(),
            crate::RebindDelivery::Native,
            {
                let confirm = async |_| Ok(((), Ok(())));
                async move |binding, _| {
                    let (guard, checked) = confirm(binding).await?;
                    Ok((guard, checked.map(|()| None)))
                }
            },
        )
        .await
        .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let final_id = rows
        .iter()
        .find_map(|row| match &row.entry.event.transition {
            RunTransition::RebindMessageNotice {
                delivery,
                predecessor,
                ..
            } if predecessor == *successor => Some(delivery.clone()),
            _ => None,
        })
        .unwrap();
    let final_bind = reserve_and_bind(&final_id, "final-generation", &final_destination).await;
    let admit = async |id: &DeliveryId, generation: &str, session: &str, bind: &str| {
        storage
            .append_delivery_input_with_credential(
                id,
                node,
                DeliveryInputBinding {
                    generation,
                    expected_session_id: session,
                    bind_event_id: bind,
                },
                (1_000, 0),
                None,
                {
                    let confirm = || Ok(());
                    move |_| confirm()
                },
            )
            .await
            .map(|admission| admission.map(|admission| admission.event_id))
    };
    assert!(
        admit(
            successor,
            "middle-generation",
            &destination.session_id,
            &middle_bind
        )
        .await
        .is_err()
    );
    let admit_final = || {
        admit(
            &final_id,
            "final-generation",
            &final_destination.session_id,
            &final_bind,
        )
    };
    assert!(admit_final().await.unwrap().is_some());
    assert!(admit_final().await.is_err());
    let receipt_id = "final-notice-receipt";
    let receipt = fixture_event(
        receipt_id,
        &final_id,
        RunTransition::RecordDeliveryReceipt {
            delivery: final_id.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: receipt_id.into(),
                occurred_at: 5,
                source_at: None,
                stage: DeliveryReceiptStage::TurnStarted,
                source: DeliveryReceiptSource::AgentHook,
                after_run_end: false,
            },
            owned_evidence: None,
            hook_evidence: Some(DeliveryHookEvidence {
                session_id: "final-generation".into(),
                token_digest: [23; 32],
            }),
        },
    );
    storage
        .append_worker_delivery_evidence_with_reference(
            &receipt,
            Some("final-generation"),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let admissions: Vec<_> = rows
        .iter()
        .filter_map(|row| match &row.entry.event.transition {
            RunTransition::AdmitDeliveryInput { delivery, .. }
                if [&pending_id, *successor, &final_id].contains(&delivery) =>
            {
                Some(delivery.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(admissions, [final_id]);
    let pending_command = pending.id.strip_prefix("message:").unwrap();
    let MessageOutcome::Recorded(message) = storage
        .lookup_message(member.scope(), pending_command)
        .await
        .unwrap()
    else {
        panic!("the original Message must retain the notice receipt");
    };
    assert_eq!(message.receipt.id, pending.id);
    assert_eq!(message.notice, MessageNotice::State("turn_started"));

    storage.sweep_messages_dispatching(|_| {}).await.unwrap();
    let recorded_in = async |team: &RunId,
                             digest: &[u8; 32],
                             destination: &SeatBinding,
                             command_id: &str| {
        storage
            .recorded_coordinator_move(team, recipient, (ORIGIN, digest), destination, command_id)
            .await
    };
    let recorded = async |digest: &[u8; 32], destination: &SeatBinding, command_id: &str| {
        recorded_in(&team, digest, destination, command_id).await
    };
    assert_eq!(
        recorded(&lead.digest, &destination, "confirmed-rebind")
            .await
            .unwrap()
            .projection
            .message_notice_attempt(successor),
        Some(retry)
    );
    assert!(matches!(
        recorded(&[0; 32], &destination, "confirmed-rebind").await,
        Err(LedgerError::WorkerCredentialRejected)
    ));
    assert!(matches!(
        recorded(&lead.digest, &final_destination, "confirmed-rebind").await,
        Err(LedgerError::RunActorRequired)
    ));
    let [other, _] = seed_team(storage, "run:private-rebind", "another-owner", node, 91).await;
    for (team, command_id) in [
        (&team, "unrecorded-command"),
        (&other.team(), "confirmed-rebind"),
    ] {
        assert!(matches!(
            recorded_in(team, &lead.digest, &destination, command_id).await,
            Err(LedgerError::CommitUnknown)
        ));
    }
    let (_, current_event) = storage
        .read_rebind_placement(&team, &authority(), recipient)
        .await
        .unwrap();
    storage.revoke_worker_registration(node).await.unwrap();
    assert!(matches!(
        storage
            .rebind_member_with_delivery(
                MemberRebind {
                    previous_placement: &current_event,
                    destination: &lead.binding,
                    ..command("revoked-node")
                },
                authority(),
                crate::RebindDelivery::Native,
                {
                    let confirm = async |_| Ok(((), Ok(())));
                    async move |binding, _| {
                        let (guard, checked) = confirm(binding).await?;
                        Ok((guard, checked.map(|()| None)))
                    }
                }
            )
            .await,
        Err(LedgerError::WorkerCredentialRejected)
    ));
}

async fn rebind_writer_order(storage: &Storage) {
    use crate::{
        MemberEntryQuery, MemberReadScope, MemberRebind, MemberWriteAdmission, RebindAuthority,
        RecordedMemberCommand,
    };
    use std::{sync::Arc, time::Duration};

    for (label, revoke_first, node, id) in [
        ("revoke-first", true, "node-revoke-first", 78),
        ("rebind-first", false, "node-rebind-first", 79),
    ] {
        worker(storage, node, id).await;
        let [lead, member] = seed_team_with_roles(
            storage,
            &format!("run:{label}"),
            "owner",
            None,
            [("lead", "node-a", 1), ("worker", node, id)],
        )
        .await;
        let team = lead.team();
        let query = MemberEntryQuery {
            binding: &lead.binding,
            team: Some(&team),
            team_name: None,
            authorize: None,
            allow_ended_coordinator: false,
            infer_task: false,
        };
        let consume = |placements: &[MemberPlacement]| {
            placements
                .iter()
                .any(|seat| seat.event_id == lead.placement.event_id)
                .then_some(())
                .ok_or(LedgerError::SeatBindingChanged)
        };
        let admission = || MemberWriteAdmission {
            query,
            credential: (ORIGIN, &lead.digest),
            consume: &consume,
            confirm_live: &|| Ok(()),
            commit_gate: None,
            record_outcome: &|_| {},
        };
        let changed = SeatBinding {
            session_id: "replacement".into(),
            ..member.binding.clone()
        };
        let command = |id, previous, destination| MemberRebind {
            run: &team,
            member: &member.placement.seat.member,
            previous_placement: previous,
            destination,
            binding_revision: "fixture",
            command_id: id,
            occurred_at: 5,
        };
        if revoke_first {
            storage.revoke_worker_registration(node).await.unwrap();
            assert!(matches!(
                storage
                    .rebind_member_with_delivery::<()>(
                        command(label, &member.placement.event_id, &changed),
                        RebindAuthority::Coordinator {
                            placement: &lead.placement,
                            admission: Some(admission())
                        },
                        crate::RebindDelivery::Native,
                        async |_, _| panic!("revoked Node must be refused before confirmation"),
                    )
                    .await,
                Err(LedgerError::TargetSessionIneligible)
            ));
            continue;
        }

        let confirm = async |_, _| Ok(((), Ok(None)));
        storage
            .rebind_member_with_delivery(
                command(label, &member.placement.event_id, &changed),
                RebindAuthority::Coordinator {
                    placement: &lead.placement,
                    admission: Some(admission()),
                },
                crate::RebindDelivery::Native,
                confirm,
            )
            .await
            .unwrap();
        storage
            .rebind_member_with_delivery(
                command(
                    "rebind-to-original",
                    "member-rebind:rebind-first",
                    &member.binding,
                ),
                RebindAuthority::Coordinator {
                    placement: &lead.placement,
                    admission: Some(admission()),
                },
                crate::RebindDelivery::Native,
                confirm,
            )
            .await
            .unwrap();
        assert!(matches!(
            storage
                .rebind_member_with_delivery::<()>(
                    command("stale-rebind", &member.placement.event_id, &changed),
                    RebindAuthority::Coordinator {
                        placement: &lead.placement,
                        admission: Some(admission()),
                    },
                    crate::RebindDelivery::Native,
                    async |_, _| panic!("a prior placement must be refused before confirmation"),
                )
                .await,
            Err(LedgerError::SeatBindingChanged)
        ));
        assert!(matches!(
            storage
                .read_member_entry_history(
                    &team,
                    MemberReadScope {
                        placement: &member.placement,
                        binding: &member.binding,
                        credential: (ORIGIN, &member.digest),
                        confirm_live: &|| Ok(()),
                        proof_access: None,
                    }
                )
                .await,
            Err(LedgerError::SeatBindingChanged)
        ));
        let mut writer = storage.begin_ledger_write().await.unwrap();
        let old_write = MemberWriteAdmission {
            query: MemberEntryQuery {
                binding: &member.binding,
                ..query
            },
            credential: (ORIGIN, &member.digest),
            consume: &|placements| {
                placements
                    .contains(&member.placement)
                    .then_some(())
                    .ok_or(LedgerError::SeatBindingChanged)
            },
            ..admission()
        };
        assert!(matches!(
            super::super::member_entry::admit_member_write_in_transaction(&mut writer, &old_write)
                .await,
            Err(LedgerError::SeatBindingChanged)
        ));
        writer.finish(Ok(())).await.unwrap();

        if let Pool::Postgres(pool) = &storage.pool {
            // A deferred trigger blocks PostgreSQL's real COMMIT, after the
            // guarded transaction has appended its command and placement.
            sqlx::raw_sql(
                "CREATE FUNCTION hold_rebind_commit() RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN PERFORM pg_advisory_xact_lock(19763); RETURN NEW; END $$;
                CREATE CONSTRAINT TRIGGER hold_rebind_commit AFTER INSERT ON azami_ledger_events
                DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
                WHEN (NEW.command_id = 'delayed-rebind') EXECUTE FUNCTION hold_rebind_commit();",
            )
            .execute(pool)
            .await
            .unwrap();
            let mut blocker = pool.begin().await.unwrap();
            sqlx::query("SELECT pg_advisory_xact_lock(19763)")
                .execute(&mut *blocker)
                .await
                .unwrap();
            let observations = Arc::new(tokio::sync::RwLock::new(()));
            let mut request = Box::pin(storage.rebind_member_with_delivery(
                command(
                    "delayed-rebind",
                    "member-rebind:rebind-to-original",
                    &changed,
                ),
                RebindAuthority::Coordinator {
                    placement: &lead.placement,
                    admission: Some(admission()),
                },
                crate::RebindDelivery::Native,
                {
                    let confirm =
                        async |_| Ok((Arc::clone(&observations).read_owned().await, Ok(())));
                    async move |binding, _| {
                        let (guard, checked) = confirm(binding).await?;
                        Ok((guard, checked.map(|()| None)))
                    }
                },
            ));
            tokio::select! {
                result = &mut request => panic!("COMMIT must still be blocked: {}", result.is_ok()),
                result = tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        let waiting: bool = sqlx::query_scalar(
                            "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE locktype = 'advisory'
                             AND classid = 0 AND objid = 19763 AND NOT granted)"
                        ).fetch_one(pool).await.unwrap();
                        if waiting { break; }
                        tokio::task::yield_now().await;
                    }
                }) => { result.unwrap(); }
            }
            drop(request);
            assert!(
                observations.try_write().is_err(),
                "a disconnected request must keep the observation fenced"
            );
            blocker.rollback().await.unwrap();
            let _updated = tokio::time::timeout(Duration::from_secs(5), observations.write())
                .await
                .unwrap();
            storage
                .with_member_command_reconciliation(
                    query,
                    (ORIGIN, &lead.digest),
                    "delayed-rebind",
                    None,
                    |record| {
                        assert!(matches!(
                            record,
                            Some((_, RecordedMemberCommand::Rebind { .. }))
                        ));
                        Ok(())
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                storage
                    .read_run_events(&team)
                    .await
                    .unwrap()
                    .iter()
                    .filter(|row| { row.entry.command_id.as_deref() == Some("delayed-rebind") })
                    .count(),
                1
            );
        }

        storage.revoke_worker_registration(node).await.unwrap();
        let current = storage
            .read_rebind_placement(
                &team,
                &RebindAuthority::Coordinator {
                    placement: &lead.placement,
                    admission: None,
                },
                &member.placement.seat.member,
            )
            .await
            .unwrap();
        assert!(
            current
                .0
                .seat_binding(&member.placement.seat.member)
                .is_some()
        );
        assert!(
            storage
                .with_member_entry(
                    MemberEntryQuery {
                        binding: &member.binding,
                        ..query
                    },
                    (ORIGIN, &member.digest),
                    |_| Ok(())
                )
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn sqlite_continuation_claims_pin_their_cross_team_scope() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("continuation.db");
    let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", database.display()))
        .await
        .unwrap();
    continuation_contract(storage).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_continuation_claims_pin_their_cross_team_scope() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let control = Storage::connect(&url).await.unwrap();
    let Pool::Postgres(pool) = &control.pool else {
        unreachable!()
    };
    sqlx::query("CREATE SCHEMA azami_continuation_fixture")
        .execute(pool)
        .await
        .unwrap();
    let options = url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", "azami_continuation_fixture")]);
    #[expect(clippy::disallowed_methods, reason = "isolated disposable schema")]
    let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
    continuation_contract(Storage::from_pool(Pool::Postgres(fixture))).await;
    sqlx::query("DROP SCHEMA azami_continuation_fixture CASCADE")
        .execute(pool)
        .await
        .unwrap();
}

async fn continuation_contract(storage: Storage) {
    use azami_formation::{DeliveryDeferralReason, DeliveryId, DeliveryInputBinding};

    use crate::continuation::ContinuationUse;

    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "node", 1).await;
    worker(&storage, "other-node", 2).await;
    let digest = [65; 32];
    let credential = (ORIGIN, &digest);
    let branch = |id: &str| SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: format!("pane-{id}"),
        session_id: format!("session-{id}"),
    };
    let (a, b, c, sender_binding) = (branch("a"), branch("b"), branch("c"), branch("sender"));
    for (team, bindings) in [
        ("run:one", vec![&a, &sender_binding]),
        ("run:two", vec![&a]),
        ("run:conflict", vec![&a, &b]),
        ("run:existing", vec![&b]),
    ] {
        let team = RunId(team.into());
        let seats: Vec<_> = bindings
            .iter()
            .zip(["lead", "worker"])
            .map(|(binding, role)| Seat {
                placement: MemberPlacement {
                    seat: ActiveMemberSeat {
                        run: team.clone(),
                        member: MemberId(role.into()),
                        role: RoleId(role.into()),
                        team_name: None,
                    },
                    event_id: format!("{}-{role}", team.0),
                    ended: false,
                    inferred_task: None,
                },
                binding: (*binding).clone(),
                digest,
            })
            .collect();
        seed_team_seats(&storage, &team, "owner", None, &seats).await;
    }
    let team = RunId("run:one".into());
    let seat = |name: &str, binding: &SeatBinding| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: team.clone(),
                member: MemberId(name.into()),
                role: RoleId(name.into()),
                team_name: None,
            },
            event_id: format!("{}-{name}", team.0),
            ended: false,
            inferred_task: None,
        },
        binding: binding.clone(),
        digest,
    };
    let lead = seat("lead", &a);
    let sender = seat("worker", &sender_binding);
    let pending = send(
        &storage,
        &sender,
        MessageRoute::OwnCoordinator,
        "Still pending",
    )
    .await;
    let delivery = DeliveryId(format!("delivery:{}", pending.id));
    let offer = storage
        .message_notice_candidates("node", "old-generation")
        .await
        .unwrap()
        .into_iter()
        .find(|offer| offer.delivery == delivery)
        .unwrap();
    assert!(
        storage
            .reserve_message_notice(&offer, "old-generation", credential, || Ok(()))
            .await
            .unwrap()
    );
    let bind = NewLedgerEvent {
        event_id: format!("worker-bind:{}:old-generation:1", delivery.0),
        occurred_at: 6,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some("node".into()),
        command_id: Some(format!("worker-bind:{}:old-generation:1", delivery.0)),
        causation_id: Some(delivery.0.clone()),
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::BindDeliverySession {
                delivery: delivery.clone(),
                evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                    session_id: a.session_id.clone(),
                    token_digest: [29; 32],
                    native_session_id: Some("old-native".into()),
                },
            },
        },
    };
    storage
        .append_worker_delivery_evidence_with_reference(
            &bind,
            Some("old-generation"),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    let original_window = "window-a";
    storage
        .remember_direct_window("node", &a.pane_id, &a.session_id, original_window)
        .await
        .unwrap();
    let body = "A direct offer waiting for the recipient";
    let prepared = existing_prepare(&storage, &sender, MessageRoute::OwnCoordinator, body).await;
    let direct = storage
        .submit_direct_message(
            sender.scope(),
            &prepared.command_id,
            body.as_bytes(),
            || Ok(()),
        )
        .await
        .unwrap();
    let direct_id = format!("delivery:{}", direct.receipt.id);
    let notice_id = format!("non-delivery:{direct_id}");
    assert_eq!(
        storage
            .claim_direct_offer(
                &direct_id,
                "node",
                original_window,
                &a.session_id,
                &lead.placement.seat.member,
                "aabbccdd"
            )
            .await
            .unwrap(),
        Some(("aabbccdd".into(), false))
    );
    let outgoing = existing_prepare(
        &storage,
        &lead,
        MessageRoute::OwnMember(MemberId("worker".into())),
        "Old placement",
    )
    .await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .try_into()
        .unwrap();
    let first = ContinuationUse {
        anchor: &a,
        destination: &b,
        generation: "generation",
        order: 2,
        prompt: "first",
        revision: "revision-b",
        scope_revision: "original-scope",
        expires_at_ms: now + 30_000,
        anchor_launch: "launch-a",
        anchor_transcript: "transcript-a",
        destination_launch: "launch-b",
        destination_transcript: "transcript-b",
    };
    let old = ContinuationUse {
        order: 1,
        prompt: "old",
        ..first
    };
    assert!(matches!(
        storage.plan_continuation((ORIGIN, &[66; 32]), &first).await,
        Err(LedgerError::WorkerCredentialRejected)
    ));
    let expired = ContinuationUse {
        expires_at_ms: now + 150,
        prompt: "expired",
        ..first
    };
    let expired_plan = storage
        .plan_continuation(credential, &expired)
        .await
        .unwrap();
    let before_expiry = storage.read_run_events(&team).await.unwrap();
    let writer = storage.begin_ledger_write().await.unwrap();
    let commit =
        storage.commit_continuation::<()>(credential, &expired, &expired_plan, now, async || {
            panic!("expired evidence must fail before final observation")
        });
    tokio::pin!(commit);
    let expires = std::time::UNIX_EPOCH
        + std::time::Duration::from_millis(u64::try_from(expired.expires_at_ms).unwrap());
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    tokio::select! {
        biased;
        result = &mut commit => panic!("continuation completed with the writer held: {result:?}"),
        elapsed = tokio::time::timeout_at(deadline, async {
            while std::time::SystemTime::now() < expires {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        }) => elapsed.expect("the continuation must expire before the writer is released"),
    }
    writer.finish(Ok(())).await.unwrap();
    assert_eq!(
        tokio::time::timeout_at(deadline, commit).await.unwrap(),
        Err(LedgerError::TargetSessionIneligible)
    );
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before_expiry);
    assert_eq!(
        storage
            .recorded_continuation(credential, &expired)
            .await
            .unwrap(),
        None
    );
    let old_plan = storage.plan_continuation(credential, &old).await.unwrap();
    let plan = storage.plan_continuation(credential, &first).await.unwrap();
    assert!(matches!(
        storage
            .commit_continuation(credential, &first, &plan, now, async || {
                ((), Err(LedgerError::TargetSessionIneligible))
            })
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    assert!(
        storage
            .recorded_continuation(credential, &first)
            .await
            .unwrap()
            .is_none()
    );
    let committing = tokio::sync::Notify::new();
    let finish = tokio::sync::Notify::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let change = storage.commit_continuation(credential, &first, &plan, now, async || {
        committing.notify_one();
        tokio::time::timeout_at(deadline, finish.notified())
            .await
            .expect("timed out waiting to release the continuation commit");
        ((), Ok(Some(original_window.into())))
    });
    let competing = async {
        tokio::time::timeout_at(deadline, committing.notified())
            .await
            .expect("timed out waiting for the continuation commit to reach its gate");
        let old_command =
            storage.submit_message(lead.scope(), &outgoing.command_id, "Old placement");
        let old_input = storage.append_delivery_input_with_credential(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "old-generation",
                expected_session_id: &a.session_id,
                bind_event_id: &bind.event_id,
            },
            (1000, 0),
            None,
            |_| Ok(()),
        );
        let (old_command, old_input, ()) = tokio::join!(old_command, old_input, async {
            tokio::task::yield_now().await;
            finish.notify_one();
        });
        assert!(old_command.is_err(), "{old_command:?}");
        assert!(old_input.is_err());
    };
    let (outcome, ()) = tokio::join!(change, competing);
    let outcome = outcome.unwrap();
    assert!(matches!(
        storage
            .submit_message(lead.scope(), &outgoing.command_id, "Old placement")
            .await,
        Err(MessageError::Source)
    ));
    assert_eq!(outcome.teams.len(), 3);
    assert_eq!(outcome.teams.iter().filter(|team| team.moved).count(), 2);
    assert_eq!(
        storage
            .recorded_continuation(credential, &first)
            .await
            .unwrap(),
        Some(outcome)
    );
    assert!(matches!(
        storage
            .commit_continuation(credential, &old, &old_plan, now, async || ((), Ok(None)))
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    let notices = storage
        .message_notice_candidates("node", "generation")
        .await
        .unwrap();
    assert_eq!(notices.len(), 4);
    let successor = notices
        .iter()
        .find(|notice| notice.message_id == pending.id)
        .unwrap();
    assert_ne!(successor.delivery, delivery);
    assert_eq!(successor.destination, b);
    assert_eq!(
        notices
            .iter()
            .filter(|notice| notice
                .continuation
                .as_ref()
                .is_some_and(|(_, moved)| *moved))
            .count(),
        2
    );

    let move_notices = async || {
        storage
            .waiting_direct_messages("node", Some(&sender_binding.pane_id))
            .await
            .unwrap()
            .iter()
            .filter(|row| row.delivery_id == notice_id)
            .count()
    };
    assert_eq!(move_notices().await, 0, "continuation kept the window");

    let lead_id = MemberId("lead".into());
    let b_rows = storage.read_run_events(&team).await.unwrap();
    let b_placement = crate::placement_event_id(&b_rows, &lead_id).unwrap();
    // Simulate a Worker that lost its local history and now proposes A as
    // both endpoints. The persisted branch must not lead it to B's seats.
    for (launch, transcript) in [
        ("new-launch-a", "transcript-a"),
        ("launch-a", "replaced-transcript-a"),
    ] {
        let recreated = ContinuationUse {
            anchor: &a,
            destination: &a,
            anchor_launch: launch,
            destination_launch: launch,
            anchor_transcript: transcript,
            destination_transcript: transcript,
            generation: "new-worker-generation",
            order: 1,
            prompt: "recreated-anchor",
            revision: "new-observation-a",
            ..first
        };
        assert!(matches!(
            storage.plan_continuation(credential, &recreated).await,
            Err(LedgerError::TargetSessionIneligible)
        ));
        assert_eq!(
            storage
                .recorded_continuation(credential, &recreated)
                .await
                .unwrap(),
            None
        );
    }
    let replacement_target = ContinuationUse {
        anchor: &b,
        destination: &a,
        anchor_launch: "launch-b",
        anchor_transcript: "transcript-b",
        destination_launch: "launch-a",
        destination_transcript: "replaced-transcript-a",
        order: 3,
        prompt: "replacement-target",
        ..first
    };
    assert!(matches!(
        storage
            .plan_continuation(credential, &replacement_target)
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    assert_eq!(storage.read_run_events(&team).await.unwrap(), b_rows);
    let second = ContinuationUse {
        anchor: &b,
        destination: &c,
        anchor_launch: "launch-b",
        anchor_transcript: "transcript-b",
        destination_launch: "launch-c",
        destination_transcript: "transcript-c",
        order: 3,
        prompt: "second",
        revision: "revision-c",
        ..first
    };
    let second_plan = storage
        .plan_continuation(credential, &second)
        .await
        .unwrap();
    assert_eq!(second_plan.source(), &b);
    let outcome = storage
        .commit_continuation(credential, &second, &second_plan, now, async || {
            ((), Ok(Some("window-c".into())))
        })
        .await
        .unwrap();
    assert_eq!(outcome.teams.len(), 2);
    assert!(outcome.teams.iter().all(|team| team.moved));
    assert_eq!(move_notices().await, 1, "continuation changed the window");

    let late = ContinuationUse {
        order: 4,
        prompt: "late",
        ..first
    };
    let same = ContinuationUse {
        destination: &c,
        anchor: &c,
        anchor_launch: "launch-c",
        anchor_transcript: "transcript-c",
        order: 5,
        prompt: "same",
        ..second
    };
    let same_plan = storage.plan_continuation(credential, &same).await.unwrap();
    let late_plan = storage.plan_continuation(credential, &late).await.unwrap();
    assert!(
        storage
            .commit_continuation(credential, &same, &same_plan, now, async || {
                ((), Ok(None))
            })
            .await
            .unwrap()
            .teams
            .is_empty()
    );
    assert!(matches!(
        storage
            .commit_continuation(credential, &late, &late_plan, now, async || ((), Ok(None)))
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));

    for (team, binding) in [
        ("run:one", &c),
        ("run:two", &c),
        ("run:conflict", &a),
        ("run:existing", &b),
    ] {
        let rows = storage.read_run_events(&RunId(team.into())).await.unwrap();
        let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&events).unwrap();
        let lead = MemberId("lead".into());
        assert_eq!(run.occupant(&RoleId("lead".into())), Some(&lead));
        assert_eq!(run.seat_binding(&lead), Some(binding));
    }

    let returned = ContinuationUse {
        anchor: &a,
        destination: &a,
        destination_launch: "launch-a",
        destination_transcript: "transcript-a",
        order: 6,
        prompt: "returned",
        revision: "revision-a",
        ..first
    };
    let return_plan = storage
        .plan_continuation(credential, &returned)
        .await
        .unwrap();
    storage
        .commit_continuation(credential, &returned, &return_plan, now, async || {
            ((), Ok(None))
        })
        .await
        .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let new_placement = crate::placement_event_id(&rows, &lead_id).unwrap();
    assert_ne!(new_placement, lead.placement.event_id);
    let mut issue = NewLedgerEvent {
        event_id: "bearer-write-after-return".into(),
        occurred_at: now,
        source_at: None,
        actor: LedgerActor {
            member: Some(lead_id.clone()),
            role: Some(RoleId("lead".into())),
            session_id: Some(a.session_id.clone()),
            expected_placement_event: None,
        },
        node_id: Some("node".into()),
        command_id: Some("bearer-write-after-return".into()),
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::IssueTask {
                by: lead_id.clone(),
                task: azami_formation::Task {
                    id: azami_formation::TaskId("task:bearer-write-after-return".into()),
                    member: MemberId("worker".into()),
                    summary: "Write through the current placement".into(),
                    touching: vec![],
                    acceptance: vec!["Only the current credential writes".into()],
                },
            },
        },
    };
    for expired in [&lead.placement.event_id, b_placement] {
        issue.actor.expected_placement_event = Some(expired.to_owned());
        assert_eq!(
            storage
                .append_task_fenced_delivery_ordered(
                    &issue,
                    &a,
                    crate::TaskOfferChecks::default(),
                    |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
                )
                .await,
            Err(LedgerError::SeatBindingChanged),
        );
    }
    issue.actor.expected_placement_event = Some(new_placement.to_owned());
    storage
        .append_task_fenced_delivery_ordered(
            &issue,
            &a,
            crate::TaskOfferChecks::default(),
            |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
        )
        .await
        .unwrap();
    assert!(
        storage
            .append_delivery_input_with_credential(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "old-generation",
                    expected_session_id: &a.session_id,
                    bind_event_id: &bind.event_id,
                },
                (1000, 0),
                None,
                {
                    let confirm = || Ok(());
                    move |_| confirm()
                }
            )
            .await
            .map(|admission| admission.map(|admission| admission.event_id))
            .is_err()
    );
}

#[tokio::test]
async fn sqlite_continuation_claim_reuses_warm_team_histories() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    Box::pin(check_continuation_warm_histories(fixture.url(), "sqlite")).await;
    fixture.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_continuation_claim_reuses_warm_team_histories() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    Box::pin(check_continuation_warm_histories(
        database.url(),
        "postgres",
    ))
    .await;
}

async fn check_continuation_warm_histories(url: &str, backend: &str) {
    use crate::continuation::ContinuationUse;
    use crate::ledger::member_discovery_tests::counted_rows;
    use crate::ledger::member_discovery_tests::directory_trial::counted_streamed_rows;

    let cohort = std::env::var("J28_CONTINUATION_MEASURE").ok();
    let events_per_team = if cohort.is_some() { 20_000 } else { 2_500 };
    let warmups = if cohort.is_some() { 2 } else { 0 };
    let samples = if cohort.is_some() { 15 } else { 1 };

    let storage = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let node = "continuation-warm-node";
    worker(&storage, node, 1).await;
    let digest = [65; 32];
    let credential = (ORIGIN, &digest);
    let binding_for = |step: usize| SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: "pane-lead".into(),
        session_id: format!("session-{step}"),
    };
    let worker_binding = SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: "pane-worker".into(),
        session_id: "session-worker".into(),
    };
    let initial = binding_for(0);
    let teams = [
        RunId("run:continuation-warm-0".into()),
        RunId("run:continuation-warm-1".into()),
    ];
    for (index, team) in teams.iter().enumerate() {
        let seats = [(&initial, "lead"), (&worker_binding, "worker")]
            .into_iter()
            .map(|(binding, role)| Seat {
                placement: MemberPlacement {
                    seat: ActiveMemberSeat {
                        run: team.clone(),
                        member: MemberId(role.into()),
                        role: RoleId(role.into()),
                        team_name: None,
                    },
                    event_id: format!("{}-{role}", team.0),
                    ended: false,
                    inferred_task: None,
                },
                binding: binding.clone(),
                digest,
            })
            .collect::<Vec<_>>();
        seed_team_seats(&storage, team, "owner", None, &seats).await;
        writer_trial::fill_history(
            &storage,
            team,
            events_per_team,
            &format!("continuation-warm-{index}-"),
        )
        .await;
    }

    let warm_both = async || {
        for team in &teams {
            let mut writer = storage.begin_ledger_write().await.unwrap();
            writer.0.current_writer_history(team).await.unwrap();
            writer.finish(Ok(())).await.unwrap();
        }
    };
    warm_both().await;

    let now: i64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .try_into()
        .unwrap();

    let mut warm_failures = Vec::new();
    for step in 1..=(warmups + samples) {
        let anchor = binding_for(step - 1);
        let destination = binding_for(step);
        let anchor_launch = format!("launch-{}", step - 1);
        let anchor_transcript = format!("transcript-{}", step - 1);
        let destination_launch = format!("launch-{step}");
        let destination_transcript = format!("transcript-{step}");
        let prompt = format!("claim-{step}");
        let revision = format!("revision-{step}");
        let mut use_event = ContinuationUse {
            anchor: &anchor,
            destination: &destination,
            generation: "generation",
            order: i64::try_from(step).unwrap(),
            prompt: &prompt,
            revision: &revision,
            scope_revision: "",
            expires_at_ms: now + 60_000,
            anchor_launch: &anchor_launch,
            anchor_transcript: &anchor_transcript,
            destination_launch: &destination_launch,
            destination_transcript: &destination_transcript,
        };

        let plan_start = std::time::Instant::now();
        let ((plan_res, plan_statements, plan_ranged), plan_streamed) = counted_streamed_rows(
            counted_rows(Box::pin(storage.plan_continuation(credential, &use_event))),
        )
        .await;
        let plan_us = plan_start.elapsed().as_micros();
        let plan = plan_res.unwrap();
        let scope = plan.scope_revision(Some("observed-source")).unwrap();
        use_event.scope_revision = &scope;

        let commit_start = std::time::Instant::now();
        let ((commit_res, commit_statements, commit_ranged), commit_streamed) =
            counted_streamed_rows(counted_rows(Box::pin(storage.commit_continuation(
                credential,
                &use_event,
                &plan,
                now + i64::try_from(step).unwrap(),
                async || ((), Ok(None)),
            ))))
            .await;
        let commit_us = commit_start.elapsed().as_micros();
        let outcome = commit_res.unwrap();
        assert_eq!(outcome.teams.len(), 2);
        assert!(
            outcome
                .teams
                .iter()
                .all(|entry| entry.moved && entry.member == "lead")
        );

        if step > warmups {
            let sample = step - warmups;
            if let Some(label) = &cohort {
                println!(
                    "continuation_sample\t{backend}\t{label}\t{sample}\t{plan_us}\t{commit_us}\t{}\t{plan_statements}\t{plan_ranged}\t{plan_streamed}\t{commit_statements}\t{commit_ranged}\t{commit_streamed}",
                    plan_us + commit_us
                );
            }
            // The writer checks each Team for a newer suffix once.
            if (
                plan_statements,
                plan_ranged,
                plan_streamed,
                commit_statements,
                commit_ranged,
                commit_streamed,
            ) != (0, 0, 0, 2, 0, 0)
            {
                warm_failures.push((
                    sample,
                    plan_statements,
                    plan_ranged,
                    plan_streamed,
                    commit_statements,
                    commit_ranged,
                    commit_streamed,
                ));
            }
        }
        if step < warmups + samples {
            warm_both().await;
        }
    }

    let mut suffix_failure = None;
    if cohort.is_none() {
        let last = warmups + samples;
        let anchor = binding_for(last);
        let destination = binding_for(last + 1);
        let anchor_launch = format!("launch-{last}");
        let anchor_transcript = format!("transcript-{last}");
        let destination_launch = format!("launch-{}", last + 1);
        let destination_transcript = format!("transcript-{}", last + 1);
        let prompt = "claim-unwarmed-suffix";
        let revision = "revision-unwarmed-suffix";
        let mut use_event = ContinuationUse {
            anchor: &anchor,
            destination: &destination,
            generation: "generation",
            order: i64::try_from(last + 1).unwrap(),
            prompt,
            revision,
            scope_revision: "",
            expires_at_ms: now + 60_000,
            anchor_launch: &anchor_launch,
            anchor_transcript: &anchor_transcript,
            destination_launch: &destination_launch,
            destination_transcript: &destination_transcript,
        };
        // A Worker waits two seconds for its plan. Larger reads that hold every
        // replay slot must not keep the seat on the previous conversation.
        let histories = &storage.writer_histories;
        let busy = [
            histories.acquire_replay_slot().await.unwrap(),
            histories.acquire_replay_slot().await.unwrap(),
        ];
        let ((plan_res, plan_statements, plan_ranged), plan_streamed) = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            counted_streamed_rows(counted_rows(Box::pin(
                storage.plan_continuation(credential, &use_event),
            ))),
        )
        .await
        .expect("a continuation plan must not wait for a replay slot");
        drop(busy);
        let plan = plan_res.unwrap();
        let scope = plan.scope_revision(Some("observed-source")).unwrap();
        use_event.scope_revision = &scope;
        let ((commit_res, commit_statements, commit_ranged), commit_streamed) =
            counted_streamed_rows(counted_rows(Box::pin(storage.commit_continuation(
                credential,
                &use_event,
                &plan,
                now + 100,
                async || ((), Ok(None)),
            ))))
            .await;
        let outcome = commit_res.unwrap();
        assert_eq!(outcome.teams.len(), 2);
        // The previous claim added a rebind and a coordinator notice per Team.
        if (
            plan_statements,
            plan_ranged,
            commit_statements,
            commit_ranged,
            commit_streamed,
        ) != (2, 4, 2, 0, 0)
        {
            suffix_failure = Some((
                plan_statements,
                plan_ranged,
                plan_streamed,
                commit_statements,
                commit_ranged,
                commit_streamed,
            ));
        }
    }

    drop(reader);
    crate::test_fixtures::close_pool(&storage).await;
    assert!(
        warm_failures.is_empty(),
        "warm continuation claim reread committed Team histories on {backend}: {warm_failures:?}"
    );
    assert!(
        suffix_failure.is_none(),
        "back-to-back continuation claim did not read only the new suffixes on {backend}: {suffix_failure:?}"
    );
}

#[tokio::test]
async fn sqlite_derived_team_creation_reuses_warm_source_history() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    check_derived_team_warm_source_history(fixture.url(), "sqlite").await;
    fixture.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_derived_team_creation_reuses_warm_source_history() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    check_derived_team_warm_source_history(database.url(), "postgres").await;
}

async fn check_derived_team_warm_source_history(url: &str, backend: &str) {
    use crate::SeatingAdmission;
    use crate::ledger::member_discovery_tests::counted_rows;

    let cohort = std::env::var("J28_DERIVED_MEASURE").ok();
    let source_events = if cohort.is_some() { 20_000 } else { 5_000 };
    let warmups = if cohort.is_some() { 2 } else { 0 };
    let samples = if cohort.is_some() { 15 } else { 1 };

    let storage = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let node = "derived-warm-node";
    worker(&storage, node, 1).await;
    let [lead, worker_seat] = seed_team(&storage, "run:derived-source", "owner", node, 1).await;
    let source_team = lead.team();
    writer_trial::fill_history(
        &storage,
        &source_team,
        source_events,
        "derived-source-fill-",
    )
    .await;

    let mut warm = storage.begin_ledger_write().await.unwrap();
    warm.0.current_writer_history(&source_team).await.unwrap();
    warm.finish(Ok(())).await.unwrap();

    let base_start = || {
        let RunTransition::Start(mut start) = v1::decode(
            include_str!("../../../tests/fixtures/ledger-v1.jsonl")
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap() else {
            unreachable!()
        };
        start.definition.roles = vec![azami_formation::Role {
            id: RoleId("lead".into()),
        }];
        start.enrolled_create = Some(azami_formation::EnrolledCreate {
            node_id: node.into(),
            pane_id: lead.binding.pane_id.clone(),
            intent_digest: [9; 32],
        });
        *start
    };

    let actor = SeatingActor::Member {
        member: lead.placement.seat.member.clone(),
        role: lead.placement.seat.role.clone(),
        session_id: lead.binding.session_id.clone(),
    };

    let mut warm_failures = Vec::new();
    for step in 1..=(warmups + samples) {
        let derived_id = format!("derived-cmd-{step}");
        let derived_run = RunId(format!("run:derived-{step}"));
        let derived_name = TeamName::parse(&format!("derived-{step}")).unwrap();
        let command = crate::SeatingCommand {
            run: &derived_run,
            command_id: &derived_id,
            occurred_at: 100 + i64::from(step),
            actor: &actor,
        };
        let header = RunTransition::StartWithSeating {
            name: Some(derived_name),
            start: Box::new(base_start()),
            operator_id: "owner".into(),
            communication_tag: None,
            source_run: Some(source_team.clone()),
            seats: 1,
        };
        let seat_add = RunTransition::ChangeSeat(SeatingChange::Add {
            role: RoleId("lead".into()),
            member: lead.placement.seat.member.clone(),
            binding: lead.binding.clone(),
        });
        let mut entries = crate::seating_entries(&command, header, vec![seat_add]);
        entries[0].actor.expected_placement_event = Some(lead.placement.event_id.clone());
        let admission = SeatingAdmission {
            member: None,
            derived_team_credential: Some((ORIGIN, &lead.digest)),
            binding_window: Box::new(|_| Ok(None)),
            confirm_commit: None,
        };

        let started = std::time::Instant::now();
        let (result, statements, rows) = counted_rows(
            storage.append_seating_with_notice(&entries, &actor, None, None, admission, None),
        )
        .await;
        let elapsed_us = started.elapsed().as_micros();
        let created = result.unwrap();
        assert_eq!(created.sequences.len(), 2);

        if step > warmups {
            let sample = step - warmups;
            if let Some(label) = &cohort {
                println!(
                    "derived_team_sample\t{backend}\t{label}\t{sample}\t{elapsed_us}\t{statements}\t{rows}"
                );
            }
            // Placement, authorization, and the new Team each check for a suffix.
            if rows != 0 || statements > 3 {
                warm_failures.push((sample, statements, rows));
            }
        }
    }

    if cohort.is_none() {
        let try_rejected = async |tag: &str,
                                  bad_actor: &SeatingActor,
                                  placement: &str,
                                  owner: &str,
                                  mut start: Box<azami_formation::RunStart>,
                                  source: RunId| {
            let derived_run = RunId(format!("run:rejected-{tag}"));
            let command = crate::SeatingCommand {
                run: &derived_run,
                command_id: tag,
                occurred_at: 500,
                actor: bad_actor,
            };
            let header = RunTransition::StartWithSeating {
                name: Some(TeamName::parse(&format!("rej-{tag}")).unwrap()),
                start: start.as_mut().clone().into(),
                operator_id: owner.into(),
                communication_tag: None,
                source_run: Some(source),
                seats: 1,
            };
            let seat_add = RunTransition::ChangeSeat(SeatingChange::Add {
                role: RoleId("lead".into()),
                member: lead.placement.seat.member.clone(),
                binding: lead.binding.clone(),
            });
            let mut entries = crate::seating_entries(&command, header, vec![seat_add]);
            entries[0].actor.expected_placement_event = Some(placement.into());
            storage
                .append_seating_with_notice(
                    &entries,
                    bad_actor,
                    None,
                    None,
                    SeatingAdmission {
                        member: None,
                        derived_team_credential: Some((ORIGIN, &lead.digest)),
                        binding_window: Box::new(|_| Ok(None)),
                        confirm_commit: None,
                    },
                    None,
                )
                .await
        };

        let non_coordinator = SeatingActor::Member {
            member: worker_seat.placement.seat.member.clone(),
            role: worker_seat.placement.seat.role.clone(),
            session_id: worker_seat.binding.session_id.clone(),
        };
        assert_eq!(
            try_rejected(
                "worker",
                &non_coordinator,
                &worker_seat.placement.event_id,
                "owner",
                Box::new(base_start()),
                source_team.clone(),
            )
            .await,
            Err(LedgerError::RunActorRequired)
        );
        assert_eq!(
            try_rejected(
                "owner",
                &actor,
                &lead.placement.event_id,
                "other-owner",
                Box::new(base_start()),
                source_team.clone(),
            )
            .await,
            Err(LedgerError::RunActorRequired)
        );
        let mut wrong_def = base_start();
        wrong_def.definition.id = azami_formation::FormationId("other-formation".into());
        assert_eq!(
            try_rejected(
                "def",
                &actor,
                &lead.placement.event_id,
                "owner",
                Box::new(wrong_def),
                source_team.clone(),
            )
            .await,
            Err(LedgerError::RunActorRequired)
        );
        let mut wrong_pane = base_start();
        wrong_pane.enrolled_create.as_mut().unwrap().pane_id = "other-pane".into();
        assert_eq!(
            try_rejected(
                "pane",
                &actor,
                &lead.placement.event_id,
                "owner",
                Box::new(wrong_pane),
                source_team.clone(),
            )
            .await,
            Err(LedgerError::RunActorRequired)
        );
    }

    drop(reader);
    crate::test_fixtures::close_pool(&storage).await;
    assert!(
        warm_failures.is_empty(),
        "derived Team creation reread committed source Team history on {backend}: {warm_failures:?}"
    );
}

async fn same_pane_reconnect_contract(storage: Storage) {
    use std::collections::BTreeMap;

    use crate::reconnect::{ReconnectOutcome, ReconnectWrite, SourceState};
    use azami_formation::{DeliveryId, DeliveryInputBinding};

    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "reconnect-node";
    worker(&storage, node, 55).await;
    let mut seats = team_seats(
        "run:reconnect",
        None,
        [("lead", node, 55), ("worker", node, 55)],
    );
    seats[0].placement.seat.member = MemberId(format!("member-{}", "0123abcd".repeat(8)));
    let team = seats[0].team();
    seed_team_seats(&storage, &team, "owner", None, &seats).await;
    let [lead, member] = seats;
    let lead_id = &lead.placement.seat.member;
    let source = lead.binding.session_id.clone();
    let destination = SeatBinding {
        session_id: "current-claude".into(),
        ..lead.binding.clone()
    };
    let credential = (ORIGIN, &lead.digest);
    fn request<'a>(
        team: &'a RunId,
        member: &'a MemberId,
        command: &'a str,
        destination: &'a SeatBinding,
        sources: &'a BTreeMap<String, SourceState>,
    ) -> ReconnectWrite<'a> {
        ReconnectWrite {
            command,
            member,
            team: Some(team),
            destination,
            revision: "observation",
            sources,
            occurred_at: 7,
        }
    }
    let cannot_write = async |_| -> ((), Result<Option<String>, LedgerError>) {
        panic!("a rejected reconnect reached commitment")
    };
    let ended = BTreeMap::from([(source.clone(), SourceState::Ended)]);
    assert_eq!(
        storage
            .reconnect_member(
                credential,
                request(
                    &team,
                    lead_id,
                    "missing-history",
                    &destination,
                    &BTreeMap::new()
                ),
                cannot_write,
            )
            .await
            .unwrap(),
        ReconnectOutcome::MissingHistory,
    );
    let wrong_member = MemberId("other-member".into());
    assert_eq!(
        storage
            .reconnect_member(
                credential,
                request(&team, &wrong_member, "wrong-member", &destination, &ended),
                cannot_write,
            )
            .await
            .unwrap(),
        ReconnectOutcome::NoPlacement,
    );
    for state in [
        SourceState::Alive,
        SourceState::Unknown,
        SourceState::DifferentTerminal,
    ] {
        let sources = BTreeMap::from([(source.clone(), state)]);
        assert_eq!(
            storage
                .reconnect_member(
                    credential,
                    request(&team, lead_id, "blocked", &destination, &sources),
                    cannot_write,
                )
                .await
                .unwrap(),
            ReconnectOutcome::Source(state),
        );
    }
    let other_pane = SeatBinding {
        pane_id: "other-pane".into(),
        ..destination.clone()
    };
    assert_eq!(
        storage
            .reconnect_member(
                credential,
                request(&team, lead_id, "other-pane", &other_pane, &ended),
                cannot_write,
            )
            .await
            .unwrap(),
        ReconnectOutcome::NoPlacement,
    );

    // Preserve the ambiguity of two recorded seats in the same pane.
    let other_team = RunId("run:reconnect-other".into());
    let other_lead = Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: other_team.clone(),
                member: lead.placement.seat.member.clone(),
                role: lead.placement.seat.role.clone(),
                team_name: None,
            },
            event_id: format!("{}-lead", other_team.0),
            ended: false,
            inferred_task: None,
        },
        binding: SeatBinding {
            session_id: "other-recorded-claude".into(),
            ..lead.binding.clone()
        },
        digest: lead.digest,
    };
    seed_team_seats(&storage, &other_team, "owner", None, &[other_lead]).await;
    let both_ended = BTreeMap::from([
        (source.clone(), SourceState::Ended),
        ("other-recorded-claude".into(), SourceState::Ended),
    ]);
    assert_eq!(
        storage
            .reconnect_member(
                credential,
                ReconnectWrite {
                    team: None,
                    ..request(&team, lead_id, "ambiguous", &destination, &both_ended)
                },
                cannot_write,
            )
            .await
            .unwrap(),
        ReconnectOutcome::Ambiguous(vec![team.clone(), other_team]),
    );

    let pending = send(&storage, &member, MessageRoute::OwnCoordinator, "Pending").await;
    let prior = send(
        &storage,
        &member,
        MessageRoute::OwnCoordinator,
        "Previously admitted",
    )
    .await;
    let prior = DeliveryId(format!("delivery:{}", prior.id));
    let pending = DeliveryId(format!("delivery:{}", pending.id));
    let offers = storage
        .message_notice_candidates(node, "old-generation")
        .await
        .unwrap();
    let offer = offers.iter().find(|offer| offer.delivery == prior).unwrap();
    assert!(
        storage
            .reserve_message_notice(offer, "old-generation", credential, || Ok(()))
            .await
            .unwrap()
    );
    let bind_id = format!("worker-bind:{}:old-generation:1", prior.0);
    let bind = NewLedgerEvent {
        event_id: bind_id.clone(),
        occurred_at: 5,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(node.into()),
        command_id: Some(bind_id),
        causation_id: Some(prior.0.clone()),
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::BindDeliverySession {
                delivery: prior.clone(),
                evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                    session_id: source.clone(),
                    token_digest: [45; 32],
                    native_session_id: Some("original-claude".into()),
                },
            },
        },
    };
    storage
        .append_worker_delivery_evidence_with_reference(
            &bind,
            Some("old-generation"),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    storage
        .append_delivery_input_with_credential(
            &prior,
            node,
            DeliveryInputBinding {
                generation: "old-generation",
                expected_session_id: &source,
                bind_event_id: &bind.event_id,
            },
            (600_000, 0),
            Some(credential),
            |_| Ok(()),
        )
        .await
        .unwrap()
        .unwrap();

    // The window names its seat as the seated commands do.
    let by_role = MemberId(lead.placement.seat.role.0.clone());
    let by_reference = MemberId("0123abcd".into());
    let exact_role = MemberId(format!("id={}", by_role.0));
    assert_eq!(
        storage
            .reconnect_member(
                credential,
                request(&team, &exact_role, "exact", &destination, &both_ended),
                cannot_write,
            )
            .await
            .unwrap(),
        ReconnectOutcome::NoPlacement,
    );
    let (first, second) = tokio::join!(
        storage.reconnect_member(
            credential,
            request(&team, &by_role, "reconnect-a", &destination, &both_ended),
            async |_| ((), Ok(Some("window".into())))
        ),
        storage.reconnect_member(
            credential,
            request(
                &team,
                &by_reference,
                "reconnect-b",
                &destination,
                &both_ended
            ),
            async |_| ((), Ok(Some("window".into())))
        ),
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    let moved = ReconnectOutcome::Moved {
        team: team.clone(),
        member: lead.placement.seat.member.clone(),
    };
    // Both callers hold the seat afterwards, but only one command recorded its move.
    assert_eq!((&first, &second), (&moved, &moved));
    let recorded = async |command| {
        storage
            .recorded_reconnect(credential, command, &destination, None, lead_id)
            .await
            .unwrap()
            .is_some()
    };
    let command = if recorded("reconnect-a").await {
        assert!(!recorded("reconnect-b").await);
        "reconnect-a"
    } else {
        "reconnect-b"
    };
    // Simulate losing the reply. Lookup uses no old bindings or observation
    // generation, and the same command is private to the recorded placement.
    for selector in [lead_id, &by_role, &by_reference] {
        assert_eq!(
            storage
                .recorded_reconnect(credential, command, &destination, None, selector)
                .await
                .unwrap()
                .as_ref(),
            Some(&moved),
            "{selector:?}"
        );
    }
    assert_eq!(
        storage
            .recorded_reconnect(credential, command, &other_pane, None, lead_id)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        storage
            .recorded_reconnect(
                credential,
                &format!("{}-start", team.0),
                &destination,
                None,
                lead_id
            )
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        storage
            .recorded_reconnect(
                credential,
                command,
                &destination,
                Some(&team),
                &wrong_member
            )
            .await
            .unwrap(),
        None
    );
    let rows = storage.read_run_events(&team).await.unwrap();
    let successors: Vec<_> = rows
        .iter()
        .filter_map(|row| match &row.entry.event.transition {
            RunTransition::RebindMessageNotice { predecessor, .. } => Some(predecessor),
            _ => None,
        })
        .collect();
    assert_eq!(successors, [&pending]);
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::MemberRebound { .. }
            ))
            .count(),
        1
    );
}

#[test]
fn sqlite_same_pane_reconnect_moves_one_placement_without_replaying_input() {
    run_message_contract(|| async {
        let directory = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
            .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
            .unwrap();
        let path = directory.path().join("reconnect.db");
        let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", path.display()))
            .await
            .unwrap();
        same_pane_reconnect_contract(storage).await;
    });
}

#[test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
fn postgres_same_pane_reconnect_moves_one_placement_without_replaying_input() {
    run_message_contract(|| async {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        let control = Storage::connect(&url).await.unwrap();
        let Pool::Postgres(pool) = &control.pool else {
            unreachable!()
        };
        sqlx::query("CREATE SCHEMA azami_same_pane_reconnect_fixture")
            .execute(pool)
            .await
            .unwrap();
        let options = url
            .parse::<sqlx::postgres::PgConnectOptions>()
            .unwrap()
            .options([("search_path", "azami_same_pane_reconnect_fixture")]);
        #[expect(clippy::disallowed_methods, reason = "isolated disposable schema")]
        let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
        same_pane_reconnect_contract(Storage::from_pool(Pool::Postgres(fixture))).await;
        sqlx::query("DROP SCHEMA azami_same_pane_reconnect_fixture CASCADE")
            .execute(pool)
            .await
            .unwrap();
    });
}

#[derive(Default)]
struct ReplaySample {
    histories: usize,
    rows: usize,
    point_events: usize,
}

thread_local! {
    static REPLAY_SAMPLE: std::cell::RefCell<Option<ReplaySample>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn record_replay(rows: usize) {
    REPLAY_SAMPLE.with_borrow_mut(|sample| {
        if let Some(sample) = sample {
            sample.histories += 1;
            sample.rows += rows;
        }
    });
}

pub(crate) fn record_point_event() {
    REPLAY_SAMPLE.with_borrow_mut(|sample| {
        if let Some(sample) = sample {
            sample.point_events += 1;
        }
    });
}

async fn replay_sample(label: &str, operation: impl Future<Output = ()>) {
    REPLAY_SAMPLE.replace(Some(ReplaySample::default()));
    operation.await;
    let sample = REPLAY_SAMPLE.take().unwrap();
    let expected = usize::from(!matches!(label, "message" | "message-named"));
    assert_eq!(sample.histories, expected, "{label}");
    assert_eq!(sample.rows, 20_000 * expected, "{label}");
    let point_events = match label {
        "message" => 0,
        // Name lookup and route resolution each read the Team start once.
        "message-named" => 2,
        _ => 0,
    };
    assert_eq!(sample.point_events, point_events, "{label}");
    println!(
        "replay_sample {label} histories={} rows={} point_events={}",
        sample.histories, sample.rows, sample.point_events,
    );
}

#[tokio::test]
#[ignore = "replay count fixture uses a disposable long-history Ledger"]
async fn sqlite_prepared_write_replays_history_once() {
    let url = std::env::var("AZAMI_REPLAY_FIXTURE_SQLITE_URL").unwrap();
    Box::pin(prepared_write_replays_history_once(
        Storage::connect(&url).await.unwrap(),
        std::env::var_os("AZAMI_REPLAY_FIXTURE_SEED").is_some(),
    ))
    .await;
}

#[tokio::test]
#[ignore = "replay count fixture requires a dedicated disposable database"]
async fn postgres_prepared_write_replays_history_once() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    Box::pin(prepared_write_replays_history_once(
        Storage::connect(url).await.unwrap(),
        true,
    ))
    .await;
}

async fn prepared_write_replays_history_once(storage: Storage, seed_empty_fixture: bool) {
    use crate::{MemberEntryQuery, MemberWriteAdmission, MemberWriteOutcome};
    use azami_formation::{Report, ReportId, ReportKind, Task, TaskId};
    use std::sync::Mutex;

    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let name = TeamName::parse("long-history").unwrap();
    let team = RunId("run:replay".into());
    let issue = |id: &str| RunTransition::IssueTask {
        by: MemberId("lead".into()),
        task: Task {
            id: TaskId(id.into()),
            member: MemberId("worker".into()),
            summary: "Check the result".into(),
            touching: vec![],
            acceptance: vec!["Record the result".into()],
        },
    };
    let result = |task: &str| RunTransition::RecordReport {
        task: TaskId(task.into()),
        report: Report {
            id: ReportId(format!("result-{task}")),
            kind: ReportKind::Result,
            by: MemberId("worker".into()),
        },
    };
    let entry = |id: &str, seat: &Seat, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 5,
        source_at: None,
        actor: LedgerActor {
            expected_placement_event: None,
            member: Some(seat.placement.seat.member.clone()),
            role: Some(seat.placement.seat.role.clone()),
            session_id: Some(seat.binding.session_id.clone()),
        },
        node_id: None,
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition,
        },
    };

    if seed_empty_fixture && storage.read_run_events(&team).await.unwrap().is_empty() {
        worker(&storage, "replay-node", 1).await;
        let [lead, member] = seed_team_with_name(
            &storage,
            &team.0,
            "owner",
            "replay-node",
            1,
            Some(name.clone()),
        )
        .await;
        for id in ["result-target", "close-target"] {
            storage
                .append_bound_member_command(&entry(id, &lead, issue(id)), &lead.binding)
                .await
                .unwrap();
        }
        storage
            .append_member_report_with_notification(
                &entry("seed-result", &member, result("close-target")),
                &member.binding,
                "Fixture Result",
                None,
            )
            .await
            .map(|(result, _)| result)
            .unwrap();
        let mut tx = storage.begin_ledger_write().await.unwrap();
        const FILL: &str = "WITH RECURSIVE ordinal(n) AS (
                VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < 19994
            )
            INSERT INTO azami_ledger_events (event_id, run_id, event_type, schema_version, occurred_at, transition)
            SELECT 'fill-' || n, $1, 'message_recorded', 1, 5,
                   '{\"message_recorded\":{\"by\":\"worker\"}}' FROM ordinal";
        assert_eq!(
            execute!(&mut tx, |conn| sqlx::query(FILL)
                .bind(&team.0)
                .execute(conn))
            .unwrap(),
            19_994
        );
        tx.finish(Ok(())).await.unwrap();
    }
    // Count a cold read, without what the setup commands kept.
    storage.writer_histories.forget_fixture_prefixes();

    let seats = ["lead", "worker"].map(|role| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: team.clone(),
                member: MemberId(role.into()),
                role: RoleId(role.into()),
                team_name: Some(name.clone()),
            },
            event_id: format!("{}-{role}", team.0),
            ended: false,
            inferred_task: None,
        },
        binding: SeatBinding {
            window_id: None,
            node_id: "replay-node".into(),
            pane_id: format!("{}-{role}", team.0),
            session_id: format!("session-{}-{role}", team.0),
        },
        digest: [65; 32],
    });
    let [lead, member] = &seats;
    let query = |seat: &Seat| MemberEntryQuery {
        binding: if seat.binding == lead.binding {
            &lead.binding
        } else {
            &member.binding
        },
        team: None,
        team_name: None,
        authorize: None,
        allow_ended_coordinator: false,
        infer_task: false,
    };
    let before = storage.read_run_events(&team).await.unwrap();
    assert_eq!(before.len(), 20_000);

    for (label, destination) in [
        (
            "message",
            MessageRoute::OwnMember(member.placement.seat.member.clone()).into(),
        ),
        ("message-named", MessageDestination::TeamName(name.clone())),
    ] {
        replay_sample(label, async {
            let reply: Result<(), &str> = storage
                .prepare_entry_message(
                    query(lead),
                    lead.scope().credential,
                    MessageEntryIntent::Fresh(destination),
                    [0; 32],
                    |seats| {
                        assert_eq!(seats.as_slice(), std::slice::from_ref(&lead.placement));
                        Ok((lead.placement.clone(), ()))
                    },
                    |_, (), _| Err("fixture rolls back after reservation"),
                )
                .await
                .unwrap();
            assert_eq!(reply, Err("fixture rolls back after reservation"));
        })
        .await;
    }

    for (label, seat, transition) in [
        ("task", lead, issue("trial-task")),
        ("result", member, result("result-target")),
        (
            "close",
            lead,
            RunTransition::CloseTask {
                by: lead.placement.seat.member.clone(),
                task: TaskId("close-target".into()),
            },
        ),
    ] {
        replay_sample(label, async {
            let out = Mutex::new(None);
            let observe_outcome = |outcome| *out.lock().unwrap() = Some(outcome);
            let consume = |placements: &[MemberPlacement]| {
                assert_eq!(placements, std::slice::from_ref(&seat.placement));
                Ok(())
            };
            let admission = MemberWriteAdmission {
                query: query(seat),
                credential: seat.scope().credential,
                consume: &consume,
                confirm_live: &|| Err(LedgerError::MemberObservationUnavailable),
                commit_gate: None,
                record_outcome: &observe_outcome,
            };
            let proposed = entry(label, seat, transition);
            let result = match label {
                "task" => {
                    storage
                        .append_prepared_task_fenced_delivery(
                            &proposed,
                            crate::TaskOfferChecks::default(),
                            |_, _| Ok(("trial-generation".into(), true)),
                            admission,
                        )
                        .await
                }
                "result" => {
                    storage
                        .append_prepared_member_report(&proposed, "Trial result", admission)
                        .await
                }
                _ => {
                    storage
                        .append_task_close_with_admission(
                            &proposed,
                            &seat.binding,
                            |_, _, _, _| unreachable!("fixture has no outstanding input"),
                            Some(admission),
                        )
                        .await
                }
            };
            assert!(matches!(
                result,
                Err(LedgerError::MemberObservationUnavailable)
            ));
            assert_eq!(*out.lock().unwrap(), Some(MemberWriteOutcome::RolledBack));
        })
        .await;
    }
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert_eq!(
        query!(&mut tx, |conn| sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM azami_message_preparations"
        )
        .fetch_one(conn))
        .unwrap(),
        0
    );
    for command in ["task", "result", "close"] {
        assert!(
            recorded_range(tx.connection(), command)
                .await
                .unwrap()
                .is_none()
        );
    }
    tx.finish(Ok(())).await.unwrap();
}

#[tokio::test]
async fn expired_notice_cleanup_commits_one_batch_per_sweep() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query(
            "WITH RECURSIVE ordinal(n) AS (
                 VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < $1
             )
             INSERT INTO azami_continuation_notices
                 (command_id, delivery_id, team_id, member_id, node_id, deadline_ms,
                  state, affected_member, moved)
             SELECT 'command:' || n, 'delivery:' || n, 'run:expired', 'target',
                    'node', 1, 'pending', 'target', FALSE FROM ordinal",
        )
        .bind(CLEANUP_BATCH + 1)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    for expected in [1, 0] {
        storage.sweep_messages_dispatching(|_| {}).await.unwrap();
        let mut read = storage.begin_ledger_read().await.unwrap();
        let pending = query!(&mut read, |conn| {
            sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM azami_continuation_notices WHERE state = 'pending'",
            )
            .fetch_one(conn)
        })
        .unwrap();
        read.finish(Ok(())).await.unwrap();
        assert_eq!(pending, expected);
    }
}

#[tokio::test]
async fn one_message_sweep_reconciles_notices_in_later_teams() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let mut storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "sweep-capacity-node";
    worker(&storage, node, 49).await;

    let earlier_node = "sweep-capacity-earlier-node";
    worker(&storage, earlier_node, 51).await;
    for team in ["run:sweep-capacity-a", "run:sweep-capacity-b"] {
        let [sender, recipient] = seed_team(&storage, team, "owner", earlier_node, 51).await;
        let route = MessageRoute::OwnMember(recipient.placement.seat.member.clone());
        for _ in 0..8 {
            send(&storage, &sender, route.clone(), "Keep this notice pending").await;
        }
    }

    let [sender, recipient, other] = seed_team_with_roles(
        &storage,
        "run:sweep-capacity-z",
        "owner",
        None,
        [("lead", node, 49), ("worker", node, 49), ("peer", node, 49)],
    )
    .await;
    let route = MessageRoute::OwnMember(recipient.placement.seat.member.clone());
    for _ in 0..8 {
        send(
            &storage,
            &sender,
            route.clone(),
            "Notice before the seat move",
        )
        .await;
    }
    let [moved, _] = swap(&storage, &recipient, &other, "sweep-capacity-move").await;

    storage
        .revoke_worker_registration(earlier_node)
        .await
        .unwrap();
    let (diagnostics, _records, mut acquisitions) = crate::writer_diagnostics::tests::recorder(8);
    storage.writer_diagnostics = diagnostics;
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        storage.sweep_messages_dispatching(|_| {}),
    )
    .await
    .expect("one pass must fit the production sweep budget")
    .unwrap();

    let writers = std::iter::from_fn(|| acquisitions.try_recv().ok()).count();

    let body = "Notify the relocated Member";
    let prepared = existing_prepare(&storage, &sender, route, body).await;
    let written = storage
        .submit_message(sender.scope(), &prepared.command_id, body)
        .await
        .unwrap();
    assert!(
        matches!(
            &written.notice,
            MessageNotice::Pending { destination, .. } if destination == &moved.binding
        ),
        "{written:?}"
    );
    // One expiry transaction and two reconciliation transactions for 24 notices.
    assert_eq!(writers, 3);
}

#[tokio::test]
async fn unreadable_notice_history_does_not_block_expiry_or_the_rest_of_its_page() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "sweep-isolation-node";
    worker(&storage, node, 47).await;
    let [sender, recipient] =
        seed_team(&storage, "run:sweep-isolation", "sweep-owner", node, 47).await;
    let route = MessageRoute::OwnMember(recipient.placement.seat.member.clone());
    let expired = send(&storage, &sender, route.clone(), "Expire this body").await;
    send(&storage, &sender, route, "Keep this notice pending").await;
    let command = expired.id.strip_prefix("message:").unwrap();

    let healthy_node = "sweep-isolation-healthy-node";
    worker(&storage, healthy_node, 46).await;
    let [healthy_sender, healthy_recipient] = seed_team(
        &storage,
        "run:sweep-isolation-z",
        "sweep-owner",
        healthy_node,
        46,
    )
    .await;
    let healthy = send(
        &storage,
        &healthy_sender,
        MessageRoute::OwnMember(healthy_recipient.placement.seat.member.clone()),
        "Reconcile this notice",
    )
    .await;
    storage
        .revoke_worker_registration(healthy_node)
        .await
        .unwrap();

    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_messages SET expires_ms = 1 WHERE command_id = $1")
            .bind(command)
            .execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_notices SET deadline_ms = 1 WHERE command_id = $1")
            .bind(command)
            .execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query(
            "INSERT INTO azami_ledger_events
             (event_id, run_id, event_type, schema_version, occurred_at, transition)
             VALUES ('unreadable-notice-history', $1, 'message_recorded', 1, 5, '{}')",
        )
        .bind(&sender.team().0)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let sweep = storage.sweep_messages_dispatching(|_| {}).await;

    let mut read = storage.begin_ledger_read().await.unwrap();
    let swept = query!(&mut read, |conn| {
        sqlx::query_scalar::<_, i32>("SELECT body_swept FROM azami_messages WHERE command_id = $1")
            .bind(command)
            .fetch_one(conn)
    })
    .unwrap();
    let state = query!(&mut read, |conn| {
        sqlx::query_scalar::<_, String>(
            "SELECT state FROM azami_message_notices WHERE command_id = $1",
        )
        .bind(command)
        .fetch_one(conn)
    })
    .unwrap();
    let healthy_state = query!(&mut read, |conn| {
        sqlx::query_scalar::<_, String>(
            "SELECT state FROM azami_message_notices WHERE command_id = $1",
        )
        .bind(healthy.id.strip_prefix("message:").unwrap())
        .fetch_one(conn)
    })
    .unwrap();
    read.finish(Ok(())).await.unwrap();
    assert_eq!((swept, state.as_str()), (1, "expired"));
    assert_eq!(healthy_state, "suppressed");
    assert_eq!(sweep.unwrap(), (0, 1));
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database"]
async fn postgres_message_sweep_does_not_hold_the_writer_while_history_is_blocked() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    let storage = Storage::connect(url).await.unwrap();
    let options = url.parse::<sqlx::postgres::PgConnectOptions>().unwrap();
    message_sweep_history_blocked(&storage, &options).await;
}

async fn message_sweep_history_blocked(
    storage: &Storage,
    options: &sqlx::postgres::PgConnectOptions,
) {
    use crate::ledger::member_discovery_tests::counted_rows;
    use sqlx::Connection as _;
    use std::time::Duration;

    const EVENTS: usize = 6_300;
    const TEAMS: usize = 3;
    const NODE: &str = "message-sweep-writer-node";
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(storage, NODE, 48).await;
    let mut expired_command = String::new();
    for index in 0..TEAMS {
        let team_id = format!("run:message-sweep-writer-{index}");
        let [sender, recipient] = seed_team(storage, &team_id, "sweep-owner", NODE, 48).await;
        let route = MessageRoute::OwnMember(recipient.placement.seat.member.clone());
        send(storage, &sender, route.clone(), "Keep this notice pending").await;
        if index == 0 {
            let body = "Expire this body";
            let prepared = existing_prepare(storage, &sender, route, body).await;
            let expired = storage
                .submit_direct_message(
                    sender.scope(),
                    &prepared.command_id,
                    body.as_bytes(),
                    || Ok(()),
                )
                .await
                .unwrap();
            expired_command = expired.receipt.id.strip_prefix("message:").unwrap().into();
        }
        let team = sender.team();
        let fill =
            i64::try_from(EVENTS - storage.read_run_events(&team).await.unwrap().len()).unwrap();
        let mut tx = storage.begin_ledger_write().await.unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query(
                "WITH RECURSIVE ordinal(n) AS (
                     VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < $2
                 )
                 INSERT INTO azami_ledger_events
                     (event_id, run_id, event_type, schema_version, occurred_at, transition)
                 SELECT $1 || '-event-' || n, $1, 'message_recorded', 1, 5,
                        '{\"message_recorded\":{\"by\":\"worker\"}}' FROM ordinal",
            )
            .bind(&team.0)
            .bind(fill)
            .execute(conn)
        })
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_messages SET expires_ms = 1 WHERE command_id = $1")
            .bind(&expired_command)
            .execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_notices SET deadline_ms = 1 WHERE command_id = $1")
            .bind(&expired_command)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let mut connection = sqlx::PgConnection::connect_with(options).await.unwrap();
    let mut blocker = connection.begin().await.unwrap();
    sqlx::query("LOCK TABLE azami_ledger_events IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();
    let mut sweep = std::pin::pin!(counted_rows(storage.sweep_messages_dispatching(|_| {})));
    let prove_progress = async {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let blocked = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (
                        SELECT 1 FROM pg_locks WHERE relation = 'azami_ledger_events'::regclass
                        AND database = (SELECT oid FROM pg_database WHERE datname = current_database())
                        AND NOT granted
                    )",
                )
                .fetch_one(&mut *blocker)
                .await
                .unwrap();
                if blocked {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the sweep must reach the blocked history query");
        let started = std::time::Instant::now();
        let result =
            tokio::time::timeout(Duration::from_secs(1), storage.begin_ledger_write()).await;
        println!(
            "notice_sweep competing_writer_us={} acquired={}",
            started.elapsed().as_micros(),
            result.is_ok()
        );
        let mut writer = result
            .expect("history replay still holds the Ledger writer")
            .unwrap();
        let swept = query!(&mut writer, |conn| {
            sqlx::query_scalar::<_, i32>(
                "SELECT body_swept FROM azami_messages WHERE command_id = $1",
            )
            .bind(&expired_command)
            .fetch_one(conn)
        })
        .unwrap();
        assert_eq!(swept, 1, "history replay cannot delay body expiry");
        let queued = query!(&mut writer, |conn| {
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM azami_direct_deliveries
                    WHERE delivery_id = 'non-delivery:delivery:message:' || $1)",
            )
            .bind(&expired_command)
            .fetch_one(conn)
        })
        .unwrap();
        assert!(queued, "history replay cannot delay the sender notice");
        writer.finish(Ok(())).await.unwrap();
    };
    tokio::select! {
        early = &mut sweep => panic!("sweep returned before history was released: {early:?}"),
        () = prove_progress => {}
    }
    blocker.rollback().await.unwrap();
    let (result, replays, rows) = sweep.await;
    assert_eq!(result.unwrap(), (0, 1));
    assert_eq!((replays, rows), (TEAMS, TEAMS * EVENTS));
    println!("notice_sweep cold_replays={replays} cold_rows={rows}");
    let (result, replays, rows) = counted_rows(storage.sweep_messages_dispatching(|_| {})).await;
    assert_eq!(result.unwrap(), (0, 0));
    assert_eq!((replays, rows), (0, 0));
    println!("notice_sweep warm_replays={replays} warm_rows={rows}");
    verify_notice_sweep_resumes_after_timeout(storage, &mut connection).await;
}

async fn verify_notice_sweep_resumes_after_timeout(
    storage: &Storage,
    connection: &mut sqlx::PgConnection,
) {
    use sqlx::Connection as _;
    use std::time::Duration;

    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query(
            "INSERT INTO azami_continuation_notices
                 (command_id, delivery_id, team_id, member_id, node_id, deadline_ms,
                  state, affected_member, moved)
             SELECT 'batch-command-' || n, 'batch-' || lpad(n::text, 2, '0'),
                    'run:message-sweep-writer-0', 'worker', 'message-sweep-writer-node',
                    $1::bigint, 'pending', 'worker', FALSE FROM generate_series(1, 32) AS n
             UNION ALL
             SELECT 'batch-command-33', 'batch-33', 'run:message-sweep-writer-1',
                    'worker', 'message-sweep-writer-node', $1, 'pending', 'worker', FALSE",
        )
        .bind(i64::MAX)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    // The second page cannot commit until its row lock is released.
    let lock_page = "SELECT 1 FROM azami_continuation_notices
                     WHERE delivery_id = 'batch-17' FOR UPDATE";
    let mut blocker = connection.begin().await.unwrap();
    sqlx::query(lock_page).execute(&mut *blocker).await.unwrap();
    assert!(
        tokio::time::timeout(
            Duration::from_secs(2),
            storage.sweep_messages_dispatching(|_| {})
        )
        .await
        .is_err()
    );
    // Let PostgreSQL finish the blocked statement and roll back the dropped transaction.
    blocker.rollback().await.unwrap();

    let mut tx = storage.begin_ledger_write().await.unwrap();
    let completed = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM azami_continuation_notices WHERE state = 'suppressed'",
        )
        .fetch_one(conn)
    })
    .unwrap();
    assert_eq!(
        completed, 16,
        "only the first page committed before the deadline"
    );

    // A new notice before the checkpoint belongs to the next pass.
    execute!(&mut tx, |conn| {
        sqlx::query(
            "INSERT INTO azami_continuation_notices
                 (command_id, delivery_id, team_id, member_id, node_id, deadline_ms,
                  state, affected_member, moved)
             VALUES ('batch-command-0', 'batch-00', 'run:message-sweep-writer-0',
                     'worker', 'message-sweep-writer-node', $1, 'pending', 'worker', FALSE)",
        )
        .bind(i64::MAX)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    // Block the same page again. The next sweep must reach the later Team.
    let mut blocker = connection.begin().await.unwrap();
    sqlx::query(lock_page).execute(&mut *blocker).await.unwrap();
    tokio::time::timeout(
        Duration::from_secs(2),
        storage.sweep_messages_dispatching(|_| {}),
    )
    .await
    .expect("the next sweep must skip the blocked page")
    .unwrap();
    let mut read = storage.begin_ledger_read().await.unwrap();
    let pending = query!(&mut read, |conn| {
        sqlx::query_scalar::<_, String>(
            "SELECT delivery_id FROM azami_continuation_notices WHERE state = 'pending'
             ORDER BY delivery_id",
        )
        .fetch_all(conn)
    })
    .unwrap();
    read.finish(Ok(())).await.unwrap();
    let expected = std::iter::once("batch-00".to_owned())
        .chain((17..=32).map(|n| format!("batch-{n}")))
        .collect::<Vec<_>>();
    assert_eq!(pending, expected, "the later Team's notice was reconciled");

    blocker.rollback().await.unwrap();
    storage.sweep_messages_dispatching(|_| {}).await.unwrap();
    let mut read = storage.begin_ledger_read().await.unwrap();
    let pending = query!(&mut read, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM azami_continuation_notices WHERE state = 'pending'",
        )
        .fetch_one(conn)
    })
    .unwrap();
    read.finish(Ok(())).await.unwrap();
    assert_eq!(pending, 0, "the next pass revisited the skipped page");
}

#[tokio::test]
#[ignore = "structural trial uses a disposable long-history Ledger"]
async fn sqlite_idle_message_notice_replays() {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("notice.sqlite").display()
    );
    Box::pin(idle_message_notice_replays(&url)).await;
}

#[tokio::test]
#[ignore = "structural trial uses a dedicated disposable PostgreSQL database"]
async fn postgres_idle_message_notice_replays() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    Box::pin(idle_message_notice_replays(url)).await;
}

async fn idle_message_notice_replays(url: &str) {
    use crate::ledger::member_discovery_tests::counted_rows;
    const EVENTS: usize = 6_300;
    const NODE: &str = "notice-trial-node";
    let expected =
        std::env::var("AZAMI_NOTICE_EXPECTED_REPLAYS").unwrap_or_else(|_| "candidate".into());
    assert!(matches!(expected.as_str(), "baseline" | "candidate"));
    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, NODE, 11).await;
    let [lead, worker] = seed_team(&storage, "run:notice-trial", "trial-owner", NODE, 11).await;
    let message = send(
        &storage,
        &lead,
        MessageRoute::OwnMember(worker.placement.seat.member.clone()),
        "Keep this notice pending",
    )
    .await;
    let team = lead.team();
    let initial = storage.read_run_events(&team).await.unwrap().len();
    let fill = i64::try_from(EVENTS - initial).unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert_eq!(
        execute!(&mut tx, |conn| sqlx::query(
            "WITH RECURSIVE ordinal(n) AS (
                VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < $2
             )
             INSERT INTO azami_ledger_events (
                 event_id, run_id, event_type, schema_version, occurred_at, transition
             )
             SELECT 'idle-notice-event-' || n, $1, 'message_recorded', 1, 5,
                    '{\"message_recorded\":{\"by\":\"worker\"}}' FROM ordinal"
        )
        .bind(&team.0)
        .bind(fill)
        .execute(conn))
        .unwrap(),
        fill as u64
    );
    tx.finish(Ok(())).await.unwrap();
    let before = storage.read_run_events(&team).await.unwrap();
    assert_eq!(before.len(), EVENTS);

    let discovery = Storage::connect(url).await.unwrap();
    let (_, replays, rows) = counted_rows(async {
        for _ in 0..60 {
            let offers = discovery
                .message_notice_candidates(NODE, "unchanged-generation")
                .await
                .unwrap();
            let [offer] = offers.as_slice() else {
                panic!("expected one pending notice")
            };
            assert_eq!(offer.message_id, message.id);
            assert_eq!(offer.destination, worker.binding);
            assert_eq!(offer.attempt, 1);
        }
    })
    .await;
    let scan_expected = if expected == "baseline" { 60 } else { 1 };
    assert_eq!((replays, rows), (scan_expected, scan_expected * EVENTS));
    println!("notice_replay_count scan calls=60 replays={replays} rows={rows}");

    let cleanup = Storage::connect(url).await.unwrap();
    let (_, replays, rows) = counted_rows(async {
        for _ in 0..2 {
            assert_eq!(
                cleanup.sweep_messages_dispatching(|_| {}).await.unwrap(),
                (0, 0)
            );
        }
    })
    .await;
    let sweep_expected = if expected == "baseline" { 2 } else { 1 };
    assert_eq!((replays, rows), (sweep_expected, sweep_expected * EVENTS));
    println!("notice_replay_count sweep calls=2 replays={replays} rows={rows}");

    let mut read = storage.begin_ledger_read().await.unwrap();
    let state: String = query!(&mut read, |conn| {
        sqlx::query_scalar("SELECT state FROM azami_message_notices WHERE delivery_id = $1")
            .bind(format!("delivery:{}", message.id))
            .fetch_one(conn)
    })
    .unwrap();
    read.finish(Ok(())).await.unwrap();
    assert_eq!(state, "pending");
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before);

    let mut offers = storage
        .message_notice_candidates(NODE, "reserve-generation")
        .await
        .unwrap();
    let mut offer = offers.pop().unwrap();
    assert!(offers.is_empty());
    let session = std::mem::replace(
        &mut offer.destination.session_id,
        "different-session".into(),
    );
    let (reserved, _, rows) = counted_rows(storage.reserve_message_notice(
        &offer,
        "reserve-generation",
        worker.scope().credential,
        || panic!("a mismatched session cannot reserve a Delivery"),
    ))
    .await;
    assert!(!reserved.unwrap());
    assert_eq!(rows, 0);
    println!("seat_history_rows delivery_stale rows={rows}");

    offer.destination.session_id = session;
    let (reserved, _, rows) = counted_rows(storage.reserve_message_notice(
        &offer,
        "reserve-generation",
        worker.scope().credential,
        || Ok(()),
    ))
    .await;
    assert!(reserved.unwrap());
    let reserve_expected = if expected == "baseline" { EVENTS } else { 0 };
    assert_eq!(
        rows, reserve_expected,
        "discovery warms the reservation history"
    );
    println!("seat_history_rows delivery_current rows={rows}");
}

#[tokio::test]
async fn sqlite_window_notices_isolate_unreadable_teams() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    window_notices_isolate_teams(fixture.url(), false).await;
    fixture.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database"]
async fn postgres_window_notices_isolate_unreadable_teams() {
    let fixture = crate::PostgresDatabase::create().await.unwrap();
    window_notices_isolate_teams(fixture.url(), false).await;
}

#[tokio::test]
async fn sqlite_window_notices_isolate_full_team_mailboxes() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    window_notices_isolate_teams(fixture.url(), true).await;
    fixture.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database"]
async fn postgres_window_notices_isolate_full_team_mailboxes() {
    let fixture = crate::PostgresDatabase::create().await.unwrap();
    window_notices_isolate_teams(fixture.url(), true).await;
}

async fn window_notices_isolate_teams(url: &str, full_mailbox: bool) {
    use crate::ledger::delivery_scan_tests::append_events;
    use azami_formation::{Task, TaskId};

    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let node = "window-notice-node";
    let bad = "run:first-team";
    let good = "run:healthy-team";
    let lost = "shared-lost-window";
    worker(&storage, node, 18).await;
    for team in [bad, good] {
        let [lead, member] = seed_team_with_roles(
            &storage,
            team,
            "operator",
            None,
            [("lead", node, 18), ("worker", node, 18)],
        )
        .await;
        let task_id = format!("task:{team}");
        append_events(
            &storage,
            team,
            &lead.binding,
            [(
                task_id.clone(),
                RunTransition::IssueTask {
                    by: lead.placement.seat.member.clone(),
                    task: Task {
                        id: TaskId(task_id.clone()),
                        member: member.placement.seat.member.clone(),
                        summary: "Keep open work".into(),
                        touching: vec![],
                        acceptance: vec![],
                    },
                },
            )],
        )
        .await;
        let mut tx = storage.begin_ledger_write().await.unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query("UPDATE azami_delivery_seats SET window_id = $1 WHERE team_id = $2 AND member_id = 'worker'")
                .bind(lost)
                .bind(team)
                .execute(conn)
        })
        .unwrap();
        let now = database_time_ms(&mut tx).await.unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query(
                "INSERT INTO azami_pending_window_notices
                (command_id, team_id, member_id, observed_ms, task_count, task_ids, reason)
                VALUES ($1, $2, 'worker', $3, 1, $4, 'waiting_for_coordinator')",
            )
            .bind(format!("window-task-notice:pending-{team}"))
            .bind(team)
            .bind(now)
            .bind(serde_json::to_string(&[task_id]).unwrap())
            .execute(conn)
        })
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
    }

    let mut tx = storage.begin_ledger_write().await.unwrap();
    if full_mailbox {
        execute!(&mut tx, |conn| {
            sqlx::query("INSERT INTO azami_message_body_usage (team, member, bytes) VALUES ($1, 'lead', 67108864)")
                .bind(bad)
                .execute(conn)
        })
        .unwrap();
    } else {
        execute!(&mut tx, |conn| {
            sqlx::query("UPDATE azami_ledger_events SET transition = '{' WHERE event_id = $1")
                .bind(format!("{bad}-start"))
                .execute(conn)
        })
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();
    let storage = Storage::from_pool(match &storage.pool {
        Pool::Sqlite(pool) => Pool::Sqlite(pool.clone()),
        Pool::Postgres(pool) => Pool::Postgres(pool.clone()),
    });
    let render: WindowTaskNoticeRenderer = |_, _, _, _, _| Some("Window closed".into());

    let record =
        || storage.record_window_task_notices(node, lost, std::future::ready(Some(())), render);
    let recorded = record().await.unwrap();
    let addressed = storage
        .address_pending_window_notices(node, None, render)
        .await;
    let healthy = MessageEndpoint {
        team: RunId(good.into()),
        member: MemberId("lead".into()),
    };
    assert_eq!(
        recorded.recipients.as_slice(),
        std::slice::from_ref(&healthy)
    );
    assert_eq!(recorded.retry_needed, full_mailbox);
    assert_eq!(addressed, Ok(vec![healthy.clone()]));
    let mut tx = storage.begin_ledger_read().await.unwrap();
    let (pending, bytes) = query!(&mut tx, |conn| {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT (SELECT COUNT(*) FROM azami_pending_window_notices),
                (SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = '')",
        )
        .fetch_one(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(pending, 1);
    assert_eq!(bytes, 2 * i64::try_from("Window closed".len()).unwrap());
    if full_mailbox {
        let still_full = record().await.unwrap();
        assert!(still_full.retry_needed);
        assert_eq!(still_full.recipients, [healthy]);

        let mut write = storage.begin_ledger_write().await.unwrap();
        execute!(&mut write, |conn| {
            sqlx::query(
                "UPDATE azami_message_body_usage SET bytes = 0 WHERE team = $1 AND member = 'lead'",
            )
            .bind(bad)
            .execute(conn)
        })
        .unwrap();
        write.finish(Ok(())).await.unwrap();
        let previously_full = MessageEndpoint {
            team: RunId(bad.into()),
            member: MemberId("lead".into()),
        };
        for _ in 0..2 {
            let retried = record().await.unwrap();
            assert!(!retried.retry_needed);
            assert!(retried.recipients.contains(&previously_full));
        }
        let mut read = storage.begin_ledger_read().await.unwrap();
        let counts = query!(&mut read, |conn| {
            sqlx::query_as::<_, (i64, i64, i64)>(
                "WITH initial_notices AS (
                    SELECT m.recipient_team FROM azami_messages m
                    JOIN azami_direct_deliveries d ON d.message_sequence = m.sequence
                    WHERE m.command_id NOT LIKE 'window-task-notice:pending-%'
                 )
                 SELECT (SELECT COUNT(*) FROM initial_notices WHERE recipient_team = $1),
                        (SELECT COUNT(*) FROM initial_notices WHERE recipient_team = $2),
                        (SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = '')",
            )
            .bind(bad)
            .bind(good)
            .fetch_one(conn)
        })
        .unwrap();
        read.finish(Ok(())).await.unwrap();
        assert_eq!(
            counts,
            (1, 1, 3 * i64::try_from("Window closed".len()).unwrap())
        );
    }
    drop(reader);
    crate::test_fixtures::close_pool(&storage).await;
}

#[tokio::test]
async fn sqlite_window_loss_notices_read_only_the_warm_team_suffix() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    window_loss_notices_read_only_the_warm_team_suffix(fixture.url()).await;
    fixture.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database"]
async fn postgres_window_loss_notices_read_only_the_warm_team_suffix() {
    let fixture = crate::PostgresDatabase::create().await.unwrap();
    window_loss_notices_read_only_the_warm_team_suffix(fixture.url()).await;
}

async fn window_loss_notices_read_only_the_warm_team_suffix(url: &str) {
    use crate::ledger::{delivery_scan_tests::append_events, member_discovery_tests::counted_rows};
    use azami_formation::{Task, TaskId};

    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let node = "window-loss-history-node";
    worker(&storage, node, 18).await;
    let roles = [
        "lead", "worker", "worker-b", "worker-c", "worker-d", "worker-e",
    ];
    let [lead, assignees @ ..] = seed_team_with_roles(
        &storage,
        "run:window-loss-history",
        "operator",
        None,
        roles.map(|role| (role, node, 18)),
    )
    .await;
    let window = |seat: &Seat| format!("window-{}", seat.placement.seat.member.0);
    for seat in std::iter::once(&lead).chain(&assignees) {
        storage
            .remember_direct_window(
                node,
                &seat.binding.pane_id,
                &seat.binding.session_id,
                &window(seat),
            )
            .await
            .unwrap();
    }
    let run = lead.team();
    append_events(
        &storage,
        &run.0,
        &lead.binding,
        assignees.iter().map(|seat| {
            let member = seat.placement.seat.member.clone();
            let id = format!("task:{}", member.0);
            (
                id.clone(),
                RunTransition::IssueTask {
                    by: lead.placement.seat.member.clone(),
                    task: Task {
                        id: TaskId(id),
                        member,
                        summary: "Keep open work".into(),
                        touching: vec![],
                        acceptance: vec![],
                    },
                },
            )
        }),
    )
    .await;
    writer_trial::fill_history(&storage, &run, 30_000, "window-loss-filler-").await;
    assert_eq!(
        storage
            .with_run_history(&run, |_, events| events.iter().count())
            .await
            .unwrap(),
        Some(30_000)
    );

    let render: WindowTaskNoticeRenderer = |_, _, member, count, tasks| {
        assert_eq!(count, 1);
        Some(format!("{} {}", member.0, tasks[0].0))
    };
    let lead_member = &lead.placement.seat.member;
    let (_, record_reads, record_rows) = counted_rows(async {
        for assignee in &assignees {
            assert_eq!(
                storage
                    .record_window_task_notices(
                        node,
                        &window(assignee),
                        std::future::ready(Some(())),
                        render
                    )
                    .await
                    .unwrap()
                    .recipients,
                [MessageEndpoint {
                    team: run.clone(),
                    member: lead_member.clone()
                }]
            );
        }
    })
    .await;
    let lead_window = window(&lead);
    let waiting = storage
        .waiting_direct_messages_for_window(node, Some(&lead.binding.pane_id), Some(&lead_window))
        .await
        .unwrap();
    assert!(waiting.malformed.is_empty());
    assert_eq!(waiting.ready.len(), assignees.len());
    let (_, offer_reads, offer_rows) = counted_rows(async {
        for (index, (notice, assignee)) in waiting.ready.iter().zip(&assignees).enumerate() {
            assert_eq!(&notice.recipient.member, lead_member);
            let member = &assignee.placement.seat.member.0;
            assert_eq!(notice.body, format!("{member} task:{member}"));
            let expires = notice.expires_ms.expect("window notice expiry");
            assert!(expires > waiting.as_of_ms && expires <= waiting.as_of_ms + BODY_MS);
            assert!(
                storage
                    .claim_direct_offer(
                        &notice.delivery_id,
                        node,
                        &lead_window,
                        &lead.binding.session_id,
                        lead_member,
                        &format!("{index:08x}")
                    )
                    .await
                    .unwrap()
                    .is_some()
            );
        }
    })
    .await;
    assert!(
        record_rows <= assignees.len() && offer_rows <= assignees.len(),
        "warm window loss read {record_rows} event rows across {record_reads} record queries and {offer_rows} rows across {offer_reads} offer queries"
    );
    eprintln!(
        "warm window loss: record {record_rows} rows in {record_reads} queries, offer {offer_rows} rows in {offer_reads} queries"
    );
    drop(reader);
    crate::test_fixtures::close_pool(&storage).await;
}

#[tokio::test]
async fn sqlite_window_loss_waits_for_a_coordinator_and_moves_only_proven_notices() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("ledger.sqlite");
    crate::test_fixtures::create_concurrent_sqlite_fixture(&database)
        .await
        .unwrap();
    let url = format!("sqlite://{}?mode=rwc", database.display());
    window_loss_waits_for_a_coordinator(&url).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database"]
async fn postgres_window_loss_waits_for_a_coordinator_and_moves_only_proven_notices() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    window_loss_waits_for_a_coordinator(url).await;
}

async fn window_loss_waits_for_a_coordinator(url: &str) {
    use azami_formation::{Task, TaskId};

    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "window-loss-storage";
    worker(&storage, node, 18).await;
    let name = TeamName::parse("window-loss-storage").unwrap();
    let [lead, assignee] = seed_team_with_name(
        &storage,
        "run:window-loss-storage",
        "owner",
        node,
        18,
        Some(name.clone()),
    )
    .await;
    let run = lead.team();
    let owner = SeatingActor::Operator {
        operator_id: "owner".into(),
    };
    let lost_window = "lost-storage-window";
    let lead_window = "lead-storage-window";
    for (seat, window) in [(&lead, lead_window), (&assignee, lost_window)] {
        storage
            .remember_direct_window(
                node,
                &seat.binding.pane_id,
                &seat.binding.session_id,
                window,
            )
            .await
            .unwrap();
    }
    let event = |id: &str, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 2,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: run.clone(),
            transition,
        },
    };
    let member = assignee.placement.seat.member.clone();
    let assignee_role = assignee.placement.seat.role.clone();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    append(
        tx.connection(),
        &event(
            "window-loss-work",
            RunTransition::IssueTask {
                by: lead.placement.seat.member.clone(),
                task: Task {
                    id: TaskId("task:lost-storage-work".into()),
                    member: member.clone(),
                    summary: "Preserve the notice".into(),
                    touching: vec![],
                    acceptance: vec!["Recover the work".into()],
                },
            },
        ),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let without_session = MemberId("coordinator-awaiting-session".into());
    let seating_plan =
        |mut change: NewLedgerEvent| {
            let command = change.command_id.clone().unwrap();
            let handovers = match &mut change.event.transition {
                RunTransition::ChangeSeat(SeatingChange::Transfer {
                    successor, tasks, ..
                }) => std::mem::take(tasks)
                    .into_iter()
                    .map(|task| RunTransition::SeatingHandover {
                        task,
                        successor: successor.clone(),
                        by: None,
                    })
                    .collect::<Vec<_>>(),
                _ => unreachable!(),
            };
            change.event_id = format!("{command}-seat");
            let mut entries = vec![
                event(
                    &command,
                    RunTransition::SeatingPlanApplied {
                        entries: 1 + handovers.len(),
                    },
                ),
                change,
            ];
            entries.extend(handovers.into_iter().enumerate().map(|(index, handover)| {
                NewLedgerEvent {
                    event_id: format!("{command}-handover-{index}"),
                    ..event(&command, handover)
                }
            }));
            entries
        };
    let seating = |id: &str, outgoing: &MemberId, incoming: &MemberId, session: &str| {
        let (pane, window) = if session.is_empty() {
            ("pending-lead-pane", "pending-lead-window")
        } else {
            ("later-pane", lead_window)
        };
        seating_plan(event(
            id,
            RunTransition::ChangeSeat(SeatingChange::Transfer {
                role: RoleId("lead".into()),
                outgoing: outgoing.clone(),
                successor: incoming.clone(),
                binding: SeatBinding {
                    pane_id: pane.into(),
                    window_id: Some(window.into()),
                    session_id: session.into(),
                    node_id: node.into(),
                },
                tasks: vec![],
            }),
        ))
    };
    let apply_seating = async |entries: Vec<NewLedgerEvent>| {
        let RunTransition::ChangeSeat(change) = &entries[1].event.transition else {
            unreachable!()
        };
        let history: Vec<_> = storage
            .read_run_events(&run)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.entry.event)
            .collect();
        let projected = Run::replay(&history).unwrap();
        let revision = projected.seating_revision(std::slice::from_ref(change));
        let result = storage
            .append_seating_with_notice(
                &entries,
                &owner,
                Some(&revision),
                None,
                crate::SeatingAdmission::new(|_| true),
                None,
            )
            .await;
        assert!(result.is_ok(), "{}: {result:?}", entries[0].event_id);
        let (_, _, binding) = change.placement().unwrap();
        if !binding.session_id.is_empty() {
            storage
                .remember_direct_window(
                    &binding.node_id,
                    &binding.pane_id,
                    &binding.session_id,
                    binding.window_id.as_deref().unwrap(),
                )
                .await
                .unwrap();
        }
    };
    apply_seating(seating(
        "window-loss-pending-seat",
        &lead.placement.seat.member,
        &without_session,
        "",
    ))
    .await;

    let render: WindowTaskNoticeRenderer = |_, _, member, count, tasks| {
        assert_eq!(count, 1);
        Some(format!("{} {}", member.0, tasks[0].0))
    };
    for _ in 0..2 {
        assert!(
            storage
                .record_window_task_notices(node, lost_window, std::future::ready(Some(())), render)
                .await
                .unwrap()
                .recipients
                .is_empty()
        );
    }
    use crate::StatusHistoryTarget;
    let read_status = async |storage: &Storage, target| {
        storage
            .with_status_history(target, |run, events| {
                assert_eq!(run.operator_id(), Some("owner"));
                Ok::<_, LedgerError>((events.iter().next_back().unwrap().sequence, true))
            })
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    };
    let status = async || {
        read_status(&storage, StatusHistoryTarget::Team(&run, None))
            .await
            .1
    };
    let waiting = status().await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].state, "waiting_for_placement");
    assert_eq!(waiting[0].task_ids, ["task:lost-storage-work"]);
    let successor = MemberId("window-loss-successor".into());
    apply_seating(seating(
        "window-loss-recover",
        &without_session,
        &successor,
        "later-session",
    ))
    .await;
    assert_eq!(
        status().await,
        waiting,
        "recovery does not rewrite the pending reason"
    );
    let recovered = Storage::connect(url).await.unwrap();
    for _ in 0..2 {
        recovered
            .address_pending_window_notices(node, Some("later-pane"), render)
            .await
            .unwrap();
    }
    let addressed = status().await;
    assert_eq!(addressed.len(), 1);
    assert_eq!(addressed[0].notice_id, waiting[0].notice_id);
    assert_eq!(addressed[0].observed_ms, waiting[0].observed_ms);
    assert_eq!(addressed[0].state, "waiting_for_route");
    assert!(
        addressed[0].task_ids.is_empty(),
        "addressed outcome comes from the existing Delivery"
    );
    let delivery = format!("delivery:message:{}", addressed[0].notice_id);
    let claim = storage
        .claim_direct_offer(
            &delivery,
            node,
            lead_window,
            "later-session",
            &successor,
            "abcdef23",
        )
        .await
        .unwrap();
    let (original_reference, _) = claim.expect("the notice has an input offer");
    assert!(
        storage
            .record_direct_message_outcome(
                &delivery,
                node,
                (lead_window, None),
                (ORIGIN, &lead.digest),
                direct::DirectMessageOutcome::InputUnknown("The input result was lost"),
            )
            .await
            .unwrap()
            .0
    );
    let move_worker = async |command: &str, outgoing: MemberId, successor: &str| {
        let binding = SeatBinding {
            window_id: Some(format!("{successor}-window")),
            pane_id: format!("{successor}-pane"),
            session_id: format!("{successor}-session"),
            node_id: node.into(),
        };
        apply_seating(seating_plan(event(
            command,
            RunTransition::ChangeSeat(SeatingChange::Transfer {
                role: assignee_role.clone(),
                outgoing,
                successor: MemberId(successor.into()),
                binding: binding.clone(),
                tasks: vec![TaskId("task:lost-storage-work".into())],
            }),
        )))
        .await;
        binding
    };
    let admitted_binding = move_worker("move-loss-worker", member, "second-loss-worker").await;
    let admitted_window = admitted_binding.window_id.as_deref().unwrap();
    storage.lose_next_prepared_commit_acknowledgement();
    let publication = storage
        .record_window_task_notices(node, admitted_window, std::future::ready(Some(())), render)
        .await;
    assert_eq!(publication.unwrap_err(), MessageError::CommitUnknown);

    let committed = status().await;
    let admitted = committed
        .iter()
        .find(|notice| notice.state == "waiting_for_route")
        .unwrap();
    let committed_range = async |connection: &Storage| {
        let mut read = connection.begin_ledger_read().await.unwrap();
        let range = recorded_range(read.connection(), &admitted.notice_id)
            .await
            .unwrap()
            .unwrap();
        read.finish(Ok(())).await.unwrap();
        (range.run_id, range.first_sequence, range.last_sequence)
    };
    let before_retry = committed_range(&storage).await;
    assert_eq!(before_retry.0, run.0);
    assert_eq!(before_retry.1, before_retry.2);
    let reopened = Storage::connect(url).await.unwrap();
    assert_eq!(
        reopened
            .record_window_task_notices(node, admitted_window, std::future::ready(Some(())), render)
            .await
            .unwrap()
            .recipients,
        [MessageEndpoint {
            team: run.clone(),
            member: successor.clone()
        }]
    );
    assert_eq!(committed_range(&reopened).await, before_retry);
    assert_eq!(status().await, committed);
    let admitted_delivery = format!("delivery:message:{}", admitted.notice_id);
    let offers = reopened
        .waiting_direct_messages(node, Some("later-pane"))
        .await
        .unwrap();
    let mut recovered_offers = offers
        .iter()
        .filter(|offer| offer.delivery_id == admitted_delivery);
    let offer = recovered_offers.next().unwrap();
    assert!(recovered_offers.next().is_none());
    assert_eq!(offer.recipient.member, successor);
    assert_eq!(offer.body, "second-loss-worker task:lost-storage-work");
    let (admitted_reference, _) = storage
        .claim_direct_offer(
            &admitted_delivery,
            node,
            lead_window,
            "later-session",
            &successor,
            "abcdef27",
        )
        .await
        .unwrap()
        .unwrap();
    assert!(
        storage
            .record_direct_message_outcome(
                &admitted_delivery,
                node,
                (lead_window, None),
                (ORIGIN, &lead.digest),
                direct::DirectMessageOutcome::CodexAwaitingPickup,
            )
            .await
            .unwrap()
            .0
    );

    let worker_binding = move_worker(
        "move-loss-worker-again",
        MemberId("second-loss-worker".into()),
        "third-loss-worker",
    )
    .await;
    assert_eq!(
        storage
            .record_window_task_notices(
                node,
                worker_binding.window_id.as_deref().unwrap(),
                std::future::ready(Some(())),
                render,
            )
            .await
            .unwrap()
            .recipients
            .len(),
        1
    );
    let unanswered_notice = status()
        .await
        .into_iter()
        .find(|notice| notice.state == "waiting_for_route")
        .unwrap();
    let unanswered_delivery = format!("delivery:message:{}", unanswered_notice.notice_id);
    let (unanswered_reference, _) = storage
        .claim_direct_offer(
            &unanswered_delivery,
            node,
            lead_window,
            "later-session",
            &successor,
            "abcdef29",
        )
        .await
        .unwrap()
        .unwrap();
    let worker_binding = move_worker(
        "move-loss-worker-for-proven-notice",
        MemberId("third-loss-worker".into()),
        "fourth-loss-worker",
    )
    .await;
    assert_eq!(
        storage
            .record_window_task_notices(
                node,
                worker_binding.window_id.as_deref().unwrap(),
                std::future::ready(Some(())),
                render,
            )
            .await
            .unwrap()
            .recipients
            .len(),
        1
    );
    let author = MemberId("fourth-loss-worker".into());
    let message_binding = SeatBinding {
        window_id: None,
        ..worker_binding.clone()
    };
    let author_scope = || MessageScope {
        team: &run,
        member: &author,
        binding: &message_binding,
        credential: (ORIGIN, &assignee.digest),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let private_body = "Keep the author's private Message in history";
    let prepared = storage
        .prepare_message(
            author_scope(),
            MessageRoute::OwnCoordinator,
            Sha256::digest(private_body).into(),
        )
        .await
        .unwrap();
    let private = storage
        .submit_direct_message(
            author_scope(),
            &prepared.command_id,
            private_body.as_bytes(),
            || Ok(()),
        )
        .await
        .unwrap()
        .receipt;
    let waiting = status().await;
    let proven = waiting
        .iter()
        .find(|notice| notice.state == "waiting_for_route")
        .unwrap();
    let proven_delivery = format!("delivery:message:{}", proven.notice_id);
    assert!(
        storage
            .claim_direct_offer(
                &proven_delivery,
                node,
                lead_window,
                "later-session",
                &successor,
                "abcdef25",
            )
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        storage
            .record_direct_message_outcome(
                &proven_delivery,
                node,
                (lead_window, None),
                (ORIGIN, &lead.digest),
                direct::DirectMessageOutcome::NotHandedOff("Native input never began"),
            )
            .await
            .unwrap()
            .0
    );
    let mut next_lead = lead.clone();
    next_lead.placement.seat.member = MemberId("window-loss-next".into());
    next_lead.binding = SeatBinding {
        window_id: Some("next-window".into()),
        pane_id: "next-pane".into(),
        session_id: "next-session".into(),
        node_id: node.into(),
    };
    let rotate = event(
        "window-loss-rotate",
        RunTransition::ChangeSeat(SeatingChange::Transfer {
            role: RoleId("lead".into()),
            outgoing: successor,
            successor: MemberId("window-loss-next".into()),
            tasks: vec![],
            binding: next_lead.binding.clone(),
        }),
    );
    apply_seating(seating_plan(rotate)).await;
    let final_status = status().await;
    assert_eq!(final_status.len(), 4);
    let restarted = Storage::connect(url).await.unwrap();
    assert_eq!(
        read_status(&restarted, StatusHistoryTarget::Team(&run, None))
            .await
            .1,
        final_status
    );
    let mut read = restarted.begin_ledger_read().await.unwrap();
    let (original_member, reference) = query!(&mut read, |conn| {
        sqlx::query_as::<_, (String, String)>(
            "SELECT d.member_id, r.direct_reference FROM azami_direct_deliveries d
             JOIN azami_delivery_references r ON r.delivery_id = d.delivery_id
             WHERE d.delivery_id = $1 AND r.direct_reference IS NOT NULL",
        )
        .bind(&delivery)
        .fetch_one(conn)
    })
    .unwrap();
    read.finish(Ok(())).await.unwrap();
    assert_eq!(original_member, "window-loss-successor");
    assert_eq!(reference, original_reference);
    let mut read = restarted.begin_ledger_read().await.unwrap();
    let (member, reference) = query!(&mut read, |conn| {
        sqlx::query_as::<_, (String, String)>(
            "SELECT d.member_id, r.direct_reference
             FROM azami_direct_deliveries d JOIN azami_delivery_references r USING (delivery_id)
             WHERE d.delivery_id = $1 AND d.state = 'waiting'
               AND d.outcome_ms IS NULL AND d.input_unknown = 0",
        )
        .bind(&unanswered_delivery)
        .fetch_one(conn)
    })
    .unwrap();
    let supplemental = query!(&mut read, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM azami_pending_window_notices WHERE team_id = $1",
        )
        .bind(&run.0)
        .fetch_one(conn)
    })
    .unwrap();
    read.finish(Ok(())).await.unwrap();
    assert_eq!(member, "window-loss-successor");
    assert_eq!(reference, unanswered_reference);
    assert_eq!(
        supplemental, 0,
        "the addressed outcomes have Ledger evidence"
    );
    assert!(
        restarted
            .claim_direct_offer(
                &unanswered_delivery,
                node,
                "next-window",
                "next-session",
                &MemberId("window-loss-next".into()),
                "abcdef2a",
            )
            .await
            .unwrap()
            .is_none()
    );
    let mut read = restarted.begin_ledger_read().await.unwrap();
    let (member, reference, reason, unknown) = query!(&mut read, |conn| {
        sqlx::query_as::<_, (String, String, String, i32)>(
            "SELECT d.member_id, r.direct_reference, d.reason, d.input_unknown
             FROM azami_direct_deliveries d JOIN azami_delivery_references r USING (delivery_id)
             WHERE d.delivery_id = $1 AND d.state = 'waiting' AND d.outcome_ms IS NULL",
        )
        .bind(&admitted_delivery)
        .fetch_one(conn)
    })
    .unwrap();
    read.finish(Ok(())).await.unwrap();
    assert_eq!(member, "window-loss-successor");
    assert_eq!(reference, admitted_reference);
    assert_eq!(reason, direct::CODEX_QUEUED);
    assert_eq!(
        unknown, 0,
        "Codex confirmed acceptance, distinct from an unknown outcome"
    );
    assert!(
        restarted
            .claim_direct_offer(
                &admitted_delivery,
                node,
                "next-window",
                "next-session",
                &MemberId("window-loss-next".into()),
                "abcdef28",
            )
            .await
            .unwrap()
            .is_none()
    );
    let history = restarted
        .sent_messages(author_scope(), false)
        .await
        .unwrap();
    assert_eq!(history.messages.len(), 1);
    assert_eq!(history.messages[0].message_id, private.id);
    assert_eq!(
        history.messages[0].recipient.member.0,
        "window-loss-successor"
    );
    let read_back = restarted
        .read_message(author_scope(), &private.id)
        .await
        .unwrap();
    assert_eq!(read_back.receipt, private);
    assert_eq!(read_back.body.as_deref(), Some(private_body));

    assert!(
        final_status
            .iter()
            .any(|notice| notice.notice_id == addressed[0].notice_id
                && notice.state == "input_outcome_unknown")
    );
    assert!(
        storage
            .claim_direct_offer(
                &proven_delivery,
                node,
                "next-window",
                "next-session",
                &MemberId("window-loss-next".into()),
                "abcdef26",
            )
            .await
            .unwrap()
            .is_some()
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_messages SET expires_ms = 0 WHERE command_id = $1")
            .bind(&addressed[0].notice_id)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage.sweep_messages_dispatching(|_| {}).await.unwrap().1,
        1
    );
    assert!(status().await.iter().any(|notice| {
        notice.notice_id == addressed[0].notice_id && notice.state == "input_outcome_unknown"
    }));

    assert!(
        storage
            .claim_direct_offer(
                &delivery,
                node,
                "next-window",
                "next-session",
                &MemberId("window-loss-next".into()),
                "abcdef24",
            )
            .await
            .unwrap()
            .is_none()
    );

    let legacy_window_binding =
        move_worker("move-loss-worker-for-legacy", author, "fifth-loss-worker").await;
    let legacy_window = legacy_window_binding.window_id.as_deref().unwrap();
    assert_eq!(
        storage
            .record_window_task_notices(node, legacy_window, std::future::ready(Some(())), render)
            .await
            .unwrap()
            .recipients
            .len(),
        1
    );
    let legacy = status()
        .await
        .into_iter()
        .find(|notice| notice.state == "waiting_for_route")
        .unwrap()
        .notice_id;
    let legacy_delivery = azami_formation::DeliveryId(format!("delivery:message:{legacy}"));
    // Preserve read-side coverage for a notice registered by an older Server.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let member = MemberId("window-loss-next".into());
    let team = tx.0.team_history(&run).await.unwrap().unwrap();
    let team = team.projection().unwrap();
    let binding = team.seat_binding(&member).unwrap().clone();
    let now = database_time_ms(&mut tx).await.unwrap();
    message_notices::register(
        &mut tx,
        &legacy,
        message_notices::NoticeKind::Message(&message_id(&legacy)),
        &MessageEndpoint {
            team: run.clone(),
            member,
        },
        binding,
        now,
    )
    .await
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query(
            "UPDATE azami_direct_deliveries SET offer_route = 'legacy' WHERE delivery_id = $1",
        )
        .bind(&legacy_delivery.0)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert!(
        status()
            .await
            .iter()
            .any(|notice| { notice.notice_id == legacy && notice.state == "waiting_for_route" })
    );
    let mut offer = storage
        .message_notice_candidates(node, "legacy-generation")
        .await
        .unwrap()
        .into_iter()
        .find(|offer| offer.delivery == legacy_delivery)
        .unwrap();
    let original_window = offer.destination.window_id.replace("another-window".into());
    assert!(
        !storage
            .reserve_message_notice(&offer, "legacy-generation", (ORIGIN, &lead.digest), || Ok(
                ()
            ))
            .await
            .unwrap()
    );
    offer.destination.window_id = original_window;
    assert!(
        storage
            .reserve_message_notice(&offer, "legacy-generation", (ORIGIN, &lead.digest), || Ok(
                ()
            ))
            .await
            .unwrap()
    );
    let legacy_event = |id: &str, transition| NewLedgerEvent {
        node_id: Some(node.into()),
        causation_id: Some(legacy_delivery.0.clone()),
        ..event(id, transition)
    };
    let evidence = azami_formation::DeliveryHookEvidence {
        session_id: "next-session".into(),
        token_digest: [29; 32],
    };
    let bind = legacy_event(
        &format!(
            "worker-bind:{}:legacy-generation:{}",
            legacy_delivery.0, offer.attempt
        ),
        RunTransition::BindDeliverySession {
            delivery: legacy_delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::native(
                evidence.clone(),
                Some("legacy-native-session".into()),
            ),
        },
    );
    storage
        .append_worker_delivery_evidence_with_reference(
            &bind,
            Some("legacy-generation"),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    assert!(
        storage
            .append_delivery_input_with_credential(
                &legacy_delivery,
                node,
                azami_formation::DeliveryInputBinding {
                    generation: "legacy-generation",
                    expected_session_id: "next-session",
                    bind_event_id: &bind.event_id,
                },
                (1_000, 0),
                None,
                {
                    let confirm = || Ok(());
                    move |_| confirm()
                }
            )
            .await
            .map(|admission| admission.map(|admission| admission.event_id))
            .unwrap()
            .is_some()
    );
    assert!(
        status().await.iter().any(|notice| {
            notice.notice_id == legacy && notice.state == "input_outcome_unknown"
        })
    );
    let receipt_id = format!("delivery-command:hook-turn-started:{}", legacy_delivery.0);
    let receipt = legacy_event(
        &receipt_id,
        RunTransition::RecordDeliveryReceipt {
            delivery: legacy_delivery.clone(),
            receipt: azami_formation::DeliveryReceiptRecord {
                event_id: receipt_id.clone(),
                occurred_at: 2,
                source_at: None,
                stage: azami_formation::DeliveryReceiptStage::TurnStarted,
                source: azami_formation::DeliveryReceiptSource::AgentHook,
                after_run_end: false,
            },
            owned_evidence: None,
            hook_evidence: Some(azami_formation::DeliveryHookEvidence {
                session_id: "legacy-native-session".into(),
                ..evidence
            }),
        },
    );
    storage
        .append_worker_delivery_evidence_with_reference(
            &receipt,
            Some("legacy-generation"),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    let legacy_received = async || {
        assert!(
            status()
                .await
                .iter()
                .any(|notice| { notice.notice_id == legacy && notice.state == "handed_off" })
        );
    };
    legacy_received().await;
    let mut write = storage.begin_ledger_write().await.unwrap();
    execute!(&mut write, |conn| {
        sqlx::query("UPDATE azami_messages SET expires_ms = 0 WHERE command_id = $1")
            .bind(&legacy)
            .execute(conn)
    })
    .unwrap();
    write.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage.sweep_messages_dispatching(|_| {}).await.unwrap().1,
        1
    );
    legacy_received().await;

    let expired = "window-task-notice:expired-pending";
    let will_end = "window-task-notice:ended-pending";
    let insert_pending = async |command: &str, age: i64| {
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let observed = database_time_ms(&mut tx).await.unwrap() - age;
        execute!(&mut tx, |conn| {
            sqlx::query(
                "INSERT INTO azami_pending_window_notices
                 (command_id, team_id, member_id, observed_ms, task_count, task_ids, reason)
                 VALUES ($1, $2, 'second-loss-worker', $3, 1, $4, 'waiting_for_coordinator')",
            )
            .bind(command)
            .bind(&run.0)
            .bind(observed)
            .bind(r#"["task:lost-storage-work"]"#)
            .execute(conn)
        })
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
    };
    insert_pending(expired, BODY_MS + 1_000).await;
    storage
        .address_pending_window_notices(node, Some("next-pane"), render)
        .await
        .unwrap();
    assert!(
        status().await.iter().any(|notice| {
            notice.notice_id == expired && notice.state == "expired_before_address"
        })
    );
    insert_pending(will_end, 0).await;

    let before = read_status(&storage, StatusHistoryTarget::Team(&run, None)).await;
    assert!(
        before.1.iter().any(|notice| {
            notice.notice_id == will_end && notice.state == "waiting_for_coordinator"
        }),
        "a present coordinator does not rewrite the reason observed at the time of loss"
    );
    let (read_ready, wait_read) = tokio::sync::oneshot::channel();
    let (resume_read, wait_commit) = tokio::sync::oneshot::channel();
    let concurrent_read = crate::ledger::member_entry::STATUS_NOTICE_READ.scope(
        std::cell::RefCell::new(Some((read_ready, wait_commit))),
        read_status(&storage, StatusHistoryTarget::Team(&run, None)),
    );
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let cancellation = async {
        tokio::time::timeout_at(deadline, wait_read)
            .await
            .expect("status snapshot did not reach the notice read")
            .unwrap();
        let result = tokio::time::timeout_at(
            deadline,
            storage.append_task_cancellation_with_admission(
                &event(
                    "cancel-work-after-window-loss",
                    RunTransition::CancelTask {
                        task: TaskId("task:lost-storage-work".into()),
                        reason: "The work is stopped".into(),
                    },
                ),
                &next_lead.actor(),
                &next_lead.binding,
                None,
            ),
        )
        .await
        .expect("cancellation did not commit while the status snapshot was open")
        .unwrap();
        resume_read.send(()).unwrap();
        result
    };
    let (snapshot, cancellation) = tokio::join!(
        tokio::time::timeout_at(deadline, concurrent_read),
        cancellation
    );
    let snapshot = snapshot.expect("status snapshot did not complete after cancellation");
    assert_eq!(
        snapshot, before,
        "a committed Event does not make an existing notice disappear"
    );
    let current = read_status(&storage, StatusHistoryTarget::Team(&run, None)).await;
    assert_eq!(current.0, *cancellation.sequences.last().unwrap());
    assert_eq!(current.1, before.1);
    let after_cancel = legacy_window_binding.clone();
    apply_seating(seating_plan(event(
        "reseat-after-cancellation",
        RunTransition::ChangeSeat(SeatingChange::Transfer {
            role: assignee_role,
            outgoing: MemberId("fifth-loss-worker".into()),
            successor: MemberId("after-cancel-worker".into()),
            tasks: vec![],
            binding: SeatBinding {
                pane_id: "after-cancel-pane".into(),
                session_id: "after-cancel-session".into(),
                window_id: Some("after-cancel-window".into()),
                ..after_cancel.clone()
            },
        }),
    )))
    .await;
    assert!(
        storage
            .record_window_task_notices(
                node,
                "after-cancel-window",
                std::future::ready(Some(())),
                render
            )
            .await
            .unwrap()
            .recipients
            .is_empty()
    );
    assert_eq!(status().await, before.1);
    let next_task = TaskId("task:work-after-reseat".into());
    let coordinator = MemberId("window-loss-next".into());
    let issue = NewLedgerEvent {
        actor: LedgerActor {
            member: Some(coordinator.clone()),
            role: Some(RoleId("lead".into())),
            session_id: Some("next-session".into()),
            ..LedgerActor::default()
        },
        ..event(
            "issue-work-after-reseat",
            RunTransition::IssueTask {
                by: coordinator,
                task: Task {
                    id: next_task.clone(),
                    member: MemberId("after-cancel-worker".into()),
                    summary: "New work after reseating".into(),
                    touching: vec![],
                    acceptance: vec!["Report the result".into()],
                },
            },
        )
    };
    storage
        .append_bound_member_command(
            &issue,
            &SeatBinding {
                node_id: node.into(),
                pane_id: "next-pane".into(),
                session_id: "next-session".into(),
                window_id: Some("next-window".into()),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        storage
            .record_window_task_notices(
                node,
                "after-cancel-window",
                std::future::ready(Some(())),
                render,
            )
            .await
            .unwrap()
            .recipients
            .len(),
        1
    );
    let waiting = storage
        .waiting_direct_messages(node, Some("next-pane"))
        .await
        .unwrap();
    assert!(
        waiting
            .iter()
            .any(|offer| offer.body == "after-cancel-worker task:work-after-reseat")
    );
    storage
        .append_task_cancellation_with_admission(
            &event(
                "cancel-work-after-reseat",
                RunTransition::CancelTask {
                    task: next_task,
                    reason: "The Team is closing".into(),
                },
            ),
            &next_lead.actor(),
            &next_lead.binding,
            None,
        )
        .await
        .unwrap();

    let ended = storage
        .append_run_end_with_admission(
            &event("end-after-window-loss", RunTransition::End),
            &next_lead.actor(),
            &next_lead.binding,
            None,
            None,
        )
        .await
        .unwrap();
    assert!(ended.projection.is_ended());
    storage
        .address_pending_window_notices(node, Some("next-pane"), render)
        .await
        .unwrap();
    let (_, history) = read_status(&storage, StatusHistoryTarget::Team(&run, None)).await;
    assert_eq!(
        history.len(),
        8,
        "failure, expiry and Team end create no extra notices"
    );
    let pending = history
        .iter()
        .find(|notice| notice.notice_id == will_end)
        .unwrap();
    assert_eq!(pending.state, "team_ended");
    assert_eq!(pending.task_ids, ["task:lost-storage-work"]);
    let mut read = storage.begin_ledger_read().await.unwrap();
    let produced = query!(&mut read, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM azami_messages WHERE command_id IN ($1, $2)",
        )
        .bind(expired)
        .bind(will_end)
        .fetch_one(conn)
    })
    .unwrap();
    let recursive_notices = query!(&mut read, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM azami_direct_deliveries WHERE delivery_id IN ($1, $2)",
        )
        .bind(format!("{}{delivery}", direct::NON_DELIVERY_PREFIX))
        .bind(format!("{}{proven_delivery}", direct::NON_DELIVERY_PREFIX))
        .fetch_one(conn)
    })
    .unwrap();
    read.finish(Ok(())).await.unwrap();
    assert_eq!(produced, 0);
    assert_eq!(recursive_notices, 0);

    // Wait for each fixture pool to acknowledge closure before the database
    // owner starts DROP DATABASE. The storage clones share these pools.
    if let (
        crate::Pool::Postgres(original),
        crate::Pool::Postgres(reopened),
        crate::Pool::Postgres(restarted),
    ) = (&storage.pool, &reopened.pool, &restarted.pool)
    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        tokio::time::timeout_at(deadline, async {
            tokio::join!(original.close(), reopened.close(), restarted.close());
        })
        .await
        .expect("window-loss PostgreSQL pools did not close");
    }
}
