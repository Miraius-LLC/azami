use super::*;
use azami_protocol::azami::v1::{
    ObservationSnapshot, ObservedPane, ObservedSession, OwnedLaunchObservation,
    OwnedLaunchProvider, ReportKind, ReportObservationsRequest, ReportObservationsRequestOwnedView,
    SubmitReportRequest, WorkerResources, WorkerService as _,
};
use futures_util::poll;

#[derive(Clone, Copy)]
enum Loss {
    Withdrawal,
    Replacement,
}

#[tokio::test]
async fn sqlite_owned_result_commit_and_loss_order() {
    let directory = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
        .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        .unwrap();
    contract(&format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("owned-result.sqlite").display()
    ))
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_owned_result_commit_and_loss_order() {
    let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    contract(&url).await;
}

async fn contract(url: &str) {
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    for (scenario, loss) in [
        ("withdraw", Loss::Withdrawal),
        ("replace", Loss::Replacement),
    ] {
        for (order, write_first, lose_ack) in [
            ("loss-first", false, false),
            ("write-first", true, false),
            ("lose-commit-response", true, true),
        ] {
            let scenario = format!("codex-{scenario}-{order}");
            verify_order(&storage, &scenario, loss, write_first, lose_ack).await;
        }
    }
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
            ])
            .map(str::to_owned)
            .collect(),
    );
}

async fn verify_order(
    storage: &Arc<Storage>,
    scenario: &str,
    loss: Loss,
    write_first: bool,
    lose_ack: bool,
) {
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
    let body = format!("Result recorded for {scenario}");
    let command_id = format!("{scenario}-result");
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
                summary: "Check the Result boundary".into(),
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
    );
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    let mut extensions = axum::http::Extensions::new();
    extensions.insert(super::super::super::RequestOrigin(NAMED_ORIGIN.into()));
    let ctx = RequestContext::new(headers).with_extensions(extensions);

    connect(&transport, &binding.node_id, GENERATION);
    let mut subscription = Some(
        transport
            .connections
            .subscribe(&binding.node_id, GENERATION)
            .unwrap(),
    );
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
        owned_actor: FormationEntryActor {
            team_id: team.0.clone(),
            member_id: "actor".into(),
            placement_event_id: placement.into(),
            ..Default::default()
        }
        .into(),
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
    let write = transport.execute_prepared_write(
        command(&command_id),
        &pending,
        &proof,
        NAMED_ORIGIN,
        &credential,
    );
    let invalidate = async {
        paused.await.unwrap();
        assert_eq!(gate.try_lock().is_err(), write_first);
        match loss {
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
                    snapshot(
                        GENERATION,
                        2,
                        vec![
                            observed_owner(&binding.pane_id, NEW_LAUNCH),
                            observed_coordinator(),
                        ],
                    ),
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
        assert_eq!(
            storage
                .fixture_result_body_and_range(&body, &command_id)
                .await
                .unwrap(),
            (1, Some((event.sequence, event.sequence))),
        );
    } else {
        let error = outcome.unwrap_err();
        assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
        assert_eq!(
            error.message.as_deref(),
            Some(LedgerError::SeatBindingChanged.code())
        );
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
                &credential
            )
            .await
            .is_err()
    );

    if matches!(loss, Loss::Withdrawal) {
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
