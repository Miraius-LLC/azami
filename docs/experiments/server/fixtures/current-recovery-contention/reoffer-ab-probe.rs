// Include from the end of packages/storage/src/ledger/delivery_scan_tests.rs.
#[tokio::test]
#[ignore = "manual isolated PostgreSQL reoffer measurement"]
async fn measure_postgres_reoffer_query_ab() {
    use crate::test_fixtures::count_cold_snapshot_replays;
    use sqlx::Connection as _;
    use std::time::{Duration, Instant};

    assert_eq!(
        std::env::var("AZAMI_TEST_POSTGRES_DISPOSABLE")
            .ok()
            .as_deref(),
        Some("1")
    );
    let mut fixtures = Vec::new();
    for (name, env, concentrated) in [
        ("restored", "AZAMI_REOFFER_RESTORED", None),
        ("spread", "AZAMI_REOFFER_SPREAD", Some(false)),
        ("concentrated", "AZAMI_REOFFER_CONCENTRATED", Some(true)),
    ] {
        let url = std::env::var(env).expect("provide all three disposable fixture URLs");
        let parsed = url::Url::parse(&url).ok().expect("fixture URL");
        assert_eq!(parsed.host_str(), Some("127.0.0.1"));
        let mut sql = PgConnection::connect(&url)
            .await
            .ok()
            .expect("fixture connection");
        let mut storage = Storage::connect(&url).await.ok().expect("fixture storage");
        if let Some(concentrated) = concentrated {
            storage
                .migrate(crate::MigrationMode::Explicit)
                .await
                .unwrap();
            let _reader = storage.register_ledger_reader().await.unwrap();
            let binding = SeatBinding {
                node_id: "fixture-node".into(),
                pane_id: "fixture-pane".into(),
                session_id: "fixture-session".into(),
                window_id: None,
            };
            seed(&storage, "run:active-history", &binding, false).await;
            let task = TaskId("task:fixture".into());
            let member = MemberId("member".into());
            append_events(
                &storage,
                "run:active-history",
                &binding,
                [
                    (
                        "task-fixture".into(),
                        RunTransition::IssueTask {
                            by: member.clone(),
                            task: Task {
                                id: task.clone(),
                                member,
                                summary: "Synthetic fixture".into(),
                                touching: vec![],
                                acceptance: vec![],
                            },
                        },
                    ),
                    (
                        "delivery:fixture".into(),
                        RunTransition::RegisterDelivery {
                            delivery: DeliveryId("delivery:fixture".into()),
                            task,
                            destination: binding.clone(),
                        },
                    ),
                ],
            )
            .await;
            let mut fill = Vec::new();
            if concentrated {
                fill.push(("run:active-history", 65_000));
            } else {
                let unrelated = SeatBinding {
                    node_id: "other-fixture-node".into(),
                    ..binding
                };
                seed(&storage, "run:unrelated-history", &unrelated, false).await;
                fill.push(("run:active-history", 1_000));
                fill.push(("run:unrelated-history", 64_000));
            }
            for (team, limit) in fill {
                sqlx::query(
                    r#"INSERT INTO azami_ledger_events
                        (event_id, run_id, event_type, schema_version, occurred_at, transition)
                     SELECT $1 || '-fill-' || n, $1, 'message_recorded', 1, 5,
                            '{"message_recorded":{"by":"member"}}'
                     FROM generate_series(1, $2 - (SELECT COUNT(*) FROM azami_ledger_events WHERE run_id = $1)) AS nums(n)"#,
                )
                .bind(team)
                .bind(i64::from(limit))
                .execute(&mut sql)
                .await
                .unwrap();
            }
            sqlx::query("ANALYZE azami_ledger_events")
                .execute(&mut sql)
                .await
                .unwrap();
        }

        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM azami_ledger_events")
            .fetch_one(&mut sql)
            .await
            .ok()
            .expect("count fixture events");
        let (node, eligible, history_rows, eligible_nodes): (String, i64, i64, i64) =
            sqlx::query_as(
                "WITH per_team AS (
               SELECT run_id, COUNT(*) AS rows, BOOL_OR(event_type = 'run_ended') AS ended
               FROM azami_ledger_events GROUP BY run_id
             ), eligible AS (
               SELECT DISTINCT e.node_id, e.run_id, t.rows FROM azami_ledger_events e
               JOIN per_team t USING (run_id)
               WHERE e.node_id IS NOT NULL AND NOT t.ended AND e.event_type IN
                ('delivery_registered', 'delivery_fenced_offer_reserved',
                 'delivery_successor_registered', 'delivery_rebound_registered')
             ), per_node AS (
               SELECT node_id, COUNT(*) AS teams, SUM(rows)::bigint AS event_rows
               FROM eligible GROUP BY node_id
             )
             SELECT node_id, teams, event_rows, COUNT(*) OVER ()
             FROM per_node ORDER BY event_rows DESC, node_id LIMIT 1",
            )
            .fetch_one(&mut sql)
            .await
            .ok()
            .expect("fixture has eligible reoffer history");
        if concentrated.is_some() {
            assert_eq!(total, 65_000);
        }
        println!("SHAPE {name} {total} {eligible_nodes} {eligible} {history_rows}");
        storage.writer_histories = Default::default();
        fixtures.push((name, storage, node, history_rows));
    }

    let started = Instant::now();
    for round in 0..28 {
        for offset in 0..fixtures.len() {
            let index = (round + offset) % fixtures.len();
            let (name, storage, node, history_rows) = &mut fixtures[index];
            let order = if round % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            };
            let mut first = None;
            for grouped in order {
                let arm = if grouped { "B" } else { "A" };
                storage.writer_histories = Default::default();
                let mut watermark = 0;
                let mut cold_count = None;
                for mode in ["cold", "cached", "unchanged"] {
                    let after = if mode == "unchanged" { watermark } else { 0 };
                    let mut skipped = HashSet::new();
                    let before = Instant::now();
                    let (result, (replays, rows)) =
                        count_cold_snapshot_replays(super::REOFFER_PLAN_AB.scope(
                            grouped,
                            storage.pending_delivery_reoffers(
                                node,
                                "fixture-replacement",
                                after,
                                &mut skipped,
                            ),
                        ))
                        .await;
                    let elapsed = before.elapsed().as_micros();
                    let (through, offers) = result.ok().expect("unpaused reoffer scan");
                    assert!(skipped.is_empty(), "fixture contained an unreadable Team");
                    match mode {
                        "cold" => {
                            assert!(replays > 0);
                            assert_eq!(rows as i64, *history_rows);
                            cold_count = Some(offers.len());
                            watermark = through;
                            let ordered: Vec<_> = offers
                                .iter()
                                .map(|offer| (offer.run.clone(), offer.delivery.clone()))
                                .collect();
                            if let Some((prior_watermark, prior_offers)) = &first {
                                assert!(
                                    through == *prior_watermark && &ordered == prior_offers,
                                    "fixture arms returned different recovery offers"
                                );
                            } else {
                                first = Some((through, ordered));
                            }
                        }
                        "cached" => {
                            assert_eq!(Some(offers.len()), cold_count);
                            assert_eq!(through, watermark);
                        }
                        _ => {
                            assert!(offers.is_empty());
                            assert_eq!(through, watermark);
                            assert_eq!(replays, 0);
                        }
                    }
                    assert!(
                        started.elapsed() < Duration::from_secs(55),
                        "sampling budget exhausted"
                    );
                    println!(
                        "SAMPLE {round} {name} {arm} {mode} {elapsed} {replays} {rows} {}",
                        offers.len()
                    );
                }
            }
        }
    }
    println!("DURATION {}", started.elapsed().as_millis());
}
