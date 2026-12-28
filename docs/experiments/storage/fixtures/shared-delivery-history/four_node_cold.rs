use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static REPLAY_PROBE: AtomicBool = AtomicBool::new(false);
static ACTIVE_REPLAYS: AtomicUsize = AtomicUsize::new(0);
static PEAK_REPLAYS: AtomicUsize = AtomicUsize::new(0);
static FULL_REPLAYS: AtomicUsize = AtomicUsize::new(0);

pub(in crate::ledger) struct ColdReplayGuard;

pub(in crate::ledger) fn cold_replay_probe() -> Option<ColdReplayGuard> {
    if !REPLAY_PROBE.load(Ordering::Relaxed) {
        return None;
    }
    let active = ACTIVE_REPLAYS.fetch_add(1, Ordering::SeqCst) + 1;
    PEAK_REPLAYS.fetch_max(active, Ordering::SeqCst);
    FULL_REPLAYS.fetch_add(1, Ordering::SeqCst);
    Some(ColdReplayGuard)
}

impl Drop for ColdReplayGuard {
    fn drop(&mut self) {
        ACTIVE_REPLAYS.fetch_sub(1, Ordering::SeqCst);
    }
}

const NODES: usize = 4;
const NORMAL: usize = 2_466;
const SUCCESSORS: usize = 35;
const TEAM_SIZES: [usize; 2] = [16_691, 13_493];

fn cold_binding(node: usize) -> SeatBinding {
    SeatBinding {
        window_id: None,
        node_id: format!("fixture-node-{node}"),
        pane_id: format!("fixture-pane-{node}"),
        session_id: format!("fixture-session-{node}"),
    }
}

fn cold_role(node: usize) -> RoleId {
    RoleId(if node == 0 {
        "lead".into()
    } else {
        format!("seat-{node}")
    })
}

fn cold_member(node: usize) -> MemberId {
    MemberId(if node == 0 {
        "member".into()
    } else {
        format!("member-{node}")
    })
}

