use super::{
    member_discovery_tests::{counted, seed},
    *,
};

/// Stop a hung test. A correct run finishes long before this.
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

type ScanPause = (
    tokio::sync::oneshot::Sender<()>,
    tokio::sync::oneshot::Receiver<()>,
);

tokio::task_local! {
    static SCAN_PAUSE: std::cell::RefCell<Option<ScanPause>>;
}

pub(super) async fn pause_candidate_page() {
    let pause = SCAN_PAUSE
        .try_with(|pause| pause.borrow_mut().take())
        .ok()
        .flatten();
    if let Some((entered, resume)) = pause {
        entered.send(()).unwrap();
        let _ = resume.await;
    }
}

async fn with_paused_deferred_scan(
    storage: &Storage,
    node: &str,
    deadline: tokio::time::Instant,
    work: impl Future<Output = ()>,
) {
    use tokio::{sync::oneshot, time::timeout_at};

    let (entered, reached) = oneshot::channel();
    let (_resume, stopped) = oneshot::channel();
    let scan = SCAN_PAUSE.scope(std::cell::RefCell::new(Some((entered, stopped))), async {
        storage
            .deferred_delivery_candidates(node, GENERATION, None, 0, &mut HashSet::new())
            .await
    });
    tokio::pin!(scan);
    tokio::select! {
        result = &mut scan => panic!("scan did not pause: {result:?}"),
        result = timeout_at(deadline, reached) => {
            result.expect("scan must reach its candidate page").unwrap();
        }
    }
    work.await;
}

async fn with_paused_history_scan<T: std::fmt::Debug>(
    scan: impl Future<Output = T>,
    deadline: tokio::time::Instant,
    work: impl Future<Output = ()>,
) {
    use tokio::{sync::oneshot, time::timeout_at};

    let (entered, reached) = oneshot::channel();
    let (resume, stopped) = oneshot::channel();
    let scan = SCAN_PAUSE.scope(std::cell::RefCell::new(Some((entered, stopped))), scan);
    tokio::pin!(scan);
    tokio::select! {
        result = &mut scan => panic!("scan did not pause: {result:?}"),
        result = timeout_at(deadline, reached) => {
            result.expect("scan must reach its pause point").unwrap();
        }
    }
    work.await;
    drop(resume);
}

#[tokio::test]
async fn sqlite_delivery_scans_on_other_nodes_finish() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    delivery_scans_on_other_nodes_finish(database.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_delivery_scans_on_other_nodes_finish() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    delivery_scans_on_other_nodes_finish(database.url()).await;
}

