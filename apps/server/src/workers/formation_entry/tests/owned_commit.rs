use super::*;
use azami_protocol::azami::v1::{
    ExecuteFormationEntryRequestOwnedView, ObservationSnapshot, ObservedPane, ObservedSession,
    OwnedLaunchObservation, OwnedLaunchProvider, ReadInboxRequest, ReportKind,
    ReportObservationsRequest, ReportObservationsRequestOwnedView, SubmitReportRequest,
    WorkerResources, WorkerService as _,
};
use futures_util::{StreamExt as _, poll};

#[derive(Clone, Copy)]
enum Loss {
    Gap,
    Withdrawal,
    Replacement,
}

#[tokio::test]
async fn formation_rejection_releases_the_preparation_registry() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(Storage::connect(fixture.url()).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let (_, binding, _) = named_team_fixture_with_session(
        &storage,
        true,
        "current",
        "rejection",
        super::super::super::digest(NAMED_WORKER_TOKEN),
    )
    .await;
    let transport = Arc::new(WorkerTransport::new(
        storage,
        Duration::from_secs(60),
        azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    ));
    let ctx = fixture_context(NAMED_WORKER_TOKEN);
    connect(&transport, &binding.node_id, GENERATION);
    observe(
        &transport,
        &ctx,
        snapshot(
            GENERATION,
            1,
            vec![ObservedPane {
                pane_id: binding.pane_id.clone(),
                session: ObservedSession {
                    session_id: binding.session_id.clone(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
        ),
    )
    .await;

    let (proof, issuer, _in_flight) = {
        let now = Instant::now();
        let mut registry = transport.formation_preparations.lock().unwrap();
        let mut first = scope();
        first.request.team = Some("run:rejection-lead".into());
        first.request.route = Route::TaskWrite;
        let proof = registry.issue(first, now, Duration::from_secs(30)).unwrap();
        let in_flight = registry
            .start_delivery(proof.expose_secret(), now)
            .unwrap()
            .unwrap();
        (proof, registry.issuer.clone().unwrap(), in_flight)
    };
    let mut retry = ctx.clone();
    retry.extensions_mut().insert(Arc::clone(&transport));
    retry.headers_mut().insert(
        FORMATION_PREPARATION_HEADER,
        proof.expose_secret().parse().unwrap(),
    );
    let (finished, rejected) = tokio::sync::oneshot::channel();
    let runtime = tokio::runtime::Handle::current();
    let worker = Arc::clone(&transport);
    // A synchronous lock stall must not block the test runtime or its deadline.
    let attempt = std::thread::spawn(move || {
        runtime.block_on(async move {
            let request =
                ExecuteFormationEntryRequestOwnedView::from_owned(&ExecuteFormationEntryRequest {
                    command: Some(WireCommand::WriteTask(Box::default())),
                    ..Default::default()
                })
                .unwrap();
            let result = worker
                .execute_formation_entry(
                    retry,
                    ServiceRequest::from_parts(request.view(), request.bytes()),
                )
                .await;
            let Err(error) = result else {
                panic!("the in-flight proof was accepted twice");
            };
            finished.send(error).unwrap();
        });
    });
    let error = tokio::time::timeout(Duration::from_secs(2), rejected)
        .await
        .expect("Formation must return a rejection without retaining the preparation lock")
        .unwrap();
    attempt.join().unwrap();
    assert_eq!(error.code, connectrpc::ErrorCode::PermissionDenied);
    assert_eq!(
        error.response_headers().get(FORMATION_ISSUER_HEADER),
        Some(&issuer)
    );

    let intent = Intent::TaskList {
        cursor: None,
        open_only: true,
    };
    let prepared = tokio::time::timeout(
        Duration::from_secs(2),
        transport.prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: "run:rejection-review".into(),
                pane_id: binding.pane_id,
                session_id: binding.session_id,
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            },
        ),
    )
    .await
    .expect("another Team must still be able to prepare")
    .unwrap();
    assert!(prepared.headers.contains_key(FORMATION_PREPARATION_HEADER));
}

#[tokio::test]
async fn native_placement_read_does_not_reserve_proofs() {
    const TOKEN: &str = "native-placement-read";
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(Storage::connect(database.url()).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let (_, binding, _) = named_team_fixture_with_session(
        &storage,
        false,
        "opaque-native-session",
        "native-placement",
        super::super::super::digest(TOKEN),
    )
    .await;
    let transport = WorkerTransport::new(
        storage,
        Duration::from_secs(60),
        azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    );
    let ctx = fixture_context(TOKEN);
    connect(&transport, &binding.node_id, GENERATION);
    let pane = ObservedPane {
        pane_id: binding.pane_id.clone(),
        session: ObservedSession {
            session_id: binding.session_id.clone(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    observe(
        &transport,
        &ctx,
        snapshot(GENERATION, 1, vec![pane.clone()]),
    )
    .await;
    let version = azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION;
    let read = |version, team: &str| {
        transport.prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                version,
                route: i32::from(Route::TaskList as u8).into(),
                team_id: team.into(),
                pane_id: binding.pane_id.clone(),
                session_id: binding.session_id.clone(),
                payload_digest: Intent::TaskList {
                    cursor: None,
                    open_only: true,
                }
                .payload_digest()
                .to_vec(),
                ..Default::default()
            },
        )
    };
    let team = "run:native-placement-lead";
    for _ in 0..100 {
        let reply = read(version, team).await.unwrap();
        assert_eq!(reply.body.version, version);
        assert_eq!(reply.body.actors[0].member_id, "actor");
        assert!(!reply.headers.contains_key(FORMATION_PREPARATION_HEADER));
    }
    assert!(
        transport
            .formation_preparations
            .lock()
            .unwrap()
            .proofs
            .is_empty()
    );
    for _ in 0..100 {
        let reply = read(1, team).await.unwrap();
        assert!(reply.headers.contains_key(FORMATION_PREPARATION_HEADER));
    }
    assert_eq!(
        transport
            .formation_preparations
            .lock()
            .unwrap()
            .proofs
            .len(),
        100
    );
    assert!(
        read(version, "run:other-team")
            .await
            .unwrap()
            .body
            .actors
            .is_empty()
    );
    observe(
        &transport,
        &ctx,
        snapshot(
            GENERATION,
            2,
            vec![ObservedPane {
                session: Default::default(),
                ..pane
            }],
        ),
    )
    .await;
    assert_eq!(
        read(version, team).await.unwrap_err().code,
        connectrpc::ErrorCode::Unavailable
    );
    observe(&transport, &ctx, snapshot(GENERATION, 3, vec![])).await;
    assert!(read(version, team).await.unwrap().body.actors.is_empty());
}

#[tokio::test]
async fn member_add_accepts_owned_caller_after_delivery_capability_changes() {
    let scenario = "capability";
    use azami_protocol::{
        SeatingIntentVersion,
        azami::v1::{ApplySeatingPlanRequest, SeatAdd, SeatTarget},
    };

    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(Storage::connect(database.url()).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    {
        let OwnedTaskFixture {
            transport,
            ctx,
            binding,
            credential,
            subscription: _subscription,
            ..
        } = owned_task_fixture(&storage, scenario).await;
        let team = RunId(format!("run:{scenario}-lead"));
        let target = ObservedPane {
            pane_id: "candidate".into(),
            label: Some("candidate".into()),
            window_id: Some("claude-window".into()),
            session: ObservedSession {
                session_id: "claude-session".into(),
                agent_runtime_id: Some("claude-code".into()),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let caller = observed_owner(&binding.pane_id, OLD_LAUNCH);
        observe(
            &transport,
            &ctx,
            snapshot(GENERATION, 2, vec![caller.clone(), target.clone()]),
        )
        .await;
        let intent = serde_json::json!([
            SeatingIntentVersion::NewRoles as u8,
            "member-add",
            team.0,
            [{"role": "second", "label": "candidate"}]
        ])
        .to_string()
        .into_bytes();
        let route = Intent::MemberSeating(&intent);
        let prepared = transport
            .prepare_formation_scope(
                &ctx,
                PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(route.route() as u8).into(),
                    team_id: team.0.clone(),
                    pane_id: binding.pane_id.clone(),
                    session_id: binding.session_id.clone(),
                    owned_generation: GENERATION.into(),
                    payload_digest: route.payload_digest().to_vec(),
                    command_id: scenario.into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let proof = prepared.headers[FORMATION_PREPARATION_HEADER]
            .to_str()
            .unwrap();
        let pending = transport
            .formation_preparations
            .lock()
            .unwrap()
            .inspect(proof, Instant::now())
            .unwrap();
        let view = &prepared.body.seating_view;
        let target_row = view
            .panes
            .iter()
            .find(|row| row.pane.pane_id == "candidate")
            .unwrap();
        let mut refreshed_caller = caller;
        refreshed_caller
            .session
            .get_or_insert_default()
            .owned_launch
            .get_or_insert_default()
            .message_delivery_supported = true;
        // Prepare returned its proof before the Worker published the capability change.
        observe(
            &transport,
            &ctx,
            snapshot(GENERATION, 3, vec![refreshed_caller, target]),
        )
        .await;
        assert_eq!(
            transport
                .connections
                .picker_observations()
                .iter()
                .find(|row| row.pane.pane_id == "candidate")
                .unwrap()
                .binding_revision,
            target_row.binding_revision,
        );
        let current = transport.caller_observation(&binding).unwrap();
        assert_eq!(current, pending.observation, "{scenario}");
        let before = storage.read_run_events(&team).await.unwrap();
        let outcome = transport
            .execute_prepared_write(
                WireCommand::from(ApplySeatingPlanRequest {
                    run_id: team.0.clone(),
                    command_id: scenario.into(),
                    seating_plan_revision: view.seating.seating_plan_revision.clone(),
                    seating_intent: Some(intent),
                    changes: vec![azami_protocol::azami::v1::SeatingChange {
                        action: SeatAdd {
                            role_id: "second".into(),
                            member_id: "candidate-member".into(),
                            target: SeatTarget {
                                node_id: binding.node_id.clone(),
                                pane_id: target_row.pane.pane_id.clone(),
                                session_id: target_row.pane.session.session_id.clone(),
                                binding_revision: target_row.binding_revision.clone().unwrap(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                &pending,
                proof,
                NAMED_ORIGIN,
                &credential,
                &axum::http::Extensions::new(),
            )
            .await;
        let after = storage.read_run_events(&team).await.unwrap();
        assert!(
            outcome.is_ok(),
            "{scenario}: same owned caller and target; new_events={}; {outcome:?}",
            after.len() - before.len(),
        );
        assert_eq!(
            after[before.len()..]
                .iter()
                .filter(|row| matches!(
                    row.entry.event.transition,
                    azami_formation::RunTransition::SeatingPlanApplied { entries: 1 }
                ))
                .count(),
            1,
        );
    }
    drop(reader);
    azami_storage::test_fixtures::close_pool(&storage).await;
}

#[tokio::test]
async fn sqlite_owned_formation_entry_loss_boundaries() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    contract(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_owned_formation_entry_loss_boundaries() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    contract(&url).await;
}

#[tokio::test]
async fn sqlite_owned_member_observation_gap() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    owned_member_observation_gap(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_owned_member_observation_gap() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    owned_member_observation_gap(database.url()).await;
}

async fn owned_member_observation_gap(url: &str) {
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    Box::pin(verify_owned_observation_gap(&storage)).await;
    Box::pin(verify_order(
        &storage,
        "codex-gap-loss-first",
        Loss::Gap,
        false,
        false,
    ))
    .await;
    drop(reader);
    azami_storage::test_fixtures::close_pool(&storage).await;
}

#[tokio::test]
async fn sqlite_native_hook_requires_input_admission() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    native_hook_admission_contract(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_native_hook_requires_input_admission() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    native_hook_admission_contract(database.url()).await;
}

async fn native_hook_admission_contract(url: &str) {
    use azami_protocol::azami::v1::{
        DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage,
        RecordDeliveryReceiptRequest, RecordDeliveryReceiptRequestOwnedView,
    };

    const TOKEN: &str = "native-hook-admission-worker";
    const OTHER_NODE: &str = "different-node";
    const OTHER_TOKEN: &str = "different-worker-credential";
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let (lifecycle, binding, _) = named_team_fixture_with_session(
        &storage,
        true,
        "opaque-native-session",
        "native-hook-admission",
        super::super::super::digest(TOKEN),
    )
    .await;
    let team = RunId("run:native-hook-admission-review".into());
    let transport = WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(60),
        azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    );
    connect(&transport, &binding.node_id, "original-generation");
    let full = (
        "native-full-reference",
        "unregistered-native-token",
        true,
        false,
    );
    let cases = [
        RETIRED_DELIVERIES[0],
        RETIRED_DELIVERIES[1],
        full,
        ("native-unadmitted-short", "d476d1a4", false, true),
    ];
    seed_native_deliveries(&storage, &lifecycle, &team, &binding, &cases).await;
    connect(&transport, &binding.node_id, GENERATION);
    azami_storage::test_fixtures::seed_enrolled_worker(
        &storage,
        OTHER_NODE,
        NAMED_ORIGIN,
        &super::super::super::digest(OTHER_TOKEN),
    )
    .await
    .unwrap();
    connect(&transport, OTHER_NODE, GENERATION);

    let before = storage.read_run_events(&team).await.unwrap();
    for (reason, credential, thread, token, error_code) in [
        (
            "other-bind",
            TOKEN,
            "existing-thread",
            cases[1].1,
            connectrpc::ErrorCode::FailedPrecondition,
        ),
        (
            "other-thread",
            TOKEN,
            "different-thread",
            full.1,
            connectrpc::ErrorCode::FailedPrecondition,
        ),
        (
            "other-node",
            OTHER_TOKEN,
            "existing-thread",
            full.1,
            connectrpc::ErrorCode::NotFound,
        ),
    ] {
        let wire =
            RecordDeliveryReceiptRequestOwnedView::from_owned(&RecordDeliveryReceiptRequest {
                command_id: reason.into(),
                connection_generation: Some(GENERATION.into()),
                receipt: DeliveryReceipt {
                    delivery_id: format!("delivery:{}", full.0),
                    stage: ReceiptStage::TurnStarted.into(),
                    source: ReceiptSource::AgentHook.into(),
                    ..Default::default()
                }
                .into(),
                hook_evidence: DeliveryHookEvidence {
                    session_id: thread.into(),
                    token_digest: Sha256::digest(token).to_vec(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .unwrap();
        let Err(error) = transport
            .record_delivery_receipt(
                fixture_context(credential),
                ServiceRequest::from_parts(wire.view(), wire.bytes()),
            )
            .await
        else {
            panic!("accepted a Receipt with {reason}");
        };
        assert_eq!(error.code, error_code, "{reason}: {error:?}");
        assert_eq!(
            storage.read_run_events(&team).await.unwrap(),
            before,
            "{reason}"
        );
    }
    verify_native_receipts(&storage, &transport, &team, &fixture_context(TOKEN), &cases).await;
    azami_storage::test_fixtures::close_pool(&storage).await;
}

async fn contract(url: &str) {
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let old_reader = storage
        .register_pre_owned_delivery_reader_fixture()
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    verify_owned_delivery_receipt(
        &storage,
        OwnedDeliveryBoundary::WaitForRegistry(&old_reader),
    )
    .await;
    verify_owned_delivery_receipt(&storage, OwnedDeliveryBoundary::Receipt).await;
    verify_owned_delivery_receipt(&storage, OwnedDeliveryBoundary::Replacement).await;
    verify_owned_delivery_receipt(&storage, OwnedDeliveryBoundary::WaitForOwner).await;
    verify_saved_stock_placement(&storage).await;
    verify_owned_message_commit_order(&storage, false).await;
    verify_owned_message_commit_order(&storage, true).await;
    verify_owned_coordinator_authority(&storage).await;
    verify_owned_cli_prepare_rejects_reconnect(&storage).await;
    verify_stale_owned_close_records_no_notice(&storage).await;
    for (scenario, loss) in [
        ("withdraw", Loss::Withdrawal),
        ("replace", Loss::Replacement),
    ] {
        verify_task_list_release(&storage, &format!("codex-task-list-{scenario}"), loss).await;
        for (order, write_first, lose_ack) in [
            ("loss-first", false, false),
            ("write-first", true, false),
            ("lose-commit-response", true, true),
        ] {
            let scenario = format!("codex-{scenario}-{order}");
            verify_order(&storage, &scenario, loss, write_first, lose_ack).await;
        }
    }
    azami_storage::test_fixtures::close_pool(&storage).await;
}

async fn verify_owned_cli_prepare_rejects_reconnect(storage: &Arc<Storage>) {
    use azami_protocol::azami::v1::{
        PrepareTeamMessage, ReportObservationsRequest, prepare_team_message::Destination,
    };
    use azami_storage::test_fixtures::fixture_message_preparation_count;

    const SCENARIO: &str = "owned-cli-prepare-reconnect";
    const NODE: &str = "owned-cli-prepare-reconnect-filter";
    const REPLACEMENT: &str = "replacement-prepare-generation";
    let OwnedTaskFixture {
        transport,
        ctx,
        binding,
        team,
        subscription: _subscription,
        ..
    } = owned_task_fixture(storage, SCENARIO).await;
    assert_eq!(binding.node_id, NODE);
    let digest: [u8; 32] = Sha256::digest("Owned CLI Message during reconnect").into();
    let intent = Intent::MessageWrite(digest);
    let request = |generation: &str| PrepareFormationEntryRequest {
        version: 1,
        route: i32::from(intent.route() as u8).into(),
        team_id: team.0.clone(),
        pane_id: binding.pane_id.clone(),
        session_id: binding.session_id.clone(),
        owned_generation: generation.into(),
        payload_digest: intent.payload_digest().to_vec(),
        message_write: PrepareTeamMessage {
            destination: Some(Destination::OwnCoordinator(true)),
            body_sha256: digest.to_vec(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let rows = fixture_message_preparation_count(storage).await.unwrap();
    *transport.before_message_observation_recheck.lock().unwrap() = Some(|connections| {
        connections.connect(
            NODE,
            REPLACEMENT,
            WorkerResources::default(),
            vec![
                azami_protocol::WORKER_OBSERVATIONS_CAPABILITY.into(),
                azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY.into(),
            ],
        );
        let report: ReportObservationsRequest =
            snapshot(REPLACEMENT, 1, vec![observed_owner("current", OLD_LAUNCH)]);
        connections.report_observations(NODE, report).unwrap();
    });
    let refusal = transport
        .prepare_formation_scope(&ctx, request(GENERATION))
        .await
        .unwrap_err();
    assert_eq!(
        refusal.message.as_deref(),
        Some("formation_preparation_rejected")
    );
    assert!(
        transport
            .formation_preparations
            .lock()
            .unwrap()
            .proofs
            .is_empty()
    );
    assert_eq!(
        fixture_message_preparation_count(storage).await.unwrap(),
        rows
    );
    let fresh = transport
        .prepare_formation_scope(&ctx, request(REPLACEMENT))
        .await
        .unwrap();
    assert!(fresh.headers.contains_key(FORMATION_PREPARATION_HEADER));
}

async fn verify_owned_coordinator_authority(storage: &Arc<Storage>) {
    use azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION;

    let scenario = "owned-cli-close";
    let OwnedTaskFixture {
        transport,
        ctx,
        binding,
        credential,
        team,
        actor,
        subscription: _subscription,
        ..
    } = owned_task_fixture(storage, scenario).await;
    let lead_team = RunId(format!("run:{scenario}-lead"));
    let before_lead = storage.read_run_events(&lead_team).await.unwrap();
    let before_member = storage.read_run_events(&team).await.unwrap();
    let coordinator_event =
        azami_storage::placement_event_id(&before_lead, &MemberId("actor".into())).unwrap();
    let list = Intent::TaskList {
        cursor: None,
        open_only: true,
    };
    let read = PrepareFormationEntryRequest {
        version: OWNED_PLACEMENT_READ_VERSION,
        route: i32::from(list.route() as u8).into(),
        team_id: lead_team.0.clone(),
        pane_id: binding.pane_id.clone(),
        session_id: binding.session_id.clone(),
        owned_generation: GENERATION.into(),
        owned_actor: FormationEntryActor {
            team_id: lead_team.0.clone(),
            member_id: "actor".into(),
            placement_event_id: coordinator_event.into(),
            ..Default::default()
        }
        .into(),
        payload_digest: list.payload_digest().to_vec(),
        ..Default::default()
    };
    let placement = transport
        .prepare_formation_scope(&ctx, read.clone())
        .await
        .expect("a Message can resolve the live coordinator placement");
    let [coordinator] = placement.body.actors.as_slice() else {
        panic!("expected the same coordinator placement");
    };
    assert_eq!(coordinator.member_id, "actor");
    assert_eq!(coordinator.placement_event_id, coordinator_event);
    assert!(!placement.headers.contains_key(FORMATION_PREPARATION_HEADER));
    let discovered = transport
        .prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                team_id: String::new(),
                owned_actor: FormationEntryActor::default().into(),
                ..read.clone()
            },
        )
        .await
        .expect("tools select the Member seat without the coordinator seat");
    let [selected] = discovered.body.actors.as_slice() else {
        panic!("expected the Member placement");
    };
    assert_eq!(selected.team_id, actor.team_id);
    assert_eq!(selected.member_id, actor.member_id);
    assert_eq!(selected.placement_event_id, actor.placement_event_id);
    let refused = transport
        .prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                version: 1,
                owned_actor: coordinator.clone().into(),
                ..read
            },
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, connectrpc::ErrorCode::PermissionDenied);

    let request = PrepareFormationEntryRequest {
        version: 1,
        route: i32::from(Intent::TeamClose.route() as u8).into(),
        team_id: lead_team.0.clone(),
        pane_id: binding.pane_id.clone(),
        session_id: binding.session_id.clone(),
        owned_generation: GENERATION.into(),
        payload_digest: Intent::TeamClose.payload_digest().to_vec(),
        command_id: "owned-cli-close-attempt".into(),
        ..Default::default()
    };
    for invalid in [
        PrepareFormationEntryRequest {
            owned_generation: "previous-generation".into(),
            ..request.clone()
        },
        PrepareFormationEntryRequest {
            session_id: format!("owned:codex:{NEW_LAUNCH}"),
            ..request.clone()
        },
        PrepareFormationEntryRequest {
            team_id: team.0.clone(),
            owned_actor: actor.into(),
            ..request.clone()
        },
    ] {
        let refused = transport
            .prepare_formation_scope(&ctx, invalid)
            .await
            .unwrap_err();
        assert_eq!(
            refused.message.as_deref(),
            Some("formation_preparation_rejected")
        );
    }
    let prepared = transport
        .prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                team_id: team.0.clone(),
                ..request
            },
        )
        .await
        .unwrap();
    let proof = prepared.headers[FORMATION_PREPARATION_HEADER]
        .to_str()
        .unwrap();
    let entry = transport
        .formation_preparations
        .lock()
        .unwrap()
        .inspect(proof, Instant::now())
        .unwrap();
    let refused = transport
        .execute_prepared_write(
            WireCommand::from(azami_protocol::azami::v1::EndRunRequest {
                run_id: team.0.clone(),
                command_id: "owned-cli-close-attempt".into(),
                ..Default::default()
            }),
            &entry,
            proof,
            NAMED_ORIGIN,
            &credential,
            &axum::http::Extensions::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, connectrpc::ErrorCode::PermissionDenied);
    assert_eq!(
        storage.read_run_events(&lead_team).await.unwrap(),
        before_lead
    );
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before_member);
}

async fn verify_stale_owned_close_records_no_notice(storage: &Arc<Storage>) {
    use azami_storage::{MemberRebind, RebindAuthority, RebindDelivery};

    let scenario = "owned-cli-stale-close";
    let OwnedTaskFixture {
        transport,
        ctx,
        binding,
        credential,
        subscription: _subscription,
        ..
    } = owned_task_fixture(storage, scenario).await;
    let transport = transport
        .with_formation_notice_renderer(Some(|_, _| Some("The fixture Team is closing.".into())));
    let team = RunId(format!("run:{scenario}-lead"));
    let command = "owned-cli-stale-end";
    let prepared = transport
        .prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(Intent::TeamClose.route() as u8).into(),
                team_id: team.0.clone(),
                pane_id: binding.pane_id.clone(),
                session_id: binding.session_id.clone(),
                owned_generation: GENERATION.into(),
                payload_digest: Intent::TeamClose.payload_digest().to_vec(),
                command_id: command.into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let proof = prepared.headers[FORMATION_PREPARATION_HEADER]
        .to_str()
        .unwrap();
    let entry = transport
        .formation_preparations
        .lock()
        .unwrap()
        .inspect(proof, Instant::now())
        .unwrap();

    let coordinator = MemberId("actor".into());
    let replacement = SeatBinding {
        session_id: format!("owned:codex:{NEW_LAUNCH}"),
        ..binding.clone()
    };
    for (move_id, destination) in [
        ("owned-cli-close-move-away", &replacement),
        ("owned-cli-close-move-back", &binding),
    ] {
        let authority = RebindAuthority::EnrolledCoordinator {
            origin: NAMED_ORIGIN,
            digest: &credential,
        };
        let (_, placement) = storage
            .read_rebind_placement(&team, &authority, &coordinator)
            .await
            .unwrap();
        storage
            .rebind_member_with_delivery(
                MemberRebind {
                    run: &team,
                    member: &coordinator,
                    previous_placement: &placement,
                    destination,
                    binding_revision: "fixture-rebind",
                    command_id: move_id,
                    occurred_at: 3,
                },
                authority,
                RebindDelivery::OwnedManual,
                async |_, _| Ok(((), Ok(None))),
            )
            .await
            .unwrap();
    }
    let before = storage.read_run_events(&team).await.unwrap();
    let refused = transport
        .execute_prepared_write(
            WireCommand::from(azami_protocol::azami::v1::EndRunRequest {
                run_id: team.0.clone(),
                command_id: command.into(),
                closure_notice_language: Some("en".into()),
                ..Default::default()
            }),
            &entry,
            proof,
            NAMED_ORIGIN,
            &credential,
            &axum::http::Extensions::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        refused.message.as_deref(),
        Some("seat_binding_changed"),
        "the old placement proof must not End the Team"
    );
    let recipient = MemberId("assignee".into());
    assert_eq!(
        storage
            .formation_notice_status(&format!("team-close:advance:{command}"), &recipient)
            .await,
        "not_registered"
    );
    assert_eq!(
        storage.closing_notice_status(command, &recipient).await,
        "not_registered"
    );
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
}

async fn verify_owned_message_commit_order(storage: &Arc<Storage>, write_first: bool) {
    use azami_protocol::azami::v1::{
        PrepareTeamMessage, SubmitTeamMessage, prepare_team_message::Destination,
    };
    use azami_storage::test_fixtures::{direct_delivery_row_counts, fixture_message_body_count};

    let scenario = if write_first {
        "owned-message-write-first"
    } else {
        "owned-message-loss-first"
    };
    let OwnedTaskFixture {
        transport,
        ctx,
        binding,
        team,
        subscription: _subscription,
        ..
    } = owned_task_fixture(storage, scenario).await;
    assert!(!binding.pane_id.starts_with("tty:"));
    let body = format!("Message for {scenario}");
    let digest: [u8; 32] = Sha256::digest(body.as_bytes()).into();
    let intent = Intent::MessageWrite(digest);
    let preparation = transport
        .prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: team.0.clone(),
                pane_id: binding.pane_id.clone(),
                session_id: binding.session_id.clone(),
                owned_generation: GENERATION.into(),
                payload_digest: intent.payload_digest().to_vec(),
                message_write: PrepareTeamMessage {
                    destination: Some(Destination::OwnCoordinator(true)),
                    body_sha256: digest.to_vec(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let command_id = preparation.body.message_command_id.clone();
    let proof = preparation.headers[FORMATION_PREPARATION_HEADER]
        .to_str()
        .unwrap();
    let entry = transport
        .formation_preparations
        .lock()
        .unwrap()
        .inspect(proof, Instant::now())
        .unwrap();
    let before = direct_delivery_row_counts(storage).await.unwrap();
    let gate = transport.connections.authorization_gate(&binding.node_id);
    let (paused, resume) = if write_first {
        storage.pause_owned_commit_completion()
    } else {
        storage.pause_owned_result_before_gate()
    };
    let write = transport.execute_prepared_message(
        WireCommand::SubmitMessage(Box::new(SubmitTeamMessage {
            command_id: command_id.clone(),
            body: body.as_bytes().to_owned(),
            ..Default::default()
        })),
        &entry,
        proof,
        None,
    );
    let invalidate = async {
        paused.await.unwrap();
        assert_eq!(gate.try_lock().is_err(), write_first);
        let mut replacement = Box::pin(observe(
            &transport,
            &ctx,
            replacement_snapshot(&binding.pane_id),
        ));
        if write_first {
            assert!(poll!(replacement.as_mut()).is_pending());
            resume.send(()).unwrap();
            replacement.await;
        } else {
            replacement.await;
            resume.send(()).unwrap();
        }
    };
    let (outcome, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(write, invalidate)
    })
    .await
    .unwrap();
    assert_eq!(outcome.is_ok(), write_first);
    let expected = usize::from(write_first);
    assert_eq!(
        storage
            .read_run_events(&team)
            .await
            .unwrap()
            .iter()
            .filter(|event| event.entry.command_id.as_deref() == Some(&command_id))
            .count(),
        expected
    );
    let after = direct_delivery_row_counts(storage).await.unwrap();
    assert_eq!(after.0 - before.0, expected as i64);
    assert_eq!(
        fixture_message_body_count(storage, &body).await.unwrap(),
        expected as i64
    );
}

async fn verify_saved_stock_placement(storage: &Arc<Storage>) {
    const STOCK: &str = r#"["herdr:codex","codex","existing-thread"]"#;
    const TOKEN: &str = "stored-stock-codex-worker";
    let credential = super::super::super::digest(TOKEN);
    let (lifecycle, binding, _) =
        named_team_fixture_with_session(storage, true, STOCK, "stored-stock-codex", credential)
            .await;
    let transport = WorkerTransport::new(
        Arc::clone(storage),
        Duration::from_secs(60),
        azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    );
    let ctx = fixture_context(TOKEN);
    connect(&transport, &binding.node_id, GENERATION);
    let _subscription = transport
        .connections
        .subscribe(&binding.node_id, GENERATION)
        .unwrap();
    let stock = ObservedPane {
        pane_id: binding.pane_id.clone(),
        session: ObservedSession {
            session_id: STOCK.into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    observe(
        &transport,
        &ctx,
        snapshot(GENERATION, 1, vec![stock, observed_coordinator()]),
    )
    .await;
    let list = Intent::TaskList {
        open_only: true,
        cursor: None,
    };
    let team = RunId("run:stored-stock-codex-review".into());
    let before = storage.read_run_events(&team).await.unwrap();
    let prepare_stock = || {
        transport.prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(list.route() as u8).into(),
                team_id: team.0.clone(),
                pane_id: binding.pane_id.clone(),
                session_id: binding.session_id.clone(),
                payload_digest: list.payload_digest().to_vec(),
                ..Default::default()
            },
        )
    };
    assert!(
        prepare_stock().await.is_ok(),
        "a saved stock seat can still prepare"
    );
    let ordinary = SeatBinding {
        pane_id: "third".into(),
        session_id: "third".into(),
        ..binding.clone()
    };
    assert!(
        transport
            .formation_observation(&ordinary)
            .unwrap()
            .is_some()
    );
    observe(&transport, &ctx, replacement_snapshot(&binding.pane_id)).await;
    let replacement = SeatBinding {
        session_id: format!("owned:codex:{NEW_LAUNCH}"),
        ..binding.clone()
    };
    let (_, revision) = transport.connections.owned_revision(&replacement).unwrap();
    assert!(
        transport
            .connections
            .check_rebind(&binding, &replacement, &revision)
            .is_ok()
    );
    assert!(
        transport
            .connections
            .check_rebind(&replacement, &binding, &revision)
            .is_err()
    );
    assert!(matches!(
        transport.connections.reserve_task_offer(&replacement, None),
        Err(azami_formation::DeliveryDeferralReason::WorkerUnavailable),
    ));
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
    assert!(
        transport
            .connections
            .confirm_input_binding(&binding, GENERATION)
            .is_err()
    );
    assert!(
        transport
            .connections
            .confirm_input_binding(&replacement, GENERATION)
            .is_err()
    );
    let replacement = SeatBinding {
        pane_id: "owned-recovery".into(),
        ..replacement
    };
    observe(
        &transport,
        &ctx,
        snapshot(
            GENERATION,
            3,
            vec![
                ObservedPane {
                    pane_id: binding.pane_id.clone(),
                    ..Default::default()
                },
                {
                    let mut owner = observed_owner(&replacement.pane_id, NEW_LAUNCH);
                    owner
                        .session
                        .get_or_insert_default()
                        .owned_launch
                        .get_or_insert_default()
                        .task_delivery_supported = true;
                    owner
                },
                observed_coordinator(),
            ],
        ),
    )
    .await;

    seed_native_deliveries(storage, &lifecycle, &team, &binding, &RETIRED_DELIVERIES).await;
    // Reject an old-form Receipt without input admission even before the seat moves.
    verify_native_receipts(storage, &transport, &team, &ctx, &RETIRED_DELIVERIES[..1]).await;
    let coordinator = SeatBinding {
        pane_id: "third".into(),
        session_id: "third".into(),
        ..binding.clone()
    };
    let member = MemberId("actor".into());
    let scope = azami_storage::messages::MessageScope {
        team: &team,
        member: &MemberId("another".into()),
        binding: &coordinator,
        credential: (NAMED_ORIGIN, &credential),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let message_body = "Keep the original Message after manual recovery";
    let message = storage
        .prepare_message(
            scope,
            azami_formation::message::MessageRoute::OwnMember(member.clone()),
            Sha256::digest(message_body).into(),
        )
        .await
        .unwrap();
    let message = storage
        .submit_entry_message(scope, &message.command_id, message_body, || Ok(()))
        .await
        .unwrap();

    let prepare = async |intent: Intent<'_>, command: &str| {
        let prepared = transport
            .prepare_formation_scope(
                &ctx,
                PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: team.0.clone(),
                    pane_id: "third".into(),
                    session_id: "third".into(),
                    target_ids: vec!["actor".into()],
                    payload_digest: intent.payload_digest().to_vec(),
                    command_id: command.into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let proof = prepared.headers[FORMATION_PREPARATION_HEADER]
            .to_str()
            .unwrap()
            .to_owned();
        let entry = transport
            .formation_preparations
            .lock()
            .unwrap()
            .inspect(&proof, Instant::now())
            .unwrap();
        (entry, proof)
    };
    let read_owned_placement = || {
        transport.prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                version: azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION,
                route: i32::from(list.route() as u8).into(),
                team_id: team.0.clone(),
                pane_id: replacement.pane_id.clone(),
                session_id: replacement.session_id.clone(),
                payload_digest: list.payload_digest().to_vec(),
                owned_actor: FormationEntryActor {
                    team_id: team.0.clone(),
                    member_id: "actor".into(),
                    ..Default::default()
                }
                .into(),
                owned_generation: GENERATION.into(),
                ..Default::default()
            },
        )
    };
    let before_placement_read = storage.read_run_events(&team).await.unwrap();
    assert_eq!(
        read_owned_placement().await.unwrap_err().code,
        connectrpc::ErrorCode::PermissionDenied,
        "the observed owner is not seated yet"
    );
    assert_eq!(
        storage.read_run_events(&team).await.unwrap(),
        before_placement_read
    );
    let command_id = "recover-stored-stock-seat";
    let (entry, proof) = prepare(
        Intent::MemberRebind {
            member: "actor",
            target: &replacement.pane_id,
        },
        command_id,
    )
    .await;
    let before_recovery = storage.read_run_events(&team).await.unwrap();
    let reply = transport
        .execute_prepared_write(
            WireCommand::RebindMember(Box::new(azami_protocol::azami::v1::RebindMember {
                team_id: team.0.clone(),
                member_id: "actor".into(),
                target: replacement.pane_id.clone(),
                command_id: command_id.into(),
                ..Default::default()
            })),
            &entry,
            &proof,
            NAMED_ORIGIN,
            &credential,
            &axum::http::Extensions::new(),
        )
        .await
        .unwrap();
    let WireResult::MemberRebound(result) = reply else {
        panic!("expected a recovery result");
    };
    let [continued] = result.registered_deliveries.as_slice() else {
        panic!("only the proven unsubmitted Task can continue");
    };
    assert_eq!(continued.task_id, "task:retired-non-submission");
    assert_eq!(
        result.unsent_task_ids,
        ["task:retired-admitted", "task:retired-unadmitted"]
    );
    let after_recovery = storage.read_run_events(&team).await.unwrap();
    assert_eq!(&after_recovery[..before_recovery.len()], &before_recovery);
    let [rebound, successor] = &after_recovery[before_recovery.len()..] else {
        panic!("recovery must add the seat change and the proven unsubmitted successor");
    };
    assert!(matches!(&successor.entry.event.transition,
        azami_formation::RunTransition::RegisterReboundDelivery { delivery, predecessor, destination, before_admission: false }
            if delivery.0 == continued.delivery_id
                && predecessor.0 == "delivery:retired-non-submission"
                && destination == &replacement));
    assert!(matches!(
        rebound.entry.event.transition,
        azami_formation::RunTransition::MemberRebound { .. }
    ));
    let placement = read_owned_placement().await.unwrap();
    let [actor] = placement.body.actors.as_slice() else {
        panic!("the owned launch must now have its recovered Member");
    };
    assert_eq!(actor.member_id, "actor");
    assert_eq!(actor.placement_event_id, rebound.entry.event_id);
    let restored = lifecycle.load_run(&team).await.unwrap().unwrap();
    assert_eq!(
        restored.seat_binding(&MemberId("actor".into())),
        Some(&replacement)
    );
    let received = storage
        .read_message(
            azami_storage::messages::MessageScope {
                member: &member,
                binding: &replacement,
                ..scope
            },
            &message.receipt.id,
        )
        .await
        .unwrap();
    assert_eq!(received.receipt, message.receipt);
    assert_eq!(received.body.as_deref(), Some(message_body));
    verify_native_receipts(storage, &transport, &team, &ctx, &RETIRED_DELIVERIES[..2]).await;
}

const RETIRED_DELIVERIES: [(&str, &str, bool, bool); 3] = [
    ("retired-unadmitted", "d476d1a1", false, false),
    ("retired-admitted", "d476d1a2", true, true),
    ("retired-non-submission", "d476d1a3", true, true),
];

// These reservations and admissions model records left by the earlier matched
// deployment. The migration does not create a session or an admission for them.
async fn seed_native_deliveries(
    storage: &Storage,
    lifecycle: &RunLifecycle,
    team: &RunId,
    binding: &SeatBinding,
    cases: &[(&str, &str, bool, bool)],
) {
    use azami_application::DeliveryCommand;
    use azami_formation::{
        DeliveryDeferralReason, DeliveryHookEvidence, DeliveryId, DeliveryInputBinding,
        DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
        DeliveryNonSubmissionReport,
    };

    let coordinator = RunPrincipal::Member {
        placement_event: None,
        run: team.clone(),
        member: MemberId("another".into()),
        role: RoleId("lead".into()),
        binding: SeatBinding {
            pane_id: "third".into(),
            session_id: "third".into(),
            ..binding.clone()
        },
    };
    for &(command_id, reference, admit, register_reference) in cases {
        lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: team,
                    command_id,
                    occurred_at: 2,
                },
                &coordinator,
                Task {
                    id: TaskId(format!("task:{command_id}")),
                    member: MemberId("actor".into()),
                    summary: "Preserve evidence from the original deployment".into(),
                    touching: vec![],
                    acceptance: vec!["Check one receipt".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, _| Ok(("original-generation".into(), true)),
            )
            .await
            .unwrap();
        let delivery = DeliveryId(format!("delivery:{command_id}"));
        let evidence = DeliveryHookEvidence {
            session_id: binding.session_id.clone(),
            token_digest: Sha256::digest(reference).into(),
        };
        let bind = lifecycle
            .bind_delivery_session_with_credential(
                (&binding.node_id, None),
                &DeliveryCommand {
                    delivery: &delivery,
                    command_id: &format!("{command_id}-bind"),
                    occurred_at: 3,
                },
                azami_formation::DeliveryBindEvidence::native(
                    evidence,
                    Some("existing-thread".into()),
                ),
                register_reference,
                Some("original-generation"),
                || Ok(()),
            )
            .await
            .unwrap();
        if admit {
            let admission = storage
                .append_delivery_input_with_credential(
                    &delivery,
                    &binding.node_id,
                    DeliveryInputBinding {
                        generation: "original-generation",
                        expected_session_id: &binding.session_id,
                        bind_event_id: &bind,
                    },
                    (500, 500),
                    None,
                    {
                        let confirm = || Ok(());
                        move |_| confirm()
                    },
                )
                .await
                .map(|admission| admission.map(|admission| admission.event_id))
                .unwrap()
                .unwrap();
            if command_id == "retired-non-submission" {
                lifecycle
                    .defer_delivery_with_credential(
                        (&binding.node_id, None),
                        &DeliveryCommand {
                            delivery: &delivery,
                            command_id,
                            occurred_at: 4,
                        },
                        "original-generation",
                        DeliveryDeferralReason::NoEligibleNativeRoute,
                        (
                            Some(DeliveryNonSubmissionReport {
                                admission_event_id: Some(&admission),
                                details: DeliveryNonSubmission {
                                    route: DeliveryNativeRoute::SessionQueue,
                                    reason: DeliveryNonSubmissionReason::RejectedBeforeInput,
                                },
                            }),
                            None,
                        ),
                        || Ok(()),
                    )
                    .await
                    .map(|(event, _)| event)
                    .unwrap();
            }
        }
    }
}

async fn verify_native_receipts(
    storage: &Storage,
    transport: &WorkerTransport,
    team: &RunId,
    ctx: &RequestContext,
    cases: &[(&str, &str, bool, bool)],
) {
    use azami_formation::RunTransition;
    use azami_protocol::azami::v1::{
        DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage,
        RecordDeliveryReceiptRequest, RecordDeliveryReceiptRequestOwnedView,
    };

    for &(delivery, reference, admitted, registered) in cases {
        let before = storage.read_run_events(team).await.unwrap();
        let command_id = format!("{delivery}-receipt");
        let wire =
            RecordDeliveryReceiptRequestOwnedView::from_owned(&RecordDeliveryReceiptRequest {
                command_id: command_id.clone(),
                connection_generation: Some(GENERATION.into()),
                require_input_admission: admitted && registered,
                receipt: DeliveryReceipt {
                    delivery_id: if registered {
                        reference.into()
                    } else {
                        format!("delivery:{delivery}")
                    },
                    stage: ReceiptStage::TurnStarted.into(),
                    source: ReceiptSource::AgentHook.into(),
                    ..Default::default()
                }
                .into(),
                hook_evidence: DeliveryHookEvidence {
                    session_id: "existing-thread".into(),
                    token_digest: Sha256::digest(reference).to_vec(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .unwrap();
        let receipt = || {
            transport.record_delivery_receipt(
                ctx.clone(),
                ServiceRequest::from_parts(wire.view(), wire.bytes()),
            )
        };
        let result = receipt().await;
        if admitted {
            assert!(result.is_ok());
            let rows = storage.read_run_events(team).await.unwrap();
            assert_eq!(&rows[..before.len()], &before);
            let [event] = &rows[before.len()..] else {
                panic!("expected exactly one late Receipt");
            };
            assert_eq!(event.entry.command_id.as_deref(), Some(command_id.as_str()));
            assert!(matches!(
                &event.entry.event.transition,
                RunTransition::RecordDeliveryReceipt { delivery: id, .. }
                    if id.0 == format!("delivery:{delivery}")
            ));
            assert!(receipt().await.is_ok());
            assert_eq!(storage.read_run_events(team).await.unwrap(), rows);
        } else {
            let Err(error) = result else {
                panic!("accepted a Receipt without the original input admission");
            };
            assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
            assert_eq!(
                error.message.as_deref(),
                Some("delivery_receipt_evidence_invalid")
            );
            assert_eq!(storage.read_run_events(team).await.unwrap(), before);
        }
    }
}

fn fixture_context(token: &str) -> RequestContext {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    let mut extensions = axum::http::Extensions::new();
    extensions.insert(super::super::super::RequestOrigin(NAMED_ORIGIN.into()));
    RequestContext::new(headers).with_extensions(extensions)
}

const OLD_LAUNCH: &str = "0123456789abcdef0123456789abcdef";
const NEW_LAUNCH: &str = "fedcba9876543210fedcba9876543210";
const GENERATION: &str = "owned-result-generation";

fn observed_owner(pane: &str, launch: &str) -> ObservedPane {
    ObservedPane {
        pane_id: pane.into(),
        session: ObservedSession {
            session_id: format!("owned:codex:{launch}"),
            agent_runtime_id: Some("codex".into()),
            owned_launch: OwnedLaunchObservation {
                launch_id: launch.into(),
                provider: OwnedLaunchProvider::Codex.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn observed_coordinator() -> ObservedPane {
    ObservedPane {
        pane_id: "third".into(),
        session: ObservedSession {
            session_id: "third".into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn snapshot(
    generation: &str,
    sequence: u64,
    panes: Vec<ObservedPane>,
) -> ReportObservationsRequest {
    ReportObservationsRequest {
        connection_generation: generation.into(),
        sequence,
        report: Some(
            ObservationSnapshot {
                panes,
                ..Default::default()
            }
            .into(),
        ),
        ..Default::default()
    }
}

async fn observe(
    transport: &WorkerTransport,
    ctx: &RequestContext,
    update: ReportObservationsRequest,
) {
    let request = ReportObservationsRequestOwnedView::from_owned(&update).unwrap();
    transport
        .report_observations(
            ctx.clone(),
            ServiceRequest::from_parts(request.view(), request.bytes()),
        )
        .await
        .unwrap();
}

fn connect(transport: &WorkerTransport, node: &str, generation: &str) {
    transport.connections.connect(
        node,
        generation,
        WorkerResources::default(),
        azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_protocol::WORKER_OBSERVATIONS_CAPABILITY,
                azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY,
                azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY,
                azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
            ])
            .map(str::to_owned)
            .collect(),
    );
}

#[tokio::test]
async fn failed_begin_commit_discards_its_observation_before_retry() {
    let directory = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
        .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        .unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("failed-begin.sqlite").display()
    );
    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    verify_owned_delivery_receipt(&storage, OwnedDeliveryBoundary::FailedBeginCommit).await;
}

async fn verify_begin_commit_retry(
    storage: &Storage,
    transport: &WorkerTransport,
    ctx: &RequestContext,
    team: &RunId,
    delivery: &azami_formation::DeliveryId,
    begin: &azami_protocol::azami::v1::BeginDeliveryInputRequestOwnedView,
) {
    use azami_storage::test_fixtures::reject_delivery_input_commit;

    let before = storage.read_run_events(team).await.unwrap();
    let begin_input = || {
        transport.begin_delivery_input(
            ctx.clone(),
            ServiceRequest::from_parts(begin.view(), begin.bytes()),
        )
    };
    reject_delivery_input_commit(storage, true).await.unwrap();
    let (completed, resume) = storage.pause_owned_commit_completion();
    let sample_failed_begin = async {
        completed.await.unwrap();
        let observed = transport
            .connections
            .input_admission_observed_at(delivery)
            .expect("Begin records the observation before attempting COMMIT");
        resume.send(()).unwrap();
        observed
    };
    let (failed, failed_at) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(begin_input(), sample_failed_begin)
    })
    .await
    .unwrap();
    let error = failed
        .err()
        .expect("the deferred constraint must reject COMMIT");
    assert_eq!(error.code, connectrpc::ErrorCode::Unavailable);
    assert_eq!(storage.read_run_events(team).await.unwrap(), before);
    assert_eq!(
        transport.connections.input_admission_observed_at(delivery),
        None
    );

    reject_delivery_input_commit(storage, false).await.unwrap();
    let retry_started_at = tokio::time::Instant::now();
    begin_input().await.unwrap();
    let retried_at = transport
        .connections
        .input_admission_observed_at(delivery)
        .expect("the retry records a fresh observation");
    assert!(retry_started_at > failed_at);
    assert!(retried_at >= retry_started_at);
    let history = storage.read_run_events(team).await.unwrap();
    let entry = &history.last().unwrap().entry;
    let azami_formation::RunTransition::AdmitDeliveryInput {
        admission,
        delivery: recorded,
    } = &entry.event.transition
    else {
        panic!("the retried Begin must commit its admission");
    };
    assert_eq!(recorded, delivery);
    let elapsed = Duration::from_millis(
        u64::try_from(admission.abandon_after_ms - entry.occurred_at).unwrap(),
    );
    let check_lease = |now| {
        transport.connections.confirm_input_lease(
            delivery,
            entry.occurred_at,
            admission.abandon_after_ms,
            admission.abandon_after_ms,
            now,
        )
    };
    assert!(matches!(
        check_lease(failed_at + elapsed),
        Err(LedgerError::DeliveryTransition(
            azami_formation::TransitionError::DeliveryInputLeaseActive { .. }
        ))
    ));
    assert_eq!(check_lease(retried_at + elapsed), Ok(()));
}

const TASK_SUMMARY: &str = "The assigned Task staged for the owned Member";

#[derive(Clone, Copy)]
enum OwnedDeliveryBoundary<'a> {
    FailedBeginCommit,
    Receipt,
    Replacement,
    WaitForOwner,
    WaitForRegistry(&'a azami_storage::LedgerReaderLease),
}

async fn verify_owned_delivery_receipt(
    storage: &Arc<Storage>,
    boundary: OwnedDeliveryBoundary<'_>,
) {
    use azami_protocol::azami::v1 as wire;

    let scenario = match boundary {
        OwnedDeliveryBoundary::FailedBeginCommit => "owned-delivery-failed-begin",
        OwnedDeliveryBoundary::Receipt => "owned-delivery-receipt",
        OwnedDeliveryBoundary::Replacement => "owned-delivery-before-begin",
        OwnedDeliveryBoundary::WaitForOwner => "owned-delivery-wait-for-owner",
        OwnedDeliveryBoundary::WaitForRegistry(_) => "owned-delivery-wait-for-registry",
    };
    let waits_for_recovery = matches!(
        boundary,
        OwnedDeliveryBoundary::WaitForOwner | OwnedDeliveryBoundary::WaitForRegistry(_)
    );
    let token = format!("fixture-{scenario}");
    let credential = super::super::super::digest(&token);
    let (lifecycle, binding, _) = named_team_fixture_with_session(
        storage,
        true,
        &format!("owned:codex:{OLD_LAUNCH}"),
        scenario,
        credential,
    )
    .await;
    let team = RunId(format!("run:{scenario}-review"));
    let created = scenario;
    let delivery_id = format!("delivery:{created}");
    let transport = WorkerTransport::new(
        Arc::clone(storage),
        Duration::from_secs(60),
        azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    )
    .with_formation_entry_capacity(std::num::NonZeroUsize::new(1));
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    let mut extensions = axum::http::Extensions::new();
    extensions.insert(super::super::super::RequestOrigin(NAMED_ORIGIN.into()));
    let ctx = RequestContext::new(headers).with_extensions(extensions);
    connect(&transport, &binding.node_id, GENERATION);
    let mut subscription = transport
        .subscribe_node_deliveries(
            &binding.node_id,
            GENERATION,
            (NAMED_ORIGIN, credential),
            Duration::from_secs(5),
        )
        .unwrap();
    let mut owner = observed_owner(&binding.pane_id, OLD_LAUNCH);
    owner
        .session
        .get_or_insert_default()
        .owned_launch
        .get_or_insert_default()
        .task_delivery_supported = !matches!(boundary, OwnedDeliveryBoundary::WaitForOwner);
    observe(
        &transport,
        &ctx,
        snapshot(GENERATION, 1, vec![owner.clone()]),
    )
    .await;
    if !waits_for_recovery {
        assert!(
            transport
                .connections
                .refresh_owned_delivery_events(storage)
                .await
                .unwrap()
        );
    }
    if matches!(boundary, OwnedDeliveryBoundary::WaitForRegistry(_)) {
        assert!(
            !transport
                .connections
                .refresh_owned_delivery_events(storage)
                .await
                .unwrap()
        );
    }
    let created_task = lifecycle
        .create_task_with_fenced_delivery_ordered(
            &RunCommand {
                run: &team,
                command_id: created,
                occurred_at: 2,
            },
            &RunPrincipal::Member {
                placement_event: None,
                run: team.clone(),
                member: MemberId("another".into()),
                role: RoleId("lead".into()),
                binding: SeatBinding {
                    pane_id: "third".into(),
                    session_id: "third".into(),
                    ..binding.clone()
                },
            },
            Task {
                id: TaskId(format!("task:{created}")),
                member: MemberId("actor".into()),
                summary: TASK_SUMMARY.into(),
                touching: vec![],
                acceptance: vec!["Record the correlated turn start".into()],
            },
            azami_storage::TaskOfferChecks::default(),
            |destination, previous| {
                let reservation = transport
                    .connections
                    .reserve_task_offer(destination, previous)?;
                Ok((reservation.generation, true))
            },
        )
        .await
        .unwrap();
    if waits_for_recovery {
        let delivery = azami_formation::DeliveryId(delivery_id.clone());
        assert_eq!(
            created_task.projection.delivery_deferral_reason(&delivery),
            Some(azami_formation::DeliveryDeferralReason::WorkerUnavailable)
        );
        let clock = tokio::time::Instant::now();
        let deadline = clock + Duration::from_secs(5);
        *transport.connections.recovery_clock.lock().unwrap() = Some(clock);
        // Wait until recovery has scheduled the candidate and released its
        // read before advancing the fixed clock.
        transport
            .connections
            .wait_for_scheduled_recovery(&mut subscription, &delivery_id, Duration::from_secs(5))
            .await;
        if matches!(boundary, OwnedDeliveryBoundary::WaitForOwner) {
            owner
                .session
                .get_or_insert_default()
                .owned_launch
                .get_or_insert_default()
                .task_delivery_supported = true;
            observe(&transport, &ctx, snapshot(GENERATION, 2, vec![owner])).await;
        }
        if let OwnedDeliveryBoundary::WaitForRegistry(reader) = boundary {
            *transport.connections.recovery_clock.lock().unwrap() =
                Some(clock + Duration::from_secs(2));
            transport
                .connections
                .wake_delivery_recovery(&binding.node_id, Some(GENERATION));
            tokio::select! {
                biased;
                result = subscription.next() => panic!("offer before old reader retirement: {result:?}"),
                checked = tokio::time::timeout_at(deadline, transport.connections.recovery_due_scan_finished.notified()) => {
                    checked.expect("the first due scan must finish while the old reader is present");
                }
            }
            assert!(!storage.owned_delivery_events_active().await.unwrap());
            reader.retire().await.unwrap();
        }
        *transport.connections.recovery_clock.lock().unwrap() =
            Some(clock + Duration::from_secs(5));
        transport
            .connections
            .wake_delivery_recovery(&binding.node_id, Some(GENERATION));
        let check = tokio::time::timeout_at(deadline, subscription.next())
            .await
            .unwrap_or_else(|error| {
                panic!("{scenario}: no check after eligibility returned: {error}")
            })
            .unwrap()
            .unwrap();
        assert_eq!(
            check.action.as_known(),
            Some(wire::DeliveryAction::CheckRecovery)
        );
        assert_eq!(check.delivery_id, delivery_id);
        let ready = wire::ReportDeliveryRecoveryRequestOwnedView::from_owned(
            &wire::ReportDeliveryRecoveryRequest {
                connection_generation: GENERATION.into(),
                check_id: check.recovery_check_id,
                delivery_id,
                outcome: wire::DeliveryRecoveryOutcome::Ready.into(),
                ..Default::default()
            },
        )
        .unwrap();
        transport
            .report_delivery_recovery(ctx, ServiceRequest::from_parts(ready.view(), ready.bytes()))
            .await
            .unwrap();
        let offer = tokio::time::timeout(Duration::from_secs(5), subscription.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            offer.action.as_known(),
            Some(wire::DeliveryAction::FencedHandOff)
        );
        assert_eq!(offer.assignment_id, format!("task:{created}"));
        assert_eq!(offer.expected_session_id, binding.session_id);
        assert!(offer.owned_binding_revision.is_some());
        return;
    }
    let before_bind = storage.read_run_events(&team).await.unwrap();
    let old_receipt = wire::RecordDeliveryReceiptRequestOwnedView::from_owned(
        &wire::RecordDeliveryReceiptRequest {
            command_id: format!("{scenario}-native-received"),
            connection_generation: Some(GENERATION.into()),
            receipt: wire::DeliveryReceipt {
                delivery_id: delivery_id.clone(),
                stage: wire::ReceiptStage::Received.into(),
                source: wire::ReceiptSource::Worker.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        transport
            .record_delivery_receipt(
                ctx.clone(),
                ServiceRequest::from_parts(old_receipt.view(), old_receipt.bytes()),
            )
            .await
            .is_err()
    );
    let old_non_submission = wire::ReportDeliveryDeferralRequestOwnedView::from_owned(
        &wire::ReportDeliveryDeferralRequest {
            command_id: format!("{scenario}-native-deadline"),
            connection_generation: GENERATION.into(),
            delivery_id: delivery_id.clone(),
            reason: wire::DeliveryDeferralReason::NoEligibleNativeRoute.into(),
            non_submission: wire::DeliveryNonSubmission {
                route: wire::DeliveryNativeRoute::SessionSocket.into(),
                reason: wire::DeliveryNonSubmissionReason::DeadlineExpired.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        transport
            .report_delivery_deferral(
                ctx.clone(),
                ServiceRequest::from_parts(old_non_submission.view(), old_non_submission.bytes()),
            )
            .await
            .is_err()
    );
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before_bind);
    let revision = transport
        .connections
        .owned_task_offer_revision(&binding, GENERATION)
        .unwrap();
    let bind =
        wire::BindDeliverySessionRequestOwnedView::from_owned(&wire::BindDeliverySessionRequest {
            command_id: format!("{scenario}-bind"),
            delivery_id: delivery_id.clone(),
            session_id: binding.session_id.clone(),
            connection_generation: GENERATION.into(),
            owned_binding_revision: Some(revision),
            ..Default::default()
        })
        .unwrap();
    transport
        .bind_delivery_session(
            ctx.clone(),
            ServiceRequest::from_parts(bind.view(), bind.bytes()),
        )
        .await
        .unwrap();
    let bound = storage
        .read_run_events(&team)
        .await
        .unwrap()
        .last()
        .unwrap()
        .entry
        .event_id
        .clone();
    let begin =
        wire::BeginDeliveryInputRequestOwnedView::from_owned(&wire::BeginDeliveryInputRequest {
            delivery_id: delivery_id.clone(),
            expected_session_id: binding.session_id.clone(),
            connection_generation: GENERATION.into(),
            bind_event_id: bound.clone(),
            ..Default::default()
        })
        .unwrap();
    if matches!(boundary, OwnedDeliveryBoundary::FailedBeginCommit) {
        verify_begin_commit_retry(
            storage,
            &transport,
            &ctx,
            &team,
            &azami_formation::DeliveryId(delivery_id),
            &begin,
        )
        .await;
        return;
    }
    let list = Intent::TaskList {
        open_only: true,
        cursor: None,
    };
    let placement_request = |version, actor: FormationEntryActor| PrepareFormationEntryRequest {
        version,
        route: i32::from(list.route() as u8).into(),
        team_id: team.0.clone(),
        pane_id: binding.pane_id.clone(),
        session_id: binding.session_id.clone(),
        payload_digest: list.payload_digest().to_vec(),
        owned_actor: actor.into(),
        owned_generation: GENERATION.into(),
        ..Default::default()
    };
    let read_placement = async |actor| {
        let read = transport
            .prepare_formation_scope(
                &ctx,
                placement_request(
                    azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION,
                    actor,
                ),
            )
            .await
            .unwrap();
        assert!(!read.headers.contains_key(FORMATION_PREPARATION_HEADER));
        assert!(
            transport
                .formation_preparations
                .lock()
                .unwrap()
                .proofs
                .is_empty()
        );
        let [actor] = read.body.actors.as_slice() else {
            panic!("expected one owned placement")
        };
        actor.clone()
    };
    if matches!(boundary, OwnedDeliveryBoundary::Replacement) {
        let before = storage.read_run_events(&team).await.unwrap();
        let mut replacement = observed_owner(&binding.pane_id, NEW_LAUNCH);
        replacement
            .session
            .get_or_insert_default()
            .owned_launch
            .get_or_insert_default()
            .task_delivery_supported = true;
        observe(&transport, &ctx, snapshot(GENERATION, 2, vec![replacement])).await;
        let rejected = transport
            .begin_delivery_input(
                ctx.clone(),
                ServiceRequest::from_parts(begin.view(), begin.bytes()),
            )
            .await
            .err()
            .expect("the original launch cannot receive an admission after replacement");
        assert_eq!(
            rejected.message.as_deref(),
            Some("delivery_destination_changed")
        );
        assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
        return;
    }
    let pinned = azami_storage::test_fixtures::with_fixture_writer_lock(storage, async {
        tokio::time::timeout(
            Duration::from_secs(2),
            read_placement(FormationEntryActor {
                team_id: team.0.clone(),
                member_id: "actor".into(),
                ..Default::default()
            }),
        )
        .await
    })
    .await
    .unwrap()
    .expect("placement lookup must finish while the Ledger writer is held");
    let (committed, resume) = storage.pause_owned_commit_completion();
    let begin_input = transport.begin_delivery_input(
        ctx.clone(),
        ServiceRequest::from_parts(begin.view(), begin.bytes()),
    );
    let check_before_reply = async {
        committed.await.unwrap();
        let history = storage.read_run_events(&team).await.unwrap();
        let entry = &history.last().unwrap().entry;
        let azami_formation::RunTransition::AdmitDeliveryInput {
            delivery,
            admission,
        } = &entry.event.transition
        else {
            panic!("the paused Begin must already be visible in the Ledger");
        };
        let elapsed = Duration::from_millis(
            u64::try_from(admission.abandon_after_ms - entry.occurred_at).unwrap(),
        );
        // Query the lease as if the period elapsed while the reply was paused.
        // A missing registry observation would start a fresh wait right here.
        assert_eq!(
            transport.connections.confirm_input_lease(
                delivery,
                entry.occurred_at,
                admission.abandon_after_ms,
                admission.abandon_after_ms,
                tokio::time::Instant::now() + elapsed,
            ),
            Ok(())
        );
        resume.send(()).unwrap();
    };
    let (acknowledged, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(begin_input, check_before_reply)
    })
    .await
    .unwrap();
    acknowledged.unwrap();
    assert_eq!(read_placement(pinned.clone()).await, pinned);
    let prepared = transport
        .prepare_formation_scope(&ctx, placement_request(1, pinned))
        .await
        .unwrap();
    let proof = prepared.headers[FORMATION_PREPARATION_HEADER]
        .to_str()
        .unwrap();
    let pending = {
        let preparations = transport.formation_preparations.lock().unwrap();
        assert_eq!(preparations.proofs.len(), 1);
        preparations.inspect(proof, Instant::now()).unwrap()
    };
    let listed = transport
        .execute_prepared_read(
            WireCommand::ListTasks(Box::new(ReadInboxRequest {
                run_id: team.0.clone(),
                open_only: true,
                ..Default::default()
            })),
            pending,
            proof,
        )
        .await
        .unwrap();
    let Some(WireResult::TaskList(inboxes)) = listed.body.result else {
        panic!("expected Task list")
    };
    let [inbox] = inboxes.contexts.as_slice() else {
        panic!("expected the scoped Team")
    };
    assert!(
        inbox
            .entries
            .iter()
            .any(|entry| entry.assignment_id == format!("task:{created}"))
    );
    let before = storage.read_run_events(&team).await.unwrap();
    let admitted = before.last().unwrap();
    assert!(matches!(
        &admitted.entry.event.transition,
        azami_formation::RunTransition::AdmitDeliveryInput { .. }
    ));
    assert!(
        transport
            .begin_delivery_input(
                ctx.clone(),
                ServiceRequest::from_parts(begin.view(), begin.bytes()),
            )
            .await
            .is_err()
    );
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
    drop(subscription);
    let window = "owned-receipt-window";
    storage
        .remember_direct_window(
            &binding.node_id,
            &binding.pane_id,
            &binding.session_id,
            window,
        )
        .await
        .unwrap();
    let uploading = "new-receipt-generation";
    transport.connections.connect(
        &binding.node_id,
        uploading,
        WorkerResources::default(),
        azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_protocol::WORKER_OBSERVATIONS_CAPABILITY,
                azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY,
                azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY,
                azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY,
                azami_protocol::WORKER_OWNED_MESSAGE_CAPABILITY,
            ])
            .map(str::to_owned)
            .collect(),
    );
    let mut replacement = observed_owner(&binding.pane_id, NEW_LAUNCH);
    replacement.window_id = Some(window.into());
    let launch = replacement
        .session
        .get_or_insert_default()
        .owned_launch
        .get_or_insert_default();
    launch.task_delivery_supported = true;
    launch.message_delivery_supported = true;
    launch.ended_launch_id = Some(OLD_LAUNCH.into());
    observe(&transport, &ctx, snapshot(uploading, 1, vec![replacement])).await;
    let destination = SeatBinding {
        session_id: format!("owned:codex:{NEW_LAUNCH}"),
        ..binding.clone()
    };
    assert!(
        transport
            .connections
            .owned_rebind_delivery_ready(&destination)
    );
    let rebound = storage.read_run_events(&team).await.unwrap();
    assert_eq!(&rebound[..before.len()], &before);
    assert!(rebound[before.len()..].iter().any(|row| matches!(
        &row.entry.event.transition,
        azami_formation::RunTransition::MemberRebound { member, destination: actual, .. }
            if member.0 == "actor" && actual == &destination
    )));
    assert!(!rebound[before.len()..].iter().any(|row| matches!(
        &row.entry.event.transition,
        azami_formation::RunTransition::RegisterReboundDelivery { .. }
            | azami_formation::RunTransition::AdmitDeliveryInput { .. }
            | azami_formation::RunTransition::RecordDeliveryReceipt { .. }
    )));
    let before = rebound;
    let submit = async |request: &wire::RecordDeliveryReceiptRequest| {
        let request = wire::RecordDeliveryReceiptRequestOwnedView::from_owned(request).unwrap();
        transport
            .record_delivery_receipt(
                ctx.clone(),
                ServiceRequest::from_parts(request.view(), request.bytes()),
            )
            .await
            .map(|_| ())
    };
    let request = |source| wire::RecordDeliveryReceiptRequest {
        command_id: format!("owned-turn-started:{delivery_id}"),
        connection_generation: Some(uploading.into()),
        receipt: wire::DeliveryReceipt {
            delivery_id: delivery_id.clone(),
            stage: wire::ReceiptStage::TurnStarted.into(),
            source,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let hook = wire::RecordDeliveryReceiptRequest {
        hook_evidence: wire::DeliveryHookEvidence {
            session_id: "reused-thread".into(),
            token_digest: vec![42; 32],
            ..Default::default()
        }
        .into(),
        ..request(wire::ReceiptSource::AgentHook.into())
    };
    assert!(submit(&hook).await.is_err());
    let mut owned = wire::RecordDeliveryReceiptRequest {
        require_input_admission: true,
        owned_evidence: wire::OwnedDeliveryEvidence {
            session_id: binding.session_id.clone(),
            bind_event_id: bound,
            admission_event_id: admitted.entry.event_id.clone(),
            admission_generation: uploading.into(),
            turn_id: "owned-turn".into(),
            ..Default::default()
        }
        .into(),
        ..request(wire::ReceiptSource::OwnedProvider.into())
    };
    assert!(submit(&owned).await.is_err());
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
    owned
        .owned_evidence
        .get_or_insert_default()
        .admission_generation = GENERATION.into();
    submit(&owned).await.unwrap();
    let recorded = storage.read_run_events(&team).await.unwrap();
    let [receipt] = &recorded[before.len()..] else {
        panic!("expected one Receipt");
    };
    assert!(matches!(
        &receipt.entry.event.transition,
        azami_formation::RunTransition::RecordDeliveryReceipt { delivery, owned_evidence: Some(evidence), .. }
            if delivery.0 == delivery_id && evidence.admission_event_id == admitted.entry.event_id
    ));
    submit(&owned).await.unwrap();
    assert_eq!(storage.read_run_events(&team).await.unwrap(), recorded);
}

struct OwnedTaskFixture {
    transport: WorkerTransport,
    ctx: RequestContext,
    binding: SeatBinding,
    subscription: connectrpc::ServiceStream<azami_protocol::azami::v1::Delivery>,
    credential: [u8; 32],
    team: RunId,
    task: TaskId,
    actor: FormationEntryActor,
}

async fn owned_task_fixture(storage: &Arc<Storage>, scenario: &str) -> OwnedTaskFixture {
    let token = format!("fixture-{scenario}");
    let credential = super::super::super::digest(&token);
    let (lifecycle, binding, _) = named_team_fixture_with_session(
        storage,
        true,
        &format!("owned:codex:{OLD_LAUNCH}"),
        scenario,
        credential,
    )
    .await;
    let team = RunId(format!("run:{scenario}-review"));
    let task = TaskId(format!("task:{scenario}-assigned"));
    lifecycle
        .create_task(
            &RunCommand {
                run: &team,
                command_id: &format!("{scenario}-assigned"),
                occurred_at: 2,
            },
            &RunPrincipal::Member {
                placement_event: None,
                run: team.clone(),
                member: MemberId("another".into()),
                role: RoleId("lead".into()),
                binding: SeatBinding {
                    pane_id: "third".into(),
                    session_id: "third".into(),
                    ..binding.clone()
                },
            },
            Task {
                id: task.clone(),
                member: MemberId("actor".into()),
                summary: TASK_SUMMARY.into(),
                touching: vec![],
                acceptance: vec!["Confirm the original Command ID".into()],
            },
        )
        .await
        .unwrap();

    let transport = WorkerTransport::new(
        Arc::clone(storage),
        Duration::from_secs(60),
        azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    );
    let ctx = fixture_context(&token);

    connect(&transport, &binding.node_id, GENERATION);
    let subscription = transport
        .connections
        .subscribe(&binding.node_id, GENERATION)
        .unwrap();
    observe(
        &transport,
        &ctx,
        snapshot(
            GENERATION,
            1,
            vec![
                observed_owner(&binding.pane_id, OLD_LAUNCH),
                observed_coordinator(),
            ],
        ),
    )
    .await;

    let events = storage.read_run_events(&team).await.unwrap();
    let placement = azami_storage::placement_event_id(&events, &MemberId("actor".into())).unwrap();
    let actor = FormationEntryActor {
        team_id: team.0.clone(),
        member_id: "actor".into(),
        placement_event_id: placement.into(),
        ..Default::default()
    };
    OwnedTaskFixture {
        transport,
        ctx,
        binding,
        subscription,
        credential,
        team,
        task,
        actor,
    }
}

fn observation_gap() -> ReportObservationsRequest {
    use azami_protocol::azami::v1::{
        ObservationContinuityLost, ObservationContinuityReason, report_observations_request::Report,
    };
    ReportObservationsRequest {
        connection_generation: GENERATION.into(),
        sequence: 2,
        report: Some(Report::ContinuityLost(Box::new(
            ObservationContinuityLost {
                reason: ObservationContinuityReason::Gap.into(),
                ..Default::default()
            },
        ))),
        ..Default::default()
    }
}

async fn verify_owned_observation_gap(storage: &Arc<Storage>) {
    let fixture = owned_task_fixture(storage, "owned-observation-gap").await;
    let transport = &fixture.transport;
    let binding = &fixture.binding;
    let ctx = &fixture.ctx;
    let intent = Intent::TaskList {
        open_only: true,
        cursor: None,
    };
    let request = || PrepareFormationEntryRequest {
        version: 1,
        route: i32::from(intent.route() as u8).into(),
        team_id: fixture.team.0.clone(),
        pane_id: binding.pane_id.clone(),
        session_id: binding.session_id.clone(),
        owned_actor: fixture.actor.clone().into(),
        owned_generation: GENERATION.into(),
        payload_digest: intent.payload_digest().to_vec(),
        ..Default::default()
    };
    transport
        .prepare_formation_scope(ctx, request())
        .await
        .unwrap();
    let before = storage.read_run_events(&fixture.team).await.unwrap();

    observe(transport, ctx, observation_gap()).await;
    assert!(
        transport
            .connections
            .renew(&binding.node_id, GENERATION)
            .is_ok()
    );
    let failure = transport
        .entry_observation(Route::TaskList, binding)
        .unwrap_err();
    assert_eq!(
        failure.code,
        connectrpc::ErrorCode::Unavailable,
        "{failure:?}"
    );
    let failure = transport
        .prepare_formation_scope(ctx, request())
        .await
        .unwrap_err();
    assert_eq!(
        failure.code,
        connectrpc::ErrorCode::Unavailable,
        "{failure:?}"
    );

    observe(
        transport,
        ctx,
        snapshot(
            GENERATION,
            3,
            vec![observed_owner(&binding.pane_id, OLD_LAUNCH)],
        ),
    )
    .await;
    transport
        .prepare_formation_scope(ctx, request())
        .await
        .unwrap();

    observe(
        transport,
        ctx,
        snapshot(
            GENERATION,
            4,
            vec![observed_owner(&binding.pane_id, NEW_LAUNCH)],
        ),
    )
    .await;
    let wrong_owner = transport
        .entry_observation(Route::TaskList, binding)
        .unwrap_err();
    assert_eq!(wrong_owner.code, connectrpc::ErrorCode::PermissionDenied);
    assert_eq!(
        storage.read_run_events(&fixture.team).await.unwrap(),
        before
    );
}

async fn verify_task_list_release(storage: &Arc<Storage>, scenario: &str, loss: Loss) {
    let OwnedTaskFixture {
        transport,
        ctx,
        binding,
        subscription,
        team,
        task,
        actor,
        ..
    } = owned_task_fixture(storage, scenario).await;
    let mut subscription = Some(subscription);
    let intent = Intent::TaskList {
        open_only: true,
        cursor: None,
    };
    let prepared = transport
        .prepare_formation_scope(
            &ctx,
            PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: team.0.clone(),
                pane_id: binding.pane_id.clone(),
                session_id: binding.session_id.clone(),
                payload_digest: intent.payload_digest().to_vec(),
                owned_actor: actor.into(),
                owned_generation: GENERATION.into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let mut execute_ctx = ctx.clone();
    execute_ctx.headers_mut().insert(
        FORMATION_PREPARATION_HEADER,
        prepared.headers[FORMATION_PREPARATION_HEADER].clone(),
    );
    let request =
        ExecuteFormationEntryRequestOwnedView::from_owned(&ExecuteFormationEntryRequest {
            command: Some(WireCommand::ListTasks(Box::new(ReadInboxRequest {
                run_id: team.0,
                open_only: true,
                ..Default::default()
            }))),
            ..Default::default()
        })
        .unwrap();
    let (buffered, staged) = tokio::sync::oneshot::channel();
    let (release, resume) = tokio::sync::oneshot::channel();
    *transport.before_owned_task_list_release.lock().unwrap() = Some((buffered, resume));

    let execute = transport.execute_formation_entry(
        execute_ctx,
        ServiceRequest::from_parts(request.view(), request.bytes()),
    );
    let invalidate = async {
        let inboxes = staged.await.unwrap();
        let [inbox] = inboxes.contexts.as_slice() else {
            panic!("expected the prepared Team's inbox");
        };
        let [entry] = inbox.entries.as_slice() else {
            panic!("expected the assigned Task in the buffered response");
        };
        assert_eq!(entry.assignment_id, task.0);
        assert_eq!(entry.summary, TASK_SUMMARY);

        let gate = transport.connections.authorization_gate(&binding.node_id);
        assert!(gate.try_lock().is_ok());
        match loss {
            Loss::Gap => observe(&transport, &ctx, observation_gap()).await,
            Loss::Withdrawal => {
                drop(subscription.take());
                assert!(
                    transport
                        .connections
                        .renew(&binding.node_id, GENERATION)
                        .is_err()
                );
            }
            Loss::Replacement => {
                observe(&transport, &ctx, replacement_snapshot(&binding.pane_id)).await;
                let replacement = SeatBinding {
                    session_id: format!("owned:codex:{NEW_LAUNCH}"),
                    ..binding.clone()
                };
                assert!(transport.connections.owned_revision(&replacement).is_some());
            }
        }
        assert!(transport.connections.owned_revision(&binding).is_none());
        release.send(()).unwrap();
    };
    let execute = Box::pin(execute);
    let (outcome, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(execute, invalidate)
    })
    .await
    .unwrap();
    let Err(error) = outcome else {
        panic!("the Server released the buffered Task after launch loss");
    };
    let (code, message) = match loss {
        Loss::Replacement => (
            connectrpc::ErrorCode::PermissionDenied,
            "formation_preparation_rejected",
        ),
        _ => (
            connectrpc::ErrorCode::Unavailable,
            azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
        ),
    };
    assert_eq!(error.code, code);
    assert_eq!(error.message.as_deref(), Some(message));
    let body = error.to_json();
    let body = std::str::from_utf8(&body).unwrap();
    assert!(!body.contains(TASK_SUMMARY));
    assert!(!body.contains(&task.0));
}

fn replacement_snapshot(pane: &str) -> ReportObservationsRequest {
    snapshot(
        GENERATION,
        2,
        vec![observed_owner(pane, NEW_LAUNCH), observed_coordinator()],
    )
}

async fn verify_order(
    storage: &Arc<Storage>,
    scenario: &str,
    loss: Loss,
    write_first: bool,
    lose_ack: bool,
) {
    let OwnedTaskFixture {
        transport,
        ctx,
        binding,
        subscription,
        credential,
        team,
        task,
        actor,
    } = owned_task_fixture(storage, scenario).await;
    let mut subscription = Some(subscription);
    let events = storage.read_run_events(&team).await.unwrap();
    let body = format!("Result recorded for {scenario}");
    let command_id = format!("{scenario}-result");
    let intent = Intent::TaskWrite {
        task: Some(&task.0),
        kind: ReportKind::Result,
        body: body.as_bytes(),
    };
    let prepare = |id: &str| PrepareFormationEntryRequest {
        version: 1,
        route: i32::from(intent.route() as u8).into(),
        team_id: team.0.clone(),
        pane_id: binding.pane_id.clone(),
        session_id: binding.session_id.clone(),
        command_id: id.into(),
        target_ids: vec![task.0.clone()],
        payload_digest: intent.payload_digest().to_vec(),
        owned_actor: actor.clone().into(),
        owned_generation: GENERATION.into(),
        ..Default::default()
    };
    let command = |id: &str| {
        WireCommand::from(SubmitReportRequest {
            command_id: id.into(),
            assignment_id: task.0.clone(),
            kind: ReportKind::Result.into(),
            body: body.clone(),
            ..Default::default()
        })
    };
    let extract = |prepared: Response<PrepareFormationEntryResponse>| {
        let proof = prepared.headers[FORMATION_PREPARATION_HEADER]
            .to_str()
            .unwrap()
            .to_owned();
        let pending = transport
            .formation_preparations
            .lock()
            .unwrap()
            .inspect(&proof, Instant::now())
            .unwrap();
        (pending, proof)
    };
    let (pending, proof) = extract(
        transport
            .prepare_formation_scope(&ctx, prepare(&command_id))
            .await
            .unwrap(),
    );
    let later = format!("{scenario}-later");
    let (held, held_proof) = extract(
        transport
            .prepare_formation_scope(&ctx, prepare(&later))
            .await
            .unwrap(),
    );
    let gate = transport.connections.authorization_gate(&binding.node_id);
    if lose_ack {
        storage.lose_next_prepared_commit_acknowledgement();
    }
    let (paused, resume) = if write_first {
        storage.pause_owned_commit_completion()
    } else {
        storage.pause_owned_result_before_gate()
    };
    let extensions = axum::http::Extensions::new();
    let write = transport.execute_prepared_write(
        command(&command_id),
        &pending,
        &proof,
        NAMED_ORIGIN,
        &credential,
        &extensions,
    );
    let invalidate = async {
        paused.await.unwrap();
        assert_eq!(gate.try_lock().is_err(), write_first);
        match loss {
            Loss::Gap => {
                observe(&transport, &ctx, observation_gap()).await;
                resume.send(()).unwrap();
            }
            Loss::Withdrawal => {
                drop(subscription.take());
                assert!(
                    transport
                        .connections
                        .renew(&binding.node_id, GENERATION)
                        .is_err()
                );
                resume.send(()).unwrap();
            }
            Loss::Replacement => {
                let mut replacement = Box::pin(observe(
                    &transport,
                    &ctx,
                    replacement_snapshot(&binding.pane_id),
                ));
                if write_first {
                    assert!(poll!(replacement.as_mut()).is_pending());
                    resume.send(()).unwrap();
                    replacement.await;
                } else {
                    replacement.await;
                    resume.send(()).unwrap();
                }
            }
        }
    };
    let (outcome, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(write, invalidate)
    })
    .await
    .unwrap();

    let report_id = format!("report:{command_id}");
    let committed = storage.read_run_events(&team).await.unwrap();
    if write_first {
        if lose_ack {
            assert_eq!(
                outcome.unwrap_err().message.as_deref(),
                Some(LedgerError::CommitUnknown.code())
            );
        } else {
            let WireResult::WrittenTask(report) = outcome.unwrap() else {
                panic!("expected Result acknowledgement");
            };
            assert_eq!(report.report_id, report_id);
        }
        let [event] = &committed[events.len()..] else {
            panic!("exactly one committed Result")
        };
        assert_eq!(event.entry.command_id.as_deref(), Some(command_id.as_str()));
        let azami_formation::RunTransition::RecordReport {
            task: target,
            report,
        } = &event.entry.event.transition
        else {
            panic!("expected a Report Event");
        };
        assert_eq!(target, &task);
        assert_eq!(report.kind, azami_formation::ReportKind::Result);
        assert_eq!(report.id.0, report_id);
        assert_eq!(
            storage
                .fixture_report_body_at(&team, event.sequence)
                .await
                .unwrap()
                .as_deref(),
            Some(body.as_str()),
        );
        assert_eq!(
            storage
                .fixture_result_body_and_range(&body, &command_id)
                .await
                .unwrap(),
            (1, Some((event.sequence, event.sequence))),
        );
    } else {
        let error = outcome.unwrap_err();
        let (code, message) = match loss {
            Loss::Replacement => (
                connectrpc::ErrorCode::PermissionDenied,
                LedgerError::FormationPreparationRejected.code(),
            ),
            _ => (
                connectrpc::ErrorCode::Unavailable,
                azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
            ),
        };
        assert_eq!(error.code, code);
        assert_eq!(error.message.as_deref(), Some(message));
        assert_eq!(committed, events);
        assert_eq!(
            storage
                .fixture_result_body_and_range(&body, &command_id)
                .await
                .unwrap(),
            (0, None)
        );
    }
    assert!(
        transport
            .prepare_formation_scope(&ctx, prepare(&command_id))
            .await
            .is_err()
    );
    assert!(
        transport
            .execute_prepared_write(
                command(&later),
                &held,
                &held_proof,
                NAMED_ORIGIN,
                &credential,
                &axum::http::Extensions::new(),
            )
            .await
            .is_err()
    );

    if matches!(loss, Loss::Gap) {
        observe(
            &transport,
            &ctx,
            snapshot(GENERATION, 3, vec![observed_coordinator()]),
        )
        .await;
    } else if matches!(loss, Loss::Withdrawal) {
        connect(&transport, &binding.node_id, "coordinator-generation");
        observe(
            &transport,
            &ctx,
            snapshot("coordinator-generation", 1, vec![observed_coordinator()]),
        )
        .await;
    }
    let intent = Intent::TaskRead {
        task: Some(&task.0),
        after: 0,
        page_size: 0,
        latest: false,
    };
    let (coordinator, proof) = extract(
        transport
            .prepare_formation_scope(
                &ctx,
                PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: team.0.clone(),
                    pane_id: "third".into(),
                    session_id: "third".into(),
                    target_ids: vec![task.0.clone()],
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                },
            )
            .await
            .unwrap(),
    );
    let history = transport
        .execute_prepared_read(
            WireCommand::ReadTask(Box::new(ListAssignmentReportsRequest {
                run_id: team.0.clone(),
                assignment_id: task.0,
                ..Default::default()
            })),
            coordinator,
            &proof,
        )
        .await
        .unwrap();
    let Some(WireResult::TaskReports(page)) = history.body.result else {
        panic!("expected Task history")
    };
    if write_first {
        assert_eq!(page.reports.len(), 1);
        let report = page
            .reports
            .iter()
            .find(|report| report.report_id == report_id)
            .expect("Result identified by the original Command ID");
        assert_eq!(report.body.as_deref(), Some(body.as_str()));
    } else {
        assert!(page.reports.is_empty());
    }
    assert_eq!(storage.read_run_events(&team).await.unwrap(), committed);
    assert_eq!(
        storage
            .fixture_result_body_and_range(&body, &later)
            .await
            .unwrap(),
        (i64::from(write_first), None)
    );
}