async fn seed_four_nodes(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    for team in [TEAM, PEER] {
        let mut start = v1::fixture_start();
        start.definition.roles = (0..NODES)
            .map(|node| azami_formation::Role {
                id: cold_role(node),
            })
            .collect();
        let mut planned = vec![(
            format!("{team}-start"),
            RunTransition::StartWithSeating {
                name: None,
                start: Box::new(start),
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: NODES,
            },
        )];
        planned.extend((0..NODES).map(|node| {
            (
                format!("{team}-seat-{node}"),
                RunTransition::ChangeSeat(SeatingChange::Add {
                    role: cold_role(node),
                    member: cold_member(node),
                    binding: cold_binding(node),
                }),
            )
        }));
        let actor = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        let mut tx = storage.begin_ledger_write().await.unwrap();
        for (event_id, transition) in planned {
            append(
                tx.connection(),
                &NewLedgerEvent {
                    command_id: Some(format!("{team}-start-command")),
                    node_id: None,
                    event_id,
                    occurred_at: 1,
                    source_at: None,
                    actor: LedgerActor::default(),
                    causation_id: None,
                    event: RunEvent {
                        run: RunId(team.into()),
                        transition,
                    },
                },
                Some(&actor),
                None,
                None,
            )
            .await
            .unwrap();
        }
        tx.finish(Ok(())).await.unwrap();
    }
    // Both Teams appear in each Node's first 32-registration page.
    for range in [0..32, 32..NORMAL] {
        for (group, team) in [TEAM, PEER].into_iter().enumerate() {
            for node in 0..NODES {
                let seat = cold_binding(node);
                let member = cold_member(node);
                let mut page = Vec::new();
                for i in range
                    .clone()
                    .filter(|i| i % NODES == node && (i / NODES) % 2 == group)
                {
                    page.extend([
                        event(
                            i,
                            "issue",
                            RunTransition::IssueTask {
                                by: MemberId("member".into()),
                                task: Task {
                                    id: task(i),
                                    member: member.clone(),
                                    summary: "Run a synthetic check and record its result".into(),
                                    touching: vec![],
                                    acceptance: vec![
                                        "Record the outcome of the synthetic check".into(),
                                    ],
                                },
                            },
                        ),
                        (
                            delivery(i).0,
                            RunTransition::RegisterDelivery {
                                delivery: delivery(i),
                                task: task(i),
                                destination: seat.clone(),
                            },
                        ),
                        event(
                            i,
                            "defer",
                            RunTransition::DeferDelivery {
                                delivery: delivery(i),
                                generation: None,
                                reason: DeliveryDeferralReason::WorkerUnavailable,
                            },
                        ),
                    ]);
                    if i < SUCCESSORS {
                        page.push(event(
                            i,
                            "ready",
                            RunTransition::RecordDeliveryRecovery {
                                delivery: delivery(i),
                                outcome: DeliveryRecoveryOutcome::Ready,
                            },
                        ));
                        let next = DeliveryId(format!("delivery:successor:{i}"));
                        page.push((
                            next.0.clone(),
                            RunTransition::RegisterDeliverySuccessor {
                                delivery: next,
                                predecessor: delivery(i),
                            },
                        ));
                    }
                    page.extend([
                        event(
                            i,
                            "report",
                            RunTransition::RecordReport {
                                task: task(i),
                                report: Report {
                                    id: ReportId(format!("report:{i}")),
                                    kind: ReportKind::Result,
                                    by: member.clone(),
                                },
                            },
                        ),
                        event(
                            i,
                            "close",
                            RunTransition::CloseTask {
                                by: MemberId("member".into()),
                                task: task(i),
                            },
                        ),
                    ]);
                }
                append_events(&storage, team, &seat, page).await;
            }
        }
    }
    for (group, team) in [TEAM, PEER].into_iter().enumerate() {
        let id = RunId(team.into());
        let prefix = storage.read_run_events(&id).await.unwrap().len();
        let start = NORMAL + group * EVENTS;
        append_events(
            &storage,
            team,
            &cold_binding(0),
            (start..start + TEAM_SIZES[group] - prefix).map(issue),
        )
        .await;
        let history = storage.read_run_events(&id).await.unwrap();
        assert_eq!(history.len(), TEAM_SIZES[group]);
        let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
        let projection = Run::replay(&events).unwrap();
        assert!(projection.has_open_tasks());
        println!(
            "four-fixture,{team},{},{}",
            history.len(),
            digest(&format!("{history:?}"))
        );
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    const PROBE_TABLE: &str = "CREATE TABLE azami_benchmark_pool_probe (marker BIGINT NOT NULL)";
    match tx.connection() {
        LedgerConnection::Sqlite(connection) => {
            sqlx::query(PROBE_TABLE).execute(connection).await.unwrap();
        }
        LedgerConnection::Postgres(connection) => {
            sqlx::query(PROBE_TABLE).execute(connection).await.unwrap();
        }
    }
    const FIRST_PAGE_TEAMS: &str = "SELECT COUNT(DISTINCT run_id) FROM (SELECT run_id FROM azami_ledger_events WHERE node_id = $1 AND event_type IN ('delivery_registered', 'delivery_successor_registered') ORDER BY sequence LIMIT 32) AS first_page";
    for node in 0..NODES {
        let binding = cold_binding(node);
        let teams: i64 = match tx.connection() {
            LedgerConnection::Sqlite(connection) => sqlx::query_scalar(FIRST_PAGE_TEAMS)
                .bind(&binding.node_id)
                .fetch_one(connection)
                .await
                .unwrap(),
            LedgerConnection::Postgres(connection) => sqlx::query_scalar(FIRST_PAGE_TEAMS)
                .bind(&binding.node_id)
                .fetch_one(connection)
                .await
                .unwrap(),
        };
        assert_eq!(teams, 2);
    }
    tx.finish(Ok(())).await.unwrap();
    if url.starts_with("postgres") {
        let mut connection = sqlx::PgConnection::connect(url).await.unwrap();
        sqlx::query("ANALYZE")
            .execute(&mut connection)
            .await
            .unwrap();
    }
}

async fn sweep_node(storage: &Storage, node: usize) -> (Vec<i64>, usize) {
    let mut cursor = 0;
    let mut visited = Vec::new();
    let mut skipped = HashSet::new();
    let binding = cold_binding(node);
    loop {
        let (after, offers) = storage
            .deferred_delivery_candidates(&binding.node_id, GENERATION, None, cursor, &mut skipped)
            .await
            .unwrap();
        assert!(offers.is_empty());
        visited.push(after);
        if after == 0 {
            break;
        }
        assert!(after > cursor);
        cursor = after;
    }
    assert!(skipped.is_empty());
    let registrations =
        (node..NORMAL).step_by(NODES).count() + (node..SUCCESSORS).step_by(NODES).count();
    assert_eq!(visited.len(), registrations.div_ceil(PAGE) + 1);
    (visited, registrations)
}

async fn probe_acquisitions(
    storage: &Storage,
    gate: &tokio::sync::Barrier,
    finished: &AtomicBool,
    write: bool,
) -> Vec<(u64, bool)> {
    const READ: &str = "SELECT sequence FROM azami_ledger_events WHERE run_id = 'fixture-team' ORDER BY sequence LIMIT 1";
    const WRITE: &str = "INSERT INTO azami_benchmark_pool_probe (marker) VALUES (1)";
    let query = if write { WRITE } else { READ };
    let mut samples = Vec::new();
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    gate.wait().await;
    while !finished.load(Ordering::Acquire) {
        tick.tick().await;
        if finished.load(Ordering::Acquire) {
            break;
        }
        macro_rules! run_query {
            ($pool:expr) => {{
                let full =
                    $pool.size() >= $pool.options().get_max_connections() && $pool.num_idle() == 0;
                let started = Instant::now();
                let mut connection = $pool.acquire().await.unwrap();
                let wait = started.elapsed().as_nanos() as u64;
                sqlx::query(query).execute(&mut *connection).await.unwrap();
                (wait, full)
            }};
        }
        samples.push(match &storage.pool {
            crate::Pool::Postgres(pool) => run_query!(pool),
            crate::Pool::Sqlite(pool) => run_query!(pool),
        });
    }
    samples
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "manual cold four-Node worker"]
async fn cold_four_node_worker() {
    let storage = Storage::connect(&variable("TRIAL_URL")).await.unwrap();
    assert_eq!(storage.writer_histories.retained_weight(), (0, 0));
    let pool_max = match &storage.pool {
        crate::Pool::Postgres(pool) => {
            assert_eq!(pool.options().get_max_connections(), 10);
            pool.options().get_max_connections()
        }
        crate::Pool::Sqlite(pool) => pool.options().get_max_connections(),
    };
    REPLAY_PROBE.store(true, Ordering::Relaxed);
    let started = Instant::now();
    let gate = std::sync::Arc::new(tokio::sync::Barrier::new(NODES + 2));
    let storage = std::sync::Arc::new(storage);
    let finished = std::sync::Arc::new(AtomicBool::new(false));
    let probes = [false, true].map(|write| {
        let storage = storage.clone();
        let gate = gate.clone();
        let finished = finished.clone();
        tokio::spawn(async move { probe_acquisitions(&storage, &gate, &finished, write).await })
    });
    let jobs: Vec<_> = (0..NODES)
        .map(|node| {
            let storage = storage.clone();
            let gate = gate.clone();
            tokio::spawn(async move {
                gate.wait().await;
                sweep_node(&storage, node).await
            })
        })
        .collect();
    let mut scans = Vec::new();
    for job in jobs {
        scans.push(job.await.unwrap());
    }
    let elapsed = started.elapsed();
    finished.store(true, Ordering::Release);
    let [reads, writes] = probes;
    let reads = reads.await.unwrap();
    let writes = writes.await.unwrap();
    assert!(!reads.is_empty() && !writes.is_empty());
    assert_eq!(ACTIVE_REPLAYS.load(Ordering::SeqCst), 0);
    println!(
        "cold-four-reply {}",
        serde_json::json!({
            "ns": elapsed.as_nanos(),
            "full_replays": FULL_REPLAYS.load(Ordering::SeqCst),
            "peak_concurrent": PEAK_REPLAYS.load(Ordering::SeqCst),
            "retained": storage.writer_histories.retained_weight(),
        "pool_max": pool_max,
        "read_pool": reads,
        "write_pool": writes,
            "scans": scans.iter().map(|(cursors, registrations)| {
                serde_json::json!([cursors.len(), registrations, digest(&format!("{cursors:?}"))])
            }).collect::<Vec<_>>(),
        })
    );
}

async fn measure_four_nodes(url: &str, backend: &str) {
    seed_four_nodes(url).await;
    let baseline = variable("TRIAL_BASELINE_WORKER");
    let candidate = variable("TRIAL_COLD_CANDIDATE");
    let order = if std::env::var("TRIAL_ORDER").as_deref() == Ok("reverse") {
        [1, 0]
    } else {
        [0, 1]
    };
    let mut comparison = None;
    for arm in order {
        let binary = if arm == 0 {
            Path::new(&baseline)
        } else {
            Path::new(&candidate)
        };
        let run = Command::new("/usr/bin/time")
            .arg("-l")
            .arg(binary)
            .args([
                "ledger::delivery_scan_tests::terminal_page_trial::cold_four_node_worker",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env("TRIAL_URL", url)
            .output()
            .unwrap();
        let stdout = String::from_utf8(run.stdout).unwrap();
        let stderr = String::from_utf8(run.stderr).unwrap();
        assert!(
            run.status.success(),
            "cold worker failed: {stdout}\n{stderr}"
        );
        let line = stdout
            .lines()
            .find_map(|line| line.strip_prefix("cold-four-reply "))
            .unwrap();
        let mut data: Value = serde_json::from_str(line).unwrap();
        let rss: u64 = stderr
            .lines()
            .find(|line| line.ends_with("maximum resident set size"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        data["peak_rss_bytes"] = serde_json::json!(rss);
        println!("cold-four,{backend},{arm},{data}");
        if let Some(expected) = &comparison {
            assert_eq!(expected, &data["scans"]);
        } else {
            comparison = Some(data["scans"].clone());
        }
    }
}

#[tokio::test]
#[ignore = "manual cold four-Node peak replay and RSS comparison"]
async fn cold_four_node_round() {
    let backend = variable("TRIAL_BACKEND");
    experiment_database!(
        backend,
        database,
        measure_four_nodes(database.url(), &backend)
    );
}
