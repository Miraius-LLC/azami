mod terminal_page_trial {
    use super::*;
    use std::{
        collections::BTreeMap,
        io::{BufRead, BufReader, Write},
        path::Path,
        process::{Child, ChildStdin, ChildStdout, Command, Stdio},
        time::Instant,
    };

    use azami_formation::{
        DeliveryReceiptRecord, DeliveryReceiptSource, DeliveryReceiptStage,
        DeliveryRecoveryOutcome, Report, ReportId, ReportKind,
    };
    use serde_json::Value;
    use sqlx::Connection;

    const TEAM: &str = "fixture-team";
    const GENERATION: &str = "fixture-generation";
    const PAGE: usize = 32;
    const EVENTS: usize = 30_000;
    const PAIRS: usize = 32;
    const CASES: [&str; 6] = [
        "closed",
        "open",
        "successor",
        "mixed",
        "received",
        "undelivered",
    ];
    const SCANS: [&str; 2] = ["deferred", "cancellation"];

    fn variable(name: &str) -> String {
        std::env::var(name).unwrap()
    }

    fn digest(text: &str) -> String {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(text.as_bytes()))
    }

    fn event(index: usize, kind: &str, transition: RunTransition) -> (String, RunTransition) {
        (format!("{kind}-{index}"), transition)
    }

    fn task(index: usize) -> TaskId {
        TaskId(format!("task:{index}"))
    }

    fn delivery(index: usize) -> DeliveryId {
        DeliveryId(format!("delivery:{index}"))
    }

    fn issue(index: usize) -> (String, RunTransition) {
        let member = MemberId("member".into());
        event(
            index,
            "issue",
            RunTransition::IssueTask {
                by: member.clone(),
                task: Task {
                    id: task(index),
                    member,
                    summary: "Run a synthetic check and record its result".into(),
                    touching: vec![],
                    acceptance: vec!["Record the outcome of the synthetic check".into()],
                },
            },
        )
    }

    fn root(index: usize, binding: &SeatBinding) -> [(String, RunTransition); 3] {
        [
            issue(index),
            (
                delivery(index).0,
                RunTransition::RegisterDelivery {
                    delivery: delivery(index),
                    task: task(index),
                    destination: binding.clone(),
                },
            ),
            event(
                index,
                "defer",
                RunTransition::DeferDelivery {
                    delivery: delivery(index),
                    generation: None,
                    reason: DeliveryDeferralReason::WorkerUnavailable,
                },
            ),
        ]
    }

    fn close(index: usize) -> [(String, RunTransition); 2] {
        [
            event(
                index,
                "report",
                RunTransition::RecordReport {
                    task: task(index),
                    report: Report {
                        id: ReportId(format!("report:{index}")),
                        kind: ReportKind::Result,
                        by: MemberId("member".into()),
                    },
                },
            ),
            event(
                index,
                "close",
                RunTransition::CloseTask {
                    task: task(index),
                    by: MemberId("member".into()),
                },
            ),
        ]
    }

    async fn seed_ledger(url: &str, case: &str, backend: &str) -> i64 {
        let storage = Storage::connect(url).await.unwrap();
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        let binding = SeatBinding {
            window_id: None,
            node_id: "fixture-node".into(),
            pane_id: "fixture-pane".into(),
            session_id: "fixture-session".into(),
        };
        seed(&storage, TEAM, &binding, false).await;
        let is_successor = |i| case == "successor" || (case == "mixed" && i == PAGE - 1);

        let mut prefix = Vec::new();
        for i in (0..PAGE).filter(|&i| is_successor(i)) {
            prefix.extend(root(i, &binding));
            prefix.push(event(
                i,
                "ready",
                RunTransition::RecordDeliveryRecovery {
                    delivery: delivery(i),
                    outcome: DeliveryRecoveryOutcome::Ready,
                },
            ));
        }
        let run = RunId(TEAM.into());
        let after = if prefix.is_empty() {
            0
        } else {
            append_events(&storage, TEAM, &binding, prefix).await;
            storage
                .read_run_events(&run)
                .await
                .unwrap()
                .last()
                .unwrap()
                .sequence
        };

        let mut page = Vec::new();
        for i in 0..PAGE {
            if is_successor(i) {
                let successor = DeliveryId(format!("delivery:successor:{i}"));
                page.push((
                    successor.0.clone(),
                    RunTransition::RegisterDeliverySuccessor {
                        delivery: successor,
                        predecessor: delivery(i),
                    },
                ));
            } else {
                page.extend(root(i, &binding));
            }
            match case {
                "closed" | "successor" | "mixed" => page.extend(close(i)),
                "received" | "undelivered" => {
                    let notice = DeliveryId(format!("delivery:cancel:{i}"));
                    page.extend([
                        event(
                            i,
                            "cancel",
                            RunTransition::CancelTask {
                                task: task(i),
                                reason: "Withdraw the synthetic Task".into(),
                            },
                        ),
                        (
                            notice.0.clone(),
                            RunTransition::RegisterCancellationNotice {
                                delivery: notice.clone(),
                                task: task(i),
                                member: MemberId("member".into()),
                                destination: Some(binding.clone()),
                            },
                        ),
                    ]);
                    if case == "received" {
                        let id = format!("receipt-{i}");
                        page.push((
                            id.clone(),
                            RunTransition::RecordDeliveryReceipt {
                                delivery: notice,
                                receipt: DeliveryReceiptRecord {
                                    event_id: id,
                                    occurred_at: 1,
                                    source_at: None,
                                    stage: DeliveryReceiptStage::Received,
                                    source: DeliveryReceiptSource::Worker,
                                    after_run_end: false,
                                },
                                hook_evidence: None,
                                owned_evidence: None,
                            },
                        ));
                    }
                }
                "open" => {}
                _ => unreachable!(),
            }
        }
        append_events(&storage, TEAM, &binding, page).await;
        let page_end = storage.read_run_events(&run).await.unwrap().len();
        append_events(
            &storage,
            TEAM,
            &binding,
            (PAGE..PAGE + EVENTS - page_end).map(issue),
        )
        .await;
        let history = storage.read_run_events(&run).await.unwrap();
        let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
        let projection = Run::replay(&events).unwrap();
        assert!(projection.has_open_tasks());
        assert_eq!(events.len(), EVENTS);
        let mut tx = storage.begin_ledger_read().await.unwrap();
        const NULL_SUCCESSORS: &str = "SELECT COUNT(*) FROM azami_ledger_events WHERE event_type = 'delivery_successor_registered' AND assignment_id IS NULL";
        let nulls: i64 = match tx.connection() {
            LedgerConnection::Sqlite(c) => sqlx::query_scalar(NULL_SUCCESSORS)
                .fetch_one(c)
                .await
                .unwrap(),
            LedgerConnection::Postgres(c) => sqlx::query_scalar(NULL_SUCCESSORS)
                .fetch_one(c)
                .await
                .unwrap(),
        };
        tx.finish(Ok(())).await.unwrap();
        assert_eq!(
            nulls as usize,
            (0..PAGE).filter(|&i| is_successor(i)).count()
        );
        println!(
            "fixture,{backend},{case},{},{after},{nulls},{}",
            events.len(),
            digest(&format!("{history:?}"))
        );
        if backend == "postgres" {
            let mut connection = sqlx::PgConnection::connect(url).await.unwrap();
            sqlx::query("ANALYZE")
                .execute(&mut connection)
                .await
                .unwrap();
        }
        after
    }

    // Read and expand the SQL literals of the pinned revision. The benchmark
    // itself invokes the Storage methods directly.
    fn literal<'a>(source: &'a str, marker: &str) -> &'a str {
        source
            .split_once(marker)
            .unwrap()
            .1
            .split('"')
            .nth(1)
            .unwrap()
    }

    fn page_sql(scan: &str) -> String {
        if scan == "deferred" {
            let source = include_str!("recovery.rs");
            let method = source
                .split_once("pub async fn deferred_delivery_candidates(")
                .unwrap()
                .1;
            return literal(method, "const SQL: &str =").into();
        }
        let source = include_str!("cancellation.rs");
        if let Some((_, expanded)) = source.split_once("macro_rules! cancellation_scan_sql") {
            let components = expanded
                .split_once("concat!(")
                .unwrap()
                .1
                .split_once("\")")
                .unwrap()
                .0;
            let pieces: Vec<_> = components.split('"').skip(1).step_by(2).collect();
            assert_eq!(pieces.len(), 5);
            return format!(
                "{}e.transition IS JSON OBJECT{}CAST(e.transition AS json){}e.transition IS JSON OBJECT{}CAST(e.transition AS json){}",
                pieces[0], pieces[1], pieces[2], pieces[3], pieces[4]
            );
        }
        let method = source
            .split_once("pub async fn cancellation_offer_candidates(")
            .unwrap()
            .1;
        literal(method, "const SQL: &str =").into()
    }

    fn write_reply(reply: &Value) {
        println!("trial-reply {reply}");
        std::io::stdout().flush().unwrap();
    }

    async fn backend_ticks(connection: &mut sqlx::PgConnection) -> [u64; 2] {
        let stat: String = sqlx::query_scalar("SELECT pg_read_file('/proc/self/stat', 0, 4096)")
            .fetch_one(connection)
            .await
            .unwrap();
        let mut counters = stat.rsplit_once(')').unwrap().1.split_whitespace().skip(11);
        std::array::from_fn(|_| counters.next().unwrap().parse().unwrap())
    }

    async fn explain(
        connection: &mut sqlx::PgConnection,
        statement: &str,
        scan: &str,
        after: i64,
    ) -> Value {
        // The statement is assembled only from pinned product SQL literals.
        let query =
            sqlx::query_scalar::<_, sqlx::types::Json<Value>>(sqlx::AssertSqlSafe(statement));
        match scan {
            "history" => query.bind(TEAM).bind(i64::MIN).bind(i64::MAX),
            "peers" => query
                .bind("fixture-node")
                .bind(TEAM)
                .bind(None::<String>)
                .bind("fixture-pane")
                .bind("fixture-session")
                .bind(false)
                .bind(GatedEventKind::DeliveryRegistered.name())
                .bind(SCHEMA_VERSION)
                .bind(true)
                .bind(GatedEventKind::DeliveryFencedOfferReserved.name()),
            _ => query.bind("fixture-node").bind(after),
        }
        .fetch_one(connection)
        .await
        .unwrap()
        .0
    }

    #[tokio::test]
    #[ignore = "manual terminal page experiment subprocess"]
    async fn scan_worker() {
        let url = variable("TRIAL_URL");
        let storage = Storage::connect(&url).await.unwrap();
        if url.starts_with("sqlite:") {
            let version = {
                let mut tx = storage.begin_ledger_read().await.unwrap();
                let LedgerConnection::Sqlite(c) = tx.connection() else {
                    unreachable!()
                };
                let version: String = sqlx::query_scalar("SELECT sqlite_version()")
                    .fetch_one(c)
                    .await
                    .unwrap();
                tx.finish(Ok(())).await.unwrap();
                version
            };
            write_reply(&serde_json::json!({"ready": version}));
        } else {
            write_reply(&serde_json::json!({"ready": "postgres"}));
        }
        let mut postgres = None;
        for line in std::io::stdin().lock().lines() {
            let line = line.unwrap();
            let fields: Vec<_> = line.split_whitespace().collect();
            let [operation, scan, after] = fields.as_slice() else {
                panic!("worker command")
            };
            let after: i64 = after.parse().unwrap();
            if matches!(*operation, "plan" | "cpu") {
                if postgres.is_none() {
                    postgres = Some(sqlx::PgConnection::connect(&url).await.unwrap());
                }
                let connection = postgres.as_mut().unwrap();
                let sql = match *scan {
                    "history" => READ_RANGE.into(),
                    "peers" => literal(
                        include_str!("recovery.rs")
                            .split_once("async fn other_team_has_earlier_window_task")
                            .unwrap()
                            .1,
                        "const SQL: &str =",
                    )
                    .into(),
                    _ => page_sql(scan),
                };
                if *operation == "plan" {
                    let statement =
                        format!("EXPLAIN (ANALYZE, BUFFERS, SERIALIZE BINARY, FORMAT JSON) {sql}");
                    write_reply(&explain(connection, &statement, scan, after).await);
                } else {
                    let statement = format!(
                        "EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, SERIALIZE BINARY, FORMAT JSON) {sql}"
                    );
                    explain(connection, &statement, scan, after).await;
                    let start = backend_ticks(connection).await;
                    for _ in 0..PAIRS {
                        explain(connection, &statement, scan, after).await;
                    }
                    let end = backend_ticks(connection).await;
                    write_reply(&serde_json::json!({
                        "repetitions": PAIRS, "user_ticks": end[0] - start[0],
                        "system_ticks": end[1] - start[1], "start": start, "end": end,
                    }));
                }
                continue;
            }
            let mut skipped = HashSet::new();
            let started = Instant::now();
            let (elapsed, cursor, restores, rows, len, output) = if *scan == "deferred" {
                let (result, restores, rows) = super::super::member_discovery_tests::counted_rows(
                    storage.deferred_delivery_candidates(
                        "fixture-node",
                        GENERATION,
                        None,
                        after,
                        &mut skipped,
                    ),
                )
                .await;
                let elapsed = started.elapsed();
                let (cursor, candidates) = result.unwrap();
                (
                    elapsed,
                    cursor,
                    restores,
                    rows,
                    candidates.len(),
                    format!("{candidates:?}"),
                )
            } else {
                assert_eq!(*scan, "cancellation");
                let (result, restores, rows) = super::super::member_discovery_tests::counted_rows(
                    storage.cancellation_offer_candidates(
                        "fixture-node",
                        GENERATION,
                        after,
                        &mut skipped,
                    ),
                )
                .await;
                let elapsed = started.elapsed();
                let (cursor, candidates) = result.unwrap();
                (
                    elapsed,
                    cursor,
                    restores,
                    rows,
                    candidates.len(),
                    format!("{candidates:?}"),
                )
            };
            assert!(skipped.is_empty());
            write_reply(&serde_json::json!({
                "ns": elapsed.as_nanos(), "cursor": cursor, "restores": restores,
                "history_rows": rows, "candidates": len, "digest": digest(&output),
            }));
        }
    }

    struct Worker {
        child: Child,
        input: Option<ChildStdin>,
        output: BufReader<ChildStdout>,
    }

    impl Worker {
        fn start(binary: &Path, url: &str) -> Self {
            let mut child = Command::new(binary)
                .args([
                    "terminal_page_trial::scan_worker",
                    "--ignored",
                    "--nocapture",
                ])
                .env("TRIAL_URL", url)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let input = child.stdin.take();
            let output = BufReader::new(child.stdout.take().unwrap());
            let mut worker = Self {
                child,
                input,
                output,
            };
            let ready = worker.receive();
            assert!(ready["ready"].is_string());
            println!("worker,{ready}");
            worker
        }

        fn receive(&mut self) -> Value {
            loop {
                let mut line = String::new();
                assert_ne!(
                    self.output.read_line(&mut line).unwrap(),
                    0,
                    "worker exited"
                );
                if let Some(reply) = line.trim().strip_prefix("trial-reply ") {
                    return serde_json::from_str(reply).unwrap();
                }
            }
        }

        fn request(&mut self, operation: &str, scan: &str, after: i64) -> Value {
            let input = self.input.as_mut().unwrap();
            writeln!(input, "{operation} {scan} {after}").unwrap();
            input.flush().unwrap();
            self.receive()
        }

        fn finish(&mut self) {
            drop(self.input.take());
            assert!(self.child.wait().unwrap().success());
        }
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            drop(self.input.take());
            let _ = self.child.wait();
        }
    }

    fn normalize(sample: &Value) -> (&Value, &Value, &Value) {
        (&sample["cursor"], &sample["candidates"], &sample["digest"])
    }

    async fn run_case(url: &str, backend: &str, case: &str) {
        let after = seed_ledger(url, case, backend).await;
        let baseline = std::env::current_exe().unwrap();
        let candidate = variable("TRIAL_CANDIDATE");
        let mut workers = [
            Worker::start(&baseline, url),
            Worker::start(&baseline, url),
            Worker::start(Path::new(&candidate), url),
        ];
        for scan in SCANS {
            let expected = match (scan, case) {
                ("deferred", "open") | ("cancellation", "undelivered") => PAGE,
                _ => 0,
            };
            for worker in &mut workers {
                for _ in 0..2 {
                    let sample = worker.request("sample", scan, after);
                    assert_eq!(sample["candidates"], expected, "{backend} {case} {scan}");
                    let full_page =
                        scan == "deferred" || matches!(case, "received" | "undelivered");
                    assert_eq!(sample["cursor"].as_i64().unwrap() > 0, full_page);
                }
            }
            for (phase, rival) in [("AA", 1), ("AB", 2)] {
                for pair in 0..PAIRS {
                    let order = if pair % 2 == 0 {
                        [0, rival]
                    } else {
                        [rival, 0]
                    };
                    let mut results = Vec::new();
                    for index in order {
                        let sample = workers[index].request("sample", scan, after);
                        println!("sample,{backend},{case},{scan},{phase},{pair},{index},{sample}");
                        results.push(sample);
                    }
                    assert_eq!(normalize(&results[0]), normalize(&results[1]));
                }
            }
            if backend == "postgres" {
                for index in [0, 2] {
                    let page = workers[index].request("plan", scan, after);
                    println!("plan,{backend},{case},{scan},{index},{page}");
                    let cpu = workers[index].request("cpu", scan, after);
                    println!("cpu,{backend},{case},{scan},{index},{cpu}");
                }
            }
        }
        if backend == "postgres" {
            let history = workers[0].request("plan", "history", after);
            println!("plan,{backend},{case},history,0,{history}");
            let cpu = workers[0].request("cpu", "history", after);
            println!("cpu,{backend},{case},history,0,{cpu}");
            if case == "open" {
                let peers = workers[0].request("plan", "peers", after);
                println!("plan,{backend},{case},peers,0,{peers}");
            }
        }
        for worker in &mut workers {
            worker.finish();
        }
    }

    async fn sweep_case(url: &str, backend: &str, layout: &str) {
        const ORDINARY: usize = 2_466;
        const SUCCESSORS: usize = 35;
        const TOTAL: usize = ORDINARY + SUCCESSORS;
        let teams = [TEAM, "fixture-peer"];
        let binding = SeatBinding {
            window_id: None,
            node_id: "fixture-node".into(),
            pane_id: "fixture-pane".into(),
            session_id: "fixture-session".into(),
        };
        let arm = |slot: usize| usize::from(slot % PAGE >= PAGE / 2);
        let storage = Storage::connect(url).await.unwrap();
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        for team in teams {
            seed(&storage, team, &binding, false).await;
        }
        let positions: BTreeMap<_, _> = (0..SUCCESSORS)
            .map(|i| {
                let slot = if layout == "spread" {
                    48 + i * 69
                } else {
                    2_464 + i
                };
                (slot, i)
            })
            .collect();
        for (&slot, &i) in &positions {
            let mut events = Vec::from(root(i, &binding));
            events.push(event(
                i,
                "ready",
                RunTransition::RecordDeliveryRecovery {
                    delivery: delivery(i),
                    outcome: DeliveryRecoveryOutcome::Ready,
                },
            ));
            append_events(&storage, teams[arm(slot)], &binding, events).await;
        }
        let mut ordinary = SUCCESSORS;
        let mut slot = SUCCESSORS;
        while slot < TOTAL {
            let group = arm(slot);
            let mut events = Vec::new();
            while slot < TOTAL && arm(slot) == group {
                if let Some(&i) = positions.get(&slot) {
                    let successor = DeliveryId(format!("delivery:successor:{i}"));
                    events.push((
                        successor.0.clone(),
                        RunTransition::RegisterDeliverySuccessor {
                            delivery: successor,
                            predecessor: delivery(i),
                        },
                    ));
                    events.extend(close(i));
                } else {
                    events.extend(root(ordinary, &binding));
                    events.extend(close(ordinary));
                    ordinary += 1;
                }
                slot += 1;
            }
            append_events(&storage, teams[group], &binding, events).await;
        }
        assert_eq!(ordinary, ORDINARY);
        let mut digests = Vec::new();
        for (index, (team, size)) in teams.into_iter().zip([16_691, 13_493]).enumerate() {
            let run = RunId(team.into());
            let prefix = storage.read_run_events(&run).await.unwrap().len();
            let first_filler = ORDINARY + index * EVENTS;
            append_events(
                &storage,
                team,
                &binding,
                (first_filler..first_filler + size - prefix).map(issue),
            )
            .await;
            let history = storage.read_run_events(&run).await.unwrap();
            assert_eq!(history.len(), size);
            let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
            assert!(Run::replay(&events).unwrap().has_open_tasks());
            digests.push(digest(&format!("{history:?}")));
        }
        if backend == "postgres" {
            let mut connection = sqlx::PgConnection::connect(url).await.unwrap();
            sqlx::query("ANALYZE")
                .execute(&mut connection)
                .await
                .unwrap();
        }
        println!(
            "sweep-fixture,{backend},{layout},{ORDINARY},{SUCCESSORS},{}",
            digests.join(",")
        );
        let baseline = std::env::current_exe().unwrap();
        let candidate = variable("TRIAL_CANDIDATE");
        let mut workers = [
            Worker::start(&baseline, url),
            Worker::start(Path::new(&candidate), url),
        ];
        let mut cursor = 0;
        let mut calls = 0;
        let mut totals = [(0, 0); 2];
        loop {
            let order = if calls % 2 == 0 { [0, 1] } else { [1, 0] };
            let mut results = Vec::new();
            for index in order {
                let result = workers[index].request("sample", "deferred", cursor);
                assert_eq!(result["candidates"], 0);
                println!("sweep-page,{backend},{layout},{calls},{index},{result}");
                totals[index].0 += result["restores"].as_u64().unwrap();
                totals[index].1 += result["history_rows"].as_u64().unwrap();
                results.push(result);
            }
            assert_eq!(normalize(&results[0]), normalize(&results[1]));
            calls += 1;
            cursor = results[0]["cursor"].as_i64().unwrap();
            if cursor == 0 {
                break;
            }
            assert!(calls <= TOTAL.div_ceil(PAGE));
        }
        assert_eq!(calls, TOTAL.div_ceil(PAGE) + 1);
        for (index, (restores, rows)) in totals.into_iter().enumerate() {
            println!(
                "sweep-total,{backend},{layout},{index},{calls},{restores},{rows},{}",
                rows + TOTAL as u64
            );
        }
        for worker in &mut workers {
            worker.finish();
        }
    }

    #[tokio::test]
    #[ignore = "manual terminal page experiment driver"]
    async fn measure() {
        let backend = variable("TRIAL_BACKEND");
        for case in CASES {
            if backend == "sqlite" {
                let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
                run_case(database.url(), &backend, case).await;
                database.close().unwrap();
            } else {
                assert_eq!(backend, "postgres");
                let database = crate::PostgresDatabase::create().await.unwrap();
                run_case(database.url(), &backend, case).await;
                drop(database);
            }
        }
    }

    #[tokio::test]
    #[ignore = "manual terminal page full-sweep experiment"]
    async fn measure_sweeps() {
        let backend = variable("TRIAL_BACKEND");
        for layout in ["spread", "clustered"] {
            if backend == "sqlite" {
                let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
                sweep_case(database.url(), &backend, layout).await;
                database.close().unwrap();
            } else {
                let database = crate::PostgresDatabase::create().await.unwrap();
                sweep_case(database.url(), &backend, layout).await;
                drop(database);
            }
        }
    }
}
