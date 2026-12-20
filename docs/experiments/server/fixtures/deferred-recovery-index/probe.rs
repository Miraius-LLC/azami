#[tokio::test]
#[ignore = "controlled recovery scan experiment"]
async fn measure_direct_recovery_scan() {
    use azami_application::{InitialSeating, RunCommand, SeatingCommand};
    use azami_formation::{
        DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
        DeliveryNonSubmissionReport, FormationDefinition, RoleId, RunStart, SeatBinding,
        SeatingActor, SeatingChange, Task, TaskId,
    };

    let node = "recovery-scan-node";
    let origin = "https://recovery-scan.example";
    let role = RoleId("lead".into());
    let member = MemberId("lead".into());
    let binding = SeatBinding {
        node_id: node.into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let definition = FormationDefinition::from_toml(
        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
    )
    .unwrap();
    let operator = SeatingActor::Operator {
        operator_id: "operator".into(),
    };

    let history = 3000;
    let resolved = std::env::var_os("AZAMI_SCAN_RESOLVED_DEFERRALS").is_some();
    let postgres = std::env::var_os("AZAMI_TEST_POSTGRES_SCAN_REPRO").is_some();
    {
        let setup_started = Instant::now();
        let dir = tempfile::tempdir().unwrap();
        let url = if postgres {
            azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_SCAN_REPRO").unwrap()
        } else {
            format!(
                "sqlite://{}?mode=rwc",
                dir.path().join("recovery.sqlite").display()
            )
        };
        let storage = Arc::new(Storage::connect(&url).await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let reader = storage.register_ledger_reader().await.unwrap();
        let reader_task = tokio::spawn(async move {
            let interval = reader.renewal_interval();
            let mut ticks = tokio::time::interval_at(Instant::now() + interval, interval);
            loop {
                ticks.tick().await;
                reader.renew().await.unwrap();
            }
        });
        let make_transport = || {
            WorkerTransport::new(
                Arc::clone(&storage),
                Duration::from_secs(30),
                ServerCredentialLifetimes::resolve(None).unwrap(),
            )
        };
        let credential = digest("recovery-scan-worker-fixture");
        azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &credential)
            .await
            .unwrap();

        let prepare = make_transport();
        let target_run = RunId("recovery-scan-target".into());
        let target_delivery = DeliveryId("delivery:scan-target".into());
        let generation = "fixture";
        let start_run = async |run: &RunId| {
            prepare
                .lifecycle
                .start_with_seating(
                    &SeatingCommand {
                        run,
                        command_id: &format!("start-{}", run.0),
                        occurred_at: 1,
                        actor: &operator,
                    },
                    InitialSeating {
                        start: RunStart {
                            definition: definition.clone(),
                            definition_digest: "fixture".into(),
                            azami_version: "0.0.2".into(),
                            policy_version: "1".into(),
                            enrolled_create: None,
                        },
                        operator_id: "operator".into(),
                        communication_tag: None,
                        source_run: None,
                        seats: vec![SeatingChange::Add {
                            role: role.clone(),
                            member: member.clone(),
                            binding: binding.clone(),
                        }],
                    },
                    |_| true,
                )
                .await
                .unwrap();
        };
        let issue = async |run: &RunId, command: &str| {
            prepare
                .lifecycle
                .create_task_with_fenced_delivery(
                    &RunCommand {
                        run,
                        command_id: command,
                        occurred_at: 2,
                    },
                    &RunPrincipal::Member {
                        placement_event: None,
                        run: run.clone(),
                        member: member.clone(),
                        role: role.clone(),
                        binding: binding.clone(),
                    },
                    Task {
                        id: TaskId(format!("task:{command}")),
                        member: member.clone(),
                        summary: "Synthetic Task".into(),
                        touching: vec![],
                        acceptance: vec!["Delivered once".into()],
                    },
                    |_, _| Ok((generation.into(), true)),
                )
                .await
                .unwrap();
        };
        for first in (0..history).step_by(32) {
            let run = RunId(format!("recovery-scan-history-{first}"));
            start_run(&run).await;
            for index in first..(first + 32).min(history) {
                let command = format!("scan-history-{index}");
                issue(&run, &command).await;
                let delivery = DeliveryId(format!("delivery:{command}"));
                if resolved {
                    prepare
                        .lifecycle
                        .defer_delivery(
                            node,
                            &DeliveryCommand {
                                delivery: &delivery,
                                command_id: &format!("defer-{index}"),
                                occurred_at: 3,
                            },
                            generation,
                            DeliveryDeferralReason::WorkerAtCapacity,
                            None,
                        )
                        .await
                        .unwrap();
                    prepare
                        .lifecycle
                        .cancel_task(
                            &RunCommand {
                                run: &run,
                                command_id: &format!("cancel-{index}"),
                                occurred_at: 4,
                            },
                            &RunPrincipal::deployment_operator(),
                            TaskId(format!("task:{command}")),
                            "Resolve the synthetic deferral".into(),
                        )
                        .await
                        .unwrap();
                } else {
                    prepare
                        .lifecycle
                        .record_delivery_receipt(
                            node,
                            &DeliveryCommand {
                                delivery: &delivery,
                                command_id: &format!("receipt-{index}"),
                                occurred_at: 3,
                            },
                            None,
                            DeliveryReceiptEvidence::PaneHandoff,
                        )
                        .await
                        .unwrap();
                }
            }
            if resolved {
                prepare
                    .lifecycle
                    .end(
                        &RunCommand {
                            run: &run,
                            command_id: &format!("end-{first}"),
                            occurred_at: 5,
                        },
                        &RunPrincipal::deployment_operator(),
                    )
                    .await
                    .unwrap();
            }
        }
        start_run(&target_run).await;
        issue(&target_run, "scan-target").await;
        let bind = prepare
            .lifecycle
            .bind_delivery_session_with_credential(
                (node, Some((origin, &credential))),
                &DeliveryCommand {
                    delivery: &target_delivery,
                    command_id: "scan-target-bind",
                    occurred_at: 4,
                },
                DeliveryBindEvidence::native(
                    DeliveryHookEvidence {
                        session_id: "session".into(),
                        token_digest: [8; 32],
                    },
                    Some("native".into()),
                ),
                false,
                Some(generation),
                || Ok(()),
            )
            .await
            .unwrap();
        let admission = storage
            .append_delivery_input_with_credential(
                &target_delivery,
                node,
                DeliveryInputBinding {
                    generation,
                    expected_session_id: "session",
                    bind_event_id: &bind,
                },
                (5_000, 1_000),
                Some((origin, &credential)),
                |_| Ok(()),
            )
            .await
            .unwrap()
            .unwrap();
        prepare
            .lifecycle
            .defer_delivery(
                node,
                &DeliveryCommand {
                    delivery: &target_delivery,
                    command_id: "scan-target-defer",
                    occurred_at: 5,
                },
                generation,
                DeliveryDeferralReason::NoEligibleNativeRoute,
                Some(DeliveryNonSubmissionReport {
                    admission_event_id: Some(&admission.event_id),
                    details: DeliveryNonSubmission {
                        route: DeliveryNativeRoute::SessionQueue,
                        reason: DeliveryNonSubmissionReason::DeadlineExpired,
                    },
                }),
            )
            .await
            .unwrap();
        let status = prepare
            .lifecycle
            .read_status(&RunPrincipal::deployment_operator(), &target_run)
            .await
            .unwrap();
        let [summary] = status.delivery_recovery.as_slice() else {
            panic!("expected one target recovery summary");
        };
        assert_eq!(summary.proof_kind, "confirmed_non_submission");
        assert_eq!(summary.reason_code, "checking_native_route");
        assert_eq!(summary.attempt_count, 1);
        let fixture_event_count = storage.read_run_events(&target_run).await.unwrap().len();
        println!(
            "fixture postgres={postgres} resolved={resolved} history={history} setup_ms={}",
            setup_started.elapsed().as_millis()
        );

        for (sample, intervals) in [[2, 15], [15, 2]].into_iter().enumerate() {
            for reconnect_seconds in intervals {
                let transport = make_transport();
                let started = Instant::now();
                let generations = if reconnect_seconds == 2 { 3 } else { 2 };
                let generation_duration = Duration::from_secs(reconnect_seconds);
                let mut observed = None;
                let mut opened = 0;
                let mut snapshot_ms = 0;
                for number in 0..generations {
                    let generation = format!("generation-{number}");
                    opened += 1;
                    let connected = Instant::now();
                    transport.connections.connect(
                        node,
                        &generation,
                        WorkerResources::default(),
                        azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
                            .into_iter()
                            .chain([
                                WORKER_OBSERVATIONS_CAPABILITY,
                                azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
                            ])
                            .map(str::to_owned)
                            .collect(),
                    );
                    let mut stream = transport
                        .subscribe_node_deliveries(
                            node,
                            &generation,
                            (origin, credential),
                            Duration::from_secs(5),
                        )
                        .unwrap();
                    transport
                        .connections
                        .report_observations(
                            node,
                            ReportObservationsRequest {
                                connection_generation: generation.clone(),
                                sequence: 1,
                                report: Some(report_observations_request::Report::Snapshot(
                                    Box::new(azami_protocol::azami::v1::ObservationSnapshot {
                                        panes: vec![ObservedPane {
                                            pane_id: "pane".into(),
                                            session: ObservedSession {
                                                session_id: "session".into(),
                                                ..Default::default()
                                            }
                                            .into(),
                                            ..Default::default()
                                        }],
                                        ..Default::default()
                                    }),
                                )),
                                ..Default::default()
                            },
                        )
                        .unwrap();
                    let poll_started = Instant::now();
                    snapshot_ms = poll_started.duration_since(connected).as_millis();
                    let until = poll_started + generation_duration;
                    let mut inspect = tokio::time::interval(Duration::from_millis(10));
                    let mut renew = tokio::time::interval(Duration::from_secs(5));
                    let next = stream.next();
                    tokio::pin!(next);
                    loop {
                        tokio::select! {
                            biased;
                            result = &mut next => {
                                let offer = result
                                    .expect("subscription closed before discovery")
                                    .expect("subscription failed before discovery");
                                assert_eq!(offer.delivery_id, target_delivery.0);
                                assert_eq!(
                                    offer.action,
                                    azami_protocol::azami::v1::DeliveryAction::CheckRecovery
                                );
                                assert!(
                                    transport.connections.recovery_next_retry(&target_delivery.0).is_some(),
                                    "the schedule must exist before the read-only check"
                                );
                                observed = Some(poll_started.elapsed().as_millis());
                                break;
                            }
                            _ = tokio::time::sleep_until(until) => break,
                            _ = renew.tick() => transport.connections.renew(node, &generation).unwrap(),
                            _ = inspect.tick() => {
                                if transport.connections.recovery_next_retry(&target_delivery.0).is_some() {
                                    observed = Some(poll_started.elapsed().as_millis());
                                    break;
                                }
                            }
                        }
                    }
                    transport.connections.request_disconnect(node, &generation);
                    if observed.is_some() {
                        break;
                    }
                }
                assert_eq!(
                    storage.read_run_events(&target_run).await.unwrap().len(),
                    fixture_event_count,
                    "read-only discovery must not add a target event"
                );
                println!(
                    "sample postgres={postgres} resolved={resolved} history={history} repeat={} reconnect_s={reconnect_seconds} generations={opened} snapshot_ms={snapshot_ms} found_ms={} elapsed_ms={}",
                    sample + 1,
                    observed.map_or_else(|| "null".into(), |value| value.to_string()),
                    started.elapsed().as_millis(),
                );
            }
        }
        reader_task.abort();
        assert!(reader_task.await.unwrap_err().is_cancelled());
    }
}
