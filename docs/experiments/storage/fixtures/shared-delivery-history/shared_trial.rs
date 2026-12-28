use crate::ledger::member_entry::{MemberPlacement, MemberReadScope, StatusHistoryTarget};
use std::{cell::Cell, future::Future, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

tokio::task_local! {
    static FETCHES: Cell<(usize, usize)>;
}

pub(in crate::ledger) fn record_history_fetch(full: bool, rows: usize) {
    let _ = FETCHES.try_with(|value| {
        let (count, returned) = value.get();
        value.set((count + usize::from(full), returned + rows));
    });
}

async fn counted_fetches<T>(operation: impl Future<Output = T>) -> (T, usize, usize) {
    FETCHES
        .scope(Cell::new((0, 0)), async {
            let output = operation.await;
            let (full, returned) = FETCHES.with(Cell::get);
            (output, full, returned)
        })
        .await
}

fn pair_workers(url: &str) -> [Worker; 2] {
    [
        Worker::start(&std::env::current_exe().unwrap(), url),
        Worker::start(Path::new(&variable("TRIAL_CANDIDATE")), url),
    ]
}

macro_rules! experiment_database {
    ($backend:expr, $database:ident, $body:expr) => {{
        if $backend == "sqlite" {
            let $database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
            $body.await;
            $database.close().unwrap();
        } else {
            assert_eq!($backend, "postgres");
            let $database = crate::PostgresDatabase::create().await.unwrap();
            $body.await;
            drop($database);
        }
    }};
}

async fn run_shared_pages(url: &str, backend: &str, case: &str) {
    let after = seed_ledger(url, case, backend).await;
    let [base, candidate] = pair_workers(url);
    let mut workers = [
        base,
        Worker::start(&std::env::current_exe().unwrap(), url),
        candidate,
    ];
    for scan in SCANS {
        let expected = match (scan, case) {
            ("deferred", "open") | ("cancellation", "undelivered") => PAGE,
            _ => 0,
        };
        let populated = scan == "deferred" || matches!(case, "received" | "undelivered");
        for worker in &mut workers {
            for _ in 0..2 {
                let check = worker.request("sample", scan, after);
                assert_eq!(check["candidates"], expected);
                assert_eq!(check["cursor"].as_i64().unwrap() > 0, populated);
            }
        }
        for (temperature, operation) in [("cold", "cold"), ("warm", "sample")] {
            if temperature == "warm" {
                for worker in &mut workers {
                    worker.request("sample", scan, after);
                }
            }
            for (phase, rival) in [("AA", 1), ("AB", 2)] {
                for pair in 0..PAIRS {
                    let order = if pair % 2 == 0 {
                        [0, rival]
                    } else {
                        [rival, 0]
                    };
                    let [a, b] = order.map(|arm| {
                        let reply = workers[arm].request(operation, scan, after);
                        println!("page,{backend},{case},{scan},{temperature},{phase},{pair},{arm},{reply}");
                        reply
                    });
                    assert_eq!(normalize(&a), normalize(&b));
                }
            }
        }
        if backend == "postgres" {
            for arm in [0, 2] {
                let plan = workers[arm].request("plan", scan, after);
                println!("plan,{backend},{case},{scan},{arm},{plan}");
            }
        }
    }
    if backend == "postgres" {
        for (scan, boundary) in [("history", 0), ("suffix", EVENTS as i64)] {
            let plan = workers[0].request("plan", scan, boundary);
            println!("plan,{backend},{case},{scan},0,{plan}");
        }
        if case == "open" {
            let plan = workers[0].request("plan", "peers", 0);
            println!("plan,{backend},{case},peers,0,{plan}");
        }
    }
    for worker in &mut workers {
        worker.finish();
    }
}

#[tokio::test]
#[ignore = "manual shared history page comparison"]
async fn shared_pages() {
    let backend = variable("TRIAL_BACKEND");
    let case = variable("TRIAL_CASE");
    assert!(CASES.contains(&case.as_str()));
    experiment_database!(
        backend,
        database,
        run_shared_pages(database.url(), &backend, &case)
    );
}

fn binding() -> SeatBinding {
    SeatBinding {
        window_id: None,
        node_id: "fixture-node".into(),
        pane_id: "fixture-pane".into(),
        session_id: "fixture-session".into(),
    }
}

const PEER: &str = "fixture-peer";
const ORIGIN: &str = "https://snapshot.example.invalid";
const CREDENTIAL: [u8; 32] = [57; 32];

async fn measure_sweep(storage: &Storage) -> Value {
    let start = Instant::now();
    let mut cursor = 0;
    let mut cursors = Vec::new();
    let mut totals = [0; 4];
    let weight_before = storage.writer_histories.retained_weight();
    loop {
        let sample = sample_page(storage, "deferred", cursor).await;
        assert_eq!(sample["candidates"], 0);
        for (total, field) in
            totals
                .iter_mut()
                .zip(["full", "restores", "history_rows", "returned"])
        {
            *total += sample[field].as_u64().unwrap();
        }
        let next = sample["cursor"].as_i64().unwrap();
        cursors.push(next);
        if next == 0 {
            break;
        }
        assert!(next > cursor);
        assert!(cursors.len() <= 79);
        cursor = next;
    }
    assert_eq!(cursors.len(), 80);
    serde_json::json!({
        "ns": start.elapsed().as_nanos(), "cursor_digest": digest(&format!("{cursors:?}")),
        "calls": cursors.len(), "full": totals[0], "queries": totals[1],
        "decoded": totals[2], "history_returned": totals[3], "returned": totals[3] + 2501,
        "weight_before": weight_before, "weight_after": storage.writer_histories.retained_weight(),
    })
}

async fn run_shared_sweeps(url: &str, backend: &str, layout: &str) {
    let storage = seed_sweep(url, backend, layout).await;
    let mut workers = pair_workers(url);
    for pass in 0..3 {
        if layout == "growth" && pass == 2 {
            for (index, team) in [TEAM, PEER].into_iter().enumerate() {
                append_events(
                    &storage,
                    team,
                    &binding(),
                    (0..8).map(|item| issue(80_000 + index * 8 + item)),
                )
                .await;
            }
        }
        let order = if pass % 2 == 0 { [0, 1] } else { [1, 0] };
        let [a, b] = order.map(|index| {
            let result = workers[index].request("sweep", "deferred", 0);
            println!("sweep,{backend},{layout},{pass},{index},{result}");
            result
        });
        assert_eq!(a["cursor_digest"], b["cursor_digest"]);
    }
    for worker in &mut workers {
        worker.finish();
    }
}

#[tokio::test]
#[ignore = "manual shared history full-sweep comparison"]
async fn shared_sweeps() {
    let backend = variable("TRIAL_BACKEND");
    let layout = variable("TRIAL_LAYOUT");
    assert!(["spread", "clustered", "growth"].contains(&layout.as_str()));
    experiment_database!(
        backend,
        database,
        run_shared_sweeps(database.url(), &backend, &layout)
    );
}

async fn seed_foreground(url: &str, backend: &str) {
    let storage = seed_sweep(url, backend, "spread").await;
    let seat = binding();
    crate::test_fixtures::seed_enrolled_worker(&storage, &seat.node_id, ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    for (team_index, team) in [TEAM, PEER].into_iter().enumerate() {
        let mut events = Vec::new();
        for i in 80_000 + team_index * 37..80_000 + (team_index + 1) * 37 {
            events.extend(root(i, &seat));
            events.push(event(
                i,
                "cancel",
                RunTransition::CancelTask {
                    task: task(i),
                    reason: "Withdraw the synthetic Task".into(),
                },
            ));
            let notice = DeliveryId(format!("delivery:cancel:{i}"));
            events.push((
                notice.0.clone(),
                RunTransition::RegisterCancellationNotice {
                    delivery: notice,
                    task: task(i),
                    member: MemberId("member".into()),
                    destination: Some(seat.clone()),
                },
            ));
        }
        let notice = DeliveryId(format!("delivery:notice:{team}"));
        events.push((
            notice.0.clone(),
            RunTransition::RegisterMessageNotice {
                delivery: notice.clone(),
                member: MemberId("member".into()),
                destination: seat.clone(),
            },
        ));
        append_events(&storage, team, &seat, events).await;
        let mut tx = storage.begin_ledger_write().await.unwrap();
        const INDEX: &str = "INSERT INTO azami_continuation_notices (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state, affected_member, moved) VALUES ($1, $1, $2, 'member', 'fixture-node', 4000000000000, 'pending', 'member', FALSE)";
        match tx.connection() {
            LedgerConnection::Sqlite(c) => sqlx::query(INDEX)
                .bind(&notice.0)
                .bind(team)
                .execute(c)
                .await
                .unwrap()
                .rows_affected(),
            LedgerConnection::Postgres(c) => sqlx::query(INDEX)
                .bind(&notice.0)
                .bind(team)
                .execute(c)
                .await
                .unwrap()
                .rows_affected(),
        };
        tx.finish(Ok(())).await.unwrap();
    }
    assert_eq!(
        storage
            .message_notice_candidates(&seat.node_id, GENERATION)
            .await
            .unwrap()
            .len(),
        2
    );
}

fn placement(id: &RunId) -> MemberPlacement {
    MemberPlacement {
        seat: ActiveMemberSeat {
            run: id.clone(),
            team_name: None,
            member: MemberId("member".into()),
            role: RoleId("lead".into()),
        },
        event_id: format!("{}-1", id.0),
        ended: false,
        inferred_task: None,
    }
}

async fn foreground_request(storage: &Storage, team: &str, method: &str) -> Value {
    let id = RunId(team.into());
    let seat = binding();
    let placement = placement(&id);
    let scope = MemberReadScope {
        placement: &placement,
        binding: &seat,
        credential: (ORIGIN, &CREDENTIAL),
        confirm_live: &|| Ok(()),
        proof_access: None,
    };
    let started = Instant::now();
    let value = match method {
        "list" => storage
            .with_member_read_history(&id, scope, |run, _| {
                run.open_tasks_for(&placement.seat.member).len()
            })
            .await
            .unwrap(),
        "wait" => storage
            .with_member_wait_history(&id, scope, |run, events| {
                assert!(run.has_open_tasks());
                usize::from(events.iter().next_back().is_some())
            })
            .await
            .unwrap(),
        "show" => {
            storage
                .with_status_history(StatusHistoryTarget::Team(&id, Some(scope)), |run, _| {
                    Ok::<_, ()>((usize::from(run.has_open_tasks()), true))
                })
                .await
                .unwrap()
                .unwrap()
                .unwrap()
                .0
        }
        _ => unreachable!(),
    };
    serde_json::json!({"team": team, "method": method, "ns": started.elapsed().as_nanos(), "value": value})
}

async fn foreground_batch(storage: &Storage) -> [Value; 6] {
    let (l1, w1, s1, l2, w2, s2) = tokio::join!(
        foreground_request(storage, TEAM, "list"),
        foreground_request(storage, TEAM, "wait"),
        foreground_request(storage, TEAM, "show"),
        foreground_request(storage, PEER, "list"),
        foreground_request(storage, PEER, "wait"),
        foreground_request(storage, PEER, "show"),
    );
    [l1, w1, s1, l2, w2, s2]
}

async fn subscriber(storage: &Storage, cycles: usize) -> Vec<Value> {
    let mut clock = tokio::time::interval(Duration::from_secs(1));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut deferred = 0;
    let mut cancellation = 0;
    let mut readings = Vec::new();
    for _ in 0..cycles {
        clock.tick().await;
        let started = Instant::now();
        let mut skipped = HashSet::new();
        let ((d, c, m), full, returned) = counted_fetches(async {
            let d = storage
                .deferred_delivery_candidates(
                    "fixture-node",
                    GENERATION,
                    None,
                    deferred,
                    &mut skipped,
                )
                .await
                .unwrap();
            let c = storage
                .cancellation_offer_candidates(
                    "fixture-node",
                    GENERATION,
                    cancellation,
                    &mut skipped,
                )
                .await
                .unwrap();
            let m = storage
                .scan_message_notice_candidates("fixture-node", GENERATION, false, &mut skipped)
                .await
                .unwrap();
            assert!(skipped.is_empty());
            (d, c, m)
        })
        .await;
        assert_eq!(m.len(), 2);
        deferred = d.0;
        cancellation = c.0;
        readings.push(serde_json::json!({
            "ns": started.elapsed().as_nanos(), "full": full, "returned": returned,
            "deferred": deferred, "cancellation": cancellation, "notices": m.len()
        }));
    }
    readings
}

async fn calibration(url: &str) -> Vec<u64> {
    if url.starts_with("sqlite:") {
        return Vec::new();
    }
    let mut connection = sqlx::PgConnection::connect(url).await.unwrap();
    let mut samples = Vec::new();
    for _ in 0..17 {
        let start = Instant::now();
        assert_eq!(
            sqlx::query_scalar::<_, i32>("SELECT 1")
                .fetch_one(&mut connection)
                .await
                .unwrap(),
            1
        );
        samples.push(start.elapsed().as_nanos() as u64);
    }
    samples.remove(0);
    samples
}

async fn measure_foreground(storage: &Storage, url: &str) -> Value {
    let rtt = calibration(url).await;
    let mut cold = Vec::new();
    let mut cold_sweeps = Vec::new();
    for _ in 0..12 {
        storage.writer_histories.forget_fixture_prefixes();
        let (a, b, c, d, requests) = tokio::join!(
            subscriber(storage, 1),
            subscriber(storage, 1),
            subscriber(storage, 1),
            subscriber(storage, 1),
            async {
                tokio::time::sleep(Duration::from_millis(2)).await;
                foreground_batch(storage).await
            }
        );
        cold.extend(requests);
        cold_sweeps.extend(a.into_iter().chain(b).chain(c).chain(d));
    }
    let (a, b, c, d, warm) = tokio::join!(
        subscriber(storage, 12),
        subscriber(storage, 12),
        subscriber(storage, 12),
        subscriber(storage, 12),
        async {
            let mut observations = Vec::new();
            let mut clock = tokio::time::interval(Duration::from_millis(113));
            clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let end = tokio::time::Instant::now() + Duration::from_secs(12);
            while tokio::time::Instant::now() < end {
                clock.tick().await;
                observations.extend(foreground_batch(storage).await);
            }
            observations
        }
    );
    assert!(warm.len() >= 32);
    serde_json::json!({
        "rtt": rtt, "cold": cold, "warm": warm, "cold_scans": cold_sweeps,
        "warm_scans": a.into_iter().chain(b).chain(c).chain(d).collect::<Vec<_>>()
    })
}

async fn delayed_relay(url: &str) -> (String, tokio::task::JoinHandle<()>) {
    let mut address = url::Url::parse(url).unwrap();
    assert_eq!(address.host_str(), Some("127.0.0.1"));
    let upstream = ("127.0.0.1", address.port().unwrap());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    address
        .set_port(Some(listener.local_addr().unwrap().port()))
        .unwrap();
    let relay = tokio::spawn(async move {
        loop {
            let (client, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let server = tokio::net::TcpStream::connect(upstream).await.unwrap();
                client.set_nodelay(true).unwrap();
                server.set_nodelay(true).unwrap();
                let (mut client_read, mut client_write) = client.into_split();
                let (mut server_read, mut server_write) = server.into_split();
                let (send, mut receive) = tokio::sync::mpsc::channel(256);
                tokio::join!(
                    async {
                        let _ = tokio::io::copy(&mut client_read, &mut server_write).await;
                        let _ = server_write.shutdown().await;
                    },
                    async {
                        let mut buffer = vec![0; 65_536];
                        while let Ok(size) = server_read.read(&mut buffer).await {
                            if size == 0
                                || send
                                    .send((
                                        tokio::time::Instant::now() + Duration::from_millis(2),
                                        buffer[..size].to_vec(),
                                    ))
                                    .await
                                    .is_err()
                            {
                                break;
                            }
                        }
                        drop(send);
                    },
                    async {
                        while let Some((ready, bytes)) = receive.recv().await {
                            tokio::time::sleep_until(ready).await;
                            if client_write.write_all(&bytes).await.is_err() {
                                break;
                            }
                        }
                        let _ = client_write.shutdown().await;
                    }
                );
            });
        }
    });
    (address.into(), relay)
}

async fn run_foreground(url: &str, backend: &str, route: &str) {
    seed_foreground(url, backend).await;
    let (test_url, relay) = if route == "relay" {
        assert_eq!(backend, "postgres");
        let (proxied, relay) = delayed_relay(url).await;
        (proxied, Some(relay))
    } else {
        (url.to_owned(), None)
    };
    let mut workers = pair_workers(&test_url);
    let visits = match std::env::var("TRIAL_ORDER").as_deref() {
        Ok("reverse") => [1, 0],
        _ => [0, 1],
    };
    let [a, b] = visits.map(|arm| {
        let result = workers[arm].request("foreground", "load", 0);
        println!("foreground,{backend},{route},{arm},{result}");
        result
    });
    let signatures = |value: &Value| {
        value["cold"]
            .as_array()
            .unwrap()
            .iter()
            .map(|sample| {
                [
                    sample["method"].clone(),
                    sample["team"].clone(),
                    sample["value"].clone(),
                ]
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(signatures(&a), signatures(&b));
    for worker in &mut workers {
        worker.finish();
    }
    if let Some(relay) = relay {
        relay.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "manual shared replay foreground contention comparison"]
async fn shared_foreground() {
    let backend = variable("TRIAL_BACKEND");
    let route = variable("TRIAL_ROUTE");
    assert!(["direct", "relay"].contains(&route.as_str()));
    experiment_database!(
        backend,
        database,
        run_foreground(database.url(), &backend, &route)
    );
}
