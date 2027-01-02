use super::*;
use azami_application::RunCommand;
use azami_formation::{DeliveryId, RunTransition};
use azami_protocol::{
    FORMATION_PREPARATION_HEADER, WORKER_DIRECT_DELIVERY_CAPABILITY,
    azami::v1::{
        ApplySeatingPlanRequest, CreateAssignmentRequest, DeliveryAction,
        DeliveryDeferralReason as WireDeferralReason, ExecuteFormationEntryRequest,
        ExecuteFormationEntryResponse, ObservationContinuityLost, ObservationContinuityReason,
        PrepareFormationEntryRequest, PrepareFormationEntryResponse, PrepareTeamMessage, SeatAdd,
        SeatTarget, SeatVacate, SeatingChange as WireChange, StartRunRequest, StartRunResponse,
        SubmitTeamMessage, execute_formation_entry_request::Command,
        execute_formation_entry_response, prepare_team_message::Destination, team_message_response,
    },
    formation_entry::Intent,
};

#[tokio::test]
async fn worker_start_survives_unavailable_terminal_placements_without_retrying_on_reconnect() {
    use azami_protocol::azami::v1::WorkerHandshake;
    use azami_storage::test_fixtures::hide_fixture_terminal_placements;

    Fixture::sqlite(async |fixture| {
        let storage = &fixture.transport.storage;
        fixture
            .seed_at_session("fixture-team", "owner", "fixture-session")
            .await;
        storage
            .remember_direct_window("node", "fixture-team", "fixture-session", "tty::11:2:3")
            .await
            .unwrap();

        let handshake = |recover_ended_terminals| {
            let payload = encode_proto(&HandshakeRequest {
                peer: PeerCompatibility {
                    version: 1,
                    minimum_supported_version: 1,
                    capabilities: vec![WORKER_CONNECTION_CAPABILITY.into()],
                    ..Default::default()
                }
                .into(),
                worker: WorkerHandshake {
                    heartbeat_interval_ms: 500,
                    recover_ended_terminals,
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .unwrap();
            fixture
                .rpc("HandshakeService/Handshake", "directory-worker")
                .body(payload)
                .send()
        };

        hide_fixture_terminal_placements(storage, true)
            .await
            .unwrap();
        let response = handshake(true).await.unwrap();
        hide_fixture_terminal_placements(storage, false)
            .await
            .unwrap();
        assert!(
            response.status().is_success(),
            "{}",
            response.text().await.unwrap()
        );
        let response: HandshakeResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
        let worker = response.worker.into_option().unwrap();
        assert_eq!(worker.node_id, "node");
        assert!(worker.terminal_placements.is_empty());
        assert!(!worker.generation.is_empty());
        fixture
            .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
            .body(
                encode_proto(&WorkerHeartbeatRequest {
                    connection_generation: worker.generation,
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();

        // The connected Worker does not request recovery again when it reconnects.
        let response = handshake(false).await.unwrap().error_for_status().unwrap();
        let response: HandshakeResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
        assert!(
            response
                .worker
                .into_option()
                .unwrap()
                .terminal_placements
                .is_empty()
        );

        // The Worker knows which terminal held a window whose name does not say so.
        let linux = "tty:3f1c6f0e-9a53-4c1e-8f0b-6d1f6a2b7c90:8800:2:3";
        for (team, window) in [("linux-team", linux), ("adapter-team", "adapter-window")] {
            fixture.seed_at_session(team, "owner", team).await;
            storage
                .remember_direct_window("node", team, team, window)
                .await
                .unwrap();
        }

        // A new Worker process may request recovery on startup.
        let response = handshake(true).await.unwrap().error_for_status().unwrap();
        let response: HandshakeResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
        let worker = response.worker.into_option().unwrap();
        let mut windows: Vec<_> = worker
            .terminal_placements
            .iter()
            .map(|seat| seat.window_id.as_str())
            .collect();
        windows.sort_unstable();
        assert_eq!(windows, ["adapter-window", linux, "tty::11:2:3"]);
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_seating_waits_and_attaches_once() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(sqlite_fixture.url(), Arrival::Immediate).await;
    sqlite_fixture
        .close()
        .expect("remove the closed SQLite fixture");
}

#[tokio::test]
async fn sqlite_first_input_disconnect_keeps_task_receipt_only() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(fixture.url(), Arrival::FirstInputDisconnected).await;
    fixture.close().unwrap();
}

#[tokio::test]
async fn sqlite_withdrawn_unattached_window_does_not_receive_first_input() {
    for message_first in [false, true] {
        let database = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        exercise(
            database.url(),
            Arrival::WithdrawnFirstInput { message_first },
        )
        .await;
        database.close().unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_withdrawn_unattached_window_does_not_receive_first_input() {
    for message_first in [false, true] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        exercise(
            database.url(),
            Arrival::WithdrawnFirstInput { message_first },
        )
        .await;
    }
}

#[tokio::test]
async fn sqlite_continuity_only_window_does_not_reserve_first_input() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(database.url(), Arrival::HeldFirstInput).await;
    database.close().unwrap();
}

#[tokio::test]
async fn sqlite_unverified_window_does_not_reserve_first_input() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(database.url(), Arrival::UnverifiedFirstInput).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_unverified_window_does_not_reserve_first_input() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise(database.url(), Arrival::UnverifiedFirstInput).await;
}

#[tokio::test]
async fn sqlite_snapshot_timeout_withdraws_unattached_window_before_delivery() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(fixture.url(), Arrival::SnapshotTimeout).await;
    fixture.close().unwrap();
}

#[tokio::test]
async fn remote_coordinator_cannot_seat_snapshot_timeout_rows() {
    check_remote_coordinator_cannot_seat_snapshot_timeout_rows("claude", "claude-code").await;
}

#[tokio::test]
async fn managed_codex_timeout_preserves_commands_without_seating_or_delivery() {
    check_remote_coordinator_cannot_seat_snapshot_timeout_rows("codex", "codex").await;
}

async fn check_remote_coordinator_cannot_seat_snapshot_timeout_rows(provider: &str, runtime: &str) {
    use azami_formation::{Run, Task, TaskId};
    use azami_protocol::azami::v1::{
        DirectDeliveryOutcome, DirectDeliveryRoute, ReportDirectDeliveryOutcomeRequest, ReportKind,
        SubmitReportRequest, seating_change::Action,
    };
    use azami_protocol::formation_entry::Route;
    use futures_util::{FutureExt as _, StreamExt as _};

    Fixture::sqlite(async |fixture| {
        let transport = &fixture.transport;
        let connections = &transport.connections;
        azami_storage::test_fixtures::seed_enrolled_worker(
            &transport.storage,
            "other-node",
            &fixture.origin,
            &digest("other-worker"),
        )
        .await
        .unwrap();
        for (node, generation) in [("node", "local"), ("other-node", "remote")] {
            connections.connect(
                node,
                generation,
                WorkerResources::default(),
                [
                    WORKER_OBSERVATIONS_CAPABILITY,
                    WORKER_DELIVERY_OFFERS_CAPABILITY,
                    WORKER_DIRECT_DELIVERY_CAPABILITY,
                ]
                .map(str::to_owned)
                .into(),
            );
        }
        let _local = connections.subscribe("node", "local").unwrap();
        let mut remote = connections.subscribe("other-node", "remote").unwrap();
        let run = RunId("run:retained-window".into());
        let member = MemberId("existing-member".into());
        let lead_session = "lead-session";
        let binding = |conversation: &str| {
            serde_json::json!([format!("herdr:{provider}"), provider, conversation]).to_string()
        };
        let existing = &binding("existing");
        let closed = &binding("closed");
        let switched = &binding("old");
        let recovered = &binding("new");
        let seat =
            |role: &str, member: &str, node: &str, pane: &str, session: &str| SeatingChange::Add {
                role: RoleId(role.into()),
                member: MemberId(member.into()),
                binding: SeatBinding {
                    node_id: node.into(),
                    pane_id: pane.into(),
                    window_id: None,
                    session_id: session.into(),
                },
            };
        let actor = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        transport
            .lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: "start",
                    occurred_at: 1,
                    actor: &actor,
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version=1\nid='timeout'\ncoordinator='lead'\n\
                             [[roles]]\nid='lead'\n[[roles]]\nid='existing'\n[[roles]]\nid='new'\n",
                        )
                        .unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "test".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![
                        seat("lead", "lead-member", "node", "lead", lead_session),
                        seat("existing", &member.0, "other-node", "existing", existing),
                    ],
                },
                |_| true,
            )
            .await
            .unwrap();
        let pane = |id: &str, session: &str, continuity_only| ObservedPane {
            pane_id: id.into(),
            window_id: Some(format!("{id}-window")),
            session: ObservedSession {
                session_id: session.into(),
                agent_runtime_id: Some(runtime.into()),
                continuity_only,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let observe = |node: &str, generation: &str, sequence, panes| {
            connections
                .report_observations(
                    node,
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
        };
        observe("node", "local", 1, vec![pane("lead", lead_session, false)]);
        let snapshot = |continuity_only| {
            vec![
                pane("existing", existing, continuity_only),
                pane("closed", closed, continuity_only),
                pane("switched", switched, continuity_only),
            ]
        };
        let target = |id: &str| {
            let observed = connections
                .picker_observations()
                .into_iter()
                .find(|view| view.pane.pane_id == id)
                .unwrap();
            SeatTarget {
                node_id: "other-node".into(),
                pane_id: id.into(),
                session_id: observed.pane.session.session_id.clone(),
                binding_revision: observed.binding_revision.unwrap(),
                ..Default::default()
            }
        };
        observe("other-node", "remote", 1, snapshot(false));
        let selected = [target("closed"), target("switched")];
        observe("other-node", "remote", 2, snapshot(true));
        let add = async |command: &str, target: SeatTarget| {
            let revision = Run::replay(
                &transport
                    .storage
                    .read_run_events(&run)
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|row| row.entry.event)
                    .collect::<Vec<_>>(),
            )
            .unwrap()
            .seating_revision(&[seat(
                "new",
                "new-member",
                "other-node",
                &target.pane_id,
                &target.session_id,
            )]);
            let intent = serde_json::to_vec(&serde_json::json!([
                2,
                [["new", "new-member", target.pane_id]],
                [],
                []
            ]))
            .unwrap();
            write_for_window(
                fixture,
                &run,
                ("lead", lead_session),
                Intent::MemberSeating(&intent),
                None,
                command,
                ApplySeatingPlanRequest {
                    command_id: command.into(),
                    run_id: run.0.clone(),
                    seating_plan_revision: crate::run_commands::seating_revision_token(&revision),
                    seating_intent: Some(intent.clone()),
                    changes: vec![WireChange {
                        action: Some(Action::Add(Box::new(SeatAdd {
                            role_id: "new".into(),
                            member_id: "new-member".into(),
                            target: target.into(),
                            ..Default::default()
                        }))),
                        ..Default::default()
                    }],
                    ..Default::default()
                }
                .into(),
            )
            .await
        };
        for target in selected {
            let key = format!("during-timeout-{}", target.pane_id);
            let response = add(&key, target).await;
            let status = response.status();
            let error = response.text().await.unwrap();
            assert!(status.is_client_error(), "stale selection {key}: {status}");
            assert!(
                error.contains("target_session_ineligible"),
                "{key}: {error}"
            );
        }

        let task = TaskId("task:retained-result".into());
        transport
            .lifecycle
            .create_task(
                &RunCommand {
                    run: &run,
                    command_id: "retained-result",
                    occurred_at: 2,
                },
                &RunPrincipal {
                    run: run.clone(),
                    member: MemberId("lead-member".into()),
                    role: RoleId("lead".into()),
                    binding: SeatBinding {
                        node_id: "node".into(),
                        pane_id: "lead".into(),
                        window_id: None,
                        session_id: lead_session.into(),
                    },
                    placement_event: None,
                },
                Task {
                    id: task.clone(),
                    member: member.clone(),
                    summary: "Report completion".into(),
                    touching: Vec::new(),
                    acceptance: vec!["Write the Result".into()],
                },
            )
            .await
            .unwrap();

        let body = "Wait for a confirmed conversation";
        let hash = digest(body);
        for route in [Route::MemberShow, Route::MessageWrite, Route::TaskWrite] {
            let write = route == Route::MessageWrite;
            let report = route == Route::TaskWrite;
            let command = "result-during-timeout";
            let intent = Intent::TaskWrite {
                task: Some(&task.0),
                kind: ReportKind::Result,
                body: body.as_bytes(),
            };
            let request = |session: &str| PrepareFormationEntryRequest {
                version: 1,
                team_id: run.0.clone(),
                pane_id: "existing".into(),
                session_id: session.into(),
                route: i32::from(route as u8).into(),
                command_id: if report {
                    command.into()
                } else {
                    String::new()
                },
                target_ids: if report {
                    vec![task.0.clone()]
                } else {
                    Vec::new()
                },
                payload_digest: if write {
                    Intent::MessageWrite(hash).payload_digest().to_vec()
                } else if report {
                    intent.payload_digest().to_vec()
                } else {
                    vec![0; 32]
                },
                message_write: write
                    .then(|| PrepareTeamMessage {
                        destination: Some(Destination::OwnMemberId("lead-member".into())),
                        body_sha256: hash.to_vec(),
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            };
            let prepare = |request| {
                fixture
                    .rpc("WorkerService/PrepareFormationEntry", "other-worker")
                    .body(encode_proto(&request).unwrap())
                    .send()
            };
            if runtime == "codex" {
                let rejected = prepare(request(&binding("replacement-caller")))
                    .await
                    .unwrap();
                assert_eq!(rejected.status(), reqwest::StatusCode::FORBIDDEN);
            }
            let prepared = prepare(request(existing))
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let proof = prepared.headers()[FORMATION_PREPARATION_HEADER].clone();
            let command = if write {
                let prepared: PrepareFormationEntryResponse =
                    decode_proto(&prepared.bytes().await.unwrap()).unwrap();
                Command::SubmitMessage(Box::new(SubmitTeamMessage {
                    command_id: prepared.message_command_id,
                    body: body.as_bytes().to_vec(),
                    ..Default::default()
                }))
            } else if report {
                Command::WriteTask(Box::new(SubmitReportRequest {
                    command_id: command.into(),
                    assignment_id: task.0.clone(),
                    kind: ReportKind::Result.into(),
                    body: body.into(),
                    ..Default::default()
                }))
            } else {
                Command::Show(Box::new(azami_protocol::azami::v1::ReadRunStatusRequest {
                    run_id: run.0.clone(),
                    ..Default::default()
                }))
            };
            fixture
                .rpc("WorkerService/ExecuteFormationEntry", "other-worker")
                .header(FORMATION_PREPARATION_HEADER, proof)
                .body(
                    encode_proto(&ExecuteFormationEntryRequest {
                        command: Some(command),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        }
        let queued =
            write_window_message(fixture, &run, &member, ("lead", lead_session), body).await;
        let delivery_id = format!("delivery:{}", queued.message_id);
        transport.push_direct_node("other-node", None).await;
        assert!(remote.next().now_or_never().is_none());

        observe(
            "other-node",
            "remote",
            3,
            vec![
                pane("existing", existing, false),
                pane("switched", recovered, false),
            ],
        );
        add("after-recovery", target("switched"))
            .await
            .error_for_status()
            .unwrap();
        transport.push_direct_node("other-node", None).await;
        let offer = tokio::time::timeout(crate::HANG_GUARD, remote.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(offer.delivery_id, delivery_id);
        assert_eq!(offer.expected_session_id, existing.as_str());
        assert_eq!(offer.message.body, body);
        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "other-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id,
                    connection_generation: "remote".into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                    route: DirectDeliveryRoute::SessionSocket.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        transport.push_direct_node("other-node", None).await;
        assert!(remote.next().now_or_never().is_none());
    })
    .await;
}

#[tokio::test]
async fn retained_claude_and_owned_codex_can_prepare_member_commands() {
    use azami_protocol::{
        WORKER_OWNED_OBSERVATIONS_CAPABILITY,
        azami::v1::{OwnedLaunchObservation, OwnedLaunchProvider},
        formation_entry::Route,
        owned_session::OwnedSessionProvider,
    };

    Fixture::sqlite(async |fixture| {
        let connections = &fixture.transport.connections;
        connections.connect(
            "node",
            "retained",
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_OWNED_OBSERVATIONS_CAPABILITY,
            ]
            .map(str::to_owned)
            .into(),
        );
        let _subscription = connections.subscribe("node", "retained").unwrap();
        let launch = "ab".repeat(16);
        let codex = OwnedSessionProvider::Codex.session_id(&launch);
        let claude = r#"["herdr:claude","claude","retained-thread"]"#;
        fixture.seed_at_session("codex", "owner", &codex).await;
        fixture.seed_at_session("claude", "owner", claude).await;
        let pane = |id: &str, session: ObservedSession| ObservedPane {
            pane_id: id.into(),
            session: session.into(),
            ..Default::default()
        };
        let snapshot = || {
            Observation::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![
                    pane(
                        "codex",
                        ObservedSession {
                            session_id: codex.clone(),
                            agent_runtime_id: Some("codex".into()),
                            owned_launch: OwnedLaunchObservation {
                                launch_id: launch.clone(),
                                provider: OwnedLaunchProvider::Codex.into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        },
                    ),
                    pane(
                        "claude",
                        ObservedSession {
                            session_id: claude.into(),
                            agent_runtime_id: Some("claude-code".into()),
                            ..Default::default()
                        },
                    ),
                    ObservedPane {
                        pane_id: "unattached".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }))
        };
        for (sequence, report) in [
            (1, snapshot()),
            (2, Observation::PaneRemovedId("unattached".into())),
            (3, Observation::PaneRemovedId("codex".into())),
            (4, Observation::PaneRemovedId("claude".into())),
            (5, snapshot()),
        ] {
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "retained".into(),
                        sequence,
                        report: Some(report),
                        ..Default::default()
                    },
                )
                .unwrap();
            if sequence == 3 {
                continue;
            }
            for (id, session, owned_generation) in [
                ("codex", codex.as_str(), "retained"),
                ("claude", claude, ""),
            ] {
                for route in [Route::MemberShow, Route::MessageWrite] {
                    let body = digest("fixture message");
                    let write = route == Route::MessageWrite;
                    let response = fixture
                        .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
                        .body(
                            encode_proto(&PrepareFormationEntryRequest {
                                version: 1,
                                team_id: id.into(),
                                pane_id: id.into(),
                                session_id: session.into(),
                                owned_generation: owned_generation.into(),
                                route: i32::from(route as u8).into(),
                                payload_digest: if write {
                                    Intent::MessageWrite(body).payload_digest().to_vec()
                                } else {
                                    vec![0; 32]
                                },
                                message_write: write
                                    .then(|| PrepareTeamMessage {
                                        destination: Some(Destination::OwnMemberId(
                                            "leader".into(),
                                        )),
                                        body_sha256: body.to_vec(),
                                        ..Default::default()
                                    })
                                    .into(),
                                ..Default::default()
                            })
                            .unwrap(),
                        )
                        .send()
                        .await
                        .unwrap();
                    let expected = if sequence == 4 {
                        reqwest::StatusCode::SERVICE_UNAVAILABLE
                    } else {
                        reqwest::StatusCode::OK
                    };
                    assert_eq!(
                        response.status(),
                        expected,
                        "{id} {route:?} {sequence}: {}",
                        response.text().await.unwrap()
                    );
                }
            }
        }
    })
    .await;
}

#[tokio::test]
async fn sqlite_first_input_rechecks_attachment_after_claim() {
    for (message_first, change) in [
        (false, FirstInputChange::Attached),
        (true, FirstInputChange::Attached),
        (false, FirstInputChange::Withdrawn),
        (false, FirstInputChange::ContinuityOnly),
        (false, FirstInputChange::Unverified),
    ] {
        let database = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        exercise(
            database.url(),
            Arrival::AfterFirstInputClaim(message_first, change),
        )
        .await;
        database.close().unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_first_input_rechecks_attachment_after_claim() {
    for (message_first, change) in [
        (false, FirstInputChange::Attached),
        (true, FirstInputChange::Attached),
        (false, FirstInputChange::Unverified),
    ] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        exercise(
            database.url(),
            Arrival::AfterFirstInputClaim(message_first, change),
        )
        .await;
    }
}

#[tokio::test]
async fn sqlite_first_input_resumes_after_reconnect_during_claim() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(
        database.url(),
        Arrival::AfterFirstInputClaim(false, FirstInputChange::Reconnected),
    )
    .await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_first_input_resumes_after_reconnect_during_claim() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise(
        database.url(),
        Arrival::AfterFirstInputClaim(false, FirstInputChange::Reconnected),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_first_input_disconnect_keeps_task_receipt_only() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise(database.url(), Arrival::FirstInputDisconnected).await;
}

#[tokio::test]
async fn sqlite_lost_first_task_rejection_queues_one_notice() {
    for late_receipt in [false, true] {
        let fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        exercise(
            fixture.url(),
            Arrival::LostFirstTaskRejection { late_receipt },
        )
        .await;
        fixture.close().unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_lost_first_task_rejection_queues_one_notice() {
    for late_receipt in [false, true] {
        let fixture = azami_storage::PostgresDatabase::create().await.unwrap();
        exercise(
            fixture.url(),
            Arrival::LostFirstTaskRejection { late_receipt },
        )
        .await;
    }
}

#[tokio::test]
async fn sqlite_lost_first_message_rejection_queues_one_notice() {
    for settlement in [
        LostFirstMessageSettlement::Notify,
        LostFirstMessageSettlement::LateReceipt,
        LostFirstMessageSettlement::ReconnectDuringNotice,
    ] {
        let database = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        exercise(
            database.url(),
            Arrival::LostFirstMessageRejection(settlement),
        )
        .await;
        database.close().unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_lost_first_message_rejection_queues_one_notice() {
    for settlement in [
        LostFirstMessageSettlement::Notify,
        LostFirstMessageSettlement::LateReceipt,
        LostFirstMessageSettlement::ReconnectDuringNotice,
    ] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        exercise(
            database.url(),
            Arrival::LostFirstMessageRejection(settlement),
        )
        .await;
    }
}

#[tokio::test]
async fn sqlite_lost_first_message_rejection_stops_blocking_at_body_expiry() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(
        database.url(),
        Arrival::LostFirstMessageRejection(LostFirstMessageSettlement::ExpiresBeforeAttachment),
    )
    .await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_lost_first_message_rejection_stops_blocking_at_body_expiry() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise(
        database.url(),
        Arrival::LostFirstMessageRejection(LostFirstMessageSettlement::ExpiresBeforeAttachment),
    )
    .await;
}

#[tokio::test]
async fn sqlite_first_input_reservation_blocks_task_recovery() {
    for settlement in FirstInputSettlement::CASES {
        let database = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        exercise(database.url(), Arrival::FirstInputRecovery(settlement)).await;
        database.close().unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_first_input_reservation_blocks_task_recovery() {
    for settlement in FirstInputSettlement::CASES {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        exercise(database.url(), Arrival::FirstInputRecovery(settlement)).await;
    }
}

#[tokio::test]
async fn sqlite_first_input_reformed_team_gets_new_work() {
    for confirmed in [true, false] {
        let fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        exercise(fixture.url(), Arrival::FirstInputReformed { confirmed }).await;
        fixture.close().unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_window_seating_waits_and_attaches_once() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise(database.url(), Arrival::Immediate).await;
}

#[tokio::test]
async fn sqlite_window_seating_retries_an_unchanged_session_on_heartbeat() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(sqlite_fixture.url(), Arrival::HeartbeatRetry).await;
    sqlite_fixture
        .close()
        .expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_window_seating_attaches_a_late_seat_on_heartbeat() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise(database.url(), Arrival::SeatAfterObservation).await;
}

#[tokio::test]
async fn sqlite_window_seating_uses_the_current_session_after_new() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(sqlite_fixture.url(), Arrival::ReplacedBeforeCommit).await;
    sqlite_fixture
        .close()
        .expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_window_seating_uses_the_current_session_after_new() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise(database.url(), Arrival::ReplacedBeforeCommit).await;
}

#[tokio::test]
async fn sqlite_window_seating_before_confirmation() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(fixture.url(), Arrival::SessionBeforeConfirmation).await;
    fixture.close().unwrap();
}

#[tokio::test]
async fn sqlite_window_seating_after_confirmation() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(fixture.url(), Arrival::SessionAfterConfirmation).await;
    fixture.close().unwrap();
}

#[tokio::test]
async fn sqlite_window_seating_rejects_a_reused_pane() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise(fixture.url(), Arrival::ReusedPane).await;
    fixture.close().unwrap();
}

#[tokio::test]
async fn sqlite_explicit_rebind_requires_fresh_evidence_that_the_source_conversation_ended() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_explicit_rebind_source(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_explicit_rebind_requires_fresh_evidence_that_the_source_conversation_ended() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_explicit_rebind_source(database.url()).await;
}

async fn exercise_explicit_rebind_source(url: &str) {
    use azami_protocol::azami::v1::{
        ExecuteFormationEntryResponse, RebindMember, execute_formation_entry_response,
    };

    use azami_formation::message::MessageRoute;
    use azami_storage::messages::MessageScope;
    use futures_util::StreamExt as _;
    use sha2::{Digest as _, Sha256};

    let exercise = async |fixture: &mut Fixture| {
        let transport = &fixture.transport;
        let connections = &transport.connections;
        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
        );
        let mut deliveries = connections.subscribe("node", "generation").unwrap();
        let run = RunId("run:held-source".into());
        let coordinator = "lead";
        let caller = "lead-session";
        let source = "source";
        let target = "destination";
        let member = "held-reader";
        let original = r#"["herdr:claude","claude","original"]"#;
        let later = r#"["herdr:claude","claude","later"]"#;
        let replacement = r#"["herdr:claude","claude","replacement"]"#;
        let seat = |role: &str, member: &str, pane: &str, session: &str| SeatingChange::Add {
            role: RoleId(role.into()),
            member: MemberId(member.into()),
            binding: SeatBinding {
                node_id: "node".into(),
                pane_id: pane.into(),
                session_id: session.into(),
                window_id: None,
            },
        };
        transport
            .lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: "start",
                    occurred_at: 1,
                    actor: &SeatingActor::Operator {
                        operator_id: "operator".into(),
                    },
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version=1\nid='held-source'\ncoordinator='lead'\n\
                         [[roles]]\nid='lead'\n[[roles]]\nid='reader'\n",
                        )
                        .unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "test".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![
                        seat("lead", coordinator, coordinator, caller),
                        seat("reader", member, source, original),
                    ],
                },
                |_| true,
            )
            .await
            .unwrap();
        let pane = |id: &str, session: &str, continuity_only| ObservedPane {
            pane_id: id.into(),
            window_id: Some(format!("{id}-window")),
            session: ObservedSession {
                session_id: session.into(),
                continuity_only,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let report = |sequence, panes| {
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "generation".into(),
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
        };
        let observe = |sequence, address, session, continuity_only, destination| {
            report(
                sequence,
                vec![
                    pane(coordinator, caller, false),
                    pane(address, session, continuity_only),
                    pane(destination, replacement, false),
                ],
            );
        };
        let rebind_as = async |selector: &str, command: &str, target: &str| {
            write_for_window(
                fixture,
                &run,
                (coordinator, caller),
                Intent::MemberRebind {
                    member: selector,
                    target,
                },
                Some(selector),
                command,
                RebindMember {
                    team_id: run.0.clone(),
                    member_id: selector.into(),
                    target: target.into(),
                    command_id: command.into(),
                    ..Default::default()
                }
                .into(),
            )
            .await
        };
        let rebind = async |command: &str, target: &str| rebind_as(member, command, target).await;
        observe(1, source, original, false, target);
        observe(2, source, later, false, target);
        // The original conversation can reopen while Herdr cannot read this window.
        observe(3, source, later, true, target);
        let refused = rebind("while-held", target).await;
        let status = refused.status();
        let reason = refused.text().await.unwrap();
        assert!(
            status.is_client_error(),
            "rebind returned {status}: {reason}"
        );
        assert!(reason.contains("target_session_ineligible"), "{reason}");
        let placements = transport.storage.direct_seats_for_team(&run).await.unwrap();
        assert_eq!(placements[member].1, source);

        observe(4, "source-new-address", original, false, target);
        let refused = rebind("live-conversation-at-another-address", target).await;
        let status = refused.status();
        let body = refused.text().await.unwrap();
        let placements = transport.storage.direct_seats_for_team(&run).await.unwrap();
        assert!(
            status.is_client_error() && placements[member].1 == source,
            "rebind returned {status}, persisted pane {}: {body}",
            placements[member].1,
        );
        assert!(body.contains("target_session_ineligible"), "{body}");

        observe(5, source, later, false, target);
        rebind("after-fresh-observation", target)
            .await
            .error_for_status()
            .unwrap();
        let placements = transport.storage.direct_seats_for_team(&run).await.unwrap();
        assert_eq!(placements[member].1, target);
        assert_eq!(placements[member].2.as_deref(), Some("destination-window"));
        for (selector, found) in [(member, true), ("reader", true), ("lead", false)] {
            let lookup = rebind_as(selector, "after-fresh-observation", "").await;
            let status = lookup.status();
            let body = lookup.text().await.unwrap();
            assert_eq!(status.is_success(), found, "{selector}: {status}: {body}");
        }

        // The same conversation can still recover its seat at a new address.
        let recovered = "destination-new-address";
        observe(6, source, later, false, recovered);
        rebind("same-conversation-address-recovery", recovered)
            .await
            .error_for_status()
            .unwrap();
        let placements = transport.storage.direct_seats_for_team(&run).await.unwrap();
        assert_eq!(placements[member].1, recovered);

        // The seat can follow its conversation before the coordinator names the same window.
        let lead = MemberId(coordinator.into());
        let lead_role = RoleId("lead".into());
        let lead_binding = SeatBinding {
            node_id: "node".into(),
            pane_id: coordinator.into(),
            session_id: caller.into(),
            window_id: None,
        };
        transport
            .storage
            .append_task_fenced_delivery_ordered(
                &azami_storage::NewLedgerEvent {
                    event_id: "open-task".into(),
                    command_id: Some("open-task".into()),
                    occurred_at: 2,
                    source_at: None,
                    actor: azami_storage::LedgerActor {
                        member: Some(lead.clone()),
                        role: Some(lead_role),
                        session_id: Some(caller.into()),
                        ..Default::default()
                    },
                    node_id: None,
                    causation_id: None,
                    event: azami_formation::RunEvent {
                        run: run.clone(),
                        transition: RunTransition::IssueTask {
                            by: lead,
                            task: azami_formation::Task {
                                id: azami_formation::TaskId("task:open".into()),
                                member: MemberId(member.into()),
                                summary: "Keep working while the seat is confirmed".into(),
                                touching: vec![],
                                acceptance: vec![],
                            },
                        },
                    },
                },
                &lead_binding,
                azami_storage::TaskOfferChecks::default(),
                |_, _| Ok(("generation".into(), true)),
            )
            .await
            .unwrap();
        let recorded = transport
            .storage
            .read_run_latest_sequence(&run)
            .await
            .unwrap();
        let response = rebind("already-seated", recovered).await;
        let status = response.status();
        let body = response.bytes().await.unwrap();
        assert!(status.is_success(), "{}", String::from_utf8_lossy(&body));
        let response: ExecuteFormationEntryResponse = decode_proto(&body).unwrap();
        let Some(execute_formation_entry_response::Result::MemberRebound(result)) = response.result
        else {
            panic!("unexpected result: {response:?}");
        };
        assert_eq!(result.restored.pane_id, recovered);
        assert!(
            result.unsent_task_ids.is_empty(),
            "a seat that stayed must not report its open Tasks as unsent"
        );
        for (sequence, session, continuity_only, window) in [
            (7, replacement, true, recovered),
            (8, later, false, recovered),
            (9, replacement, false, coordinator),
        ] {
            observe(sequence, recovered, session, continuity_only, target);
            let refused = rebind(&format!("refused-{sequence}"), window).await;
            let status = refused.status();
            let body = refused.text().await.unwrap();
            assert!(status.is_client_error(), "{sequence}: {status}: {body}");
        }
        assert_eq!(
            transport
                .storage
                .read_run_latest_sequence(&run)
                .await
                .unwrap(),
            recorded,
            "naming the current seat must not change the Ledger"
        );

        // A seat that kept an earlier window receives nothing until its marker is corrected.
        let reopened = ObservedPane {
            window_id: Some("reopened-window".into()),
            ..pane(recovered, replacement, false)
        };
        let earlier = ObservedPane {
            pane_id: "another-pane".into(),
            ..pane(recovered, later, false)
        };
        let window = async || {
            let seats = transport.storage.direct_seats_for_team(&run).await.unwrap();
            seats[member].2.clone()
        };
        let caller_pane = pane(coordinator, caller, false);
        report(10, vec![caller_pane.clone(), reopened.clone(), earlier]);
        let refused = rebind("earlier-window-still-open", recovered).await;
        assert!(refused.status().is_client_error());
        assert_eq!(
            window().await.as_deref(),
            Some("destination-new-address-window")
        );
        report(11, vec![caller_pane, reopened]);
        let credential = digest("directory-worker");
        let sender = MemberId(coordinator.into());
        let scope = MessageScope {
            team: &run,
            member: &sender,
            binding: &lead_binding,
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let body = b"Deliver after the recorded window is corrected.";
        let receiver = MemberId(member.into());
        let pending = transport
            .storage
            .prepare_message(
                scope,
                MessageRoute::OwnMember(receiver.clone()),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let recorded = transport
            .storage
            .submit_direct_message(scope, &pending.command_id, body, || Ok(()))
            .await
            .unwrap();
        let message = format!("delivery:{}", recorded.receipt.id);
        let claim = async || {
            transport
                .storage
                .claim_direct_offer(
                    &message,
                    "node",
                    "reopened-window",
                    recovered,
                    &receiver,
                    "fixture-ref",
                )
                .await
                .unwrap()
        };
        assert!(
            claim().await.is_none(),
            "the earlier marker must hold the Message"
        );
        rebind("reopened-window", recovered)
            .await
            .error_for_status()
            .unwrap();
        assert_eq!(window().await.as_deref(), Some("reopened-window"));
        let offered = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let delivery = deliveries.next().await.unwrap().unwrap();
                if delivery.delivery_id == message {
                    return delivery;
                }
            }
        })
        .await
        .expect("the waiting Message must reach the corrected window");
        assert_eq!(
            offered.action.as_known(),
            Some(DeliveryAction::DirectHandOff)
        );
        assert_eq!(offered.pane_id, recovered);
        assert_eq!(offered.window_id.as_deref(), Some("reopened-window"));
        assert!(claim().await.is_none(), "the Message must be offered once");
    };
    Fixture::with_database(url).await.run(exercise).await;
}

#[tokio::test]
async fn sqlite_enrolled_coordinator_recovers_the_same_conversation_at_a_new_address() {
    Fixture::sqlite(async |fixture| {
        exercise_enrolled_coordinator_address_recovery(fixture, false).await;
    })
    .await;
}

#[tokio::test]
async fn a_committed_coordinator_move_recovers_its_message_after_server_restart() {
    Fixture::sqlite(async |fixture| {
        exercise_enrolled_coordinator_address_recovery(fixture, true).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_enrolled_coordinator_recovers_the_same_conversation_at_a_new_address() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            exercise_enrolled_coordinator_address_recovery(fixture, false).await;
        })
        .await;
}

#[tokio::test]
async fn a_continued_conversation_moves_its_seat_without_waiting_for_an_unrelated_node() {
    use azami_protocol::azami::v1::{
        ClaimContinuationSeatRequest, ClaimContinuationSeatResponse, ContinuationBinding,
        claim_continuation_seat_request::Action,
    };

    Fixture::sqlite(async |fixture| {
        let conversation = "claude:tty:41:100:conversation";
        let continued = "claude:tty:42:100:conversation";
        let old_launch = "a".repeat(64);
        let new_launch = "b".repeat(64);
        fixture
            .seed_at_session("run:continued", "owner", conversation)
            .await;
        let transport = &fixture.transport;
        let connections = &transport.connections;
        for (node, generation) in [("node", "generation"), ("unrelated", "other-generation")] {
            connections.connect(
                node,
                generation,
                Default::default(),
                vec![
                    WORKER_OBSERVATIONS_CAPABILITY.into(),
                    WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                    azami_protocol::WORKER_CONTINUATION_CAPABILITY.into(),
                ],
            );
        }
        let _deliveries = transport
            .subscribe_node_deliveries(
                "node",
                "generation",
                (&fixture.origin, digest("directory-worker")),
                Duration::from_secs(5),
            )
            .unwrap();
        let _unrelated = connections
            .subscribe("unrelated", "other-generation")
            .unwrap();
        let mut old = pane("run:continued", 41, "conversation", false, false);
        old.session.as_option_mut().unwrap().foreground_launch = Some(old_launch.clone());
        let mut new = pane("continued-pane", 42, "conversation", false, false);
        new.session.as_option_mut().unwrap().foreground_launch = Some(new_launch.clone());
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![old, new],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
        let binding = |pane: &str, session: &str| ContinuationBinding {
            pane_id: pane.into(),
            session_id: session.into(),
            ..Default::default()
        };
        let mut request = ClaimContinuationSeatRequest {
            connection_generation: "generation".into(),
            action: Action::Observe.into(),
            prompt_id: "10000000-0000-4000-8000-000000000001".into(),
            use_order: 1,
            anchor: binding("run:continued", conversation).into(),
            destination: binding("continued-pane", continued).into(),
            foreground_launch: new_launch,
            anchor_launch: old_launch,
            prompt_expires_at_ms: crate::workers::now_ms().unwrap() + 1_900,
            anchor_transcript: "c".repeat(64),
            destination_transcript: "d".repeat(64),
            ..Default::default()
        };
        let claim = async |request: &ClaimContinuationSeatRequest| {
            let response = fixture
                .rpc("WorkerService/ClaimContinuationSeat", "directory-worker")
                .body(encode_proto(request).unwrap())
                .send()
                .await
                .unwrap();
            let status = response.status();
            let body = response.bytes().await.unwrap();
            assert!(status.is_success(), "{}", String::from_utf8_lossy(&body));
            decode_proto::<ClaimContinuationSeatResponse>(&body).unwrap()
        };
        let observed = claim(&request).await;
        assert!(!observed.destination_revision.is_empty());
        request.action = Action::Commit.into();
        request.destination_revision = observed.destination_revision;
        request.scope_revision = observed.scope_revision;

        let unrelated = connections.direct_gate("unrelated").unwrap().1;
        let _held = unrelated.lock().await;
        let moved = tokio::time::timeout(crate::HANG_GUARD, claim(&request))
            .await
            .expect("a committed continuation must reply while another Node is dispatching");
        assert!(moved.recorded);
        assert!(moved.outcomes[0].moved);
        let seats = transport
            .storage
            .direct_seats_for_team(&RunId("run:continued".into()))
            .await
            .unwrap();
        assert_eq!(seats["leader"].1, "continued-pane");
    })
    .await;
}

#[tokio::test]
async fn sqlite_coordinator_can_name_the_window_its_seat_already_followed() {
    Fixture::sqlite(async |fixture| {
        exercise_coordinator_move_to_its_current_window(fixture).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_coordinator_can_name_the_window_its_seat_already_followed() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| exercise_coordinator_move_to_its_current_window(fixture).await)
        .await;
}

async fn exercise_coordinator_move_to_its_current_window(fixture: &mut Fixture) {
    use azami_protocol::azami::v1::{MemberRebindResult, MoveCoordinatorRequest};
    use futures_util::StreamExt as _;

    let seat = "run:coordinator-stays";
    let team = RunId(seat.into());
    let original = r#"["herdr:claude","claude","original"]"#;
    let other = r#"["herdr:claude","claude","other"]"#;
    fixture.seed_at_session(seat, "operator", original).await;
    let transport = &fixture.transport;
    let connections = &transport.connections;
    connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let pane = |id: &str, window: &str, session: &str| ObservedPane {
        pane_id: id.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: session.into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    // Recording observations directly leaves the seat's window marker unchanged.
    let observe = |sequence, panes| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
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
    };
    let move_seat = async |command: &str| {
        let response = fixture
            .rpc("WorkerService/MoveCoordinator", "directory-worker")
            .body(
                encode_proto(&MoveCoordinatorRequest {
                    team_id: seat.into(),
                    member_id: "lead".into(),
                    pane_id: seat.into(),
                    session_id: original.into(),
                    command_id: command.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        (response.status(), response.bytes().await.unwrap())
    };
    let window = async || {
        let seats = transport.storage.direct_seats_for_team(&team).await;
        seats.unwrap()["leader"].2.clone()
    };
    let sequence = async || {
        let latest = transport.storage.read_run_latest_sequence(&team).await;
        latest.unwrap()
    };
    let accept = async |command: &str| {
        let (status, body) = move_seat(command).await;
        assert!(
            status.is_success(),
            "{command}: {status}: {}",
            String::from_utf8_lossy(&body)
        );
        let moved: MemberRebindResult = decode_proto(&body).unwrap();
        assert_eq!(moved.restored.pane_id, seat);
        assert!(moved.unsent_task_ids.is_empty());
    };

    observe(1, vec![pane(seat, "first-window", original)]);
    let recorded = sequence().await;
    accept("already-seated").await;
    assert_eq!(window().await.as_deref(), Some("first-window"));
    assert_eq!(sequence().await, recorded, "the seat did not move");

    let message = write_window_message(
        fixture,
        &team,
        &MemberId("leader".into()),
        (seat, original),
        "Deliver after the recorded window is corrected.",
    )
    .await;
    for (report, panes) in [
        (2, vec![pane(seat, "first-window", other)]),
        (
            3,
            vec![
                pane(seat, "reopened-window", original),
                pane("another-pane", "first-window", other),
            ],
        ),
    ] {
        observe(report, panes);
        let (status, body) = move_seat(&format!("refused-{report}")).await;
        let body = String::from_utf8_lossy(&body);
        assert!(
            status.is_client_error() && body.contains("target_session_ineligible"),
            "{report}: {status}: {body}"
        );
        assert_eq!(window().await.as_deref(), Some("first-window"));
    }

    let mut deliveries = connections.subscribe("node", "generation").unwrap();
    observe(4, vec![pane(seat, "reopened-window", original)]);
    let recorded = sequence().await;
    accept("reopened-window").await;
    assert_eq!(window().await.as_deref(), Some("reopened-window"));
    assert_eq!(
        sequence().await,
        recorded,
        "correcting the window must not record a move"
    );
    let offered = tokio::time::timeout(crate::HANG_GUARD, deliveries.next())
        .await
        .expect("the waiting Message must reach the corrected window")
        .unwrap()
        .unwrap();
    assert_eq!(
        offered.delivery_id,
        format!("delivery:{}", message.message_id)
    );
    assert_eq!(offered.window_id.as_deref(), Some("reopened-window"));
}

async fn exercise_enrolled_coordinator_address_recovery(fixture: &mut Fixture, restart: bool) {
    use azami_protocol::{
        WORKER_NATIVE_INPUT_CAPABILITIES,
        azami::v1::{
            DirectDeliveryOutcome, DirectDeliveryRoute, MoveCoordinatorRequest,
            ReportDirectDeliveryOutcomeRequest, report_observations_request::Report,
        },
    };
    use futures_util::{FutureExt as _, StreamExt as _};

    let team = "run:coordinator-address";
    let old_window = "old-window";
    let destination = "new-pane";
    let original = r#"["herdr:claude","claude","original"]"#;
    let other = r#"["herdr:claude","claude","replacement"]"#;
    fixture
        .seed_team(team, "operator", original, "node", Some(old_window), None)
        .await;
    let transport = Arc::clone(&fixture.transport);
    let connections = &transport.connections;
    let capabilities: Vec<_> = [
        WORKER_OBSERVATIONS_CAPABILITY,
        WORKER_DIRECT_DELIVERY_CAPABILITY,
    ]
    .into_iter()
    .chain(WORKER_NATIVE_INPUT_CAPABILITIES.iter().copied())
    .map(str::to_owned)
    .collect();
    for (node, generation) in [("node", "generation"), ("unrelated", "other-generation")] {
        connections.connect(node, generation, Default::default(), capabilities.clone());
    }
    let _unrelated = connections
        .subscribe("unrelated", "other-generation")
        .unwrap();
    let pane = |id: &str, window: &str, session: &str| ObservedPane {
        pane_id: id.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: session.into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let report = async |sequence, report| {
        fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    };
    let observe = |sequence, panes| {
        report(
            sequence,
            Report::Snapshot(Box::new(ObservationSnapshot {
                panes,
                ..Default::default()
            })),
        )
    };
    let recover_as = async |member: &str, command: &str, session: &str, lookup: bool| {
        fixture
            .rpc("WorkerService/MoveCoordinator", "directory-worker")
            .body(
                encode_proto(&MoveCoordinatorRequest {
                    team_id: team.into(),
                    member_id: member.into(),
                    pane_id: destination.into(),
                    session_id: session.into(),
                    command_id: command.into(),
                    lookup,
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let refuse = async |command: &str, session: &str| {
        let response = recover_as("leader", command, session, false).await;
        let status = response.status();
        let body = response.text().await.unwrap();
        assert!(
            status.is_client_error() && body.contains("target_session_ineligible"),
            "{command} returned {status}: {body}"
        );
        let seats = fixture
            .transport
            .storage
            .direct_seats_for_team(&RunId(team.into()))
            .await
            .unwrap();
        assert_eq!(seats["leader"].1, team);
    };
    let recovered_pane = pane(destination, "new-window", original);
    let second_pane = pane("second-pane", "second-window", original);
    observe(1, vec![pane(team, old_window, original)]).await;
    let body = "Deliver once to the recovered conversation";
    let message = write_window_message(
        fixture,
        &RunId(team.into()),
        &MemberId("leader".into()),
        (team, original),
        body,
    )
    .await;
    for (index, (command, session, panes)) in [
        (
            "other-conversation",
            other,
            vec![second_pane.clone(), pane(destination, "new-window", other)],
        ),
        (
            "duplicate-conversation",
            original,
            vec![second_pane, recovered_pane.clone()],
        ),
        (
            "old-pane-still-observed",
            original,
            vec![pane(team, "changed-window", other), recovered_pane.clone()],
        ),
        (
            "old-window-still-observed",
            original,
            vec![
                pane("different-pane", old_window, other),
                recovered_pane.clone(),
            ],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        observe(u64::try_from(index).unwrap() + 2, panes).await;
        refuse(command, session).await;
    }

    observe(6, vec![recovered_pane.clone()]).await;
    report(
        7,
        Report::ContinuityLost(Box::new(ObservationContinuityLost {
            reason: ObservationContinuityReason::Gap.into(),
            ..Default::default()
        })),
    )
    .await;
    refuse("stale-observations", original).await;

    observe(8, vec![recovered_pane.clone()]).await;
    let mut offers = connections.subscribe("node", "generation").unwrap();
    let delivery = format!("delivery:{}", message.message_id);
    let placement = transport
        .storage
        .direct_seats_for_team(&RunId(team.into()))
        .await
        .unwrap()["leader"]
        .3
        .clone();
    assert!(connections.send_direct(
        "node",
        "generation",
        placement,
        Delivery {
            delivery_id: delivery.clone(),
            action: DeliveryAction::DirectHandOff.into(),
            run_id: team.into(),
            member_id: "leader".into(),
            pane_id: team.into(),
            window_id: Some(old_window.into()),
            expected_session_id: original.into(),
            ..Default::default()
        },
        None,
    ));
    let old_offer = offers.next().now_or_never().unwrap().unwrap().unwrap();
    let target_gate = connections.direct_gate("node").unwrap().1;
    let other_gate = connections.direct_gate("unrelated").unwrap().1;
    let held_target = target_gate.lock().await;
    let _held_other = other_gate.lock().await;
    let response = tokio::time::timeout(
        crate::HANG_GUARD,
        // The Role selects the Member, as it does when a window is named.
        recover_as("lead", "same-conversation", original, false),
    )
    .await
    .expect("seat recovery must reply before delivery resumes");
    let status = response.status();
    assert!(
        status.is_success(),
        "unique same-conversation recovery returned {status}: {}",
        response.text().await.unwrap()
    );
    for selector in ["leader", "lead"] {
        let response = recover_as(selector, "same-conversation", original, true).await;
        let status = response.status();
        assert!(
            status.is_success(),
            "looking up {selector} returned {status}: {}",
            response.text().await.unwrap()
        );
    }
    let seats = fixture
        .transport
        .storage
        .direct_seats_for_team(&RunId(team.into()))
        .await
        .unwrap();
    assert_eq!(seats["leader"].1, destination);
    assert_eq!(seats["leader"].2.as_deref(), Some("new-window"));
    assert!(offers.next().now_or_never().is_none());
    let (active, generation) = if restart {
        // Stop the old listener and drop its subscription while dispatch is
        // still blocked. The replacement has only the committed Ledger.
        Fixture::stop_http(&mut fixture.server).await;
        drop(offers);
        drop(held_target);
        let replacement = Arc::new(WorkerTransport::new(
            Arc::clone(&transport.storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
        ));
        let generation = "after-server-restart";
        replacement
            .connections
            .connect("node", generation, Default::default(), capabilities);
        offers = replacement
            .connections
            .subscribe("node", generation)
            .unwrap();
        let listener =
            tokio::net::TcpListener::bind(fixture.origin.strip_prefix("http://").unwrap())
                .await
                .unwrap();
        let router = Arc::clone(&replacement).router(false);
        fixture.server = Some(tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        }));
        fixture.http = Fixture::http_client();
        fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence: 1,
                    report: Some(Report::Snapshot(Box::new(ObservationSnapshot {
                        panes: vec![recovered_pane],
                        ..Default::default()
                    }))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        (replacement, generation)
    } else {
        drop(held_target);
        let withdrawn = tokio::time::timeout(crate::HANG_GUARD, offers.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            withdrawn.action.as_known(),
            Some(DeliveryAction::WithdrawDirect)
        );
        assert_eq!(withdrawn.delivery_id, old_offer.delivery_id);
        assert_eq!(withdrawn.window_id.as_deref(), Some(old_window));
        (transport, "generation")
    };
    let offered = tokio::time::timeout(crate::HANG_GUARD, offers.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        offered.action.as_known(),
        Some(DeliveryAction::DirectHandOff)
    );
    assert_eq!(offered.delivery_id, delivery);
    assert_eq!(offered.pane_id, destination);
    assert_eq!(offered.window_id.as_deref(), Some("new-window"));
    assert_eq!(offered.message.body, body);
    let reference = digest(&offered.short_reference);
    fixture
        .rpc(
            "DirectDeliveryService/ReportDirectDeliveryOutcome",
            "directory-worker",
        )
        .body(
            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                delivery_id: delivery.clone(),
                connection_generation: generation.into(),
                window_id: offered.window_id,
                direct_offer_reference: offered.direct_offer_reference,
                outcome: DirectDeliveryOutcome::HandedOff.into(),
                route: DirectDeliveryRoute::SessionSocket.into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            active
                .storage
                .record_direct_start(
                    &reference,
                    "node",
                    original,
                    (&fixture.origin, &digest("directory-worker")),
                    |window| active.connections.direct_window_session("node", window),
                )
                .await
                .unwrap(),
            Some((delivery.clone(), true)),
        );
    }
    assert_eq!(
        azami_storage::test_fixtures::fixture_direct_message_receipt_count(
            &active.storage,
            &delivery
        )
        .await
        .unwrap(),
        1,
    );
    active.push_direct_node("node", None).await;
    assert!(offers.next().now_or_never().is_none());
}

#[tokio::test]
async fn member_status_does_not_treat_retained_activity_as_current() {
    let connections = WorkerConnections::new(Duration::from_secs(30));
    connections.connect(
        "node",
        "retained",
        WorkerResources::default(),
        vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
    );
    let binding = SeatBinding {
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "claude-thread".into(),
        window_id: Some("window".into()),
    };
    let pane = |continuity_only, activity: &str| ObservedPane {
        pane_id: binding.pane_id.clone(),
        window_id: binding.window_id.clone(),
        session: ObservedSession {
            session_id: binding.session_id.clone(),
            activity: Some(activity.into()),
            continuity_only,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let observe = |sequence, report| {
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "retained".into(),
                    sequence,
                    report: Some(report),
                    ..Default::default()
                },
            )
            .unwrap();
        connections.member_observation(Some(&binding), false)
    };
    let fresh = observe(
        1,
        Observation::Snapshot(Box::new(ObservationSnapshot {
            panes: vec![pane(false, "idle")],
            ..Default::default()
        })),
    );
    assert_eq!(fresh.continuity, "current");
    assert_eq!(fresh.activity.as_deref(), Some("idle"));

    let retained = observe(2, Observation::PaneUpdated(Box::new(pane(true, "idle"))));
    assert_eq!(
        retained.continuity, "stale",
        "retained activity: {:?}, received age: {:?}",
        retained.activity, retained.age_ms,
    );
    assert!(retained.activity.is_none());

    let recovered = observe(
        3,
        Observation::PaneUpdated(Box::new(pane(false, "working"))),
    );
    assert_eq!(recovered.continuity, "current");
    assert_eq!(recovered.activity.as_deref(), Some("working"));
}

#[tokio::test]
async fn sqlite_verified_window_rebinds_its_member_and_open_task() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_observed_rebind(sqlite_fixture.url()).await;
    sqlite_fixture
        .close()
        .expect("remove the closed SQLite fixture");
}

use azami_protocol::azami::v1::{
    ContinuationBinding, ObservedTargetKind, ReportObservationsResponse,
    report_observations_request::Report as Observation, report_observations_response::Outcome,
};

const FOLLOW_OLD: &str = "follow-team";
const FOLLOW_NEW: &str = "new-window";
const FOLLOW_SESSION: &str = "claude:tty:41:100:conversation";

struct WindowFollow<'a> {
    fixture: &'a Fixture,
    original: (String, String),
}

impl WindowFollow<'_> {
    fn connect(&self, generation: &str) {
        self.fixture.transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DIRECT_DELIVERY_CAPABILITY,
            ]
            .map(str::to_owned)
            .into(),
        );
    }

    async fn placement(&self) -> (String, String) {
        let member = MemberId("leader".into());
        let (run, event) = self
            .fixture
            .transport
            .storage
            .read_rebind_placement(
                &RunId(FOLLOW_OLD.into()),
                &azami_storage::RebindAuthority::Owner("owner"),
                &member,
            )
            .await
            .unwrap();
        (run.seat_binding(&member).unwrap().pane_id.clone(), event)
    }

    async fn stays(&self) {
        assert_eq!(self.placement().await, self.original);
    }

    async fn moves_once(&self, sequence: u64) {
        self.view(sequence, vec![reopened(true, true)]).await;
        let moved = self.placement().await;
        assert_eq!(moved.0, FOLLOW_NEW);
        assert_ne!(moved.1, self.original.1);
        self.view(sequence + 1, vec![reopened(true, true)]).await;
        assert_eq!(self.placement().await, moved);
    }

    fn send(
        &self,
        generation: &str,
        sequence: u64,
        panes: Vec<ObservedPane>,
    ) -> impl Future<Output = ()> + use<> {
        let request = self
            .fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(Observation::Snapshot(Box::new(ObservationSnapshot {
                        panes,
                        ..Default::default()
                    }))),
                    ..Default::default()
                })
                .unwrap(),
            );
        async move {
            let response = request.send().await.unwrap().error_for_status().unwrap();
            let ack: ReportObservationsResponse =
                decode_proto(&response.bytes().await.unwrap()).unwrap();
            assert_eq!(ack.outcome, Some(Outcome::AcceptedSequence(sequence)));
        }
    }

    async fn view(&self, sequence: u64, panes: Vec<ObservedPane>) {
        self.send("first", sequence, panes).await;
    }
}

fn pane(id: &str, pid: u32, conversation: &str, verified: bool, ended: bool) -> ObservedPane {
    ObservedPane {
        pane_id: id.into(),
        window_id: Some(id.into()),
        target_kind: ObservedTargetKind::NativeTerminal.into(),
        session: ObservedSession {
            session_id: format!("claude:tty:{pid}:100:{conversation}"),
            agent_runtime_id: Some("claude-code".into()),
            window_rebind_verified: verified,
            ended_predecessor: ended
                .then(|| ContinuationBinding {
                    pane_id: FOLLOW_OLD.into(),
                    session_id: FOLLOW_SESSION.into(),
                    window_id: FOLLOW_OLD.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn original() -> ObservedPane {
    pane(FOLLOW_OLD, 41, "conversation", true, false)
}
fn reopened(verified: bool, ended: bool) -> ObservedPane {
    pane(FOLLOW_NEW, 42, "conversation", verified, ended)
}
fn second(verified: bool) -> ObservedPane {
    pane("another", 43, "conversation", verified, false)
}

#[tokio::test]
async fn sqlite_native_follow_uses_worker_proof_while_the_old_window_is_unreadable() {
    follow_fixture(async |test| {
        test.view(1, vec![original()]).await;
        let mut unreadable = original();
        unreadable.session = Default::default();
        let destination = reopened(true, true);
        test.view(2, vec![unreadable, destination.clone()]).await;
        let before_update = test.placement().await;
        let source = pane(FOLLOW_OLD, 49, "other-conversation", true, false);
        test.view(3, vec![source, destination]).await;
        let after_update = test.placement().await;
        test.fixture
            .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
            .body(
                encode_proto(&WorkerHeartbeatRequest {
                    connection_generation: "first".into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let after_heartbeat = test.placement().await;

        assert_eq!(
            after_update.0, FOLLOW_NEW,
            "placement after unreadable source: {}; after source update: {}; after heartbeat: {}",
            before_update.0, after_update.0, after_heartbeat.0,
        );
        assert_ne!(after_update.1, test.original.1);
        assert_eq!(before_update, after_update);
        assert_eq!(after_heartbeat, after_update);
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_waits_when_the_old_source_may_be_alive() {
    follow_fixture(async |test| {
        test.view(1, vec![original(), reopened(true, false)]).await;
        test.view(2, vec![reopened(true, false)]).await;
        test.stays().await;
        test.view(3, vec![original(), reopened(true, false)]).await;
        test.stays().await;
        test.moves_once(4).await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_retries_a_failed_write_on_heartbeat() {
    follow_fixture(async |test| {
        let storage = &test.fixture.transport.storage;
        test.view(1, vec![original()]).await;
        azami_storage::test_fixtures::reject_fixture_observed_rebind(storage, true)
            .await
            .unwrap();
        test.view(2, vec![reopened(true, true)]).await;
        test.stays().await;
        azami_storage::test_fixtures::reject_fixture_observed_rebind(storage, false)
            .await
            .unwrap();

        test.fixture
            .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
            .body(
                encode_proto(&WorkerHeartbeatRequest {
                    connection_generation: "first".into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();

        let moved = test.placement().await;
        assert_eq!(moved.0, FOLLOW_NEW);
        assert_ne!(moved.1, test.original.1);
        test.view(3, vec![reopened(true, true)]).await;
        assert_eq!(test.placement().await, moved);
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_requires_the_ended_window_identity() {
    follow_fixture(async |test| {
        test.view(1, vec![original()]).await;
        for (sequence, window) in [(2, ""), (3, "reused-window")] {
            let mut candidate = reopened(true, true);
            candidate
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor
                .as_option_mut()
                .unwrap()
                .window_id = window.into();
            test.view(sequence, vec![candidate]).await;
            test.stays().await;
        }
        test.moves_once(4).await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_ignores_an_ended_window_that_no_longer_holds_the_seat() {
    follow_fixture(async |test| {
        test.view(1, vec![original()]).await;
        test.moves_once(2).await;
        let current = test.placement().await;

        // The Worker can still hold the first window's record after the seat moved on.
        let same = pane("third-window", 43, "conversation", true, true);
        test.view(4, vec![same]).await;
        assert_eq!(test.placement().await, current);

        // Nor can it move the seat after that window takes up another conversation.
        let other = pane(FOLLOW_NEW, 44, "other-conversation", true, false);
        let same = pane("third-window", 43, "conversation", true, true);
        test.view(5, vec![other, same]).await;
        assert_eq!(test.placement().await.0, FOLLOW_NEW);
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_waits_for_a_unique_conversation() {
    follow_fixture(async |test| {
        test.view(1, vec![original(), reopened(true, false), second(true)])
            .await;
        test.view(2, vec![reopened(true, false), second(true)])
            .await;
        test.stays().await;
        test.moves_once(3).await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_keeps_the_same_terminal_after_claude_reopens() {
    follow_fixture(async |test| {
        test.view(1, vec![original()]).await;
        let destination = pane(FOLLOW_OLD, 42, "conversation", true, true);
        test.view(2, vec![destination.clone(), second(true)]).await;
        test.stays().await;

        test.view(3, vec![destination.clone()]).await;
        let moved = test.placement().await;
        assert_eq!(moved.0, FOLLOW_OLD);
        assert_ne!(moved.1, test.original.1);
        test.view(4, vec![destination]).await;
        assert_eq!(test.placement().await, moved);
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_waits_for_verified_destination() {
    follow_fixture(async |test| {
        test.view(1, vec![original()]).await;
        test.view(2, vec![reopened(false, true)]).await;
        test.stays().await;
        test.moves_once(3).await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_reads_source_once_with_unrelated_panes() {
    for count in [1, 16] {
        follow_fixture(async |test| {
            use std::sync::atomic::Ordering::Relaxed;
            let mut panes = vec![reopened(true, true)];
            panes.extend((0..count).map(|id| {
                pane(
                    &format!("unrelated-{id}"),
                    50 + id,
                    &format!("other-{id}"),
                    true,
                    false,
                )
            }));
            test.view(1, vec![original()]).await;
            test.view(2, panes).await;
            assert_eq!(test.placement().await.0, FOLLOW_NEW);
            test.view(3, vec![reopened(true, true)]).await;
            assert_eq!(test.fixture.transport.window_follow_reads.load(Relaxed), 1);
        })
        .await;
    }
}

#[tokio::test]
async fn sqlite_window_follow_waits_after_worker_replacement() {
    follow_fixture(async |test| {
        test.view(1, vec![original(), reopened(true, false)]).await;
        test.connect("replacement");
        test.send("replacement", 1, vec![reopened(true, false)])
            .await;
        test.stays().await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_rechecks_current_candidates_before_commit() {
    follow_race(
        vec![
            reopened(true, false),
            pane(FOLLOW_OLD, 49, "conversation", true, false),
        ],
        false,
    )
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_rejects_the_old_move_when_the_origin_reopens_during_reconnect() {
    follow_fixture(reopened_origin_during_reconnect).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_window_follow_rejects_the_old_move_when_the_origin_reopens_during_reconnect() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    follow_fixture_at(
        database.url(),
        FOLLOW_SESSION,
        true,
        reopened_origin_during_reconnect,
    )
    .await;
}

async fn reopened_origin_during_reconnect(test: WindowFollow<'_>) {
    use std::sync::atomic::Ordering::Relaxed;
    test.view(1, vec![original()]).await;
    let transport = &test.fixture.transport;
    let mut pending = None;
    azami_storage::test_fixtures::with_fixture_writer_lock(&transport.storage, async {
        let write = tokio::spawn(test.send("first", 2, vec![reopened(true, true)]));
        tokio::time::timeout(crate::HANG_GUARD, async {
            while transport.window_follow_reads.load(Relaxed) == 0 && !write.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(transport.window_follow_reads.load(Relaxed), 1);
        assert!(
            !write.is_finished(),
            "the move must still be waiting for the writer"
        );

        let _observations = transport.connections.create_observations.write().await;
        test.connect("replacement");
        let ack = transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "replacement".into(),
                    sequence: 1,
                    report: Some(Observation::Snapshot(Box::new(ObservationSnapshot {
                        panes: vec![
                            pane(FOLLOW_OLD, 49, "conversation", true, false),
                            reopened(true, true),
                        ],
                        ..Default::default()
                    }))),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(ack.outcome, Some(Outcome::AcceptedSequence(1)));
        pending = Some(write);
    })
    .await
    .unwrap();
    pending.unwrap().await.unwrap();
    test.stays().await;

    test.send("replacement", 2, vec![reopened(true, true)])
        .await;
    let moved = test.placement().await;
    assert_eq!(moved.0, FOLLOW_NEW);
    assert_ne!(moved.1, test.original.1);
    test.send("replacement", 3, vec![reopened(true, true)])
        .await;
    assert_eq!(test.placement().await, moved);
}

#[tokio::test]
async fn sqlite_window_follow_accepts_exit_on_an_unchanged_destination() {
    follow_fixture(async |test| {
        test.view(1, vec![original()]).await;
        test.view(2, vec![reopened(true, false)]).await;
        test.view(3, vec![reopened(true, false)]).await;
        test.stays().await;
        test.moves_once(4).await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_counts_an_unverified_second_candidate() {
    follow_fixture(async |test| {
        test.view(1, vec![original()]).await;
        test.view(2, vec![reopened(true, false), second(false)])
            .await;
        test.stays().await;
        test.moves_once(3).await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_invalidates_the_old_attempt_when_competition_goes_away() {
    follow_race(vec![reopened(true, false), second(true)], true).await;
}

#[tokio::test]
async fn sqlite_window_follow_does_not_carry_evidence_to_a_cleared_conversation() {
    follow_fixture(async |test| {
        test.view(1, vec![original()]).await;
        test.view(2, vec![reopened(true, false), second(false)])
            .await;
        test.view(3, vec![pane(FOLLOW_NEW, 42, "after-clear", true, true)])
            .await;
        test.stays().await;
        test.moves_once(4).await;
    })
    .await;
}

async fn follow_race(replacement: Vec<ObservedPane>, restore: bool) {
    follow_fixture(async |test| {
        use std::sync::atomic::Ordering::Relaxed;
        test.view(1, vec![original()]).await;
        let transport = &test.fixture.transport;
        let mut pending = None;
        azami_storage::test_fixtures::with_fixture_writer_lock(&transport.storage, async {
            let write = tokio::spawn(test.send("first", 2, vec![reopened(true, true)]));
            tokio::time::timeout(crate::HANG_GUARD, async {
                while transport.window_follow_reads.load(Relaxed) == 0 && !write.is_finished() {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert!(
                !write.is_finished(),
                "the original move must be waiting for the writer"
            );
            let _observations = transport.connections.create_observations.write().await;
            let publish = |sequence, panes| {
                let ack = transport
                    .connections
                    .report_observations(
                        "node",
                        ReportObservationsRequest {
                            connection_generation: "first".into(),
                            sequence,
                            report: Some(Observation::Snapshot(Box::new(ObservationSnapshot {
                                panes,
                                ..Default::default()
                            }))),
                            ..Default::default()
                        },
                    )
                    .unwrap();
                assert_eq!(ack.outcome, Some(Outcome::AcceptedSequence(sequence)));
            };
            publish(3, replacement.clone());
            if restore {
                publish(4, vec![reopened(true, false)]);
            }
            pending = Some(write);
        })
        .await
        .unwrap();
        pending.unwrap().await.unwrap();
        test.stays().await;
        test.moves_once(if restore { 5 } else { 4 }).await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_window_follow_accepts_the_exact_native_pane_without_a_window_column() {
    follow_fixture_with_session(FOLLOW_SESSION, false, async |test| test.moves_once(1).await).await;
}

async fn follow_fixture(case: impl for<'a> AsyncFn(WindowFollow<'a>)) {
    follow_fixture_with_session(FOLLOW_SESSION, true, case).await;
}

async fn follow_fixture_with_session(
    session: &str,
    remember: bool,
    case: impl for<'a> AsyncFn(WindowFollow<'a>),
) {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    follow_fixture_at(database.url(), session, remember, case).await;
}

async fn follow_fixture_at(
    url: &str,
    session: &str,
    remember: bool,
    case: impl for<'a> AsyncFn(WindowFollow<'a>),
) {
    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            fixture.seed_at_session(FOLLOW_OLD, "owner", session).await;
            if remember {
                fixture
                    .transport
                    .storage
                    .remember_direct_window("node", FOLLOW_OLD, session, FOLLOW_OLD)
                    .await
                    .unwrap();
            }
            let mut test = WindowFollow {
                fixture,
                original: (String::new(), String::new()),
            };
            test.original = test.placement().await;
            test.connect("first");
            case(test).await;
        })
        .await;
}

#[tokio::test]
async fn sqlite_codex_rebinds_after_shell_replaces_the_source() {
    follows_after_shell_replaces_source("codex", r#"["herdr:codex","codex","conversation"]"#).await;
}

#[tokio::test]
async fn sqlite_claude_rebinds_after_shell_replaces_the_source() {
    follows_after_shell_replaces_source(
        "claude-code",
        r#"["herdr:claude","claude","conversation"]"#,
    )
    .await;
}

async fn follows_after_shell_replaces_source(runtime: &str, binding: &str) {
    follow_fixture_with_session(binding, true, async |test| {
        let session = ObservedSession {
            session_id: binding.into(),
            agent_runtime_id: Some(runtime.into()),
            window_rebind_verified: true,
            ..Default::default()
        };
        let shell = ObservedPane {
            pane_id: FOLLOW_OLD.into(),
            window_id: Some(FOLLOW_OLD.into()),
            target_kind: ObservedTargetKind::Adapter.into(),
            ..Default::default()
        };
        let original = ObservedPane {
            session: session.clone().into(),
            ..shell.clone()
        };
        test.view(1, vec![original]).await;
        let mut resumed = ObservedPane {
            pane_id: FOLLOW_NEW.into(),
            window_id: Some(FOLLOW_NEW.into()),
            target_kind: ObservedTargetKind::Adapter.into(),
            session: session.into(),
            ..Default::default()
        };
        test.view(2, vec![shell.clone(), resumed.clone()]).await;
        test.stays().await;
        resumed.session.as_option_mut().unwrap().ended_predecessor = Some(ContinuationBinding {
            pane_id: FOLLOW_OLD.into(),
            session_id: binding.into(),
            window_id: FOLLOW_OLD.into(),
            ..Default::default()
        })
        .into();
        test.view(3, vec![shell.clone(), resumed.clone()]).await;
        let moved = test.placement().await;
        assert_eq!(moved.0, FOLLOW_NEW);
        assert_ne!(moved.1, test.original.1);
        test.view(4, vec![shell, resumed]).await;
        assert_eq!(test.placement().await, moved);
    })
    .await;
}

#[tokio::test]
async fn sqlite_observed_seat_follows_only_its_reopened_conversation() {
    exercise_observed_conversation(InvalidAlias::DifferentConversation).await;
}

#[tokio::test]
async fn sqlite_observed_seat_waits_when_the_alias_source_is_unreadable() {
    exercise_observed_conversation(InvalidAlias::UnreadableSource).await;
}

#[tokio::test]
async fn sqlite_observed_seat_waits_when_its_unreadable_source_has_a_new_pane_number() {
    exercise_observed_conversation(InvalidAlias::RenumberedSource).await;
}

#[derive(Clone, Copy)]
enum InvalidAlias {
    DifferentConversation,
    UnreadableSource,
    RenumberedSource,
}

async fn exercise_observed_conversation(invalid_alias: InvalidAlias) {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            let transport = &fixture.transport;
            let store = &transport.storage;
            let leader = MemberId("leader".into());
            let cases = [
                (
                    "plain",
                    "claude:tty:42:100:plain-a",
                    "claude:tty:43:200:plain-a",
                    "claude:tty:43:200:plain-b",
                ),
                (
                    "claude",
                    r#"["herdr:claude","claude","conversation-a"]"#,
                    r#"["herdr:claude","claude","conversation-a"]"#,
                    r#"["herdr:claude","claude","conversation-b"]"#,
                ),
                (
                    "codex",
                    r#"["herdr:codex","codex","conversation-a"]"#,
                    r#"["herdr:codex","codex","conversation-a"]"#,
                    r#"["herdr:codex","codex","conversation-b"]"#,
                ),
                (
                    "native-codex",
                    "managed-conversation-a",
                    "managed-conversation-a",
                    "managed-conversation-b",
                ),
                (
                    "mixed",
                    r#"["adapter","claude","mixed-a"]"#,
                    "claude:tty:52:200:mixed-a",
                    "claude:tty:52:200:mixed-b",
                ),
                (
                    "mixed-reverse",
                    "claude:tty:53:100:reverse-a",
                    r#"["adapter","claude","reverse-a"]"#,
                    r#"["adapter","claude","reverse-b"]"#,
                ),
                (
                    "same-adapter",
                    r#"["adapter","claude","same-a"]"#,
                    r#"["adapter","claude","same-a"]"#,
                    r#"["adapter","claude","same-b"]"#,
                ),
            ];
            transport.connections.connect(
                "node",
                "generation",
                WorkerResources::default(),
                [
                    WORKER_OBSERVATIONS_CAPABILITY,
                    WORKER_DIRECT_DELIVERY_CAPABILITY,
                ]
                .map(str::to_owned)
                .into(),
            );
            let observation = |pane: String, session: &str| ObservedPane {
                target_kind: if session.starts_with("claude:tty:")
                    || session.starts_with("managed-")
                {
                    ObservedTargetKind::NativeTerminal.into()
                } else {
                    ObservedTargetKind::default().into()
                },
                window_id: Some(format!("window-{pane}")),
                pane_id: pane,
                session: ObservedSession {
                    session_id: session.into(),
                    agent_runtime_id: session
                        .starts_with("claude:tty:")
                        .then(|| "claude-code".into()),
                    window_rebind_verified: true,
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            let mut original = Vec::new();
            let mut resumed = Vec::new();
            let mut unrelated = Vec::new();
            for (pane, before, after, other) in cases {
                fixture.seed_at_session(pane, "owner", before).await;
                store
                    .remember_direct_window("node", pane, before, &format!("window-{pane}"))
                    .await
                    .unwrap();
                original.push(observation(pane.into(), before));
                resumed.push(observation(format!("resumed-{pane}"), after));
                unrelated.push(observation(format!("resumed-{pane}"), other));
            }
            let publish = async |sequence, panes| {
                fixture
                    .rpc("WorkerService/ReportObservations", "directory-worker")
                    .body(
                        encode_proto(&ReportObservationsRequest {
                            connection_generation: "generation".into(),
                            sequence,
                            report: Some(report_observations_request::Report::Snapshot(Box::new(
                                ObservationSnapshot {
                                    panes,
                                    ..Default::default()
                                },
                            ))),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
            };
            let check = async |sequence, panes, moved: &[&str]| {
                publish(sequence, panes).await;
                for (pane, before, after, _) in cases {
                    let team = RunId(pane.into());
                    let (run, _) = store
                        .read_rebind_placement(
                            &team,
                            &azami_storage::RebindAuthority::Owner("owner"),
                            &leader,
                        )
                        .await
                        .unwrap();
                    let binding = run.seat_binding(&leader).unwrap();
                    let moved = moved.contains(&pane);
                    let target = if moved {
                        format!("resumed-{pane}")
                    } else {
                        pane.into()
                    };
                    assert_eq!(binding.pane_id, target, "observation {sequence}");
                    assert_eq!(
                        binding.session_id,
                        if moved { after } else { before },
                        "observation {sequence}"
                    );
                }
            };
            check(1, original.iter().chain(&resumed).cloned().collect(), &[]).await;
            check(2, unrelated, &[]).await;
            resumed[0]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ContinuationBinding {
                pane_id: cases[0].0.into(),
                session_id: cases[0].1.into(),
                window_id: format!("window-{}", cases[0].0),
                ..Default::default()
            })
            .into();
            let ended = ContinuationBinding {
                pane_id: cases[3].0.into(),
                session_id: cases[3].1.into(),
                window_id: format!("window-{}", cases[3].0),
                ..Default::default()
            };
            let mut conflicting = resumed.clone();
            conflicting[3]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ended.clone()).into();
            conflicting.push(original[3].clone());
            let native = conflicting[0].session.as_option_mut().unwrap();
            native.window_rebind_verified = false;
            native.ended_predecessor = Default::default();
            conflicting.push(observation(
                "duplicate-plain".into(),
                "claude:tty:70:300:plain-a",
            ));
            check(3, conflicting, &[]).await;
            check(4, resumed.clone(), &["plain"]).await;
            resumed[3]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ended).into();
            check(5, resumed.clone(), &["plain", "native-codex"]).await;
            resumed[2]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ContinuationBinding {
                pane_id: cases[2].0.into(),
                session_id: cases[2].1.into(),
                window_id: format!("window-{}", cases[2].0),
                ..Default::default()
            })
            .into();
            check(6, resumed.clone(), &["plain", "native-codex", "codex"]).await;

            // Claude uses the same exact predecessor check. Even with its conversation
            // on the new pane, evidence about a different Team's old pane cannot move it.
            let (pane, session, _, _) = cases[1];
            let mut ended = ContinuationBinding {
                pane_id: cases[2].0.into(),
                session_id: session.into(),
                window_id: format!("window-{}", cases[2].0),
                ..Default::default()
            };
            resumed[1]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ended.clone()).into();
            check(7, resumed.clone(), &["plain", "native-codex", "codex"]).await;
            ended.pane_id = pane.into();
            ended.window_id = format!("window-{pane}");
            resumed[1]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ended).into();
            let earlier = ["plain", "native-codex", "codex", "claude"];
            check(8, resumed.clone(), &earlier).await;

            let (old_pane, old_binding, _, _) = cases[4];
            let with_alias = |alias: Option<&str>| {
                let mut next = resumed.clone();
                next[4].session.as_option_mut().unwrap().ended_predecessor =
                    Some(ContinuationBinding {
                        pane_id: old_pane.into(),
                        session_id: old_binding.into(),
                        window_id: format!("window-{old_pane}"),
                        destination_alias: alias.map(str::to_owned),
                        ..Default::default()
                    })
                    .into();
                next
            };
            check(9, with_alias(None), &earlier).await;
            check(
                10,
                with_alias(Some(r#"["adapter","claude","mixed-b"]"#)),
                &earlier,
            )
            .await;
            let mut old_still_live = with_alias(Some(old_binding));
            old_still_live.push(original[4].clone());
            check(11, old_still_live, &earlier).await;
            let mut duplicated = with_alias(Some(old_binding));
            duplicated.push(observation(
                "duplicate-native".into(),
                "claude:tty:59:233:mixed-a",
            ));
            check(12, duplicated, &earlier).await;
            check(13, with_alias(None), &earlier).await;
            let mut candidate = with_alias(Some(old_binding));
            if matches!(invalid_alias, InvalidAlias::DifferentConversation) {
                candidate[4].session.as_option_mut().unwrap().session_id = cases[4].3.into();
            } else {
                let mut old = original[4].clone();
                old.session = Default::default();
                if matches!(invalid_alias, InvalidAlias::RenumberedSource) {
                    old.pane_id = "renumbered-source".into();
                } else {
                    old.window_id = None;
                }
                candidate[4].alternate_target_id = Some(old_pane.into());
                candidate.push(old);
            }
            check(14, candidate, &earlier).await;
            check(15, with_alias(None), &earlier).await;
            check(
                16,
                with_alias(Some(old_binding)),
                &["plain", "native-codex", "codex", "claude", "mixed"],
            )
            .await;
            let earlier = ["plain", "native-codex", "codex", "claude", "mixed"];
            let mut reverse = with_alias(Some(old_binding));
            reverse[5]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ContinuationBinding {
                pane_id: cases[5].0.into(),
                session_id: cases[5].1.into(),
                window_id: format!("window-{}", cases[5].0),
                ..Default::default()
            })
            .into();
            let mut unrelated = reverse.clone();
            unrelated[5].session.as_option_mut().unwrap().session_id = cases[5].3.into();
            check(17, unrelated, &earlier).await;
            let mut old_live = reverse.clone();
            old_live.push(original[5].clone());
            check(18, old_live, &earlier).await;
            let mut duplicate = reverse.clone();
            duplicate.push(observation(
                "duplicate-adapter".into(),
                r#"["adapter","claude","reverse-a"]"#,
            ));
            check(19, duplicate, &earlier).await;
            check(
                20,
                reverse.clone(),
                &[
                    "plain",
                    "native-codex",
                    "codex",
                    "claude",
                    "mixed",
                    "mixed-reverse",
                ],
            )
            .await;

            let (old_pane, old_binding, _, _) = cases[6];
            reverse[6]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ContinuationBinding {
                pane_id: old_pane.into(),
                session_id: old_binding.into(),
                window_id: format!("window-{old_pane}"),
                ..Default::default()
            })
            .into();
            let moved = [
                "plain",
                "native-codex",
                "codex",
                "claude",
                "mixed",
                "mixed-reverse",
            ];
            let mut old_unreadable = reverse.clone();
            old_unreadable[6]
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Default::default();
            let mut old = original[6].clone();
            old.session = Default::default();
            old_unreadable.push(old);
            check(21, old_unreadable, &moved).await;
            let mut old_resumed = reverse.clone();
            old_resumed.push(original[6].clone());
            check(22, old_resumed, &moved).await;
            let mut refused = reverse.clone();
            refused[6]
                .session
                .as_option_mut()
                .unwrap()
                .window_rebind_verified = false;
            let mut other_foreground = observation(old_pane.into(), cases[6].3);
            other_foreground
                .session
                .as_option_mut()
                .unwrap()
                .window_rebind_verified = false;
            refused.push(other_foreground);
            check(23, refused, &moved).await;
            check(
                24,
                reverse.clone(),
                &[
                    "plain",
                    "native-codex",
                    "codex",
                    "claude",
                    "mixed",
                    "mixed-reverse",
                    "same-adapter",
                ],
            )
            .await;

            // The same Member follows the adapter → native → adapter sequence.
            let destination = "second-adapter";
            let native_pane = "resumed-mixed";
            let (_, adapter_binding, native_binding, _) = cases[4];
            let mut final_pane = observation(destination.into(), adapter_binding);
            final_pane
                .session
                .as_option_mut()
                .unwrap()
                .ended_predecessor = Some(ContinuationBinding {
                pane_id: native_pane.into(),
                session_id: native_binding.into(),
                window_id: format!("window-{native_pane}"),
                ..Default::default()
            })
            .into();
            reverse[4] = final_pane;
            let team = RunId(cases[4].0.into());
            for sequence in [25, 26] {
                publish(sequence, reverse.clone()).await;
                let (run, _) = store
                    .read_rebind_placement(
                        &team,
                        &azami_storage::RebindAuthority::Owner("owner"),
                        &leader,
                    )
                    .await
                    .unwrap();
                let binding = run.seat_binding(&leader).unwrap();
                assert_eq!(binding.pane_id, destination);
                assert_eq!(binding.session_id, adapter_binding);
            }
            assert_eq!(
                store
                    .read_run_events(&team)
                    .await
                    .unwrap()
                    .iter()
                    .filter(|row| matches!(
                        row.entry.event.transition,
                        azami_formation::RunTransition::MemberRebound { .. }
                    ))
                    .count(),
                2,
            );
        })
        .await;
    database.close().unwrap();
}

#[tokio::test]
async fn sqlite_owned_window_rebind_moves_only_the_confirmed_ended_launch() {
    use azami_protocol::azami::v1::{OwnedLaunchObservation, OwnedLaunchProvider};
    use azami_protocol::owned_session::OwnedSessionProvider;

    const PANE: &str = "same-pane";
    const WINDOW: &str = "same-window";
    let a = "a".repeat(32);
    let b = "b".repeat(32);
    let c = "c".repeat(32);
    let session = |launch: &str| OwnedSessionProvider::Codex.session_id(launch);
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            let transport = &fixture.transport;
            let definition = FormationDefinition::from_toml(
                "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
            )
            .unwrap();
            let team_a = RunId("owned-window-a".into());
            let team_b = RunId("owned-window-b".into());
            for (team, launch) in [(&team_a, &a), (&team_b, &b)] {
                let session = session(launch);
                transport
                    .lifecycle
                    .start_with_seating(
                        &SeatingCommand {
                            run: team,
                            command_id: &format!("start-{}", team.0),
                            occurred_at: 1,
                            actor: &SeatingActor::Operator {
                                operator_id: "owner".into(),
                            },
                        },
                        InitialSeating {
                            start: RunStart {
                                definition: definition.clone(),
                                definition_digest: "fixture".into(),
                                azami_version: "test".into(),
                                policy_version: "1".into(),
                                enrolled_create: None,
                            },
                            operator_id: "owner".into(),
                            communication_tag: None,
                            source_run: None,
                            seats: vec![SeatingChange::Add {
                                role: RoleId("lead".into()),
                                member: MemberId("leader".into()),
                                binding: SeatBinding {
                                    node_id: "node".into(),
                                    pane_id: PANE.into(),
                                    session_id: session.clone(),
                                    window_id: None,
                                },
                            }],
                        },
                        |_| true,
                    )
                    .await
                    .unwrap();
                transport
                    .storage
                    .remember_direct_window("node", PANE, &session, WINDOW)
                    .await
                    .unwrap();
            }
            transport.connections.connect(
                "node",
                "generation",
                WorkerResources::default(),
                [
                    WORKER_OBSERVATIONS_CAPABILITY,
                    WORKER_DIRECT_DELIVERY_CAPABILITY,
                    azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY,
                    azami_protocol::WORKER_OWNED_MESSAGE_CAPABILITY,
                ]
                .map(str::to_owned)
                .into(),
            );
            fixture
                .rpc("WorkerService/ReportObservations", "directory-worker")
                .body(
                    encode_proto(&ReportObservationsRequest {
                        connection_generation: "generation".into(),
                        sequence: 1,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: vec![ObservedPane {
                                    pane_id: PANE.into(),
                                    window_id: Some(WINDOW.into()),
                                    session: ObservedSession {
                                        session_id: session(&c),
                                        agent_runtime_id: Some("codex".into()),
                                        owned_launch: OwnedLaunchObservation {
                                            launch_id: c.clone(),
                                            provider: OwnedLaunchProvider::Codex.into(),
                                            message_delivery_supported: true,
                                            ended_launch_id: Some(b.clone()),
                                            ..Default::default()
                                        }
                                        .into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                }],
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let pending = SeatBinding {
                node_id: "node".into(),
                pane_id: PANE.into(),
                session_id: String::new(),
                window_id: Some(WINDOW.into()),
            };
            assert!(transport.connections.window_session_is_current(
                &pending,
                "generation",
                &session(&c),
            ));
            assert!(!transport.connections.window_session_is_current(
                &pending,
                "generation",
                &session(&b),
            ));
            assert!(!transport.connections.window_session_is_current(
                &SeatBinding {
                    window_id: Some("different-window".into()),
                    ..pending
                },
                "generation",
                &session(&c),
            ));
            for (team, launch) in [(&team_a, &a), (&team_b, &c)] {
                let seats = transport.storage.direct_seats_for_team(team).await.unwrap();
                let events: Vec<_> = transport
                    .storage
                    .read_run_events(team)
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|event| event.entry.event)
                    .collect();
                let run = azami_formation::Run::replay(&events).unwrap();
                let member = run.seat_binding(&MemberId("leader".into())).unwrap();
                assert_eq!(member.session_id, session(launch), "{}", team.0);
                assert_eq!(seats["leader"].2.as_deref(), Some(WINDOW));
            }
        })
        .await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_verified_window_rebinds_its_member_and_open_task() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_observed_rebind(database.url()).await;
}

#[tokio::test]
async fn sqlite_reseats_the_same_conversation_after_reboot() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_reseat_after_reboot(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_reseats_the_same_conversation_after_reboot() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_reseat_after_reboot(database.url()).await;
}

async fn exercise_reseat_after_reboot(url: &str) {
    use azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES;
    use futures_util::{FutureExt as _, StreamExt as _};

    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            let transport = &fixture.transport;
            let store = &transport.storage;
            let connect = |generation: &str| {
                transport.connections.connect(
                    "node",
                    generation,
                    WorkerResources::default(),
                    [
                        WORKER_OBSERVATIONS_CAPABILITY,
                        WORKER_DIRECT_DELIVERY_CAPABILITY,
                    ]
                    .into_iter()
                    .chain(WORKER_NATIVE_INPUT_CAPABILITIES.iter().copied())
                    .map(str::to_owned)
                    .collect(),
                );
            };
            let session = |id: &str| serde_json::json!(["native:claude", "claude", id]).to_string();
            let pane = |pane: &str, conversation: &str, window: &str| ObservedPane {
                pane_id: pane.into(),
                window_id: Some(window.into()),
                session: ObservedSession {
                    session_id: session(conversation),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            let observe = async |generation: &str, sequence, panes| {
                fixture
                    .rpc("WorkerService/ReportObservations", "directory-worker")
                    .body(
                        encode_proto(&ReportObservationsRequest {
                            connection_generation: generation.into(),
                            sequence,
                            report: Some(report_observations_request::Report::Snapshot(Box::new(
                                ObservationSnapshot {
                                    panes,
                                    ..Default::default()
                                },
                            ))),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
            };
            for (target, window) in [
                ("rebooted", "original-window"),
                ("occupied", "visible-window"),
                ("different", "different-original-window"),
                ("absent", "absent-window"),
            ] {
                fixture
                    .seed_at_session(target, "owner", &session(target))
                    .await;
                store
                    .remember_direct_window("node", target, &session(target), window)
                    .await
                    .unwrap();
            }
            connect("before-reboot");
            observe(
                "before-reboot",
                1,
                vec![pane("rebooted", "rebooted", "original-window")],
            )
            .await
            .error_for_status()
            .unwrap();
            let run = RunId("rebooted".into());
            let member = MemberId("leader".into());
            let message = write_window_message(
                fixture,
                &run,
                &member,
                ("rebooted", &session("rebooted")),
                "Deliver after reboot",
            )
            .await;
            let placement = store.direct_seats_for_team(&run).await.unwrap()["leader"].clone();

            connect("after-reboot");
            let mut offers = transport
                .connections
                .subscribe("node", "after-reboot")
                .unwrap();
            let snapshot = vec![
                pane("rebooted", "rebooted", "new-window"),
                pane("tty:rebooted", "rebooted", "tty:rebooted"),
                pane("occupied", "occupied", "unverified-replacement"),
                pane("elsewhere", "another-conversation", "visible-window"),
                pane("different", "new-conversation", "different-new-window"),
            ];
            assert!(
                !observe("before-reboot", 2, snapshot.clone())
                    .await
                    .status()
                    .is_success()
            );
            assert_eq!(
                store.direct_seats_for_team(&run).await.unwrap()["leader"],
                placement
            );
            azami_storage::test_fixtures::with_fixture_writer_lock(store, async {
                use azami_protocol::azami::v1::{
                    ReportObservationsRequestOwnedView, WorkerService as _,
                };
                use connectrpc::{RequestContext, ServiceRequest};

                let mut headers = axum::http::HeaderMap::new();
                headers.insert(
                    axum::http::header::AUTHORIZATION,
                    "Bearer directory-worker".parse().unwrap(),
                );
                let mut extensions = axum::http::Extensions::new();
                extensions.insert(super::super::RequestOrigin(fixture.origin.clone()));
                let ctx = RequestContext::new(headers).with_extensions(extensions);
                let wire =
                    ReportObservationsRequestOwnedView::from_owned(&ReportObservationsRequest {
                        connection_generation: "after-reboot".into(),
                        sequence: 1,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: snapshot.clone(),
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    })
                    .unwrap();
                let report = transport.report_observations(
                    ctx,
                    ServiceRequest::from_parts(wire.view(), wire.bytes()),
                );
                let mut report = std::pin::pin!(report);
                let published = async {
                    while !transport
                        .connections
                        .direct_windows("node")
                        .is_some_and(|windows| {
                            windows
                                .get("rebooted")
                                .is_some_and(|pane| pane.window_id.as_deref() == Some("new-window"))
                        })
                    {
                        tokio::task::yield_now().await;
                    }
                };
                tokio::time::timeout(crate::HANG_GUARD, async {
                    tokio::select! {
                        () = published => {}
                        _ = &mut report => panic!("the observation must wait for the held writer"),
                    }
                })
                .await
                .expect("the observation is published before the writer is acquired");
                assert!(futures_util::poll!(&mut report).is_pending());
                // Drop the RPC while the writer is still held.
            })
            .await
            .unwrap();
            assert_eq!(
                store.direct_seats_for_team(&run).await.unwrap()["leader"],
                placement
            );
            observe("after-reboot", 1, snapshot.clone())
                .await
                .error_for_status()
                .unwrap();
            fixture
                .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
                .body(
                    encode_proto(&WorkerHeartbeatRequest {
                        connection_generation: "after-reboot".into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();

            let restored = &store.direct_seats_for_team(&run).await.unwrap()["leader"];
            assert_eq!(restored.2.as_deref(), Some("new-window"));
            assert_eq!(
                (&restored.0, &restored.1, &restored.3),
                (&placement.0, &placement.1, &placement.3),
            );
            for (team, original) in [
                ("occupied", "visible-window"),
                ("different", "different-original-window"),
            ] {
                let seats = store
                    .direct_seats_for_team(&RunId(team.into()))
                    .await
                    .unwrap();
                assert_eq!(seats["leader"].2.as_deref(), Some(original));
            }

            let offer = tokio::time::timeout(crate::HANG_GUARD, offers.next())
                .await
                .expect("the waiting Message is offered to the restored seat")
                .unwrap()
                .unwrap();
            assert_eq!(
                offer.delivery_id,
                format!("delivery:{}", message.message_id)
            );
            assert_eq!(offer.pane_id, "rebooted");
            assert_eq!(offer.expected_session_id, session("rebooted"));
            assert_eq!(offer.window_id.as_deref(), Some("new-window"));
            assert_eq!(offer.message.body, "Deliver after reboot");
            observe("after-reboot", 2, snapshot)
                .await
                .error_for_status()
                .unwrap();
            assert!(offers.next().now_or_never().is_none());
            let before = transport
                .window_seating_reads
                .load(std::sync::atomic::Ordering::Relaxed);
            for _ in 0..3 {
                fixture
                    .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
                    .body(
                        encode_proto(&WorkerHeartbeatRequest {
                            connection_generation: "after-reboot".into(),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
            }
            let reads = transport
                .window_seating_reads
                .load(std::sync::atomic::Ordering::Relaxed)
                - before;
            assert_eq!(
                reads, 3,
                "each heartbeat checks the seats once to recover interrupted reports"
            );
            // The replacement has not changed. Removing the old window
            // elsewhere is what now makes its restoration eligible.
            observe(
                "after-reboot",
                3,
                vec![
                    pane("rebooted", "rebooted", "new-window"),
                    pane("occupied", "occupied", "unverified-replacement"),
                    pane("different", "new-conversation", "different-new-window"),
                ],
            )
            .await
            .error_for_status()
            .unwrap();
            let seats = store
                .direct_seats_for_team(&RunId("occupied".into()))
                .await
                .unwrap();
            assert_eq!(seats["leader"].2.as_deref(), Some("unverified-replacement"));
        })
        .await;
}

#[tokio::test]
async fn sqlite_reseat_preserves_inflight_message_evidence() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_reseat_inflight(database.url(), true).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_reseat_preserves_inflight_message_evidence() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_reseat_inflight(database.url(), true).await;
}

#[tokio::test]
async fn sqlite_reseat_accepts_late_handoff_from_the_original_offer() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_reseat_inflight(database.url(), false).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_reseat_accepts_late_handoff_from_the_original_offer() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_reseat_inflight(database.url(), false).await;
}

async fn exercise_reseat_inflight(url: &str, reconnect: bool) {
    use azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES;
    use azami_protocol::azami::v1::{
        DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage,
        RecordDeliveryReceiptRequest, RecordDeliveryReceiptResponse,
    };
    use azami_storage::messages::{DirectMessageOutcome, DirectWindowKind};
    use futures_util::{FutureExt as _, StreamExt as _};

    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            let transport = &fixture.transport;
            let storage = &transport.storage;
            let member = MemberId("leader".into());
            let connect = |generation: &str| {
                transport.connections.connect(
                    "node",
                    generation,
                    WorkerResources::default(),
                    [
                        WORKER_OBSERVATIONS_CAPABILITY,
                        WORKER_DIRECT_DELIVERY_CAPABILITY,
                    ]
                    .into_iter()
                    .chain(WORKER_NATIVE_INPUT_CAPABILITIES.iter().copied())
                    .map(str::to_owned)
                    .collect(),
                );
            };
            // In the reconnect case the adapter's IDs can legitimately coincide.
            let old_window = if reconnect { "recipient" } else { "old-window" };
            for (target, window) in [("sender", "sender-window"), ("recipient", old_window)] {
                fixture.seed_at_session(target, "owner", target).await;
                storage
                    .remember_direct_window("node", target, target, window)
                    .await
                    .unwrap();
            }
            let observe = async |generation: &str, sequence, window: &str, session: &str| {
                let panes = [("sender", "sender-window"), ("recipient", window)]
                    .into_iter()
                    .map(|(target, window)| ObservedPane {
                        pane_id: target.into(),
                        window_id: Some(window.into()),
                        session: ObservedSession {
                            session_id: if target == "sender" { target } else { session }.into(),
                            agent_runtime_id: Some("claude-code".into()),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    })
                    .collect();
                fixture
                    .rpc("WorkerService/ReportObservations", "directory-worker")
                    .body(
                        encode_proto(&ReportObservationsRequest {
                            connection_generation: generation.into(),
                            sequence,
                            report: Some(report_observations_request::Report::Snapshot(Box::new(
                                ObservationSnapshot {
                                    panes,
                                    ..Default::default()
                                },
                            ))),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
            };
            connect("old");
            observe("old", 1, old_window, "recipient").await;

            // The isolated sender is the same Member on a second Team. Record
            // the messages without a subscribed Worker and claim the old offers
            // through the real storage entry point.
            let sender = RunId("sender".into());
            let recipient = RunId("recipient".into());
            let credential = digest("directory-worker");
            let binding = SeatBinding {
                node_id: "node".into(),
                pane_id: sender.0.clone(),
                session_id: sender.0.clone(),
                window_id: None,
            };
            let scope = azami_storage::messages::MessageScope {
                team: &sender,
                member: &member,
                binding: &binding,
                credential: (&fixture.origin, &credential),
                confirm_live: &|_| Ok(()),
                commit_gate: None,
            };
            let write = async |body: &str| {
                let prepared = storage
                    .prepare_message(
                        scope,
                        azami_formation::message::MessageRoute::TeamCoordinator(recipient.clone()),
                        digest(body),
                    )
                    .await
                    .unwrap();
                let written = storage
                    .submit_direct_message(scope, &prepared.command_id, body.as_bytes(), || Ok(()))
                    .await
                    .unwrap();
                format!("delivery:{}", written.receipt.id)
            };
            let claim = async |delivery: &str, reference: &str, kind| {
                storage
                    .claim_direct_offer_with_body(
                        delivery,
                        "node",
                        (None, old_window, "recipient"),
                        (&member, kind),
                        reference,
                        false,
                    )
                    .await
                    .unwrap()
                    .is_some()
            };

            let lost = write("The Worker consumed input but lost the outcome").await;
            if reconnect {
                assert!(!claim(&lost, "abc00000", DirectWindowKind::NativeTerminal).await);
            }
            let mut old_offers = transport.connections.subscribe("node", "old").unwrap();
            transport.push_direct_node("node", Some("recipient")).await;
            let old_offer = tokio::time::timeout(crate::HANG_GUARD, async {
                loop {
                    let offer = old_offers.next().await.unwrap().unwrap();
                    if offer.delivery_id == lost {
                        break offer;
                    }
                }
            })
            .await
            .expect("the Worker receives the offer whose outcome will be lost");
            assert_eq!(
                old_offer.message.body,
                "The Worker consumed input but lost the outcome"
            );
            let crashed = write("Server stopped after the claim").await;
            assert!(claim(&crashed, "abc00001", DirectWindowKind::Adapter).await);
            let safe = write("The Worker confirmed no input").await;
            assert!(claim(&safe, "abc00002", DirectWindowKind::Adapter).await);
            assert!(
                storage
                    .record_direct_message_outcome(
                        &safe,
                        "node",
                        (old_window, None),
                        (&fixture.origin, &credential),
                        DirectMessageOutcome::NotHandedOff("The Worker confirmed no input"),
                    )
                    .await
                    .unwrap()
                    .0
            );

            // Discard the live dispatch state without recording any outcome for
            // the consumed offer, as after a lost connection or Server restart.
            let mut intermediate = std::collections::HashSet::new();
            let mut offers = if reconnect {
                drop(old_offers);
                connect("reused");
                let mut wrong = transport.connections.subscribe("node", "reused").unwrap();
                observe("reused", 1, old_window, "other-conversation").await;
                transport.push_direct_node("node", None).await;
                while let Some(Some(offer)) = wrong.next().now_or_never() {
                    let offer = offer.unwrap();
                    assert_eq!(offer.pane_id, "sender");
                    assert!(!offer.retransmission);
                    assert!(intermediate.insert(offer.delivery_id.clone()));
                    assert!(offer.delivery_id.starts_with("non-delivery:"));
                }
                drop(wrong);
                connect("new");
                let offers = transport.connections.subscribe("node", "new").unwrap();
                observe("new", 1, "new-window", "recipient").await;
                transport.push_direct_node("node", None).await;
                offers
            } else {
                observe("old", 2, "new-window", "recipient").await;
                old_offers
            };

            let waiting = storage.waiting_direct_messages("node", None).await.unwrap();
            let missing_notices: Vec<_> = [&crashed, &lost]
                .into_iter()
                .filter(|unknown| {
                    let id = format!("non-delivery:{unknown}");
                    !waiting.iter().any(|row| {
                        row.delivery_id == id
                            && row
                                .notice
                                .as_ref()
                                .is_some_and(|notice| notice.input_unknown)
                    })
                })
                .collect();
            assert!(
                missing_notices.is_empty(),
                "both unresolved offers need outcome-unknown notices: {missing_notices:?}"
            );

            let mut seen = std::collections::HashSet::new();
            let remember_offer = |seen: &mut std::collections::HashSet<String>, offer: Delivery| {
                assert!(seen.insert(offer.delivery_id.clone()), "duplicate offer");
                if offer.delivery_id == safe {
                    assert_eq!(offer.window_id.as_deref(), Some("new-window"));
                    assert!(!offer.retransmission);
                    assert_eq!(offer.message.body, "The Worker confirmed no input");
                }
            };
            if !reconnect {
                // The moved Member and the notice recipient have separate dispatch wakes.
                let notices = [&crashed, &lost, &safe].map(|id| format!("non-delivery:{id}"));
                let previous_attempt = &notices[2];
                tokio::time::timeout(Duration::from_secs(5), async {
                    while !seen.contains(&safe) || notices.iter().any(|id| !seen.contains(id)) {
                        let offer = offers.next().await.unwrap().unwrap();
                        if &offer.delivery_id == previous_attempt {
                            assert!(offer.message.body.contains("The Worker confirmed no input"));
                        }
                        remember_offer(&mut seen, offer);
                    }
                })
                .await
                .expect("the safe Message and all three delivery notices must be offered");
                let (_, dispatch) = transport.connections.direct_gate("node").unwrap();
                let _completed = dispatch.lock().await;
            }
            while let Some(Some(offer)) = offers.next().now_or_never() {
                remember_offer(&mut seen, offer.unwrap());
            }
            let sent_stage = async |delivery: &str| {
                storage
                    .sent_messages(scope, false)
                    .await
                    .unwrap()
                    .messages
                    .into_iter()
                    .find(|row| delivery.strip_prefix("delivery:") == Some(&row.message_id))
                    .unwrap()
                    .stage
            };
            assert!(seen.contains(&safe));
            for unknown in [&crashed, &lost] {
                assert!(
                    !seen.contains(unknown),
                    "the uncertain body must not be sent again"
                );
                let notice = format!("non-delivery:{unknown}");
                if reconnect {
                    assert!(intermediate.contains(&notice));
                    assert!(
                        !seen.contains(&notice),
                        "an older Worker cannot check for a previous input"
                    );
                    assert_eq!(sent_stage(unknown).await, "unknown");
                } else {
                    assert!(seen.contains(&notice));
                }
            }
            if !reconnect {
                use azami_protocol::azami::v1::{
                    DirectDeliveryOutcome, DirectDeliveryRoute, ReportDirectDeliveryOutcomeRequest,
                };
                let outcome = async |reference: Option<String>, result, reason: &str| {
                    fixture
                        .rpc(
                            "DirectDeliveryService/ReportDirectDeliveryOutcome",
                            "directory-worker",
                        )
                        .body(
                            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                                delivery_id: lost.clone(),
                                connection_generation: "old".into(),
                                window_id: old_offer.window_id.clone(),
                                direct_offer_reference: reference,
                                outcome: result,
                                route: DirectDeliveryRoute::SessionSocket.into(),
                                reason: reason.into(),
                                ..Default::default()
                            })
                            .unwrap(),
                        )
                        .send()
                        .await
                        .unwrap()
                        .error_for_status()
                        .unwrap();
                };
                outcome(
                    Some("unrecognized".into()),
                    DirectDeliveryOutcome::HandedOff.into(),
                    "",
                )
                .await;
                outcome(None, DirectDeliveryOutcome::HandedOff.into(), "").await;
                outcome(
                    old_offer.direct_offer_reference.clone(),
                    DirectDeliveryOutcome::InputUnknown.into(),
                    "Late unknown",
                )
                .await;
                assert!(
                    storage
                        .waiting_direct_messages("node", None)
                        .await
                        .unwrap()
                        .iter()
                        .any(|row| row.delivery_id == lost)
                );
                outcome(
                    old_offer.direct_offer_reference.clone(),
                    DirectDeliveryOutcome::HandedOff.into(),
                    "",
                )
                .await;
                let waiting = storage.waiting_direct_messages("node", None).await.unwrap();
                let notice = format!("non-delivery:{lost}");
                assert!(
                    waiting
                        .iter()
                        .all(|row| row.delivery_id != lost && row.delivery_id != notice),
                    "the original Message must be settled and its notice must stop"
                );
                let withdrawal = tokio::time::timeout(crate::HANG_GUARD, offers.next())
                    .await
                    .expect("the offered notice is withdrawn")
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    withdrawal.action.as_known(),
                    Some(DeliveryAction::WithdrawDirect),
                    "unexpected offer {} for {}",
                    withdrawal.delivery_id,
                    withdrawal.pane_id
                );
                assert_eq!(withdrawal.delivery_id, notice);
                return;
            }

            let receipt = async |session: &str| {
                let reference = &old_offer.short_reference;
                fixture
                    .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
                    .body(
                        encode_proto(&RecordDeliveryReceiptRequest {
                            command_id: "late-original-start".into(),
                            connection_generation: Some("new".into()),
                            require_input_admission: true,
                            receipt: DeliveryReceipt {
                                delivery_id: reference.clone(),
                                stage: ReceiptStage::TurnStarted.into(),
                                source: ReceiptSource::AgentHook.into(),
                                ..Default::default()
                            }
                            .into(),
                            hook_evidence: DeliveryHookEvidence {
                                session_id: session.into(),
                                token_digest: digest(reference).to_vec(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
            };
            let count = || {
                azami_storage::test_fixtures::fixture_direct_message_receipt_count(storage, &lost)
            };
            let rejected = receipt("other-conversation").await;
            assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
            let diagnostic: serde_json::Value =
                serde_json::from_slice(&rejected.bytes().await.unwrap()).unwrap();
            assert_eq!(diagnostic["message"], "delivery_receipt_evidence_invalid");
            assert_eq!(count().await.unwrap(), 0);
            for outcome in ["started", "superseded"] {
                let accepted = receipt("recipient").await.error_for_status().unwrap();
                let accepted: RecordDeliveryReceiptResponse =
                    decode_proto(&accepted.bytes().await.unwrap()).unwrap();
                assert_eq!(accepted.event_id, format!("direct-{outcome}:{lost}"));
            }
            assert_eq!(count().await.unwrap(), 1);
            assert_eq!(sent_stage(&lost).await, "started");
            assert!(
                storage
                    .waiting_direct_messages("node", None)
                    .await
                    .unwrap()
                    .iter()
                    .all(|row| row.delivery_id != format!("non-delivery:{lost}"))
            );
        })
        .await;
}

async fn exercise_observed_rebind(url: &str) {
    use azami_formation::{RunEvent, Task, TaskId};
    use azami_protocol::{
        WORKER_DELIVERY_RECOVERY_CAPABILITY, WORKER_NATIVE_INPUT_CAPABILITIES,
        azami::v1::{
            DeliveryRecoveryOutcome, ReadInboxRequest, ReadInboxResponse,
            ReportDeliveryRecoveryRequest, ReportKind, SubmitReportRequest,
        },
    };
    use futures_util::StreamExt as _;

    Fixture::with_database(url).await.run(async |fixture| {
    let transport = &fixture.transport;
    let sweep_at = tokio::time::Instant::now() + transport.connections.lease_timeout;
    transport.connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        [
            WORKER_OBSERVATIONS_CAPABILITY,
            WORKER_DIRECT_DELIVERY_CAPABILITY,
            WORKER_DELIVERY_RECOVERY_CAPABILITY,
        ]
        .into_iter()
        .chain(WORKER_NATIVE_INPUT_CAPABILITIES.iter().copied())
        .map(str::to_owned)
        .collect(),
    );
    let session = |id: &str| serde_json::json!(["herdr:codex", "codex", id]).to_string();
    let kept = session("kept-window");
    let next = session("new-conversation");
    for pane in [
        "kept-window",
        "replaced-window",
        "unmarked-window",
        "agent-changed",
        "stopped-job",
        "foreign-child",
    ] {
        fixture.seed_at_session(pane, "owner", &session(pane)).await;
    }
    let collision = RunId("occupied-conversation-team".into());
    let actor = SeatingActor::Operator {
        operator_id: "owner".into(),
    };
    let seat = |role: &str, pane: &str, session: &str| SeatingChange::Add {
        role: RoleId(role.into()),
        member: MemberId(role.into()),
        binding: SeatBinding {
            node_id: "node".into(),
            pane_id: pane.into(),
            session_id: session.into(),
            window_id: None,
        },
    };
    transport.lifecycle.start_with_seating(
        &SeatingCommand { run: &collision, command_id: "start-occupied-conversation-team", occurred_at: 1, actor: &actor },
        InitialSeating {
            start: RunStart { definition: FormationDefinition::from_toml("version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'reader'\n").unwrap(), definition_digest: "fixture".into(), azami_version: "test".into(), policy_version: "1".into(), enrolled_create: None },
            operator_id: "owner".into(), communication_tag: None, source_run: None,
            seats: vec![seat("lead", "kept-window", &kept), seat("reader", "reader", &next)],
        }, |_| true,
    ).await.unwrap();
    let store = &transport.storage;
    let unmarked = RunId("unmarked-window".into());
    let before_unmarked = store.direct_seats_for_team(&unmarked).await.unwrap();
    assert_eq!(before_unmarked["leader"].2, None);
    for pane in [
        "kept-window",
        "replaced-window",
        "agent-changed",
        "stopped-job",
        "foreign-child",
    ] {
        store
            .remember_direct_window("node", pane, &session(pane), pane)
            .await
            .unwrap();
    }
    let observation = |pane: &str, session: &str, window: &str| ObservedPane {
        pane_id: pane.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: session.into(),
            window_rebind_verified: true,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let snapshot = async |sequence, panes| {
        fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes,
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    };
    let plain = "claude:tty:42:123:original";
    let cleared = "claude:tty:42:123:cleared";
    let native_cases = [
        ("plain", cleared, "plain", true),
        ("reused-pid", "claude:tty:42:124:cleared", "reused-pid", true),
        ("new-process", "claude:tty:43:123:cleared", "new-process", true),
        ("new-terminal", cleared, "different-terminal", true),
        ("unverified", cleared, "unverified", false),
        ("ambiguous", cleared, "ambiguous", true),
    ];
    for (pane, ..) in native_cases {
        fixture.seed_at_session(pane, "owner", plain).await;
        store.remember_direct_window("node", pane, plain, pane).await.unwrap();
    }
    let mut old_panes = vec![

        observation("kept-window", &kept, "kept-window"),
        observation(
            "replaced-window",
            &session("replaced-window"),
            "replaced-window",
        ),
    ];
    old_panes.extend(native_cases.map(|(pane, ..)| observation(pane, plain, pane)));
    snapshot(1, old_panes.clone()).await;
    let native_team = RunId("plain".into());
    let native_member = MemberId("leader".into());
    for pane in ["unverified", "ambiguous"] {
        let run = RunId(pane.into());
        transport.lifecycle.create_task_with_fenced_delivery_ordered(&RunCommand { run: &run, command_id: &format!("task-before-clear-{pane}"), occurred_at: 2 }, &RunPrincipal {
                placement_event: None,
                run: run.clone(),
                role: RoleId("lead".into()),
                member: native_member.clone(),
                binding: SeatBinding {
                    node_id: "node".into(), pane_id: pane.into(), session_id: plain.into(), window_id: None,
                },
            }, Task {
                id: TaskId(format!("task:before-clear-{pane}")),
                member: native_member.clone(),
                summary: "Finish after the conversation is verified".into(),
                touching: vec![],
                acceptance: vec!["Return a result".into()],
            }, azami_storage::TaskOfferChecks::default(), |_, _| Ok(("generation".into(), true))).await.unwrap();
    }
    let native_message = write_window_message(
        fixture, &native_team, &native_member, ("plain", plain), "A late native receipt",
    ).await;
    let native_delivery = format!("delivery:{}", native_message.message_id);
    assert_eq!(
        store.claim_direct_offer(&native_delivery, "node", "plain", plain, &native_member, "10000011")
            .await.unwrap(),
        Some(("10000011".into(), false))
    );
    let waiting_message = write_window_message(
        fixture, &native_team, &native_member, ("plain", plain), "Waiting for the new conversation",
    ).await;
    let waiting_delivery = format!("delivery:{}", waiting_message.message_id);
    assert_eq!(
        store.claim_direct_offer(&waiting_delivery, "node", "plain", plain, &native_member, "10000013")
            .await.unwrap(),
        Some(("10000013".into(), false))
    );
    let stalled = write_window_message(
        fixture, &RunId("unverified".into()), &native_member, ("unverified", plain), "Waiting without a verified replacement",
    ).await;
    let stalled_delivery = format!("delivery:{}", stalled.message_id);
    assert_eq!(
        store.claim_direct_offer(&stalled_delivery, "node", "unverified", plain, &native_member, "10000014").await.unwrap(),
        Some(("10000014".into(), false))
    );
    assert_eq!(
        store.record_direct_message_outcome(
            &stalled_delivery, "node", ("unverified", None), (&fixture.origin, &digest("directory-worker")),
            azami_storage::messages::DirectMessageOutcome::BeforeClaudeRebind,
        ).await.unwrap(),
        (true, None, false),
    );
    let blocked_task = TaskId("task:blocked-by-occupied-conversation".into());
    let lead = MemberId("lead".into());
    let blocked_binding = SeatBinding {
        node_id: "node".into(),
        pane_id: "kept-window".into(),
        session_id: kept.clone(),
        window_id: None,
    };
    store
        .append_task_fenced_delivery_ordered(&azami_storage::NewLedgerEvent {
                event_id: "task-before-window-collision".into(),
                occurred_at: super::now_ms().unwrap(),
                source_at: None,
                actor: azami_storage::LedgerActor {
                    member: Some(lead.clone()),
                    role: Some(RoleId("lead".into())),
                    session_id: Some(kept.clone()),
                    ..Default::default()
                },
                node_id: Some("node".into()),
                command_id: Some("task-before-window-collision".into()),
                causation_id: None,
                event: RunEvent {
                    run: collision.clone(),
                    transition: RunTransition::IssueTask {
                        by: lead.clone(),
                        task: Task {
                            id: blocked_task.clone(),
                            member: lead.clone(),
                            summary: "Stay at the original seat".into(),
                            touching: vec![],
                            acceptance: vec!["Keep the seat".into()],
                        },
                    },
                },
            }, &blocked_binding, azami_storage::TaskOfferChecks::default(), |_, _| Ok(("generation".into(), true)))
        .await
        .unwrap();
    let old = fixture
        .credential_for("kept-window", "leader", "kept-window", &kept)
        .await;
    let run = RunId("kept-window".into());
    let recipient = MemberId("leader".into());
    let deliveries = ["never offered", "definitively refused", "outcome unknown"];
    let mut messages = Vec::new();
    for body in deliveries {
        let message =
            write_window_message(fixture, &run, &recipient, ("kept-window", &kept), body).await;
        messages.push(format!("delivery:{}", message.message_id));
    }
    let claim = async |delivery: &str, session: &str, reference: &str| {
        store
            .claim_direct_offer(
                delivery,
                "node",
                "kept-window",
                session,
                &recipient,
                reference,
            )
            .await
            .unwrap()
    };
    assert_eq!(claim(&messages[0], &next, "10000001").await, None);
    assert_eq!(
        claim(&messages[1], &kept, "10000002").await,
        Some(("10000002".into(), false))
    );
    assert_eq!(
        claim(&messages[2], &kept, "10000003").await,
        Some(("10000003".into(), false))
    );
    let (_, placement) = store
        .read_rebind_placement(
            &run,
            &azami_storage::RebindAuthority::Owner("owner"),
            &recipient,
        )
        .await
        .unwrap();
    for (index, outcome) in [
        (
            1,
            azami_storage::messages::DirectMessageOutcome::NotHandedOff(
                "The old conversation ended before input.",
            ),
        ),
        (
            2,
            azami_storage::messages::DirectMessageOutcome::InputUnknown(
                "The old conversation did not confirm input.",
            ),
        ),
    ] {
        let (recorded, _, _) = store
            .record_direct_message_outcome(
                &messages[index],
                "node",
                ("kept-window", Some(&placement)),
                (&fixture.origin, &digest("directory-worker")),
                outcome,
            )
            .await
            .unwrap();
        assert!(recorded);
    }
    let task = TaskId("task:task-before-window-change".into());
    store
        .append_task_fenced_delivery_ordered(&azami_storage::NewLedgerEvent {
                event_id: "task-before-window-change".into(),
                occurred_at: super::now_ms().unwrap(),
                source_at: None,
                actor: azami_storage::LedgerActor {
                    member: Some(recipient.clone()),
                    role: Some(RoleId("lead".into())),
                    session_id: Some(kept.clone()),
                    ..Default::default()
                },
                node_id: Some("node".into()),
                command_id: Some("task-before-window-change".into()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::IssueTask {
                        by: recipient.clone(),
                        task: Task {
                            id: task.clone(),
                            member: recipient.clone(),
                            summary: "Read after switching conversations".into(),
                            touching: vec![],
                            acceptance: vec!["Report from the current conversation".into()],
                        },
                    },
                },
            }, &blocked_binding, azami_storage::TaskOfferChecks::default(), |_, _| Ok(("generation".into(), true)))
        .await
        .unwrap();
    let mut next_panes = vec![
        observation("kept-window", &next, "kept-window"),
        observation(
            "replaced-window",
            &session("replacement-conversation"),
            "replacement-window",
        ),
        observation(
            "unmarked-window",
            &session("no-proof-conversation"),
            "newly-observed-window",
        ),
    ];
    next_panes.push(observation(
        "agent-changed",
        &serde_json::json!(["herdr:claude", "claude", "next"]).to_string(),
        "agent-changed",
    ));
    let mut stopped = observation("stopped-job", &session("next-stopped-job"), "stopped-job");
    stopped
        .session
        .as_option_mut()
        .unwrap()
        .window_rebind_verified = false;
    next_panes.push(stopped);
    let mut child_report = observation("foreign-child", &session("child-home"), "foreign-child");
    child_report
        .session
        .as_option_mut()
        .unwrap()
        .window_rebind_verified = false;
    next_panes.push(child_report);
    next_panes.extend(native_cases.map(|(pane, session, window, verified)| {
        let mut observed = observation(pane, session, window);
        observed.session.as_option_mut().unwrap().window_rebind_verified = verified;
        observed
    }));
    next_panes.push(observation("other-target", cleared, "ambiguous"));
    if url.starts_with("sqlite:") {
        azami_storage::test_fixtures::reject_fixture_observed_rebind(store, true)
            .await
            .unwrap();
    }
    snapshot(2, next_panes.clone()).await;
    if url.starts_with("sqlite:") {
        let history = store.read_run_events(&run).await.unwrap();
        assert!(!history.iter().any(|row| matches!(
            row.entry.event.transition,
            RunTransition::MemberRebound { .. }
        )));
        azami_storage::test_fixtures::reject_fixture_observed_rebind(store, false)
            .await
            .unwrap();
        fixture
            .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
            .body(
                encode_proto(&WorkerHeartbeatRequest {
                    connection_generation: "generation".into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    snapshot(3, next_panes).await;
    for pane in ["unverified", "ambiguous"] {
        let projection = transport.lifecycle.load_run(&RunId(pane.into())).await.unwrap().unwrap();
        let predecessor = DeliveryId(format!("delivery:task-before-clear-{pane}"));
        assert!(
            projection.delivery_successor(&predecessor).is_none(),
            "{pane}: only a verified clear may transfer the open Task",
        );
    }
    for (pane, ..) in native_cases {
        let history = store.read_run_events(&RunId(pane.into())).await.unwrap();
        let rebound = history.iter().filter(|row| matches!(
            row.entry.event.transition, RunTransition::MemberRebound { .. }
        )).count();
        assert_eq!(rebound, usize::from(pane == "plain"), "{pane}");
    }
    let worker_digest = digest("directory-worker");
    assert_eq!(
        store.record_direct_message_outcome(
            &waiting_delivery, "node", ("plain", None), (&fixture.origin, &worker_digest),
            azami_storage::messages::DirectMessageOutcome::BeforeClaudeRebind,
        ).await.unwrap(),
        (true, None, false),
    );
    assert_eq!(
        azami_storage::test_fixtures::fixture_direct_message_notice_count(store, &waiting_delivery)
            .await.unwrap(),
        0
    );
    assert_eq!(
        store.claim_direct_offer(&waiting_delivery, "node", "plain", cleared, &native_member, "10000012")
            .await.unwrap(),
        Some(("10000012".into(), false))
    );
    assert_eq!(store.record_direct_start(
        &digest("10000012"), "node", "cleared", (&fixture.origin, &worker_digest), |_| Some(cleared.into()),
    ).await.unwrap(), Some((waiting_delivery.clone(), true)));
    assert_eq!(transport.connections.workers_with_direct_lease(sweep_at), Some(vec!["node".into()]));
    let sweep = || transport.sweep_disconnected_messages(sweep_at);
    let notice_count = |delivery| azami_storage::test_fixtures::fixture_direct_message_notice_count(store, delivery);
    sweep().await;
    assert_eq!(notice_count(&stalled_delivery).await.unwrap(), 0);
    azami_storage::test_fixtures::age_fixture_direct_outcome(store, &stalled_delivery).await.unwrap();
    for _ in 0..2 {
        sweep().await;
        assert_eq!(notice_count(&stalled_delivery).await.unwrap(), 1);
        assert_eq!(notice_count(&waiting_delivery).await.unwrap(), 0);
    }
    assert_eq!(azami_storage::test_fixtures::fixture_direct_message_receipt_count(store, &waiting_delivery).await.unwrap(), 1);
    let reference = digest("10000011");
    let credential = digest("directory-worker");
    let receipt = async |node: &str, session: &str| {
        store.record_direct_start(&reference, node, session, (&fixture.origin, &credential), |_| {
            Some(cleared.into())
        }).await
    };
    for (node, session) in [("another-node", "original"), ("node", "cleared"), ("node", "foreign")] {
        assert!(matches!(receipt(node, session).await, Err(azami_storage::messages::MessageError::Source)));
    }
    for _ in 0..2 {
        assert_eq!(receipt("node", "original").await.unwrap(), Some((native_delivery.clone(), true)));
    }
    assert_eq!(
        azami_storage::test_fixtures::fixture_direct_message_receipt_count(store, &native_delivery)
            .await.unwrap(), 1
    );
    assert_eq!(
        claim(&messages[0], &next, "10000004").await,
        Some(("10000004".into(), false))
    );
    assert_eq!(
        claim(&messages[1], &next, "10000005").await,
        Some(("10000005".into(), false))
    );
    assert_eq!(claim(&messages[2], &next, "10000006").await, None);
    let notices = store
        .message_notice_candidates("node", "generation")
        .await
        .unwrap();
    assert_eq!(
        notices
            .iter()
            .filter(|notice| notice.team == run && notice.continuation.is_some())
            .count(),
        1
    );
    let history = store
        .read_run_events(&RunId("kept-window".into()))
        .await
        .unwrap();
    assert_eq!(
        history
            .iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::MemberRebound { .. }
            ))
            .count(),
        1
    );
    let successor = history
        .iter()
        .position(|row| {
            matches!(
                &row.entry.event.transition,
                RunTransition::RegisterReboundDelivery { destination, before_admission: true, .. }
                    if destination.session_id == next
            )
        })
        .unwrap();
    let RunTransition::RegisterReboundDelivery { predecessor, .. } =
        &history[successor].entry.event.transition
    else {
        unreachable!()
    };
    assert!(
        history[..successor]
            .iter()
            .any(|row| row.schema_version == 1
                && matches!(
                    &row.entry.event.transition,
                    RunTransition::DeferDelivery { delivery, .. } if delivery == predecessor
                )),
        "the predecessor must have a v1 deferral before the rebound: {:#?}",
        history
            .iter()
            .map(|row| &row.entry.event.transition)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        store.direct_seats_for_team(&unmarked).await.unwrap(),
        before_unmarked,
        "a verified observation of another conversation must not fill the missing window ID"
    );
    let (unmarked_run, _) = store
        .read_rebind_placement(
            &unmarked,
            &azami_storage::RebindAuthority::Owner("owner"),
            &MemberId("leader".into()),
        )
        .await
        .unwrap();
    assert_eq!(
        unmarked_run
            .seat_binding(&MemberId("leader".into()))
            .unwrap()
            .session_id,
        session("unmarked-window")
    );
    for pane in [
        "replaced-window",
        "unmarked-window",
        "agent-changed",
        "stopped-job",
        "foreign-child",
        &collision.0,
    ] {
        let rows = store.read_run_events(&RunId(pane.into())).await.unwrap();
        assert!(!rows.iter().any(|row| matches!(
            row.entry.event.transition,
            RunTransition::MemberRebound { .. }
        )));
    }
    let waiting = store
        .waiting_direct_messages_for_window("node", Some("kept-window"), Some("kept-window"))
        .await
        .unwrap();
    assert_eq!(
        waiting
            .ready
            .iter()
            .filter(|notice| notice.recipient.team == collision
                && notice.recipient.member == lead
                && notice.delivery_id == format!("non-delivery:task-notice:{}", blocked_task.0))
            .count(),
        1
    );

    let new = fixture
        .credential_for("kept-window", "leader", "kept-window", &next)
        .await;
    let inbox = async |token: &str| {
        fixture
            .rpc("FormationService/ReadInbox", token)
            .body(
                encode_proto(&ReadInboxRequest {
                    run_id: "kept-window".into(),
                    member_id: "leader".into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let response = inbox(&new).await.error_for_status().unwrap();
    let response: ReadInboxResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert!(
        response
            .entries
            .iter()
            .any(|entry| entry.assignment_id == task.0)
    );
    // A Worker can check the new conversation, then receive exactly one
    // input offer. A different window never becomes the destination.
    let mut offers = transport.connections.recover_deliveries(
        Arc::clone(store),
        Arc::clone(&transport.lifecycle),
        "node".into(),
        "generation".into(),
        (fixture.origin.clone(), digest("directory-worker")),
        Duration::from_secs(2),
    );
    let check = tokio::time::timeout(Duration::from_secs(5), offers.next())
        .await
        .expect("the new conversation can be checked without a human rebind")
        .unwrap()
        .unwrap();
    assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert_eq!(check.assignment_id, task.0);
    assert_eq!(check.pane_id, "kept-window");
    assert_eq!(check.expected_session_id, next);
    let ready = || {
        fixture
            .rpc("WorkerService/ReportDeliveryRecovery", "directory-worker")
            .body(
                encode_proto(&ReportDeliveryRecoveryRequest {
                    delivery_id: check.delivery_id.clone(),
                    connection_generation: "generation".into(),
                    check_id: check.recovery_check_id.clone(),
                    outcome: DeliveryRecoveryOutcome::Ready.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
    };
    for _ in 0..2 {
        ready().send().await.unwrap().error_for_status().unwrap();
    }
    let offer = tokio::time::timeout(Duration::from_secs(5), offers.next())
        .await
        .expect("the new conversation receives the Task")
        .unwrap()
        .unwrap();
    assert_eq!(offer.action.as_known(), Some(DeliveryAction::HandOff));
    assert_eq!(offer.assignment_id, task.0);
    assert_eq!(offer.pane_id, "kept-window");
    assert_eq!(offer.expected_session_id, next);
    assert_eq!(offer.delivery_id, check.delivery_id);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), offers.next())
            .await
            .is_err(),
        "neither a repeated readiness result nor a different window gets a second offer"
    );
    drop(offers);
    snapshot(4, old_panes.clone()).await;
    assert!(inbox(&old).await.status().is_client_error());
    let history = store
        .read_run_events(&RunId("kept-window".into()))
        .await
        .unwrap();
    assert_eq!(
        history
            .iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::RegisterReboundDelivery { .. }
            ))
            .count(),
        2
    );
    let current = fixture
        .credential_for("kept-window", "leader", "kept-window", &kept)
        .await;
    assert!(inbox(&current).await.status().is_success());
    let body = "Read from the original window";
    let report = SubmitReportRequest {
        command_id: "report-after-window-change".into(),
        assignment_id: task.0.clone(),
        kind: ReportKind::Result.into(),
        body: body.into(),
        ..Default::default()
    };
    let intent = Intent::TaskWrite {
        task: Some(&task.0),
        kind: ReportKind::Result,
        body: body.as_bytes(),
    };
    let previous = write_for_window(
        fixture, &RunId("kept-window".into()), ("kept-window", &next),
        intent, Some(&task.0), &report.command_id, report.clone().into(),
    ).await;
    assert!(!previous.status().is_success());
    let current = write_for_window(
        fixture, &RunId("kept-window".into()), ("kept-window", &kept),
        intent, Some(&task.0), &report.command_id, report.clone().into(),
    ).await;
    assert!(current.status().is_success());

    let cleared_late = "claude:tty:42:123:cleared-after-settlement";
    let replaced_observation = old_panes.iter_mut().find(|pane| pane.pane_id == "unverified").unwrap();
    *replaced_observation = observation("unverified", cleared_late, "unverified");
    snapshot(5, old_panes).await;
    let stalled_team = RunId("unverified".into());
    let (rebound, _) = store.read_rebind_placement(
        &stalled_team, &azami_storage::RebindAuthority::Owner("owner"), &native_member,
    ).await.unwrap();
    assert_eq!(rebound.seat_binding(&native_member).unwrap().session_id, cleared_late);
    let seats = store.direct_seats_for_team(&stalled_team).await.unwrap();
    assert_eq!(seats[&native_member.0].2.as_deref(), Some("unverified"));
    assert_eq!(
        store.claim_direct_offer(&stalled_delivery, "node", "unverified", cleared_late, &native_member, "10000015")
            .await.unwrap(),
        None,
        "a settled unknown outcome must prevent another input offer after rebind",
    );
    sweep().await;
    assert_eq!(notice_count(&stalled_delivery).await.unwrap(), 1);
    }).await;
}

#[tokio::test]
async fn team_start_records_a_verified_window_without_a_delivery_subscription() {
    Fixture::sqlite(async |fixture| {
        let transport = &fixture.transport;
        transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "lead".into(),
                                window_id: Some("verified-window".into()),
                                session: ObservedSession {
                                    session_id: "lead-session".into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
        let observed = &transport.connections.picker_observations()[0];
        let reply = fixture
            .rpc("FormationService/StartRun", "directory-worker")
            .body(
                encode_proto(&StartRunRequest {
                    command_id: "verified-window-team".into(),
                    team_name: "verified-window-team".into(),
                    formation_toml:
                        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                            .into(),
                    worker_create: Some(azami_protocol::azami::v1::WorkerCreateSource {
                        pane_id: "lead".into(),
                        session_id: "lead-session".into(),
                        intent_digest: vec![0; 32],
                        ..Default::default()
                    })
                    .into(),
                    initial_seats: vec![SeatAdd {
                        role_id: "lead".into(),
                        member_id: "lead-member".into(),
                        target: SeatTarget {
                            node_id: "node".into(),
                            pane_id: "lead".into(),
                            session_id: "lead-session".into(),
                            binding_revision: observed.binding_revision.clone().unwrap(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let created: StartRunResponse = decode_proto(&reply.bytes().await.unwrap()).unwrap();
        let seats = transport
            .storage
            .direct_seats_for_team(&RunId(created.run_id))
            .await
            .unwrap();
        assert_eq!(seats["lead-member"].2.as_deref(), Some("verified-window"));
    })
    .await;
}

#[tokio::test]
async fn replacement_of_a_worker_with_thirty_open_tasks_does_not_alert() {
    sqlite_worker_replacement_and_window_loss(None).await;
}

#[tokio::test]
async fn native_window_loss_retries_on_heartbeat() {
    sqlite_worker_replacement_and_window_loss(Some(LossDuringRetry::NewClose)).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_native_window_loss_retries_on_heartbeat() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check_worker_replacement_and_window_loss(database.url(), Some(LossDuringRetry::NewClose)).await;
}

#[tokio::test]
async fn native_window_loss_survives_an_unchanged_snapshot_without_a_seat_read() {
    sqlite_worker_replacement_and_window_loss(Some(LossDuringRetry::SkippedSeatRead)).await;
}

#[tokio::test]
async fn native_window_loss_survives_a_write_failure_after_a_heartbeat_seat_read() {
    sqlite_worker_replacement_and_window_loss(Some(LossDuringRetry::WriteCompleted)).await;
}

#[tokio::test]
async fn incomplete_window_snapshot_waits_for_confirmed_loss() {
    sqlite_worker_replacement_and_window_loss(Some(LossDuringRetry::IncompleteWindowSnapshot))
        .await;
}

#[tokio::test]
async fn complete_window_snapshot_can_notify_eight_absences() {
    sqlite_worker_replacement_and_window_loss(Some(LossDuringRetry::OmittedWindows)).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_incomplete_window_snapshot_waits_for_confirmed_loss() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check_worker_replacement_and_window_loss(
        database.url(),
        Some(LossDuringRetry::IncompleteWindowSnapshot),
    )
    .await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LossDuringRetry {
    NewClose,
    SkippedSeatRead,
    WriteCompleted,
    IncompleteWindowSnapshot,
    OmittedWindows,
}

async fn sqlite_worker_replacement_and_window_loss(race: Option<LossDuringRetry>) {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    check_worker_replacement_and_window_loss(sqlite_fixture.url(), race).await;
    sqlite_fixture
        .close()
        .expect("remove the closed SQLite fixture");
}

async fn check_worker_replacement_and_window_loss(url: &str, race: Option<LossDuringRetry>) {
    use azami_application::RunCommand;
    use azami_formation::{Task, TaskId};
    use azami_protocol::azami::v1::DeliveryAction;

    Fixture::with_notice_renderer(
        url,
        Some(|tag, _, member, _, tasks| {
            assert_eq!(tag, Some("ja"));
            Some(format!(
                "Azami window notice for {}: {}",
                member.0, tasks[0].0
            ))
        }),
    )
    .await
    .run(async |fixture| {
        let lifecycle = &fixture.transport.lifecycle;
        let run = RunId("run:window-loss-fixture".into());
        let actor = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        let mut formation = String::from("version = 1\nid = 'team'\ncoordinator = 'lead'\n");
        let native = "tty:boot:8801:a:44";
        let mut seats = Vec::new();
        let mut panes = Vec::new();
        for label in std::iter::once("lead".into()).chain((0..30).map(|i| format!("work-{i}"))) {
            use std::fmt::Write as _;

            writeln!(formation, "[[roles]]\nid = '{label}'").unwrap();
            let (pane, window) = if label == "work-2" {
                (native.to_owned(), native.to_owned())
            } else {
                (label.clone(), format!("window-{label}"))
            };
            let session = match label.as_str() {
                "lead" => "lead-session".to_owned(),
                "work-29" => String::new(),
                _ => format!("session-{label}"),
            };
            seats.push(SeatingChange::Add {
                role: RoleId(label.clone()),
                member: MemberId(label.clone()),
                binding: SeatBinding {
                    node_id: "node".into(),
                    pane_id: pane.clone(),
                    session_id: session.clone(),
                    window_id: Some(window.clone()),
                },
            });
            panes.push(ObservedPane {
                target_kind: if label == "work-2" {
                    azami_protocol::azami::v1::ObservedTargetKind::NativeTerminal
                } else {
                    azami_protocol::azami::v1::ObservedTargetKind::Adapter
                }
                .into(),
                pane_id: pane,
                window_id: Some(window),
                session: (!session.is_empty())
                    .then_some(ObservedSession {
                        session_id: session,
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            });
        }
        formation.push_str("[[roles]]\nid = 'late'\n");
        let (_, lead, binding) = seats[0].placement().unwrap();
        let principal = RunPrincipal {
            run: run.clone(),
            member: lead.clone(),
            role: RoleId("lead".into()),
            binding: binding.clone(),
            placement_event: None,
        };
        lifecycle
            .start_named_with_admission(
                &SeatingCommand {
                    run: &run,
                    command_id: "start-window-loss-fixture",
                    occurred_at: 1,
                    actor: &actor,
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(&formation).unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "test".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: Some("ja".into()),
                    source_run: None,
                    seats,
                },
                azami_formation::TeamName::parse("window-loss-fixture").unwrap(),
                None,
                azami_storage::SeatingAdmission::new(|_| true),
            )
            .await
            .unwrap();
        for index in 0..30 {
            if index == 3 && race == Some(LossDuringRetry::IncompleteWindowSnapshot) {
                continue;
            }
            let command = format!("loss-work-{index}");
            lifecycle
                .create_task(
                    &RunCommand {
                        run: &run,
                        command_id: &command,
                        occurred_at: i64::from(index) + 2,
                    },
                    &principal,
                    Task {
                        id: TaskId(format!("task:{command}")),
                        member: MemberId(format!("work-{index}")),
                        summary: "Continue the assigned work".into(),
                        touching: Vec::new(),
                        acceptance: vec!["Report the result".into()],
                    },
                )
                .await
                .unwrap();
        }

        let connect = |generation: &str| {
            let connections = &fixture.transport.connections;
            let mut capabilities = vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ];
            if race == Some(LossDuringRetry::IncompleteWindowSnapshot) {
                capabilities.extend(
                    azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
                        .into_iter()
                        .chain([azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY])
                        .map(str::to_owned),
                );
            }
            connections.connect("node", generation, WorkerResources::default(), capabilities);
            connections.subscribe("node", generation).unwrap()
        };
        let report_observation =
            async |generation: &str, sequence, report, native_window_closed| {
                fixture
                    .rpc("WorkerService/ReportObservations", "directory-worker")
                    .body(
                        encode_proto(&ReportObservationsRequest {
                            connection_generation: generation.into(),
                            sequence,
                            report: Some(report),
                            native_window_closed,
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap_or_else(|error| {
                        panic!("Observation {generation}/{sequence} did not return: {error}")
                    })
                    .error_for_status()
                    .expect("Observation returned a rejected status");
            };
        let observe = async |generation: &str, sequence, report| {
            report_observation(generation, sequence, report, false).await;
        };
        let snapshot = |panes| {
            report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                panes,
                ..Default::default()
            }))
        };
        let pending = async || {
            fixture
                .transport
                .storage
                .waiting_direct_messages("node", Some("lead"))
                .await
                .unwrap()
        };

        let original = connect("original");
        observe("original", 1, snapshot(panes.clone())).await;
        if race == Some(LossDuringRetry::OmittedWindows) {
            panes.drain(4..12);
            observe("original", 2, snapshot(panes)).await;
            let count = tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let count = pending().await.len();
                    if count >= 8 {
                        break count;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("a complete layout confirms all eight absences");
            assert_eq!(count, 8);
            return;
        }
        if race == Some(LossDuringRetry::IncompleteWindowSnapshot) {
            observe(
                "original",
                2,
                report_observations_request::Report::ContinuityLost(Box::new(
                    ObservationContinuityLost {
                        reason: ObservationContinuityReason::Disconnected.into(),
                        ..Default::default()
                    },
                )),
            )
            .await;
            let mut reconnected = panes.clone();
            reconnected.drain(4..12);
            observe("original", 3, snapshot(reconnected)).await;
            assert!(
                pending().await.is_empty(),
                "a new subscription starts a baseline"
            );
            observe("original", 4, snapshot(panes.clone())).await;
            let mut unconfirmed = panes.clone();
            for pane in &mut unconfirmed[4..12] {
                pane.window_id = None;
                pane.session = Default::default();
            }
            observe("original", 5, snapshot(unconfirmed)).await;
            assert!(
                pending().await.is_empty(),
                "a partial layout proves no loss"
            );
            assert_eq!(
                fixture
                    .transport
                    .connections
                    .with_active_projection("node", |_, projection| {
                        panes[4..12].iter().all(|pane| {
                            projection.window_still_absent(5, pane.window_id.as_deref().unwrap())
                                == Some(false)
                        })
                    },),
                Some(true),
                "the partial layout does not reserve a loss notice"
            );
            let denied = &panes[4];
            let blocked = fixture
                .transport
                .connections
                .with_active_projection("node", |_, projection| {
                    projection.input_observation_pending(&denied.pane_id)
                });
            assert_eq!(blocked, Some(true), "unverified windows grant no input");
            let created = crate::run_commands::create_task_with_authority(
                lifecycle,
                &fixture.transport.connections,
                principal.clone(),
                CreateAssignmentRequest {
                    run_id: run.0.clone(),
                    command_id: "task-during-gap".into(),
                    member_id: "work-3".into(),
                    summary: "Continue after a successful inventory".into(),
                    acceptance_criteria: vec!["Report the result".into()],
                    ..Default::default()
                },
                None,
                Some(&fixture.transport),
            )
            .await
            .unwrap();
            assert_eq!(
                created.body.delivery_status.as_known(),
                Some(azami_protocol::azami::v1::TaskCreateDeliveryStatus::Deferred)
            );
            let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
            let delivery = DeliveryId("delivery:task-during-gap".into());
            assert_eq!(
                projection.current_task_delivery_deferral(&delivery),
                Some(azami_formation::DeliveryDeferralReason::ObservationUnavailable),
            );
            let destination = projection.delivery_recovery_target(&delivery).unwrap();

            // The same complete report restores seven windows and confirms one close.
            let closed = panes.remove(11);
            observe("original", 6, snapshot(panes)).await;
            let mut original = original;
            let offer = tokio::time::timeout(
                Duration::from_secs(5),
                futures_util::StreamExt::next(&mut original),
            )
            .await
            .expect("a confirmed loss must notify the coordinator")
            .unwrap()
            .unwrap();
            assert_eq!(offer.member_id, "lead");
            assert!(offer.message.body.contains(&closed.pane_id));
            assert_eq!(
                pending().await.len(),
                1,
                "only the confirmed close is recorded"
            );
            fixture
                .transport
                .connections
                .confirm_input_binding(destination, "original")
                .unwrap();
            return;
        }
        drop(original);
        let mut replacement = connect("replacement");
        observe("replacement", 1, snapshot(vec![panes[0].clone()])).await;
        let waiting = waiting_message(fixture, &run, &MemberId("work-29".into())).await;
        assert!(pending().await.is_empty(), "replacement is a new baseline");

        observe("replacement", 2, snapshot(panes.clone())).await;
        observe(
            "replacement",
            3,
            report_observations_request::Report::ContinuityLost(Box::new(
                ObservationContinuityLost {
                    reason: ObservationContinuityReason::Gap.into(),
                    ..Default::default()
                },
            )),
        )
        .await;
        observe("replacement", 4, snapshot(vec![panes[0].clone()])).await;
        assert!(
            pending().await.is_empty(),
            "a gap invalidates the comparison"
        );
        observe("replacement", 5, snapshot(panes.clone())).await;
        // A legacy Worker sends the removal before the update, in separate RPCs.
        observe(
            "replacement",
            6,
            report_observations_request::Report::PaneRemovedId("work-0".into()),
        )
        .await;
        assert!(
            pending().await.is_empty(),
            "a removal is only part of the move"
        );
        panes[1].pane_id = "moved-work-0".into();
        observe(
            "replacement",
            7,
            report_observations_request::Report::PaneUpdated(Box::new(panes[1].clone())),
        )
        .await;
        observe("replacement", 8, snapshot(panes.clone())).await;
        assert!(
            pending().await.is_empty(),
            "moving the window to another pane is not a disappearance"
        );
        // An existing pane address can be overwritten before the original window
        // has appeared at its destination, even when all updates precede removals.
        panes.swap(1, 2);
        panes[1].pane_id = "moved-work-0".into();
        panes[2].pane_id = "work-1".into();
        for (sequence, index) in [(9, 1), (10, 2)] {
            observe(
                "replacement",
                sequence,
                report_observations_request::Report::PaneUpdated(Box::new(panes[index].clone())),
            )
            .await;
            assert!(
                pending().await.is_empty(),
                "the pane addresses are being reused"
            );
        }
        observe("replacement", 11, snapshot(panes.clone())).await;
        let mut incomplete = panes.clone();
        incomplete[3].window_id = None;
        observe("replacement", 12, snapshot(incomplete.clone())).await;
        observe(
            "replacement",
            13,
            report_observations_request::Report::PaneRemovedId("work-1".into()),
        )
        .await;
        incomplete.remove(2);
        observe("replacement", 14, snapshot(incomplete.clone())).await;
        assert!(
            pending().await.is_empty(),
            "an unidentified pane can be the same window"
        );
        for index in 0..200 {
            let transient = ObservedPane {
                pane_id: "transient-pane".into(),
                window_id: Some(format!("unseated-window-{index}")),
                ..Default::default()
            };
            let mut layout = incomplete.clone();
            layout.push(transient);
            observe("replacement", 15 + index * 2, snapshot(layout)).await;
            observe("replacement", 16 + index * 2, snapshot(incomplete.clone())).await;
        }
        let closed = panes.remove(2);
        let other = panes.last_mut().unwrap();
        assert_eq!(other.pane_id, "work-29");
        other.session = ObservedSession {
            session_id: "other-session".into(),
            ..Default::default()
        }
        .into();

        let (pause, mut attempts) = tokio::sync::mpsc::unbounded_channel();
        *fixture.transport.before_window_notice_write.lock().unwrap() = Some(pause);
        let ((window, release), ()) = tokio::join!(
            async {
                eprintln!("Waiting for the window loss notice to reach its pause");
                let pause = attempts
                    .recv()
                    .await
                    .expect("window loss notice pause channel closed");
                eprintln!("Window loss notice reached its pause");
                pause
            },
            async {
                observe("replacement", 415, snapshot(panes.clone())).await;
                eprintln!("Window loss Snapshot returned");
            }
        );
        assert_eq!(window, "window-work-0", "unseated windows need no writer");
        eprintln!("Waiting for the other window's offer while the window loss notice is paused");
        let resumed = futures_util::StreamExt::next(&mut replacement)
            .await
            .expect("the other window's delivery stream closed while the notice was paused")
            .expect("the other window's offer failed while the notice was paused");
        assert_eq!(resumed.delivery_id, format!("delivery:{waiting}"));
        assert_eq!(resumed.expected_session_id, "other-session");
        assert!(pending().await.is_empty());
        release.send(()).unwrap();

        let offer = tokio::time::timeout(
            Duration::from_secs(5),
            futures_util::StreamExt::next(&mut replacement),
        )
        .await
        .expect("a confirmed loss in the current generation must notify the coordinator")
        .unwrap()
        .unwrap();
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::DirectHandOff));
        assert_eq!(offer.member_id, "lead");
        assert!(
            tokio::time::timeout(Duration::from_millis(50), attempts.recv())
                .await
                .is_err(),
            "only the seated window may reach the writer"
        );
        *fixture.transport.before_window_notice_write.lock().unwrap() = None;
        observe("replacement", 415, snapshot(panes.clone())).await;
        let mut restored = panes.clone();
        restored.push(closed);
        observe("replacement", 416, snapshot(restored)).await;
        observe("replacement", 417, snapshot(panes.clone())).await;
        panes.remove(4);
        let mut incomplete = panes.clone();
        incomplete[2].window_id = None;
        observe("replacement", 418, snapshot(incomplete)).await;
        observe(
            "replacement",
            419,
            report_observations_request::Report::ContinuityLost(Box::new(
                ObservationContinuityLost {
                    reason: ObservationContinuityReason::Gap.into(),
                    ..Default::default()
                },
            )),
        )
        .await;
        observe("replacement", 420, snapshot(panes.clone())).await;
        let messages = pending().await;
        assert_eq!(messages.len(), 1);
        assert!(messages[0].body.contains("work-0"));
        assert!(messages[0].body.contains("task:loss-work-0"));

        let removed = || report_observations_request::Report::PaneRemovedId(native.into());
        observe("replacement", 421, removed()).await;
        assert_eq!(
            pending().await.len(),
            1,
            "route loss does not confirm a terminal close"
        );
        if race == Some(LossDuringRetry::SkippedSeatRead) {
            let (pause, mut writes) = tokio::sync::mpsc::unbounded_channel();
            *fixture.transport.before_window_notice_write.lock().unwrap() = Some(pause);
            report_observation("replacement", 422, removed(), true).await;
            let (window, release) = tokio::time::timeout(Duration::from_secs(5), writes.recv())
                .await
                .expect("native notice must reserve its window and reach the writer")
                .unwrap();
            assert_eq!(window, native);
            panes.retain(|pane| pane.pane_id != native);
            assert_eq!(
                fixture
                    .transport
                    .connections
                    .with_active_projection("node", |_, projection| {
                        projection.snapshot_may_lose_window(
                            panes.iter().filter_map(|pane| pane.window_id.as_deref()),
                        )
                    }),
                Some(false),
                "the unchanged snapshot must skip the seat read",
            );
            observe("replacement", 423, snapshot(panes)).await;
            assert_eq!(pending().await.len(), 1);
            *fixture.transport.before_window_notice_write.lock().unwrap() = None;
            release.send(()).unwrap();
            let native_offer = tokio::time::timeout(
                Duration::from_secs(5),
                futures_util::StreamExt::next(&mut replacement),
            )
            .await
            .expect("the unchanged snapshot must preserve the in-flight native notice")
            .unwrap()
            .unwrap();
            assert_eq!(native_offer.member_id, "lead");
            assert!(native_offer.message.body.contains("task:loss-work-2"));
            assert_eq!(pending().await.len(), 2, "one notice per lost window");
            return;
        }
        let storage = &fixture.transport.storage;
        azami_storage::test_fixtures::hide_fixture_seated_windows(storage, true).await;
        report_observation("replacement", 422, removed(), true).await;
        azami_storage::test_fixtures::hide_fixture_seated_windows(storage, false).await;
        assert_eq!(pending().await.len(), 1, "only the Herdr notice exists");
        panes.retain(|pane| pane.pane_id != native);
        let heartbeat = async |bearer: &str, generation: &str| {
            fixture
                .rpc("WorkerService/WorkerHeartbeat", bearer)
                .body(
                    encode_proto(&WorkerHeartbeatRequest {
                        connection_generation: generation.into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        };
        if let Some(race) = race {
            azami_storage::test_fixtures::seed_enrolled_worker(
                storage,
                "other-node",
                &fixture.origin,
                &digest("other-worker"),
            )
            .await
            .unwrap();
            fixture.transport.connections.connect(
                "other-node",
                "other-generation",
                WorkerResources::default(),
                Default::default(),
            );
            let late = "tty:boot:8802:a:45";
            let connections = &fixture.transport.connections;
            let register_late_close = async || {
                observe(
                    "replacement",
                    423,
                    report_observations_request::Report::PaneUpdated(Box::new(ObservedPane {
                        pane_id: late.into(),
                        window_id: Some(late.into()),
                        target_kind: azami_protocol::azami::v1::ObservedTargetKind::NativeTerminal
                            .into(),
                        session: Some(ObservedSession {
                            session_id: "late-session".into(),
                            ..Default::default()
                        })
                        .into(),
                        ..Default::default()
                    })),
                )
                .await;
                connections
                    .report_observations(
                        "node",
                        ReportObservationsRequest {
                            connection_generation: "replacement".into(),
                            sequence: 424,
                            report: Some(report_observations_request::Report::PaneRemovedId(
                                late.into(),
                            )),
                            native_window_closed: true,
                            ..Default::default()
                        },
                    )
                    .unwrap();
            };
            let seat_late = async || {
                let changes = [SeatingChange::Add {
                    role: RoleId("late".into()),
                    member: MemberId("late".into()),
                    binding: SeatBinding {
                        node_id: "node".into(),
                        pane_id: late.into(),
                        window_id: Some(late.into()),
                        session_id: "late-session".into(),
                    },
                }];
                let revision = storage
                    .with_run_history(&run, |run, _| run.seating_revision(&changes))
                    .await
                    .unwrap()
                    .unwrap();
                lifecycle
                    .apply_seating_plan(
                        &SeatingCommand {
                            run: &run,
                            command_id: "seat-after-retry-read",
                            occurred_at: 40,
                            actor: &actor,
                        },
                        &revision,
                        &changes,
                        |_| true,
                    )
                    .await
                    .unwrap();
                lifecycle
                    .create_task(
                        &RunCommand {
                            run: &run,
                            command_id: "loss-late",
                            occurred_at: 41,
                        },
                        &principal,
                        Task {
                            id: TaskId("task:loss-late".into()),
                            member: MemberId("late".into()),
                            summary: "Continue the assigned work".into(),
                            touching: Vec::new(),
                            acceptance: vec!["Report the result".into()],
                        },
                    )
                    .await
                    .unwrap();
            };
            let reserve_late_notice = async || {
                register_late_close().await;
                let revision = connections
                    .with_active_projection("node", |_, projection| {
                        projection.window_loss_revision()
                    })
                    .unwrap();
                let seated = storage.seated_window_ids("node").await.unwrap();
                let windows = connections
                    .reconcile_window_report(
                        "node",
                        "replacement",
                        424,
                        WindowLossSeatRead::Read {
                            revision,
                            windows: &seated,
                        },
                    )
                    .unwrap();
                assert_eq!(windows, [late]);
                windows
            };
            // Leave the close reserved while the Heartbeat reads. Its writer
            // will fail and return it without advancing the observation.
            let in_flight = if race == LossDuringRetry::WriteCompleted {
                seat_late().await;
                Some(reserve_late_notice().await)
            } else {
                None
            };
            let (pause, mut reads) = tokio::sync::mpsc::unbounded_channel();
            *fixture.transport.before_window_notice_read.lock().unwrap() = Some(pause);
            let (pause, stale_read) = tokio::sync::oneshot::channel();
            *fixture.transport.after_window_notice_read.lock().unwrap() = Some(pause);
            let heartbeat_returned = tokio::sync::Notify::new();
            tokio::join!(
                async {
                    heartbeat("directory-worker", "replacement").await;
                    heartbeat_returned.notify_one();
                },
                async {
                    let (node, release) =
                        tokio::time::timeout(Duration::from_secs(5), reads.recv())
                            .await
                            .expect("the native loss retry must reach the seat read")
                            .unwrap();
                    assert_eq!(node, "node");
                    tokio::time::timeout(
                        crate::HANG_GUARD,
                        heartbeat("other-worker", "other-generation"),
                    )
                    .await
                    .expect("another Node's heartbeat must pass while the seat read is paused");
                    tokio::time::timeout(crate::HANG_GUARD, heartbeat_returned.notified())
                        .await
                        .expect("the original heartbeat must reply while the seat read is paused");
                    assert_eq!(
                        pending().await.len(),
                        1,
                        "the native notice is still pending"
                    );
                    *fixture.transport.before_window_notice_read.lock().unwrap() = None;
                    release.send(()).unwrap();
                },
            );
            let (release, completed) = tokio::time::timeout(Duration::from_secs(5), stale_read)
                .await
                .expect("the native loss retry must finish its seat read")
                .unwrap();
            let windows = if let Some(in_flight) = in_flight {
                in_flight
            } else {
                seat_late().await;
                reserve_late_notice().await
            };
            // Complete a failing write before the old heartbeat uses its seat snapshot.
            azami_storage::test_fixtures::hide_fixture_seated_windows(storage, true).await;
            fixture
                .transport
                .notice_lost_windows("node", "replacement", 424, windows)
                .await;
            azami_storage::test_fixtures::hide_fixture_seated_windows(storage, false).await;
            assert_eq!(pending().await.len(), 1, "the late close write failed");
            release.send(()).unwrap();
            tokio::time::timeout(Duration::from_secs(5), completed)
                .await
                .expect("the stale retry must finish")
                .unwrap();
            assert_eq!(
                pending().await.len(),
                1,
                "the stale seat read must leave the newly returned retry for a fresh read"
            );
            heartbeat("directory-worker", "replacement").await;
        } else {
            observe("replacement", 423, snapshot(panes.clone())).await;
        }
        let native_offer = tokio::time::timeout(
            Duration::from_secs(5),
            futures_util::StreamExt::next(&mut replacement),
        )
        .await
        .expect("the native close must notify the coordinator")
        .unwrap()
        .unwrap();
        assert_ne!(native_offer.delivery_id, offer.delivery_id);
        assert_eq!(native_offer.member_id, "lead");
        if race.is_some() {
            let late_offer = tokio::time::timeout(
                Duration::from_secs(5),
                futures_util::StreamExt::next(&mut replacement),
            )
            .await
            .expect("the late native close must survive the stale seat read")
            .unwrap()
            .unwrap();
            assert_ne!(late_offer.delivery_id, native_offer.delivery_id);
            assert_eq!(late_offer.member_id, "lead");
            let bodies = [&native_offer.message.body, &late_offer.message.body];
            for task in ["task:loss-work-2", "task:loss-late"] {
                assert_eq!(bodies.iter().filter(|body| body.contains(task)).count(), 1);
            }
            heartbeat("directory-worker", "replacement").await;
            assert_eq!(pending().await.len(), 3, "one notice per lost window");
            return;
        }
        let author = RunPrincipal {
            run: run.clone(),
            role: RoleId("work-5".into()),
            member: MemberId("work-5".into()),
            binding: SeatBinding {
                node_id: "node".into(),
                pane_id: "work-5".into(),
                window_id: Some("window-work-5".into()),
                session_id: "session-work-5".into(),
            },
            placement_event: None,
        };
        let task = TaskId("task:loss-work-5".into());
        let report_id = azami_formation::ReportId("window-loss-author-progress".into());
        let body = "The author's progress is available in Task history";
        let written = lifecycle
            .report_with_notification(
                &RunCommand {
                    run: &run,
                    command_id: "window-loss-author-progress",
                    occurred_at: super::now_ms().unwrap(),
                },
                &author,
                &task,
                report_id.clone(),
                azami_formation::ReportKind::Progress,
                body,
            )
            .await
            .map(|(result, _)| result)
            .unwrap();
        observe("replacement", 423, snapshot(panes.clone())).await;
        observe("replacement", 424, snapshot(panes)).await;
        let history = lifecycle
            .read_task_reports_with_entry(&author, &run, &task, 0, 0, None)
            .await
            .unwrap();
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].report.id, report_id);
        assert_eq!(history.entries[0].report.by.0, "work-5");
        assert_eq!(history.entries[0].sequence, written.sequences[0]);
        assert_eq!(history.entries[0].body.as_deref(), Some(body));

        let coordinator = lifecycle
            .read_status_with_entry(&principal, &run, None)
            .await
            .unwrap();
        assert_eq!(coordinator.window_notices.len(), 2);
        let messages: Vec<_> = pending()
            .await
            .into_iter()
            .filter(|row| row.report.is_none())
            .collect();
        assert_eq!(messages.len(), 2);
        assert!(
            messages
                .iter()
                .any(|message| message.body.contains("task:loss-work-2"))
        );
    })
    .await;
}

#[tokio::test]
async fn snapshot_dispatches_while_pending_window_notice_waits_for_its_coordinator() {
    sqlite_pending_window_notice(false).await;
}

#[tokio::test]
async fn pending_window_notice_recovers_after_writer_contention() {
    sqlite_pending_window_notice(true).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_pending_window_notice_retries_only_addressing() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check_pending_window_notice(database.url(), Some(false)).await;
}

async fn sqlite_pending_window_notice(contended: bool) {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    check_pending_window_notice(sqlite_fixture.url(), contended.then_some(true)).await;
    sqlite_fixture
        .close()
        .expect("remove the closed SQLite fixture");
}

async fn check_pending_window_notice(url: &str, retry: Option<bool>) {
    use azami_application::RunCommand;
    use azami_formation::{Task, TaskId};
    use futures_util::StreamExt as _;

    let render: crate::WindowTaskNoticeRenderer =
        |_, _, _, _, tasks| Some(format!("Window closed during {}", tasks[0].0));
    Fixture::with_notice_renderer(url, Some(render)).await.run(async |fixture| {
    let transport = &fixture.transport;
    let lifecycle = &transport.lifecycle;
    let run = RunId("run:pending-window-notice".into());
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let current_coordinator = async || {
        let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
        let role = projection.start_facts().definition.coordinator.clone();
        let member = projection.occupant(&role).unwrap().clone();
        let binding = projection.seat_binding(&member).unwrap().clone();
        RunPrincipal {
            run: run.clone(),
            member,
            role,
            binding,
            placement_event: None,
        }
    };
    let seating = |role: &str| SeatingChange::Add {
        role: RoleId(role.into()),
        member: MemberId(role.into()),
        binding: SeatBinding {
            node_id: "node".into(),
            pane_id: role.into(),
            window_id: Some(format!("{role}-window")),
            session_id: format!("{role}-session"),
        },
    };
    let lead_seat = seating("lead");
    let (_, lead, binding) = lead_seat.placement().unwrap();
    let principal = RunPrincipal {
        run: run.clone(),
        member: lead.clone(),
        role: RoleId("lead".into()),
        binding: binding.clone(),
        placement_event: None,
    };
    lifecycle
        .start_with_seating(
            &SeatingCommand { run: &run, command_id: "start", occurred_at: 1, actor: &actor },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'lost'\n[[roles]]\nid = 'other'\n",
                    ).unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "test".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![seating("lead"), seating("lost"), seating("other")],
            },
            |_| true,
        )
        .await
        .unwrap();
    lifecycle
        .create_task(
            &RunCommand {
                run: &run,
                command_id: "work",
                occurred_at: 2,
            },
            &principal,
            Task {
                id: TaskId("task:work".into()),
                member: MemberId("lost".into()),
                summary: "Continue the work".into(),
                touching: Vec::new(),
                acceptance: vec!["Report the result".into()],
            },
        )
        .await
        .unwrap();

    let connect = |generation: &str| {
        transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
        );
    };
    let pane = |role: &str| ObservedPane {
        pane_id: role.into(),
        window_id: Some(format!("{role}-window")),
        session: ObservedSession {
            session_id: format!("{role}-session"),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let observe = async |generation: &str, sequence, panes| {
        fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes,
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("Snapshot {generation}/{sequence} did not return: {error}")
            })
            .error_for_status()
            .expect("Snapshot returned a rejected status");
    };
    connect("original");
    transport
        .connections
        .report_observations(
            "node",
            ReportObservationsRequest {
                connection_generation: "original".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![pane("lead")],
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();
    let ordinary = write_window_message(
        fixture,
        &run,
        &MemberId("other".into()),
        ("lead", "lead-session"),
        "Ordinary Message",
    )
    .await;
    let change_seat = async |command: &str, change: SeatingChange| {
        let revision = transport
            .storage
            .with_run_history(&run, |run, _| {
                run.seating_revision(std::slice::from_ref(&change))
            })
            .await
            .unwrap()
            .unwrap();
        lifecycle
            .apply_seating_plan(
                &SeatingCommand {
                    run: &run,
                    command_id: command,
                    occurred_at: 3,
                    actor: &actor,
                },
                &revision,
                &[change],
                |_| true,
            )
            .await
            .unwrap_or_else(|error| panic!("could not apply {command}: {error:?}"));
    };
    change_seat(
        "move-coordinator",
        SeatingChange::Transfer {
            role: RoleId("lead".into()),
            outgoing: MemberId("lead".into()),
            successor: MemberId("standby".into()),
            binding: SeatBinding {
                node_id: "other-node".into(),
                pane_id: "standby".into(),
                window_id: Some("standby-window".into()),
                session_id: String::new(),
            },
            tasks: Vec::new(),
        },
    )
    .await;
    transport
        .storage
        .remember_direct_window("node", "lost", "lost-session", "lost-window")
        .await
        .unwrap();
    assert!(transport.storage.record_window_task_notices(
        "node", "lost-window", std::future::ready(Some(())), render,
    ).await.unwrap().recipients.is_empty());
    let pending = lifecycle
        .read_status_with_entry(&current_coordinator().await, &run, None)
        .await
        .unwrap()
        .window_notices;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].state, "waiting_for_placement");

    let (seen, preparing) = tokio::sync::oneshot::channel();
    *transport
        .direct_dispatch
        .before_pending_window_notice
        .lock()
        .unwrap() = Some(seen);
    connect("replacement");
    let mut deliveries = transport
        .connections
        .subscribe("node", "replacement")
        .unwrap();
    let ((), release) = tokio::join!(
        async {
            observe("replacement", 1, vec![pane("other")]).await;
            eprintln!("Replacement Snapshot returned");
        },
        async {
            eprintln!("Waiting for the pending window notice to reach its pause");
            let pause = preparing.await.expect("pending window notice pause channel closed");
            eprintln!("Pending window notice reached its pause");
            pause
        },
    );
    eprintln!("Waiting for the ordinary Message while the pending window notice is paused");
    let delivery = deliveries
        .next()
        .await
        .expect("the delivery stream closed before the ordinary Message")
        .expect("the ordinary Message delivery failed while the pending window notice was paused");
    assert_eq!(
        delivery.delivery_id,
        format!("delivery:{}", ordinary.message_id)
    );
    assert_eq!(delivery.message.body, "Ordinary Message");
    assert_eq!(
        lifecycle
            .read_status_with_entry(&current_coordinator().await, &run, None)
            .await
            .unwrap()
            .window_notices,
        pending
    );
    let (_, _, binding) = lead_seat.placement().unwrap();
    change_seat(
        "return-coordinator",
        SeatingChange::Transfer {
            role: RoleId("lead".into()),
            outgoing: MemberId("standby".into()),
            successor: MemberId("returned-lead".into()),
            binding: binding.clone(),
            tasks: Vec::new(),
        },
    )
    .await;
    let observer = observe("replacement", 2, vec![pane("other"), pane("lead")]);
    if let Some(contended) = retry {
        use std::sync::atomic::Ordering::Relaxed;
        let dispatch = &transport.direct_dispatch;
        let pause_attempt = || {
            let (seen, waiting) = tokio::sync::oneshot::channel();
            *dispatch.before_pending_window_notice.lock().unwrap() = Some(seen);
            waiting
        };
        let first = pause_attempt();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        let ((), first) = tokio::time::timeout_at(deadline, async {
            tokio::join!(observer, async { first.await.unwrap() })
        }).await.unwrap();
        let ordinary_dispatches = dispatch.node_dispatches.load(Relaxed);
        let second = pause_attempt();
        let first_failure = async {
            first.resume.send(()).unwrap();
            let (started, succeeded) = tokio::time::timeout_at(deadline, first.finished).await.unwrap().unwrap();
            assert!(!succeeded);
            started
        };
        use azami_storage::test_fixtures::{reject_pending_window_notice, with_fixture_writer_lock};
        let first_start = if contended {
            let started = with_fixture_writer_lock(&transport.storage, first_failure).await.unwrap();
            reject_pending_window_notice(&transport.storage, true).await.unwrap();
            started
        } else {
            reject_pending_window_notice(&transport.storage, true).await.unwrap();
            first_failure.await
        };
        assert_eq!(lifecycle.read_status_with_entry(&current_coordinator().await, &run, None).await.unwrap().window_notices, pending);
        let second = tokio::time::timeout_at(deadline, second).await.unwrap().unwrap();
        let third = pause_attempt();
        second.resume.send(()).unwrap();
        let (second_start, succeeded) = tokio::time::timeout_at(deadline, second.finished).await.unwrap().unwrap();
        assert!(!succeeded);
        assert!(second_start.duration_since(first_start) >= Duration::from_millis(200));

        let third = tokio::time::timeout_at(deadline, third).await.unwrap().unwrap();
        assert_eq!(dispatch.node_dispatches.load(Relaxed), ordinary_dispatches);
        assert_eq!(lifecycle.read_status_with_entry(&current_coordinator().await, &run, None).await.unwrap().window_notices, pending);
        reject_pending_window_notice(&transport.storage, false).await.unwrap();
        third.resume.send(()).unwrap();
        let (third_start, succeeded) = tokio::time::timeout_at(deadline, third.finished).await.unwrap().unwrap();
        assert!(succeeded);
        assert!(third_start.duration_since(second_start) >= Duration::from_millis(400));
    } else {
        observer.await;
    }
    eprintln!("Waiting for the original notice after the coordinator returned");
    let notice = deliveries
        .next()
        .await
        .expect("the delivery stream closed before the original notice")
        .expect("the original notice delivery failed");
    assert_eq!(
        notice.delivery_id,
        format!("delivery:message:{}", pending[0].notice_id)
    );
    assert_eq!(notice.member_id, "returned-lead");
    assert_eq!(notice.message.body, "Window closed during task:work");
    release.resume.send(()).unwrap();
    eprintln!("Waiting for the first pending notice attempt to finish after release");
    assert!(
        release
            .finished
            .await
            .expect("the first pending notice attempt did not report its outcome")
            .1,
        "the first pending notice attempt failed after release"
    );
    observe("replacement", 3, vec![pane("other"), pane("lead")]).await;
    let addressed = lifecycle
        .read_status_with_entry(&current_coordinator().await, &run, None)
        .await
        .unwrap()
        .window_notices;
    assert_eq!(addressed.len(), 1);
    assert_eq!(addressed[0].notice_id, pending[0].notice_id);
    let events = transport.storage.read_run_events(&run).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|row| row.entry.command_id.as_deref() == Some(pending[0].notice_id.as_str()))
            .count(),
        1
    );
    }).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FirstInputChange {
    Attached,
    Reconnected,
    Withdrawn,
    ContinuityOnly,
    Unverified,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FirstInputSettlement {
    Receipt,
    Rejected,
    MovedAfterLostRejection,
}

impl FirstInputSettlement {
    const CASES: [Self; 3] = [Self::Receipt, Self::Rejected, Self::MovedAfterLostRejection];
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LostFirstMessageSettlement {
    Notify,
    LateReceipt,
    ReconnectDuringNotice,
    ExpiresBeforeAttachment,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arrival {
    Immediate,
    WithdrawnFirstInput { message_first: bool },
    SnapshotTimeout,
    HeldFirstInput,
    UnverifiedFirstInput,
    AfterFirstInputClaim(bool, FirstInputChange),
    FirstInputDisconnected,
    LostFirstTaskRejection { late_receipt: bool },
    LostFirstMessageRejection(LostFirstMessageSettlement),
    FirstInputRecovery(FirstInputSettlement),
    FirstInputReformed { confirmed: bool },
    HeartbeatRetry,
    ReplacedBeforeCommit,
    SeatAfterObservation,
    SessionBeforeConfirmation,
    SessionAfterConfirmation,
    ReusedPane,
}

async fn exercise(url: &str, arrival: Arrival) {
    use futures_util::{FutureExt as _, StreamExt as _};
    const FORMATION: &str = "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'reader'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'tester'\n[[roles]]\nid = 'late'\n";
    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            let connections = &fixture.transport.connections;
            let connect = |generation| {
                let mut capabilities = vec![
                    WORKER_OBSERVATIONS_CAPABILITY,
                    WORKER_DIRECT_DELIVERY_CAPABILITY,
                    WORKER_DELIVERY_OFFERS_CAPABILITY,
                    WORKER_DELIVERY_INPUT_CAPABILITY,
                    azami_protocol::WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                    azami_protocol::WORKER_DELIVERY_REOFFER_CAPABILITY,
                ];
                if matches!(
                    arrival,
                    Arrival::FirstInputDisconnected
                        | Arrival::LostFirstTaskRejection { .. }
                        | Arrival::LostFirstMessageRejection(_)
                        | Arrival::FirstInputRecovery(_)
                        | Arrival::FirstInputReformed { .. }
                        | Arrival::WithdrawnFirstInput { .. }
                        | Arrival::SnapshotTimeout
                        | Arrival::HeldFirstInput
                        | Arrival::UnverifiedFirstInput
                        | Arrival::AfterFirstInputClaim(..)
                ) {
                    capabilities.push(azami_protocol::WORKER_FIRST_INPUT_CAPABILITY);
                }
                if matches!(arrival, Arrival::FirstInputRecovery(_)) {
                    capabilities.push(azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY);
                }
                if arrival
                    == Arrival::LostFirstMessageRejection(
                        LostFirstMessageSettlement::ReconnectDuringNotice,
                    )
                {
                    capabilities.push(azami_protocol::WORKER_DIRECT_RECONCILIATION_CAPABILITY);
                }
                connections.connect_generation(
                    "node",
                    generation,
                    Some((fixture.origin.clone(), digest("directory-worker"))),
                    WorkerResources::default(),
                    capabilities.into_iter().map(str::to_owned).collect(),
                );
            };
            connect("fresh");
            let mut subscription = connections.subscribe("node", "fresh").unwrap();
            let pane = |pane: &str, window: &str, session: Option<&str>| ObservedPane {
                pane_id: pane.into(),
                window_seatable: true,
                window_id: Some(window.into()),
                session: session
                    .map(|id| ObservedSession {
                        session_id: id.into(),
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            };
            let report_observation = async |generation: &str, sequence, report| {
                fixture
                    .rpc("WorkerService/ReportObservations", "directory-worker")
                    .body(
                        encode_proto(&ReportObservationsRequest {
                            connection_generation: generation.into(),
                            sequence,
                            report: Some(report),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
            };
            let observe =
                async |sequence, report| report_observation("fresh", sequence, report).await;
            let heartbeat = async || {
                fixture
                    .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
                    .body(
                        encode_proto(&WorkerHeartbeatRequest {
                            connection_generation: "fresh".into(),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
            };
            let snapshot = |panes| {
                report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                    panes,
                    ..Default::default()
                }))
            };
            let lead = pane("lead", "w-lead", Some("lead-session"));
            let reader = pane("reader", "w-reader", None);
            let reviewer = pane("reviewer", "w-reviewer", None);
            let tester = pane("tester", "w-tester", None);
            let fresh = || {
                vec![
                    lead.clone(),
                    reader.clone(),
                    reviewer.clone(),
                    tester.clone(),
                ]
            };
            observe(1, snapshot(fresh())).await;

            let target = |id: &str| {
                let found = connections
                    .picker_observations()
                    .into_iter()
                    .find(|entry| entry.pane.pane_id == id)
                    .unwrap();
                let pane = found.pane.into_option().unwrap();
                let (session_id, window_id) = if let Some(session) = pane.session.into_option() {
                    (session.session_id, None)
                } else {
                    (String::new(), pane.window_id)
                };
                SeatTarget {
                    node_id: "node".into(),
                    pane_id: id.into(),
                    session_id,
                    window_id,
                    binding_revision: found.binding_revision.unwrap(),
                    ..Default::default()
                }
            };
            let seat = |role: &str, target: SeatTarget| SeatAdd {
                role_id: role.into(),
                member_id: format!("{role}-member"),
                target: target.into(),
                ..Default::default()
            };
            let create_reviewed = async |command: &str, name: &str, reader: SeatTarget| {
                fixture
                    .rpc("FormationService/StartRun", "directory-worker")
                    .body(
                        encode_proto(&StartRunRequest {
                            command_id: command.into(),
                            team_name: name.into(),
                            formation_toml: FORMATION.into(),
                            worker_create: Some(azami_protocol::azami::v1::WorkerCreateSource {
                                pane_id: "lead".into(),
                                session_id: "lead-session".into(),
                                intent_digest: vec![0; 32],
                                ..Default::default()
                            })
                            .into(),
                            initial_seats: vec![
                                seat("lead", target("lead")),
                                seat("reader", reader),
                            ],
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
            };
            let create = |command, name| create_reviewed(command, name, target("reader"));
            // A seated coordinator starts its next Team through its own Member credential.
            let create_following = async |name: &str| {
                let source = azami_protocol::start_run_id("window-first-team");
                let credential = fixture
                    .credential_for(&source, "lead-member", "lead", "lead-session")
                    .await;
                fixture
                    .rpc("FormationService/StartRun", &credential)
                    .body(
                        encode_proto(&StartRunRequest {
                            command_id: name.into(),
                            team_name: name.into(),
                            formation_toml: FORMATION.into(),
                            source_run_id: Some(source),
                            initial_seats: vec![
                                seat("lead", target("lead")),
                                seat("reader", target("reader")),
                            ],
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
            };
            if matches!(
                arrival,
                Arrival::SessionBeforeConfirmation
                    | Arrival::SessionAfterConfirmation
                    | Arrival::ReusedPane
            ) {
                let reviewed = target("reader");
                let publish_conversation = |sequence, window: &str| {
                    let mut panes = fresh();
                    panes[1] = pane("reader", window, Some("new-session"));
                    observe(sequence, snapshot(panes))
                };
                if arrival == Arrival::SessionBeforeConfirmation {
                    publish_conversation(2, "w-reader").await;
                }
                create_reviewed("window-first-team", "window-first", reviewed)
                    .await
                    .error_for_status()
                    .unwrap();
                let run = RunId(azami_protocol::start_run_id("window-first-team"));
                let store = &fixture.transport.storage;
                if arrival != Arrival::SessionBeforeConfirmation {
                    let before = store.direct_seats_for_team(&run).await.unwrap();
                    assert_eq!(before["reader-member"].2.as_deref(), Some("w-reader"));
                }
                if arrival == Arrival::ReusedPane {
                    observe(
                        2,
                        snapshot(vec![lead.clone(), reviewer.clone(), tester.clone()]),
                    )
                    .await;
                    publish_conversation(3, "replacement-window").await;
                } else if arrival == Arrival::SessionAfterConfirmation {
                    publish_conversation(2, "w-reader").await;
                }
                heartbeat().await;
                let rows = store.read_run_events(&run).await.unwrap();
                let events: Vec<_> = rows.into_iter().map(|row| row.entry.event).collect();
                let attached = events
                    .iter()
                    .filter(|event| {
                        matches!(
                            &event.transition, RunTransition::MemberSessionAttached { member, .. }
                                if member.0 == "reader-member"
                        )
                    })
                    .count();
                let projected = Run::replay(&events).unwrap();
                let chosen = projected
                    .seat_binding(&MemberId("reader-member".into()))
                    .unwrap();
                if arrival == Arrival::ReusedPane {
                    assert_eq!(attached, 0);
                    assert!(chosen.awaiting_session());
                    assert_eq!(chosen.window_id.as_deref(), Some("w-reader"));
                } else {
                    assert_eq!(attached, 1);
                    assert_eq!(chosen.session_id, "new-session");
                }
                return;
            }
            let run = RunId(azami_protocol::start_run_id("window-first-team"));
            let store = &fixture.transport.storage;
            let confirmed = create("window-first-team", "window-first").await;
            assert!(
                confirmed.status().is_success(),
                "{}",
                confirmed.text().await.unwrap()
            );
            let legacy_seat = |role: &str, session: &str| SeatingChange::Add {
                role: RoleId(role.into()),
                member: MemberId(format!("{role}-member")),
                binding: SeatBinding {
                    node_id: "node".into(),
                    pane_id: role.into(),
                    window_id: session.is_empty().then(|| format!("w-{role}")),
                    session_id: session.into(),
                },
            };
            let lifecycle = &fixture.transport.lifecycle;
            let replay = create("window-first-team", "window-first").await;
            assert!(
                replay.status().is_success(),
                "{}",
                replay.text().await.unwrap()
            );
            fixture
                .transport
                .remember_seating_windows(
                    &run,
                    &[(
                        MemberId("lead-member".into()),
                        azami_storage::seating_event_id("window-first-team", 1),
                        "w-lead".into(),
                    )],
                )
                .await;
            assert!(
                tokio::time::timeout(
                    Duration::from_millis(20),
                    futures_util::StreamExt::next(&mut subscription)
                )
                .await
                .is_err()
            );
            assert!(
                !create("duplicate-window-team", "duplicate-window")
                    .await
                    .status()
                    .is_success()
            );
            let seats = store.direct_seats_for_team(&run).await.unwrap();
            assert_eq!(seats["lead-member"].2.as_deref(), Some("w-lead"));
            assert!(
                store
                    .read_run_events(&RunId(azami_protocol::start_run_id(
                        "duplicate-window-team"
                    )))
                    .await
                    .unwrap()
                    .is_empty()
            );
            let original_reader = MemberId("reader-member".into());
            let read = async || {
                let rows = store.read_run_events(&run).await.unwrap();
                let events = rows
                    .iter()
                    .map(|row| row.entry.event.clone())
                    .collect::<Vec<_>>();
                Run::replay(&events).unwrap()
            };
            assert!(
                read()
                    .await
                    .seat_binding(&original_reader)
                    .unwrap()
                    .awaiting_session()
            );
            if let Arrival::LostFirstMessageRejection(settlement) = arrival {
                use azami_protocol::azami::v1::{
                    DeliveryHookEvidence, DeliveryReceipt, DirectDeliveryOutcome,
                    DirectDeliveryRoute, ReceiptSource, ReceiptStage, RecordDeliveryReceiptRequest,
                    ReportDirectDeliveryOutcomeRequest,
                };
                use sha2::{Digest as _, Sha256};

                let sweep_at = tokio::time::Instant::now() + connections.lease_timeout;
                let original = waiting_message(fixture, &run, &original_reader).await;
                let first = tokio::time::timeout(crate::HANG_GUARD, subscription.next())
                    .await
                    .expect("the first Message must be offered")
                    .unwrap()
                    .unwrap();
                assert_eq!(first.action.as_known(), Some(DeliveryAction::FirstInput));
                assert_eq!(first.delivery_id, format!("delivery:{original}"));

                // The first offer has a durable reservation. Replace the Worker before the
                // refusal arrives so the obsolete generation cannot release that reservation.
                drop(subscription);
                connect("replacement");
                let mut replacement = connections.subscribe("node", "replacement").unwrap();
                report_observation("replacement", 1, snapshot(fresh())).await;
                fixture
                    .rpc(
                        "DirectDeliveryService/ReportDirectDeliveryOutcome",
                        "directory-worker",
                    )
                    .body(
                        encode_proto(&ReportDirectDeliveryOutcomeRequest {
                            delivery_id: first.delivery_id.clone(),
                            connection_generation: "fresh".into(),
                            window_id: first.window_id.clone(),
                            direct_offer_reference: first.direct_offer_reference.clone(),
                            outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                            route: DirectDeliveryRoute::FirstInput.into(),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
                let evidence = azami_storage::test_fixtures::direct_input_evidence;
                assert_eq!(
                    evidence(store, &first.delivery_id).await.unwrap(),
                    (1, true, Some("first_input".into())),
                    "a replaced Worker cannot clear the original reservation"
                );
                let next = write_window_message(
                    fixture,
                    &run,
                    &original_reader,
                    ("lead", "lead-session"),
                    "The next Message",
                )
                .await;
                let recipient = azami_formation::message::MessageEndpoint {
                    team: run.clone(),
                    member: original_reader.clone(),
                };
                fixture.transport.push_direct_to(&recipient).await;
                assert!(replacement.next().now_or_never().is_none());

                if settlement == LostFirstMessageSettlement::ExpiresBeforeAttachment {
                    azami_storage::test_fixtures::expire_fixture_message(store, &first.delivery_id)
                        .await
                        .unwrap();
                    let mut wakes = Vec::new();
                    let (_, expired) = store
                        .sweep_messages_dispatching(|batch| wakes.extend(batch))
                        .await
                        .unwrap();
                    assert_eq!(expired, 1);
                    assert!(
                        wakes.contains(&recipient),
                        "the expired first reservation must wake the next Message"
                    );
                    let sender = azami_formation::message::MessageEndpoint {
                        team: run.clone(),
                        member: MemberId("lead-member".into()),
                    };
                    assert_eq!(wakes.iter().filter(|wake| **wake == sender).count(), 1);
                    store
                        .sweep_messages_dispatching(|batch| assert!(batch.is_empty()))
                        .await
                        .unwrap();
                    for wake in &wakes {
                        fixture.transport.push_direct_to(wake).await;
                    }
                    let mut ids = Vec::new();
                    for _ in 0..2 {
                        let offer = tokio::time::timeout(crate::HANG_GUARD, replacement.next())
                            .await
                            .expect("the next Message and the expiry notice must be offered")
                            .unwrap()
                            .unwrap();
                        match offer.action.as_known() {
                            Some(DeliveryAction::FirstInput) => {
                                assert_eq!(
                                    offer.delivery_id,
                                    format!("delivery:{}", next.message_id)
                                );
                                assert_eq!(offer.message.body, "The next Message");
                            }
                            Some(DeliveryAction::DirectHandOff) => {
                                assert_eq!(
                                    offer.delivery_id,
                                    format!("non-delivery:{}", first.delivery_id)
                                );
                                assert!(
                                    offer.message.body.contains("Input could not be confirmed.")
                                );
                            }
                            _ => panic!("unexpected action: {:?}", offer.action),
                        }
                        assert!(!ids.contains(&offer.delivery_id));
                        ids.push(offer.delivery_id);
                    }
                    return;
                }
                let mut panes = fresh();
                panes[1] = pane("reader", "w-reader", Some("first-conversation"));
                report_observation("replacement", 2, snapshot(panes.clone())).await;
                let following = tokio::time::timeout(crate::HANG_GUARD, replacement.next())
                    .await
                    .expect("the next Message must be offered after attachment")
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    following.delivery_id,
                    format!("delivery:{}", next.message_id)
                );
                assert_eq!(
                    following.action.as_known(),
                    Some(DeliveryAction::DirectHandOff)
                );
                assert_eq!(following.message.body, "The next Message");
                let sweep = || async {
                    let protected = vec!["node".to_owned()];
                    store
                        .notice_disconnected_messages(
                            &protected,
                            30_000,
                            std::future::ready(Some(((), protected.clone()))),
                        )
                        .await
                        .unwrap()
                };
                assert!(
                    sweep().await.is_empty(),
                    "attachment starts the notice deadline"
                );
                azami_storage::test_fixtures::age_fixture_session_attachment(
                    store,
                    &run,
                    &original_reader,
                )
                .await
                .unwrap();
                let sender = azami_formation::message::MessageEndpoint {
                    team: run.clone(),
                    member: MemberId("lead-member".into()),
                };
                if settlement == LostFirstMessageSettlement::Notify {
                    assert_eq!(
                        connections.workers_with_direct_lease(sweep_at),
                        Some(vec!["node".into()])
                    );
                    fixture
                        .transport
                        .sweep_disconnected_messages(sweep_at)
                        .await;
                } else {
                    // Hold dispatch after the committed notice to order it against the late Receipt.
                    assert_eq!(sweep().await.as_slice(), std::slice::from_ref(&sender));
                }
                let notice_id = format!("non-delivery:{}", first.delivery_id);
                let notice_count =
                    azami_storage::test_fixtures::fixture_direct_message_notice_count;
                assert_eq!(
                    notice_count(store, &first.delivery_id).await.unwrap(),
                    1,
                    "the unresolved first Message needs one notice"
                );
                assert!(
                    sweep().await.is_empty(),
                    "the next sweep must not queue another notice"
                );

                let record_receipt = async |generation: &str| {
                    let receipt = RecordDeliveryReceiptRequest {
                        command_id: "late-first-message-receipt".into(),
                        connection_generation: Some(generation.into()),
                        receipt: DeliveryReceipt {
                            delivery_id: first.short_reference.clone(),
                            stage: ReceiptStage::TurnStarted.into(),
                            source: ReceiptSource::AgentHook.into(),
                            ..Default::default()
                        }
                        .into(),
                        hook_evidence: DeliveryHookEvidence {
                            session_id: "first-conversation".into(),
                            token_digest: Sha256::digest(first.short_reference.as_bytes()).to_vec(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    };
                    fixture
                        .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
                        .body(encode_proto(&receipt).unwrap())
                        .send()
                        .await
                        .unwrap()
                        .error_for_status()
                        .unwrap();
                    assert_eq!(
                        azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                            store,
                            &first.delivery_id,
                        )
                        .await
                        .unwrap(),
                        1,
                    );
                };

                if settlement == LostFirstMessageSettlement::ReconnectDuringNotice {
                    let transport = &fixture.transport;
                    fixture
                        .rpc(
                            "DirectDeliveryService/ReportDirectDeliveryOutcome",
                            "directory-worker",
                        )
                        .body(
                            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                                delivery_id: following.delivery_id,
                                connection_generation: "replacement".into(),
                                window_id: following.window_id,
                                direct_offer_reference: following.direct_offer_reference,
                                outcome: DirectDeliveryOutcome::HandedOff.into(),
                                route: DirectDeliveryRoute::SessionSocket.into(),
                                ..Default::default()
                            })
                            .unwrap(),
                        )
                        .send()
                        .await
                        .unwrap()
                        .error_for_status()
                        .unwrap();
                    let (pause, claimed) = tokio::sync::oneshot::channel();
                    *transport.direct_dispatch.after_direct_claim.lock().unwrap() = Some(pause);
                    let reconnect = async {
                        let resume = claimed.await.unwrap();
                        drop(replacement);
                        connect("notice-reconnected");
                        let stream = connections.subscribe("node", "notice-reconnected").unwrap();
                        report_observation("notice-reconnected", 1, snapshot(panes.clone())).await;
                        resume.send(()).unwrap();
                        stream
                    };
                    let (_, mut stream) = tokio::time::timeout(crate::HANG_GUARD, async {
                        tokio::join!(transport.push_direct_to(&sender), reconnect)
                    })
                    .await
                    .unwrap();
                    transport.push_direct_to(&sender).await;
                    let notice = tokio::time::timeout(crate::HANG_GUARD, stream.next())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                    assert_eq!(notice.delivery_id, notice_id);
                    let first = (notice.action.as_known(), notice.retransmission);
                    drop(stream);
                    connect("notice-handed-to-worker");
                    let mut stream = connections
                        .subscribe("node", "notice-handed-to-worker")
                        .unwrap();
                    report_observation("notice-handed-to-worker", 1, snapshot(panes)).await;
                    transport.push_direct_to(&sender).await;
                    let check = tokio::time::timeout(crate::HANG_GUARD, stream.next())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                    assert_eq!(check.delivery_id, notice_id);
                    assert_eq!(
                        (first, (check.action.as_known(), check.retransmission)),
                        (
                            (Some(DeliveryAction::DirectHandOff), false),
                            (Some(DeliveryAction::Reconcile), true),
                        ),
                        "only a notice that never reached a stream may be offered for input"
                    );
                    record_receipt("notice-handed-to-worker").await;
                    let withdrawn = tokio::time::timeout(crate::HANG_GUARD, stream.next())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                    assert_eq!(withdrawn.delivery_id, notice_id);
                    assert_eq!(
                        withdrawn.action.as_known(),
                        Some(DeliveryAction::WithdrawDirect)
                    );
                    transport.push_direct_to(&sender).await;
                    assert!(stream.next().now_or_never().is_none());
                    return;
                }

                if settlement == LostFirstMessageSettlement::LateReceipt {
                    record_receipt("replacement").await;
                    assert_eq!(
                        evidence(store, &notice_id).await.unwrap().2.as_deref(),
                        Some("suppressed")
                    );
                }
                fixture.transport.push_direct_to(&sender).await;

                if settlement == LostFirstMessageSettlement::Notify {
                    let notice = tokio::time::timeout(crate::HANG_GUARD, replacement.next())
                        .await
                        .expect("the notice must reach the sender")
                        .unwrap()
                        .unwrap();
                    assert_eq!(notice.delivery_id, notice_id);
                    assert_eq!(
                        notice.action.as_known(),
                        Some(DeliveryAction::DirectHandOff)
                    );
                    assert_eq!(notice.pane_id, "lead");
                    assert!(!notice.message.body.contains("Wait with the original body"));
                }
                fixture.transport.push_direct_to(&sender).await;
                while let Some(Some(Ok(delivery))) = replacement.next().now_or_never() {
                    assert_eq!(
                        delivery.action.as_known(),
                        Some(DeliveryAction::WithdrawDirect)
                    );
                }
                return;
            }
            if let Arrival::FirstInputReformed { confirmed } = arrival {
                let old = waiting_message(fixture, &run, &original_reader).await;
                let offer = tokio::time::timeout(crate::HANG_GUARD, subscription.next())
                    .await
                    .expect("the old first Message")
                    .unwrap()
                    .unwrap();
                assert_eq!(offer.action.as_known(), Some(DeliveryAction::FirstInput));
                assert_eq!(offer.delivery_id, format!("delivery:{old}"));
                if confirmed {
                    let mut panes = fresh();
                    panes[1] = pane("reader", "w-reader", Some("old-conversation"));
                    observe(2, snapshot(panes)).await;
                    use sha2::{Digest as _, Sha256};
                    let reference = Sha256::digest(offer.short_reference.as_bytes()).into();
                    assert_eq!(
                        store
                            .record_direct_start(
                                &reference,
                                "node",
                                "old-conversation",
                                (&fixture.origin, &digest("directory-worker")),
                                |_| Some("old-conversation".to_owned()),
                            )
                            .await
                            .unwrap(),
                        Some((offer.delivery_id.clone(), true))
                    );
                }
                let current_first = lifecycle.load_run(&run).await.unwrap().unwrap();
                let first_role = current_first.start_facts().definition.coordinator.clone();
                let first_lead = current_first.occupant(&first_role).unwrap().clone();
                let first_coordinator = RunPrincipal {
                    run: run.clone(),
                    member: first_lead.clone(),
                    role: first_role,
                    binding: current_first.seat_binding(&first_lead).unwrap().clone(),
                    placement_event: None,
                };
                lifecycle
                    .end_with_entry(
                        &RunCommand {
                            run: &run,
                            command_id: "close-first-team",
                            occurred_at: now_ms().unwrap(),
                        },
                        &first_coordinator,
                        None,
                        None,
                    )
                    .await
                    .unwrap();
                observe(if confirmed { 3 } else { 2 }, snapshot(fresh())).await;
                create("reformed-window-team", "reformed-window")
                    .await
                    .error_for_status()
                    .unwrap();
                let reformed = RunId(azami_protocol::start_run_id("reformed-window-team"));
                let body = "First work for the new Team";
                let new = write_window_message(
                    fixture,
                    &reformed,
                    &original_reader,
                    ("lead", "lead-session"),
                    body,
                )
                .await;
                let next = tokio::time::timeout(crate::HANG_GUARD, async {
                    loop {
                        let next = subscription.next().await.unwrap().unwrap();
                        if next.action.as_known() == Some(DeliveryAction::FirstInput) {
                            return next;
                        }
                    }
                })
                .await
                .expect("the new Team's first input");
                assert_eq!(next.delivery_id, format!("delivery:{}", new.message_id));
                assert_eq!(next.message.body, body);
                assert_ne!(next.delivery_id, offer.delivery_id);
                return;
            }

            let apply = async |command: &str, change: SeatingChange, action| {
                let selection = match &change {
                    SeatingChange::Add {
                        role,
                        member,
                        binding,
                    } => serde_json::json!([2, [[role.0, member.0, binding.pane_id]], [], []]),
                    SeatingChange::Vacate { member, .. } => {
                        serde_json::json!([2, [], [member.0], []])
                    }
                    _ => panic!("fixture only adds or vacates a seat"),
                };
                let selection = serde_json::to_vec(&selection).unwrap();
                write_for_window(
                    fixture,
                    &run,
                    ("lead", "lead-session"),
                    Intent::MemberSeating(&selection),
                    None,
                    command,
                    ApplySeatingPlanRequest {
                        command_id: command.into(),
                        run_id: run.0.clone(),
                        seating_plan_revision: crate::run_commands::seating_revision_token(
                            &read().await.seating_revision(&[change]),
                        ),
                        changes: vec![WireChange {
                            action,
                            ..Default::default()
                        }],
                        seating_intent: Some(selection.clone()),
                        ..Default::default()
                    }
                    .into(),
                )
                .await
            };
            let add = async |command: &str, role: &str, target: SeatTarget| {
                let change = SeatingChange::Add {
                    role: RoleId(role.into()),
                    member: MemberId(format!("{role}-member")),
                    binding: SeatBinding {
                        node_id: target.node_id.clone(),
                        pane_id: target.pane_id.clone(),
                        session_id: target.session_id.clone(),
                        window_id: target.window_id.clone(),
                    },
                };
                apply(command, change, seat(role, target).into()).await
            };
            let prior_tester = target("tester");
            let seed_reviewer = async |command, member: MemberId| {
                let mut change = legacy_seat("reviewer", "");
                if let SeatingChange::Add { member: placed, .. } = &mut change {
                    *placed = member.clone();
                }
                let changes = [change];
                lifecycle
                    .apply_seating_plan(
                        &SeatingCommand {
                            run: &run,
                            command_id: command,
                            occurred_at: 2,
                            actor: &SeatingActor::Member {
                                member: MemberId("lead-member".into()),
                                role: RoleId("lead".into()),
                                session_id: "lead-session".into(),
                            },
                        },
                        &read().await.seating_revision(&changes),
                        &changes,
                        |_| true,
                    )
                    .await
                    .unwrap();
            };
            seed_reviewer("seat-reviewer-window", MemberId("reviewer-member".into())).await;
            assert!(
                read()
                    .await
                    .seat_binding(&MemberId("reviewer-member".into()))
                    .unwrap()
                    .awaiting_session()
            );
            assert!(
                add("duplicate-window", "tester", target("reviewer"))
                    .await
                    .status()
                    .is_client_error()
            );

            observe(
                2,
                snapshot(vec![lead.clone(), reader.clone(), reviewer.clone()]),
            )
            .await;
            assert!(
                add("closed-window", "tester", prior_tester.clone())
                    .await
                    .status()
                    .is_client_error()
            );
            let mut panes = fresh();
            panes[3] = pane("tester", "w-tester-new", None);
            observe(3, snapshot(panes)).await;
            assert!(
                add("reused-pane", "tester", prior_tester)
                    .await
                    .status()
                    .is_client_error()
            );
            let current_tester = target("tester");
            observe(
                4,
                report_observations_request::Report::ContinuityLost(Box::new(
                    ObservationContinuityLost {
                        reason: ObservationContinuityReason::Gap.into(),
                        ..Default::default()
                    },
                )),
            )
            .await;
            let before_stale = store.read_run_events(&run).await.unwrap();
            let stale = add("stale-window", "tester", current_tester).await;
            assert_eq!(stale.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);
            let diagnostic = stale.text().await.unwrap();
            assert!(
                diagnostic.contains("member_observation_unavailable"),
                "{diagnostic}"
            );
            assert_eq!(store.read_run_events(&run).await.unwrap(), before_stale);
            let mut active_tester = fresh();
            active_tester[3] = pane("tester", "w-tester", Some("tester-session"));
            observe(5, snapshot(active_tester)).await;
            add("seat-active-tester", "tester", target("tester"))
                .await
                .error_for_status()
                .unwrap();
            let seats = store.direct_seats_for_team(&run).await.unwrap();
            assert_eq!(seats["tester-member"].2.as_deref(), Some("w-tester"));

            let finish_stale_pass =
                async |resume: tokio::sync::oneshot::Sender<()>,
                       stream: &mut ServiceStream<Delivery>| {
                    resume.send(()).unwrap();
                    let (_, gate) = connections.direct_gate("node").unwrap();
                    let _finished = gate.lock().await;
                    if let Some(Some(offer)) = stream.next().now_or_never() {
                        let offer = offer.unwrap();
                        panic!(
                            "withdrawn window received {:?} for {}",
                            offer.action, offer.delivery_id
                        );
                    }
                };
            let mut stale_pass = None;
            let mut early_message = None;
            let mut first_input_claim = None;
            if let Arrival::AfterFirstInputClaim(message_first, _) = arrival {
                let (ready, claimed) = tokio::sync::oneshot::channel();
                *fixture
                    .transport
                    .direct_dispatch
                    .after_first_input_claim
                    .lock()
                    .unwrap() = Some(ready);
                if message_first {
                    early_message = Some(waiting_message(fixture, &run, &original_reader).await);
                }
                first_input_claim = Some(claimed);
            }
            if let Arrival::WithdrawnFirstInput { message_first } = arrival {
                let (reached, mut waiting) = tokio::sync::oneshot::channel();
                *fixture
                    .transport
                    .direct_dispatch
                    .before_waiting_direct_read
                    .lock()
                    .unwrap() = Some(reached);
                let resume = tokio::select! {
                    reached = &mut waiting => reached.unwrap(),
                    () = heartbeat() => waiting.await.unwrap(),
                };
                observe(6, Observation::PaneRemovedId("reader".into())).await;
                assert!(
                    !connections
                        .direct_windows("node")
                        .unwrap()
                        .contains_key("reader")
                );
                if message_first {
                    early_message = Some(waiting_message(fixture, &run, &original_reader).await);
                    finish_stale_pass(resume, &mut subscription).await;
                } else {
                    stale_pass = Some(resume);
                }
            }
            if matches!(
                arrival,
                Arrival::HeldFirstInput | Arrival::UnverifiedFirstInput
            ) {
                // Measure dispatches whose starting projection already has the held window.
                let (_, gate) = connections.direct_gate("node").unwrap();
                let _completed = gate.lock().await;
                let mut held = pane("reader", "w-reader", None);
                held.window_seatable = false;
                if arrival == Arrival::HeldFirstInput {
                    held.session = ObservedSession {
                        session_id: "held-codex".into(),
                        continuity_only: true,
                        agent_runtime_id: Some("codex".into()),
                        ..Default::default()
                    }
                    .into();
                }
                observe(6, Observation::PaneUpdated(Box::new(held))).await;
            }
            if arrival == Arrival::SnapshotTimeout {
                observe(6, Observation::PaneRemovedId("reader".into())).await;
            }
            let request = CreateAssignmentRequest {
                command_id: "waiting-task".into(),
                run_id: run.0.clone(),
                member_id: original_reader.0.clone(),
                summary: "Wait for the first turn".into(),
                acceptance_criteria: vec!["Read the task".into()],
                ..Default::default()
            };
            let response = write_for_window(
                fixture,
                &run,
                ("lead", "lead-session"),
                Intent::TaskCreate {
                    recipient: &request.member_id,
                    summary: &request.summary,
                    editable_paths: &request.editable_paths,
                    acceptance: &request.acceptance_criteria,
                },
                Some(&request.member_id),
                &request.command_id,
                request.clone().into(),
            )
            .await
            .error_for_status()
            .unwrap();
            let response: ExecuteFormationEntryResponse =
                decode_proto(&response.bytes().await.unwrap()).unwrap();
            let Some(execute_formation_entry_response::Result::CreatedTask(task)) = response.result
            else {
                panic!("expected recorded Task");
            };
            assert_eq!(
                task.delivery_deferral_reason.as_known(),
                Some(WireDeferralReason::AwaitingFirstTurn)
            );
            if matches!(
                arrival,
                Arrival::HeldFirstInput | Arrival::UnverifiedFirstInput
            ) {
                use std::sync::atomic::Ordering;
                let message = waiting_message(fixture, &run, &original_reader).await;
                let dispatch = &fixture.transport.direct_dispatch;
                for _ in 0..120 {
                    fixture
                        .transport
                        .push_direct_node("node", Some("reader"))
                        .await;
                }
                assert_eq!(
                    dispatch.first_input_reservations.load(Ordering::Relaxed),
                    0,
                    "dispatch reserved FirstInput for an unqualified window"
                );
                assert!(subscription.next().now_or_never().is_none());

                let mut panes = fresh();
                panes[1] = pane("reader", "w-reader", Some("held-codex"));
                observe(7, snapshot(panes)).await;
                let mut pending = std::collections::HashSet::from([
                    "delivery:waiting-task".to_owned(),
                    format!("delivery:{message}"),
                ]);
                while !pending.is_empty() {
                    let offer = tokio::time::timeout(crate::HANG_GUARD, subscription.next())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                    assert_eq!(offer.expected_session_id, "held-codex");
                    assert_ne!(offer.action.as_known(), Some(DeliveryAction::FirstInput));
                    assert!(pending.remove(&offer.delivery_id));
                }
                fixture
                    .transport
                    .push_direct_node("node", Some("reader"))
                    .await;
                assert!(subscription.next().now_or_never().is_none());
                return;
            }
            if let Arrival::AfterFirstInputClaim(message_first, change) = arrival {
                let resume = tokio::time::timeout(crate::HANG_GUARD, first_input_claim.unwrap())
                    .await
                    .expect("first input must be claimed")
                    .unwrap();
                let message = match early_message {
                    Some(message) => message,
                    None => waiting_message(fixture, &run, &original_reader).await,
                };
                let session = "attached-after-claim";
                let reconnected = change == FirstInputChange::Reconnected;
                if reconnected {
                    connect("replacement");
                    subscription = connections.subscribe("node", "replacement").unwrap();
                    let mut panes = fresh();
                    panes[1] = pane("reader", "w-reader", Some(session));
                    report_observation("replacement", 1, snapshot(panes)).await;
                } else {
                    let report = if change == FirstInputChange::Withdrawn {
                        Observation::PaneRemovedId("reader".into())
                    } else {
                        let unverified = change == FirstInputChange::Unverified;
                        let mut target =
                            pane("reader", "w-reader", (!unverified).then_some(session));
                        if let Some(observed) = target.session.as_option_mut() {
                            observed.continuity_only = change == FirstInputChange::ContinuityOnly;
                        }
                        if unverified {
                            target.window_seatable = false;
                        }
                        Observation::PaneUpdated(Box::new(target))
                    };
                    observe(6, report).await;
                }
                let projection = read().await;
                let attached = reconnected || change == FirstInputChange::Attached;
                assert_eq!(
                    projection
                        .seat_binding(&original_reader)
                        .unwrap()
                        .session_id,
                    if attached { session } else { "" },
                );
                if !message_first && !reconnected {
                    assert!(
                        subscription.next().now_or_never().is_none(),
                        "the reservation must block the Task offer until release"
                    );
                }
                if reconnected {
                    assert!(
                        projection
                            .fenced_delivery_generation(&DeliveryId("delivery:waiting-task".into()))
                            .is_none()
                    );
                }
                resume.send(()).unwrap();
                if attached {
                    let mut pending = std::collections::HashSet::from([
                        "delivery:waiting-task".to_owned(),
                        format!("delivery:{message}"),
                    ]);
                    while !pending.is_empty() {
                        let offer = tokio::time::timeout(crate::HANG_GUARD, subscription.next())
                            .await
                            .unwrap_or_else(|_| {
                                panic!("missing offers after claim release: {pending:?}")
                            })
                            .unwrap()
                            .unwrap();
                        assert_eq!(offer.expected_session_id, session);
                        assert_ne!(offer.action.as_known(), Some(DeliveryAction::FirstInput));
                        assert!(
                            pending.remove(&offer.delivery_id),
                            "unexpected or duplicate offer"
                        );
                    }
                }
                let (_, gate) = connections.direct_gate("node").unwrap();
                let _finished = gate.lock().await;
                assert!(
                    subscription.next().now_or_never().is_none(),
                    "the window received an offer after losing first-input authority"
                );
                if !attached {
                    assert!(
                        read()
                            .await
                            .seat_binding(&original_reader)
                            .unwrap()
                            .awaiting_session()
                    );
                }
                return;
            }
            if matches!(arrival, Arrival::WithdrawnFirstInput { .. }) {
                if let Some(resume) = stale_pass {
                    finish_stale_pass(resume, &mut subscription).await;
                }
                let message = match early_message {
                    Some(message) => message,
                    None => waiting_message(fixture, &run, &original_reader).await,
                };
                let mut panes = fresh();
                panes[1] = pane("reader", "w-reader", Some("attached-conversation"));
                observe(7, snapshot(panes)).await;
                let mut pending = std::collections::HashSet::from([
                    "delivery:waiting-task".to_owned(),
                    format!("delivery:{message}"),
                ]);
                while !pending.is_empty() {
                    let offer = tokio::time::timeout(crate::HANG_GUARD, subscription.next())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                    assert_eq!(offer.expected_session_id, "attached-conversation");
                    assert_ne!(offer.action.as_known(), Some(DeliveryAction::FirstInput));
                    assert!(
                        pending.remove(&offer.delivery_id),
                        "unexpected or duplicate offer"
                    );
                }
                let (_, gate) = connections.direct_gate("node").unwrap();
                let _finished = gate.lock().await;
                assert!(subscription.next().now_or_never().is_none());
                return;
            }
            if let Arrival::FirstInputRecovery(settlement) = arrival {
                use azami_protocol::azami::v1::{
                    DeliveryRecoveryOutcome, ReportDeliveryRecoveryRequest,
                };

                let first = tokio::time::timeout(Duration::from_secs(5), subscription.next())
                    .await
                    .expect("the first Task offer")
                    .unwrap()
                    .unwrap();
                assert_eq!(first.action.as_known(), Some(DeliveryAction::FirstInput));
                assert_eq!(first.delivery_id, "delivery:waiting-task");
                let session = "first-conversation";
                observe(
                    6,
                    Observation::PaneUpdated(Box::new(pane("reader", "w-reader", Some(session)))),
                )
                .await;
                let attached = read().await;
                assert_eq!(
                    attached.seat_binding(&original_reader).unwrap().session_id,
                    session
                );
                let delivery = DeliveryId(first.delivery_id.clone());
                assert!(attached.delivery_receipts(&delivery).is_empty());
                assert!(subscription.next().now_or_never().is_none());

                let mut recovery = connections.recover_deliveries(
                    Arc::clone(store),
                    Arc::clone(lifecycle),
                    "node".into(),
                    "fresh".into(),
                    (fixture.origin.clone(), digest("directory-worker")),
                    Duration::from_secs(5),
                );
                let next_offer = async |stream: &mut ServiceStream<Delivery>| {
                    tokio::time::timeout(Duration::from_secs(5), stream.next())
                        .await
                        .expect("the Worker offer")
                        .unwrap()
                        .unwrap()
                };
                let ready = async |check: Delivery| {
                    fixture
                        .rpc("WorkerService/ReportDeliveryRecovery", "directory-worker")
                        .body(
                            encode_proto(&ReportDeliveryRecoveryRequest {
                                delivery_id: check.delivery_id,
                                connection_generation: "fresh".into(),
                                check_id: check.recovery_check_id,
                                outcome: DeliveryRecoveryOutcome::Ready.into(),
                                ..Default::default()
                            })
                            .unwrap(),
                        )
                        .send()
                        .await
                        .unwrap()
                        .error_for_status()
                        .unwrap();
                };
                let check = next_offer(&mut recovery).await;
                assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
                assert_eq!(check.delivery_id, first.delivery_id);
                ready(check).await;
                if let Ok(Some(offer)) =
                    tokio::time::timeout(Duration::from_millis(100), recovery.next()).await
                {
                    let offer = offer.unwrap();
                    assert_eq!(offer.action.as_known(), Some(DeliveryAction::HandOff));
                    assert_eq!(offer.assignment_id, first.assignment_id);
                    assert_ne!(offer.delivery_id, first.delivery_id);
                    assert_eq!(
                        read().await.delivery_successor(&delivery),
                        Some(&DeliveryId(offer.delivery_id.clone())),
                    );
                    panic!(
                        "recovery offered the reserved Task again as {}",
                        offer.delivery_id
                    );
                }
                let after_ready = read().await;
                assert!(after_ready.delivery_successor(&delivery).is_none());
                assert_eq!(after_ready.delivery_recovery_outcome(&delivery), None);
                match settlement {
                    FirstInputSettlement::Receipt => {
                        let reference = digest(&first.short_reference);
                        assert_eq!(
                            store
                                .record_direct_start(
                                    &reference,
                                    "node",
                                    session,
                                    (&fixture.origin, &digest("directory-worker")),
                                    |_| Some(session.to_owned()),
                                )
                                .await
                                .unwrap(),
                            Some((first.delivery_id.clone(), true))
                        );
                        let started = read().await;
                        let [receipt] = started.delivery_receipts(&delivery) else {
                            panic!("the original Delivery must have one receipt");
                        };
                        assert_eq!(
                            receipt.stage,
                            azami_formation::DeliveryReceiptStage::TurnStarted
                        );
                        assert!(started.delivery_successor(&delivery).is_none());
                    }
                    FirstInputSettlement::Rejected => {
                        use azami_protocol::azami::v1::{
                            DirectDeliveryOutcome, DirectDeliveryRoute,
                            ReportDirectDeliveryOutcomeRequest,
                        };
                        fixture
                            .rpc(
                                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                                "directory-worker",
                            )
                            .body(
                                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                                    delivery_id: first.delivery_id.clone(),
                                    connection_generation: "fresh".into(),
                                    window_id: first.window_id.clone(),
                                    direct_offer_reference: first.direct_offer_reference.clone(),
                                    outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                                    route: DirectDeliveryRoute::FirstInput.into(),
                                    ..Default::default()
                                })
                                .unwrap(),
                            )
                            .send()
                            .await
                            .unwrap()
                            .error_for_status()
                            .unwrap();
                        let offer = next_offer(&mut subscription).await;
                        assert_eq!(offer.action.as_known(), Some(DeliveryAction::HandOff));
                        assert_eq!(offer.delivery_id, first.delivery_id);
                        assert_eq!(offer.expected_session_id, session);
                    }
                    FirstInputSettlement::MovedAfterLostRejection => {
                        use azami_protocol::azami::v1::RebindMember;
                        observe(7, Observation::PaneRemovedId("reader".into())).await;
                        let target = "replacement-reader";
                        let replacement = "replacement-conversation";
                        observe(
                            8,
                            Observation::PaneUpdated(Box::new(pane(
                                target,
                                "replacement-window",
                                Some(replacement),
                            ))),
                        )
                        .await;
                        let command = "move-after-lost-first-input-rejection";
                        write_for_window(
                            fixture,
                            &run,
                            ("lead", "lead-session"),
                            Intent::MemberRebind {
                                member: &original_reader.0,
                                target,
                            },
                            Some(&original_reader.0),
                            command,
                            RebindMember {
                                team_id: run.0.clone(),
                                member_id: original_reader.0.clone(),
                                target: target.into(),
                                command_id: command.into(),
                                ..Default::default()
                            }
                            .into(),
                        )
                        .await
                        .error_for_status()
                        .unwrap();
                        let withdrawn = next_offer(&mut subscription).await;
                        assert_eq!(
                            withdrawn.action.as_known(),
                            Some(DeliveryAction::WithdrawDirect)
                        );
                        assert_eq!(withdrawn.delivery_id, first.delivery_id);
                        let rebound = read().await.delivery_successor(&delivery).unwrap().clone();
                        let check = next_offer(&mut recovery).await;
                        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
                        assert_eq!(check.delivery_id, rebound.0);
                        ready(check).await;
                        let offer = next_offer(&mut recovery).await;
                        assert_eq!(offer.action.as_known(), Some(DeliveryAction::HandOff));
                        assert_eq!(offer.delivery_id, rebound.0);
                        assert_eq!(offer.assignment_id, first.assignment_id);
                        assert_eq!(offer.expected_session_id, replacement);
                    }
                }
                assert!(subscription.next().now_or_never().is_none());
                assert!(
                    tokio::time::timeout(Duration::from_millis(100), recovery.next())
                        .await
                        .is_err()
                );
                return;
            }
            if matches!(
                arrival,
                Arrival::FirstInputDisconnected | Arrival::LostFirstTaskRejection { .. }
            ) {
                let offered = tokio::time::timeout(crate::HANG_GUARD, subscription.next())
                    .await
                    .expect("first Task")
                    .unwrap()
                    .unwrap();
                assert_eq!(offered.action.as_known(), Some(DeliveryAction::FirstInput));
                assert_eq!(offered.delivery_id, "delivery:waiting-task");
                assert_eq!(offered.message.body, request.summary);
                let message = waiting_message(fixture, &run, &original_reader).await;
                assert!(
                    subscription.next().now_or_never().is_none(),
                    "the first reservation is shared"
                );
                let check_notice = matches!(arrival, Arrival::LostFirstTaskRejection { .. });
                if check_notice {
                    use azami_protocol::azami::v1::{
                        DirectDeliveryOutcome, DirectDeliveryRoute,
                        ReportDirectDeliveryOutcomeRequest,
                    };
                    drop(subscription);
                    connect("replacement");
                    subscription = connections.subscribe("node", "replacement").unwrap();
                    report_observation("replacement", 1, snapshot(fresh())).await;
                    fixture
                        .rpc(
                            "DirectDeliveryService/ReportDirectDeliveryOutcome",
                            "directory-worker",
                        )
                        .body(
                            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                                delivery_id: offered.delivery_id.clone(),
                                connection_generation: "fresh".into(),
                                window_id: offered.window_id.clone(),
                                direct_offer_reference: offered.direct_offer_reference.clone(),
                                outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                                route: DirectDeliveryRoute::FirstInput.into(),
                                ..Default::default()
                            })
                            .unwrap(),
                        )
                        .send()
                        .await
                        .unwrap()
                        .error_for_status()
                        .unwrap();
                    assert_eq!(
                        azami_storage::test_fixtures::direct_input_evidence(
                            store,
                            &offered.delivery_id
                        )
                        .await
                        .unwrap(),
                        (1, true, Some("first_input".into()))
                    );
                }
                let mut panes = fresh();
                panes[1] = pane("reader", "w-reader", Some("first-conversation"));
                if check_notice {
                    report_observation("replacement", 2, snapshot(panes.clone())).await;
                } else {
                    observe(6, snapshot(panes.clone())).await;
                }
                let next = tokio::time::timeout(crate::HANG_GUARD, async {
                    loop {
                        let next = subscription.next().await.unwrap().unwrap();
                        assert_ne!(next.delivery_id, offered.delivery_id);
                        if next.delivery_id == format!("delivery:{message}") {
                            return next;
                        }
                    }
                })
                .await
                .expect("the next Message is offered on the established conversation");
                assert_eq!(next.action.as_known(), Some(DeliveryAction::DirectHandOff));
                assert_eq!(next.expected_session_id, "first-conversation");
                let mut replacement = if check_notice {
                    subscription
                } else {
                    connect("replacement");
                    let replacement = connections.subscribe("node", "replacement").unwrap();
                    report_observation("replacement", 1, snapshot(panes)).await;
                    replacement
                };
                while let Some(Some(Ok(next))) = replacement.next().now_or_never() {
                    assert_ne!(next.delivery_id, offered.delivery_id);
                }
                use azami_protocol::azami::v1::{
                    DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage,
                    RecordDeliveryReceiptRequest,
                };
                use sha2::{Digest as _, Sha256};
                let receipt = RecordDeliveryReceiptRequest {
                    command_id: "first-hook-receipt".into(),
                    connection_generation: Some("replacement".into()),
                    receipt: DeliveryReceipt {
                        delivery_id: offered.short_reference.clone(),
                        stage: ReceiptStage::TurnStarted.into(),
                        source: ReceiptSource::AgentHook.into(),
                        ..Default::default()
                    }
                    .into(),
                    hook_evidence: DeliveryHookEvidence {
                        session_id: "first-conversation".into(),
                        token_digest: Sha256::digest(offered.short_reference.as_bytes()).to_vec(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                };
                let sweep = || async {
                    let protected = vec!["node".to_owned()];
                    store
                        .notice_disconnected_messages(
                            &protected,
                            30_000,
                            std::future::ready(Some(((), protected.clone()))),
                        )
                        .await
                        .unwrap()
                };
                let sender = azami_formation::message::MessageEndpoint {
                    team: run.clone(),
                    member: MemberId("lead-member".into()),
                };
                if let Arrival::LostFirstTaskRejection { late_receipt } = arrival {
                    assert!(
                        sweep().await.is_empty(),
                        "attachment starts the notice deadline"
                    );
                    azami_storage::test_fixtures::age_fixture_session_attachment(
                        store,
                        &run,
                        &original_reader,
                    )
                    .await
                    .unwrap();
                    assert_eq!(
                        sweep().await.as_slice(),
                        std::slice::from_ref(&sender),
                        "the unresolved first Task needs one coordinator notice",
                    );
                    assert!(sweep().await.is_empty());
                    if !late_receipt {
                        fixture.transport.push_direct_to(&sender).await;
                        let notice = tokio::time::timeout(crate::HANG_GUARD, replacement.next())
                            .await
                            .expect("the coordinator must receive the notice")
                            .unwrap()
                            .unwrap();
                        assert_eq!(
                            notice.action.as_known(),
                            Some(DeliveryAction::DirectHandOff)
                        );
                        assert_eq!(notice.pane_id, "lead");
                        assert!(notice.delivery_id.starts_with("non-delivery:task-notice:"));
                        assert!(!notice.message.body.contains(&request.summary));
                        fixture.transport.push_direct_to(&sender).await;
                        assert!(replacement.next().now_or_never().is_none());
                        return;
                    }
                }
                fixture
                    .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
                    .body(encode_proto(&receipt).unwrap())
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
                assert_eq!(
                    read()
                        .await
                        .delivery_receipts(&DeliveryId(offered.delivery_id))
                        .len(),
                    1
                );
                if check_notice {
                    fixture.transport.push_direct_to(&sender).await;
                    while let Some(Some(Ok(next))) = replacement.next().now_or_never() {
                        assert_eq!(next.action.as_known(), Some(DeliveryAction::WithdrawDirect));
                    }
                }
                return;
            }
            let message = waiting_message(fixture, &run, &original_reader).await;
            let delivery = DeliveryId("delivery:waiting-task".into());
            assert!(read().await.delivery_receipts(&delivery).is_empty());
            assert!(!read().await.has_unresolved_delivery_input(&delivery));
            if arrival == Arrival::SnapshotTimeout {
                fixture
                    .observe_and_wait_for_direct_dispatch(heartbeat())
                    .await;
                assert!(subscription.next().now_or_never().is_none());
            } else {
                assert!(
                    tokio::time::timeout(Duration::from_millis(20), subscription.next())
                        .await
                        .is_err()
                );
                let mut panes = fresh();
                panes[1] = pane("reader", "w-different-reader", Some("different-session"));
                observe(6, snapshot(panes)).await;
            }
            assert!(
                read()
                    .await
                    .seat_binding(&original_reader)
                    .unwrap()
                    .awaiting_session()
            );

            let first = "session-a";
            let current = if arrival == Arrival::ReplacedBeforeCommit {
                "session-b"
            } else {
                first
            };
            let observing = |session| {
                let mut panes = fresh();
                panes[1] = pane("reader", "w-reader", Some(session));
                snapshot(panes)
            };
            if arrival == Arrival::HeartbeatRetry {
                azami_storage::test_fixtures::reject_window_session_attachment(store, true)
                    .await
                    .unwrap();
            }
            if arrival != Arrival::ReplacedBeforeCommit {
                observe(7, observing(first)).await;
            }
            if arrival == Arrival::HeartbeatRetry {
                assert!(
                    read()
                        .await
                        .seat_binding(&original_reader)
                        .unwrap()
                        .awaiting_session()
                );
                assert!(
                    tokio::time::timeout(
                        Duration::from_millis(20),
                        futures_util::StreamExt::next(&mut subscription)
                    )
                    .await
                    .is_err()
                );
                azami_storage::test_fixtures::reject_window_session_attachment(store, false)
                    .await
                    .unwrap();
            }
            if arrival == Arrival::ReplacedBeforeCommit {
                let project = |sequence, session| {
                    connections
                        .report_observations(
                            "node",
                            ReportObservationsRequest {
                                connection_generation: "fresh".into(),
                                sequence,
                                report: Some(observing(session)),
                                ..Default::default()
                            },
                        )
                        .unwrap();
                };
                project(7, first);
                let captured = connections
                    .direct_windows("node")
                    .unwrap()
                    .remove("reader")
                    .unwrap();
                assert_eq!(captured.session.as_deref(), Some(first));
                // Install B before A's attachment confirms its captured observation.
                project(8, current);
                fixture
                    .transport
                    .direct_dispatcher()
                    .complete_observed_window(
                        "node",
                        "fresh",
                        "reader",
                        &captured,
                        (&fixture.origin, &digest("directory-worker")),
                        None,
                    )
                    .await;
                assert!(
                    read()
                        .await
                        .seat_binding(&original_reader)
                        .unwrap()
                        .awaiting_session(),
                    "the stale observation must not attach session A"
                );
            }
            if arrival == Arrival::HeartbeatRetry {
                // A second Team from the same coordinator can seat the known conversation while the
                // original Team still has the pending window placement.
                create_following("second-while-pending")
                    .await
                    .error_for_status()
                    .unwrap();
            }
            if matches!(
                arrival,
                Arrival::HeartbeatRetry | Arrival::ReplacedBeforeCommit
            ) {
                heartbeat().await;
            } else {
                observe(8, observing(current)).await;
            }
            assert_eq!(
                read()
                    .await
                    .seat_binding(&original_reader)
                    .unwrap()
                    .session_id,
                current
            );

            let mut task_seen = false;
            let mut message_seen = false;
            for _ in 0..2 {
                let offer = tokio::time::timeout(
                    Duration::from_secs(1),
                    futures_util::StreamExt::next(&mut subscription),
                )
                .await
                .unwrap()
                .unwrap()
                .unwrap();
                assert_eq!(offer.pane_id, "reader");
                if arrival == Arrival::SnapshotTimeout {
                    assert_ne!(offer.action.as_known(), Some(DeliveryAction::FirstInput));
                    assert_eq!(offer.expected_session_id, current);
                }
                if offer.delivery_id == delivery.0 {
                    assert_eq!(offer.expected_session_id, current);
                    task_seen = true;
                } else {
                    assert_eq!(offer.delivery_id, format!("delivery:{message}"));
                    assert_eq!(offer.window_id.as_deref(), Some("w-reader"));
                    assert_eq!(offer.message.body, "Wait with the original body");
                    message_seen = true;
                }
            }
            assert!(task_seen && message_seen);
            if arrival == Arrival::ReplacedBeforeCommit {
                let rejected = fixture
                    .rpc("WorkerService/PrepareMemberCredential", "directory-worker")
                    .body(
                        encode_proto(&MemberCredentialBinding {
                            run_id: run.0.clone(),
                            member_id: original_reader.0.clone(),
                            pane_id: "reader".into(),
                            session_id: first.into(),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap();
                assert!(rejected.status().is_client_error());
                fixture
                    .credential_for(&run.0, &original_reader.0, "reader", current)
                    .await;
            }
            observe(9, observing(current)).await;
            assert!(
                tokio::time::timeout(
                    Duration::from_millis(20),
                    futures_util::StreamExt::next(&mut subscription)
                )
                .await
                .is_err()
            );
            if arrival == Arrival::Immediate {
                // Ordinary resolved seats also allow the same conversation
                // in two Teams, matching the pending-window scenario above.
                create_following("second-resolved")
                    .await
                    .error_for_status()
                    .unwrap();
            }

            let events = store.read_run_events(&run).await.unwrap();
            assert_eq!(
                events
                    .iter()
                    .filter(|row| matches!(
                        row.entry.event.transition,
                        RunTransition::MemberSessionAttached { .. }
                    ))
                    .count(),
                1
            );
            assert!(events.iter().all(|row| !matches!(
                row.entry.event.transition,
                RunTransition::AdmitDeliveryInput { .. }
                    | RunTransition::RecordDeliveryReceipt { .. }
            )));
            if matches!(
                arrival,
                Arrival::HeartbeatRetry | Arrival::SeatAfterObservation
            ) {
                let mut panes = fresh();
                panes[1] = pane("reader", "w-reader", Some(current));
                panes.push(pane("late", "w-late", Some("late-session")));
                observe(10, snapshot(panes)).await;
                let member = MemberId("late-member".into());
                let projection = read().await;
                assert!(projection.seat_binding(&member).is_none());

                // Commit a pending seat after the observation has returned.
                let changes = [SeatingChange::Add {
                    role: RoleId("late".into()),
                    member: member.clone(),
                    binding: SeatBinding {
                        node_id: "node".into(),
                        pane_id: "late".into(),
                        window_id: Some("w-late".into()),
                        session_id: String::new(),
                    },
                }];
                fixture
                    .transport
                    .lifecycle
                    .apply_seating_plan(
                        &SeatingCommand {
                            run: &run,
                            command_id: "seat-after-observation",
                            occurred_at: 11,
                            actor: &SeatingActor::Member {
                                member: MemberId("lead-member".into()),
                                role: RoleId("lead".into()),
                                session_id: "lead-session".into(),
                            },
                        },
                        &projection.seating_revision(&changes),
                        &changes,
                        |_| true,
                    )
                    .await
                    .unwrap();
                assert!(
                    read()
                        .await
                        .seat_binding(&member)
                        .unwrap()
                        .awaiting_session()
                );

                heartbeat().await;
                assert_eq!(
                    read().await.seat_binding(&member).unwrap().session_id,
                    "late-session"
                );
            }
        })
        .await;
}

async fn waiting_message(fixture: &Fixture, run: &RunId, member: &MemberId) -> String {
    let receipt = write_window_message(
        fixture,
        run,
        member,
        ("lead", "lead-session"),
        "Wait with the original body",
    )
    .await;
    assert_eq!(receipt.notice_state, "awaiting_first_turn");
    receipt.message_id
}

pub(super) async fn write_for_window(
    fixture: &Fixture,
    run: &RunId,
    (pane, session): (&str, &str),
    intent: Intent<'_>,
    target: Option<&str>,
    command_id: &str,
    command: Command,
) -> reqwest::Response {
    let prepared = fixture
        .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
        .body(
            encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: run.0.clone(),
                pane_id: pane.into(),
                session_id: session.into(),
                target_ids: target.into_iter().map(str::to_owned).collect(),
                command_id: command_id.into(),
                payload_digest: intent.payload_digest().to_vec(),
                reconcile_only: matches!(intent, Intent::MemberRebind { target: "", .. }),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    if !prepared.status().is_success() {
        return prepared;
    }
    fixture
        .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
        .header(
            FORMATION_PREPARATION_HEADER,
            prepared.headers()[FORMATION_PREPARATION_HEADER].clone(),
        )
        .body(
            encode_proto(&ExecuteFormationEntryRequest {
                command: Some(command),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
}

pub(super) async fn write_window_message(
    fixture: &Fixture,
    run: &RunId,
    member: &MemberId,
    (pane, session): (&str, &str),
    body: &str,
) -> azami_protocol::azami::v1::TeamMessageReceipt {
    let digest = digest(body);
    let intent = Intent::MessageWrite(digest);
    let prepared = fixture
        .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
        .body(
            encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: run.0.clone(),
                pane_id: pane.into(),
                session_id: session.into(),
                payload_digest: intent.payload_digest().to_vec(),
                message_write: PrepareTeamMessage {
                    destination: Some(Destination::OwnMemberId(member.0.clone())),
                    body_sha256: digest.to_vec(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let proof = prepared.headers()[FORMATION_PREPARATION_HEADER].clone();
    let prepared: PrepareFormationEntryResponse =
        decode_proto(&prepared.bytes().await.unwrap()).unwrap();
    let response = fixture
        .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
        .header(FORMATION_PREPARATION_HEADER, proof)
        .body(
            encode_proto(&ExecuteFormationEntryRequest {
                command: Some(Command::SubmitMessage(Box::new(SubmitTeamMessage {
                    command_id: prepared.message_command_id,
                    body: body.as_bytes().to_vec(),
                    ..Default::default()
                }))),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let response: ExecuteFormationEntryResponse =
        decode_proto(&response.bytes().await.unwrap()).unwrap();
    let Some(execute_formation_entry_response::Result::Message(message)) = response.result else {
        panic!("expected a Message");
    };
    let Some(team_message_response::Result::Recorded(receipt)) = message.result else {
        panic!("expected a recorded Message");
    };
    *receipt
}

#[tokio::test]
async fn enrolled_create_accepts_a_replaced_source_window_without_moving_its_old_seat() {
    Fixture::sqlite(async |fixture| exercise_replaced_source_create(fixture).await).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_enrolled_create_accepts_a_replaced_source_window() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    Fixture::with_database(url)
        .await
        .run(async |fixture| exercise_replaced_source_create(fixture).await)
        .await;
}

async fn exercise_replaced_source_create(fixture: &Fixture) {
    use azami_protocol::azami::v1::{
        ReadPickerViewRequest, ReadPickerViewResponse, SeatAdd, SeatTarget, StartRunRequest,
        StartRunResponse, WorkerCreateSource,
    };

    let transport = &fixture.transport;
    let old_team = RunId("run:old-claude-team".into());
    let old_session = r#"["herdr:claude","claude","c7a08a8d-7489-4367-b615-57380a386f5a"]"#;
    let new_session = r#"["herdr:claude","claude","e167dc6e-e24b-4eef-ada8-b2d26d78e56e"]"#;
    fixture
        .seed_at_session(&old_team.0, "owner", old_session)
        .await;
    let old_events = transport
        .storage
        .read_run_events(&old_team)
        .await
        .unwrap()
        .len();
    transport
        .storage
        .remember_direct_window("node", &old_team.0, old_session, "old-window")
        .await
        .unwrap();
    transport.connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY.into(),
        ],
    );
    let pane = |pane_id: &str, window: &str, session: &str| ObservedPane {
        pane_id: pane_id.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: session.into(),
            foreground_launch: Some("a".repeat(64)),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let report = async |sequence, old_present| {
        let window = if old_present {
            "first-window"
        } else {
            "new-window"
        };
        let mut panes = vec![
            pane(&old_team.0, window, new_session),
            pane("neighbor", "neighbor-window", "neighbor-session"),
        ];
        use azami_protocol::azami::v1::{OwnedLaunchObservation, OwnedLaunchProvider};
        use azami_protocol::owned_session::{NATIVE_LAUNCH_TARGET_PREFIX, OwnedSessionProvider};

        let launch = "a".repeat(32);
        panes.push(ObservedPane {
            target_kind: azami_protocol::azami::v1::ObservedTargetKind::IndependentLaunch.into(),
            pane_id: format!("{NATIVE_LAUNCH_TARGET_PREFIX}{launch}"),
            session: ObservedSession {
                agent_runtime_id: Some("codex".into()),
                session_id: OwnedSessionProvider::Codex.session_id(&launch),
                owned_launch: OwnedLaunchObservation {
                    launch_id: launch,
                    provider: OwnedLaunchProvider::Codex.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
        if old_present {
            panes.push(pane("different-pane", "old-window", old_session));
        }
        fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes,
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    };
    let source = WorkerCreateSource {
        pane_id: old_team.0.clone(),
        session_id: new_session.into(),
        intent_digest: vec![1; 32],
        ..Default::default()
    };
    let picker = async || {
        let response = fixture
            .rpc("FormationService/ReadPickerView", "directory-worker")
            .body(
                encode_proto(&ReadPickerViewRequest {
                    worker_create: source.clone().into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let response: ReadPickerViewResponse = decode_proto(&response).unwrap();
        response
    };
    report(1, true).await;
    let source_binding = SeatBinding {
        node_id: "node".into(),
        pane_id: source.pane_id.clone(),
        session_id: source.session_id.clone(),
        window_id: None,
    };
    let previous = transport
        .connections
        .observed_seat_identity(&source_binding)
        .unwrap()
        .1;
    let create = async |command: &str, name: &str| {
        let bearer = if command == "unknown-worker" {
            "unknown-worker"
        } else {
            "directory-worker"
        };
        let (pane, session) = if command == "neighbor-seat" {
            ("neighbor", "neighbor-session")
        } else {
            (old_team.0.as_str(), new_session)
        };
        let destination = SeatBinding {
            node_id: "node".into(),
            pane_id: pane.into(),
            session_id: session.into(),
            window_id: None,
        };
        let (_, revision, _) = transport
            .connections
            .observed_seat_identity(&destination)
            .unwrap();
        fixture
            .rpc("FormationService/StartRun", bearer)
            .body(
                encode_proto(&StartRunRequest {
                    worker_create: source.clone().into(),
                    team_name: name.into(),
                    formation_toml: format!(
                        "version = 1\nid = '{name}'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                    ),
                    command_id: command.into(),
                    initial_seats: vec![SeatAdd {
                        role_id: "lead".into(),
                        member_id: "new-leader".into(),
                        target: SeatTarget {
                            node_id: destination.node_id,
                            pane_id: destination.pane_id,
                            session_id: destination.session_id,
                            binding_revision: if command == "stale-binding" {
                                previous.clone()
                            } else {
                                revision
                            },
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    assert!(
        !picker()
            .await
            .panes
            .iter()
            .any(|pane| pane.pane.pane_id == old_team.0)
    );
    assert!(
        !create("while-old-present", "old-present")
            .await
            .status()
            .is_success()
    );

    report(2, false).await;
    assert!(
        picker()
            .await
            .panes
            .iter()
            .any(|pane| pane.pane.pane_id == old_team.0)
    );
    for command in ["unknown-worker", "neighbor-seat", "stale-binding"] {
        let response = create(command, "replacement-team").await;
        assert!(!response.status().is_success(), "{command} created a Team");
        let rejected = RunId(azami_protocol::start_run_id(command));
        let events = transport.storage.read_run_events(&rejected).await.unwrap();
        assert!(events.is_empty(), "{command} wrote Team events");
    }
    let response = create("create-replacement", "replacement-team")
        .await
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let response: StartRunResponse = decode_proto(&response).unwrap();
    assert_eq!(response.team_name, "replacement-team");
    let discovered = fixture
        .rpc("WorkerService/DiscoverMemberSeats", "directory-worker")
        .body(
            encode_proto(&azami_protocol::azami::v1::DiscoverMemberSeatsRequest {
                pane_id: old_team.0.clone(),
                session_id: new_session.into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let discovered: azami_protocol::azami::v1::DiscoverMemberSeatsResponse =
        decode_proto(&discovered).unwrap();
    assert_eq!(discovered.seats.len(), 1);
    assert_eq!(discovered.seats[0].run_id, response.run_id);
    assert_eq!(
        transport
            .storage
            .read_run_events(&old_team)
            .await
            .unwrap()
            .len(),
        old_events
    );
    assert!(
        !create("already-occupied", "occupied")
            .await
            .status()
            .is_success()
    );
}

#[tokio::test]
async fn member_add_rejects_a_second_seat_in_the_same_live_window() {
    Fixture::sqlite(async |fixture| {
        check_member_add_window_conflict(fixture, ReseatWindow::Unique).await
    })
    .await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_member_add_rejects_a_second_seat_in_the_same_live_window() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| check_member_add_window_conflict(fixture, ReseatWindow::Unique).await)
        .await;
}

#[tokio::test]
async fn reseat_waits_for_a_missing_window_id() {
    Fixture::sqlite(async |fixture| {
        check_member_add_window_conflict(fixture, ReseatWindow::Missing).await
    })
    .await;
}

#[tokio::test]
async fn reseat_waits_for_a_unique_window_id() {
    Fixture::sqlite(async |fixture| {
        check_member_add_window_conflict(fixture, ReseatWindow::Duplicate).await
    })
    .await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_reseat_waits_for_a_missing_window_id() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| check_member_add_window_conflict(fixture, ReseatWindow::Missing).await)
        .await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_reseat_waits_for_a_unique_window_id() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            check_member_add_window_conflict(fixture, ReseatWindow::Duplicate).await
        })
        .await;
}

#[tokio::test]
async fn sqlite_stale_dispatch_does_not_block_delivery_after_reseat() {
    Fixture::sqlite(async |fixture| {
        check_member_add_window_conflict(fixture, ReseatWindow::StaleDispatch).await
    })
    .await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_stale_dispatch_does_not_block_delivery_after_reseat() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            check_member_add_window_conflict(fixture, ReseatWindow::StaleDispatch).await
        })
        .await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReseatWindow {
    Unique,
    Missing,
    Duplicate,
    StaleDispatch,
}

async fn check_member_add_window_conflict(fixture: &mut Fixture, scenario: ReseatWindow) {
    use azami_formation::Run;
    use azami_protocol::azami::v1::{SeatReseat, SeatingWindowOccupied, seating_change::Action};
    use azami_protocol::{
        WORKER_DELIVERY_OFFERS_CAPABILITY, WORKER_OBSERVATIONS_CAPABILITY,
        azami::v1::{
            DirectDeliveryOutcome, DirectDeliveryRoute, ReportDirectDeliveryOutcomeRequest,
        },
    };
    use futures_util::{FutureExt as _, StreamExt as _};
    let transport = &fixture.transport;
    transport.connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        [
            WORKER_OBSERVATIONS_CAPABILITY,
            WORKER_DELIVERY_OFFERS_CAPABILITY,
            WORKER_DIRECT_DELIVERY_CAPABILITY,
        ]
        .map(str::to_owned)
        .to_vec(),
    );
    let mut deliveries = transport
        .connections
        .subscribe("node", "generation")
        .unwrap();
    let run = RunId("run:scope-probe".into());
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let definition = FormationDefinition::from_toml(
        "version=1\nid='scope'\ncoordinator='lead'\n\
         [[roles]]\nid='lead'\n[[roles]]\nid='review'\n\
         [[roles]]\nid='test'\n[[roles]]\nid='spare'\n",
    )
    .unwrap();
    transport
        .lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "scope-probe",
                occurred_at: 1,
                actor: &actor,
            },
            InitialSeating {
                start: RunStart {
                    definition,
                    definition_digest: "fixture".into(),
                    azami_version: "test".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: RoleId("lead".into()),
                    member: MemberId("lead-member".into()),
                    binding: SeatBinding {
                        node_id: "node".into(),
                        pane_id: "lead-pane".into(),
                        session_id: "lead-session".into(),
                        window_id: None,
                    },
                }],
            },
            |_| true,
        )
        .await
        .unwrap();
    let project = async || {
        let history = transport.storage.read_run_events(&run).await.unwrap();
        Run::replay(
            &history
                .into_iter()
                .map(|row| row.entry.event)
                .collect::<Vec<_>>(),
        )
        .unwrap()
    };
    let initial_revision =
        crate::run_commands::seating_revision_token(&project().await.seating_revision(&[]));
    let pane = |id: &str, window: &str, session: &str| ObservedPane {
        pane_id: id.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: session.into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let observe = async |sequence, window: &str, session: &str| {
        let mut panes = vec![
            pane("lead-pane", "lead-window", "lead-session"),
            pane("shared-pane", window, session),
            pane("spare-pane", "other-window", "spare-session"),
        ];
        if sequence == 2 {
            match scenario {
                ReseatWindow::Unique => {}
                ReseatWindow::Missing => panes[1].window_id = None,
                ReseatWindow::Duplicate | ReseatWindow::StaleDispatch => {
                    panes.push(pane("duplicate-pane", window, "alias-session"))
                }
            }
            panes.push(pane(
                "old-pane",
                "original-window",
                "unrelated-conversation",
            ));
        }
        if sequence == 3 && scenario == ReseatWindow::StaleDispatch {
            panes.push(pane(
                "old-pane",
                "original-window",
                "unrelated-conversation",
            ));
        }
        if sequence == 3 && scenario == ReseatWindow::Unique {
            panes.push(pane("alias-pane", window, "alias-session"));
        }
        fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes,
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    };
    let target = |target: &str| {
        let observed = transport
            .connections
            .picker_observations()
            .into_iter()
            .find(|view| view.pane.pane_id == target)
            .unwrap();
        SeatTarget {
            node_id: "node".into(),
            pane_id: target.into(),
            session_id: observed.pane.session.session_id.clone(),
            binding_revision: observed.binding_revision.unwrap(),
            ..Default::default()
        }
    };
    let add = |role: &str, member: &str, pane: &str| WireChange {
        action: Some(Action::Add(Box::new(SeatAdd {
            role_id: role.into(),
            member_id: member.into(),
            target: target(pane).into(),
            ..Default::default()
        }))),
        ..Default::default()
    };
    let submit = async |cmd: &str,
                        revision: &str,
                        changes: Vec<WireChange>,
                        intent: Option<Vec<u8>>| {
        let intent = intent.unwrap_or_else(|| {
            let mut additions = Vec::new();
            let mut deletions = Vec::new();
            let mut reseats = Vec::new();
            for change in &changes {
                match change.action.as_ref().unwrap() {
                    Action::Add(add) => additions.push(serde_json::json!([
                        add.role_id,
                        add.member_id,
                        add.target.pane_id
                    ])),
                    Action::Vacate(vacate) => deletions.push(serde_json::json!(vacate.member_id)),
                    Action::Reseat(reseat) => reseats.push(serde_json::json!([
                        reseat.source_role_id,
                        reseat.destination_role_id,
                        reseat.member_id
                    ])),
                    _ => unreachable!("fixture only adds, vacates, and reseats Members"),
                }
            }
            serde_json::to_vec(&serde_json::json!([2, additions, deletions, reseats])).unwrap()
        });
        write_for_window(
            fixture,
            &run,
            ("lead-pane", "lead-session"),
            Intent::MemberSeating(&intent),
            None,
            cmd,
            ApplySeatingPlanRequest {
                run_id: run.0.clone(),
                command_id: cmd.into(),
                seating_plan_revision: revision.into(),
                changes,
                seating_intent: Some(intent.clone()),
                ..Default::default()
            }
            .into(),
        )
        .await
    };
    let paused_dispatch = if scenario == ReseatWindow::StaleDispatch {
        let (reached, wait) = tokio::sync::oneshot::channel();
        *transport
            .direct_dispatch
            .before_marking_direct_window
            .lock()
            .unwrap() = Some(reached);
        Some(wait)
    } else {
        None
    };
    observe(1, "original-window", "old-conversation").await;
    let paused_dispatch = if let Some(wait) = paused_dispatch {
        Some(
            tokio::time::timeout(crate::HANG_GUARD, wait)
                .await
                .expect("dispatch must capture the original window before reseat")
                .unwrap(),
        )
    } else {
        None
    };
    assert!(
        submit(
            "first",
            &initial_revision,
            vec![add("review", "first-member", "shared-pane")],
            None
        )
        .await
        .status()
        .is_success()
    );
    let original = MemberId("first-member".into());
    observe(2, "same-window", "old-conversation").await;
    let before = transport.storage.direct_seats_for_team(&run).await.unwrap();
    assert_eq!(before[&original.0].2.as_deref(), Some("original-window"));
    let reseat = SeatingChange::Reseat {
        source: RoleId("review".into()),
        destination: RoleId("test".into()),
        member: original.clone(),
        binding: project().await.seat_binding(&original).unwrap().clone(),
    };
    let revision =
        crate::run_commands::seating_revision_token(&project().await.seating_revision(&[reseat]));
    submit(
        "reseat",
        &revision,
        vec![WireChange {
            action: Some(Action::Reseat(Box::new(SeatReseat {
                source_role_id: "review".into(),
                destination_role_id: "test".into(),
                member_id: original.0.clone(),
                target: target("shared-pane").into(),
                ..Default::default()
            }))),
            ..Default::default()
        }],
        None,
    )
    .await
    .error_for_status()
    .unwrap();
    if let Some(resume) = paused_dispatch {
        let seats = transport.storage.direct_seats_for_team(&run).await.unwrap();
        assert_eq!(
            seats[&original.0].2, None,
            "reseat must leave the duplicate window unmarked"
        );
        let (reached, wait) = tokio::sync::oneshot::channel();
        *transport
            .direct_dispatch
            .before_waiting_direct_read
            .lock()
            .unwrap() = Some(reached);
        resume.send(()).unwrap();
        let marked = tokio::time::timeout(crate::HANG_GUARD, wait)
            .await
            .expect("old dispatch must finish processing its window markers")
            .unwrap();
        marked.send(()).unwrap();
        observe(3, "same-window", "old-conversation").await;
    }
    let body = "The next Message must reach the current window";
    let receipt = write_window_message(
        fixture,
        &run,
        &original,
        ("lead-pane", "lead-session"),
        body,
    )
    .await;
    let delivery_id = format!("delivery:{}", receipt.message_id);
    if matches!(scenario, ReseatWindow::Missing | ReseatWindow::Duplicate) {
        transport.push_direct_node("node", None).await;
        while let Some(Some(delivery)) = deliveries.next().now_or_never() {
            let delivery = delivery.unwrap();
            assert_ne!(
                delivery.delivery_id, delivery_id,
                "Message offered to {}",
                delivery.pane_id
            );
        }
        let seats = transport.storage.direct_seats_for_team(&run).await.unwrap();
        assert_eq!(
            seats[&original.0].2, None,
            "uncertain window ID was written to the placement"
        );
        observe(3, "same-window", "old-conversation").await;
    }
    if scenario == ReseatWindow::StaleDispatch {
        transport.push_direct_node("node", None).await;
    }
    let offer = tokio::time::timeout(crate::HANG_GUARD, async {
        while let Some(delivery) = deliveries.next().await {
            let delivery = delivery.unwrap();
            if delivery.delivery_id == delivery_id {
                return delivery;
            }
        }
        panic!("Worker delivery subscription ended");
    })
    .await;
    let offer = match offer {
        Ok(offer) => offer,
        Err(error) => {
            let seats = transport.storage.direct_seats_for_team(&run).await.unwrap();
            panic!(
                "Message was not offered ({error}): {}, stored window {:?}",
                receipt.notice_state, seats[&original.0].2
            );
        }
    };
    assert_eq!(offer.action.as_known(), Some(DeliveryAction::DirectHandOff));
    assert_eq!(offer.pane_id, "shared-pane");
    assert_eq!(offer.window_id.as_deref(), Some("same-window"));
    assert_eq!(offer.message.body, body);
    fixture
        .rpc(
            "DirectDeliveryService/ReportDirectDeliveryOutcome",
            "directory-worker",
        )
        .body(
            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                delivery_id,
                connection_generation: "generation".into(),
                window_id: offer.window_id.clone(),
                direct_offer_reference: offer.direct_offer_reference.clone(),
                outcome: DirectDeliveryOutcome::HandedOff.into(),
                route: DirectDeliveryRoute::SessionSocket.into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    if scenario != ReseatWindow::Unique {
        return;
    }
    observe(3, "same-window", "new-conversation").await;
    let fresh_revision =
        crate::run_commands::seating_revision_token(&project().await.seating_revision(&[]));
    assert_ne!(fresh_revision, initial_revision);
    let stale = submit(
        "stale",
        &initial_revision,
        vec![add("review", "stale-member", "shared-pane")],
        None,
    )
    .await;
    observe(4, "same-window", "another-conversation").await;
    let fresh_revision =
        crate::run_commands::seating_revision_token(&project().await.seating_revision(&[]));
    let fresh = submit(
        "fresh",
        &fresh_revision,
        vec![add("later", "fresh-member", "shared-pane")],
        Some(
            serde_json::to_vec(&serde_json::json!([3, "member-add", run.0, [
                {"role": "later", "label": "shared-pane"}
            ]]))
            .unwrap(),
        ),
    )
    .await;
    for refusal in [stale, fresh] {
        assert_eq!(refusal.status(), reqwest::StatusCode::BAD_REQUEST);
        let body: serde_json::Value =
            serde_json::from_slice(&refusal.bytes().await.unwrap()).unwrap();
        assert_eq!(body["message"], "seating_window_occupied");
        let expected = connectrpc::ErrorDetail::from_message(
            "azami.v1.SeatingWindowOccupied",
            &SeatingWindowOccupied {
                member_id: "first-member".into(),
                team_id: run.0.clone(),
                ..Default::default()
            },
        );
        assert_eq!(body["details"], serde_json::json!([expected]));
    }
    assert!(
        submit(
            "distinct",
            &initial_revision,
            vec![add("spare", "spare-member", "spare-pane")],
            None
        )
        .await
        .status()
        .is_success()
    );
    observe(5, "replacement-window", "replacement-conversation").await;
    assert!(
        submit(
            "replacement",
            &initial_revision,
            vec![add("review", "replacement-member", "shared-pane")],
            None
        )
        .await
        .status()
        .is_success()
    );
    let projected = project().await;
    assert_eq!(
        projected
            .seat_binding(&MemberId("first-member".into()))
            .unwrap()
            .session_id,
        "old-conversation"
    );
    assert_eq!(
        projected
            .seat_binding(&MemberId("replacement-member".into()))
            .unwrap()
            .session_id,
        "replacement-conversation"
    );
    observe(6, "replacement-window", "another-replacement").await;
    let replacement = MemberId("replacement-member".into());
    let removal = SeatingChange::Vacate {
        role: RoleId("review".into()),
        member: replacement.clone(),
    };
    let revision =
        crate::run_commands::seating_revision_token(&project().await.seating_revision(&[removal]));
    submit(
        "replace-in-plan",
        &revision,
        vec![
            WireChange {
                action: Some(Action::Vacate(Box::new(SeatVacate {
                    role_id: "review".into(),
                    member_id: replacement.0.clone(),
                    ..Default::default()
                }))),
                ..Default::default()
            },
            add("review", "next-member", "shared-pane"),
        ],
        None,
    )
    .await
    .error_for_status()
    .unwrap();
    let projected = project().await;
    assert!(projected.seat_binding(&replacement).is_none());
    assert_eq!(
        projected
            .seat_binding(&MemberId("next-member".into()))
            .unwrap()
            .session_id,
        "another-replacement"
    );
}

#[tokio::test]
async fn node_picker_view_lists_only_its_node_and_keeps_occupied_panes_unselectable() {
    use azami_protocol::azami::v1::{ReadPickerViewRequest, ReadPickerViewResponse};

    Fixture::sqlite(async |fixture| {
        fixture
            .seed_at_session("occupied", "owner", "seated-session")
            .await;
        azami_storage::test_fixtures::seed_enrolled_worker(
            &fixture.transport.storage,
            "other-node",
            &fixture.origin,
            &digest("other-worker"),
        )
        .await
        .unwrap();
        let connections = &fixture.transport.connections;
        connections.connect(
            "other-node",
            "other-generation",
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let pane = |pane_id: &str, session: &str| ObservedPane {
            pane_id: pane_id.into(),
            window_id: Some(format!("{pane_id}-window")),
            session: ObservedSession {
                session_id: session.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        for (node, generation, panes) in [
            (
                "node",
                "generation",
                vec![
                    pane("vacant", "free-session"),
                    pane("occupied", "seated-session"),
                ],
            ),
            (
                "other-node",
                "other-generation",
                vec![pane("remote", "remote-session")],
            ),
        ] {
            connections
                .report_observations(
                    node,
                    ReportObservationsRequest {
                        connection_generation: generation.into(),
                        sequence: 1,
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
        let request = |bearer, run_id| {
            fixture.rpc("FormationService/ReadPickerView", bearer).body(
                encode_proto(&ReadPickerViewRequest {
                    enrolled_current_panes: true,
                    run_id,
                    ..Default::default()
                })
                .unwrap(),
            )
        };
        let response = request("directory-worker", None)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let response: ReadPickerViewResponse = decode_proto(&response).unwrap();
        assert_eq!(response.panes.len(), 2);
        assert!(response.panes.iter().all(|pane| pane.node_id == "node"));
        assert!(
            response
                .panes
                .iter()
                .any(|pane| pane.pane.pane_id == "vacant" && pane.binding_revision.is_some())
        );
        assert!(
            response
                .panes
                .iter()
                .any(|pane| pane.pane.pane_id == "occupied" && pane.binding_revision.is_none())
        );
        for (bearer, run_id) in [
            ("unknown-worker", None),
            ("directory-worker", Some("occupied".into())),
        ] {
            assert!(
                !request(bearer, run_id)
                    .send()
                    .await
                    .unwrap()
                    .status()
                    .is_success()
            );
        }
    })
    .await;
}

#[tokio::test]
async fn first_pane_list_distinguishes_pending_publication_from_a_different_session() {
    Fixture::sqlite(async |fixture| {
        let list = async |session: &str| {
            fixture
                .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
                .body(
                    encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(Intent::PaneList.route() as u8).into(),
                        pane_id: "a".into(),
                        session_id: session.into(),
                        payload_digest: Intent::PaneList.payload_digest().to_vec(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };
        let assert_refusal = async |response: reqwest::Response, status, message| {
            let actual = response.status();
            let error: serde_json::Value =
                serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
            assert_eq!(actual, status, "{error}");
            assert_eq!(error["message"], message);
        };

        fixture
            .transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::default())),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_refusal(
            list("caller").await,
            StatusCode::SERVICE_UNAVAILABLE,
            azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
        )
        .await;
        fixture.observe(2, "other-session").await;
        assert_refusal(
            list("caller").await,
            StatusCode::FORBIDDEN,
            "Member binding is no longer current",
        )
        .await;
        assert_refusal(
            list("other-session").await,
            StatusCode::BAD_REQUEST,
            "member_pane_unseated",
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn enrolled_create_reports_pending_proof_for_the_listed_caller() {
    use azami_protocol::azami::v1::{
        ReadPickerViewRequest, ReadPickerViewResponse, WorkerCreateSource,
    };

    Fixture::sqlite(async |fixture| {
        let read = async |bearer: &str, session: &str, list| {
            fixture
                .rpc("FormationService/ReadPickerView", bearer)
                .body(
                    encode_proto(&ReadPickerViewRequest {
                        worker_create: WorkerCreateSource {
                            pane_id: "a".into(),
                            session_id: session.into(),
                            intent_digest: vec![1; 32],
                            ..Default::default()
                        }
                        .into(),
                        enrolled_current_panes: list,
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };
        let expect_denial = async |response: reqwest::Response, status, reason| {
            let actual = response.status();
            let error: serde_json::Value =
                serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
            assert_eq!(actual, status, "{error}");
            assert_eq!(error["message"], reason);
        };
        expect_denial(
            read("directory-worker", "a", true).await,
            StatusCode::SERVICE_UNAVAILABLE,
            azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
        )
        .await;

        fixture.observe(1, "a").await;
        fixture.observe_with_continuity(2, "a", true).await;
        expect_denial(
            read("directory-worker", "other-session", true).await,
            StatusCode::FORBIDDEN,
            "run_actor_required",
        )
        .await;
        expect_denial(
            read("unknown-worker", "a", true).await,
            StatusCode::UNAUTHORIZED,
            "Worker credential rejected",
        )
        .await;
        let response = read("directory-worker", "a", true).await;
        let status = response.status();
        let body = response.bytes().await.unwrap();
        assert!(
            status.is_success(),
            "{status}: {}",
            String::from_utf8_lossy(&body)
        );
        let view: ReadPickerViewResponse = decode_proto(&body).unwrap();
        assert!(view.enrolled_current_panes);
        let [pane] = view.panes.as_slice() else {
            panic!("expected the retained caller pane");
        };
        assert_eq!(pane.node_id, "node");
        assert_eq!(pane.pane.pane_id, "a");
        assert_eq!(pane.pane.session.session_id, "a");
        assert!(pane.binding_revision.is_none());
        assert!(pane.seating_issue.is_set());

        // Use the same source claimed by team create, withhold the next
        // binding report until its creation view has answered.
        let waiting = read("directory-worker", "a", false).await;
        fixture.observe(3, "a").await;
        let recovered = read("directory-worker", "a", false)
            .await
            .error_for_status()
            .unwrap();
        let recovered: ReadPickerViewResponse =
            decode_proto(&recovered.bytes().await.unwrap()).unwrap();
        assert!(recovered.panes.iter().any(|pane| {
            pane.pane.pane_id == "a"
                && pane.pane.session.session_id == "a"
                && pane.binding_revision.is_some()
        }));
        expect_denial(
            read("directory-worker", "other-session", false).await,
            StatusCode::FORBIDDEN,
            "run_actor_required",
        )
        .await;
        assert!(
            fixture
                .transport
                .storage
                .revoke_worker_registration("node")
                .await
                .unwrap()
        );
        expect_denial(
            read("directory-worker", "a", false).await,
            StatusCode::UNAUTHORIZED,
            "Worker credential rejected",
        )
        .await;
        expect_denial(
            waiting,
            StatusCode::SERVICE_UNAVAILABLE,
            azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn sqlite_move_lookup_accepts_the_moves_fenced_offer_deferral() {
    Fixture::sqlite(async |fixture| exercise_move_lookup_with_fenced_offer(fixture, false).await)
        .await;
}

#[tokio::test]
async fn sqlite_cross_node_move_makes_rebound_task_discoverable_on_destination() {
    Fixture::sqlite(async |fixture| exercise_move_lookup_with_fenced_offer(fixture, true).await)
        .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_move_lookup_accepts_the_moves_fenced_offer_deferral() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| exercise_move_lookup_with_fenced_offer(fixture, false).await)
        .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_cross_node_move_makes_rebound_task_discoverable_on_destination() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| exercise_move_lookup_with_fenced_offer(fixture, true).await)
        .await;
}

async fn exercise_move_lookup_with_fenced_offer(fixture: &mut Fixture, cross_node: bool) {
    use azami_formation::{DeliveryDeferralReason, DeliveryRecoveryProof, RunEvent, Task, TaskId};
    use azami_protocol::azami::v1::{MemberRebindResult, MoveCoordinatorRequest};

    let team = RunId("run:fenced-move".into());
    let member = MemberId("leader".into());
    let source = SeatBinding {
        node_id: "node".into(),
        pane_id: team.0.clone(),
        session_id: "old-conversation".into(),
        window_id: None,
    };
    fixture
        .seed_at_session(&team.0, "operator", &source.session_id)
        .await;
    let task = TaskId("task:create-fenced-move-task".into());
    let predecessor = DeliveryId("delivery:create-fenced-move-task".into());
    let issue = async |command: &str| {
        fixture
            .transport
            .storage
            .append_task_fenced_delivery_ordered(
                &azami_storage::NewLedgerEvent {
                    event_id: command.into(),
                    command_id: Some(command.into()),
                    occurred_at: 2,
                    source_at: None,
                    actor: azami_storage::LedgerActor {
                        member: Some(member.clone()),
                        role: Some(RoleId("lead".into())),
                        session_id: Some(source.session_id.clone()),
                        ..Default::default()
                    },
                    node_id: None,
                    causation_id: None,
                    event: RunEvent {
                        run: team.clone(),
                        transition: RunTransition::IssueTask {
                            by: member.clone(),
                            task: Task {
                                id: TaskId(format!("task:{command}")),
                                member: member.clone(),
                                summary: "Retain this Task through the Move".into(),
                                touching: vec![],
                                acceptance: vec![],
                            },
                        },
                    },
                },
                &source,
                azami_storage::TaskOfferChecks::default(),
                |_, _| Ok(("generation".into(), true)),
            )
            .await
            .unwrap()
    };
    let assigned = issue("create-fenced-move-task").await;
    assert_eq!(
        assigned.projection.delivery_recovery_proof(&predecessor),
        Some(DeliveryRecoveryProof::BeforeAdmission)
    );
    assert_eq!(
        assigned.projection.delivery_deferral_reason(&predecessor),
        None
    );

    let handed_off = DeliveryId("delivery:handed-off-move-task".into());
    issue("handed-off-move-task").await;
    fixture
        .transport
        .lifecycle
        .record_delivery_receipt_with_credential(
            (&source.node_id, None),
            &DeliveryCommand {
                delivery: &handed_off,
                command_id: "handed-off-receipt",
                occurred_at: 3,
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    issue("cancelled-move-task").await;
    fixture
        .transport
        .lifecycle
        .cancel_task_with_entry(
            &RunCommand {
                run: &team,
                command_id: "cancel-before-move",
                occurred_at: 4,
            },
            &RunPrincipal {
                run: team.clone(),
                member: member.clone(),
                role: RoleId("lead".into()),
                binding: source.clone(),
                placement_event: None,
            },
            TaskId("task:cancelled-move-task".into()),
            "Cancel the other Task before moving.".into(),
            None,
        )
        .await
        .unwrap();

    let (node, generation, credential) = if cross_node {
        azami_storage::test_fixtures::seed_enrolled_worker(
            &fixture.transport.storage,
            "destination-node",
            &fixture.origin,
            &digest("destination-worker"),
        )
        .await
        .unwrap();
        fixture.transport.connections.connect(
            "destination-node",
            "destination-generation",
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        fixture
            .transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::default())),
                    ..Default::default()
                },
            )
            .unwrap();
        (
            "destination-node",
            "destination-generation",
            "destination-worker",
        )
    } else {
        ("node", "generation", "directory-worker")
    };
    fixture
        .transport
        .connections
        .report_observations(
            node,
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "replacement-pane".into(),
                            window_id: Some("replacement-window".into()),
                            session: ObservedSession {
                                session_id: "replacement-conversation".into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();

    let move_seat = async |lookup| {
        fixture
            .rpc("WorkerService/MoveCoordinator", credential)
            .body(
                encode_proto(&MoveCoordinatorRequest {
                    team_id: team.0.clone(),
                    member_id: member.0.clone(),
                    pane_id: "replacement-pane".into(),
                    session_id: "replacement-conversation".into(),
                    command_id: "move-with-unadmitted-fence".into(),
                    lookup,
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let original = move_seat(false).await;
    let status = original.status();
    let body = original.bytes().await.unwrap();
    assert_eq!(
        status,
        reqwest::StatusCode::OK,
        "the original Move must succeed: {}",
        String::from_utf8_lossy(&body)
    );
    let moved: MemberRebindResult = decode_proto(&body).unwrap();
    assert_eq!(moved.restored.pane_id, "replacement-pane");
    let [registered] = moved.registered_deliveries.as_slice() else {
        panic!("the original Move must continue the fenced Task once");
    };
    assert_eq!(registered.task_id, task.0);
    if cross_node {
        let storage = &fixture.transport.storage;
        let (_, candidates) = storage
            .deferred_delivery_candidates(node, generation, None, 0, &mut Default::default())
            .await
            .unwrap();
        let [candidate] = candidates.as_slice() else {
            panic!("the new Node must discover only the committed rebound Delivery");
        };
        assert_eq!(candidate.delivery.0, registered.delivery_id);
        assert_eq!(candidate.root, predecessor);
        let (_, old_candidates) = storage
            .deferred_delivery_candidates(
                &source.node_id,
                "generation",
                None,
                0,
                &mut Default::default(),
            )
            .await
            .unwrap();
        assert!(
            old_candidates.is_empty(),
            "the old Node must not recover the moved Task"
        );
    }
    let rows = fixture
        .transport
        .storage
        .read_run_events(&team)
        .await
        .unwrap();
    let move_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.entry.command_id.as_deref() == Some("move-with-unadmitted-fence"))
        .map(|row| &row.entry.event.transition)
        .collect();
    assert!(matches!(
        move_rows.as_slice(),
        [
            RunTransition::MemberRebound { .. },
            RunTransition::DeferDelivery {
                delivery,
                reason: DeliveryDeferralReason::BindingChanged,
                ..
            },
            RunTransition::RegisterReboundDelivery {
                predecessor: rebound_from,
                before_admission: true,
                ..
            }
        ] if delivery == &predecessor && rebound_from == &predecessor
    ));
    let node_for = |event: &str| {
        rows.iter()
            .find(|row| row.entry.event_id == event)
            .and_then(|row| row.entry.node_id.as_deref())
    };
    assert_eq!(node_for(&registered.delivery_id), Some(node));
    assert_eq!(node_for(&predecessor.0), Some(source.node_id.as_str()));
    assert_eq!(
        node_for(&format!("rebind-deferred:{}", registered.delivery_id)),
        Some(source.node_id.as_str())
    );

    let recovered = move_seat(true).await;
    let status = recovered.status();
    let body = recovered.bytes().await.unwrap();
    assert_eq!(
        status,
        reqwest::StatusCode::OK,
        "the existing Command must return the original Move: {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(decode_proto::<MemberRebindResult>(&body).unwrap(), moved);
    assert_eq!(
        fixture
            .transport
            .storage
            .read_run_events(&team)
            .await
            .unwrap(),
        rows
    );
}

#[tokio::test]
async fn sqlite_initial_snapshot_reads_unchanged_seats_in_one_batch() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    initial_snapshot_reads_unchanged_seats_in_one_batch(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_initial_snapshot_reads_unchanged_seats_in_one_batch() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    initial_snapshot_reads_unchanged_seats_in_one_batch(database.url()).await;
}

async fn initial_snapshot_reads_unchanged_seats_in_one_batch(url: &str) {
    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            let storage = &fixture.transport.storage;
            let mut counts = Vec::new();
            for width in [1, 50] {
                let generation = format!("snapshot-{width}");
                fixture.transport.connections.connect(
                    "node",
                    &generation,
                    WorkerResources::default(),
                    vec![
                        WORKER_OBSERVATIONS_CAPABILITY.into(),
                        WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                    ],
                );
                let panes = (0..width)
                    .map(|index| ObservedPane {
                        pane_id: format!("pane-{index}"),
                        window_id: Some(format!("window-{index}")),
                        window_seatable: true,
                        session: ObservedSession {
                            session_id: format!("session-{index}"),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    })
                    .collect();
                let before = azami_storage::test_fixtures::ledger_read_count(storage);
                let started = std::time::Instant::now();
                fixture
                    .rpc("WorkerService/ReportObservations", "directory-worker")
                    .body(
                        encode_proto(&ReportObservationsRequest {
                            connection_generation: generation,
                            sequence: 1,
                            report: Some(report_observations_request::Report::Snapshot(Box::new(
                                ObservationSnapshot {
                                    panes,
                                    ..Default::default()
                                },
                            ))),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
                let reads = azami_storage::test_fixtures::ledger_read_count(storage) - before;
                eprintln!(
                    "snapshot-width={width}\treads={reads}\telapsed-us={}",
                    started.elapsed().as_micros()
                );
                counts.push(reads);
            }
            if std::env::var_os("AZAMI_J23_TRIAL").is_none() {
                assert_eq!(
                    counts,
                    [1, 1],
                    "discovery must read the Node once per initial snapshot"
                );
            }
        })
        .await;
}

#[tokio::test]
async fn sqlite_initial_snapshot_keeps_a_concurrent_continuation_addressable_for_close() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    concurrent_continuation_during_initial_snapshot(database.url(), false).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_initial_snapshot_keeps_a_concurrent_continuation_addressable_for_close() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    concurrent_continuation_during_initial_snapshot(database.url(), false).await;
}

#[tokio::test]
async fn sqlite_initial_snapshot_leaves_ambiguous_continuation_window_unmarked() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    concurrent_continuation_during_initial_snapshot(database.url(), true).await;
    database.close().unwrap();
}

async fn concurrent_continuation_during_initial_snapshot(url: &str, ambiguous: bool) {
    use crate::workers::direct_delivery::ObservedWindowWork;
    use azami_storage::continuation::ContinuationUse;

    Fixture::with_renderers(url, None, Some(|_, _| Some("Team closed".into())))
        .await
        .run(async |fixture| {
        let transport = &fixture.transport;
        let storage = &transport.storage;
        let resumed = reopened(true, false);
        let anchor = SeatBinding {
            node_id: "node".into(),
            pane_id: FOLLOW_OLD.into(),
            window_id: None,
            session_id: FOLLOW_SESSION.into(),
        };
        let destination = SeatBinding {
            pane_id: FOLLOW_NEW.into(),
            session_id: resumed.session.session_id.clone(),
            ..anchor.clone()
        };
        let sender = pane("sender", 43, "sender-conversation", true, false);
        let sender_binding = SeatBinding {
            node_id: "node".into(),
            pane_id: sender.pane_id.clone(),
            window_id: None,
            session_id: sender.session.session_id.clone(),
        };
        let run = RunId("run:continuation-during-snapshot".into());
        let recipient = MemberId("recipient".into());
        transport
            .lifecycle
            .start_named_with_admission(&SeatingCommand {
                    run: &run,
                    command_id: "start",
                    occurred_at: 1,
                    actor: &SeatingActor::Operator {
                        operator_id: "owner".into(),
                    },
                }, InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'reader'\n",
                        ).unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "test".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "owner".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![
                        SeatingChange::Add {
                            role: RoleId("lead".into()),
                            member: MemberId("sender".into()),
                            binding: sender_binding.clone(),
                        },
                        SeatingChange::Add {
                            role: RoleId("reader".into()),
                            member: recipient.clone(),
                            binding: anchor.clone(),
                        },
                    ],
                }, azami_formation::TeamName::parse("continuation-snapshot").unwrap(), None, azami_storage::SeatingAdmission::new(|_| true))
            .await
            .unwrap();
        for seat in [&anchor, &sender_binding] {
            storage
                .remember_direct_window("node", &seat.pane_id, &seat.session_id, &seat.pane_id)
                .await
                .unwrap();
        }
        let generation = "first";
        transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into(), WORKER_DIRECT_DELIVERY_CAPABILITY.into()],
        );
        let _subscription = transport.connections.subscribe("node", generation).unwrap();
        let mut panes = vec![original(), resumed, sender];
        if ambiguous {
            let mut duplicate = second(true);
            duplicate.window_id = Some(FOLLOW_NEW.into());
            panes.push(duplicate);
        }
        transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence: 1,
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
        let dispatcher = transport.direct_dispatcher();
        let seats = dispatcher.observation_seats("node").await.unwrap();
        let window = transport
            .connections
            .direct_windows("node")
            .unwrap()
            .remove(FOLLOW_NEW)
            .unwrap();
        assert!(!seats.contains_key(FOLLOW_NEW));
        let work = ObservedWindowWork::for_window(&[], &window);

        // The initial snapshot has published its view and read the old seats.
        // Commit the continuation before it completes the destination window.
        let now = crate::workers::now_ms().unwrap();
        let continuation = ContinuationUse {
            anchor: &anchor,
            destination: &destination,
            generation,
            order: 1,
            prompt: "first-continuation",
            revision: "destination-revision",
            scope_revision: "source-scope",
            expires_at_ms: now + 30_000,
            anchor_launch: "original-launch",
            anchor_transcript: "original-transcript",
            destination_launch: "resumed-launch",
            destination_transcript: "resumed-transcript",
        };
        let digest = digest("directory-worker");
        let credential = (fixture.origin.as_str(), &digest);
        let plan = storage
            .plan_continuation(credential, &continuation)
            .await
            .unwrap();
        let outcome = storage
            .commit_continuation(credential, &continuation, &plan, now, async || {
                let guard = transport.connections.create_observations.clone().read_owned().await;
                let window = transport.connections.verified_continuation_window(
                    generation,
                    &destination,
                    Some(FOLLOW_NEW.into()),
                );
                (guard, Ok(window))
            })
            .await
            .unwrap();
        assert_eq!(outcome.teams.len(), 1);
        assert!(outcome.teams[0].moved);

        dispatcher
            .complete_observed_window(
                "node",
                generation,
                FOLLOW_NEW,
                &window,
                credential,
                Some(work),
            )
            .await;
        let sender_coordinator = RunPrincipal {
            run: run.clone(),
            member: MemberId("sender".into()),
            role: RoleId("lead".into()),
            binding: sender_binding.clone(),
            placement_event: None,
        };
        let response = crate::run_commands::end_run_with_authority(
            &transport.lifecycle,
            &sender_coordinator,
            azami_protocol::azami::v1::EndRunRequest {
                command_id: "close".into(),
                run_id: run.0.clone(),
                closure_notice_language: Some("en".into()),
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap()
        .body;
        assert_eq!(response.closure_notices_reported, Some(true));
        if ambiguous {
            assert_eq!(response.notice_roles_without_window, ["reader"]);
            assert_eq!(response.unconfirmed_notice_roles, ["lead"]);
        } else {
            assert!(
                response.notice_roles_without_window.is_empty(),
                "the new window must be available for the closure notice: {:?}",
                response.notice_roles_without_window
            );
            assert_eq!(response.unconfirmed_notice_roles, ["lead", "reader"]);
        }
    })
    .await;
}