async fn delivery_scans_on_other_nodes_finish(url: &str) {
    use azami_formation::message::MessageRoute;
    use sha2::{Digest, Sha256};
    use tokio::time::timeout_at;

    let storage = scan_storage(url).await;
    let _reader = storage.register_ledger_reader().await.unwrap();
    let first = scan_binding("first-node", "first-pane");
    let peer = scan_binding("peer-node", "peer-pane");
    let source = RunId("run:first".into());
    let target = RunId("run:peer".into());
    seed(&storage, &source.0, &first, false).await;
    seed(&storage, &target.0, &peer, false).await;
    seed_scan_task(&storage, &source.0, &first, "first", false).await;
    seed_scan_task(&storage, &target.0, &peer, "pending", false).await;
    seed_scan_task(&storage, &target.0, &peer, "withdrawn", true).await;
    let reoffer = DeliveryId("delivery:reoffer".into());
    let reoffer_task = TaskId("task:reoffer".into());
    let member = MemberId("member".into());
    append_events(
        &storage,
        &target.0,
        &peer,
        [
            (
                "issue-reoffer".into(),
                RunTransition::IssueTask {
                    by: member.clone(),
                    task: Task {
                        id: reoffer_task.clone(),
                        member: member.clone(),
                        summary: "Retry the fenced delivery".into(),
                        touching: vec![],
                        acceptance: vec!["The replacement Node can offer it".into()],
                    },
                },
            ),
            (
                reoffer.0.clone(),
                RunTransition::RegisterDelivery {
                    delivery: reoffer.clone(),
                    task: reoffer_task,
                    destination: peer.clone(),
                },
            ),
            (
                "reserve-reoffer".into(),
                RunTransition::ReserveFencedDeliveryOffer {
                    delivery: reoffer.clone(),
                    generation: "previous".into(),
                    previous_generation: None,
                },
            ),
        ],
    )
    .await;

    for (binding, digest) in [(&first, WORKER_DIGEST), (&peer, [29; 32])] {
        crate::test_fixtures::seed_enrolled_worker(&storage, &binding.node_id, ORIGIN, &digest)
            .await
            .unwrap();
    }
    let scope = messages::MessageScope {
        team: &source,
        member: &member,
        binding: &first,
        credential: (ORIGIN, &WORKER_DIGEST),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let body = "Check independent Message notices";
    let prepared = storage
        .prepare_message(
            scope,
            MessageRoute::TeamCoordinator(target.clone()),
            Sha256::digest(body).into(),
        )
        .await
        .unwrap();
    let message = storage
        .submit_entry_message(scope, &prepared.command_id, body, || Ok(()))
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    with_paused_deferred_scan(&storage, &first.node_id, deadline, async {
        let node = &peer.node_id;
        let mut reoffer_skipped = HashSet::new();
        let mut cancellation_skipped = HashSet::new();
        let mut deferred_skipped = HashSet::new();
        let mut message_skipped = HashSet::new();
        let (reoffers, cancellations, deferred, notices) = tokio::join!(
            timeout_at(
                deadline,
                storage.scan_delivery_recovery(node, GENERATION, 0, &mut reoffer_skipped)
            ),
            timeout_at(
                deadline,
                storage.cancellation_offer_candidates(
                    node,
                    GENERATION,
                    0,
                    &mut cancellation_skipped
                )
            ),
            timeout_at(
                deadline,
                storage.deferred_delivery_candidates(
                    node,
                    GENERATION,
                    None,
                    0,
                    &mut deferred_skipped
                )
            ),
            timeout_at(
                deadline,
                storage.scan_message_notice_candidates(node, GENERATION, &mut message_skipped)
            ),
        );
        let finished = [
            reoffers.is_ok(),
            cancellations.is_ok(),
            deferred.is_ok(),
            notices.is_ok(),
        ];
        assert_eq!(
            finished, [true; 4],
            "peer reoffer, cancellation, deferred delivery, and Message scans must finish"
        );
        let [offer] = &reoffers.unwrap().unwrap().reoffers[..] else {
            panic!("expected one pending reoffer");
        };
        assert_eq!(offer.delivery, reoffer);
        let [offer] = &cancellations.unwrap().unwrap().1[..] else {
            panic!("expected one cancellation");
        };
        assert_eq!(offer.delivery.0, "delivery:cancel:withdrawn");
        let [candidate] = &deferred.unwrap().unwrap().1[..] else {
            panic!("expected one deferred delivery");
        };
        assert_eq!(candidate.delivery.0, "delivery:pending");
        let [notice] = &notices.unwrap().unwrap()[..] else {
            panic!("expected one pending Message notice");
        };
        assert_eq!(notice.message_id, message.receipt.id);
    })
    .await;
}

#[tokio::test]
async fn sqlite_delivery_scans_leave_capacity_for_foreground_history() {
    let sqlite = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    delivery_scans_leave_capacity_for_foreground_history(sqlite.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_delivery_scans_leave_capacity_for_foreground_history() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    delivery_scans_leave_capacity_for_foreground_history(database.url()).await;
}

async fn delivery_scans_leave_capacity_for_foreground_history(url: &str) {
    use super::member_discovery_tests::counted_rows;
    use crate::{MemberPlacement, MemberReadScope};
    use tokio::time::timeout_at;

    let storage = scan_storage(url).await;
    for node in ["first-scan", "second-scan"] {
        let binding = scan_binding(node, node);
        seed(&storage, node, &binding, false).await;
        seed_scan_task(&storage, node, &binding, node, false).await;
    }
    let cold = RunId("cold-foreground".into());
    let cold_binding = scan_binding("cold-foreground", "cold-pane");
    seed(&storage, &cold.0, &cold_binding, false).await;

    let team = RunId("foreground".into());
    let binding = scan_binding("foreground", "pane");
    seed(&storage, &team.0, &binding, false).await;
    seed_scan_task(&storage, &team.0, &binding, "foreground", false).await;
    crate::test_fixtures::seed_enrolled_worker(&storage, &binding.node_id, ORIGIN, &WORKER_DIGEST)
        .await
        .unwrap();
    let placement = MemberPlacement {
        seat: ActiveMemberSeat {
            run: team.clone(),
            team_name: None,
            member: MemberId("member".into()),
            role: RoleId("lead".into()),
        },
        event_id: "foreground-1".into(),
        ended: false,
        inferred_task: None,
    };
    let scope = MemberReadScope {
        placement: &placement,
        binding: &binding,
        credential: (ORIGIN, &WORKER_DIGEST),
        confirm_live: &|| Ok(()),
        proof_access: None,
    };
    let task = TaskId("task:foreground".into());
    let member = || storage.with_member_read_history(&team, scope, |run, _| run.id().clone());
    let wait =
        || storage.with_member_wait_history(&team, scope, |run, _| run.task(&task).is_some());
    assert_eq!(member().await.unwrap(), team);
    assert!(wait().await.unwrap());

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    with_paused_deferred_scan(&storage, "first-scan", deadline, async {
        with_paused_deferred_scan(&storage, "second-scan", deadline, async {
            let (selected, waiting, (cold_run, _, replayed)) = timeout_at(deadline, async {
                tokio::join!(
                    member(),
                    wait(),
                    counted_rows(storage.with_run_history(&cold, |run, _| run.id().clone())),
                )
            })
            .await
            .expect("warm and cold foreground reads must finish while both scans are paused");
            assert_eq!(selected.unwrap(), team);
            assert!(waiting.unwrap());
            assert_eq!(cold_run.unwrap(), Some(cold));
            assert_eq!(replayed, 2, "the cold read must replay its Team history");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_enrolled_directories_leave_capacity_for_foreground_history() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    enrolled_directories_leave_capacity_for_foreground_history(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_enrolled_directories_leave_capacity_for_foreground_history() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    enrolled_directories_leave_capacity_for_foreground_history(database.url()).await;
}

async fn enrolled_directories_leave_capacity_for_foreground_history(url: &str) {
    use crate::{MemberPlacement, MemberReadScope};
    use tokio::time::{Instant, timeout_at};

    let seeded = scan_storage(url).await;
    let reader = seeded.register_ledger_reader().await.unwrap();
    let listed = scan_binding("directory", "listed");
    let binding = scan_binding("foreground", "foreground");
    for (node, digest) in [
        (&listed.node_id, [29; 32]),
        (&binding.node_id, WORKER_DIGEST),
    ] {
        crate::test_fixtures::seed_enrolled_worker(&seeded, node, ORIGIN, &digest)
            .await
            .unwrap();
    }
    seed_enrolled_directory_team(&seeded, "listed", &listed, &[29; 32]).await;
    seed(&seeded, "foreground", &binding, false).await;
    seed_scan_task(&seeded, "foreground", &binding, "foreground", false).await;
    drop(reader);
    crate::test_fixtures::close_pool(&seeded).await;

    // A new Storage has an empty committed history cache, even for Teams
    // populated by the fixture writer.
    let storage = Storage::connect(url).await.unwrap();
    let team = RunId("foreground".into());
    let task = TaskId("task:foreground".into());
    let placement = MemberPlacement {
        seat: ActiveMemberSeat {
            run: team.clone(),
            team_name: None,
            member: MemberId("member".into()),
            role: RoleId("lead".into()),
        },
        event_id: "foreground-1".into(),
        ended: false,
        inferred_task: None,
    };
    let scope = MemberReadScope {
        placement: &placement,
        binding: &binding,
        credential: (ORIGIN, &WORKER_DIGEST),
        confirm_live: &|| Ok(()),
        proof_access: None,
    };
    let list =
        || storage.read_enrolled_team_directory(&listed.node_id, (ORIGIN, &[29; 32]), || Ok(()));
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    with_paused_history_scan(list(), deadline, async {
        with_paused_history_scan(list(), deadline, async {
            let (member, wait) = timeout_at(deadline, async {
                tokio::join!(
                    storage.with_member_read_history(&team, scope, |run, _| run.id().clone()),
                    storage
                        .with_member_wait_history(&team, scope, |run, _| run.task(&task).is_some()),
                )
            })
            .await
            .expect(
                "Member read and Task wait must finish while both cold Node directories are paused",
            );
            assert_eq!(member.unwrap(), team);
            assert!(wait.unwrap());
        })
        .await;
    })
    .await;
    let teams = list().await.unwrap();
    assert_eq!(teams.len(), 1);
    assert_eq!(teams[0].id(), &RunId("listed".into()));

    // The Picker waits only two seconds for one Team, so this read must not wait
    // for the larger reads that hold every replay slot here.
    let histories = &storage.writer_histories;
    let busy = [
        histories.acquire_replay_slot().await.unwrap(),
        histories.acquire_replay_slot().await.unwrap(),
    ];
    let listed_team = RunId("listed".into());
    let summary = timeout_at(
        Instant::now() + HANG_GUARD,
        storage.read_enrolled_team_summary(
            &listed.node_id,
            (ORIGIN, &[29; 32]),
            Ok(&listed_team),
            || Ok(()),
        ),
    )
    .await
    .expect("one enrolled Team must not wait for a replay slot");
    assert_eq!(summary.unwrap().unwrap().id(), &listed_team);
    drop(busy);
    crate::test_fixtures::close_pool(&storage).await;
}

async fn seed_enrolled_directory_team(
    storage: &Storage,
    id: &str,
    binding: &SeatBinding,
    digest: &[u8; 32],
) {
    let first = include_str!("../../tests/fixtures/ledger-v1.jsonl")
        .lines()
        .next()
        .unwrap();
    let RunTransition::Start(mut start) = v1::decode(first).unwrap() else {
        unreachable!()
    };
    start.enrolled_create = Some(azami_formation::EnrolledCreate {
        node_id: binding.node_id.clone(),
        pane_id: binding.pane_id.clone(),
        intent_digest: [0; 32],
    });
    let entries = [
        RunTransition::StartWithSeating {
            name: Some(azami_formation::TeamName::parse(id).unwrap()),
            start,
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: 1,
        },
        RunTransition::ChangeSeat(SeatingChange::Add {
            role: RoleId("lead".into()),
            member: MemberId("member".into()),
            binding: binding.clone(),
        }),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, transition)| NewLedgerEvent {
        event_id: format!("{id}-{index}"),
        occurred_at: 1,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(binding.node_id.clone()),
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: RunId(id.into()),
            transition,
        },
    })
    .collect::<Vec<_>>();
    storage
        .append_enrolled_create(
            &entries,
            &SeatingActor::EnrolledWorker {
                node_id: binding.node_id.clone(),
            },
            ORIGIN,
            digest,
            async { Ok(((), false, None)) },
            (None, None),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_page_of_cancelled_recoveries_replays_its_team_once() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let team = "team";
    seed(&storage, team, &binding, false).await;
    let member = MemberId("member".into());
    for index in 0..=32 {
        let task = TaskId(format!("task:{index}"));
        let delivery = DeliveryId(format!("delivery:{index}"));
        append_events(
            &storage,
            team,
            &binding,
            [
                (
                    format!("issue-{index}"),
                    RunTransition::IssueTask {
                        by: member.clone(),
                        task: Task {
                            id: task.clone(),
                            member: member.clone(),
                            summary: "Check once".into(),
                            touching: vec![],
                            acceptance: vec!["One result".into()],
                        },
                    },
                ),
                (
                    delivery.0.clone(),
                    RunTransition::RegisterDelivery {
                        delivery: delivery.clone(),
                        task: task.clone(),
                        destination: binding.clone(),
                    },
                ),
                (
                    format!("defer-{index}"),
                    RunTransition::DeferDelivery {
                        delivery,
                        generation: None,
                        reason: DeliveryDeferralReason::WorkerUnavailable,
                    },
                ),
            ],
        )
        .await;
        if index < 32 {
            append_events(
                &storage,
                team,
                &binding,
                [(
                    format!("cancel-{index}"),
                    RunTransition::CancelTask {
                        task,
                        reason: "Cancelled before its check".into(),
                    },
                )],
            )
            .await;
        }
    }
    let mut skipped = HashSet::new();
    let (page, restores) = counted(storage.deferred_delivery_candidates(
        &binding.node_id,
        "generation",
        None,
        0,
        &mut skipped,
    ))
    .await;
    let (cursor, page) = page.unwrap();
    assert_eq!(restores, 1);
    assert!(page.is_empty());
    assert!(cursor > 0);
    let (page, restores) = counted(storage.deferred_delivery_candidates(
        &binding.node_id,
        "generation",
        None,
        cursor,
        &mut skipped,
    ))
    .await;
    let (_, page) = page.unwrap();
    assert_eq!(restores, 1);
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].delivery.0, "delivery:32");
}

#[tokio::test]
async fn candidate_pages_restore_each_team_once_in_registration_order() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let member = MemberId("member".into());
    for team in ["team-a", "team-b"] {
        seed(&storage, team, &binding, false).await;
    }

    let registrations = [("team-a", "a1"), ("team-b", "b1"), ("team-a", "a2")];
    for (team, name) in registrations {
        let task = TaskId(format!("task:{name}"));
        let delivery = DeliveryId(format!("delivery:{name}"));
        append_events(
            &storage,
            team,
            &binding,
            [
                (
                    format!("issue-{name}"),
                    RunTransition::IssueTask {
                        by: member.clone(),
                        task: Task {
                            id: task.clone(),
                            member: member.clone(),
                            summary: "Complete the fixture Task".into(),
                            touching: vec![],
                            acceptance: vec!["Return a report".into()],
                        },
                    },
                ),
                (
                    delivery.0.clone(),
                    RunTransition::RegisterDelivery {
                        delivery: delivery.clone(),
                        task,
                        destination: binding.clone(),
                    },
                ),
                (
                    format!("defer-{name}"),
                    RunTransition::DeferDelivery {
                        delivery,
                        generation: None,
                        reason: DeliveryDeferralReason::WorkerUnavailable,
                    },
                ),
            ],
        )
        .await;
    }

    let mut skipped = HashSet::new();
    let (result, deferred_restores) = counted(storage.deferred_delivery_candidates(
        &binding.node_id,
        "generation",
        None,
        0,
        &mut skipped,
    ))
    .await;
    let (cursor, page) = result.unwrap();
    assert_eq!(
        page.iter()
            .map(|entry| entry.delivery.0.as_str())
            .collect::<Vec<_>>(),
        ["delivery:a1", "delivery:b1", "delivery:a2"]
    );
    assert!(cursor > 0);

    for (team, name) in registrations {
        let task = TaskId(format!("task:{name}"));
        let delivery = DeliveryId(format!("delivery:cancel:{name}"));
        append_events(
            &storage,
            team,
            &binding,
            [
                (
                    format!("cancel-{name}"),
                    RunTransition::CancelTask {
                        task: task.clone(),
                        reason: "Cancelled in the fixture".into(),
                    },
                ),
                (
                    delivery.0.clone(),
                    RunTransition::RegisterCancellationNotice {
                        delivery,
                        task,
                        member: member.clone(),
                        destination: Some(binding.clone()),
                    },
                ),
            ],
        )
        .await;
    }

    let (result, restores) = counted(storage.cancellation_offer_candidates(
        &binding.node_id,
        "generation",
        0,
        &mut skipped,
    ))
    .await;
    let (cursor, page) = result.unwrap();
    assert_eq!(
        page.iter()
            .map(|entry| entry.delivery.0.as_str())
            .collect::<Vec<_>>(),
        [
            "delivery:cancel:a1",
            "delivery:cancel:b1",
            "delivery:cancel:a2"
        ]
    );
    assert_eq!(
        (deferred_restores, restores),
        (2, 2),
        "restore once for each Team on each deferred and cancellation page"
    );
    assert!(cursor > 0);

    append_events(
        &storage,
        "team-a",
        &binding,
        [(
            "suppress-a1".into(),
            RunTransition::DeferDelivery {
                delivery: DeliveryId("delivery:cancel:a1".into()),
                generation: None,
                reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
            },
        )],
    )
    .await;
    append_events(
        &storage,
        "team-b",
        &binding,
        [("end-b".into(), RunTransition::End)],
    )
    .await;
    let (result, restores) = counted(storage.cancellation_offer_candidates(
        &binding.node_id,
        "generation",
        0,
        &mut skipped,
    ))
    .await;
    let (_, page) = result.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].delivery.0, "delivery:cancel:a2");
    assert_eq!(
        restores, 2,
        "a fresh snapshot observes changes after the previous page"
    );
    assert!(
        storage
            .deferred_delivery_candidates(&binding.node_id, "generation", None, 0, &mut skipped)
            .await
            .unwrap()
            .1
            .is_empty(),
        "cancelled Tasks stay ineligible for deferred recovery"
    );
    assert!(skipped.is_empty());
}

const PAGE_SIZE: usize = 32;
const ENDED_TEAM: &str = "ended-team";
const DELIVERY_TEAM: &str = "delivery-team";
const CANCELLATION_TEAM: &str = "cancellation-team";
const GENERATION: &str = "generation";
const ORIGIN: &str = "https://fixture.invalid";
const WORKER_DIGEST: [u8; 32] = [2; 32];

#[tokio::test]
async fn sqlite_cancellation_page_with_bad_unsupported_payload() {
    let sqlite = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    cancellation_page_with_bad_payload(sqlite.url(), UNSUPPORTED).await;
}

#[tokio::test]
async fn sqlite_cancellation_page_with_bad_receipt_payload() {
    let sqlite = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    cancellation_page_with_bad_payload(sqlite.url(), RECEIPT).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_cancellation_page_with_bad_unsupported_payload() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    cancellation_page_with_bad_payload(database.url(), UNSUPPORTED).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_cancellation_page_with_bad_receipt_payload() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    cancellation_page_with_bad_payload(database.url(), RECEIPT).await;
}

const UNSUPPORTED: (&str, &str) = (
    "cancellation_notice_unsupported",
    r#"{"delivery":"delivery:cancel:damaged","generation":"\u0000"}"#,
);
const RECEIPT: (&str, &str) = (
    "delivery_receipt_recorded",
    r#"{"delivery_receipt_recorded":{"delivery_id":"delivery:cancel:damaged","stage":"\u0000","source":"worker"}}"#,
);

async fn cancellation_page_with_bad_payload(url: &str, (kind, payload): (&str, &str)) {
    let storage = scan_storage(url).await;
    let binding = scan_binding("node", "pane");
    for (team, task) in [("damaged-team", "damaged"), ("healthy-team", "healthy")] {
        seed(&storage, team, &binding, false).await;
        seed_scan_task(&storage, team, &binding, task, true).await;
    }

    // The envelope is readable and the payload is JSON. The damaged facts
    // cannot describe a valid transition for this Team.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    const INSERT: &str = "INSERT INTO azami_ledger_events
        (event_id, run_id, event_type, schema_version, occurred_at, node_id, causation_id, transition)
        VALUES ('damaged-event', 'damaged-team', $1, 1, 1, 'node', 'delivery:cancel:damaged', $2)";
    macro_rules! insert {
        ($connection:expr) => {
            sqlx::query(INSERT)
                .bind(kind)
                .bind(payload)
                .execute($connection)
                .await
                .unwrap()
        };
    }
    match tx.connection() {
        LedgerConnection::Sqlite(c) => assert_eq!(insert!(c).rows_affected(), 1),
        LedgerConnection::Postgres(c) => assert_eq!(insert!(c).rows_affected(), 1),
    }
    tx.finish(Ok(())).await.unwrap();

    let mut skipped = HashSet::new();
    let (cursor, entries) = storage
        .cancellation_offer_candidates(&binding.node_id, GENERATION, 0, &mut skipped)
        .await
        .expect("damage in one Team must not prevent offers for another Team on the page");
    let [offer]: [CancellationOffer; 1] = entries.try_into().unwrap();
    assert_eq!(offer.run.0, "healthy-team");
    assert_eq!(offer.delivery.0, "delivery:cancel:healthy");
    assert_eq!(
        cursor,
        delivery_registration_sequence_for_test(&storage, &offer.run.0, &offer.delivery.0).await
    );
}

#[tokio::test]
async fn sqlite_terminal_page_keeps_live_rebound_and_successor() {
    let sqlite = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    terminal_page_keeps_live_rebound_and_successor(sqlite.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_terminal_page_keeps_live_rebound_and_successor() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    terminal_page_keeps_live_rebound_and_successor(database.url()).await;
}

async fn terminal_page_keeps_live_rebound_and_successor(url: &str) {
    let storage = scan_storage(url).await;
    let terminal = scan_binding("node", "terminal-pane");
    let original = scan_binding("node", "old-pane");
    let rebound = scan_binding("node", "new-pane");
    let successor = scan_binding("node", "successor-pane");
    let other_node = scan_binding("other-node", "peer-pane");
    for (team, binding) in [
        ("terminal-team", &terminal),
        ("rebound-team", &original),
        ("successor-team", &successor),
        ("peer-team", &other_node),
    ] {
        seed(&storage, team, binding, false).await;
    }
    seed_scan_task(&storage, "terminal-team", &terminal, "shared", true).await;
    seed_scan_task(&storage, "rebound-team", &original, "old", false).await;
    append_events(
        &storage,
        "rebound-team",
        &original,
        [
            (
                "rebind".into(),
                RunTransition::MemberRebound {
                    member: MemberId("member".into()),
                    previous_placement: "rebound-team-1".into(),
                    coordinator_placement: "rebound-team-1".into(),
                    destination: rebound.clone(),
                    binding_revision: "revision".into(),
                    administrator_recovery: false,
                },
            ),
            (
                "delivery:rebound".into(),
                RunTransition::RegisterReboundDelivery {
                    delivery: DeliveryId("delivery:rebound".into()),
                    predecessor: DeliveryId("delivery:old".into()),
                    destination: rebound,
                    before_admission: true,
                },
            ),
        ],
    )
    .await;
    seed_scan_successor(&storage, "successor-team", &successor, "shared").await;
    seed_scan_task(&storage, "terminal-team", &terminal, "last", true).await;
    seed_scan_task(&storage, "peer-team", &other_node, "peer", false).await;

    let mut skipped = HashSet::new();
    let (cursor, entries) = storage
        .deferred_delivery_candidates("node", GENERATION, None, 0, &mut skipped)
        .await
        .unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|entry| (
                entry.run.0.as_str(),
                entry.delivery.0.as_str(),
                entry.task.id.0.as_str()
            ))
            .collect::<Vec<_>>(),
        [
            ("rebound-team", "delivery:rebound", "task:old"),
            ("successor-team", "delivery:successor", "task:shared"),
        ]
    );
    assert_eq!(
        cursor,
        delivery_registration_sequence_for_test(&storage, "terminal-team", "delivery:last").await
    );
    let (cursor, entries) = storage
        .deferred_delivery_candidates("other-node", GENERATION, None, cursor, &mut skipped)
        .await
        .unwrap();
    let [peer]: [DeliveryRecoveryCandidate; 1] = entries.try_into().unwrap();
    assert_eq!(peer.delivery.0, "delivery:peer");
    assert_eq!(cursor, peer.registration_sequence);
    assert!(skipped.is_empty());
}

