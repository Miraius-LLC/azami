//! Wall-clock Task recovery exercise on a disposable Ledger and Worker stream.

use super::*;
use azami_application::{InitialSeating, SeatingCommand};
use azami_formation::{FormationDefinition, RunStart, SeatingActor, SeatingChange};
use azami_protocol::azami::v1::{DeliveryDeferralReason, DeliveryPurpose};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::Ordering;
use tokio::time::{sleep_until, timeout_at};

const NODE: &str = "node";
const HISTORICAL_REGISTRATIONS: usize = 4_762;
const WINDOWS: usize = 12;
const BURST: usize = 4;
const PERIOD: Duration = Duration::from_secs(5);
const GAP: Duration = Duration::from_millis(100);

#[tokio::test]
#[ignore = "wall-clock recovery experiment with a disposable Ledger"]
async fn observation_gap_cancellation_soak() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let result = exercise(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

#[tokio::test]
#[ignore = "wall-clock recovery experiment with a disposable PostgreSQL service"]
async fn postgres_observation_gap_cancellation_600s() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    if let Err(payload) = exercise(database.url()).await {
        std::panic::resume_unwind(payload);
    }
}

async fn exercise(database_url: &str) -> std::thread::Result<()> {
    let seconds = std::env::var("AZAMI_RECOVERY_SOAK_SECONDS")
        .ok()
        .map_or(600, |value| value.parse::<u64>().unwrap());
    let duration = Duration::from_secs(seconds);
    let mut fixture = Fixture::with_database(database_url).await;
    let result = std::panic::AssertUnwindSafe(async {
        timeout(
            duration + Duration::from_secs(120),
            Box::pin(measure(&fixture, duration)),
        )
        .await
        .expect("the recovery exercise must finish within its budget");
    })
    .catch_unwind()
    .await;
    Fixture::stop_http(&mut fixture.server).await;
    azami_storage::test_fixtures::close_pool(&fixture.transport.storage).await;
    result
}

