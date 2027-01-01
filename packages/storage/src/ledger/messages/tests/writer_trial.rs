use super::*;
use crate::ledger::member_discovery_tests::counted_rows;
use crate::ledger::member_discovery_tests::directory_trial::counted_streamed_rows;
use crate::{MemberEntryQuery, MemberWriteAdmission};
use azami_formation::{DeliveryInputBinding, Report, ReportId, ReportKind, Task, TaskId};

#[tokio::test]
#[ignore = "structural trial uses a disposable long-history Ledger"]
async fn incremental_writer_trial_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    Box::pin(trial(&format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("writer.sqlite").display()
    )))
    .await;
}

#[tokio::test]
#[ignore = "structural trial requires an empty disposable PostgreSQL database"]
async fn incremental_writer_trial_postgres() {
    let url = crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    Box::pin(trial(&url)).await;
}

fn admission<'a>(seat: &'a Seat, team: &'a RunId) -> MemberWriteAdmission<'a> {
    MemberWriteAdmission {
        query: MemberEntryQuery {
            binding: &seat.binding,
            team: Some(team),
            team_name: None,
            authorize: None,
            allow_ended_coordinator: false,
            infer_task: false,
        },
        credential: (ORIGIN, &seat.digest),
        consume: &|placements| {
            assert_eq!(placements.len(), 1);
            Ok(())
        },
        confirm_live: &|| Ok(()),
        commit_gate: None,
        record_outcome: &|_| {},
    }
}

async fn measure<T>(label: &str, operation: impl Future<Output = T>) -> T {
    REPLAY_SAMPLE.replace(Some(ReplaySample::default()));
    let ranged = Box::pin(counted_rows(Box::pin(operation)));
    let ((result, _, rows), streamed) = counted_streamed_rows(ranged).await;
    let rows = rows + streamed;
    let sample = REPLAY_SAMPLE.take().unwrap();
    println!(
        "writer_trial {label} rows={rows} point_events={}",
        sample.point_events
    );
    if std::env::var_os("AZAMI_EXPECT_WRITER_SUFFIX").is_some() && label != "message-cold" {
        assert!(rows < 16, "{label}: read {rows} history rows");
    }
    result
}

pub(super) async fn fill_history(
    storage: &Storage,
    team: &RunId,
    total: usize,
    filler_prefix: &str,
) {
    let existing = storage.read_run_events(team).await.unwrap().len();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    const FILL: &str = "WITH RECURSIVE ordinal(n) AS (
            VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < $2
        )
        INSERT INTO azami_ledger_events (event_id, run_id, event_type, schema_version, occurred_at, transition)
        SELECT $3 || n, $1, 'message_recorded', 1, 5,
               '{\"message_recorded\":{\"by\":\"worker\"}}' FROM ordinal";
    assert_eq!(
        execute!(&mut tx, |conn| sqlx::query(FILL)
            .bind(&team.0)
            .bind(i32::try_from(total - existing).unwrap())
            .bind(filler_prefix)
            .execute(conn))
        .unwrap(),
        u64::try_from(total - existing).unwrap()
    );
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(storage.read_run_events(team).await.unwrap().len(), total);
}