async fn seed_scan_successor(storage: &Storage, team: &str, binding: &SeatBinding, task: &str) {
    seed_scan_task_with_id(
        storage,
        team,
        binding,
        "root",
        task,
        false,
        DeliveryDeferralReason::WorkerUnavailable,
    )
    .await;
    append_events(
        storage,
        team,
        binding,
        [
            (
                "recover-root".into(),
                RunTransition::RecordDeliveryRecovery {
                    delivery: DeliveryId("delivery:root".into()),
                    outcome: azami_formation::DeliveryRecoveryOutcome::Ready,
                },
            ),
            (
                "delivery:successor".into(),
                RunTransition::RegisterDeliverySuccessor {
                    delivery: DeliveryId("delivery:successor".into()),
                    predecessor: DeliveryId("delivery:root".into()),
                },
            ),
            (
                "defer-successor".into(),
                RunTransition::DeferDelivery {
                    delivery: DeliveryId("delivery:successor".into()),
                    generation: None,
                    reason: DeliveryDeferralReason::WorkerUnavailable,
                },
            ),
        ],
    )
    .await;
}

pub(super) async fn scan_storage(url: &str) -> Storage {
    let storage = Storage::connect(url).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    storage
}

pub(super) fn scan_binding(node: &str, pane: &str) -> SeatBinding {
    SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: pane.into(),
        session_id: format!("{pane}-session"),
    }
}