async fn measure(fixture: &Fixture, duration: Duration) {
    seed_completed_registrations(fixture, 0, HISTORICAL_REGISTRATIONS).await;
    let transport = &fixture.transport;
    let lifecycle = &transport.lifecycle;
    let connections = &transport.connections;
    let run = RunId("recovery-soak".into());
    let actor = SeatingActor::Operator {
        operator_id: "owner".into(),
    };
    let mut definition = "version = 1\nid = 'recovery-soak'\ncoordinator = 'lead'\n".to_owned();
    let mut panes = Vec::new();
    let mut seats = Vec::new();
    for index in 0..WINDOWS {
        let role = if index == 0 {
            "lead".to_owned()
        } else {
            format!("member-{index}")
        };
        definition.push_str(&format!("[[roles]]\nid = '{role}'\n"));
        let binding = SeatBinding {
            node_id: NODE.into(),
            pane_id: format!("pane-{index}"),
            session_id: format!("session-{index}"),
            window_id: Some(format!("window-{index}")),
        };
        panes.push(ObservedPane {
            pane_id: binding.pane_id.clone(),
            window_id: binding.window_id.clone(),
            session: ObservedSession {
                session_id: binding.session_id.clone(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
        seats.push(SeatingChange::Add {
            role: RoleId(role.clone()),
            member: MemberId(role),
            binding,
        });
    }
    let SeatingChange::Add { binding, .. } = &seats[0] else {
        unreachable!()
    };
    let principal = RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        member: MemberId("lead".into()),
        role: RoleId("lead".into()),
        binding: binding.clone(),
    };
    lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "start-recovery-soak",
                occurred_at: now_ms().unwrap(),
                actor: &actor,
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(&definition).unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "test".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "owner".into(),
                communication_tag: None,
                source_run: None,
                seats,
            },
            |_| true,
        )
        .await
        .unwrap();

    let mut worker = SoakWorker::start(fixture, &panes).await;
    let inject_disconnect = std::env::var_os("AZAMI_RECOVERY_SOAK_INJECT_DISCONNECT").is_some();
    let mut cancellation_receipts = HashSet::new();

    let cancel = async |assignment: &str| {
        lifecycle
            .cancel_task_with_entry(
                &RunCommand {
                    run: &run,
                    command_id: &format!("cancel-{assignment}"),
                    occurred_at: now_ms().unwrap(),
                },
                &principal,
                TaskId(assignment.into()),
                "Close the measured Task.".into(),
                None,
            )
            .await
            .unwrap();
    };
    let receipt = async |offer: &Delivery, generation: &str| {
        let delivery = DeliveryId(offer.delivery_id.clone());
        lifecycle
            .record_delivery_receipt_with_credential(
                (NODE, None),
                &azami_application::DeliveryCommand {
                    delivery: &delivery,
                    command_id: &format!("receipt-{}", offer.delivery_id),
                    occurred_at: now_ms().unwrap(),
                },
                None,
                azami_application::DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        connections.delivery_capacity_progress(NODE, generation, &delivery, false);
        let window = panes
            .iter()
            .find(|pane| pane.pane_id == offer.pane_id)
            .and_then(|pane| pane.window_id.clone());
        connections.wake_observation_order(Some(&SeatBinding {
            node_id: NODE.into(),
            pane_id: offer.pane_id.clone(),
            session_id: offer.expected_session_id.clone(),
            window_id: window,
        }));
    };

    let started = Instant::now();
    let end = started + duration;
    let mut rounds = 0;
    let mut received = HashMap::new();
    let mut cancelled_before_offer = HashSet::new();
    let mut overdue = HashSet::new();
    let mut missing = 0;
    println!(
        "config\t{}\t{WINDOWS}\t{HISTORICAL_REGISTRATIONS}\t{}\t{}",
        duration.as_secs(),
        PERIOD.as_millis(),
        GAP.as_millis()
    );
    while Instant::now() < end {
        let round_started = Instant::now();
        let page_reads = connections.deferred_page_reads.load(Ordering::Relaxed);
        worker.renew().await;
        let targets = (0..BURST)
            .map(|index| (rounds * BURST + index) % (WINDOWS - 1) + 1)
            .collect::<Vec<_>>();
        worker.observe(&targets);
        let mut pending = HashMap::new();
        let mut ordered = Vec::new();
        for (position, index) in targets.iter().enumerate() {
            let command_id = format!("soak:{rounds}:{position}");
            let assignment = format!("task:{command_id}");
            let issued = Instant::now();
            let response = crate::run_commands::create_task_with_authority(
                lifecycle,
                connections,
                principal.clone(),
                CreateAssignmentRequest {
                    run_id: run.0.clone(),
                    command_id,
                    member_id: format!("member-{index}"),
                    summary: assignment.clone(),
                    acceptance_criteria: vec!["Receive the original Task.".into()],
                    ..Default::default()
                },
                None,
                Some(transport),
            )
            .await
            .unwrap()
            .body;
            assert_eq!(response.assignment_id, assignment);
            assert_eq!(
                response.delivery_status.as_known(),
                Some(TaskCreateDeliveryStatus::Deferred)
            );
            assert_eq!(
                response.delivery_deferral_reason.as_known(),
                Some(DeliveryDeferralReason::ObservationUnavailable)
            );
            pending.insert(assignment.clone(), (*index, issued));
            ordered.push(assignment);
        }

        if rounds % 2 == 0 {
            let early = ordered.remove(0);
            cancel(&early).await;
            assert!(pending.remove(&early).is_some());
            assert!(cancelled_before_offer.insert(early.clone()));
            println!("cancel-before\t{rounds}\t{early}");
        }
        sleep_until(Instant::now() + GAP).await;
        worker.observe(&[]);
        if inject_disconnect && rounds == 0 {
            worker.interrupt_cancellation_after_commit(targets[0]);
        }
        let restored = Instant::now();
        println!(
            "restored\t{rounds}\t{}",
            connections.deferred_page_reads.load(Ordering::Relaxed)
        );
        let mut delivery_deadline = (restored + NORMAL_WAIT).min(end);
        while !pending.is_empty() {
            let offer = match worker.receive(delivery_deadline).await {
                Some(offer) => offer,
                None => {
                    let reads = connections.deferred_page_reads.load(Ordering::Relaxed);
                    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
                    for assignment in ordered.iter().filter(|id| pending.contains_key(*id)) {
                        overdue.insert(assignment.clone());
                        let original = DeliveryId(assignment.replacen("task:", "delivery:", 1));
                        let position = transport
                            .storage
                            .delivery_registration_sequence(&original)
                            .await
                            .unwrap()
                            .unwrap();
                        let (_, candidates) = transport
                            .storage
                            .deferred_delivery_candidates(
                                NODE,
                                &worker.generation,
                                Some(&connections.task_order_probe()),
                                position - 1,
                                &mut HashSet::new(),
                            )
                            .await
                            .unwrap();
                        let waits_for_order = candidates
                            .iter()
                            .find(|candidate| candidate.delivery == original)
                            .map(|candidate| candidate.waiting_for_earlier_work);
                        let member = format!("member-{}", pending[assignment].0);
                        let open_cancellations = projection
                            .cancellation_notice_summaries()
                            .into_iter()
                            .filter(|notice| {
                                notice.member_id == member && notice.state == "pending"
                            })
                            .map(|notice| notice.task_id)
                            .collect::<Vec<_>>();
                        println!(
                            "pending\t{rounds}\t{assignment}\t{}\t{}\t{:?}\t{waits_for_order:?}\t{open_cancellations:?}",
                            restored.elapsed().as_millis(),
                            reads - page_reads,
                            projection.delivery_successor(&original),
                        );
                    }
                    if delivery_deadline == end {
                        missing += pending.len();
                        break;
                    }
                    // Keep looking on the same stream after the five-second checkpoint.
                    delivery_deadline = end;
                    continue;
                }
            };
            if offer.purpose.as_known() == Some(DeliveryPurpose::TaskCancellation) {
                assert!(cancellation_receipts.insert(DeliveryId(offer.delivery_id.clone())));
                receipt(&offer, &worker.generation).await;
                continue;
            }
            assert_eq!(offer.purpose.as_known(), Some(DeliveryPurpose::Work));
            if offer.action.as_known() == Some(DeliveryAction::CheckRecovery) {
                assert!(pending.contains_key(&offer.assignment_id));
                println!(
                    "check\t{rounds}\t{}\t{}\t{}",
                    offer.assignment_id,
                    restored.elapsed().as_micros(),
                    connections.deferred_page_reads.load(Ordering::Relaxed) - page_reads
                );
                worker.complete(&offer).await;
                continue;
            }
            assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
            let (index, issued) = pending.remove(&offer.assignment_id).unwrap_or_else(|| {
                panic!(
                    "duplicate or cancelled Task offered: {}",
                    offer.assignment_id
                )
            });
            assert_eq!(offer.pane_id, panes[index].pane_id);
            assert_eq!(offer.expected_session_id, format!("session-{index}"));
            let body = &offer.message.as_option().unwrap().body;
            assert_eq!(body, &offer.assignment_id);
            let arrived = Instant::now();
            if arrived.saturating_duration_since(restored) > NORMAL_WAIT {
                overdue.insert(offer.assignment_id.clone());
            }
            receipt(&offer, &worker.generation).await;
            println!(
                "handoff\t{rounds}\t{}\t{}\t{}\t{}",
                offer.assignment_id,
                index,
                (arrived - issued).as_micros(),
                (arrived - restored).as_micros()
            );
            assert!(
                received
                    .insert(offer.assignment_id, DeliveryId(offer.delivery_id))
                    .is_none()
            );
        }
        for assignment in ordered {
            cancel(&assignment).await;
            println!("cancel-after\t{rounds}\t{assignment}");
        }
        while let Some(offer) = worker.receive((round_started + PERIOD).min(end)).await {
            assert_eq!(
                offer.purpose.as_known(),
                Some(DeliveryPurpose::TaskCancellation),
                "unexpected Task after draining the burst: {}",
                offer.assignment_id
            );
            assert!(cancellation_receipts.insert(DeliveryId(offer.delivery_id.clone())));
            receipt(&offer, &worker.generation).await;
        }
        rounds += 1;
    }
    let events = transport.storage.read_run_events(&run).await.unwrap();
    let expected_cancellations: HashSet<_> = events
        .iter()
        .filter_map(|event| match &event.entry.event.transition {
            RunTransition::RegisterCancellationNotice {
                delivery,
                destination: Some(_),
                ..
            } => Some(delivery.clone()),
            _ => None,
        })
        .collect();
    let settle_until = Instant::now() + NORMAL_WAIT;
    while !expected_cancellations.is_subset(&cancellation_receipts) {
        let Some(offer) = worker.receive(settle_until).await else {
            break;
        };
        assert_eq!(
            offer.purpose.as_known(),
            Some(DeliveryPurpose::TaskCancellation)
        );
        assert!(cancellation_receipts.insert(DeliveryId(offer.delivery_id.clone())));
        receipt(&offer, &worker.generation).await;
    }
    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
    for (assignment, successor) in &received {
        let original = DeliveryId(assignment.replacen("task:", "delivery:", 1));
        assert_eq!(projection.delivery_successor(&original), Some(successor));
        assert_eq!(projection.delivery_receipts(successor).len(), 1);
    }
    for assignment in &cancelled_before_offer {
        let original = DeliveryId(assignment.replacen("task:", "delivery:", 1));
        assert!(projection.delivery_successor(&original).is_none());
        assert!(projection.delivery_receipts(&original).is_empty());
    }
    let cancellations = events
        .iter()
        .filter(|event| {
            matches!(
                &event.entry.event.transition,
                RunTransition::CancelTask { .. }
            )
        })
        .count();
    assert_eq!(cancellations, rounds * BURST);
    assert_eq!(
        received.len() + cancelled_before_offer.len() + missing,
        rounds * BURST
    );
    println!(
        "summary\t{rounds}\t{}\t{}\t{cancellations}\t{}\t{missing}\t0",
        received.len(),
        cancelled_before_offer.len(),
        started.elapsed().as_millis()
    );
    println!("disconnects\t{:?}", worker.disconnects);
    for loss in &worker.waiting_after_disconnect {
        if !loss.offered {
            println!("disconnect-to-offer\t{}\t{}\tnone", loss.phase, loss.kind);
        }
        println!("disconnect-to-task\t{}\t{}\tnone", loss.phase, loss.kind);
    }
    if inject_disconnect {
        assert_eq!(
            worker.disconnects.get(&(
                "cancellation_after_commit",
                LedgerError::WorkerDeliveryConnectionExpired.code(),
            )),
            Some(&1)
        );
    }
    assert_eq!(cancellation_receipts, expected_cancellations);
    for delivery in cancellation_receipts {
        assert_eq!(projection.delivery_receipts(&delivery).len(), 1);
    }
    assert_eq!(missing, 0, "Task offers missing at the end of the exercise");
    assert!(
        overdue.is_empty(),
        "Task offers missed the five-second recovery bound: {overdue:?}"
    );
}

struct SoakWorker<'a> {
    fixture: &'a Fixture,
    panes: &'a [ObservedPane],
    generation: String,
    sequence: u64,
    stream: connectrpc::ServiceStream<Delivery>,
    renew_at: Instant,
    renewed: bool,
    disconnects: BTreeMap<(&'static str, &'static str), usize>,
    waiting_after_disconnect: Vec<Disconnect>,
}

struct Disconnect {
    at: Instant,
    phase: &'static str,
    kind: &'static str,
    offered: bool,
}

impl<'a> SoakWorker<'a> {
    async fn start(fixture: &'a Fixture, panes: &'a [ObservedPane]) -> Self {
        let mut worker = Self {
            fixture,
            panes,
            generation: String::new(),
            sequence: 0,
            stream: Box::pin(futures_util::stream::empty()),
            renew_at: Instant::now(),
            renewed: false,
            disconnects: BTreeMap::new(),
            waiting_after_disconnect: Vec::new(),
        };
        worker.open().await;
        worker
    }

    async fn open(&mut self) {
        self.generation = format!("soak-{}", 1 + self.disconnects.values().sum::<usize>());
        connect(
            self.fixture,
            &self.generation,
            &[
                azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
                azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY,
            ],
        )
        .await;
        self.stream = self
            .fixture
            .transport
            .subscribe_node_deliveries(
                NODE,
                &self.generation,
                (&self.fixture.origin, digest("directory-worker")),
                NORMAL_WAIT,
            )
            .unwrap();
        self.sequence = 1;
        self.renew_at = Instant::now() + PERIOD;
        self.renewed = false;
        self.observe(&[]);
    }

    fn observe(&mut self, missing: &[usize]) {
        self.sequence += 1;
        report_snapshot(
            &self.fixture.transport.connections,
            &self.generation,
            self.sequence,
            self.panes
                .iter()
                .enumerate()
                .filter(|(index, _)| !missing.contains(index))
                .map(|(_, pane)| pane.clone())
                .collect(),
        );
    }

    fn interrupt_cancellation_after_commit(&mut self, missing: usize) {
        let connections = Arc::clone(&self.fixture.transport.connections);
        let committed = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        *connections.recovery_commit_pause.lock().unwrap() =
            Some((Arc::clone(&committed), Arc::clone(&release)));
        let generation = self.generation.clone();
        self.sequence += 1;
        let sequence = self.sequence;
        let panes = self
            .panes
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != missing)
            .map(|(_, pane)| pane.clone())
            .collect();
        tokio::spawn(async move {
            committed.notified().await;
            report_snapshot(&connections, &generation, sequence, panes);
            release.notify_one();
        });
    }

    async fn renew(&mut self) {
        let result = self
            .fixture
            .transport
            .connections
            .renew(NODE, &self.generation);
        if let Err(error) = result {
            self.reconnect(Some(&error)).await;
        } else {
            self.renewed = true;
            self.renew_at = Instant::now() + PERIOD;
        }
    }

    async fn receive(&mut self, deadline: Instant) -> Option<Delivery> {
        while Instant::now() < deadline {
            let response = tokio::select! {
                response = timeout_at(deadline, self.stream.next()) => response.ok()?,
                () = sleep_until(self.renew_at) => {
                    self.renew().await;
                    continue;
                }
            };
            match response {
                Some(Ok(offer)) => {
                    self.record_offer_after_disconnect(&offer);
                    return Some(offer);
                }
                Some(Err(error)) => self.reconnect(Some(&error)).await,
                None => self.reconnect(None).await,
            }
        }
        None
    }

    fn record_offer_after_disconnect(&mut self, offer: &Delivery) {
        if offer.action.as_known() == Some(DeliveryAction::CheckRecovery) {
            return;
        }
        let task = offer.purpose.as_known() == Some(DeliveryPurpose::Work);
        for loss in &mut self.waiting_after_disconnect {
            let elapsed = loss.at.elapsed().as_secs_f64();
            if !loss.offered {
                println!(
                    "disconnect-to-offer\t{}\t{}\t{elapsed:.6}",
                    loss.phase, loss.kind
                );
                loss.offered = true;
            }
            if task {
                println!(
                    "disconnect-to-task\t{}\t{}\t{elapsed:.6}",
                    loss.phase, loss.kind
                );
            }
        }
        if task {
            self.waiting_after_disconnect.clear();
        }
    }

    async fn complete(&mut self, offer: &Delivery) {
        let transport = &self.fixture.transport;
        if let Err(error) = transport
            .connections
            .complete_recovery_check(
                &transport.storage,
                NODE,
                (
                    &self.generation,
                    &offer.recovery_check_id,
                    &offer.delivery_id,
                ),
                azami_formation::DeliveryRecoveryOutcome::Ready,
                (&self.fixture.origin, &digest("directory-worker")),
            )
            .await
        {
            self.reconnect(Some(&error)).await;
        }
    }

    async fn reconnect(&mut self, error: Option<&connectrpc::ConnectError>) {
        if let Some(error) = error {
            assert!(
                matches!(
                    error.code,
                    connectrpc::ErrorCode::Unavailable | connectrpc::ErrorCode::FailedPrecondition
                ),
                "{error:?}"
            );
        }
        let (phase, kind) = error.map_or(("stream", "eof"), registry::recovery_failure_details);
        *self.disconnects.entry((phase, kind)).or_default() += 1;
        self.waiting_after_disconnect.push(Disconnect {
            at: Instant::now(),
            phase,
            kind,
            offered: false,
        });
        println!("disconnect\t{phase}\t{kind}");
        self.stream = Box::pin(futures_util::stream::empty());
        // The fixture listener stays available, so the first reconnect should
        // succeed. Use the Worker's backoff and early probe after a heartbeat.
        let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
        let initial = timing.reconnect_initial_delay;
        let room = (timing.reconnect_max_delay - initial).min(initial);
        let jitter_ms = RandomState::new().hash_one(()) % (room.as_millis() as u64 + 1);
        let wait = initial + Duration::from_millis(jitter_ms);
        tokio::time::sleep(if self.renewed { wait / 3 } else { wait }).await;
        self.open().await;
    }
}

fn report_snapshot(
    connections: &WorkerConnections,
    generation: &str,
    sequence: u64,
    panes: Vec<ObservedPane>,
) {
    connections
        .report_observations(
            NODE,
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes,
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();
}