async fn trial(url: &str) {
    let seed = Storage::connect(url).await.unwrap();
    seed.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = seed.register_ledger_reader().await.unwrap();
    worker(&seed, "writer-node", 1).await;
    let [lead, member] = seed_team(&seed, "run:writer-trial", "owner", "writer-node", 1).await;
    let team = lead.team();
    fill_history(&seed, &team, 40_000, "writer-fill-").await;

    let storage = Storage::connect(url).await.unwrap();
    let body = "Writer trial message";
    let prepared = existing_prepare(&storage, &member, MessageRoute::OwnCoordinator, body).await;
    let submit = || storage.submit_message(member.scope(), &prepared.command_id, body);
    let sent = measure("message-submit", submit()).await.unwrap();
    for label in ["message-cold", "message-retry"] {
        let retry = measure(label, submit()).await.unwrap();
        assert_eq!(retry.receipt.id, sent.receipt.id);
    }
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
    let task = TaskId("task:writer-trial".into());
    let issue = entry(
        "writer-task",
        &lead,
        RunTransition::IssueTask {
            by: lead.placement.seat.member.clone(),
            task: Task {
                id: task.clone(),
                member: member.placement.seat.member.clone(),
                summary: "Run the trial".into(),
                touching: vec![],
                acceptance: vec!["Record a result".into()],
            },
        },
    );
    measure(
        "task-create",
        storage.append_prepared_task_fenced_delivery(
            &issue,
            crate::TaskOfferChecks::default(),
            |_, _| Ok(("writer-generation".into(), true)),
            admission(&lead, &team),
        ),
    )
    .await
    .unwrap();
    let report = entry(
        "writer-result",
        &member,
        RunTransition::RecordReport {
            task: task.clone(),
            report: Report {
                id: ReportId("report:writer-trial".into()),
                kind: ReportKind::Result,
                by: member.placement.seat.member.clone(),
            },
        },
    );
    measure(
        "result",
        storage.append_prepared_member_report(
            &report,
            "Writer trial result",
            admission(&member, &team),
        ),
    )
    .await
    .unwrap();
    let close = entry(
        "writer-close",
        &lead,
        RunTransition::CloseTask {
            task: task.clone(),
            by: lead.placement.seat.member.clone(),
        },
    );
    measure(
        "task-close",
        storage.append_task_close_with_admission(
            &close,
            &lead.binding,
            |_, _, _, _| unreachable!(),
            Some(admission(&lead, &team)),
        ),
    )
    .await
    .unwrap();

    let role = RoleId("extra-role".into());
    let change = SeatingChange::Add {
        role: role.clone(),
        member: MemberId("extra-member".into()),
        binding: SeatBinding {
            node_id: lead.binding.node_id.clone(),
            pane_id: "extra-pane".into(),
            session_id: "extra-session".into(),
            window_id: None,
        },
    };
    let seating = [
        RunTransition::RolesAdded {
            roles: vec![role.clone()],
            intent_digest: [12; 32],
            actor_binding: Some(lead.binding.clone()),
        },
        RunTransition::SeatingPlanApplied { entries: 1 },
        RunTransition::ChangeSeat(change.clone()),
    ];
    let entries = seating
        .into_iter()
        .enumerate()
        .map(|(index, transition)| {
            let mut event = entry(&format!("writer-member-add-{index}"), &lead, transition);
            event.actor = LedgerActor::default();
            event.command_id = Some("writer-member-add".into());
            event
        })
        .collect::<Vec<_>>();
    let actor = SeatingActor::Member {
        member: lead.placement.seat.member.clone(),
        role: lead.placement.seat.role.clone(),
        session_id: lead.binding.session_id.clone(),
    };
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
    let revision = current.seating_revision(&[change]);
    measure(
        "member-add",
        Box::pin(storage.append_role_add_with_notice(
            &entries,
            &actor,
            &revision,
            crate::SeatingAdmission::new(|_| true),
            (|| Ok(()), None),
        )),
    )
    .await
    .unwrap();

    let offers = storage
        .message_notice_candidates(&lead.binding.node_id, "writer-generation")
        .await
        .unwrap();
    let offer = offers
        .iter()
        .find(|offer| offer.delivery.0.contains(&prepared.command_id))
        .unwrap();
    assert!(
        storage
            .reserve_message_notice(
                offer,
                "writer-generation",
                (ORIGIN, &lead.digest),
                || Ok(())
            )
            .await
            .unwrap()
    );
    let delivery = &offer.delivery;
    let mut bind = entry(
        &format!("worker-bind:{}:writer-generation:1", delivery.0),
        &lead,
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: lead.binding.session_id.clone(),
                token_digest: [19; 32],
                native_session_id: Some("trial-native-session".into()),
            },
        },
    );
    bind.actor = LedgerActor::default();
    bind.node_id = Some(lead.binding.node_id.clone());
    bind.causation_id = Some(delivery.0.clone());
    storage
        .append_worker_delivery_evidence_with_reference(
            &bind,
            Some("writer-generation"),
            None,
            false,
            (false, None, None),
            || Ok(()),
        )
        .await
        .unwrap();
    let input = measure(
        "delivery-admit",
        storage.append_delivery_input_with_credential(
            delivery,
            &lead.binding.node_id,
            DeliveryInputBinding {
                generation: "writer-generation",
                expected_session_id: &lead.binding.session_id,
                bind_event_id: &bind.event_id,
            },
            (600_000, 0),
            Some((ORIGIN, &lead.digest)),
            |_| Ok(()),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let projection = Run::replay(
        &rows
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(projection.task(&task).unwrap().is_closed());
    assert_eq!(
        projection.occupant(&role),
        Some(&MemberId("extra-member".into()))
    );
    assert!(rows.iter().any(|row| row.entry.event_id == input.event_id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sqlite_progress_keeps_shared_wait_events() {
    let dir = tempfile::tempdir().unwrap();
    shared_history_overlap(
        &format!(
            "sqlite://{}?mode=rwc",
            dir.path().join("shared.sqlite").display()
        ),
        16,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "structural trial uses a disposable long-history Ledger"]
async fn shared_history_overlap_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    shared_history_overlap(
        &format!(
            "sqlite://{}?mode=rwc",
            dir.path().join("shared.sqlite").display()
        ),
        37_700,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "structural trial requires an empty disposable PostgreSQL database"]
async fn shared_history_overlap_postgres() {
    let url = crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    shared_history_overlap(&url, 37_700).await;
}

async fn shared_history_overlap(url: &str, total: usize) {
    use crate::ledger::writer_history::TEST_EVENT_COPIES;
    use crate::{MemberReadScope, writer_diagnostics::TEST_WRITER_HOLD};

    let seed = Storage::connect(url).await.unwrap();
    if let Pool::Sqlite(pool) = &seed.pool {
        let mode: String = sqlx::query_scalar("PRAGMA journal_mode = WAL")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(mode, "wal");
    }
    seed.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = seed.register_ledger_reader().await.unwrap();
    worker(&seed, "overlap-node", 34).await;
    let [lead, member] = seed_team(&seed, "run:history-overlap", "owner", "overlap-node", 34).await;
    let team = lead.team();
    let task = TaskId("task:history-overlap".into());
    let entry = |id: &str, seat: &Seat, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 6,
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
    let issue = entry(
        "overlap-task",
        &lead,
        RunTransition::IssueTask {
            by: lead.placement.seat.member.clone(),
            task: Task {
                id: task.clone(),
                member: member.placement.seat.member.clone(),
                summary: "Record Progress".into(),
                touching: vec![],
                acceptance: vec!["A Progress is written".into()],
            },
        },
    );
    seed.append_bound_member_command(&issue, &lead.binding)
        .await
        .unwrap();
    fill_history(&seed, &team, total, "history-overlap-fill-").await;
    let storage = Storage::connect(url).await.unwrap();
    let mut writer = storage.begin_ledger_write().await.unwrap();
    writer.0.current_writer_history(&team).await.unwrap();
    writer.finish(Ok(())).await.unwrap();

    let report = |id: &str| {
        entry(
            id,
            &member,
            RunTransition::RecordReport {
                task: task.clone(),
                report: Report {
                    id: ReportId(format!("report:{id}")),
                    kind: ReportKind::Progress,
                    by: member.placement.seat.member.clone(),
                },
            },
        )
    };
    let measured = report("overlap-writer");
    let scope = MemberReadScope {
        placement: &lead.placement,
        binding: &lead.binding,
        credential: (ORIGIN, &lead.digest),
        confirm_live: &|| Ok(()),
        proof_access: None,
    };
    let (before, metric) = storage
        .with_member_wait_history(&team, scope, |run, rows| {
            assert!(run.task(&task).is_some());
            let address = rows.iter().next().unwrap().entry.event_id.as_ptr() as usize;
            assert_eq!(rows.iter().count(), total);
            let metric = tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(async {
                    // Commit from a separate Storage after pinning the wait snapshot,
                    // so the measured writer must load exactly one unseen Event.
                    seed.append_prepared_member_report(
                        &report("overlap-peer"),
                        "Peer progress",
                        admission(&member, &team),
                    )
                    .await
                    .unwrap();

                    TEST_EVENT_COPIES
                        .scope(
                            std::cell::Cell::new((0_u64, 0_u64)),
                            TEST_WRITER_HOLD.scope(
                                std::cell::Cell::new(std::time::Duration::ZERO),
                                async {
                                    let (result, statements, history_rows) =
                                        counted_rows(storage.append_prepared_member_report(
                                            &measured,
                                            "Measured progress",
                                            admission(&member, &team),
                                        ))
                                        .await;
                                    result.unwrap();
                                    (
                                        TEST_EVENT_COPIES.with(std::cell::Cell::get),
                                        statements,
                                        history_rows,
                                        TEST_WRITER_HOLD.with(std::cell::Cell::get),
                                    )
                                },
                            ),
                        )
                        .await
                })
            });
            assert_eq!(
                rows.iter().count(),
                total,
                "the reader kept its original snapshot"
            );
            (address, metric)
        })
        .await
        .unwrap();

    let events = seed.read_run_events(&team).await.unwrap();
    assert_eq!(events.len(), total + 2);
    let expected = Run::replay(
        &events
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let after = storage
        .with_member_wait_history(&team, scope, |run, rows| {
            assert_eq!(run, &expected);
            assert_eq!(
                rows.iter().collect::<Vec<_>>(),
                events.iter().collect::<Vec<_>>()
            );
            rows.iter().next().unwrap().entry.event_id.as_ptr() as usize
        })
        .await
        .unwrap();
    let ((copies, copied_events), statements, rows, hold) = metric;
    println!(
        "shared_history filled={total} copies={copies} copied_events={copied_events} history_sql={statements} history_rows={rows} hold_us={} shared_prefix={}",
        hold.as_micros(),
        before == after
    );
    assert_eq!((statements, rows), (1, 1));
    assert_eq!((copies, copied_events), (0, 0));
    assert_eq!(
        before, after,
        "the committed prefix reuses the reader’s Events"
    );
}