async fn delivery_registration_sequence_for_test(storage: &Storage, team: &str, id: &str) -> i64 {
    storage
        .read_run_events(&RunId(team.into()))
        .await
        .unwrap()
        .into_iter()
        .find(|row| row.entry.event_id == id)
        .unwrap()
        .sequence
}

#[tokio::test]
async fn sqlite_warm_delivery_order_sees_an_external_task_close() {
    let sqlite = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    warm_delivery_order_sees_an_external_task_close(sqlite.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_warm_delivery_order_sees_an_external_task_close() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    warm_delivery_order_sees_an_external_task_close(database.url()).await;
}

async fn warm_delivery_order_sees_an_external_task_close(url: &str) {
    use azami_formation::{DeliveryRecoveryOutcome, Report, ReportId, ReportKind};

    let scanner = scan_storage(url).await;
    let reserver = Storage::connect(url).await.unwrap();
    let external = Storage::connect(url).await.unwrap();
    let _reader = scanner.register_ledger_reader().await.unwrap();
    let binding = scan_binding("node", "shared-pane");
    for team in ["earlier", "later"] {
        seed(&scanner, team, &binding, false).await;
        seed_scan_task_with_id(
            &scanner,
            team,
            &binding,
            team,
            team,
            false,
            DeliveryDeferralReason::WorkerAtCapacity,
        )
        .await;
    }
    crate::test_fixtures::seed_enrolled_worker(&scanner, &binding.node_id, ORIGIN, &WORKER_DIGEST)
        .await
        .unwrap();

    async fn scan(storage: &Storage) -> Vec<DeliveryRecoveryCandidate> {
        storage
            .deferred_delivery_candidates("node", GENERATION, None, 0, &mut HashSet::new())
            .await
            .unwrap()
            .1
    }
    for storage in [&scanner, &reserver] {
        let page = scan(storage).await;
        let [earlier, later] = page.as_slice() else {
            panic!("expected both deliveries on the original page");
        };
        assert_eq!(earlier.delivery.0, "delivery:earlier");
        assert!(!earlier.waiting_for_earlier_work);
        assert_eq!(later.delivery.0, "delivery:later");
        assert!(later.waiting_for_earlier_work);
    }
    let (_, _, warm_rows) = super::member_discovery_tests::counted_rows(scan(&scanner)).await;
    assert_eq!(warm_rows, 0);
    let (stale_page, _, warm_rows) =
        super::member_discovery_tests::counted_rows(scan(&reserver)).await;
    assert_eq!(warm_rows, 0);
    let stale_offer = &stale_page[1];
    let recover = || {
        reserver.recover_deferred_delivery(
            stale_offer,
            DeliveryRecoveryOutcome::Ready,
            GENERATION,
            (ORIGIN, &WORKER_DIGEST),
            None,
            |_| Ok(()),
        )
    };
    assert!(
        recover().await.unwrap().0.is_none(),
        "the earlier Task holds the window"
    );

    let by = MemberId("member".into());
    let task = TaskId("task:earlier".into());
    let entry = |id: &str, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 2,
        source_at: None,
        actor: LedgerActor {
            member: Some(by.clone()),
            role: Some(RoleId("lead".into())),
            session_id: Some(binding.session_id.clone()),
            ..LedgerActor::default()
        },
        node_id: Some(binding.node_id.clone()),
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: RunId("earlier".into()),
            transition,
        },
    };
    external
        .append_bound_member_command(
            &entry(
                "earlier-result",
                RunTransition::RecordReport {
                    task: task.clone(),
                    report: Report {
                        id: ReportId("earlier-result".into()),
                        kind: ReportKind::Result,
                        by: by.clone(),
                    },
                },
            ),
            &binding,
        )
        .await
        .unwrap();
    external
        .append_task_close_with_admission(
            &entry(
                "close-earlier",
                RunTransition::CloseTask {
                    by: by.clone(),
                    task,
                },
            ),
            &binding,
            |_, _, _, _| Ok(()),
            None,
        )
        .await
        .unwrap();

    let after = scan(&scanner).await;
    let offers: Vec<_> = after
        .iter()
        .map(|offer| (offer.delivery.0.as_str(), offer.waiting_for_earlier_work))
        .collect();
    let reserved = recover().await.unwrap().0.is_some();
    assert_eq!(
        (offers.as_slice(), reserved),
        (&[("delivery:later", false)][..], true),
        "the scan and the writer's independent stale prefix must both see the closure"
    );
}

#[tokio::test]
async fn sqlite_warm_scan_retries_only_the_unreadable_team() {
    let sqlite = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    warm_scan_retries_only_the_unreadable_team(sqlite.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_warm_scan_retries_only_the_unreadable_team() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    warm_scan_retries_only_the_unreadable_team(database.url()).await;
}

async fn warm_scan_retries_only_the_unreadable_team(url: &str) {
    use super::member_discovery_tests::counted_rows;

    let storage = scan_storage(url).await;
    let external = Storage::connect(url).await.unwrap();
    let binding = scan_binding("node", "pane");
    for team in ["healthy", "unreadable"] {
        let binding = scan_binding("node", team);
        seed(&storage, team, &binding, false).await;
        seed_scan_task(&storage, team, &binding, team, false).await;
    }

    let mut skipped = HashSet::new();
    let (_, initial) = storage
        .deferred_delivery_candidates(&binding.node_id, GENERATION, None, 0, &mut skipped)
        .await
        .unwrap();
    assert_eq!(initial.len(), 2);
    assert!(skipped.is_empty());
    let (page, _, rows) = counted_rows(storage.deferred_delivery_candidates(
        &binding.node_id,
        GENERATION,
        None,
        0,
        &mut skipped,
    ))
    .await;
    assert_eq!(rows, 0, "both histories must be warm before the append");
    let (cursor, _) = page.unwrap();

    let mut tx = external.begin_ledger_write().await.unwrap();
    const INSERT: &str = "INSERT INTO azami_ledger_events
        (event_id, run_id, event_type, schema_version, occurred_at, transition)
        VALUES ('future-event', 'unreadable', 'message_recorded', 999, 2, '{\"message_recorded\":{\"by\":\"member\"}}')";
    let inserted = match tx.connection() {
        LedgerConnection::Sqlite(c) => sqlx::query(INSERT)
            .execute(c)
            .await
            .unwrap()
            .rows_affected(),
        LedgerConnection::Postgres(c) => sqlx::query(INSERT)
            .execute(c)
            .await
            .unwrap()
            .rows_affected(),
    };
    assert_eq!(inserted, 1);
    tx.finish(Ok(())).await.unwrap();

    for _ in 0..2 {
        let (page, statements, rows) = counted_rows(storage.deferred_delivery_candidates(
            &binding.node_id,
            GENERATION,
            None,
            0,
            &mut skipped,
        ))
        .await;
        let (next, offers) = page.unwrap();
        assert_eq!(
            next, cursor,
            "advance past the unreadable Team's registration"
        );
        assert_eq!(
            offers
                .iter()
                .map(|offer| offer.run.0.as_str())
                .collect::<Vec<_>>(),
            ["healthy"],
            "an unreadable suffix must suppress only its own Team"
        );
        assert_eq!(skipped, HashSet::from([RunId("unreadable".into())]));
        assert_eq!(
            (statements, rows),
            (2, 1),
            "each sweep tries the unreadable suffix again"
        );
    }
}

#[tokio::test]
async fn sqlite_delivery_scan_sweeps_replay_only_the_committed_suffix() {
    let sqlite = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    delivery_scan_sweeps_replay_only_the_committed_suffix(sqlite.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_delivery_scan_sweeps_replay_only_the_committed_suffix() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    delivery_scan_sweeps_replay_only_the_committed_suffix(database.url()).await;
}

async fn delivery_scan_sweeps_replay_only_the_committed_suffix(url: &str) {
    use super::member_discovery_tests::counted_rows;
    use azami_formation::{Report, ReportId, ReportKind};

    let storage = scan_storage(url).await;
    let mut observed = Vec::new();
    let mut expected = Vec::new();
    for (team, candidate) in [
        ("closed", None),
        ("open", Some("delivery:open")),
        ("successor", Some("delivery:successor")),
        ("cancellation", Some("delivery:cancel:cancellation")),
    ] {
        let binding = scan_binding(team, team);
        seed(&storage, team, &binding, false).await;
        if team == "successor" {
            seed_scan_successor(&storage, team, &binding, "root").await;
        } else {
            seed_scan_task(&storage, team, &binding, team, team == "cancellation").await;
        }
        if team == "closed" {
            let task = TaskId("task:closed".into());
            let by = MemberId("member".into());
            append_events(
                &storage,
                team,
                &binding,
                [
                    (
                        "report-closed".into(),
                        RunTransition::RecordReport {
                            task: task.clone(),
                            report: Report {
                                id: ReportId("report-closed".into()),
                                kind: ReportKind::Result,
                                by: by.clone(),
                            },
                        },
                    ),
                    ("close-task".into(), RunTransition::CloseTask { by, task }),
                ],
            )
            .await;
        }

        let initial = storage.read_run_events(&RunId(team.into())).await.unwrap();
        assert!(
            !Run::replay(
                &initial
                    .iter()
                    .map(|row| row.entry.event.clone())
                    .collect::<Vec<_>>()
            )
            .unwrap()
            .is_ended()
        );
        let mut reads = Vec::new();
        for pass in 0..4 {
            if pass == 2 {
                append_events(
                    &storage,
                    team,
                    &binding,
                    [(
                        format!("message-{team}"),
                        RunTransition::RecordMessage {
                            by: MemberId("member".into()),
                        },
                    )],
                )
                .await;
            }
            let ((first, end), statements, rows) = counted_rows(async {
                let mut skipped = HashSet::new();
                let mut after = 0;
                let mut pages = Vec::new();
                loop {
                    let (next, offers) = if team == "cancellation" {
                        let (next, offers) = storage
                            .cancellation_offer_candidates(team, GENERATION, after, &mut skipped)
                            .await
                            .unwrap();
                        (
                            next,
                            offers
                                .into_iter()
                                .map(|offer| offer.delivery.0)
                                .collect::<Vec<_>>(),
                        )
                    } else {
                        let (next, offers) = storage
                            .deferred_delivery_candidates(
                                team,
                                GENERATION,
                                None,
                                after,
                                &mut skipped,
                            )
                            .await
                            .unwrap();
                        (
                            next,
                            offers.into_iter().map(|offer| offer.delivery.0).collect(),
                        )
                    };
                    if next == 0 {
                        assert!(offers.is_empty());
                        break;
                    }
                    assert!(next > after);
                    pages.push((next, offers));
                    after = next;
                }
                assert!(skipped.is_empty());
                let [(cursor, offers)]: [(_, _); 1] = pages.try_into().unwrap();
                assert_eq!(
                    offers.iter().map(String::as_str).collect::<Vec<_>>(),
                    candidate.into_iter().collect::<Vec<_>>()
                );
                (cursor, after)
            })
            .await;
            let registration = match team {
                "closed" => "delivery:closed",
                _ => candidate.unwrap(),
            };
            let sequence = initial
                .iter()
                .find(|row| row.entry.event_id == registration)
                .unwrap()
                .sequence;
            assert_eq!((first, end), (sequence, sequence));
            assert_eq!(statements, 1, "one history query in the nonempty page");
            reads.push(rows);
        }
        observed.push((team, reads));
        expected.push((team, vec![initial.len(), 0, 1, 0]));
    }
    println!("decoded history rows by sweep: {observed:?}");
    assert_eq!(
        observed, expected,
        "warm sweeps replay only newly visible Events"
    );
}

#[tokio::test]
async fn delivery_after_ended_scan_pages_admits_once_and_keeps_late_receipt() {
    let deadline = scan_deadline();
    tokio::time::timeout_at(deadline, async {
        let sqlite = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let fixture = TerminalScanFixture::new(sqlite.url()).await;
        fixture.deliver_and_record_late_receipt().await;
    })
    .await
    .expect("delivery and receipt deadline");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_delivery_after_ended_scan_pages_admits_once_and_keeps_late_receipt() {
    tokio::time::timeout_at(scan_deadline(), async {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let fixture = TerminalScanFixture::new(database.url()).await;
        fixture.deliver_and_record_late_receipt().await;
    })
    .await
    .expect("delivery and receipt deadline");
}

fn scan_deadline() -> tokio::time::Instant {
    tokio::time::Instant::now() + std::time::Duration::from_secs(30)
}

struct TerminalScanPages {
    pending: DeliveryRecoveryCandidate,
    cancellation: CancellationOffer,
    delivery_cursor: i64,
}

struct TerminalScanFixture {
    storage: Storage,
    binding: SeatBinding,
    last_ended_delivery: i64,
    last_ended_cancellation: i64,
}

impl TerminalScanFixture {
    async fn new(url: &str) -> Self {
        let storage = Storage::connect(url).await.unwrap();
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "delivery-pane".into(),
            session_id: "delivery-session".into(),
        };
        let ended_binding = SeatBinding {
            pane_id: "ended-pane".into(),
            session_id: "ended-session".into(),
            ..binding.clone()
        };
        seed(&storage, ENDED_TEAM, &ended_binding, false).await;
        for index in 1..=PAGE_SIZE {
            let name = format!("ended-{index}");
            seed_scan_task(&storage, ENDED_TEAM, &ended_binding, &name, true).await;
        }
        append_events(
            &storage,
            ENDED_TEAM,
            &ended_binding,
            [("end-history".into(), RunTransition::End)],
        )
        .await;
        let history = storage
            .read_run_events(&RunId(ENDED_TEAM.into()))
            .await
            .unwrap();
        let last_registration = |event_id: &str| {
            history
                .iter()
                .find(|row| row.entry.event_id == event_id)
                .unwrap()
                .sequence
        };
        let last_ended_delivery = last_registration(&format!("delivery:ended-{PAGE_SIZE}"));
        let last_ended_cancellation =
            last_registration(&format!("delivery:cancel:ended-{PAGE_SIZE}"));

        seed(&storage, DELIVERY_TEAM, &binding, false).await;
        seed_scan_task(&storage, DELIVERY_TEAM, &binding, "pending", false).await;
        let cancellation_binding = SeatBinding {
            pane_id: "cancellation-pane".into(),
            session_id: "cancellation-session".into(),
            ..binding.clone()
        };
        seed(&storage, CANCELLATION_TEAM, &cancellation_binding, false).await;
        seed_scan_task(
            &storage,
            CANCELLATION_TEAM,
            &cancellation_binding,
            "pending-cancellation",
            true,
        )
        .await;
        Self {
            storage,
            binding,
            last_ended_delivery,
            last_ended_cancellation,
        }
    }

    async fn scan(&self) -> TerminalScanPages {
        let node = &self.binding.node_id;
        let mut skipped = HashSet::new();
        // The first pages contain only the ended Run. Their history reads
        // can be counted without including any replay of a live Run.
        let (delivery_cursor, entries) = self
            .storage
            .deferred_delivery_candidates(node, GENERATION, None, 0, &mut skipped)
            .await
            .unwrap();
        assert_eq!(delivery_cursor, self.last_ended_delivery);
        assert!(entries.is_empty());

        let (cancellation_cursor, entries) = self
            .storage
            .cancellation_offer_candidates(node, GENERATION, 0, &mut skipped)
            .await
            .unwrap();
        assert_eq!(cancellation_cursor, self.last_ended_cancellation);
        assert!(entries.is_empty());

        let (delivery_cursor, entries) = self
            .storage
            .deferred_delivery_candidates(node, GENERATION, None, delivery_cursor, &mut skipped)
            .await
            .unwrap();
        let [pending] = entries.try_into().unwrap();
        let pending: DeliveryRecoveryCandidate = pending;
        assert_eq!(pending.delivery.0, "delivery:pending");
        assert!(!pending.waiting_for_earlier_work);
        let (_, entries) = self
            .storage
            .cancellation_offer_candidates(node, GENERATION, cancellation_cursor, &mut skipped)
            .await
            .unwrap();
        let [cancellation] = entries.try_into().unwrap();
        let cancellation: CancellationOffer = cancellation;
        assert_eq!(
            cancellation.delivery.0,
            "delivery:cancel:pending-cancellation"
        );
        assert!(skipped.is_empty());
        TerminalScanPages {
            pending,
            cancellation,
            delivery_cursor,
        }
    }

    async fn deliver_and_record_late_receipt(&self) {
        use azami_formation::{
            DeliveryHookEvidence, DeliveryReceiptRecord, DeliveryReceiptSource,
            DeliveryReceiptStage, DeliveryRecoveryOutcome,
        };

        let storage = &self.storage;
        let node = &self.binding.node_id;
        let _reader = storage.register_ledger_reader().await.unwrap();
        crate::test_fixtures::seed_enrolled_worker(storage, node, ORIGIN, &WORKER_DIGEST)
            .await
            .unwrap();
        let pages = self.scan().await;
        let recover = || {
            storage.recover_deferred_delivery(
                &pages.pending,
                DeliveryRecoveryOutcome::Ready,
                GENERATION,
                (ORIGIN, &WORKER_DIGEST),
                None,
                |_| Ok(()),
            )
        };
        let (successor, _) = recover().await.unwrap();
        let delivery = successor.expect("recover the pending Delivery");
        let event = |id: &str, transition| NewLedgerEvent {
            event_id: id.into(),
            occurred_at: 1,
            source_at: None,
            node_id: Some(node.clone()),
            actor: LedgerActor::default(),
            command_id: Some(id.into()),
            causation_id: None,
            event: RunEvent {
                run: RunId(DELIVERY_TEAM.into()),
                transition,
            },
        };
        let bind = event(
            "bind-pending",
            RunTransition::BindDeliverySession {
                delivery: delivery.clone(),
                evidence: DeliveryBindEvidence::NativeHook {
                    session_id: self.binding.session_id.clone(),
                    native_session_id: Some("native-session".into()),
                    token_digest: [7; 32],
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
        let admit = async || {
            storage
                .append_delivery_input_with_credential(
                    &delivery,
                    node,
                    DeliveryInputBinding {
                        generation: GENERATION,
                        expected_session_id: &self.binding.session_id,
                        bind_event_id: &bind.event_id,
                    },
                    (60_000, 0),
                    None,
                    |_| Ok(()),
                )
                .await
                .map(|admission| admission.map(|admission| admission.event_id))
        };

        // The receiver can acknowledge input only after the next scan.
        let (input, received) = tokio::sync::oneshot::channel();
        let (release_receipt, scan_finished) = tokio::sync::oneshot::channel();
        let deliver = async {
            let admission = admit().await.unwrap().expect("admit the first input");
            input
                .send((admission, &pages.pending.task.summary))
                .unwrap();
            let mut skipped = HashSet::new();
            let (cursor, entries) = storage
                .deferred_delivery_candidates(
                    node,
                    GENERATION,
                    None,
                    pages.delivery_cursor,
                    &mut skipped,
                )
                .await
                .unwrap();
            assert!(
                cursor > pages.delivery_cursor,
                "scan the successor registration"
            );
            assert!(
                entries.is_empty(),
                "input in flight must not be offered again"
            );
            assert!(
                recover().await.unwrap().0.is_none(),
                "reject a stale candidate"
            );
            assert!(matches!(
                admit().await,
                Err(LedgerError::DeliveryTransition(
                    TransitionError::DeliveryInputAlreadyAdmitted
                ))
            ));
            assert!(
                storage
                    .reserve_cancellation_offer(
                        &pages.cancellation,
                        GENERATION,
                        (ORIGIN, &WORKER_DIGEST),
                        true,
                        || Ok(()),
                    )
                    .await
                    .unwrap(),
                "the pending cancellation remains offerable"
            );
            let run = RunId(DELIVERY_TEAM.into());
            let history = storage.read_run_events(&run).await.unwrap();
            let abandon_at = history
                .iter()
                .find_map(|row| match &row.entry.event.transition {
                    RunTransition::AdmitDeliveryInput { admission, .. } => {
                        Some(admission.abandon_after_ms)
                    }
                    _ => None,
                })
                .unwrap();
            // Seed the expired lease at its recorded boundary so the Run
            // can end before the hook responds without waiting on the clock.
            let mut tx = storage.begin_ledger_write().await.unwrap();
            let operator = SeatingActor::Operator {
                operator_id: "operator".into(),
            };
            for (id, transition) in [
                (
                    "abandon-pending",
                    RunTransition::AbandonDeliveryInput {
                        delivery: delivery.clone(),
                        reason: "No response before the admission expired".into(),
                        checked_at_ms: abandon_at,
                    },
                ),
                (
                    "cancel-pending",
                    RunTransition::CancelTask {
                        task: pages.pending.task.id.clone(),
                        reason: "Close the fixture Task before its receipt".into(),
                    },
                ),
                ("end-delivery-team", RunTransition::End),
            ] {
                let mut entry = event(id, transition);
                entry.occurred_at = abandon_at;
                append(tx.connection(), &entry, Some(&operator), None, None)
                    .await
                    .unwrap();
            }
            tx.finish(Ok(())).await.unwrap();
            release_receipt.send(abandon_at + 1).unwrap();
        };
        let receive = async {
            let (admission, body) = received.await.unwrap();
            assert_eq!(admission, format!("delivery-input:{}", delivery.0));
            assert_eq!(body, "Run the fixture Task");
            let occurred_at = scan_finished.await.unwrap();
            let mut receipt = event(
                "late-receipt",
                RunTransition::RecordDeliveryReceipt {
                    delivery: delivery.clone(),
                    receipt: DeliveryReceiptRecord {
                        event_id: "late-receipt".into(),
                        occurred_at,
                        source_at: None,
                        stage: DeliveryReceiptStage::TurnStarted,
                        source: DeliveryReceiptSource::AgentHook,
                        after_run_end: false,
                    },
                    hook_evidence: Some(DeliveryHookEvidence {
                        session_id: "native-session".into(),
                        token_digest: [7; 32],
                    }),
                    owned_evidence: None,
                },
            );
            receipt.occurred_at = occurred_at;
            for _ in 0..2 {
                storage
                    .append_worker_delivery_evidence_with_reference(
                        &receipt,
                        None,
                        None,
                        true,
                        (false, None, None),
                        || Ok(()),
                    )
                    .await
                    .unwrap();
            }
        };
        tokio::join!(deliver, receive);

        let history = storage
            .read_run_events(&RunId(DELIVERY_TEAM.into()))
            .await
            .unwrap();
        assert_eq!(
            history
                .iter()
                .filter(|row| matches!(
                    row.entry.event.transition,
                    RunTransition::AdmitDeliveryInput { .. }
                ))
                .count(),
            1
        );
        let events: Vec<_> = history.into_iter().map(|row| row.entry.event).collect();
        let projection = Run::replay(&events).unwrap();
        let [receipt] = projection.delivery_receipts(&delivery) else {
            panic!("expected one persisted Receipt");
        };
        assert!(receipt.after_run_end);
    }
}

async fn seed_scan_task(
    storage: &Storage,
    team: &str,
    binding: &SeatBinding,
    name: &str,
    cancelled: bool,
) {
    seed_scan_task_with_id(
        storage,
        team,
        binding,
        name,
        name,
        cancelled,
        DeliveryDeferralReason::WorkerUnavailable,
    )
    .await;
}

async fn seed_scan_task_with_id(
    storage: &Storage,
    team: &str,
    binding: &SeatBinding,
    name: &str,
    task_name: &str,
    cancelled: bool,
    reason: DeliveryDeferralReason,
) {
    let member = MemberId("member".into());
    let task = TaskId(format!("task:{task_name}"));
    let delivery = DeliveryId(format!("delivery:{name}"));
    let mut events = vec![
        (
            format!("issue-{name}"),
            RunTransition::IssueTask {
                by: member.clone(),
                task: Task {
                    id: task.clone(),
                    member: member.clone(),
                    summary: "Run the fixture Task".into(),
                    touching: vec![],
                    acceptance: vec!["Complete the fixture Task".into()],
                },
            },
        ),
        (
            delivery.0.clone(),
            RunTransition::RegisterDelivery {
                delivery: delivery.clone(),
                task: task.clone(),
                destination: binding.clone(),
            },
        ),
        (
            format!("defer-{name}"),
            RunTransition::DeferDelivery {
                delivery,
                generation: None,
                reason,
            },
        ),
    ];
    if cancelled {
        let notice = DeliveryId(format!("delivery:cancel:{name}"));
        events.extend([
            (
                format!("cancel-{name}"),
                RunTransition::CancelTask {
                    task: task.clone(),
                    reason: "Withdraw the fixture Task".into(),
                },
            ),
            (
                notice.0.clone(),
                RunTransition::RegisterCancellationNotice {
                    delivery: notice,
                    task,
                    member,
                    destination: Some(binding.clone()),
                },
            ),
        ]);
    }
    append_events(storage, team, binding, events).await;
}

pub(super) async fn append_events(
    storage: &Storage,
    team: &str,
    binding: &SeatBinding,
    entries: impl IntoIterator<Item = (String, RunTransition)>,
) {
    let mut transaction = storage.begin_ledger_write().await.unwrap();
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    for (event_id, transition) in entries {
        let provenance = requires_lifecycle_actor(&transition).then_some(&actor);
        append(
            transaction.connection(),
            &NewLedgerEvent {
                command_id: Some(event_id.clone()),
                node_id: Some(binding.node_id.clone()),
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
            provenance,
            None,
            None,
        )
        .await
        .unwrap();
    }
    transaction.finish(Ok(())).await.unwrap();
}

#[tokio::test]
#[ignore = "manual shared-window Task creation history measurement"]
async fn shared_window_task_creation_read_trial() {
    use super::member_discovery_tests::counted_rows;

    for peer_deferred in [false, true] {
        let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(fixture.url()).await.unwrap();
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let binding = SeatBinding {
            window_id: Some("shared-window".into()),
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        seed(&storage, "issuer", &binding, false).await;
        seed(&storage, "peer", &binding, false).await;
        let member = MemberId("member".into());
        let issue = |id: &str| RunTransition::IssueTask {
            by: member.clone(),
            task: Task {
                id: TaskId(id.into()),
                member: member.clone(),
                summary: "Measure Task creation in a shared window".into(),
                touching: vec![],
                acceptance: vec!["Record a Task".into()],
            },
        };
        let delivery = DeliveryId("delivery:peer-trial".into());
        let mut history: Vec<_> = (0..if peer_deferred { 1998 } else { 2000 })
            .map(|index| {
                let id = format!("peer-task-{index}");
                let task = issue(&id);
                (id, task)
            })
            .collect();
        if peer_deferred {
            history.extend([
                (
                    delivery.0.clone(),
                    RunTransition::RegisterDelivery {
                        delivery: delivery.clone(),
                        task: TaskId("peer-task-0".into()),
                        destination: binding.clone(),
                    },
                ),
                (
                    "peer-unavailable".into(),
                    RunTransition::DeferDelivery {
                        delivery,
                        generation: None,
                        reason: DeliveryDeferralReason::WorkerUnavailable,
                    },
                ),
            ]);
        }
        append_events(&storage, "peer", &binding, history).await;
        assert_eq!(
            storage
                .read_run_events(&RunId("peer".into()))
                .await
                .unwrap()
                .len(),
            2002
        );
        let entry = NewLedgerEvent {
            event_id: "issuer-trial".into(),
            occurred_at: 2,
            source_at: None,
            actor: LedgerActor {
                member: Some(member.clone()),
                role: Some(RoleId("lead".into())),
                session_id: Some(binding.session_id.clone()),
                ..LedgerActor::default()
            },
            node_id: Some(binding.node_id.clone()),
            command_id: Some("issuer-trial".into()),
            causation_id: None,
            event: RunEvent {
                run: RunId("issuer".into()),
                transition: issue("task:issuer-trial"),
            },
        };
        let started = std::time::Instant::now();
        let (result, reads, rows) = counted_rows(storage.append_task_fenced_delivery_ordered(
            &entry,
            &binding,
            crate::TaskOfferChecks::default(),
            |_, _| Ok(("generation".into(), true)),
        ))
        .await;
        let elapsed_ns = started.elapsed().as_nanos();
        let result = result.unwrap();
        assert!(
            result
                .projection
                .fenced_delivery_generation(&DeliveryId("delivery:issuer-trial".into()))
                .is_some()
        );
        println!(
            "shared_window_reads peer_deferral={peer_deferred} history_reads={reads} history_rows={rows} elapsed_ns={elapsed_ns}"
        );
    }
}

#[tokio::test]
async fn sqlite_subscription_recovery_reads_no_extra_history() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    subscription_recovery_reads_no_extra_history(database.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_subscription_recovery_reads_no_extra_history() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    subscription_recovery_reads_no_extra_history(database.url()).await;
}

async fn subscription_recovery_reads_no_extra_history(url: &str) {
    use super::member_discovery_tests::counted_rows;

    let storage = scan_storage(url).await;
    let _reader = storage.register_ledger_reader().await.unwrap();
    let binding = scan_binding("first-node", "first-pane");
    let run = "wait-without-reoffers";
    seed(&storage, run, &binding, false).await;
    let task = TaskId("task:waiting".into());
    let delivery = DeliveryId("delivery:waiting".into());
    append_events(
        &storage,
        run,
        &binding,
        [
            (
                "waiting-issue".into(),
                RunTransition::IssueTask {
                    by: MemberId("member".into()),
                    task: Task {
                        id: task.clone(),
                        member: MemberId("member".into()),
                        summary: "Wait for an observation".into(),
                        touching: vec![],
                        acceptance: vec!["Offer once".into()],
                    },
                },
            ),
            (
                delivery.0.clone(),
                RunTransition::RegisterDelivery {
                    delivery: delivery.clone(),
                    task,
                    destination: binding.clone(),
                },
            ),
            (
                "waiting-deferred".into(),
                RunTransition::DeferDelivery {
                    delivery: delivery.clone(),
                    generation: None,
                    reason: DeliveryDeferralReason::ObservationUnavailable,
                },
            ),
        ],
    )
    .await;
    let registration = storage
        .delivery_registration_sequence(&delivery)
        .await
        .unwrap()
        .unwrap();
    let combined_reader = Storage::connect(url).await.unwrap();
    let (after, after_reads, after_rows) = counted_rows(combined_reader.scan_delivery_recovery(
        &binding.node_id,
        "replacement",
        0,
        &mut HashSet::new(),
    ))
    .await;
    let after = after.unwrap();
    assert!(after.reoffers.is_empty());
    assert_eq!(after.initial_observation_positions, [registration - 1]);
    assert_eq!((after_reads, after_rows), (1, 5));
    eprintln!("Team history SELECTs: {after_reads}; rows: {after_rows}");

    // A deferral report looks up its page after committing. The warm history
    // supplies it: one identity check, and no event is replayed.
    let (target, reads, rows) =
        counted_rows(combined_reader.delivery_recovery_wake_target(&delivery)).await;
    assert_eq!(target.unwrap(), Some((registration, binding)));
    assert_eq!((reads, rows), (1, 0));
}
