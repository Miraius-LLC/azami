use super::*;
use azami_formation::RunTransition;
use azami_protocol::{
    FORMATION_PREPARATION_HEADER, WORKER_DELIVERY_OFFERS_CAPABILITY,
    WORKER_DELIVERY_RECEIPTS_CAPABILITY, WORKER_DIRECT_DELIVERY_CAPABILITY,
    azami::v1::{
        DeliveryAction, DeliveryDeferralReason, DirectDeliveryOutcome,
        ExecuteFormationEntryRequest, ExecuteFormationEntryResponse, LookupTeamMessage,
        PrepareFormationEntryRequest, PrepareFormationEntryResponse, PrepareTeamMessage,
        ReportDeliveryDeferralRequest, ReportDirectDeliveryOutcomeRequest, SubmitTeamMessage,
        execute_formation_entry_request::Command, execute_formation_entry_response,
        prepare_team_message::Destination,
    },
    formation_entry::Intent,
};
use futures_util::StreamExt as _;
use sha2::Sha256;

mod window_notice;
use window_notice::WindowNoticeCase;

#[derive(Clone, Copy, Debug)]
enum ClosureHandoff {
    Receipt,
    LostStartAcknowledgement,
    Unconfirmed,
    Disconnect,
    Reconnect,
    RenumberedPane,
    HeldBeforeInput,
    EndpointUnavailable,
}

#[tokio::test]
async fn sqlite_team_close_commits_before_notice_handoff() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_closure_handoffs(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_team_close_commits_before_notice_handoff() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_closure_handoffs(database.url()).await;
}

async fn exercise_closure_handoffs(url: &str) {
    Fixture::with_renderers(url, None, Some(|_, _| Some("Team closed".into())))
        .await
        .run(async |fixture| {
            let connections = &fixture.transport.connections;
            connections.connect(
                "unrelated-node",
                "unrelated-generation",
                WorkerResources::default(),
                vec![WORKER_DIRECT_DELIVERY_CAPABILITY.into()],
            );
            let _subscription = connections
                .subscribe("unrelated-node", "unrelated-generation")
                .unwrap();
            let (_, gate) = connections.direct_gate("unrelated-node").unwrap();
            let _held = gate.lock().await;
            for handoff in [
                ClosureHandoff::Receipt,
                ClosureHandoff::LostStartAcknowledgement,
                ClosureHandoff::Unconfirmed,
                ClosureHandoff::Disconnect,
                ClosureHandoff::Reconnect,
                ClosureHandoff::RenumberedPane,
                ClosureHandoff::HeldBeforeInput,
                ClosureHandoff::EndpointUnavailable,
            ] {
                close_with_handoff(fixture, handoff).await;
            }
        })
        .await;
}

async fn close_with_handoff(fixture: &Fixture, handoff: ClosureHandoff) {
    use azami_protocol::azami::v1::{EndRunRequest, codex_delivery_check::State};
    let suffix = format!("{handoff:?}").to_ascii_lowercase();
    let team = format!("run:close-{suffix}");
    let run = RunId(team.clone());
    let command = format!("close-{suffix}");
    let generation = format!("generation-{suffix}");
    fixture.seed(&team, "operator").await;
    let coordinator = fixture.coordinator_for(&team).await;
    let transport = &fixture.transport;
    transport
        .lifecycle
        .rename_team_with_entry(
            &coordinator,
            &azami_application::RunCommand {
                run: &run,
                command_id: &format!("name-{suffix}"),
                occurred_at: 2,
            },
            &azami_formation::TeamName::parse(&format!("close-{suffix}")).unwrap(),
            || Ok(()),
            None,
        )
        .await
        .unwrap();
    let connect = |generation: &str| {
        transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DELIVERY_OFFERS_CAPABILITY,
                WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                WORKER_DIRECT_DELIVERY_CAPABILITY,
                azami_protocol::WORKER_CODEX_DELIVERY_CHECKS_CAPABILITY,
                azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY,
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        );
        transport.connections.subscribe("node", generation).unwrap()
    };
    let mut deliveries = connect(&generation);
    observe_closure_window(fixture, &team, &generation).await;
    if matches!(
        handoff,
        ClosureHandoff::Reconnect | ClosureHandoff::RenumberedPane
    ) {
        transport
            .connections
            .request_disconnect("node", &generation);
    }
    let ordinary_placement = if matches!(
        handoff,
        ClosureHandoff::Receipt | ClosureHandoff::HeldBeforeInput
    ) {
        use azami_formation::message::MessageRoute;
        use azami_storage::messages::MessageScope;
        use sha2::Digest as _;

        let sender = RunId("run:closure-message-sender".into());
        fixture.seed(&sender.0, "operator").await;
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: sender.0.clone(),
            session_id: sender.0.clone(),
            window_id: None,
        };
        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &sender,
            member: &MemberId("leader".into()),
            binding: &binding,
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let body = b"An ordinary Message offered before Team closure";
        let prepared = transport
            .storage
            .prepare_message(
                scope,
                MessageRoute::TeamCoordinator(run.clone()),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let recorded = transport
            .storage
            .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
            .await
            .unwrap();
        transport.push_direct_to(&prepared.recipient).await;
        let offer = next(&mut deliveries).await;
        assert_eq!(
            offer.delivery_id,
            format!("delivery:{}", recorded.receipt.id)
        );
        assert_eq!(offer.message.body.as_bytes(), body);
        if matches!(handoff, ClosureHandoff::HeldBeforeInput) {
            report_closure_check(fixture, &generation, &offer, State::HeldBeforeInput, "").await;
            assert_eq!(
                azami_storage::test_fixtures::direct_input_evidence(
                    &transport.storage,
                    &offer.delivery_id
                )
                .await
                .unwrap()
                .0,
                2,
            );
        }
        let placement = transport
            .connections
            .direct_offer_placement(
                "node",
                &generation,
                &offer.delivery_id,
                "closure-window",
                (offer.direct_offer_reference.as_deref(), false),
            )
            .unwrap()
            .expect("ordinary offer has a current placement")
            .0;
        Some((offer.delivery_id, placement))
    } else {
        None
    };
    let close = async {
        let result = crate::run_commands::end_run_with_authority(
            &transport.lifecycle,
            &coordinator,
            EndRunRequest {
                command_id: command.clone(),
                run_id: team,
                closure_notice_language: Some("en".into()),
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap();
        result.body
    };
    let result = tokio::time::timeout(Duration::from_secs(3), close)
        .await
        .expect("an unrelated dispatch gate must not delay Close");
    assert_eq!(result.closure_notices_reported, Some(true));
    assert_eq!(result.unconfirmed_notice_roles, ["lead"]);
    assert!(
        transport
            .storage
            .direct_seats_for_team(&run)
            .await
            .unwrap()
            .is_empty()
    );
    let pane = if matches!(handoff, ClosureHandoff::RenumberedPane) {
        "renumbered-pane"
    } else {
        run.0.as_str()
    };
    let generation = if matches!(
        handoff,
        ClosureHandoff::Reconnect | ClosureHandoff::RenumberedPane
    ) {
        let replacement = format!("{generation}-reconnected");
        deliveries = connect(&replacement);
        if matches!(handoff, ClosureHandoff::RenumberedPane) {
            for (sequence, window, session) in [
                (1, "other-window", run.0.as_str()),
                (2, "closure-window", "other-conversation"),
            ] {
                report_closure_window(fixture, &replacement, sequence, &run.0, window, session)
                    .await;
                transport.push_direct_node("node", None).await;
                assert!(
                    tokio::time::timeout(Duration::from_millis(50), deliveries.next())
                        .await
                        .is_err(),
                    "a different window or conversation must not receive the notice"
                );
            }
            report_closure_window(fixture, &replacement, 3, pane, "closure-window", &run.0).await;
            transport.push_direct_node("node", None).await;
        } else {
            observe_closure_window(fixture, &run.0, &replacement).await;
        }
        replacement
    } else {
        generation
    };
    let deliver = async {
        let first = tokio::time::timeout(Duration::from_secs(3), deliveries.next())
            .await
            .expect("the closure notice must reach the verified window after Close")
            .unwrap()
            .unwrap();
        let offer = if let Some((ordinary, _)) = &ordinary_placement {
            let second = next(&mut deliveries).await;
            let (withdrawal, notice) =
                if first.action.as_known() == Some(DeliveryAction::WithdrawDirect) {
                    (first, second)
                } else {
                    (second, first)
                };
            assert_eq!(
                withdrawal.action.as_known(),
                Some(DeliveryAction::WithdrawDirect)
            );
            assert_eq!(&withdrawal.delivery_id, ordinary);
            notice
        } else {
            first
        };
        assert_eq!(offer.message.body, "Team closed");
        assert_eq!(offer.run_id, run.0);
        assert_eq!(offer.pane_id, pane);
        assert_eq!(offer.expected_session_id, run.0);
        assert_eq!(offer.window_id.as_deref(), Some("closure-window"));
        let offer = match handoff {
            ClosureHandoff::HeldBeforeInput => {
                recover_held_closure(fixture, &generation, &mut deliveries, offer).await
            }
            ClosureHandoff::EndpointUnavailable => {
                use futures_util::FutureExt as _;
                let refuse = async |offer: &Delivery| {
                    fixture
                        .rpc(
                            "DirectDeliveryService/ReportDirectDeliveryOutcome",
                            "directory-worker",
                        )
                        .body(
                            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                                delivery_id: offer.delivery_id.clone(),
                                connection_generation: generation.clone(),
                                window_id: offer.window_id.clone(),
                                direct_offer_reference: offer.direct_offer_reference.clone(),
                                outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                                reason: azami_formation::message::DIRECT_AGENT_UNAVAILABLE.into(),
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
                refuse(&offer).await;
                transport.push_direct_node("node", None).await;
                assert!(deliveries.next().now_or_never().is_none());
                let retry = next(&mut deliveries).await;
                refuse(&retry).await;
                // Advance the offer's clock without sleeping through the notice deadline.
                assert!(
                    !transport.connections.retry_unavailable_agents(
                        "node",
                        &generation,
                        Instant::now() + Duration::from_secs(301),
                    ),
                    "an expired closure notice must not wake dispatch"
                );
                transport.maintain_direct_offers("node", &generation).await;
                let resumed = next(&mut deliveries).await;
                assert_eq!(resumed.delivery_id, retry.delivery_id);
                assert_ne!(resumed.direct_offer_reference, retry.direct_offer_reference);
                assert_eq!(retry.delivery_id, offer.delivery_id);
                assert_ne!(retry.direct_offer_reference, offer.direct_offer_reference);
                assert_eq!(resumed.expected_session_id, offer.expected_session_id);
                assert_eq!(resumed.window_id, offer.window_id);
                assert_eq!(resumed.message, offer.message);
                assert!(!resumed.retransmission);
                resumed
            }
            _ => offer,
        };
        match handoff {
            ClosureHandoff::Receipt
            | ClosureHandoff::Reconnect
            | ClosureHandoff::RenumberedPane
            | ClosureHandoff::HeldBeforeInput
            | ClosureHandoff::EndpointUnavailable => {
                if let Some((_, placement)) = ordinary_placement {
                    assert_eq!(
                        transport
                            .connections
                            .direct_offer_placement(
                                "node",
                                &generation,
                                &offer.delivery_id,
                                "closure-window",
                                (offer.direct_offer_reference.as_deref(), false)
                            )
                            .unwrap()
                            .as_ref()
                            .map(|(placement, ..)| placement.as_str()),
                        Some(placement.as_str()),
                        "the ordinary Message and the closure notice use the same retired placement"
                    );
                    let (_, dispatch) = transport.connections.direct_gate("node").unwrap();
                    let _held = dispatch.lock().await;
                    transport.connections.withdraw_retired_direct_placements(
                        "node",
                        &generation,
                        &dispatch,
                        &[placement].into_iter().collect(),
                    );
                }
                fixture
                    .rpc(
                        "DirectDeliveryService/ReportDirectDeliveryOutcome",
                        "directory-worker",
                    )
                    .body(
                        encode_proto(&ReportDirectDeliveryOutcomeRequest {
                            delivery_id: offer.delivery_id,
                            connection_generation: generation.clone(),
                            window_id: offer.window_id,
                            direct_offer_reference: offer.direct_offer_reference,
                            outcome: DirectDeliveryOutcome::HandedOff.into(),
                            route: azami_protocol::azami::v1::DirectDeliveryRoute::Terminal.into(),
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
            ClosureHandoff::Disconnect => {
                transport
                    .connections
                    .request_disconnect("node", &generation);
            }
            ClosureHandoff::LostStartAcknowledgement => {
                transport
                    .storage
                    .lose_next_prepared_commit_acknowledgement();
                let reference = offer.short_reference;
                let receipt = fixture
                    .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
                    .body(
                        encode_proto(&RecordDeliveryReceiptRequest {
                            command_id: format!("hook-turn-started:{reference}"),
                            connection_generation: Some(generation.clone()),
                            receipt: azami_protocol::azami::v1::DeliveryReceipt {
                                delivery_id: reference.clone(),
                                stage: azami_protocol::azami::v1::ReceiptStage::TurnStarted.into(),
                                source: azami_protocol::azami::v1::ReceiptSource::AgentHook.into(),
                                ..Default::default()
                            }
                            .into(),
                            hook_evidence: azami_protocol::azami::v1::DeliveryHookEvidence {
                                session_id: run.0.clone(),
                                token_digest: Sha256::digest(reference.as_bytes()).to_vec(),
                                ..Default::default()
                            }
                            .into(),
                            require_input_admission: true,
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap();
                assert!(!receipt.status().is_success());
                assert!(
                    receipt.text().await.unwrap().contains("commit_unknown"),
                    "the receipt committed without an acknowledgement"
                );
                assert_eq!(
                    azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                        &transport.storage,
                        &offer.delivery_id,
                    )
                    .await
                    .unwrap(),
                    1,
                );
            }
            ClosureHandoff::Unconfirmed => (),
        }
    };
    deliver.await;
    let received = matches!(
        handoff,
        ClosureHandoff::Receipt
            | ClosureHandoff::LostStartAcknowledgement
            | ClosureHandoff::Reconnect
            | ClosureHandoff::RenumberedPane
            | ClosureHandoff::HeldBeforeInput
            | ClosureHandoff::EndpointUnavailable
    );
    assert_eq!(
        transport
            .storage
            .closing_notice_status(&command, &MemberId("leader".into()))
            .await,
        if received { "received" } else { "pending" },
    );
    if matches!(
        handoff,
        ClosureHandoff::Receipt
            | ClosureHandoff::Reconnect
            | ClosureHandoff::RenumberedPane
            | ClosureHandoff::HeldBeforeInput
            | ClosureHandoff::EndpointUnavailable
    ) {
        transport.push_direct_node("node", None).await;
        assert!(
            tokio::time::timeout(Duration::from_millis(50), deliveries.next())
                .await
                .is_err(),
            "the confirmed closure notice must not be offered again"
        );
    }
    let events = transport.storage.read_run_events(&run).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|row| matches!(row.entry.event.transition, RunTransition::End))
            .count(),
        1,
    );
}

async fn report_closure_check(
    fixture: &Fixture,
    generation: &str,
    offer: &Delivery,
    state: azami_protocol::azami::v1::codex_delivery_check::State,
    session: &str,
) {
    use azami_protocol::azami::v1::{CodexDeliveryCheck, DirectDeliveryRoute};
    fixture
        .rpc(
            "DirectDeliveryService/ReportDirectDeliveryOutcome",
            "directory-worker",
        )
        .body(
            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                delivery_id: offer.delivery_id.clone(),
                connection_generation: generation.into(),
                window_id: offer.window_id.clone(),
                direct_offer_reference: offer.direct_offer_reference.clone(),
                outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                route: DirectDeliveryRoute::SessionQueue.into(),
                codex_check: CodexDeliveryCheck {
                    state: state.into(),
                    session_id: session.into(),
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
}

async fn recover_held_closure(
    fixture: &Fixture,
    generation: &str,
    deliveries: &mut ServiceStream<Delivery>,
    offer: Delivery,
) -> Delivery {
    use azami_protocol::azami::v1::codex_delivery_check::State;
    report_closure_check(fixture, generation, &offer, State::HeldBeforeInput, "").await;
    let transport = &fixture.transport;
    assert_eq!(
        azami_storage::test_fixtures::direct_input_evidence(&transport.storage, &offer.delivery_id)
            .await
            .unwrap()
            .0,
        2
    );

    // The observation still names the old conversation. A heartbeat can now check its restored endpoint.
    transport.maintain_direct_offers("node", generation).await;
    let check = tokio::time::timeout(Duration::from_secs(1), deliveries.next())
        .await
        .expect("the closed Team's held notice must get a recovery check")
        .unwrap()
        .unwrap();
    assert_eq!(check.delivery_id, offer.delivery_id);
    assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
    assert!(check.message.as_option().is_none());
    assert_eq!(check.expected_session_id, offer.expected_session_id);
    report_closure_check(
        fixture,
        generation,
        &offer,
        State::Loaded,
        "different-session",
    )
    .await;
    transport.push_direct_node("node", None).await;
    use futures_util::FutureExt as _;
    assert!(deliveries.next().now_or_never().is_none());

    report_closure_check(
        fixture,
        generation,
        &offer,
        State::Loaded,
        &check.expected_session_id,
    )
    .await;
    let recovered = next(deliveries).await;
    assert_eq!(recovered.delivery_id, offer.delivery_id);
    assert_eq!(recovered.message, offer.message);
    assert_eq!(recovered.window_id, offer.window_id);
    assert_eq!(recovered.expected_session_id, offer.expected_session_id);
    assert!(!recovered.retransmission);
    recovered
}

async fn observe_closure_window(fixture: &Fixture, team: &str, generation: &str) {
    report_closure_window(fixture, generation, 1, team, "closure-window", team).await;
}

async fn report_closure_window(
    fixture: &Fixture,
    generation: &str,
    sequence: u64,
    pane: &str,
    window: &str,
    session: &str,
) {
    fixture
        .rpc("WorkerService/ReportObservations", "directory-worker")
        .body(
            encode_proto(&ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: pane.to_owned(),
                            window_id: Some(window.into()),
                            session: ObservedSession {
                                session_id: session.to_owned(),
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
}

#[tokio::test]
async fn sqlite_direct_dispatch_uses_the_window_after_session_attachment() {
    Fixture::sqlite(direct_dispatch_uses_the_window_after_session_attachment()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_direct_dispatch_uses_the_window_after_session_attachment() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(direct_dispatch_uses_the_window_after_session_attachment())
        .await;
}

fn direct_dispatch_uses_the_window_after_session_attachment() -> impl AsyncFnOnce(&mut Fixture) {
    use azami_formation::message::MessageRoute;
    use azami_storage::messages::MessageScope;
    use futures_util::FutureExt as _;

    async |fixture| {
        const NODE: &str = "node";
        const GENERATION: &str = "generation";
        const SENDER: &str = "run:sender";
        const RECIPIENT: &str = "run:recipient";
        const WINDOW: &str = "recipient-window";
        let transport = &fixture.transport;
        let connections = &transport.connections;
        let storage = &transport.storage;
        fixture.seed(SENDER, "owner").await;
        let recipient = RunId(RECIPIENT.into());
        let member = MemberId("leader".into());
        transport.lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &recipient,
                    command_id: "start-recipient",
                    occurred_at: 1,
                    actor: &SeatingActor::Operator { operator_id: "owner".into() },
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                        ).unwrap(),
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
                        member: member.clone(),
                        binding: SeatBinding {
                            node_id: NODE.into(),
                            pane_id: RECIPIENT.into(),
                            window_id: Some(WINDOW.into()),
                            session_id: String::new(),
                        },
                    }],
                },
                |_| true,
            )
            .await.unwrap();

        connections.connect(
            NODE,
            GENERATION,
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
        );
        let mut stream = connections.subscribe(NODE, GENERATION).unwrap();
        let pane = |name: &str, window: &str, session: Option<&str>| ObservedPane {
            pane_id: name.into(),
            window_id: Some(window.into()),
            session: session
                .map(|session_id| ObservedSession {
                    session_id: session_id.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let observe = |sequence, recipient| {
            connections
                .report_observations(
                    NODE,
                    ReportObservationsRequest {
                        connection_generation: GENERATION.into(),
                        sequence,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: vec![pane(SENDER, "sender-window", Some(SENDER)), recipient],
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    },
                )
                .unwrap();
        };
        observe(1, pane(RECIPIENT, WINDOW, None));
        storage
            .remember_direct_window(NODE, SENDER, SENDER, "sender-window")
            .await
            .unwrap();
        let binding = SeatBinding {
            node_id: NODE.into(),
            pane_id: SENDER.into(),
            session_id: SENDER.into(),
            window_id: None,
        };
        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &RunId(SENDER.into()),
            member: &member,
            binding: &binding,
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let send = async |body: &[u8]| {
            let prepared = storage
                .prepare_message(
                    scope,
                    MessageRoute::TeamCoordinator(recipient.clone()),
                    Sha256::digest(body).into(),
                )
                .await
                .unwrap();
            let written = storage
                .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
                .await
                .unwrap();
            format!("delivery:{}", written.receipt.id)
        };
        let delivery = send(b"Wait for the original conversation").await;
        observe(
            2,
            pane(RECIPIENT, "different-window", Some("different-session")),
        );
        let (pause, reached) = tokio::sync::oneshot::channel();
        *transport
            .direct_dispatch
            .before_waiting_direct_read
            .lock()
            .unwrap() = Some(pause);
        let attach = async {
            let resume = reached.await.unwrap();
            observe(3, pane(RECIPIENT, WINDOW, Some("original-session")));
            let windows = connections.direct_windows(NODE).unwrap();
            transport
                .direct_dispatcher()
                .complete_observed_window(
                    NODE,
                    GENERATION,
                    RECIPIENT,
                    &windows[RECIPIENT],
                    scope.credential,
                    None,
                )
                .await;
            let waiting = storage
                .waiting_direct_messages(NODE, Some(RECIPIENT))
                .await
                .unwrap();
            assert!(waiting.iter().any(|row| row.delivery_id == delivery));
            resume.send(()).unwrap();
        };
        tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(transport.push_direct_node(NODE, Some(RECIPIENT)), attach);
        })
        .await
        .expect("attach the conversation before the waiting deliveries are read");
        let offer = next(&mut stream).await;
        assert_eq!(
            offer.delivery_id, delivery,
            "a restored window must receive the original Message: {}",
            offer.message.body
        );
        assert_eq!(offer.expected_session_id, "original-session");
        assert_eq!(
            azami_storage::test_fixtures::fixture_direct_message_notice_count(storage, &delivery)
                .await
                .unwrap(),
            0,
            "dispatch must not record a notice for the restored window",
        );
        assert!(stream.next().now_or_never().is_none());
    }
}

#[tokio::test]
async fn waiting_message_wakes_when_the_duplicate_window_disappears() {
    Fixture::sqlite(waiting_message_and_late_refusal()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_waiting_message_and_late_refusal() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(waiting_message_and_late_refusal())
        .await;
}

fn waiting_message_and_late_refusal() -> impl AsyncFnOnce(&mut Fixture) {
    use azami_formation::message::MessageRoute;
    use azami_storage::messages::{MessageNotice, MessageOutcome, MessageScope};
    use futures_util::FutureExt as _;

    async |fixture| {
        let transport = &fixture.transport;
        let storage = &transport.storage;
        let target = "run:recipient";
        fixture.seed("a", "owner").await;
        fixture.seed(target, "owner").await;
        let connect = |generation| {
            transport.connections.connect(
                "node",
                generation,
                WorkerResources::default(),
                vec![
                    WORKER_OBSERVATIONS_CAPABILITY.into(),
                    WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                    WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                    azami_protocol::WORKER_DIRECT_RECONCILIATION_CAPABILITY.into(),
                    azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY.into(),
                ],
            );
            transport.connections.subscribe("node", generation).unwrap()
        };
        let generation = "generation";
        let mut deliveries = connect(generation);

        let report = async |generation: &str, sequence, report| {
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
        let pane = |id: &str, session: &str, window: &str| ObservedPane {
            pane_id: id.into(),
            window_id: Some(window.into()),
            session: ObservedSession {
                session_id: session.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let snapshot = |mut recipient: Vec<ObservedPane>| {
            recipient.push(pane("a", "a", "sender-window"));
            report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                panes: recipient,
                ..Default::default()
            }))
        };
        let original = || pane(target, target, "recipient-window");
        report(generation, 1, snapshot(vec![original()])).await;
        report(generation, 2, snapshot(vec![])).await;

        let team = RunId("a".into());
        let member = MemberId("leader".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "a".into(),
            session_id: "a".into(),
            window_id: None,
        };
        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &team,
            member: &member,
            binding: &binding,
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let body = b"A waiting Message";
        let prepared = storage
            .prepare_message(
                scope,
                MessageRoute::TeamCoordinator(RunId(target.into())),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let written = storage
            .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
            .await
            .unwrap();
        let delivery = format!("delivery:{}", written.receipt.id);
        transport.push_direct_to(&prepared.recipient).await;
        let notice = next(&mut deliveries).await;
        let lookup = async || {
            let MessageOutcome::Recorded(message) = storage
                .lookup_message(scope, &prepared.command_id)
                .await
                .unwrap()
            else {
                panic!("the original Message must still exist");
            };
            message.notice
        };
        let sent = storage.sent_messages(scope, true).await.unwrap();
        assert_eq!(sent.messages.len(), 1);
        let missing = Some("The recipient's seated window is no longer available.");
        assert_eq!(sent.messages[0].reason.as_deref(), missing);
        assert_eq!(notice.delivery_id, format!("non-delivery:{delivery}"));

        report(
            generation,
            3,
            snapshot(vec![
                original(),
                pane("duplicate-pane", target, "recipient-window"),
            ]),
        )
        .await;
        transport.push_direct_node("node", None).await;
        assert!(
            deliveries.next().now_or_never().is_none(),
            "a duplicate window cannot receive input"
        );
        report(
            generation,
            4,
            report_observations_request::Report::PaneRemovedId("duplicate-pane".into()),
        )
        .await;

        let offered = next_for(&mut deliveries, &delivery).await;
        assert_eq!(offered.pane_id, target);
        assert_eq!(offered.window_id.as_deref(), Some("recipient-window"));
        assert_eq!(
            offered.action.as_known(),
            Some(DeliveryAction::DirectHandOff)
        );
        assert!(!offered.retransmission);
        assert_eq!(offered.message.body.as_bytes(), body);
        transport.push_direct_node("node", None).await;
        assert!(deliveries.next().now_or_never().is_none());
        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: delivery,
                    connection_generation: generation.into(),
                    window_id: offered.window_id.clone(),
                    direct_offer_reference: offered.direct_offer_reference.clone(),
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                    route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        assert!(matches!(
            lookup().await,
            MessageNotice::Direct {
                stage: "handed_off",
                ..
            }
        ));

        let run = RunId(target.into());
        let authority = azami_storage::RebindAuthority::Owner("owner");
        let (_, previous) = storage
            .read_rebind_placement(&run, &authority, &member)
            .await
            .unwrap();
        let session = "claude:tty:42:123:original";
        storage
            .rebind_member_with_delivery(
                azami_storage::MemberRebind {
                    run: &run,
                    member: &member,
                    previous_placement: &previous,
                    destination: &SeatBinding {
                        node_id: "node".into(),
                        pane_id: target.into(),
                        session_id: session.into(),
                        window_id: None,
                    },
                    binding_revision: "plain-claude",
                    command_id: "plain-claude",
                    occurred_at: 2,
                },
                authority,
                azami_storage::RebindDelivery::Native,
                async |_, _| Ok(((), Ok(Some("recipient-window".into())))),
            )
            .await
            .unwrap();
        let claude = || pane(target, session, "recipient-window");
        report(generation, 5, snapshot(vec![claude()])).await;
        let body = b"Refused before Claude input";
        let prepared = storage
            .prepare_message(
                scope,
                MessageRoute::TeamCoordinator(run),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let written = storage
            .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
            .await
            .unwrap();
        let delivery = format!("delivery:{}", written.receipt.id);
        transport.push_direct_to(&prepared.recipient).await;
        let offer = next_for(&mut deliveries, &delivery).await;
        assert!(!offer.retransmission);
        assert_eq!(offer.expected_session_id, session);
        assert_eq!(offer.message.body.as_bytes(), body);
        assert!(offer.direct_offer_reference.is_some());

        // Record observation loss before releasing the input offer's final refusal.
        report(generation, 6, snapshot(vec![])).await;
        transport.push_direct_node("node", None).await;
        let evidence = async || {
            azami_storage::test_fixtures::direct_input_evidence(storage, &delivery)
                .await
                .unwrap()
                .0
        };
        assert_eq!(evidence().await, 1);
        let settle = async |reference, outcome: DirectDeliveryOutcome| {
            fixture
                .rpc(
                    "DirectDeliveryService/ReportDirectDeliveryOutcome",
                    "directory-worker",
                )
                .body(
                    encode_proto(&ReportDirectDeliveryOutcomeRequest {
                        delivery_id: delivery.clone(),
                        connection_generation: generation.into(),
                        window_id: offer.window_id.clone(),
                        direct_offer_reference: reference,
                        outcome: outcome.into(),
                        route: azami_protocol::azami::v1::DirectDeliveryRoute::Unspecified.into(),
                        reason: if outcome == DirectDeliveryOutcome::NotHandedOff {
                            "The Worker could not identify the agent in the recipient's window."
                                .into()
                        } else {
                            String::new()
                        },
                        reconciliation_pending: Some(false),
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
        settle(
            Some("another-offer".into()),
            DirectDeliveryOutcome::NotHandedOff,
        )
        .await;
        assert_eq!(evidence().await, 1);
        settle(
            offer.direct_offer_reference,
            DirectDeliveryOutcome::NotHandedOff,
        )
        .await;
        assert_eq!(
            evidence().await,
            2,
            "a verified before-input refusal must resolve observation-only uncertainty",
        );

        report(generation, 7, snapshot(vec![claude()])).await;
        let fresh = next_for(&mut deliveries, &delivery).await;
        assert!(
            !fresh.retransmission,
            "the same Claude conversation needs an input offer"
        );
        assert_eq!(fresh.expected_session_id, session);
        assert_eq!(fresh.message.body.as_bytes(), body);
        assert_eq!(fresh.message.message_id, written.receipt.id);
        settle(
            fresh.direct_offer_reference,
            DirectDeliveryOutcome::HandedOff,
        )
        .await;
        assert_eq!(evidence().await, 0);
        transport.push_direct_to(&prepared.recipient).await;
        while let Some(Some(frame)) = deliveries.next().now_or_never() {
            let frame = frame.unwrap();
            assert!(
                frame.delivery_id != delivery
                    || frame.action.as_known() != Some(DeliveryAction::DirectHandOff),
                "the original Message must not get a second input offer"
            );
        }
    }
}

#[tokio::test]
async fn sqlite_waiting_message_wakes_when_the_seated_owned_conversation_returns() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    waiting_message_wakes_when_the_seated_owned_conversation_returns(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_waiting_message_wakes_when_the_seated_owned_conversation_returns() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    waiting_message_wakes_when_the_seated_owned_conversation_returns(database.url()).await;
}

async fn waiting_message_wakes_when_the_seated_owned_conversation_returns(url: &str) {
    use azami_formation::message::MessageRoute;
    use azami_protocol::azami::v1::{OwnedLaunchObservation, OwnedLaunchProvider};
    use azami_protocol::owned_session::OwnedSessionProvider;
    use azami_storage::messages::{MessageOutcome, MessageScope};
    use futures_util::FutureExt as _;

    let check = async |fixture: &mut Fixture| {
        let transport = &fixture.transport;
        let storage = &transport.storage;
        let launch = "a".repeat(32);
        let session = OwnedSessionProvider::Codex.session_id(&launch);
        let target = "run:recipient";
        let window = "recipient-window";
        let generation = "generation";
        fixture.seed("a", "owner").await;
        fixture.seed_at_session(target, "owner", &session).await;
        storage
            .remember_direct_window("node", target, &session, window)
            .await
            .unwrap();
        transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DELIVERY_OFFERS_CAPABILITY,
                WORKER_DIRECT_DELIVERY_CAPABILITY,
                azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY,
                azami_protocol::WORKER_OWNED_MESSAGE_CAPABILITY,
            ]
            .map(str::to_owned)
            .into(),
        );
        let mut deliveries = transport.connections.subscribe("node", generation).unwrap();
        let report = async |sequence, panes| {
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
        let pane = |id: &str, window: &str, session: ObservedSession| ObservedPane {
            pane_id: id.into(),
            window_id: Some(window.into()),
            session: session.into(),
            ..Default::default()
        };
        let owned = || {
            pane(
                target,
                window,
                ObservedSession {
                    session_id: session.clone(),
                    agent_runtime_id: Some("codex".into()),
                    owned_launch: OwnedLaunchObservation {
                        launch_id: launch.clone(),
                        provider: OwnedLaunchProvider::Codex.into(),
                        message_delivery_supported: true,
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                },
            )
        };
        let ordinary = |session: &str| ObservedSession {
            session_id: session.into(),
            ..Default::default()
        };
        let sender = || pane("a", "sender-window", ordinary("a"));
        let recipient = SeatBinding {
            node_id: "node".into(),
            pane_id: target.into(),
            session_id: session.clone(),
            window_id: Some(window.into()),
        };
        let observation = || {
            transport
                .connections
                .member_observation(Some(&recipient), false)
        };
        report(1, vec![sender(), owned()]).await;
        assert_eq!(observation().continuity, "current");
        report(
            2,
            vec![
                sender(),
                pane(target, "other-window", ordinary("other-session")),
                pane("other-pane", window, ordinary("alias-session")),
            ],
        )
        .await;
        assert_eq!(observation().reason.as_deref(), Some("session_mismatch"));

        let team = RunId("a".into());
        let member = MemberId("leader".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "a".into(),
            session_id: "a".into(),
            window_id: None,
        };
        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &team,
            member: &member,
            binding: &binding,
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let body = b"Only the seated owned conversation may receive this Message.";
        let prepared = storage
            .prepare_message(
                scope,
                MessageRoute::TeamCoordinator(RunId(target.into())),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let written = storage
            .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
            .await
            .unwrap();
        let delivery = format!("delivery:{}", written.receipt.id);
        transport.push_direct_node("node", None).await;
        while let Some(Some(output)) = deliveries.next().now_or_never() {
            assert_ne!(output.unwrap().delivery_id, delivery);
        }
        let sent = storage.sent_messages(scope, true).await.unwrap();
        assert_eq!(sent.messages.len(), 1);
        assert_eq!(sent.messages[0].stage, "waiting");

        report(3, vec![sender(), owned()]).await;
        assert_eq!(observation().continuity, "current");
        let offered = next_for(&mut deliveries, &delivery).await;
        assert_eq!(offered.pane_id, target);
        assert_eq!(offered.window_id.as_deref(), Some(window));
        assert!(offered.owned_binding_revision.is_some());
        assert!(!offered.retransmission);
        assert_eq!(offered.message.body.as_bytes(), body);
        let acknowledge = async |offer: azami_protocol::azami::v1::Delivery| {
            fixture
                .rpc(
                    "DirectDeliveryService/ReportDirectDeliveryOutcome",
                    "directory-worker",
                )
                .body(
                    encode_proto(&ReportDirectDeliveryOutcomeRequest {
                        delivery_id: offer.delivery_id,
                        connection_generation: generation.into(),
                        window_id: offer.window_id,
                        direct_offer_reference: offer.direct_offer_reference,
                        outcome: DirectDeliveryOutcome::OwnedMessageReceived.into(),
                        route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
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
        acknowledge(offered).await;
        let MessageOutcome::Recorded(recorded) = storage
            .lookup_message(scope, &prepared.command_id)
            .await
            .unwrap()
        else {
            panic!("the original Message must still exist");
        };
        assert_eq!(format!("delivery:{}", recorded.receipt.id), delivery);
        let sent = storage.sent_messages(scope, false).await.unwrap();
        assert_eq!(sent.messages.len(), 1);
        assert_eq!(sent.messages[0].stage, "started");
        report(4, vec![sender(), owned()]).await;
        transport.push_direct_to(&prepared.recipient).await;
        assert!(deliveries.next().now_or_never().is_none());

        let reverse_binding = SeatBinding {
            window_id: None,
            ..recipient.clone()
        };
        let reverse_scope = MessageScope {
            team: &prepared.recipient.team,
            member: &prepared.recipient.member,
            binding: &reverse_binding,
            ..scope
        };
        let reverse = storage
            .prepare_message(
                reverse_scope,
                MessageRoute::TeamCoordinator(team.clone()),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let reverse = storage
            .submit_direct_message(reverse_scope, &reverse.command_id, body, || Ok(()))
            .await
            .unwrap();
        let reverse = format!("delivery:{}", reverse.receipt.id);
        transport
            .push_direct_to(&azami_formation::message::MessageEndpoint { team, member })
            .await;
        let offer = next_for(&mut deliveries, &reverse).await;
        let process = format!("42:1:{}", "a".repeat(64));
        assert!(
            storage
                .record_direct_message_outcome(
                    &reverse,
                    "node",
                    ("sender-window", None),
                    (&fixture.origin, &credential),
                    azami_storage::messages::DirectMessageOutcome::SocketHandoff(&process),
                )
                .await
                .unwrap()
                .0
        );
        assert_eq!(offer.pane_id, "a");
        storage
            .confirm_socket_exit(
                &reverse,
                "node",
                &process,
                (&fixture.origin, &credential),
                |_| {},
            )
            .await
            .unwrap();
        let notice_id = format!("start-unconfirmed:{reverse}");
        let waiting = storage
            .waiting_direct_messages("node", Some(target))
            .await
            .unwrap();
        let deadline = waiting
            .iter()
            .find(|row| row.delivery_id == notice_id)
            .and_then(|row| row.expires_ms)
            .expect("start notice retention deadline");
        transport.push_direct_to(&prepared.recipient).await;
        let notice = next_for(&mut deliveries, &notice_id).await;
        assert!(notice.owned_binding_revision.is_some());
        assert!(notice.message.body.contains(&reverse));
        assert_eq!(notice.body_expires_at_unix_ms, Some(deadline));
        acknowledge(notice).await;
        assert!(
            storage
                .waiting_direct_messages("node", Some(target))
                .await
                .unwrap()
                .iter()
                .all(|row| row.delivery_id.strip_prefix("start-unconfirmed:")
                    != Some(reverse.as_str()))
        );
    };
    Fixture::with_database(url).await.run(check).await;
}

#[tokio::test]
async fn sqlite_direct_delivery_uses_committed_messages_and_waiting_outcomes() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    direct_delivery(database.url(), false, false).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_direct_delivery_uses_committed_messages_and_waiting_outcomes() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    direct_delivery(url, false, false).await;
}

#[tokio::test]
async fn sqlite_direct_delivery_isolates_broken_rows_and_retries_seats_once() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    direct_delivery(database.url(), true, false).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_direct_delivery_isolates_broken_rows_and_retries_seats_once() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    direct_delivery(url, true, false).await;
}

#[tokio::test]
async fn sqlite_unloaded_codex_needs_a_new_offer_before_input() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    direct_delivery(database.url(), false, true).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_unloaded_codex_needs_a_new_offer_before_input() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    direct_delivery(url, false, true).await;
}

async fn direct_delivery(url: &str, failures: bool, codex: bool) {
    Fixture::with_database(url).await.run(async |fixture| {
    for team in ["a", "run:b", "run:c", "run:legacy"] {
        fixture.seed(team, "owner").await;
    }
    let rebind = async |pane: &str, session: &str, window: &str, command: &str| {
        let storage = &fixture.transport.storage;
        let team = RunId(pane.into());
        let member = MemberId("leader".into());
        let authority = azami_storage::RebindAuthority::Owner("owner");
        let (_, previous) = storage
            .read_rebind_placement(&team, &authority, &member)
            .await
            .unwrap();
        storage
            .rebind_member_with_delivery(
                azami_storage::MemberRebind {
                    run: &team,
                    member: &member,
                    previous_placement: &previous,
                    destination: &SeatBinding {
                        node_id: "node".into(),
                        pane_id: pane.into(),
                        session_id: session.into(),
                        window_id: None,
                    },
                    binding_revision: command,
                    command_id: command,
                    occurred_at: 2,
                },
                authority,
                azami_storage::RebindDelivery::Native,
                async |_, _| Ok(((), Ok(Some(window.into())))),
            )
            .await
            .unwrap();
    };
    let connect = |generation: &str| {
        let mut capabilities = vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ];
        if !matches!(generation, "generation" | "old-worker") {
            capabilities.push(azami_protocol::WORKER_DIRECT_RECONCILIATION_CAPABILITY.into());
        }
        if generation != "generation" && !generation.starts_with("old-worker") {
            capabilities.push(azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY.into());
            if codex {
                capabilities.push(azami_protocol::WORKER_CODEX_DELIVERY_CHECKS_CAPABILITY.into());
            }
        }
        fixture.transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            capabilities,
        );
        // Use only the live subscription. No recovery or periodic scanner is running.
        fixture
            .transport
            .connections
            .subscribe("node", generation)
            .unwrap()
    };
    let observe = async |generation: &str,
                         sequence: u64,
                         receiver_pane: &str,
                         session: &str,
                         window: &str| {
        let legacy_ready_from = if generation == "unrelated" { 5 } else { 4 };
        let panes = [
            ("a", "a", "sender-window"),
            (receiver_pane, session, window),
            (
                "run:c",
                if matches!(
                    generation,
                    "restarted" | "old-worker-final" | "final-worker"
                ) {
                    "cleared-independent"
                } else {
                    "run:c"
                },
                "independent-window",
            ),
            (
                "run:legacy",
                if generation != "restarted" && sequence >= legacy_ready_from {
                    "run:legacy"
                } else {
                    "different-session"
                },
                "legacy-window",
            ),
            if generation == "restarted" && sequence >= 3 {
                ("run:move", "new-conversation", "new-window")
            } else {
                ("run:move", "run:move", "previous-window")
            },
        ]
        .into_iter()
        .map(|(pane, session, window)| ObservedPane {
            pane_id: pane.into(),
            window_id: Some(window.into()),
            session: ObservedSession {
                session_id: session.into(),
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
    let submit_from = async |(credential, pane, session): (&str, &str, &str), team: &str, text: &str| {
        let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        let intent = Intent::MessageWrite(digest);
        let prepared = fixture
            .rpc("WorkerService/PrepareFormationEntry", credential)
            .body(
                encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: "a".into(),
                    pane_id: pane.into(),
                    session_id: session.into(),
                    message_write: PrepareTeamMessage {
                        destination: Some(Destination::CoordinatorTeamId(team.into())),
                        body_sha256: digest.to_vec(),
                        ..Default::default()
                    }
                    .into(),
                    payload_digest: intent.payload_digest().to_vec(),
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
        let executed = fixture
            .rpc("WorkerService/ExecuteFormationEntry", credential)
            .header(FORMATION_PREPARATION_HEADER, proof)
            .body(
                encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(Command::SubmitMessage(Box::new(SubmitTeamMessage {
                        command_id: prepared.message_command_id.clone(),
                        body: text.as_bytes().to_vec(),
                        ..Default::default()
                    }))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        (prepared.message_command_id, executed)
    };
    let submit = async |team: &str, text: &str| {
        Box::pin(submit_from(("directory-worker", "a", "a"), team, text)).await
    };
    let send_from = async |binding, team: &str, text: &str| {
        let (_, executed) = Box::pin(submit_from(binding, team, text)).await;
        let executed = executed.error_for_status().unwrap();
        let response: ExecuteFormationEntryResponse =
            decode_proto(&executed.bytes().await.unwrap()).unwrap();
        let Some(azami_protocol::azami::v1::execute_formation_entry_response::Result::Message(
            response,
        )) = response.result
        else {
            panic!("expected a Message receipt");
        };
        let Some(azami_protocol::azami::v1::team_message_response::Result::Recorded(receipt)) =
            response.result
        else {
            panic!("expected a recorded Message");
        };
        receipt
    };
    let send = async |team: &str, text: &str| {
        let receipt = send_from(("directory-worker", "a", "a"), team, text).await;
        assert_eq!(
            receipt.notice_state,
            if matches!(
                text,
                "Use legacy delivery until the window is known" | "Unreserved legacy candidate"
            ) {
                "binding_changed"
            } else {
                "pending"
            }
        );
        assert_eq!(receipt.delivery_stage.as_deref(), Some("waiting"));
        receipt.message_id
    };
    let lookup = async |message: &str| {
        let request = TeamMessageRequest {
            action: Some(Action::Lookup(Box::new(LookupTeamMessage {
                command_id: message.strip_prefix("message:").unwrap().into(),
                ..Default::default()
            }))),
            ..Default::default()
        };
        let intent = Intent::MessageRead(&request);
        let prepared = fixture
            .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
            .body(
                encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: "a".into(),
                    pane_id: "a".into(),
                    session_id: "a".into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        assert!(
            prepared.status().is_success(),
            "lookup Prepare returned {}: {}",
            prepared.status(),
            prepared.text().await.unwrap()
        );
        let response = fixture
            .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
            .header(
                FORMATION_PREPARATION_HEADER,
                prepared.headers()[FORMATION_PREPARATION_HEADER].clone(),
            )
            .body(
                encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(Command::ReadMessage(Box::new(request))),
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
        let Some(azami_protocol::azami::v1::execute_formation_entry_response::Result::Message(
            message,
        )) = response.result
        else {
            panic!("expected Message response")
        };
        let Some(azami_protocol::azami::v1::team_message_response::Result::Recorded(receipt)) =
            message.result
        else {
            panic!("expected recorded Message")
        };
        receipt
    };
    let report_with_reference = async |generation: &str,
                                       id: &str,
                                       window: &str,
                                       outcome: DirectDeliveryOutcome,
                                       reason: &str,
                                       reference: Option<&str>| {
        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    window_id: Some(window.into()),
                    delivery_id: id.into(),
                    connection_generation: generation.into(),
                    outcome: outcome.into(),
                    reason: reason.into(),
                    direct_offer_reference: reference.map(str::to_owned),
                    route: if outcome == DirectDeliveryOutcome::CodexAwaitingPickup
                        || (outcome == DirectDeliveryOutcome::HandedOff
                            && generation != "old-worker")
                    {
                        azami_protocol::azami::v1::DirectDeliveryRoute::CodexQueued
                    } else {
                        azami_protocol::azami::v1::DirectDeliveryRoute::SessionQueue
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

    let report = async |generation: &str,
                        id: &str,
                        window: &str,
                        outcome: DirectDeliveryOutcome,
                        reason: &str| {
        report_with_reference(generation, id, window, outcome, reason, None).await
    };

    use azami_protocol::azami::v1::{
        ListSentTeamMessages, TeamMessageRequest,
        execute_formation_entry_response::Result as Entry, team_message_request::Action,
        team_message_response::Result as MessageResult,
    };
    let list_sent_from = async |(credential, pane, session): (&str, &str, &str), seat: &str, undelivered: bool| {
        let message = TeamMessageRequest {
            action: Some(Action::ListSent(Box::new(ListSentTeamMessages {
                undelivered,
                ..Default::default()
            }))),
            ..Default::default()
        };
        let intent = Intent::MessageRead(&message);
        let response = fixture
            .rpc("WorkerService/PrepareFormationEntry", credential)
            .body(
                encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: seat.into(),
                    pane_id: pane.into(),
                    session_id: session.into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let proof = response.headers()[FORMATION_PREPARATION_HEADER].clone();
        let response = fixture
            .rpc("WorkerService/ExecuteFormationEntry", credential)
            .header(FORMATION_PREPARATION_HEADER, proof)
            .body(
                encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(Command::ReadMessage(Box::new(message))),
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
        let Some(Entry::Message(response)) = response.result else {
            panic!("expected Message response")
        };
        let Some(MessageResult::Sent(page)) = response.result else {
            panic!("expected sent Messages")
        };
        page
    };
    let list_sent = async |seat: &str, undelivered: bool| {
        Box::pin(list_sent_from(("directory-worker", seat, seat), seat, undelivered)).await
    };
    let assert_sender_stage = async |id: &str, expected: &str| {
        let receipt = lookup(id).await;
        assert_eq!(receipt.delivery_stage.as_deref(), Some(expected));
        for undelivered in [false, true] {
            let page = list_sent("a", undelivered).await;
            let sent = page
                .messages
                .iter()
                .find(|row| row.receipt.message_id == id)
                .expect("unresolved Message should be listed");
            assert_eq!(sent.receipt.delivery_stage, receipt.delivery_stage);
        }
    };

    let hook = async |generation: &str, offer: &Delivery, session: &str| {
        let reference = &offer.short_reference;
        let digest = Sha256::digest(reference.as_bytes());
        fixture
            .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
            .body(
                encode_proto(&RecordDeliveryReceiptRequest {
                    command_id: format!("hook-turn-started:{reference}"),
                    connection_generation: Some(generation.into()),
                    receipt: azami_protocol::azami::v1::DeliveryReceipt {
                        delivery_id: reference.clone(),
                        stage: azami_protocol::azami::v1::ReceiptStage::TurnStarted.into(),
                        source: azami_protocol::azami::v1::ReceiptSource::AgentHook.into(),
                        ..Default::default()
                    }
                    .into(),
                    hook_evidence: azami_protocol::azami::v1::DeliveryHookEvidence {
                        session_id: session.into(),
                        token_digest: digest.to_vec(),
                        ..Default::default()
                    }
                    .into(),
                    require_input_admission: true,
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };

    let codex_scenario = async || {
        use azami_protocol::azami::v1::{
            CodexDeliveryCheck, DirectDeliveryRoute, WorkerHeartbeatRequest,
            codex_delivery_check::State,
        };
        use futures_util::FutureExt as _;
        let report_check = async |generation: &str, offer: &Delivery, state: State, session: &str| {
            fixture
                .rpc(
                    "DirectDeliveryService/ReportDirectDeliveryOutcome",
                    "directory-worker",
                )
                .body(
                    encode_proto(&ReportDirectDeliveryOutcomeRequest {
                        delivery_id: offer.delivery_id.clone(),
                        connection_generation: generation.into(),
                        window_id: offer.window_id.clone(),
                        direct_offer_reference: offer.direct_offer_reference.clone(),
                        outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                        route: DirectDeliveryRoute::SessionQueue.into(),
                        codex_check: CodexDeliveryCheck {
                            state: state.into(),
                            session_id: session.into(),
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
        let outcome = async |generation: &str, offer: &Delivery, state: State, session: &str| {
            report_check(generation, offer, state, session).await.error_for_status().unwrap();
        };
        let heartbeat = async |generation: &str| {
            fixture
                .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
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
        let reconcile_at = async |generation: &str, offer: &Delivery, pending: bool| {
            fixture
                .rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: offer.delivery_id.clone(),
                    connection_generation: generation.into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    outcome: DirectDeliveryOutcome::InputUnknown.into(),
                    route: DirectDeliveryRoute::SessionQueue.into(),
                    reason: if pending {
                        "Could not confirm input in the original conversation."
                    } else {
                        azami_formation::message::CODEX_ENDPOINT_CONFIRMATION_EXPIRED
                    }.into(),
                    reconciliation_pending: Some(pending),
                    ..Default::default()
                }).unwrap())
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        };
        let reconcile = async |offer: &Delivery, pending: bool| {
            reconcile_at("codex-after-input", offer, pending).await
        };
        let storage = &fixture.transport.storage;
        let input_evidence = async |offer: &Delivery| {
            azami_storage::test_fixtures::direct_input_evidence(storage, &offer.delivery_id)
                .await.unwrap().0
        };
        let lose_observation = async |offer: &Delivery| {
            storage.record_direct_unavailable(
                &offer.delivery_id, "node", "run:b", "recipient-window",
                (false, || None), "The recipient's seated window is no longer available.",
            ).await.unwrap();
        };
        // A single debug-build poll frame for these RPC sequences can exhaust the
        // test thread's stack. Keep the phases separate while reusing the stream.
        let mut replacement = Box::pin(async {
        let mut worker = connect("codex-worker");
        observe("codex-worker", 1, "run:b", "run:b", "recipient-window").await;
        let first_id = send("run:b", "First Message").await;
        let first = next(&mut worker).await;
        let second_id = send("run:b", "Second Message").await;
        let second = next(&mut worker).await;
        assert_eq!(input_evidence(&first).await, 0);
        // Finish recording the missing observation before releasing the Worker's reply.
        lose_observation(&first).await;
        assert_eq!(input_evidence(&first).await, 1);
        let mut wrong_offer = first.clone();
        wrong_offer.direct_offer_reference = Some("different-offer".into());
        outcome("codex-worker", &wrong_offer, State::HeldBeforeInput, "").await;
        assert_eq!(input_evidence(&first).await, 1);
        assert!(!report_check("stale-worker", &first, State::HeldBeforeInput, "").await.status().is_success());
        assert_eq!(input_evidence(&first).await, 1);
        outcome("codex-worker", &first, State::HeldBeforeInput, "").await;
        assert_eq!(
            input_evidence(&first).await, 2,
            "the original before-input refusal must resolve observation loss",
        );
        outcome("codex-worker", &second, State::HeldBeforeInput, "").await;
        lose_observation(&second).await;
        assert_eq!(input_evidence(&second).await, 2);
        assert!(worker.next().now_or_never().is_none());
        observe("codex-worker", 2, "run:b", "run:b", "recipient-window").await;
        assert!(
            worker.next().now_or_never().is_none(),
            "same observation does not trigger reoffer"
        );
        heartbeat("codex-worker").await;
        let check = next(&mut worker).await;
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        assert!(check.message.as_option().is_none());
        assert!(
            worker.next().now_or_never().is_none(),
            "one check for two Messages"
        );

        outcome(
            "codex-worker",
            &check,
            State::Loaded,
            "previous-conversation",
        )
        .await;
        outcome(
            "codex-worker",
            &check,
            State::StillUnloaded,
            "previous-conversation",
        )
        .await;
        assert!(worker.next().now_or_never().is_none());
        outcome("codex-worker", &check, State::StillUnloaded, "run:b").await;
        for _ in 0..2 {
            let notice = next(&mut worker).await;
            assert_eq!(notice.pane_id, "a");
            report(
                "codex-worker",
                &notice.delivery_id,
                "sender-window",
                DirectDeliveryOutcome::HandedOff,
                "",
            )
            .await
            .error_for_status()
            .unwrap();
        }
        outcome("codex-worker", &check, State::StillUnloaded, "run:b").await;
        assert!(worker.next().now_or_never().is_none());

        // A replacement Worker starts with no readiness for these held Messages.
        drop(worker);
        let mut worker = connect("codex-replacement");
        fixture
            .observe_and_wait_for_direct_dispatch(observe(
                "codex-replacement", 1, "run:b", "run:b", "recipient-window",
            ))
            .await;
        assert!(
            worker.next().now_or_never().is_none(),
            "no input offer before the loaded check"
        );
        heartbeat("codex-replacement").await;
        let check = next(&mut worker).await;
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        outcome("codex-replacement", &check, State::Loaded, "run:b").await;
        let fresh = next(&mut worker).await;
        assert_eq!(fresh.message.message_id, first_id);
        assert!(!fresh.retransmission);
        assert!(!fresh.recovery_check_id.is_empty());
        assert!(worker.next().now_or_never().is_none());
        // The recovered listener can disappear again before the next input.
        lose_observation(&fresh).await;
        assert_eq!(input_evidence(&fresh).await, 1);
        outcome("codex-replacement", &fresh, State::HeldBeforeInput, "").await;
        assert_eq!(input_evidence(&fresh).await, 2, "a new before-input refusal must resolve a second observation loss");
        heartbeat("codex-replacement").await;
        let check = next(&mut worker).await;
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        outcome("codex-replacement", &check, State::Loaded, "run:b").await;
        let fresh = next(&mut worker).await;
        assert_eq!(fresh.message.message_id, first_id);
        assert_eq!(fresh.message.body, "First Message");
        assert!(!fresh.retransmission);
        assert!(!fresh.recovery_check_id.is_empty());
        // A generic definitive refusal must preserve the socket condition too.
        report_with_reference(
            "codex-replacement",
            &fresh.delivery_id,
            "recipient-window",
            DirectDeliveryOutcome::NotHandedOff,
            "Fixture refused before input.",
            fresh.direct_offer_reference.as_deref(),
        )
        .await
        .error_for_status()
        .unwrap();
        fixture
            .transport
            .push_direct_node("node", Some("run:b"))
            .await;
        heartbeat("codex-replacement").await;
        let check = next(&mut worker).await;
        assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
        outcome("codex-replacement", &check, State::Loaded, "run:b").await;
        let fresh = next(&mut worker).await;
        assert_eq!(fresh.message.message_id, first_id);
        assert!(!fresh.recovery_check_id.is_empty());
        assert!(worker.next().now_or_never().is_none());
        report_with_reference(
            "codex-replacement",
            &fresh.delivery_id,
            "recipient-window",
            DirectDeliveryOutcome::CodexAwaitingPickup,
            "",
            fresh.direct_offer_reference.as_deref(),
        )
        .await
        .error_for_status()
        .unwrap();
        report_with_reference(
            "codex-replacement", &fresh.delivery_id, "recipient-window",
            DirectDeliveryOutcome::NotHandedOff, "Fixture refused before input.",
            fresh.direct_offer_reference.as_deref(),
        ).await.error_for_status().unwrap();
        let pending = lookup(&first_id).await;
        assert_eq!(pending.delivery_stage.as_deref(), Some("waiting"));
        assert_eq!(pending.notice_reason.as_deref(), Some("codex_queued"));
        assert!(worker.next().now_or_never().is_none());
        report_with_reference(
            "codex-replacement",
            &fresh.delivery_id,
            "recipient-window",
            DirectDeliveryOutcome::HandedOff,
            "",
            fresh.direct_offer_reference.as_deref(),
        )
        .await
        .error_for_status()
        .unwrap();
        let fresh = next(&mut worker).await;
        assert_eq!(fresh.message.message_id, second_id);
        assert!(!fresh.retransmission);
        lose_observation(&fresh).await;
        drop(worker);
        let mut replacement = connect("codex-after-input");
        observe("codex-after-input", 1, "run:b", "run:b", "recipient-window").await;
        let interrupted = next(&mut replacement).await;
        assert_eq!(interrupted.delivery_id, fresh.delivery_id);
        assert!(
            interrupted.retransmission,
            "a second Worker can only reconcile"
        );
        report_with_reference(
            "codex-after-input", &interrupted.delivery_id, "recipient-window",
            DirectDeliveryOutcome::NotHandedOff, "Fixture refused before input.",
            interrupted.direct_offer_reference.as_deref(),
        ).await.error_for_status().unwrap();
        assert_eq!(input_evidence(&interrupted).await, 1);
        report(
            "codex-after-input",
            &interrupted.delivery_id,
            "recipient-window",
            DirectDeliveryOutcome::HandedOff,
            "",
        )
        .await
        .error_for_status()
        .unwrap();
        replacement
        }).await;

        Box::pin(async {
        let expired_id = send("run:b", "No check arrives before expiry").await;
        let expired = next(&mut replacement).await;
        assert_eq!(expired.message.message_id, expired_id);
        outcome("codex-after-input", &expired, State::HeldBeforeInput, "").await;
        assert!(replacement.next().now_or_never().is_none());
        let sample_clock = async || {
            let as_of_ms = storage
                .waiting_direct_messages_for_window("node", None, None)
                .await
                .unwrap()
                .as_of_ms;
            (as_of_ms, Instant::now())
        };
        let body_time = |deadline: i64, (as_of_ms, sampled_at): (i64, Instant)| {
            sampled_at
                + Duration::from_millis(deadline.saturating_sub(as_of_ms).max(0).unsigned_abs())
        };
        let clock = sample_clock().await;
        let original_deadline = azami_storage::test_fixtures::expire_fixture_message(
            &fixture.transport.storage,
            &expired.delivery_id,
        )
        .await
        .unwrap();
        use std::sync::atomic::Ordering;
        let reads = fixture
            .transport
            .codex_heartbeat_reads
            .load(Ordering::Relaxed);
        fixture
            .transport
            .maintain_direct_offers_at(
                "node",
                "codex-after-input",
                body_time(original_deadline, clock) + Duration::from_secs(2),
            )
            .await;
        assert_eq!(
            fixture
                .transport
                .codex_heartbeat_reads
                .load(Ordering::Relaxed),
            reads
        );
        assert!(replacement.next().now_or_never().is_none());

        let mut wake = Vec::new();
        fixture
            .transport
            .storage
            .sweep_messages_dispatching(|batch| wake.extend(batch))
            .await
            .unwrap();
        assert!(wake.iter().any(|endpoint| endpoint.team.0 == "a"));
        for endpoint in wake {
            fixture.transport.push_direct_to(&endpoint).await;
        }
        let notice = next(&mut replacement).await;
        assert_eq!(
            notice.delivery_id,
            format!("non-delivery:{}", expired.delivery_id)
        );
        assert!(notice.message.body.contains("expired before the recipient"));
        let mut wake = Vec::new();
        fixture
            .transport
            .storage
            .sweep_messages_dispatching(|batch| wake.extend(batch))
            .await
            .unwrap();
        assert!(
            wake.is_empty(),
            "a repeated sweep never queues the notice again"
        );

        for confirmed in [true, false] {
            let id = send("run:b", if confirmed { "A late Receipt" } else { "No Receipt" }).await;
            let offer = next_for(&mut replacement, &format!("delivery:{id}")).await;
            let notice = format!("non-delivery:{}", offer.delivery_id);
            let rows = async || azami_storage::test_fixtures::direct_delivery_row_counts(storage).await.unwrap().0;
            let baseline = rows().await;
            reconcile(&offer, true).await;
            assert_sender_stage(&id, "awaiting_confirmation").await;
            assert_eq!(rows().await, baseline);
            assert_eq!(
                azami_storage::test_fixtures::direct_input_evidence(storage, &offer.delivery_id)
                    .await.unwrap().0, 1,
            );
            fixture.transport.push_direct_node("node", None).await;
            while let Some(frame) = replacement.next().now_or_never() {
                let frame = frame.unwrap().unwrap();
                assert_ne!(frame.delivery_id, notice);
                if frame.delivery_id == offer.delivery_id {
                    assert!(frame.message.as_option().is_none());
                }
            }
            if confirmed {
                hook("codex-after-input", &offer, "run:b").await.error_for_status().unwrap();
                assert_eq!(lookup(&id).await.delivery_stage.as_deref(), Some("started"));
            } else {
                reconcile(&offer, false).await;
                assert_sender_stage(&id, "unknown").await;
                assert_eq!(next_for(&mut replacement, &notice).await.delivery_id, notice);
                lose_observation(&offer).await;
                outcome("codex-after-input", &offer, State::HeldBeforeInput, "").await;
                report_with_reference(
                    "codex-after-input", &offer.delivery_id, "recipient-window",
                    DirectDeliveryOutcome::NotHandedOff, "Fixture refused before input.",
                    offer.direct_offer_reference.as_deref(),
                ).await.error_for_status().unwrap();
                assert_eq!(input_evidence(&offer).await, 1);
                assert_sender_stage(&id, "unknown").await;
                reconcile(&offer, false).await;
            }
            assert_eq!(rows().await, baseline + i64::from(!confirmed));
            fixture.transport.push_direct_node("node", None).await;
            while let Some(frame) = replacement.next().now_or_never() {
                let frame = frame.unwrap().unwrap();
                assert_ne!(frame.delivery_id, notice);
                if frame.delivery_id == offer.delivery_id {
                    assert!(frame.message.as_option().is_none());
                }
            }
        }

        let id = send("run:b", "Reconcile the original input after expiry").await;
        let offer = next(&mut replacement).await;
        assert_eq!(offer.message.message_id, id);
        reconcile(&offer, true).await;
        let clock = sample_clock().await;
        let deadline =
            azami_storage::test_fixtures::expire_fixture_message(storage, &offer.delivery_id)
                .await
                .unwrap();
        let waiting = storage
            .waiting_direct_messages("node", Some("run:b"))
            .await
            .unwrap();
        assert!(waiting.iter().all(|message| message.delivery_id != offer.delivery_id));
        let notice = format!("non-delivery:{}", offer.delivery_id);
        let mut wake = Vec::new();
        storage
            .sweep_messages_dispatching(|batch| wake.extend(batch))
            .await
            .unwrap();
        assert!(wake.iter().any(|sender| sender.team.0 == "a"));
        for sender in wake {
            fixture.transport.push_direct_to(&sender).await;
        }
        assert_eq!(next_for(&mut replacement, &notice).await.delivery_id, notice);
        storage
            .sweep_messages_dispatching(|batch| assert!(batch.is_empty()))
            .await
            .unwrap();
        // Advance the registry to the original deadline without waiting for it
        // in real time. The storage query has already excluded this Message.
        fixture.transport.connections.forget_completed_direct(
            "node",
            "codex-after-input",
            Some("run:b"),
            &Default::default(),
            deadline,
        );
        fixture
            .transport
            .push_direct_node("node", Some("run:b"))
            .await;
        while let Some(frame) = replacement.next().now_or_never() {
            let frame = frame
                .expect("the original subscription stays connected")
                .unwrap();
            assert_ne!(
                frame.delivery_id, offer.delivery_id,
                "expiry must neither withdraw the in-progress history check nor offer new input"
            );
        }
        // The first heartbeat after expiry can arrive near the end of a lease.
        let lease = fixture.transport.connections.lease_timeout;
        let first_heartbeat = body_time(deadline, clock) + lease - Duration::from_secs(1);
        for tick in [first_heartbeat, first_heartbeat + Duration::from_secs(29)] {
            fixture
                .transport
                .maintain_direct_offers_at("node", "codex-after-input", tick)
                .await;
        }
        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: offer.delivery_id.clone(),
                    connection_generation: "codex-after-input".into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                    route: DirectDeliveryRoute::SessionQueue.into(),
                    reconciliation_pending: Some(false),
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
            lookup(&id).await.delivery_stage.as_deref(),
            Some("handed_off")
        );

        let assert_expired_pickup = async |id: &str, delivery: &str| {
            let row = lookup(id).await;
            assert_eq!(row.delivery_stage.as_deref(), Some("awaiting_confirmation"));
            assert_eq!(row.notice_reason.as_deref(), Some("codex_queued"));
            let page = list_sent("a", false).await;
            let sent = page.messages.iter().find(|item| item.receipt.message_id == id).unwrap();
            assert_eq!(sent.receipt.delivery_stage, row.delivery_stage);
            assert_eq!(sent.receipt.notice_reason, row.notice_reason);
            assert_eq!(
                azami_storage::test_fixtures::fixture_direct_message_notice_count(storage, delivery)
                    .await
                    .unwrap(),
                0,
                "expiry must not create an unknown delivery notice",
            );
        };
        for (sequence, queued, label) in [
            (2, false, "Lose the initial Codex reply"),
            (4, true, "Close after Codex acknowledged the queue"),
        ] {
            observe(
                "codex-after-input",
                sequence,
                "run:b",
                "run:b",
                "recipient-window",
            )
            .await;
            let id = send("run:b", label).await;
            let offer = next_for(&mut replacement, &format!("delivery:{id}")).await;
            let end_report = async || {
                fixture
                    .rpc(
                        "DirectDeliveryService/ReportDirectDeliveryOutcome",
                        "directory-worker",
                    )
                    .body(
                        encode_proto(&ReportDirectDeliveryOutcomeRequest {
                            delivery_id: offer.delivery_id.clone(),
                            connection_generation: "codex-after-input".into(),
                            window_id: offer.window_id.clone(),
                            direct_offer_reference: offer.direct_offer_reference.clone(),
                            outcome: DirectDeliveryOutcome::InputUnknown.into(),
                            route: DirectDeliveryRoute::Unspecified.into(),
                            reason:
                                "The recipient's window closed before input could be confirmed."
                                    .into(),
                            reconciliation_pending: Some(false),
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
            if queued {
                report_with_reference(
                    "codex-after-input",
                    &offer.delivery_id,
                    "recipient-window",
                    DirectDeliveryOutcome::CodexAwaitingPickup,
                    "",
                    offer.direct_offer_reference.as_deref(),
                )
                .await
                .error_for_status()
                .unwrap();
            }
            observe(
                "codex-after-input",
                sequence + 1,
                "unseated-pane",
                "unrelated-session",
                "unrelated-window",
            )
            .await;
            let deadline =
                azami_storage::test_fixtures::expire_fixture_message(storage, &offer.delivery_id)
                    .await
                    .unwrap();
            let collect_expired = || {
                fixture.transport.connections.forget_completed_direct(
                    "node",
                    "codex-after-input",
                    Some("run:b"),
                    &Default::default(),
                    deadline,
                )
            };
            collect_expired();
            assert!(
                fixture
                    .transport
                    .connections
                    .direct_offer_placement(
                        "node",
                        "codex-after-input",
                        &offer.delivery_id,
                        "recipient-window",
                        (offer.direct_offer_reference.as_deref(), false),
                    )
                    .unwrap()
                    .is_some()
            );
            end_report().await;
            collect_expired();
            assert!(
                fixture
                    .transport
                    .connections
                    .direct_offer_placement(
                        "node",
                        "codex-after-input",
                        &offer.delivery_id,
                        "recipient-window",
                        (offer.direct_offer_reference.as_deref(), false),
                    )
                    .is_err(),
                "a finished history check must be collected after expiry"
            );
            end_report().await;
            fixture.transport.push_direct_node("node", None).await;
            while let Some(frame) = replacement.next().now_or_never() {
                let frame = frame
                    .expect("the original subscription remains open")
                    .unwrap();
                if frame.delivery_id == offer.delivery_id {
                    assert_eq!(
                        frame.action.as_known(),
                        Some(DeliveryAction::WithdrawDirect)
                    );
                    assert!(frame.message.as_option().is_none());
                }
            }
            if queued {
                assert_expired_pickup(&id, &offer.delivery_id).await;
                storage.sweep_messages_dispatching(|_| {}).await.unwrap();
                let notices = storage.waiting_direct_messages("node", Some("a")).await.unwrap();
                let notice = notices
                    .iter()
                    .find(|row| row.delivery_id == format!("non-delivery:{}", offer.delivery_id))
                    .and_then(|row| row.notice.as_ref())
                    .expect("the sender receives a notice when the body expires");
                assert_eq!(notice.issue, Some(azami_storage::messages::DeliveryIssue::CodexAwaitingPickup));
                assert!(!notice.input_unknown);
                assert!(notice.excerpt.is_empty());
            } else {
                assert_eq!(lookup(&id).await.delivery_stage.as_deref(), Some("unknown"));
            }
        }

        observe("codex-after-input", 6, "run:b", "run:b", "recipient-window").await;
        let legacy = send("run:b", "Queue acceptance recorded as a handoff").await;
        let legacy_offer = next_for(&mut replacement, &format!("delivery:{legacy}")).await;
        assert!(
            storage
                .record_direct_message_outcome(
                    &legacy_offer.delivery_id,
                    "node",
                    ("recipient-window", None),
                    (&fixture.origin, &digest("directory-worker")),
                    azami_storage::messages::DirectMessageOutcome::CodexQueued,
                )
                .await
                .unwrap()
                .0
        );
        assert_eq!(lookup(&legacy).await.delivery_stage.as_deref(), Some("handed_off"));
        azami_storage::test_fixtures::expire_fixture_message(storage, &legacy_offer.delivery_id)
            .await
            .unwrap();
        assert_expired_pickup(&legacy, &legacy_offer.delivery_id).await;

        let id = send("run:b", "The final outcome is never accepted").await;
        let offer = next_for(&mut replacement, &format!("delivery:{id}")).await;
        let reference = offer.direct_offer_reference.as_deref();
        reconcile(&offer, true).await;
        let rejected = report_with_reference(
            "codex-after-input",
            &offer.delivery_id,
            "wrong-window",
            DirectDeliveryOutcome::HandedOff,
            "",
            reference,
        )
        .await;
        assert!(!rejected.status().is_success());
        assert!(
            rejected
                .text()
                .await
                .unwrap()
                .contains("direct_delivery_offer_unavailable")
        );
        let clock = sample_clock().await;
        let deadline =
            azami_storage::test_fixtures::expire_fixture_message(storage, &offer.delivery_id)
                .await
                .unwrap();
        let elapsed_at_body_deadline = body_time(deadline, clock);
        let lease = fixture.transport.connections.lease_timeout;
        let budget = Duration::from_millis(DEFAULT_DELIVERY_DEADLINE_MS.get());
        let after_cutoff = elapsed_at_body_deadline + lease + budget + Duration::from_secs(1);
        let placement = || {
            fixture.transport.connections.direct_offer_placement(
                "node",
                "codex-after-input",
                &offer.delivery_id,
                "recipient-window",
                (reference, false),
            )
        };
        fixture
            .transport
            .maintain_direct_offers_at(
                "node",
                "codex-after-input",
                elapsed_at_body_deadline + lease / 2,
            )
            .await;
        assert!(placement().unwrap().is_some());
        fixture
            .transport
            .maintain_direct_offers_at("node", "codex-after-input", after_cutoff)
            .await;
        assert!(placement().is_err(), "an unresolved offer must age out");
        assert!(
            report_with_reference(
                "codex-after-input",
                &offer.delivery_id,
                "recipient-window",
                DirectDeliveryOutcome::HandedOff,
                "",
                reference,
            )
            .await
            .error_for_status()
            .is_err()
        );
        fixture.transport.push_direct_node("node", None).await;
        while let Some(frame) = replacement.next().now_or_never() {
            let frame = frame
                .expect("the original subscription remains open")
                .unwrap();
            assert_ne!(frame.delivery_id, offer.delivery_id);
        }
        assert_eq!(lookup(&id).await.delivery_stage.as_deref(), Some("unknown"));
        }).await;

        Box::pin(async {
            use azami_storage::messages::{MessageNotice, MessageOutcome, MessageScope};

            let transport = &fixture.transport;
            let lease = transport.connections.lease_timeout;
            let rows = async || azami_storage::test_fixtures::direct_delivery_row_counts(storage).await.unwrap().0;
            let source = MessageScope {
                team: &RunId("a".into()),
                member: &MemberId("leader".into()),
                binding: &SeatBinding {
                    node_id: "node".into(),
                    pane_id: "a".into(),
                    session_id: "a".into(),
                    window_id: None,
                },
                credential: (&fixture.origin, &digest("directory-worker")),
                confirm_live: &|_| Ok(()),
                commit_gate: None,
            };
            let assert_stored_stage = async |id: &str, expected: &str| {
                let MessageOutcome::Recorded(message) = storage
                    .lookup_message(source, id.strip_prefix("message:").unwrap()).await.unwrap()
                else {
                    panic!("expected the stored Message");
                };
                let MessageNotice::Direct { stage, .. } = message.notice else {
                    panic!("expected a direct Message");
                };
                assert_eq!(stage, expected, "stored lookup for {id}");
                for undelivered in [false, true] {
                    let page = storage.sent_messages(source, undelivered).await.unwrap();
                    let sent = page.messages.iter().find(|item| item.message_id == id).unwrap();
                    assert_eq!(sent.stage, expected);
                }
            };
            observe("codex-after-input", 7, "run:b", "run:b", "recipient-window").await;
            let short = send("run:b", "Reconnect before the lease ends").await;
            let offer = next_for(&mut replacement, &format!("delivery:{short}")).await;
            reconcile(&offer, true).await;
            let before = rows().await;
            let disconnected_at = Instant::now();
            transport.connections.request_disconnect("node", "codex-after-input");
            transport.sweep_disconnected_messages(disconnected_at + Duration::from_secs(2)).await;
            assert_eq!(rows().await, before);
            assert_stored_stage(&short, "awaiting_confirmation").await;
            let generation = "reconnected-before-lease";
            let mut resumed = connect(generation);
            observe(generation, 1, "run:b", "run:b", "recipient-window").await;
            let read_only = next_for(&mut resumed, &offer.delivery_id).await;
            assert!(read_only.retransmission);
            assert_eq!(read_only.short_reference, offer.short_reference);
            assert_sender_stage(&short, "awaiting_confirmation").await;
            transport.sweep_disconnected_messages(disconnected_at + lease).await;
            assert_eq!(rows().await, before);
            hook(generation, &read_only, "run:b").await.error_for_status().unwrap();
            assert_eq!(lookup(&short).await.delivery_stage.as_deref(), Some("started"));

            let long = send("run:b", "Worker does not reconnect").await;
            let offer = next_for(&mut resumed, &format!("delivery:{long}")).await;
            let queued = send("run:b", "An accepted Codex queue entry").await;
            let queued_offer = next_for(&mut resumed, &format!("delivery:{queued}")).await;
            report_with_reference(
                generation, &queued_offer.delivery_id, "recipient-window",
                DirectDeliveryOutcome::CodexAwaitingPickup, "",
                queued_offer.direct_offer_reference.as_deref(),
            ).await.error_for_status().unwrap();
            let before = rows().await;
            let disconnected_at = Instant::now();
            transport.connections.request_disconnect("node", generation);
            transport.sweep_disconnected_messages(disconnected_at + Duration::from_secs(2)).await;
            assert_eq!(rows().await, before);
            for _ in 0..2 {
                transport.sweep_disconnected_messages(disconnected_at + lease).await;
                assert_eq!(rows().await, before + 1);
            }
            assert_stored_stage(&long, "unknown").await;
            let generation = "reconnected-after-notice";
            let mut resumed = connect(generation);
            observe(generation, 1, "run:b", "run:b", "recipient-window").await;
            let notice_id = format!("non-delivery:{}", offer.delivery_id);
            let mut retry = None;
            let notice = loop {
                let frame = next(&mut resumed).await;
                if frame.delivery_id == notice_id {
                    break frame;
                }
                if frame.delivery_id == offer.delivery_id {
                    retry = Some(frame);
                }
            };
            assert!(notice.message.body.contains("Worker disconnected before confirming input"));
            let retry = match retry {
                Some(retry) => retry,
                None => next_for(&mut resumed, &offer.delivery_id).await,
            };
            assert!(retry.retransmission);
            assert_eq!(retry.short_reference, offer.short_reference);
            reconcile_at(generation, &retry, true).await;
            assert_stored_stage(&long, "awaiting_confirmation").await;
            for outcome in [
                azami_storage::messages::DirectMessageOutcome::ReconcilingCodex,
                azami_storage::messages::DirectMessageOutcome::InputUnknown(
                    azami_formation::message::CODEX_ENDPOINT_CONFIRMATION_EXPIRED,
                ),
                azami_storage::messages::DirectMessageOutcome::InputUnknown("Pickup not confirmed"),
            ] {
                let (_, notice, _) = storage.record_direct_message_outcome(
                    &queued_offer.delivery_id, "node", ("recipient-window", None), source.credential, outcome,
                ).await.unwrap();
                assert!(notice.is_none());
                assert_stored_stage(&queued, "waiting").await;
            }
            let disconnected_at = Instant::now();
            transport.connections.request_disconnect("node", generation);
            transport.sweep_disconnected_messages(disconnected_at + lease).await;
            assert_stored_stage(&long, "unknown").await;
            assert_eq!(rows().await, before + 1);
        }).await;
        Box::pin(async {
            let _sender = sender_node_for_notice(fixture).await;
            let binding = ("sender-worker", "sender-pane", "sender-session");
            let receipt = send_from(binding, "run:b", "Waiting for the recipient to connect").await;
            let assert_stage = async |reason| {
                for undelivered in [false, true] {
                    let page = list_sent_from(binding, "a", undelivered).await;
                    let item = page.messages.iter().find(|item| item.receipt.message_id == receipt.message_id).unwrap();
                    assert_eq!(item.receipt.delivery_stage.as_deref(), Some("waiting"));
                    assert_eq!(item.receipt.notice_reason.as_deref(), reason);
                }
            };
            assert_eq!(receipt.delivery_stage.as_deref(), Some("waiting"));
            assert_eq!(receipt.notice_reason.as_deref(), Some("worker_offline"));
            assert_stage(Some("worker_offline")).await;
            let id = format!("delivery:{}", receipt.message_id);
            let generation = "recipient-returns";
            let mut recipient = connect(generation);
            observe(generation, 1, "run:b", "run:b", "recipient-window").await;
            let offer = next_for(&mut recipient, &id).await;
            assert!(!offer.retransmission);
            assert_stage(None).await;
            hook(generation, &offer, "run:b").await.error_for_status().unwrap();
            let page = list_sent_from(binding, "a", false).await;
            let item = page.messages.iter().find(|item| item.receipt.message_id == receipt.message_id).unwrap();
            assert_eq!(item.receipt.delivery_stage.as_deref(), Some("started"));
            fixture.transport.push_direct_node("node", None).await;
            while let Some(frame) = recipient.next().now_or_never() {
                let frame = frame.unwrap().unwrap();
                if frame.delivery_id == offer.delivery_id {
                    assert_eq!(frame.action.as_known(), Some(DeliveryAction::WithdrawDirect));
                }
            }

            let generation = "codex-before-reconciliation";
            let mut worker = connect(generation);
            observe(generation, 1, "run:b", "run:b", "recipient-window").await;
            let receipt = send_from(binding, "run:b", "The original response may have been lost").await;
            let id = format!("delivery:{}", receipt.message_id);
            let original = next_for(&mut worker, &id).await;
            lose_observation(&original).await;
            assert_eq!(input_evidence(&original).await, 1);
            drop(worker);
            let generation = "codex-reconciliation-only";
            let mut worker = connect(generation);
            observe(generation, 1, "run:b", "run:b", "recipient-window").await;
            let check = next_for(&mut worker, &original.delivery_id).await;
            assert!(check.retransmission);
            assert_ne!(check.direct_offer_reference, original.direct_offer_reference);
            outcome(generation, &check, State::HeldBeforeInput, "").await;
            assert_eq!(input_evidence(&check).await, 1, "a history-only offer cannot prove input never happened");
            heartbeat(generation).await;
            while let Some(frame) = worker.next().now_or_never() {
                let frame = frame.unwrap().unwrap();
                assert_ne!(frame.delivery_id, original.delivery_id);
            }
            Box::pin(async {
            let sender = binding;
            let lookup = async |id: &str| {
                list_sent_from(sender, "a", false).await.messages.into_iter()
                    .find(|item| item.receipt.message_id == id).unwrap().receipt
            };
            for ack_committed in [false, true] {
                let generation = format!("queued-before-loss-{ack_committed}");
                let mut original = connect(&generation);
                observe(&generation, 1, "run:b", "run:b", "recipient-window").await;
                let a_id = send_from(sender, "run:b", &format!("Accepted A, persisted: {ack_committed}")).await.message_id;
                let a = next_for(&mut original, &format!("delivery:{a_id}")).await;
                let b_id = send_from(sender, "run:b", &format!("Following B, persisted: {ack_committed}")).await.message_id;
                let b = next_for(&mut original, &format!("delivery:{b_id}")).await;
                let mut inputs = [0, 0];
                let mut count = |offer: &Delivery| {
                    if !offer.retransmission && !offer.message.body.is_empty() {
                        inputs[usize::from(offer.delivery_id == b.delivery_id)] += 1;
                    }
                };
                count(&a);
                count(&b);
                if ack_committed {
                    report_with_reference(
                        &generation,
                        &a.delivery_id,
                        "recipient-window",
                        DirectDeliveryOutcome::CodexAwaitingPickup,
                        "",
                        a.direct_offer_reference.as_deref(),
                    ).await.error_for_status().unwrap();
                    assert_eq!(lookup(&a_id).await.notice_reason.as_deref(), Some("codex_queued"));
                }
                // Lose the ACK before the writer, or lose its response after commit.
                drop(original);
                let generation = format!("queued-after-loss-{ack_committed}");
                let mut resumed = connect(&generation);
                observe(&generation, 1, "run:b", "run:b", "recipient-window").await;
                let mut checks = std::collections::HashMap::new();
                while checks.len() < 2 {
                    let offer = next(&mut resumed).await;
                    let initial = if offer.delivery_id == a.delivery_id { &a }
                        else if offer.delivery_id == b.delivery_id { &b }
                        else { continue };
                    count(&offer);
                    assert!(offer.retransmission, "a prior durable claim permits only a read");
                    assert_eq!(offer.short_reference, initial.short_reference);
                    assert_eq!(offer.expected_session_id, initial.expected_session_id);
                    assert!(checks.insert(offer.delivery_id.clone(), offer).is_none());
                }
                assert_eq!(inputs, [1, 1]);
                let before_b = lookup(&b_id).await.delivery_stage.clone();
                let a_check = &checks[&a.delivery_id];
                hook(&generation, a_check, "run:b").await.error_for_status().unwrap();
                assert_eq!(lookup(&a_id).await.delivery_stage.as_deref(), Some("started"));
                assert_eq!(lookup(&b_id).await.delivery_stage, before_b);
                hook(&generation, &checks[&b.delivery_id], "run:b").await.error_for_status().unwrap();
            }
            }).await;
        }).await;
    };
    if codex {
        Box::pin(codex_scenario()).await;
        return;
    }

    if !failures {
        let generation = "offer-retention";
        let mut subscription = connect(generation);
        fixture
            .observe_and_wait_for_direct_dispatch(observe(
                generation, 1, "run:b", "run:b", "recipient-window",
            ))
            .await;
        let transport = &fixture.transport;
        let confirmed = "delivery:report:retention-fixture";
        let expired = "delivery:message:expired-retention-fixture";
        let live = "delivery:message:live-retention-fixture";
        let crossing_deadline = "delivery:message:in-flight-at-expiry";
        for (id, deadline) in [
            (confirmed, None),
            (expired, Some(1)),
            (live, Some(i64::MAX)),
            (crossing_deadline, Some(1)),
        ] {
            transport.connections.send_direct(
                "node",
                generation,
                "retention-placement".into(),
                Delivery {
                    delivery_id: id.into(),
                    run_id: "a".into(),
                    member_id: "leader".into(),
                    pane_id: "a".into(),
                    expected_session_id: "a".into(),
                    window_id: Some("sender-window".into()),
                    action: DeliveryAction::DirectHandOff.into(),
                    ..Default::default()
                },
                deadline.map(|deadline| {
                    super::super::registry::DirectOfferExpiry::new(deadline, 0, Instant::now())
                }),
            );
            assert_eq!(next(&mut subscription).await.delivery_id, id);
        }
        transport.connections.finish_direct_offer(
            "node",
            generation,
            expired,
            "sender-window",
            (
                crate::workers::direct_delivery::DirectOfferOutcome::Failed,
                None,
                false,
                false,
            ),
        );
        transport
            .withdraw_confirmed_direct_offer(confirmed, true)
            .await;
        let withdrawal = next(&mut subscription).await;
        assert_eq!(withdrawal.delivery_id, confirmed);
        assert_eq!(
            withdrawal.action.as_known(),
            Some(DeliveryAction::WithdrawDirect)
        );
        assert_eq!(
            transport.connections.direct_offer_count("node", generation),
            4
        );
        transport.push_direct_node("node", None).await;
        assert_eq!(
            transport.connections.direct_offer_count("node", generation),
            2,
            "an in-flight offer can still report a handoff across its deadline"
        );
        let withdrawal = next(&mut subscription).await;
        assert_eq!(withdrawal.delivery_id, expired);
        assert_eq!(
            withdrawal.action.as_known(),
            Some(DeliveryAction::WithdrawDirect)
        );
        for id in [live, crossing_deadline] {
            assert!(
                transport
                    .connections
                    .direct_offer_placement("node", generation, id, "sender-window", (None, false))
                    .unwrap()
                    .is_some()
            );
        }
    }
    let mut first = connect("generation");
    fixture
        .observe_and_wait_for_direct_dispatch(observe("generation", 1, "run:b", "run:b", "recipient-window"))
        .await;
    if failures {
        use std::{collections::HashSet, sync::atomic::Ordering};

        let transport = &fixture.transport;
        let retry_gate = transport.direct_dispatch.seat_retry_gate.lock().await;
        transport
            .direct_dispatch
            .fail_seat
            .store(true, Ordering::Relaxed);
        let broken = send("run:c", "Broken Message").await;
        let broken = format!("delivery:{broken}");
        azami_storage::test_fixtures::corrupt_fixture_message_body(&transport.storage, &broken)
            .await
            .unwrap();
        let mut waiting = HashSet::new();
        for index in 0..10 {
            waiting.insert(send("run:b", &format!("Waiting Message {index}")).await);
        }
        assert_eq!(
            transport
                .direct_dispatch
                .pending_recipients
                .lock()
                .unwrap()
                .len(),
            2
        );
        drop(retry_gate);
        // Keep seat lookup unavailable so recovery has to dispatch both windows
        // through the Node's subscription.
        while !waiting.is_empty() {
            let delivery = next(&mut first).await;
            assert!(waiting.remove(&delivery.message.message_id));
        }
        transport.push_direct_node("node", None).await;
        assert!(
            transport
                .direct_dispatch
                .pending_recipients
                .lock()
                .unwrap()
                .is_empty()
        );
        assert!(
            transport
                .direct_dispatch
                .logged_malformed
                .load(std::sync::atomic::Ordering::Relaxed)
        );
        let waiting = transport
            .storage
            .waiting_direct_messages_for_window("node", None, None)
            .await
            .unwrap();
        assert_eq!(waiting.malformed[0].delivery_id, broken);
        let retry = transport
            .connections
            .direct_retry("node", "generation")
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while retry.lock().unwrap().running {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a malformed row must not keep the Node retry running");
        transport
            .connections
            .request_disconnect("node", "generation");
        transport.connections.connect(
            "bystander",
            "other-generation",
            WorkerResources::default(),
            vec![WORKER_DIRECT_DELIVERY_CAPABILITY.into()],
        );
        let _bystander = transport
            .connections
            .subscribe("bystander", "other-generation")
            .unwrap();
        let retry_gate = transport.direct_dispatch.seat_retry_gate.lock().await;
        let recipient = azami_formation::message::MessageEndpoint {
            team: RunId("run:b".into()),
            member: MemberId("leader".into()),
        };
        assert_eq!(
            transport
                .storage
                .direct_message_seat(&recipient)
                .await
                .unwrap(),
            Some(("node".into(), "run:b".into()))
        );
        transport.push_direct_to(&recipient).await;
        let pending = &transport.direct_dispatch.pending_recipients;
        assert_eq!(pending.lock().unwrap().len(), 1);
        transport
            .direct_dispatch
            .fail_seat
            .store(false, Ordering::Relaxed);
        drop(retry_gate);
        tokio::time::timeout(Duration::from_secs(1), async {
            while !pending.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a disconnected recipient must release the seat retry");
        assert!(
            !transport
                .connections
                .direct_retry("bystander", "other-generation")
                .unwrap()
                .lock()
                .unwrap()
                .running
        );
        return;
    }

    observe(
        "generation",
        2,
        "run:b",
        "new-conversation",
        "recipient-window",
    )
    .await;
    rebind("run:b", "new-conversation", "recipient-window", "rebind-b").await;
    fixture
        .transport
        .fail_next_direct_claim
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let message = send("run:b", "全文が届きます。\nSecond line.").await;
    let original = next(&mut first).await;
    assert_eq!(
        original.action.as_known(),
        Some(DeliveryAction::DirectHandOff)
    );
    assert_eq!(original.pane_id, "run:b");
    assert_eq!(original.window_id.as_deref(), Some("recipient-window"));
    assert_eq!(original.expected_session_id, "new-conversation");
    assert_eq!(original.message.message_id, message);
    assert_eq!(original.message.body, "全文が届きます。\nSecond line.");
    assert!(!original.short_reference.is_empty());
    assert_sender_stage(&message, "waiting").await;

    // Leaving the first pane unanswered does not delay an unrelated pane.
    let other = send("run:c", "Independent window").await;
    let independent = next(&mut first).await;
    assert_eq!(independent.message.message_id, other);
    report(
        "generation",
        &independent.delivery_id,
        "independent-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    let queued = lookup(&other).await;
    assert_eq!(queued.notice_state, "received");
    assert_eq!(queued.delivery_stage.as_deref(), Some("handed_off"));
    assert_eq!(queued.notice_reason.as_deref(), Some("codex_queued"));
    let later = send("run:b", "Second waiting Message").await;
    let later_offer = next(&mut first).await;
    assert_eq!(later_offer.message.message_id, later);
    drop(first);
    let disconnected = lookup(&message).await;
    assert_eq!(disconnected.notice_state, "pending");
    assert_eq!(disconnected.delivery_stage.as_deref(), Some("unknown"));

    let mut old = connect("old-worker");
    fixture.transport.push_direct_node("node", None).await;
    let before_snapshot = fixture
        .transport
        .storage
        .waiting_direct_messages("node", Some("a"))
        .await
        .unwrap();
    assert!(
        !before_snapshot
            .iter()
            .any(|row| { row.delivery_id == format!("non-delivery:{}", original.delivery_id) }),
        "an unobserved generation must not record a missing-window notice"
    );

    observe(
        "old-worker",
        1,
        "run:b",
        "new-conversation",
        "recipient-window",
    )
    .await;
    assert_sender_stage(&message, "unknown").await;
    let held_reason = "Delivery cannot be checked until the recipient's Worker is updated.";
    for held in [&original, &later_offer] {
        let notice = next(&mut old).await;
        assert_eq!(
            notice.delivery_id,
            format!("non-delivery:{}", held.delivery_id)
        );
        assert!(notice.message.body.contains(held_reason));
        assert!(notice.message.body.contains("azami message list"));
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(50), old.next())
            .await
            .is_err(),
        "an old Worker must not receive an offer it can treat as permission to resubmit"
    );
    let fresh_during_upgrade = send("run:c", "First input during the Worker upgrade").await;
    let fresh_offer = next(&mut old).await;
    assert_eq!(fresh_offer.message.message_id, fresh_during_upgrade);
    assert!(!fresh_offer.retransmission);
    report(
        "old-worker",
        &fresh_offer.delivery_id,
        "independent-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(
        lookup(&fresh_during_upgrade)
            .await
            .delivery_stage
            .as_deref(),
        Some("handed_off")
    );
    assert_eq!(lookup(&fresh_during_upgrade).await.notice_reason, None);
    assert_eq!(
        lookup(&message).await.delivery_stage.as_deref(),
        Some("unknown")
    );

    drop(old);
    let mut replacement = connect("replacement");
    observe(
        "replacement",
        1,
        "run:b",
        "new-conversation",
        "recipient-window",
    )
    .await;
    let mut replay = std::collections::HashMap::new();
    for _ in 0..4 {
        let offer = next(&mut replacement).await;
        assert!(replay.insert(offer.delivery_id.clone(), offer).is_none());
    }
    let retry = replay.remove(&original.delivery_id).unwrap();
    assert_eq!(retry.delivery_id, original.delivery_id);
    assert_eq!(retry.short_reference, original.short_reference);
    assert_eq!(retry.expected_session_id, original.expected_session_id);
    assert!(retry.retransmission);
    assert_eq!(retry.message.body, original.message.body);
    assert_eq!(
        lookup(&message).await.delivery_stage.as_deref(),
        Some("awaiting_confirmation")
    );
    let failure = replay
        .remove(&format!("non-delivery:{}", original.delivery_id))
        .unwrap();
    let later_retry = replay.remove(&later_offer.delivery_id).unwrap();
    assert_eq!(later_retry.message.message_id, later);
    assert!(later_retry.retransmission);
    report(
        "replacement",
        &later_retry.delivery_id,
        "recipient-window",
        DirectDeliveryOutcome::CodexAwaitingPickup,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    let awaiting_pickup = lookup(&later).await;
    assert_eq!(awaiting_pickup.delivery_stage.as_deref(), Some("waiting"));
    assert_eq!(
        awaiting_pickup.notice_reason.as_deref(),
        Some("codex_queued")
    );
    assert!(
        replay
            .remove(&format!("non-delivery:{}", later_offer.delivery_id))
            .is_some()
    );
    assert!(
        !report(
            "replacement",
            &retry.delivery_id,
            "unrelated-window",
            DirectDeliveryOutcome::HandedOff,
            "",
        )
        .await
        .status()
        .is_success()
    );
    assert!(
        !report(
            "generation",
            &original.delivery_id,
            "recipient-window",
            DirectDeliveryOutcome::HandedOff,
            ""
        )
        .await
        .status()
        .is_success()
    );

    let reason = "The pane rejected input.";
    for _ in 0..2 {
        report(
            "replacement",
            &retry.delivery_id,
            "recipient-window",
            DirectDeliveryOutcome::NotHandedOff,
            reason,
        )
        .await
        .error_for_status()
        .unwrap();
    }
    assert_eq!(failure.pane_id, "a");
    assert_eq!(
        failure.delivery_id,
        format!("non-delivery:{}", retry.delivery_id)
    );
    assert!(failure.message.body.contains("could not be confirmed"));
    assert!(failure.message.body.contains("azami message list"));
    assert!(failure.message.body.contains(held_reason));
    assert!(failure.message.body.contains(&retry.delivery_id));

    // Both the original and its failure notice remain waiting until accepted.
    let waiting = fixture
        .transport
        .storage
        .waiting_direct_messages("node", None)
        .await
        .unwrap();
    assert_eq!(waiting.iter().filter(|row| row.pane_id == "a").count(), 2);
    let notice = waiting
        .iter()
        .find(|row| row.delivery_id == failure.delivery_id)
        .and_then(|row| row.notice.as_ref())
        .expect("the shared renderer can read the unconfirmed notice");
    assert!(notice.input_unknown);
    assert_eq!(notice.reason, held_reason);

    assert!(
        waiting
            .iter()
            .any(|row| row.delivery_id == retry.delivery_id)
    );
    assert!(
        !waiting
            .iter()
            .any(|row| row.delivery_id == independent.delivery_id)
    );
    report(
        "replacement",
        &failure.delivery_id,
        "sender-window",
        DirectDeliveryOutcome::NotHandedOff,
        "Sender pane is unavailable.",
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(
        fixture
            .transport
            .storage
            .waiting_direct_messages("node", None)
            .await
            .unwrap()
            .len(),
        waiting.len()
    );

    let sent = list_sent("a", false).await;
    assert_eq!(sent.messages.len(), 4);
    assert!(
        sent.messages
            .iter()
            .any(|row| row.receipt.message_id == fresh_during_upgrade
                && row.receipt.delivery_stage.as_deref() == Some("handed_off")
                && row.receipt.notice_reason.is_none())
    );
    assert!(sent.messages.iter().any(|row| row.receipt.message_id
        == independent.message.message_id
        && row.receipt.delivery_stage.as_deref() == Some("handed_off")
        && row.delivery_unix_ms > 0));
    let unfinished = list_sent("a", true).await;
    assert_eq!(unfinished.messages.len(), 2);
    assert_eq!(unfinished.remaining, 0);
    assert!(
        unfinished
            .messages
            .iter()
            .any(|row| row.receipt.message_id == original.message.message_id
                && row.receipt.notice_reason.as_deref() == Some(reason))
    );
    assert!(list_sent("run:c", false).await.messages.is_empty());

    // Message commit is the only Ledger Event; offers and outcomes use direct rows.
    let events = fixture
        .transport
        .storage
        .read_run_events(&RunId("a".into()))
        .await
        .unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::RecordMessage { .. }
            ))
            .count(),
        4
    );
    assert!(!events.iter().any(|row| matches!(
        row.entry.event.transition,
        RunTransition::RegisterMessageNotice { .. }
    )));

    let digest = digest("directory-worker");
    let legacy = fixture
        .transport
        .storage
        .message_notice_candidates("node", "legacy")
        .await
        .unwrap();
    assert!(
        legacy.is_empty(),
        "offered direct Messages cannot reappear on the legacy route"
    );

    // An unrelated named session has reused the recipient's pane number.
    // Its conversation can even report the seat's original session identifier.
    drop(replacement);
    let mut unrelated = connect("unrelated");
    fixture
        .transport
        .direct_dispatch
        .fail_next_missing_window_notice
        .store(true, std::sync::atomic::Ordering::Relaxed);
    observe("unrelated", 1, "run:b", "run:b", "unrelated-window").await;
    let notices = [next(&mut unrelated).await, next(&mut unrelated).await];
    assert!(notices.iter().all(|notice| {
        notice.pane_id == "a" && notice.window_id.as_deref() == Some("sender-window")
    }));
    assert_eq!(
        notices
            .iter()
            .filter(
                |notice| notice.delivery_id == format!("non-delivery:{}", later_offer.delivery_id)
            )
            .count(),
        1
    );
    assert!(
        notices
            .iter()
            .all(|notice| notice.message.body.contains(held_reason))
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err()
    );
    // The injected notice failure starts a Node retry that can still be
    // reading these tables after both notices have reached the stream.
    let retry = fixture
        .transport
        .connections
        .direct_retry("node", "unrelated")
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while retry.lock().unwrap().running {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the injected direct notice failure must finish its retry");
    let still_waiting = fixture
        .transport
        .storage
        .waiting_direct_messages("node", Some("run:b"))
        .await
        .unwrap();
    assert_eq!(still_waiting.len(), 2);
    assert!(
        still_waiting
            .iter()
            .all(|message| message.window_id.as_deref() == Some("recipient-window"))
    );
    observe(
        "unrelated",
        2,
        "moved-pane",
        "cleared-conversation",
        "recipient-window",
    )
    .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err(),
        "replacing the conversation must not cause a new input"
    );
    observe(
        "unrelated",
        3,
        "moved-pane",
        "new-conversation",
        "recipient-window",
    )
    .await;
    let returned = next(&mut unrelated).await;
    assert_eq!(returned.pane_id, "moved-pane");
    assert_eq!(returned.delivery_id, original.delivery_id);
    assert_eq!(returned.expected_session_id, original.expected_session_id);
    assert!(returned.retransmission);
    assert_eq!(next(&mut unrelated).await.message.message_id, later);
    for _ in 0..2 {
        report(
            "unrelated",
            &returned.delivery_id,
            "recipient-window",
            DirectDeliveryOutcome::HandedOff,
            "",
        )
        .await
        .error_for_status()
        .unwrap();
    }
    let withdrawn = next(&mut unrelated).await;
    assert_eq!(
        withdrawn.action.as_known(),
        Some(DeliveryAction::WithdrawDirect)
    );
    assert_eq!(
        withdrawn.delivery_id,
        format!("non-delivery:{}", returned.delivery_id)
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err(),
        "settlement withdraws the existing notice once"
    );
    assert!(
        list_sent("a", false)
            .await
            .messages
            .iter()
            .any(|row| row.receipt.message_id == message
                && row.receipt.delivery_stage.as_deref() == Some("handed_off"))
    );

    observe("unrelated", 4, "moved-pane", "cleared-conversation", "recipient-window").await;
    let fresh = send("run:b", "Fresh input to the replacement conversation").await;
    let fresh_delivery = format!("delivery:{fresh}");
    fixture.transport.push_direct_node("node", Some("moved-pane")).await;
    let store = &fixture.transport.storage;
    assert_eq!(
        azami_storage::test_fixtures::direct_input_evidence(store, &fresh_delivery)
            .await.unwrap(),
        (0, false, None),
        "the new conversation must not claim the Message before rebind",
    );
    assert!(
        list_sent("a", true).await.messages.iter().any(|row| row.receipt.message_id == fresh),
        "the waiting Message is visible to its sender",
    );
    assert!(tokio::time::timeout(Duration::from_millis(50), unrelated.next()).await.is_err());
    let move_coordinator = async |session: &str, command: &str| {
        fixture.rpc("WorkerService/MoveCoordinator", "directory-worker")
            .body(encode_proto(&azami_protocol::azami::v1::MoveCoordinatorRequest {
                team_id: "run:b".into(),
                member_id: "leader".into(),
                pane_id: "moved-pane".into(),
                session_id: session.into(),
                command_id: command.into(),
                ..Default::default()
            }).unwrap())
            .send().await.unwrap().error_for_status().unwrap();
        fixture.transport.push_direct_node("node", Some("moved-pane")).await;
    };
    move_coordinator("cleared-conversation", "rebind-cleared").await;
    let fresh_offer = loop {
        let offer = next(&mut unrelated).await;
        if offer.delivery_id == fresh_delivery {
            break offer;
        }
        assert!(
            offer.pane_id == "a" || offer.action.as_known() == Some(DeliveryAction::WithdrawDirect),
            "unexpected input to {} for {}", offer.pane_id, offer.delivery_id,
        );
    };
    assert_eq!(fresh_offer.message.message_id, fresh);
    assert_eq!(fresh_offer.expected_session_id, "cleared-conversation");
    assert!(!fresh_offer.retransmission);
    report(
        "unrelated",
        &fresh_offer.delivery_id,
        "recipient-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(lookup(&fresh).await.delivery_stage.as_deref(), Some("handed_off"));
    assert_eq!(
        azami_storage::test_fixtures::direct_input_evidence(store, &later_offer.delivery_id)
            .await.unwrap(),
        (1, true, Some("direct".into())),
        "an outcome-unknown input stays in the old conversation",
    );
    fixture.transport.push_direct_node("node", Some("moved-pane")).await;
    assert!(tokio::time::timeout(Duration::from_millis(50), unrelated.next()).await.is_err());

    let legacy_message = send(
        "run:legacy",
        "Use legacy delivery until the window is known",
    )
    .await;
    let direct_message = send("run:legacy", "Unreserved legacy candidate").await;
    let candidates = fixture
        .transport
        .storage
        .scan_message_notice_candidates(
            "node",
            "unrelated",
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap();
    let legacy_offer = candidates
        .iter()
        .find(|candidate| candidate.message_id == legacy_message)
        .unwrap();
    let stale_legacy_offer = candidates
        .iter()
        .find(|candidate| candidate.message_id == direct_message)
        .unwrap();
    assert!(
        fixture
            .transport
            .storage
            .reserve_message_notice(
                legacy_offer,
                "unrelated",
                (&fixture.origin, &digest),
                || Ok(()),
            )
            .await
            .unwrap()
    );
    observe(
        "unrelated",
        5,
        "moved-pane",
        "cleared-conversation",
        "recipient-window",
    )
    .await;
    let adopted = next(&mut unrelated).await;
    assert_eq!(adopted.pane_id, "run:legacy");
    assert_eq!(adopted.window_id.as_deref(), Some("legacy-window"));
    assert_eq!(adopted.message.message_id, direct_message);
    assert!(
        !fixture
            .transport
            .storage
            .reserve_message_notice(
                stale_legacy_offer,
                "unrelated",
                (&fixture.origin, &digest),
                || Ok(())
            )
            .await
            .unwrap()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err(),
        "a reserved legacy Message was also offered directly"
    );
    for _ in 0..2 {
        fixture
            .rpc("WorkerService/ReportDeliveryDeferral", "directory-worker")
            .body(
                encode_proto(&ReportDeliveryDeferralRequest {
                    delivery_id: legacy_offer.delivery.0.clone(),
                    connection_generation: "unrelated".into(),
                    command_id: "fixture-legacy-deferral".into(),
                    reason: DeliveryDeferralReason::BindingChanged.into(),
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
    let reason = next(&mut unrelated).await;
    assert_eq!(reason.pane_id, "a");
    assert!(reason.message.body.contains("different conversation"));
    assert!(
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err()
    );
    fixture.transport.storage.sweep_messages_dispatching(|_| {}).await.unwrap();

    // Exercise actual issuance and the Outcome RPC in one connection. Keeping
    // the Ledger's seat at the original window also verifies that the stale
    // outcome is dropped before reaching the writer.
    let mut reoffered = adopted.clone();
    reoffered.window_id = Some("reassigned-window".into());
    fixture
        .transport
        .connections
        .send_direct("node", "unrelated", String::new(), reoffered, None);
    let withdrawn = next(&mut unrelated).await;
    assert_eq!(
        withdrawn.action.as_known(),
        Some(DeliveryAction::WithdrawDirect)
    );
    assert_eq!(withdrawn.delivery_id, adopted.delivery_id);
    assert_eq!(withdrawn.window_id.as_deref(), Some("legacy-window"));
    let reassigned = next(&mut unrelated).await;
    assert_eq!(reassigned.delivery_id, adopted.delivery_id);
    assert_eq!(reassigned.window_id.as_deref(), Some("reassigned-window"));
    report(
        "unrelated",
        &adopted.delivery_id,
        "reassigned-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    report(
        "unrelated",
        &adopted.delivery_id,
        "legacy-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    let waiting = fixture
        .transport
        .storage
        .waiting_direct_messages("node", Some("run:legacy"))
        .await
        .unwrap();
    assert!(
        waiting
            .iter()
            .any(|item| item.delivery_id == adopted.delivery_id)
    );
    fixture.transport.connections.send_direct(
        "node",
        "unrelated",
        String::new(),
        adopted.clone(),
        None,
    );
    let withdrawn = next(&mut unrelated).await;
    assert_eq!(
        withdrawn.action.as_known(),
        Some(DeliveryAction::WithdrawDirect)
    );
    assert_eq!(withdrawn.window_id, reassigned.window_id);
    assert_eq!(
        next(&mut unrelated).await.window_id.as_deref(),
        Some("legacy-window")
    );
    assert!(
        !report(
            "unrelated",
            &adopted.delivery_id,
            "never-offered",
            DirectDeliveryOutcome::HandedOff,
            "",
        )
        .await
        .status()
        .is_success()
    );

    let independent_message = send("run:c", "Other windows still receive Messages").await;
    let started = next(&mut unrelated).await;
    assert_eq!(started.message.message_id, independent_message);

    // Native input can lose its response before the prompt hook confirms it.
    // The Worker reports both outcomes using the original direct offer.
    report(
        "unrelated",
        &started.delivery_id,
        "independent-window",
        DirectDeliveryOutcome::NotHandedOff,
        "The native route did not confirm input.",
    )
    .await
    .error_for_status()
    .unwrap();
    let notice = next(&mut unrelated).await;
    assert_eq!(notice.pane_id, "a");
    assert!(notice.message.body.contains(&started.delivery_id));
    let notice_evidence = azami_storage::test_fixtures::direct_input_evidence(
        &fixture.transport.storage,
        &notice.delivery_id,
    )
    .await
    .unwrap();
    assert_eq!(
        fixture
            .transport
            .storage
            .waiting_direct_messages("node", Some("run:c"))
            .await
            .unwrap()
            .into_iter()
            .map(|item| item.delivery_id)
            .collect::<Vec<_>>()
            .as_slice(),
        std::slice::from_ref(&started.delivery_id)
    );
    let storage = &fixture.transport.storage;
    let row_counts = azami_storage::test_fixtures::direct_delivery_row_counts(storage)
        .await
        .unwrap();
    let settle = async |reference| {
        report_with_reference(
            "unrelated",
            &started.delivery_id,
            "independent-window",
            DirectDeliveryOutcome::HandedOff,
            "",
            reference,
        )
        .await
    };
    settle(Some("not-the-current-offer"))
        .await
        .error_for_status()
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err()
    );
    for _ in 0..2 {
        settle(started.direct_offer_reference.as_deref())
            .await
            .error_for_status()
            .unwrap();
    }
    let withdrawn = next(&mut unrelated).await;
    assert_eq!(
        withdrawn.action.as_known(),
        Some(DeliveryAction::WithdrawDirect)
    );
    assert_eq!(withdrawn.delivery_id, notice.delivery_id);
    assert!(
        fixture
            .transport
            .storage
            .claim_direct_offer(
                &notice.delivery_id,
                "node",
                "sender-window",
                "a",
                &MemberId("leader".into()),
                &notice.short_reference,
            )
            .await
            .unwrap()
            .is_none(),
        "a notice selected before the handoff cannot be claimed afterwards"
    );
    assert_eq!(
        azami_storage::test_fixtures::direct_input_evidence(
            &fixture.transport.storage,
            &notice.delivery_id
        )
        .await
        .unwrap(),
        notice_evidence,
        "withdrawing a notice preserves its Ledger row and input evidence"
    );
    assert_eq!(
        azami_storage::test_fixtures::direct_delivery_row_counts(storage)
            .await
            .unwrap(),
        row_counts,
    );
    assert!(
        fixture
            .transport
            .storage
            .waiting_direct_messages("node", Some("run:c"))
            .await
            .unwrap()
            .is_empty()
    );
    fixture
        .transport
        .push_direct_node("node", Some("run:c"))
        .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err()
    );

    send("run:c", "The confirmed input precedes the sender offer").await;
    let original = next(&mut unrelated).await;
    let storage = &fixture.transport.storage;
    storage
        .record_direct_message_outcome(
            &original.delivery_id,
            "node",
            ("independent-window", None),
            (&fixture.origin, &digest),
            azami_storage::messages::DirectMessageOutcome::InputUnknown("Receipt delayed"),
        )
        .await
        .unwrap();
    let notice_id = format!("non-delivery:{}", original.delivery_id);
    assert_eq!(
        azami_storage::test_fixtures::direct_input_evidence(storage, &notice_id)
            .await
            .unwrap()
            .2,
        None,
    );
    report(
        "unrelated",
        &original.delivery_id,
        "independent-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(
        azami_storage::test_fixtures::direct_input_evidence(storage, &notice_id)
            .await
            .unwrap()
            .2
            .as_deref(),
        Some("suppressed"),
    );

    let message = send("run:c", "Native input succeeds before the hook arrives").await;
    let offered = next(&mut unrelated).await;
    assert_eq!(offered.message.message_id, message);
    fixture
        .rpc(
            "DirectDeliveryService/ReportDirectDeliveryOutcome",
            "directory-worker",
        )
        .body(
            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                delivery_id: offered.delivery_id.clone(),
                connection_generation: "unrelated".into(),
                window_id: offered.window_id.clone(),
                direct_offer_reference: offered.direct_offer_reference.clone(),
                outcome: DirectDeliveryOutcome::HandedOff.into(),
                route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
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
        lookup(&message).await.delivery_stage.as_deref(),
        Some("handed_off")
    );
    let response = hook("unrelated", &offered, "run:c")
        .await
        .error_for_status()
        .unwrap();
    let response: azami_protocol::azami::v1::RecordDeliveryReceiptResponse =
        decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert_eq!(
        response.event_id,
        format!("direct-started:{}", offered.delivery_id)
    );

    let message = send("run:c", "Claude reoffer has no input evidence").await;
    let offered = next(&mut unrelated).await;
    assert_eq!(offered.message.message_id, message);
    let report_socket = async |offer: &Delivery, outcome: DirectDeliveryOutcome, reason: &str| {
        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: offer.delivery_id.clone(),
                    connection_generation: "unrelated".into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    outcome: outcome.into(),
                    route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
                    reason: reason.into(),
                    reconciliation_pending: Some(false),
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
    let unconfirmed = "Could not confirm delivery. The body may already be in the recipient's window.";
    report_socket(&offered, DirectDeliveryOutcome::InputUnknown, unconfirmed).await;
    assert_sender_stage(&message, "unknown").await;
    let notice = next(&mut unrelated).await;
    assert_eq!(notice.delivery_id, format!("non-delivery:{}", offered.delivery_id));
    assert_eq!(notice.pane_id, "a");
    assert!(notice.message.body.contains("delivery could not be confirmed"));
    report_socket(&notice, DirectDeliveryOutcome::HandedOff, "").await;

    let outcome_rows = azami_storage::test_fixtures::direct_delivery_row_counts(storage)
        .await
        .unwrap();
    report_socket(&offered, DirectDeliveryOutcome::InputUnknown, unconfirmed).await;
    assert_eq!(
        azami_storage::test_fixtures::direct_delivery_row_counts(storage)
            .await
            .unwrap(),
        outcome_rows,
        "replaying the uncertain outcome must not add a second sender notice"
    );
    hook("unrelated", &offered, "run:c").await.error_for_status().unwrap();
    assert_eq!(lookup(&message).await.delivery_stage.as_deref(), Some("started"));
    assert!(list_sent("a", false).await.messages.iter().any(|row| {
        row.receipt.message_id == message && row.receipt.delivery_stage.as_deref() == Some("started")
    }));
    assert!(!list_sent("a", true).await.messages.iter().any(|row| row.receipt.message_id == message));
    // The next known offer is a barrier for an accidental second notice or input.
    // Confirmation can withdraw the original offer or its notice first.
    let message = send("run:c", "The hook arrives after Worker replacement").await;
    let following = loop {
        let frame = next(&mut unrelated).await;
        if frame.action.as_known() != Some(DeliveryAction::WithdrawDirect) {
            break frame;
        }
        assert!(frame.delivery_id == offered.delivery_id || frame.delivery_id == notice.delivery_id);
    };
    let offered = following;
    assert_eq!(offered.message.message_id, message);
    drop(unrelated);
    let mut restarted = connect("restarted");
    let mut rejections = crate::workers::tests::ReceiptRejectionLog::capture();
    let reference_digest = Sha256::digest(offered.short_reference.as_bytes()).into();
    let storage = &fixture.transport.storage;
    for (node, observed, reason) in [
        ("different-node", None, "node_mismatch"),
        ("node", None, "current_session_unavailable"),
        ("node", Some("other-observed-session"), "session_mismatch"),
    ] {
        assert!(matches!(
            storage
                .record_direct_start(
                    &reference_digest,
                    node,
                    "another-session",
                    (&fixture.origin, &digest),
                    |_| observed.map(str::to_owned),

                )
                .await,
            Err(azami_storage::messages::MessageError::Source)
        ));
        rejections.expect("direct_source", reason, Some(&offered.delivery_id));
    }
    drop(rejections);

    assert!(
        !hook("restarted", &offered, "another-session")
            .await
            .status()
            .is_success()
    );
    for _ in 0..2 {
        hook("restarted", &offered, "run:c").await.error_for_status().unwrap();
    }
    assert!(
        fixture
            .transport
            .storage
            .waiting_direct_messages("node", Some("run:c"))
            .await
            .unwrap()
            .is_empty()
    );
    fixture
        .transport
        .push_direct_node("node", Some("run:c"))
        .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), restarted.next())
            .await
            .is_err()
    );
    observe(
        "restarted",
        1,
        "moved-pane",
        "cleared-conversation",
        "recipient-window",
    )
    .await;
    // The same window can start input in a new conversation without reseating.
    hook("restarted", &offered, "cleared-independent")
        .await
        .error_for_status()
        .unwrap();
    // Another observed conversation on the same Node is still unrelated.
    assert!(
        !hook("restarted", &offered, "cleared-conversation")
            .await
            .status()
            .is_success()
    );

    fixture.seed("run:move", "owner").await;
    observe(
        "restarted",
        2,
        "moved-pane",
        "cleared-conversation",
        "recipient-window",
    )
    .await;
    // The first snapshot asynchronously reoffers the two pending notices
    // and generates a third for the unconfirmed offer to the old conversation.
    let mut notices = std::collections::HashMap::from([
        (format!("non-delivery:{}", later_offer.delivery_id), held_reason),
        (format!("non-delivery:delivery:{legacy_message}"), "different conversation"),
        (
            format!("non-delivery:{}", adopted.delivery_id),
            "The previous delivery route could not verify the recipient's conversation.",
        ),
    ]);
    tokio::time::timeout(Duration::from_secs(3), async {
        for _ in 0..notices.len() {
            let notice = restarted.next().await.unwrap().unwrap();
            let reason = notices
                .remove(&notice.delivery_id)
                .unwrap_or_else(|| panic!("unexpected delivery {}", notice.delivery_id));
            assert_eq!(notice.action.as_known(), Some(DeliveryAction::DirectHandOff));
            assert_eq!(notice.pane_id, "a");
            assert_eq!(notice.window_id.as_deref(), Some("sender-window"));
            assert!(notice.message.body.contains(reason));
        }
    })
    .await
    .unwrap_or_else(|_| panic!("missing sender notices: {notices:?}"));
    let message = send(
        "run:move",
        "An uncertain delivery must keep the original window",
    )
    .await;
    let previous = next(&mut restarted).await;
    assert_eq!(previous.message.message_id, message);
    assert_eq!(previous.window_id.as_deref(), Some("previous-window"));
    let unnotified = send(
        "run:move",
        "A previously refused Message needs a notice after the seat moves",
    )
    .await;
    let unnotified = next_for(&mut restarted, &format!("delivery:{unnotified}")).await;
    let team = RunId("run:move".into());
    let member = MemberId("leader".into());
    let storage = &fixture.transport.storage;
    azami_storage::test_fixtures::save_legacy_direct_refusal(storage, &previous.delivery_id)
        .await
        .unwrap();
    azami_storage::test_fixtures::save_legacy_direct_refusal(storage, &unnotified.delivery_id)
        .await
        .unwrap();
    assert_eq!(
        lookup(&message).await.delivery_stage.as_deref(),
        Some("unknown")
    );
    for (session, window, command) in [
        (
            "cleared-in-place",
            "previous-window",
            "rebind-in-the-same-window",
        ),
        (
            "new-conversation",
            "new-window",
            "move-seat-with-an-offer-in-flight",
        ),
    ] {
        let authority = azami_storage::RebindAuthority::Owner("owner");
        let (_, previous_placement) = storage
            .read_rebind_placement(&team, &authority, &member)
            .await
            .unwrap();
        storage
            .rebind_member_with_delivery(
                azami_storage::MemberRebind {
                    run: &team,
                    member: &member,
                    previous_placement: &previous_placement,
                    destination: &SeatBinding {
                        node_id: "node".into(),
                        pane_id: "run:move".into(),
                        session_id: session.into(),
                        window_id: None,
                    },
                    binding_revision: "fixture-revision",
                    command_id: command,
                    occurred_at: 2,
                },
                authority,
                azami_storage::RebindDelivery::Native,
                async |_, _| Ok(((), Ok(Some(window.into())))),
            )
            .await
            .unwrap();
        if window == "previous-window" {
            assert!(
                storage
                    .pending_moved_message_senders(&team)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let waiting = storage
                .waiting_direct_messages("node", Some("a"))
                .await
                .unwrap();
            assert!(!waiting.iter().any(|notice| {
                [&previous, &unnotified].iter().any(|offer| {
                    notice.delivery_id == format!("non-delivery:{}", offer.delivery_id)
                })
            }));
        }
    }

    // The rebind committed both notices even though transport has not processed it yet.
    let waiting = fixture
        .transport
        .storage
        .waiting_direct_messages("node", Some("a"))
        .await
        .unwrap();
    for offer in [&previous, &unnotified] {
        let id = format!("non-delivery:{}", offer.delivery_id);
        assert!(waiting.iter().any(|notice| notice.delivery_id == id));
    }

    // The old RPC cannot credit a replacement seat. A late hook with the
    // original reference can still confirm that this Message was received.
    report(
        "restarted",
        &previous.delivery_id,
        "previous-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    hook("restarted", &previous, "run:move")
        .await
        .error_for_status()
        .unwrap();
    assert_eq!(
        lookup(&message).await.delivery_stage.as_deref(),
        Some("started")
    );
    let confirmed = fixture
        .transport
        .storage
        .waiting_direct_messages("node", Some("a"))
        .await
        .unwrap();
    let original_notice = format!("non-delivery:{}", previous.delivery_id);
    assert_eq!(
        azami_storage::test_fixtures::direct_input_evidence(storage, &original_notice)
            .await
            .unwrap()
            .2
            .as_deref(),
        Some("suppressed"),
    );
    assert!(
        !confirmed
            .iter()
            .any(|row| row.delivery_id == original_notice)
    );
    fixture.transport.withdraw_moved_direct_offers(&team).await;
    for id in [&previous.delivery_id, &unnotified.delivery_id] {
        let withdrawal = next(&mut restarted).await;
        assert_eq!(
            withdrawal.action.as_known(),
            Some(DeliveryAction::WithdrawDirect)
        );
        assert_eq!(&withdrawal.delivery_id, id);
    }
    let notice = next(&mut restarted).await;
    assert_eq!(notice.pane_id, "a");
    assert_eq!(
        notice.delivery_id,
        format!("non-delivery:{}", unnotified.delivery_id)
    );
    assert!(
        notice
            .message
            .body
            .contains("delivery could not be confirmed")
    );
    fixture.transport.withdraw_moved_direct_offers(&team).await;
    observe(
        "restarted",
        3,
        "moved-pane",
        "cleared-conversation",
        "recipient-window",
    )
    .await;
    hook("restarted", &previous, "run:move")
        .await
        .error_for_status()
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), restarted.next())
            .await
            .is_err(),
        "the late hook must not enqueue another notice or input"
    );
    assert_eq!(
        lookup(&message).await.delivery_stage.as_deref(),
        Some("started")
    );
    assert!(
        list_sent("a", false)
            .await
            .messages
            .iter()
            .any(|row| row.receipt.message_id == message
                && row.receipt.delivery_stage.as_deref() == Some("started"))
    );

    let unsent = send(
        "run:b",
        "A definite refusal can follow a conversation change",
    )
    .await;
    let offer = next(&mut restarted).await;
    assert_eq!(offer.message.message_id, unsent);
    observe(
        "restarted",
        4,
        "moved-pane",
        "next-conversation",
        "recipient-window",
    )
    .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), restarted.next())
            .await
            .is_err(),
        "a changed conversation cannot start input during the original retry"
    );
    report(
        "restarted",
        &offer.delivery_id,
        "recipient-window",
        DirectDeliveryOutcome::NotHandedOff,
        "The endpoint rejected input before accepting it.",
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(
        next(&mut restarted).await.delivery_id,
        format!("non-delivery:{}", offer.delivery_id)
    );
    assert!(tokio::time::timeout(Duration::from_millis(50), restarted.next()).await.is_err());
    move_coordinator("next-conversation", "rebind-next-conversation").await;
    let withdrawal = next_for(&mut restarted, &offer.delivery_id).await;
    assert_eq!(withdrawal.action.as_known(), Some(DeliveryAction::WithdrawDirect));
    assert_eq!(withdrawal.window_id, offer.window_id);
    let next_conversation = next_for(&mut restarted, &offer.delivery_id).await;
    assert_eq!(
        next_conversation.delivery_id,
        offer.delivery_id,
        "unexpected offer to {} with action {:?}",
        next_conversation.run_id,
        next_conversation.action.as_known()
    );
    assert_eq!(next_conversation.expected_session_id, "next-conversation");
    assert!(!next_conversation.retransmission);

    rebind(
        "run:c",
        "cleared-independent",
        "independent-window",
        "rebind-c",
    )
    .await;
    let definitively_unsent = send("run:c", "Local retry also refused").await;
    let unsent_offer = next_for(&mut restarted, &format!("delivery:{definitively_unsent}")).await;
    report(
        "restarted",
        &unsent_offer.delivery_id,
        "independent-window",
        DirectDeliveryOutcome::NotHandedOff,
        "Both local attempts were refused before input.",
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(
        azami_storage::test_fixtures::direct_input_evidence(storage, &unsent_offer.delivery_id)
            .await
            .unwrap(),
        (2, true, Some("direct".into())),
        "an older Server reads a definitive refusal conservatively"
    );
    drop(restarted);

    let mut legacy_retry = connect("old-worker-final");
    observe(
        "old-worker-final",
        1,
        "moved-pane",
        "next-conversation",
        "recipient-window",
    )
    .await;
    let unsent_retry = next_for(&mut legacy_retry, &unsent_offer.delivery_id).await;
    assert_eq!(unsent_retry.short_reference, unsent_offer.short_reference);
    assert!(!unsent_retry.retransmission);
    report(
        "old-worker-final",
        &unsent_retry.delivery_id,
        "independent-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();

    let unconfirmed = send("run:c", "Legacy local retry lost its response").await;
    let legacy_offer = next_for(&mut legacy_retry, &format!("delivery:{unconfirmed}")).await;
    report(
        "old-worker-final",
        &legacy_offer.delivery_id,
        "independent-window",
        DirectDeliveryOutcome::NotHandedOff,
        "Initial attempt was refused before the local retry.",
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(
        lookup(&unconfirmed).await.delivery_stage.as_deref(),
        Some("unknown")
    );
    drop(legacy_retry);

    let mut final_worker = connect("final-worker");
    observe(
        "final-worker",
        1,
        "moved-pane",
        "next-conversation",
        "recipient-window",
    )
    .await;
    let check = next_for(&mut final_worker, &legacy_offer.delivery_id).await;
    assert_eq!(check.short_reference, legacy_offer.short_reference);
    assert_eq!(check.expected_session_id, legacy_offer.expected_session_id);
    assert!(
        check.retransmission,
        "a legacy refusal cannot authorize another input"
    );
    report(
        "final-worker",
        &check.delivery_id,
        "independent-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(
        lookup(&unconfirmed).await.delivery_stage.as_deref(),
        Some("handed_off")
    );

    let message = send(
        "run:c",
        "The recipient Team closes while this offer is outstanding",
    )
    .await;
    let offered = next_for(&mut final_worker, &format!("delivery:{message}")).await;
    assert_eq!(offered.message.message_id, message);
    let closed = RunId("run:c".into());
    let command = azami_application::RunCommand {
        run: &closed,
        command_id: "close-team-with-a-direct-offer",
        occurred_at: 3,
    };
    let closed_projection = fixture
        .transport
        .lifecycle
        .load_run(&closed)
        .await
        .unwrap()
        .unwrap();
    let closed_role = closed_projection.start_facts().definition.coordinator.clone();
    let closed_lead = closed_projection.occupant(&closed_role).unwrap().clone();
    let closed_coordinator = RunPrincipal {
        run: closed.clone(),
        member: closed_lead.clone(),
        role: closed_role,
        binding: closed_projection.seat_binding(&closed_lead).unwrap().clone(),
        placement_event: None,
    };
    fixture
        .transport
        .lifecycle
        .end_with_entry(&command, &closed_coordinator, None, None)
        .await
        .unwrap();

    let notice_id = format!("non-delivery:{}", offered.delivery_id);
    assert!(
        storage
            .direct_seats_for_team(&closed)
            .await
            .unwrap()
            .is_empty()
    );
    let waiting = storage
        .waiting_direct_messages("node", Some("a"))
        .await
        .unwrap();
    assert_eq!(
        waiting
            .iter()
            .filter(|notice| notice.delivery_id == notice_id)
            .count(),
        1
    );
    fixture
        .transport
        .withdraw_moved_direct_offers(&closed)
        .await;
    let notice = next_for(&mut final_worker, &notice_id).await;
    assert_eq!(notice.pane_id, "a");

    fixture
        .transport
        .storage
        .lose_next_prepared_commit_acknowledgement();
    let transport = &fixture.transport;
    let retry = transport.direct_dispatch.seat_retry_gate.lock().await;
    transport
        .direct_dispatch
        .fail_seat
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let body = "The commit acknowledgement is lost before waking delivery";
    let (command, lost) = submit("run:b", body).await;
    let diagnostic: serde_json::Value =
        serde_json::from_slice(&lost.bytes().await.unwrap()).unwrap();
    assert_eq!(diagnostic["message"], "message_commit_unknown");
    assert!(
        transport
            .direct_dispatch
            .pending_recipients
            .lock()
            .unwrap()
            .contains_key(&(RunId("run:b".into()), MemberId("leader".into()),))
    );
    transport
        .direct_dispatch
        .fail_seat
        .store(false, std::sync::atomic::Ordering::Relaxed);
    drop(retry);
    let delivery = format!("delivery:message:{command}");
    let offered = next_for(&mut final_worker, &delivery).await;
    assert_eq!(offered.delivery_id, delivery);
    assert_eq!(offered.message.body, body);
    lookup(&format!("message:{command}")).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), final_worker.next())
            .await
            .is_err()
    );
    report(
        "final-worker",
        &delivery,
        "recipient-window",
        DirectDeliveryOutcome::HandedOff,
        "",
    )
    .await
    .error_for_status()
    .unwrap();

    let message = send("run:b", "History confirms input without a start hook").await;
    let original = next_for(&mut final_worker, &format!("delivery:{message}")).await;

    let mut sender = Box::pin(sender_node_for_notice(fixture)).await;
    report_with_reference(
        "final-worker",
        &original.delivery_id,
        "recipient-window",
        DirectDeliveryOutcome::InputUnknown,
        "The queue accepted the input but its pickup is unknown.",
        original.direct_offer_reference.as_deref(),
    )
    .await
    .error_for_status()
    .unwrap();
    let notice = next_for(
        &mut sender,
        &format!("non-delivery:{}", original.delivery_id),
    )
    .await;
    assert_eq!(notice.pane_id, "sender-pane");
    drop(final_worker);
    let mut recipient = connect("history-worker");
    observe(
        "history-worker",
        1,
        &original.pane_id,
        &original.expected_session_id,
        "recipient-window",
    )
    .await;
    let history = next_for(&mut recipient, &original.delivery_id).await;
    assert!(history.retransmission);
    let counts = azami_storage::test_fixtures::direct_delivery_row_counts(storage)
        .await
        .unwrap();

    storage.lose_next_prepared_commit_acknowledgement();
    // The Worker sends a single successful history outcome. There is no hook
    // and no retry of this RPC, even when the commit acknowledgement is lost.
    report_with_reference(
        "history-worker",
        &history.delivery_id,
        "recipient-window",
        DirectDeliveryOutcome::HandedOff,
        "",
        history.direct_offer_reference.as_deref(),
    )
    .await
    .error_for_status()
    .unwrap();
    let withdrawal = next_for(&mut sender, &notice.delivery_id).await;
    assert_eq!(
        withdrawal.action.as_known(),
        Some(DeliveryAction::WithdrawDirect)
    );
    assert_eq!(
        azami_storage::test_fixtures::direct_delivery_row_counts(storage)
            .await
            .unwrap(),
        counts,
    );
    transport
        .push_direct_node("sender-node", Some("sender-pane"))
        .await;
    transport
        .push_direct_node("node", Some(&original.pane_id))
        .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), sender.next())
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), async {
            while let Some(Ok(offer)) = recipient.next().await {
                assert_ne!(offer.delivery_id, original.delivery_id);
            }
        })
        .await
        .is_err()
    );
    }).await;
}

#[tokio::test]
async fn sqlite_message_response_uses_the_dispatch_destination_after_a_move() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    message_response_uses_the_dispatch_destination_after_a_move(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_message_response_uses_the_dispatch_destination_after_a_move() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    message_response_uses_the_dispatch_destination_after_a_move(database.url()).await;
}

async fn message_response_uses_the_dispatch_destination_after_a_move(url: &str) {
    use azami_formation::message::MessageRoute;
    use azami_protocol::azami::v1::team_message_response::Result::Recorded;
    use azami_storage::messages::{MessageNotice, MessageOutcome, MessageScope};

    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            fixture.seed("a", "owner").await;
            fixture.seed("run:b", "owner").await;
            let transport = &fixture.transport;
            let storage = &transport.storage;
            azami_storage::test_fixtures::seed_enrolled_worker(
                storage,
                "live-node",
                &fixture.origin,
                &digest("live-worker"),
            )
            .await
            .unwrap();
            transport
                .connections
                .request_disconnect("node", "generation");
            transport
                .connections
                .connect("live-node", "live", WorkerResources::default(), vec![]);
            let scope = MessageScope {
                team: &RunId("a".into()),
                member: &MemberId("leader".into()),
                binding: &SeatBinding {
                    node_id: "node".into(),
                    pane_id: "a".into(),
                    session_id: "a".into(),
                    window_id: None,
                },
                credential: (&fixture.origin, &digest("directory-worker")),
                confirm_live: &|_| Ok(()),
                commit_gate: None,
            };
            let place = async |node: &str| {
                azami_storage::test_fixtures::place_direct_notice_sender(
                    storage,
                    "run:b",
                    "leader",
                    &SeatBinding {
                        node_id: node.into(),
                        pane_id: "run:b".into(),
                        session_id: "run:b".into(),
                        window_id: Some("recipient-window".into()),
                    },
                )
                .await
                .unwrap();
            };
            for (written_to, dispatched_to, expected) in [
                ("node", "live-node", None),
                ("live-node", "node", Some("worker_offline")),
            ] {
                place(written_to).await;
                let body = format!("Recorded for {written_to}");
                let prepared = storage
                    .prepare_message(
                        scope,
                        MessageRoute::TeamCoordinator(RunId("run:b".into())),
                        Sha256::digest(body.as_bytes()).into(),
                    )
                    .await
                    .unwrap();
                let write = storage
                    .submit_direct_message(scope, &prepared.command_id, body.as_bytes(), || Ok(()))
                    .await
                    .unwrap();
                assert!(matches!(
                    write.notice,
                    MessageNotice::Direct {
                        unoffered_node: Some(_),
                        ..
                    }
                ));
                place(dispatched_to).await;
                let Recorded(receipt) = transport
                    .finish_message_delivery(Ok(write), None)
                    .await
                    .unwrap()
                else {
                    panic!("expected the original Message receipt");
                };
                assert_eq!(receipt.delivery_stage.as_deref(), Some("waiting"));
                assert_eq!(receipt.notice_reason.as_deref(), expected);
                let lookup = storage
                    .lookup_message(scope, &prepared.command_id)
                    .await
                    .unwrap();
                let MessageOutcome::Recorded(lookup) = lookup else {
                    panic!("expected the recorded Message lookup");
                };
                let MessageNotice::Direct { unoffered_node, .. } = lookup.notice else {
                    panic!("expected the direct Message notice");
                };
                assert_eq!(unoffered_node.as_deref(), Some(dispatched_to));
            }
        })
        .await;
}

async fn sender_node_for_notice(fixture: &Fixture) -> ServiceStream<Delivery> {
    let transport = &fixture.transport;
    let storage = &transport.storage;
    azami_storage::test_fixtures::seed_enrolled_worker(
        storage,
        "sender-node",
        &fixture.origin,
        &super::digest("sender-worker"),
    )
    .await
    .unwrap();
    transport.connections.connect(
        "sender-node",
        "sender-generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let sender = transport
        .connections
        .subscribe("sender-node", "sender-generation")
        .unwrap();
    azami_storage::test_fixtures::place_direct_notice_sender(
        storage,
        "a",
        "leader",
        &SeatBinding {
            node_id: "sender-node".into(),
            pane_id: "sender-pane".into(),
            session_id: "sender-session".into(),
            window_id: Some("other-sender-window".into()),
        },
    )
    .await
    .unwrap();
    fixture
        .rpc("WorkerService/ReportObservations", "sender-worker")
        .body(
            encode_proto(&ReportObservationsRequest {
                connection_generation: "sender-generation".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "sender-pane".into(),
                            window_id: Some("other-sender-window".into()),
                            session: ObservedSession {
                                session_id: "sender-session".into(),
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
    sender
}

async fn next_for(stream: &mut ServiceStream<Delivery>, delivery_id: &str) -> Delivery {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let delivery = stream.next().await.unwrap().unwrap();
            if delivery.delivery_id == delivery_id {
                return delivery;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("missing delivery {delivery_id}"))
}

async fn next(stream: &mut ServiceStream<Delivery>) -> Delivery {
    tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn report_responds_while_the_direct_dispatch_gate_is_held() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::Handover).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
async fn direct_report_does_not_follow_a_different_native_conversation() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(
        database.url(),
        DirectReportCase::ChangedWindow("tty:report-fixture"),
    )
    .await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
async fn direct_report_does_not_follow_a_different_herdr_conversation() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(
        database.url(),
        DirectReportCase::ChangedWindow("herdr:report-fixture"),
    )
    .await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_direct_report_does_not_follow_a_different_native_conversation() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    exercise_direct_reports(url, DirectReportCase::ChangedWindow("tty:report-fixture")).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_direct_report_does_not_follow_a_different_herdr_conversation() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    exercise_direct_reports(url, DirectReportCase::ChangedWindow("herdr:report-fixture")).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_report_responds_while_the_direct_dispatch_gate_is_held() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    exercise_direct_reports(url, DirectReportCase::Handover).await;
}

#[tokio::test]
async fn a_report_waits_for_a_busy_receiver_without_a_failure_notice() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::BusyReceiver).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_a_report_waits_for_a_busy_receiver_without_a_failure_notice() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::BusyReceiver).await;
}

#[derive(Clone, Copy)]
enum DirectReportCase<'a> {
    Handover,
    BusyReceiver,
    ChangedWindow(&'a str),
    CodexPickup,
    ClaudeSocketStart,
    NoticeAfterReconnect,
    NoticeAfterHistory,
    UnsentSocketNotice,
    MissingSocketNoticeWindow,
    UnsentClaim,
    RevokedClaim,
    WindowNotice(WindowNoticeCase),
}

#[tokio::test]
async fn report_history_confirmation_withdraws_failure_notice() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::NoticeAfterHistory).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_report_history_confirmation_withdraws_failure_notice() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::NoticeAfterHistory).await;
}

#[tokio::test]
async fn reconnect_reoffers_unsent_direct_claim() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::UnsentClaim).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_reconnect_reoffers_unsent_direct_claim() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::UnsentClaim).await;
}

#[tokio::test]
async fn report_notice_is_not_reoffered_after_start_confirmation() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::NoticeAfterReconnect).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_report_notice_is_not_reoffered_after_start_confirmation() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::NoticeAfterReconnect).await;
}

#[tokio::test]
async fn credential_revocation_reoffers_unsent_direct_claim() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::RevokedClaim).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_credential_revocation_reoffers_unsent_direct_claim() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::RevokedClaim).await;
}

#[tokio::test]
async fn report_socket_handoff_confirms_start_or_notifies_author() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::ClaudeSocketStart).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_report_socket_handoff_confirms_start_or_notifies_author() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::ClaudeSocketStart).await;
}

#[tokio::test]
async fn sqlite_reconnect_reoffers_an_unsent_socket_notice() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::UnsentSocketNotice).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_reconnect_reoffers_an_unsent_socket_notice() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::UnsentSocketNotice).await;
}

#[tokio::test]
async fn sqlite_missing_notice_window_does_not_take_a_writer() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::MissingSocketNoticeWindow).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_missing_notice_window_does_not_take_a_writer() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::MissingSocketNoticeWindow).await;
}

#[tokio::test]
async fn queued_codex_report_waits_for_pickup() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::CodexPickup).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_queued_codex_report_waits_for_pickup() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::CodexPickup).await;
}

async fn exercise_direct_reports(url: &str, case: DirectReportCase<'_>) {
    use azami_application::{RunCommand, RunPrincipal};
    use azami_formation::{Task, TaskId};
    use azami_protocol::azami::v1::{
        ListAssignmentReportsRequest, ReportKind, SubmitReportRequest,
    };

    let changed_window = match case {
        DirectReportCase::ChangedWindow(window) => Some(window),
        _ => None,
    };

    Fixture::with_database(url).await.run(async |fixture| {
    let transport = &fixture.transport;
    let team = RunId("run:reports".into());
    let operator = SeatingActor::Operator {
        operator_id: "owner".into(),
    };
    let make_seat = |pane: &str| SeatBinding {
        node_id: "node".into(),
        pane_id: pane.into(),
        session_id: pane.into(),
        window_id: None,
    };
    let mut lead = make_seat("lead");
    lead.window_id = changed_window.map(str::to_owned);
    let author = make_seat("author");
    let successor = make_seat("successor");
    transport.lifecycle.start_with_seating(
        &SeatingCommand { run: &team, command_id: "start-reports", occurred_at: 1, actor: &operator },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'author'\n[[roles]]\nid = 'former'\n",
                ).unwrap(),
                definition_digest: "reports".into(),
                azami_version: "test".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            },
            operator_id: "owner".into(),
            communication_tag: Some("ja-JP".into()),
            source_run: None,
            seats: [&lead, &author].into_iter().map(|binding| SeatingChange::Add {
                role: RoleId(binding.pane_id.clone()),
                member: MemberId(binding.pane_id.clone()),
                binding: binding.clone(),
            }).collect(),
        },
        |_| true,
    ).await.unwrap();
    if let Some(window) = &lead.window_id {
        let seats = transport
            .storage
            .direct_seats_for_team(&team)
            .await
            .unwrap();
        transport
            .storage
            .remember_seating_windows(
                &team,
                &[(
                    MemberId("lead".into()),
                    seats["lead"].3.clone(),
                    window.clone(),
                )],
            )
            .await
            .unwrap();
    }
    let task = TaskId("task:report-task".into());
    transport
        .lifecycle
        .create_task(
            &RunCommand {
                run: &team,
                command_id: "report-task",
                occurred_at: 2,
            },
            &RunPrincipal {
                run: team.clone(),
                member: MemberId("lead".into()),
                role: RoleId("lead".into()),
                binding: lead.clone(),
                placement_event: None,
            },
            Task {
                id: task.clone(),
                member: MemberId("author".into()),
                summary: "Report".into(),
                touching: vec![],
                acceptance: vec!["Write a report".into()],
            },
        )
        .await
        .unwrap();
    let connect = |generation| {
        transport.connections.connect_generation(
            "node",
            generation,
            matches!(case, DirectReportCase::RevokedClaim)
                .then(|| (fixture.origin.clone(), digest("directory-worker"))),
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                azami_protocol::WORKER_DIRECT_RECONCILIATION_CAPABILITY.into(),
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
            ],
        );
        transport.connections.subscribe("node", generation).unwrap()
    };
    let mut subscription = connect("reports");
    let mut snapshot = ObservationSnapshot {
        panes: [&lead, &author, &successor]
            .into_iter()
            .map(|seat| ObservedPane {
                pane_id: seat.pane_id.clone(),
                window_id: seat
                    .window_id
                    .clone()
                    .or_else(|| Some(format!("window-{}", seat.pane_id))),
                session: ObservedSession {
                    agent_runtime_id: ((changed_window.is_some()
                        || matches!(case, DirectReportCase::ClaudeSocketStart | DirectReportCase::UnsentClaim | DirectReportCase::RevokedClaim))
                        && seat.pane_id == "lead")
                        .then(|| "claude-code".into()),
                    session_id: if changed_window.is_some() && seat.pane_id == "lead" {
                        "new-conversation".into()
                    } else {
                        seat.session_id.clone()
                    },
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    fixture
        .rpc("WorkerService/ReportObservations", "directory-worker")
        .body(
            encode_proto(&ReportObservationsRequest {
                sequence: 1,
                connection_generation: "reports".into(),
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    snapshot.clone(),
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

    let body = "Committed without waiting for dispatch.\nReport continuation";
    let command = "blocked-dispatch-report";
    let report_kind = if matches!(case, DirectReportCase::WindowNotice(_)) {
        ReportKind::Result
    } else {
        ReportKind::Progress
    };
    let submit = async |command: &str, body: &str| {
        let intent = Intent::TaskWrite {
            task: Some(&task.0),
            kind: report_kind,
            body: body.as_bytes(),
        };
        let prepared = fixture
            .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
            .body(
                encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: team.0.clone(),
                    pane_id: author.pane_id.clone(),
                    session_id: author.session_id.clone(),
                    target_ids: vec![task.0.clone()],
                    command_id: command.into(),
                    payload_digest: intent.payload_digest().to_vec(),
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
        fixture
            .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
            .header(FORMATION_PREPARATION_HEADER, proof)
            .body(
                encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(Command::WriteTask(Box::new(SubmitReportRequest {
                        command_id: command.into(),
                        assignment_id: task.0.clone(),
                        kind: report_kind.into(),
                        body: body.into(),
                        ..Default::default()
                    }))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
    };
    if let DirectReportCase::WindowNotice(case) = case {
        if let WindowNoticeCase::Corrected(correction) = case {
            let delivery = if correction.report {
                submit(command, body).await.unwrap().error_for_status().unwrap();
                format!("delivery:report:{command}")
            } else {
                window_notice::send_message(fixture, &team, &author, body).await
            };
            window_notice::check_correction(fixture, snapshot, subscription, &delivery, correction)
                .await;
            return;
        }
        let delivery = if case == WindowNoticeCase::MessageRestored {
            window_notice::send_message(fixture, &team, &author, body).await
        } else {
            submit(command, body).await.unwrap().error_for_status().unwrap();
            format!("delivery:report:{command}")
        };
        window_notice::check(fixture, snapshot, subscription, &delivery, body, case).await;
        return;
    }
    if matches!(case, DirectReportCase::BusyReceiver) {
        use futures_util::FutureExt as _;

        submit(command, body).await.unwrap().error_for_status().unwrap();
        let id = format!("delivery:report:{command}");
        let mut references = std::collections::BTreeSet::new();
        for _ in 0..2 {
            let offer = next_for(&mut subscription, &id).await;
            assert!(references.insert(offer.direct_offer_reference.clone()));
            fixture.rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: offer.delivery_id.clone(),
                    connection_generation: "reports".into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                    reason: azami_formation::message::DIRECT_RECEIVER_BUSY.into(),
                    reconciliation_pending: Some(false),
                    ..Default::default()
                }).unwrap())
                .send().await.unwrap().error_for_status().unwrap();
        }
        assert_eq!(
            azami_storage::test_fixtures::fixture_direct_message_notice_count(&transport.storage, &id)
                .await
                .unwrap(),
            0,
            "waiting for a busy recipient is not a failure"
        );

        // The second refusal parks the Report until a heartbeat releases it.
        transport.push_direct_node("node", None).await;
        assert!(subscription.next().now_or_never().is_none());
        transport.maintain_direct_offers("node", "reports").await;
        let resumed = next_for(&mut subscription, &id).await;
        assert!(references.insert(resumed.direct_offer_reference.clone()));
        assert!(resumed.message.body.ends_with(body));
        assert!(!resumed.retransmission);
        return;
    }
    if matches!(case, DirectReportCase::NoticeAfterHistory) {
        use futures_util::FutureExt as _;

        let storage = &transport.storage;
        let outcome = async |offer: &Delivery, outcome: DirectDeliveryOutcome| {
            fixture.rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: offer.delivery_id.clone(),
                    connection_generation: "reports".into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    outcome: outcome.into(),
                    route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
                    reason: if outcome == DirectDeliveryOutcome::InputUnknown {
                        "The Report input could not be confirmed.".into()
                    } else {
                        String::new()
                    },
                    reconciliation_pending: Some(false),
                    ..Default::default()
                }).unwrap()).send().await.unwrap()
        };
        let mut observed = Vec::new();
        for (command, offered, lose_commit_ack) in [
            ("history-offered", true, false),
            ("history-lost-ack", true, true),
            ("history-unoffered", false, false),
        ] {
            let id = format!("delivery:report:{command}");
            let notice_id = format!("non-delivery:{id}");
            submit(command, body).await.unwrap().error_for_status().unwrap();
            let offer = next_for(&mut subscription, &id).await;
            if offered {
                outcome(&offer, DirectDeliveryOutcome::InputUnknown).await.error_for_status().unwrap();
                let notice = next_for(&mut subscription, &notice_id).await;
                assert_eq!(notice.member_id, "author");
                assert_eq!(notice.action.as_known(), Some(DeliveryAction::DirectHandOff));
            } else {
                // Leave the notice durably registered before the dispatcher has offered it.
                let (recorded, pending, _) = storage.record_direct_message_outcome(
                    &id, "node", (offer.window_id.as_deref().unwrap(), None),
                    (&fixture.origin, &digest("directory-worker")),
                    azami_storage::messages::DirectMessageOutcome::InputUnknown("The Report input could not be confirmed."),
                ).await.unwrap();
                assert!(recorded);
                assert_eq!(pending.unwrap().member.0, "author");
            }
            let route = async || azami_storage::test_fixtures::direct_input_evidence(storage, &notice_id)
                .await.unwrap().2;
            assert_eq!(route().await.as_deref(), offered.then_some("direct"));

            if lose_commit_ack {
                storage.lose_next_prepared_commit_acknowledgement();
            }
            // No start Receipt is sent. The history-backed success is the only evidence.
            let response = outcome(&offer, DirectDeliveryOutcome::HandedOff).await;
            transport.push_direct_node("node", Some("author")).await;
            let mut withdrawals = 0;
            while let Some(frame) = subscription.next().now_or_never() {
                let frame = frame.unwrap().unwrap();
                if frame.delivery_id == notice_id {
                    assert_eq!(frame.action.as_known(), Some(DeliveryAction::WithdrawDirect));
                    withdrawals += 1;
                }
            }
            observed.push((command, response.status().is_success(), withdrawals, route().await));
        }
        assert_eq!(observed, [
            ("history-offered", true, 1, Some("direct".into())),
            ("history-lost-ack", true, 1, Some("direct".into())),
            ("history-unoffered", true, 0, Some("suppressed".into())),
        ], "Report history confirmation must withdraw or suppress its failure notice");
        return;
    }

    if matches!(case, DirectReportCase::UnsentClaim | DirectReportCase::RevokedClaim) {
        use azami_formation::message::MessageRoute;
        use azami_storage::messages::MessageScope;
        use futures_util::FutureExt as _;

        let author_member = MemberId("author".into());
        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &team,
            member: &author_member,
            binding: &author,
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let observe = async |generation: &str| {
            fixture.rpc("WorkerService/ReportObservations", "directory-worker")
                .body(encode_proto(&ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(snapshot.clone()))),
                    ..Default::default()
                }).unwrap())
                .send().await.unwrap().error_for_status().unwrap();
        };
        let mut incorrect_reoffers = Vec::new();
        for (kind, recovered, check) in [
            ("report", "report-recovered", "report-check"),
            ("message", "message-recovered", "message-check"),
        ] {
            let dispatch = transport.connections.direct_gate("node").unwrap().1;
            let (pause, claimed) = tokio::sync::oneshot::channel();
            *transport.direct_dispatch.after_direct_claim.lock().unwrap() = Some(pause);
            let id = if kind == "report" {
                submit("unsent-report", body).await.unwrap().error_for_status().unwrap();
                "delivery:report:unsent-report".to_owned()
            } else {
                let prepared = transport.storage.prepare_message(
                    scope, MessageRoute::OwnCoordinator, Sha256::digest(body).into(),
                ).await.unwrap();
                let recorded = transport.storage.submit_direct_message(
                    scope, &prepared.command_id, body.as_bytes(), || Ok(()),
                ).await.unwrap();
                let transport = Arc::clone(transport);
                tokio::spawn(async move { transport.push_direct_to(&prepared.recipient).await });
                format!("delivery:{}", recorded.receipt.id)
            };
            let resume = tokio::time::timeout(Duration::from_secs(3), claimed).await.unwrap().unwrap();
            if matches!(case, DirectReportCase::RevokedClaim) {
                transport.connections.revoke_credential("node", &credential);
            }
            drop(subscription);
            subscription = connect(recovered);
            let replacement_dispatch = transport.connections.direct_gate("node").unwrap().1;
            let (pause_read, reading) = tokio::sync::oneshot::channel();
            *transport.direct_dispatch.before_waiting_direct_read.lock().unwrap() = Some(pause_read);
            observe(recovered).await;
            tokio::time::timeout(Duration::from_secs(3), reading).await.unwrap().unwrap().send(()).unwrap();
            // The replacement's first dispatch can finish while the old claim is paused.
            drop(tokio::time::timeout(Duration::from_secs(3), replacement_dispatch.lock()).await.unwrap());
            let early_offer = next_for(&mut subscription, &id).now_or_never();
            resume.send(()).unwrap();
            drop(dispatch.lock().await);

            let offer = match early_offer {
                Some(offer) => offer,
                None => next_for(&mut subscription, &id).await,
            };
            if offer.retransmission {
                incorrect_reoffers.push(kind);
            }
            assert!(!offer.short_reference.is_empty());
            assert!(offer.message.body.ends_with(body));
            transport.push_direct_node("node", Some("lead")).await;
            assert!(tokio::time::timeout(Duration::from_millis(100), subscription.next()).await.is_err());

            // Losing the outcome after a successful send still requires a read-only reoffer.
            drop(subscription);
            subscription = connect(check);
            fixture.observe_and_wait_for_direct_dispatch(observe(check)).await;
            let reoffer = next_for(&mut subscription, &id).await;
            assert!(reoffer.retransmission, "{kind} may already have been written");
            fixture.rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    connection_generation: check.into(),
                    delivery_id: id,
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                    window_id: reoffer.window_id,
                    direct_offer_reference: reoffer.direct_offer_reference,
                    ..Default::default()
                }).unwrap())
                .send().await.unwrap().error_for_status().unwrap();
        }
        assert!(incorrect_reoffers.is_empty(), "offers for input never sent became read-only: {incorrect_reoffers:?}");
        return;
    }

    if matches!(case, DirectReportCase::NoticeAfterReconnect) {
        let storage = &transport.storage;
        let outcome = async |generation: &str, offer: &Delivery, outcome: DirectDeliveryOutcome| {
            fixture.rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: offer.delivery_id.clone(),
                    connection_generation: generation.into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    outcome: outcome.into(),
                    route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
                    reason: if outcome == DirectDeliveryOutcome::InputUnknown {
                        "Claude may have accepted the Report.".into()
                    } else {
                        String::new()
                    },
                    reconciliation_pending: Some(false),
                    ..Default::default()
                }).unwrap()).send().await.unwrap().error_for_status().unwrap();
        };

        let id = "delivery:report:report-without-receipt";
        submit("report-without-receipt", body).await.unwrap().error_for_status().unwrap();
        let offer = next_for(&mut subscription, id).await;
        outcome("reports", &offer, DirectDeliveryOutcome::InputUnknown).await;
        let notice = next_for(&mut subscription, &format!("non-delivery:{id}")).await;
        assert_eq!(notice.member_id, "author");
        outcome("reports", &notice, DirectDeliveryOutcome::HandedOff).await;
        assert_eq!(azami_storage::test_fixtures::fixture_direct_message_notice_count(storage, id).await.unwrap(), 1);

        let id = "delivery:report:report-with-late-receipt";
        submit("report-with-late-receipt", body).await.unwrap().error_for_status().unwrap();
        let offer = next_for(&mut subscription, id).await;
        outcome("reports", &offer, DirectDeliveryOutcome::InputUnknown).await;
        let notice_id = format!("non-delivery:{id}");
        let notice = next_for(&mut subscription, &notice_id).await;
        assert_eq!(notice.member_id, "author");
        // Receiving the offer proves its claim committed. Hold its outcome while the
        // original Report's start Receipt commits, then replace the subscription.
        let started = fixture.rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
            .body(encode_proto(&RecordDeliveryReceiptRequest {
                command_id: format!("hook-turn-started:{}", offer.short_reference),
                connection_generation: Some("reports".into()),
                receipt: azami_protocol::azami::v1::DeliveryReceipt {
                    delivery_id: offer.short_reference.clone(),
                    stage: azami_protocol::azami::v1::ReceiptStage::TurnStarted.into(),
                    source: azami_protocol::azami::v1::ReceiptSource::AgentHook.into(),
                    ..Default::default()
                }.into(),
                hook_evidence: azami_protocol::azami::v1::DeliveryHookEvidence {
                    session_id: offer.expected_session_id.clone(),
                    token_digest: Sha256::digest(offer.short_reference.as_bytes()).to_vec(),
                    ..Default::default()
                }.into(),
                require_input_admission: true,
                ..Default::default()
            }).unwrap()).send().await.unwrap().error_for_status().unwrap();
        let receipt: azami_protocol::azami::v1::RecordDeliveryReceiptResponse =
            decode_proto(&started.bytes().await.unwrap()).unwrap();
        assert_eq!(receipt.event_id, format!("direct-started:{id}"));
        drop(subscription);
        let mut replacement = connect("author-reconnected");
        fixture.observe_and_wait_for_direct_dispatch(async {
            fixture.rpc("WorkerService/ReportObservations", "directory-worker")
                .body(encode_proto(&ReportObservationsRequest {
                    connection_generation: "author-reconnected".into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(snapshot.clone()))),
                    ..Default::default()
                }).unwrap()).send().await.unwrap().error_for_status().unwrap();
        }).await;
        use futures_util::FutureExt as _;
        let mut reoffered = false;
        while let Some(frame) = replacement.next().now_or_never() {
            let frame = frame.unwrap().unwrap();
            reoffered |= frame.delivery_id == notice_id
                && frame.action.as_known() == Some(DeliveryAction::DirectHandOff);
        }
        let waiting = storage.waiting_direct_messages("node", Some("author")).await.unwrap();
        let still_waiting = waiting.iter().any(|row| row.delivery_id == notice_id);
        let claimable = storage.claim_direct_offer(
            &notice_id, "node", notice.window_id.as_deref().unwrap(), "author",
            &MemberId("author".into()), &notice.short_reference,
        ).await.unwrap().is_some();
        assert_eq!(
            (reoffered, still_waiting, claimable),
            (false, false, false),
            "started Report notice reappeared after reconnect (offer, waiting, claim)",
        );
        // The author has a separate subscription so the recipient can still
        // confirm the Report from history while the author's Worker is away.
        let id = "delivery:report:report-confirmed-by-history";
        submit("report-confirmed-by-history", body).await.unwrap().error_for_status().unwrap();
        let offer = next_for(&mut replacement, id).await;
        let author_node = "report-author-node";
        let author_worker = "report-author-worker";
        let author_seat = SeatBinding {
            node_id: author_node.into(),
            window_id: Some("window-author".into()),
            ..author.clone()
        };
        azami_storage::test_fixtures::seed_enrolled_worker(
            storage, author_node, &fixture.origin, &digest(author_worker),
        ).await.unwrap();
        azami_storage::test_fixtures::place_direct_notice_sender(
            storage, &team.0, "author", &author_seat,
        ).await.unwrap();
        let connect_author = |generation| {
            transport.connections.connect(author_node, generation, WorkerResources::default(), vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ]);
            transport.connections.subscribe(author_node, generation).unwrap()
        };
        let author_stream = connect_author("author-before-history");
        let notice_id = format!("non-delivery:{id}");
        let evidence = async || azami_storage::test_fixtures::direct_input_evidence(storage, &notice_id).await.unwrap();
        // Record the uncertain outcome without dispatching its notification.
        let (recorded, pending, _) = storage.record_direct_message_outcome(
            id, "node", (offer.window_id.as_deref().unwrap(), None),
            (&fixture.origin, &digest("directory-worker")),
            azami_storage::messages::DirectMessageOutcome::InputUnknown("Report pickup has not been confirmed."),
        ).await.unwrap();
        assert!(recorded);
        assert_eq!(pending.unwrap().member.0, "author");
        assert_eq!(evidence().await.2, None, "the author has not been offered the notice");
        drop(author_stream);
        outcome("author-reconnected", &offer, DirectDeliveryOutcome::HandedOff).await;

        let mut author_stream = connect_author("author-after-history");
        fixture.rpc("WorkerService/ReportObservations", author_worker)
            .body(encode_proto(&ReportObservationsRequest {
                connection_generation: "author-after-history".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![snapshot.panes.iter().find(|pane| pane.pane_id == "author").unwrap().clone()],
                    ..Default::default()
                }))),
                ..Default::default()
            }).unwrap()).send().await.unwrap().error_for_status().unwrap();
        transport.push_direct_node(author_node, Some("author")).await;
        assert!(author_stream.next().now_or_never().is_none());
        assert!(storage.waiting_direct_messages(author_node, Some("author")).await.unwrap()
            .iter().all(|row| row.delivery_id != notice_id));
        assert_eq!(
            evidence().await.2.as_deref(), Some("suppressed"),
            "history-confirmed Report must suppress the unoffered notice in the Ledger",
        );
        return;
    }
    if matches!(case, DirectReportCase::ClaudeSocketStart | DirectReportCase::UnsentSocketNotice | DirectReportCase::MissingSocketNoticeWindow) {
        use azami_formation::message::MessageEndpoint;

        let storage = &transport.storage;
        let worker = digest("directory-worker");
        let credential = (fixture.origin.as_str(), &worker);
        let proof = format!("123:456:{}", "a".repeat(64));
        for (command, late_receipt) in [(command, true), ("report-without-start", false)] {
            let id = format!("delivery:report:{command}");
            let notice_id = format!("start-unconfirmed:{id}");
            submit(command, body).await.unwrap().error_for_status().unwrap();
            let offer = next_for(&mut subscription, &id).await;
            assert_eq!(offer.member_id, "lead");
            assert!(offer.message.body.ends_with(body));
            assert!(!offer.retransmission);
            fixture
                .rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    connection_generation: "reports".into(),
                    delivery_id: id.clone(),
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                    route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    socket_process: Some(proof.clone()),
                    reconciliation_pending: Some(false),
                    ..Default::default()
                }).unwrap())
                .send().await.unwrap().error_for_status().unwrap();
            assert_eq!(
                storage.socket_start_page(&Default::default()).await.unwrap(),
                vec![("run:reports".into(), "author".into(), notice_id.clone(), format!("node/{proof}"))],
                "the accepted Report must remain eligible for start confirmation"
            );
            let mut wakes = Vec::new();
            for _ in 0..2 {
                storage.confirm_socket_exit(&id, "node", &proof, credential, |recipient| wakes.push(recipient))
                    .await.unwrap();
            }
            assert_eq!(wakes, [MessageEndpoint { team: team.clone(), member: MemberId("author".into()) }]);
            if late_receipt {
                let started = storage.record_direct_start(
                    &digest(&offer.short_reference), "node", "lead", credential, |_| None,
                ).await.unwrap();
                assert_eq!(started, Some((id.clone(), true)));
            }
            let for_author = storage.waiting_direct_messages("node", Some("author")).await.unwrap();
            assert_eq!(
                for_author.iter().filter(|row| row.delivery_id == notice_id).count(),
                usize::from(!late_receipt)
            );
            assert!(storage.waiting_direct_messages("node", Some("lead"))
                .await.unwrap().iter().all(|row| row.delivery_id != id));
            if matches!(case, DirectReportCase::MissingSocketNoticeWindow) && !late_receipt {
                use std::sync::atomic::Ordering::Relaxed;
                use futures_util::FutureExt as _;

                let observe = |sequence, snapshot| {
                    transport.connections.report_observations("node", ReportObservationsRequest {
                        connection_generation: "reports".into(),
                        sequence,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(snapshot))),
                        ..Default::default()
                    }).unwrap();
                };
                let mut missing = snapshot.clone();
                missing.panes.retain(|pane| pane.pane_id != "author");
                observe(2, missing);
                let counter = &transport.direct_dispatch.missing_window_writes;
                let before = counter.load(Relaxed);
                for _ in 0..9 {
                    transport.push_direct_to(&wakes[0]).await;
                }
                let count = counter.load(Relaxed) - before;
                assert!(subscription.next().now_or_never().is_none());

                observe(3, snapshot.clone());
                transport.push_direct_to(&wakes[0]).await;
                let notice = next_for(&mut subscription, &notice_id).await;
                assert_eq!(notice.member_id, "author");
                assert!(!notice.retransmission);
                assert!(!notice.message.body.contains(body));
                transport.push_direct_to(&wakes[0]).await;
                assert!(subscription.next().now_or_never().is_none());
                assert_eq!(count, 0, "a missing notice window opened empty write transactions");
                return;
            }
            if matches!(case, DirectReportCase::UnsentSocketNotice) && !late_receipt {
                let observe = |generation: &str| {
                    transport.connections.report_observations("node", ReportObservationsRequest {
                        connection_generation: generation.into(),
                        sequence: 1,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(snapshot.clone()))),
                        ..Default::default()
                    }).unwrap();
                };
                let (pause, claimed) = tokio::sync::oneshot::channel();
                *transport.direct_dispatch.after_direct_claim.lock().unwrap() = Some(pause);
                let replace = async {
                    let resume = claimed.await.unwrap();
                    drop(subscription);
                    let replacement = connect("notice-replacement");
                    observe("notice-replacement");
                    resume.send(()).unwrap();
                    replacement
                };
                let (_, replacement) = tokio::time::timeout(Duration::from_secs(3), async {
                    tokio::join!(transport.push_direct_to(&wakes[0]), replace)
                }).await.unwrap();
                subscription = replacement;
                transport.push_direct_to(&wakes[0]).await;
                let notice = next_for(&mut subscription, &notice_id).await;
                assert_eq!(notice.member_id, "author");
                assert_eq!(notice.action.as_known(), Some(DeliveryAction::DirectHandOff),
                    "a notice that never reached the Worker must be offered for input");
                assert!(!notice.retransmission);
                assert!(!notice.message.body.contains(body));

                drop(subscription);
                let mut after_send = connect("notice-after-send");
                observe("notice-after-send");
                transport.push_direct_to(&wakes[0]).await;
                let check = next_for(&mut after_send, &notice_id).await;
                assert!(check.retransmission);
                assert_eq!(check.action.as_known(), Some(DeliveryAction::Reconcile),
                    "disconnecting after enqueue must not offer a second input");
                return;
            }
            if !late_receipt {
                transport.push_direct_to(&wakes[0]).await;
                let notice = next_for(&mut subscription, &notice_id).await;
                assert_eq!(notice.member_id, "author");
                assert!(!notice.message.body.contains(body));
            }
        }
        for (command, refused, started) in [
            ("report-recheck-unconfirmed", false, false),
            ("report-proven-unsent", true, false),
            ("report-recheck-started-before-deadline", false, true),
        ] {
            let id = format!("delivery:report:{command}");
            submit(command, body).await.unwrap().error_for_status().unwrap();
            let offer = next_for(&mut subscription, &id).await;
            assert!(!offer.retransmission);
            let end_offer = async |outcome| {
                fixture
                    .rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                    .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                        connection_generation: "reports".into(),
                        delivery_id: id.clone(),
                        outcome,
                        route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
                        reason: if refused {
                            "The Worker refused the Report before input.".into()
                        } else {
                            "Claude may have accepted the Report.".into()
                        },
                        window_id: offer.window_id.clone(),
                        direct_offer_reference: offer.direct_offer_reference.clone(),
                        reconciliation_pending: Some(false),
                        ..Default::default()
                    }).unwrap())
                    .send().await.unwrap().error_for_status().unwrap();
            };
            if refused {
                end_offer(DirectDeliveryOutcome::NotHandedOff.into()).await;
            }
            // Exercise the durable part of a reoffer without the old subscription's
            // in-memory offer table.
            let window = offer.window_id.as_deref().unwrap();
            let (reference, recheck) = storage.claim_direct_offer(
                &id, "node", window, "lead", &MemberId("lead".into()), &offer.short_reference,
            ).await.unwrap().unwrap();
            assert_eq!(reference, offer.short_reference);
            assert_eq!(recheck, !refused);
            if !refused {
                if started {
                    assert_eq!(
                        storage.record_direct_start(
                            &digest(&reference), "node", "lead", credential, |_| None,
                        ).await.unwrap(),
                        Some((id.clone(), true))
                    );
                }
                for _ in 0..2 {
                    end_offer(DirectDeliveryOutcome::InputUnknown.into()).await;
                }
                assert_eq!(
                    azami_storage::test_fixtures::fixture_direct_message_notice_count(storage, &id)
                        .await.unwrap(),
                    i64::from(!started)
                );
                if !started {
                    let notice = next_for(&mut subscription, &format!("non-delivery:{id}")).await;
                    assert_eq!(notice.member_id, "author");
                    assert!(notice.message.body.contains("Claude may have accepted the Report."));
                }
            }
            let expected = format!("report:{command}");
            assert_eq!(
                storage.read_run_events(&team).await.unwrap().iter().filter(|row| {
                    matches!(&row.entry.event.transition,
                        azami_formation::RunTransition::RecordReport { report, .. }
                        if report.id.0 == expected)
                }).count(),
                1
            );
        }
        return;
    }
    if matches!(case, DirectReportCase::CodexPickup) {
        use azami_protocol::azami::v1::DirectDeliveryRoute;

        for (command, picked_up) in [("report-picked-up", true), ("report-unconfirmed", false)] {
            submit(command, body).await.unwrap().error_for_status().unwrap();
            let id = format!("delivery:report:{command}");
            let offer = next_for(&mut subscription, &id).await;
            assert_eq!(offer.member_id, "lead");
            assert!(offer.message.body.ends_with(body));
            let outcome = async |outcome: DirectDeliveryOutcome, pending: bool| {
                fixture
                    .rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                    .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                        connection_generation: "reports".into(),
                        delivery_id: id.clone(),
                        outcome: outcome.into(),
                        route: DirectDeliveryRoute::CodexQueued.into(),
                        reason: if outcome == DirectDeliveryOutcome::InputUnknown {
                            "Codex queued the delivery but its start is unconfirmed.".into()
                        } else {
                            String::new()
                        },
                        window_id: offer.window_id.clone(),
                        direct_offer_reference: offer.direct_offer_reference.clone(),
                        reconciliation_pending: Some(pending),
                        ..Default::default()
                    }).unwrap())
                    .send().await.unwrap().error_for_status().unwrap();
            };
            let notice_count = async || {
                azami_storage::test_fixtures::fixture_direct_message_notice_count(
                    &transport.storage, &id
                ).await.unwrap()
            };
            outcome(DirectDeliveryOutcome::InputUnknown, true).await;
            assert_eq!(notice_count().await, 0, "queue acceptance published Unknown before pickup");

            // Advance the same offer, as the Worker does after observing the
            // matching input or reaching the end of reconciliation.
            if picked_up {
                outcome(DirectDeliveryOutcome::HandedOff, false).await;
                assert_eq!(notice_count().await, 0, "confirmed pickup produced an Unknown notice");
            } else {
                outcome(DirectDeliveryOutcome::InputUnknown, false).await;
                outcome(DirectDeliveryOutcome::InputUnknown, false).await;
                let notice = next_for(&mut subscription, &format!("non-delivery:{id}")).await;
                assert_eq!(notice.member_id, "author");
                assert_eq!(notice_count().await, 1);
            }
            transport.push_direct_node("node", Some("lead")).await;
            use futures_util::FutureExt as _;
            while let Some(frame) = subscription.next().now_or_never() {
                let frame = frame.unwrap().unwrap();
                assert!(frame.delivery_id != id || frame.message.body.is_empty());
            }
        }
        return;
    }
    if let Some(window) = changed_window {
        let (_, gate) = transport.connections.direct_gate("node").unwrap();
        let dispatch = gate.lock().await;
        submit(command, body)
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let waiting = transport
            .storage
            .waiting_direct_messages("node", Some("lead"))
            .await
            .unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].window_id.as_deref(), Some(window));
        let seat = transport
            .storage
            .direct_seats_for_team(&team)
            .await
            .unwrap();
        assert_eq!(seat["lead"].2.as_deref(), Some(window));
        drop(dispatch);
        transport.push_direct_node("node", Some("lead")).await;
        let notice = next(&mut subscription).await;
        assert_eq!(
            notice.delivery_id,
            format!("non-delivery:delivery:report:{command}")
        );
        assert_eq!(notice.pane_id, "author");
        assert!(notice.message.body.contains("rebind"));

        let message = b"Ordinary Message for the seated Claude conversation";
        let digest: [u8; 32] = Sha256::digest(message).into();
        let intent = Intent::MessageWrite(digest);
        let prepared = fixture
            .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
            .body(
                encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: team.0.clone(),
                    pane_id: author.pane_id.clone(),
                    session_id: author.session_id.clone(),
                    message_write: PrepareTeamMessage {
                        destination: Some(Destination::OwnCoordinator(true)),
                        body_sha256: digest.to_vec(),
                        ..Default::default()
                    }
                    .into(),
                    payload_digest: intent.payload_digest().to_vec(),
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
        let preparation: PrepareFormationEntryResponse =
            decode_proto(&prepared.bytes().await.unwrap()).unwrap();
        fixture
            .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
            .header(FORMATION_PREPARATION_HEADER, proof)
            .body(
                encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(Command::SubmitMessage(Box::new(SubmitTeamMessage {
                        command_id: preparation.message_command_id,
                        body: message.to_vec(),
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

        transport.push_direct_node("node", Some("lead")).await;
        assert!(
            tokio::time::timeout(Duration::from_millis(100), async {
                while let Some(offer) = subscription.next().await {
                    let offer = offer.unwrap();
                    assert_ne!(
                        offer.pane_id, "lead",
                        "body offered for the unseated Claude conversation"
                    );
                }
            })
            .await
            .is_err(),
            "the subscription must remain open"
        );
        let authority = azami_storage::RebindAuthority::Owner("owner");
        let member = MemberId("lead".into());
        let (_, placement) = transport
            .storage
            .read_rebind_placement(&team, &authority, &member)
            .await
            .unwrap();
        transport
            .storage
            .rebind_member_with_delivery(
                azami_storage::MemberRebind {
                    run: &team,
                    member: &member,
                    previous_placement: &placement,
                    destination: &SeatBinding {
                        session_id: "new-conversation".into(),
                        ..lead
                    },
                    binding_revision: "new-conversation",
                    command_id: "rebind-native-report-recipient",
                    occurred_at: 4,
                },
                authority,
                azami_storage::RebindDelivery::Native,
                async |_, _| Ok(((), Ok(Some(window.into())))),
            )
            .await
            .unwrap();
        transport.push_direct_node("node", Some("lead")).await;
        let mut delivered = Vec::new();
        for _ in 0..2 {
            let offer = next(&mut subscription).await;
            assert_eq!(offer.pane_id, "lead");
            assert_eq!(offer.expected_session_id, "new-conversation");
            delivered.push(offer.message.body.clone());
        }
        assert!(delivered.iter().any(|text| text.contains(body)));
        assert!(
            delivered
                .iter()
                .any(|text| text.contains(std::str::from_utf8(message).unwrap()))
        );
        return;
    }
    let (_, gate) = transport.connections.direct_gate("node").unwrap();
    let dispatch = gate.lock().await;

    tokio::time::timeout(Duration::from_secs(2), submit(command, body))
        .await
        .expect("report reply must not wait for the locked dispatcher")
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(
        fixture.active.try_write().is_err(),
        "the Report reply must leave its wake in the existing drain"
    );
    let waiting = transport
        .storage
        .waiting_direct_messages("node", Some("lead"))
        .await
        .unwrap();
    assert_eq!(waiting[0].body, body);

    // Keep the wake blocked and occupy the other delivery slots. A reader can
    // still obtain and spend a proof through the same production router.
    let mut occupied = Vec::new();
    while let Ok(slot) = transport.test_delivery_slot() {
        occupied.push(slot);
    }
    let intent = Intent::TaskRead {
        task: Some(&task.0),
        after: 0,
        page_size: 0,
        latest: false,
    };
    let proof = fixture
        .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
        .body(
            encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: team.0.clone(),
                pane_id: author.pane_id.clone(),
                session_id: author.session_id.clone(),
                target_ids: vec![task.0.clone()],
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .expect("delivery capacity must not block a read proof");
    let response = fixture
        .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
        .header(
            FORMATION_PREPARATION_HEADER,
            proof.headers()[FORMATION_PREPARATION_HEADER].clone(),
        )
        .body(
            encode_proto(&ExecuteFormationEntryRequest {
                command: Some(Command::from(ListAssignmentReportsRequest {
                    run_id: team.0.clone(),
                    assignment_id: task.0.clone(),
                    ..Default::default()
                })),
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
    let Some(azami_protocol::azami::v1::execute_formation_entry_response::Result::TaskReports(
        reports,
    )) = response.result
    else {
        panic!("the prepared read must return reports");
    };
    assert!(
        reports
            .reports
            .iter()
            .any(|report| report.body.as_deref() == Some(body))
    );
    drop(occupied);

    // No worker can receive an offer while the gate is held. Make the
    // previously occupied window a different Role before allowing dispatch.
    let changes = [
        SeatingChange::Reseat {
            source: RoleId("lead".into()),
            destination: RoleId("former".into()),
            member: MemberId("lead".into()),
            binding: lead.clone(),
        },
        SeatingChange::Add {
            role: RoleId("lead".into()),
            member: MemberId("successor".into()),
            binding: successor.clone(),
        },
    ];
    let projection = transport.lifecycle.load_run(&team).await.unwrap().unwrap();
    let revision = projection.seating_revision(&changes);
    transport
        .lifecycle
        .apply_seating_plan(
            &SeatingCommand {
                run: &team,
                command_id: "report-handover",
                occurred_at: 3,
                actor: &operator,
            },
            &revision,
            &changes,
            |_| true,
        )
        .await
        .unwrap();
    drop(dispatch);

    transport.withdraw_moved_direct_offers(&team).await;
    transport.push_direct_node("node", Some("successor")).await;
    let offer = tokio::time::timeout(Duration::from_secs(2), subscription.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(offer.delivery_id, format!("delivery:report:{command}"));
    assert_eq!(offer.pane_id, "successor");
    assert_eq!(offer.member_id, "successor");
    assert!(offer.message.body.contains(body));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), subscription.next())
            .await
            .is_err()
    );

    // This response ends the old attempt and certifies that it never submitted.
    fixture
        .rpc(
            "DirectDeliveryService/ReportDirectDeliveryOutcome",
            "directory-worker",
        )
        .body(
            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                connection_generation: "reports".into(),
                delivery_id: offer.delivery_id.clone(),
                window_id: offer.window_id.clone(),
                direct_offer_reference: offer.direct_offer_reference.clone(),
                outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                reconciliation_pending: Some(false),
                reason: "The window did not accept input.".into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // The recipient reads this offer and accepts its body, but sends no
    // Outcome back. Rebinding must treat the committed claim as unresolved.
    let lost_command = "report-lost-input-outcome";
    let lost_body = "Accepted in the old window before the reply was lost.";
    submit(lost_command, lost_body)
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let lost_id = format!("delivery:report:{lost_command}");
    let lost = next_for(&mut subscription, &lost_id).await;
    assert_eq!(lost.expected_session_id, "successor");
    assert!(lost.message.body.contains(lost_body));

    let authority = azami_storage::RebindAuthority::Owner("owner");
    let member = MemberId("successor".into());
    let (_, placement) = transport
        .storage
        .read_rebind_placement(&team, &authority, &member)
        .await
        .unwrap();
    let next_session = "successor-new-session";
    transport
        .storage
        .rebind_member_with_delivery(
            azami_storage::MemberRebind {
                run: &team,
                member: &member,
                previous_placement: &placement,
                destination: &SeatBinding {
                    session_id: next_session.into(),
                    ..successor
                },
                binding_revision: "new-conversation",
                command_id: "rebind-report-successor",
                occurred_at: 4,
            },
            authority,
            azami_storage::RebindDelivery::Native,
            async |_, _| Ok(((), Ok(Some("window-successor".into())))),
        )
        .await
        .unwrap();
    // A full snapshot must retain the unchanged panes for later Report writes.
    snapshot
        .panes
        .iter_mut()
        .find(|pane| pane.pane_id == "successor")
        .unwrap()
        .session = ObservedSession {
        session_id: next_session.into(),
        ..Default::default()
    }
    .into();
    transport
        .connections
        .report_observations(
            "node",
            ReportObservationsRequest {
                connection_generation: "reports".into(),
                sequence: 2,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    snapshot.clone(),
                ))),
                ..Default::default()
            },
        )
        .unwrap();
    let stale = ReportDirectDeliveryOutcomeRequest {
        connection_generation: "reports".into(),
        delivery_id: offer.delivery_id.clone(),
        window_id: offer.window_id.clone(),
        direct_offer_reference: offer.direct_offer_reference.clone(),
        outcome: DirectDeliveryOutcome::HandedOff.into(),
        ..Default::default()
    };
    let report_stale = async |request: &ReportDirectDeliveryOutcomeRequest| {
        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(encode_proto(request).unwrap())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        assert!(
            transport
                .storage
                .waiting_direct_messages("node", Some("successor"))
                .await
                .unwrap()
                .iter()
                .any(|item| item.delivery_id == offer.delivery_id),
            "the stale outcome settled the delivery after the seat was rebound"
        );
    };
    report_stale(&stale).await;

    transport.push_direct_node("node", Some("successor")).await;
    assert!(
        transport
            .storage
            .claim_direct_offer(
                &lost_id,
                "node",
                "window-successor",
                next_session,
                &member,
                "01234567",
            )
            .await
            .unwrap()
            .is_none(),
        "the new conversation was able to claim a Report with a lost outcome"
    );
    let notices = transport
        .storage
        .waiting_direct_messages("node", Some("author"))
        .await
        .unwrap();
    let lost_notice = notices
        .iter()
        .find(|item| item.delivery_id == format!("non-delivery:{lost_id}"))
        .and_then(|item| item.notice.as_ref())
        .expect("the sender must be told that the Report outcome is unknown");
    assert!(lost_notice.report && lost_notice.input_unknown && !lost_notice.delivered);
    let withdrawn = next_for(&mut subscription, &offer.delivery_id).await;
    assert_eq!(
        withdrawn.action.as_known(),
        Some(DeliveryAction::WithdrawDirect)
    );
    assert_eq!(
        withdrawn.direct_offer_reference,
        offer.direct_offer_reference
    );
    let replacement = next_for(&mut subscription, &offer.delivery_id).await;
    assert_eq!(replacement.window_id, offer.window_id);
    assert_eq!(replacement.expected_session_id, next_session);
    assert_ne!(
        replacement.direct_offer_reference,
        offer.direct_offer_reference
    );

    report_stale(&stale).await;
    report_stale(&ReportDirectDeliveryOutcomeRequest {
        direct_offer_reference: None,
        ..stale
    })
    .await;

    let reason = "Could not confirm delivery. The body may already be in the recipient's window.";
    fixture
        .rpc(
            "DirectDeliveryService/ReportDirectDeliveryOutcome",
            "directory-worker",
        )
        .body(
            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                connection_generation: "reports".into(),
                delivery_id: offer.delivery_id.clone(),
                window_id: Some("window-successor".into()),
                direct_offer_reference: replacement.direct_offer_reference,
                outcome: DirectDeliveryOutcome::InputUnknown.into(),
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
    let waiting = transport
        .storage
        .waiting_direct_messages("node", Some("author"))
        .await
        .unwrap();
    let item = waiting
        .iter()
        .find(|item| item.delivery_id == format!("non-delivery:{}", offer.delivery_id))
        .unwrap();
    let notice = item.notice.as_ref().unwrap();
    assert!(notice.report && notice.input_unknown && !notice.delivered);
    assert_eq!(notice.language.as_deref(), Some("ja-JP"));
    assert_eq!(notice.sender_member, "author");
    assert_eq!(notice.recipient_member, "successor");
    assert_eq!(notice.excerpt, "Committed without waiting for dispatch.");
    assert_eq!(notice.reason, "The window did not accept input.");

    // Reaching the deadline is allowed even while a detached wake owns the
    // read side. The replacement's first observation must find the durable row.
    let dispatch = gate.lock().await;
    let body = "Recovered after the old Server's drain deadline";
    let command = "report-after-drain-deadline";
    let retry = transport.direct_dispatch.seat_retry_gate.lock().await;
    transport
        .direct_dispatch
        .fail_seat
        .store(true, std::sync::atomic::Ordering::Relaxed);
    submit(command, body)
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while transport
            .direct_dispatch
            .pending_recipients
            .lock()
            .unwrap()
            .is_empty()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the first seat lookup must hand off to retry");
    assert!(
        fixture.active.try_write().is_err(),
        "the seat retry must own the drain admission"
    );
    drop(retry);
    let node_retry = transport
        .connections
        .direct_retry("node", "reports")
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while !transport
            .direct_dispatch
            .pending_recipients
            .lock()
            .unwrap()
            .is_empty()
            || !node_retry.lock().unwrap().running
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the failed seat retry must hand off to the live subscription");
    assert!(
        fixture.active.try_write().is_err(),
        "the subscription retry must own the drain admission"
    );
    crate::quiesce_api(
        &fixture.phase,
        &fixture.active,
        tokio::time::Instant::now(),
        std::future::pending(),
        std::future::pending(),
    )
    .await;
    assert!(*fixture.phase.borrow() == crate::ServerPhase::Draining);
    Fixture::stop_http(&mut fixture.server).await;
    drop(subscription);
    drop(dispatch);
    transport
        .direct_dispatch
        .fail_seat
        .store(false, std::sync::atomic::Ordering::Relaxed);

    let replacement = Arc::new(WorkerTransport::new(
        Arc::clone(&transport.storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    replacement.connections.connect(
        "node",
        "replacement",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let mut subscription = replacement
        .connections
        .subscribe("node", "replacement")
        .unwrap();
    let address = fixture.origin.strip_prefix("http://").unwrap();
    let listener = tokio::net::TcpListener::bind(address).await.unwrap();
    let router = replacement.router(false);
    fixture.server = Some(tokio::spawn(async move { axum::serve(listener, router).await.unwrap() }));
    // The origin stays the same for the enrolled credential. The replacement
    // Worker must still open a fresh connection to the new listener.
    fixture.http = Fixture::http_client();
    fixture
        .rpc("WorkerService/ReportObservations", "directory-worker")
        .body(
            encode_proto(&ReportObservationsRequest {
                sequence: 1,
                connection_generation: "replacement".into(),
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    snapshot,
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
    let offered = next_for(&mut subscription, &format!("delivery:report:{command}")).await;
    assert_eq!(offered.pane_id, "successor");
    assert_eq!(offered.expected_session_id, next_session);
    assert!(offered.message.body.ends_with(body));
    }).await;
}

#[tokio::test]
async fn expired_direct_bodies_notify_the_connected_sender_once() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    expiry_notifies_connected_sender(database.url(), None).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_expired_direct_bodies_notify_the_connected_sender_once() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    expiry_notifies_connected_sender(database.url(), None).await;
}

#[tokio::test]
async fn sqlite_message_socket_handoff_start_unconfirmed() {
    for start_first in [true, false] {
        let database = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        expiry_notifies_connected_sender(database.url(), Some(start_first)).await;
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_message_socket_handoff_start_unconfirmed() {
    for start_first in [true, false] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        expiry_notifies_connected_sender(database.url(), Some(start_first)).await;
    }
}

async fn expiry_notifies_connected_sender(url: &str, start_first: Option<bool>) {
    use azami_application::RunCommand;
    use azami_formation::{ReportId, ReportKind, Task, TaskId, message::MessageRoute};
    use azami_storage::messages::MessageScope;
    use futures_util::FutureExt as _;

    Fixture::with_database(url).await.run(async |fixture| {
    let transport = &fixture.transport;
    let storage = &transport.storage;
    let team = RunId("expiry".into());
    let seat = |pane: &str| SeatBinding {
        node_id: "node".into(),
        pane_id: pane.into(),
        session_id: pane.into(),
        window_id: None,
    };
    let lead = seat("lead");
    let author = seat("author");
    let member = MemberId("author".into());
    transport.lifecycle.start_with_seating(
        &SeatingCommand {
            run: &team,
            command_id: "start-expiry",
            occurred_at: 1,
            actor: &SeatingActor::Operator { operator_id: "owner".into() },
        },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'author'\n",
                ).unwrap(),
                definition_digest: "expiry".into(),
                azami_version: "test".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            },
            operator_id: "owner".into(),
            communication_tag: None,
            source_run: None,
            seats: [&lead, &author].into_iter().map(|binding| SeatingChange::Add {
                role: RoleId(binding.pane_id.clone()),
                member: MemberId(binding.pane_id.clone()),
                binding: binding.clone(),
            }).collect(),
        },
        |_| true,
    ).await.unwrap();
    let task = TaskId("task:expiry-task".into());
    let principal = |seat: &SeatBinding| RunPrincipal {
        run: team.clone(),
        member: MemberId(seat.pane_id.clone()),
        role: RoleId(seat.pane_id.clone()),
        binding: seat.clone(),
        placement_event: None,
    };
    transport
        .lifecycle
        .create_task(
            &RunCommand {
                run: &team,
                command_id: "expiry-task",
                occurred_at: 2,
            },
            &principal(&lead),
            Task {
                id: task.clone(),
                member: member.clone(),
                summary: "Report".into(),
                touching: vec![],
                acceptance: vec!["Write a report".into()],
            },
        )
        .await
        .unwrap();
    let generation = "expiry";
    transport.connections.connect(
        "node",
        generation,
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let mut subscription = transport.connections.subscribe("node", generation).unwrap();
    fixture
        .rpc("WorkerService/ReportObservations", "directory-worker")
        .body(
            encode_proto(&ReportObservationsRequest {
                sequence: 1,
                connection_generation: generation.into(),
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: author.pane_id.clone(),
                            window_id: Some("author-window".into()),
                            session: ObservedSession {
                                session_id: author.session_id.clone(),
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

    let now = storage
        .waiting_direct_messages_for_window("node", None, None)
        .await
        .unwrap()
        .as_of_ms;
    let report = transport
        .lifecycle
        .report_with_notification(&RunCommand {
                run: &team,
                command_id: "expiry-report",
                occurred_at: now - 31 * 24 * 60 * 60 * 1_000,
            }, &principal(&author), &task, ReportId("report:expiry-report".into()), ReportKind::Progress, "Report body to erase").await.map(|(result, _)| result)
        .unwrap();
    let scope = MessageScope {
        team: &team,
        member: &member,
        binding: &author,
        credential: (&fixture.origin, &digest("directory-worker")),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let body = b"Message body to erase";
    let prepared = storage
        .prepare_message(
            scope,
            MessageRoute::OwnCoordinator,
            Sha256::digest(body).into(),
        )
        .await
        .unwrap();
    let written = storage
        .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
        .await
        .unwrap();
    let delivery = format!("delivery:{}", written.receipt.id);
    if let Some(start_first) = start_first {
        use azami_storage::messages::{DirectMessageOutcome, DirectWindowKind};
        storage.remember_direct_window("node", "lead", "lead", "lead-window").await.unwrap();
        assert!(storage.claim_direct_offer_with_body(
            &delivery, "node", (Some("lead"), "lead-window", "lead"),
            (&MemberId("lead".into()), DirectWindowKind::Adapter), "start-fixture",
            false,
        ).await.unwrap().is_some());
        let process = format!("41:1:{}", "a".repeat(64));
        let worker = digest("directory-worker");
        let credential = (fixture.origin.as_str(), &worker);
        assert!(storage.record_direct_message_outcome(
            &delivery, "node", ("lead-window", None), credential,
            DirectMessageOutcome::SocketHandoff(&process),
        ).await.unwrap().0);
        let notices = async || {
            storage.waiting_direct_messages("node", Some(&author.pane_id)).await.unwrap()
                .into_iter().filter(|row| row.delivery_id.strip_prefix("start-unconfirmed:") == Some(delivery.as_str())).count()
        };
        assert_eq!(notices().await, 0);
        storage.confirm_socket_exit(&delivery, "node", &process.replace("41:", "42:"), credential, |_| panic!("wrong original process")).await.unwrap();
        assert_eq!(notices().await, 0);
        let started = async || storage.record_direct_start(&digest("start-fixture"), "node", "lead", credential, |_| None).await.unwrap();
        if start_first {
            started().await;
        } else {
            storage.lose_next_prepared_commit_acknowledgement();
            let mut wake = None;
            assert_eq!(storage.confirm_socket_exit(&delivery, "node", &process, credential, |recipient| wake = Some(recipient)).await,
                Err(azami_storage::messages::MessageError::CommitUnknown));
            assert_eq!(wake.unwrap().member, member);
        }
        storage.confirm_socket_exit(&delivery, "node", &process, credential, |_| panic!("already resolved")).await.unwrap();
        assert_eq!(notices().await, usize::from(!start_first));
        assert!(storage.socket_start_page(&Default::default()).await.unwrap().is_empty());
        if !start_first {
            storage.lose_next_prepared_commit_acknowledgement();
            let notice = format!("start-unconfirmed:{delivery}");
            let claim = storage.claim_direct_offer_with_body(
                &notice, "node", (Some("author"), "author-window", "author"),
                (&member, DirectWindowKind::Adapter), "abcdef12",
                false,
            ).await.unwrap().unwrap();
            assert!(!claim.1, "a recovered claim still owes its first offer");
            assert!(!storage.lose_prepared_commit_ack_for_fixture(), "socket notice claim must run the commit recovery");
        }
        started().await;
        assert_eq!(notices().await, 0);
        return;
    }

    azami_storage::test_fixtures::expire_fixture_message(storage, &delivery)
        .await
        .unwrap();

    // Capture both post-commit wakes before running the dispatcher. Its claim
    // writes should not compete with the fixture's second expiry sweep.
    let mut report_senders = Vec::new();
    assert_eq!(
        storage
            .purge_expired_report_bodies_dispatching(|senders| report_senders = senders)
            .await
            .unwrap(),
        1
    );
    let mut message_senders = Vec::new();
    assert_eq!(
        storage
            .sweep_messages_dispatching(|senders| message_senders.extend(senders))
            .await
            .unwrap()
            .1,
        1
    );
    assert_eq!(report_senders.len(), 1);
    assert_eq!(message_senders, report_senders);
    let sender = report_senders.pop().unwrap();
    assert_eq!(sender.member, member);
    transport.wake_direct(sender);
    let mut expected = std::collections::HashSet::from([
        format!("non-delivery:{delivery}"),
        "non-delivery:delivery:report:expiry-report".to_owned(),
    ]);
    for _ in 0..2 {
        let offer = next(&mut subscription).await;
        assert!(
            expected.remove(&offer.delivery_id),
            "unexpected offer {}",
            offer.delivery_id
        );
        assert_eq!(offer.member_id, member.0);
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::DirectHandOff));
        assert!(offer.message.body.contains("expired"));
        assert!(!offer.message.body.contains("body to erase"));
        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: offer.delivery_id,
                    connection_generation: generation.into(),
                    window_id: offer.window_id,
                    direct_offer_reference: offer.direct_offer_reference,
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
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
    assert!(
        storage
            .read_report_bodies(&team, &report.sequences)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        storage
            .purge_expired_report_bodies_dispatching(|s| assert!(s.is_empty()))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        storage
            .sweep_messages_dispatching(|s| assert!(s.is_empty()))
            .await
            .unwrap()
            .1,
        0
    );
    transport.push_direct_node("node", None).await;
    assert!(subscription.next().now_or_never().is_none());
    }).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReturningWindow {
    Unique,
    MixedKeepingWindow,
    MixedReplacingWindow,
    VerifiedReplacement,
    Different,
    ReconnectAfterMissing,
    ReconnectBeforeSend,
}

#[tokio::test]
async fn waiting_message_wakes_when_the_same_window_returns() {
    waiting_message_after_window_return(ReturningWindow::Unique).await;
}

#[tokio::test]
async fn a_verified_window_replacement_keeps_the_stored_claude_binding_for_pending_work() {
    waiting_message_after_window_return(ReturningWindow::VerifiedReplacement).await;
}

#[tokio::test]
async fn waiting_message_does_not_follow_an_unrelated_window() {
    waiting_message_after_window_return(ReturningWindow::Different).await;
}

#[tokio::test]
async fn waiting_message_wakes_on_first_snapshot_after_reconnect() {
    waiting_message_after_window_return(ReturningWindow::ReconnectAfterMissing).await;
}

#[tokio::test]
async fn waiting_message_sent_before_first_snapshot_wakes_without_a_missing_notice() {
    waiting_message_after_window_return(ReturningWindow::ReconnectBeforeSend).await;
}

#[tokio::test]
async fn coordinator_message_uses_only_the_seated_window_in_a_mixed_snapshot() {
    waiting_message_after_window_return(ReturningWindow::MixedKeepingWindow).await;
}

#[tokio::test]
async fn coordinator_message_waits_for_explicit_rebind_in_a_mixed_snapshot() {
    waiting_message_after_window_return(ReturningWindow::MixedReplacingWindow).await;
}

async fn waiting_message_after_window_return(returning: ReturningWindow) {
    use azami_formation::{DeliveryId, RunEvent, Task, TaskId, message::MessageRoute};
    use azami_storage::messages::{MessageNotice, MessageOutcome, MessageScope};
    use futures_util::FutureExt as _;

    Fixture::sqlite(async |fixture| {
        let transport = &fixture.transport;
        let storage = &transport.storage;
        let target = "run:recipient";
        let stored_session = r#"["herdr:claude","claude","recipient"]"#;
        let replacement_session = r#"["herdr:claude","claude","replacement"]"#;
        let original_window = "recipient-window";
        let replacement_window = "replacement-window";
        fixture.seed("a", "owner").await;
        fixture
            .seed_at_session(target, "owner", stored_session)
            .await;
        let connect = |generation| {
            transport.connections.connect(
                "node",
                generation,
                WorkerResources::default(),
                vec![
                    WORKER_OBSERVATIONS_CAPABILITY.into(),
                    WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                    WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                ],
            );
            transport.connections.subscribe("node", generation).unwrap()
        };
        let mut generation = "generation";
        let mut deliveries = connect(generation);

        let report = async |generation: &str, sequence, report| {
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
        let pane = |id: &str, session: &str, window: &str| ObservedPane {
            pane_id: id.into(),
            window_id: Some(window.into()),
            session: ObservedSession {
                session_id: session.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let snapshot = |mut recipient: Vec<ObservedPane>| {
            recipient.push(pane("a", "a", "sender-window"));
            report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                panes: recipient,
                ..Default::default()
            }))
        };
        let original = || pane(target, stored_session, original_window);
        report(generation, 1, snapshot(vec![original()])).await;
        let recipient_team = RunId(target.into());
        let recipient = MemberId("leader".into());
        let recipient_binding = SeatBinding {
            node_id: "node".into(),
            pane_id: target.into(),
            session_id: stored_session.into(),
            window_id: None,
        };
        let check_task = matches!(
            returning,
            ReturningWindow::Unique | ReturningWindow::VerifiedReplacement
        );
        let task = TaskId("task:waiting-task".into());
        if check_task {
            storage
                .append_task_fenced_delivery_ordered(
                    &azami_storage::NewLedgerEvent {
                        event_id: "waiting-task".into(),
                        occurred_at: super::now_ms().unwrap(),
                        command_id: Some("waiting-task".into()),
                        source_at: None,
                        actor: azami_storage::LedgerActor {
                            member: Some(recipient.clone()),
                            role: Some(RoleId("lead".into())),
                            session_id: Some(stored_session.into()),
                            ..Default::default()
                        },
                        node_id: Some("node".into()),
                        causation_id: None,
                        event: RunEvent {
                            run: recipient_team.clone(),
                            transition: RunTransition::IssueTask {
                                by: recipient.clone(),
                                task: Task {
                                    id: task.clone(),
                                    member: recipient.clone(),
                                    summary: "Resume pending work".into(),
                                    touching: vec![],
                                    acceptance: vec!["Keep the original assignee".into()],
                                },
                            },
                        },
                    },
                    &recipient_binding,
                    azami_storage::TaskOfferChecks::default(),
                    |_, _| Ok((generation.into(), true)),
                )
                .await
                .unwrap();
        }
        match returning {
            ReturningWindow::ReconnectBeforeSend => {
                generation = "replacement";
                deliveries = connect(generation);
            }
            ReturningWindow::MixedKeepingWindow => {
                report(
                    generation,
                    2,
                    snapshot(vec![
                        original(),
                        pane("tty:recipient", stored_session, "tty:recipient"),
                    ]),
                )
                .await;
            }
            ReturningWindow::MixedReplacingWindow => {
                report(
                    generation,
                    2,
                    snapshot(vec![
                        pane(target, replacement_session, replacement_window),
                        pane("tty:recipient", replacement_session, "tty:recipient"),
                    ]),
                )
                .await;
            }
            _ => report(generation, 2, snapshot(vec![])).await,
        }

        let team = RunId("a".into());
        let member = MemberId("leader".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "a".into(),
            session_id: "a".into(),
            window_id: None,
        };
        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &team,
            member: &member,
            binding: &binding,
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let body = b"A waiting Message";
        let prepared = storage
            .prepare_message(
                scope,
                MessageRoute::TeamCoordinator(RunId(target.into())),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let written = storage
            .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
            .await
            .unwrap();
        let delivery = format!("delivery:{}", written.receipt.id);
        transport.push_direct_to(&prepared.recipient).await;
        let lookup = async || {
            let MessageOutcome::Recorded(message) = storage
                .lookup_message(scope, &prepared.command_id)
                .await
                .unwrap()
            else {
                panic!("the original Message must still exist");
            };
            message.notice
        };
        let sent = storage.sent_messages(scope, true).await.unwrap();
        assert_eq!(sent.messages.len(), 1);
        let missing = Some("The recipient's seated window is no longer available.");
        if returning == ReturningWindow::ReconnectBeforeSend {
            assert_ne!(sent.messages[0].reason.as_deref(), missing);
            assert!(deliveries.next().now_or_never().is_none());
        } else if returning == ReturningWindow::MixedKeepingWindow {
            assert_ne!(sent.messages[0].reason.as_deref(), missing);
        } else {
            assert_eq!(sent.messages[0].reason.as_deref(), missing);
            let notice = next(&mut deliveries).await;
            assert_eq!(notice.delivery_id, format!("non-delivery:{delivery}"));
        }

        let mut expected_window = original_window;
        let mut expected_session = stored_session;
        match returning {
            ReturningWindow::MixedKeepingWindow => {}
            ReturningWindow::Unique => report(generation, 3, snapshot(vec![original()])).await,
            ReturningWindow::MixedReplacingWindow => {
                assert!(deliveries.next().now_or_never().is_none());
                expected_window = replacement_window;
                expected_session = replacement_session;
                transport
                    .execute_rebind(
                        azami_protocol::azami::v1::RebindMember {
                            team_id: recipient_team.0.clone(),
                            member_id: recipient.0.clone(),
                            target: target.into(),
                            command_id: "replace-window".into(),
                            ..Default::default()
                        },
                        azami_storage::RebindAuthority::Owner("owner"),
                    )
                    .await
                    .unwrap();
            }
            ReturningWindow::VerifiedReplacement => {
                use azami_storage::{MemberRebind, RebindAuthority, RebindDelivery};

                expected_window = replacement_window;
                let authority = RebindAuthority::Owner("owner");
                let (_, placement) = storage
                    .read_rebind_placement(&recipient_team, &authority, &recipient)
                    .await
                    .unwrap();
                // Supply the window proof at the writer's existing confirmation
                // seam. A different unverified window still follows the case below.
                let destination = SeatBinding {
                    window_id: Some(expected_window.into()),
                    ..recipient_binding.clone()
                };
                let rebound = storage
                    .rebind_member_with_delivery(
                        MemberRebind {
                            run: &recipient_team,
                            member: &recipient,
                            previous_placement: &placement,
                            destination: &destination,
                            binding_revision: "verified-window-revision",
                            command_id: "replace-window",
                            occurred_at: super::now_ms().unwrap(),
                        },
                        authority,
                        RebindDelivery::Native,
                        async |_, _| Ok(((), Ok(Some(expected_window.into())))),
                    )
                    .await
                    .unwrap();
                let [(continued_task, continued_delivery)] = rebound.continued.as_slice() else {
                    panic!("expected one pending Task to continue");
                };
                assert_eq!(continued_task, &task);
                assert_eq!(
                    rebound
                        .projection
                        .delivery_binding(continued_delivery)
                        .unwrap()
                        .1
                        .session_id,
                    stored_session
                );
                report(
                    generation,
                    3,
                    snapshot(vec![pane(target, stored_session, expected_window)]),
                )
                .await;
            }
            ReturningWindow::ReconnectAfterMissing => {
                generation = "replacement";
                deliveries = connect(generation);
                report(generation, 1, snapshot(vec![original()])).await;
            }
            ReturningWindow::ReconnectBeforeSend => {
                report(generation, 1, snapshot(vec![original()])).await;
            }
            ReturningWindow::Different => {
                report(
                    generation,
                    3,
                    snapshot(vec![pane(
                        target,
                        "unrelated-conversation",
                        "different-window",
                    )]),
                )
                .await;
                assert!(
                    deliveries.next().now_or_never().is_none(),
                    "reusing the pane does not authorize delivery"
                );
                assert!(matches!(
                    lookup().await,
                    MessageNotice::Direct {
                        stage: "waiting",
                        ..
                    }
                ));
                return;
            }
        }

        let offered = next_for(&mut deliveries, &delivery).await;
        assert_eq!(offered.pane_id, target);
        assert_eq!(offered.window_id.as_deref(), Some(expected_window));
        assert_eq!(offered.expected_session_id, expected_session);
        if check_task {
            let (run, _) = storage
                .read_rebind_placement(
                    &recipient_team,
                    &azami_storage::RebindAuthority::Owner("owner"),
                    &recipient,
                )
                .await
                .unwrap();
            assert_eq!(
                run.seat_binding(&recipient).unwrap().session_id,
                stored_session
            );
            assert_eq!(run.open_tasks_for(&recipient), [&task]);
            if returning == ReturningWindow::Unique {
                let task_delivery = DeliveryId("delivery:waiting-task".into());
                assert_eq!(
                    run.fenced_delivery_generation(&task_delivery),
                    Some(generation)
                );
                assert_eq!(
                    run.delivery_binding(&task_delivery).unwrap().1.session_id,
                    stored_session
                );
            }
        }
        assert_eq!(
            offered.action.as_known(),
            Some(DeliveryAction::DirectHandOff)
        );
        // The window is back, so the sender no longer reads that it is missing.
        let sending = storage.sent_messages(scope, true).await.unwrap();
        assert_eq!(sending.messages[0].stage, "unknown");
        assert_eq!(sending.messages[0].reason, None);
        assert!(!offered.retransmission);
        assert_eq!(offered.message.body.as_bytes(), body);
        assert!(deliveries.next().now_or_never().is_none());
        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: delivery,
                    connection_generation: generation.into(),
                    window_id: offered.window_id.clone(),
                    direct_offer_reference: offered.direct_offer_reference.clone(),
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                    route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        assert!(matches!(
            lookup().await,
            MessageNotice::Direct {
                stage: "handed_off",
                ..
            }
        ));
    })
    .await;
}

#[tokio::test]
async fn committed_closure_replies_do_not_wait_for_an_unrelated_gate() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    verify_committed_closure_replies(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_committed_closure_replies_do_not_wait_for_an_unrelated_gate() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    verify_committed_closure_replies(database.url()).await;
}

async fn verify_committed_closure_replies(url: &str) {
    use azami_protocol::azami::v1::{
        ApplySeatingPlanRequest, EndRunRequest, SeatVacate, SeatingChange as WireSeatingChange,
    };
    Fixture::with_renderers(url, None, Some(|_, _| Some("Advance".into())))
        .await
        .run(async |fixture| {
            let transport = &fixture.transport;
            let team = RunId("run:closure-gate".into());
            let actor = SeatingActor::Operator {
                operator_id: "operator".into(),
            };
            let start = transport.lifecycle.start_with_seating(
                &SeatingCommand { run: &team, command_id: "gate-seed", occurred_at: 1, actor: &actor },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n",
                        ).unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "test".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: ["lead", "review"].into_iter().map(|role| SeatingChange::Add {
                        role: RoleId(role.into()),
                        member: MemberId(role.into()),
                        binding: SeatBinding {
                            node_id: "node".into(),
                            pane_id: role.into(),
                            session_id: role.into(),
                            window_id: None,
                        },
                    }).collect(),
                },
                |_| true,
            ).await.unwrap();

            transport.connections.connect(
                "unrelated-node",
                "unrelated-generation",
                WorkerResources::default(),
                vec![WORKER_DIRECT_DELIVERY_CAPABILITY.into()],
            );
            let _subscribed = transport.connections.subscribe("unrelated-node", "unrelated-generation").unwrap();
            let (_, gate) = transport.connections.direct_gate("unrelated-node").unwrap();
            transport.connections.connect(
                "node", "gate-generation", WorkerResources::default(),
                vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
            );
            observe_closure_window(fixture, "lead", "gate-generation").await;
            assert!(start.projection.seat_binding(&MemberId("review".into())).unwrap().node_id != "unrelated-node");
            let change = SeatingChange::Vacate {
                role: RoleId("review".into()),
                member: MemberId("review".into()),
            };
            let revision = crate::run_commands::seating_revision_token(
                &start.projection.seating_revision(&[change]),
            );
            let selection = br#"[2,[],["review"],[]]"#.to_vec();
            let remove = ApplySeatingPlanRequest {
                run_id: team.0.clone(),
                command_id: "gate-remove".into(),
                seating_plan_revision: revision,
                seating_intent: Some(selection.clone()),
                changes: vec![WireSeatingChange {
                    action: SeatVacate {
                        role_id: "review".into(),
                        member_id: "review".into(),
                        ..Default::default()
                    }.into(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            let close = EndRunRequest {
                run_id: team.0.clone(),
                command_id: "gate-close".into(),
                closure_notice_language: Some("en".into()),
                ..Default::default()
            };
            for (id, ended) in [("gate-remove", false), ("gate-close", true)] {
                let held = gate.lock().await;
                let request = || async {
                    let (intent, command) = if ended {
                        (Intent::TeamClose, close.clone().into())
                    } else {
                        (Intent::MemberSeating(&selection), remove.clone().into())
                    };
                    let reply = super::window_seating::write_for_window(
                        fixture, &team, ("lead", "lead"), intent, None, id, command,
                    ).await;
                    assert!(reply.status().is_success(), "{id}: {} {:?}", reply.status(), reply.text().await);
                };
                let committed = async {
                    tokio::time::timeout(Duration::from_secs(1), async {
                        loop {
                            let run = transport.lifecycle.load_run(&team).await.unwrap().unwrap();
                            if run.seat_binding(&MemberId("review".into())).is_none() && run.is_ended() == ended {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                    }).await.expect("the Ledger must commit while the unrelated gate is held");
                };
                let (response, ()) = tokio::join!(tokio::time::timeout(Duration::from_secs(2), request()), committed);
                response.unwrap_or_else(|error| panic!("{id}: {error}"));
                let committed_rows = transport.storage.read_run_events(&team).await.unwrap();
                drop(held);
                request().await;
                assert_eq!(transport.storage.read_run_events(&team).await.unwrap(), committed_rows);
            }
        })
        .await;
}

#[tokio::test]
async fn an_unavailable_agent_is_reoffered_once_after_reobservation() {
    use azami_formation::message::MessageRoute;
    use azami_protocol::azami::v1::DirectDeliveryRoute;
    use azami_storage::messages::MessageScope;
    use futures_util::FutureExt as _;
    use sha2::Digest as _;

    for recovery in ["unchanged", "before-refusal", "after-refusal", "parked"] {
        Fixture::sqlite(async |fixture| {
            let team = RunId("a".into());
            let target = RunId("run:receiver".into());
            for id in [&team.0, &target.0] {
                fixture.seed(id, "owner").await;
            }
            let transport = &fixture.transport;
            let storage = &transport.storage;
            let generation = "receiver-generation";
            transport.connections.connect(
                "node",
                generation,
                WorkerResources::default(),
                vec![
                    WORKER_OBSERVATIONS_CAPABILITY.into(),
                    WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                    azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY.into(),
                ],
            );
            let mut stream = transport.connections.subscribe("node", generation).unwrap();
            let pane = |id: &str, window: &str| ObservedPane {
                pane_id: id.into(),
                window_id: Some(window.into()),
                session: ObservedSession {
                    session_id: id.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            let observe = async |sequence, ready| {
                let mut panes = vec![pane(&team.0, "sender-window")];
                if ready {
                    panes.push(pane(&target.0, "receiver-window"));
                }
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
            observe(1, true).await;
            let credential = digest("directory-worker");
            let scope = MessageScope {
                team: &team,
                member: &MemberId("leader".into()),
                binding: &SeatBinding {
                    node_id: "node".into(),
                    pane_id: team.0.clone(),
                    session_id: team.0.clone(),
                    window_id: None,
                },
                credential: (&fixture.origin, &credential),
                confirm_live: &|_| Ok(()),
                commit_gate: None,
            };
            let body = b"Submit the body after the window returns";
            let prepared = storage
                .prepare_message(
                    scope,
                    MessageRoute::TeamCoordinator(target.clone()),
                    Sha256::digest(body).into(),
                )
                .await
                .unwrap();
            let recorded = storage
                .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
                .await
                .unwrap();
            let delivery_id = format!("delivery:{}", recorded.receipt.id);
            transport.push_direct_to(&prepared.recipient).await;
            let original = next_for(&mut stream, &delivery_id).await;
            let sender_row = async || {
                storage
                    .sent_messages(scope, false)
                    .await
                    .unwrap()
                    .messages
                    .into_iter()
                    .find(|row| row.message_id == recorded.receipt.id)
                    .unwrap()
            };
            let report = async |offer: &Delivery, outcome: DirectDeliveryOutcome, reason: &str| {
                fixture
                    .rpc(
                        "DirectDeliveryService/ReportDirectDeliveryOutcome",
                        "directory-worker",
                    )
                    .body(
                        encode_proto(&ReportDirectDeliveryOutcomeRequest {
                            connection_generation: generation.into(),
                            delivery_id: offer.delivery_id.clone(),
                            window_id: offer.window_id.clone(),
                            direct_offer_reference: offer.direct_offer_reference.clone(),
                            route: DirectDeliveryRoute::Unspecified.into(),
                            outcome: outcome.into(),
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
            if recovery == "before-refusal" {
                observe(2, false).await;
                observe(3, true).await;
                while let Some(Some(Ok(offer))) = stream.next().now_or_never() {
                    assert_ne!(
                        offer.delivery_id, delivery_id,
                        "input is not yet known to be absent"
                    );
                }
            }
            report(
                &original,
                DirectDeliveryOutcome::NotHandedOff,
                azami_formation::message::DIRECT_AGENT_UNAVAILABLE,
            )
            .await;
            if recovery == "unchanged" {
                // A separate dispatch must not spend the short retry before
                // the recipient has had time to restore the same window.
                transport.push_direct_to(&prepared.recipient).await;
                while let Some(Some(Ok(offer))) = stream.next().now_or_never() {
                    assert_ne!(offer.delivery_id, delivery_id);
                }
            }
            if recovery != "before-refusal" {
                assert_eq!(
                    azami_storage::test_fixtures::fixture_direct_message_notice_count(
                        storage,
                        &delivery_id
                    )
                    .await
                    .unwrap(),
                    0
                );
                if matches!(recovery, "unchanged" | "parked") {
                    observe(2, true).await;
                } else {
                    observe(2, false).await;
                    observe(3, true).await;
                }
            }
            let replacement = next_for(&mut stream, &delivery_id).await;
            assert!(!replacement.retransmission);
            assert_ne!(
                replacement.direct_offer_reference,
                original.direct_offer_reference
            );
            assert_eq!(replacement.expected_session_id, target.0);
            assert_eq!(replacement.message.body.as_bytes(), body);
            if recovery == "parked" {
                // The second offer is on the stream, but the fixture has not
                // released its definitive pre-input outcome.
                let row = sender_row().await;
                assert_eq!(row.stage, "unknown");
                assert_eq!(row.reason, None);
                report(
                    &replacement,
                    DirectDeliveryOutcome::NotHandedOff,
                    azami_formation::message::DIRECT_AGENT_UNAVAILABLE,
                )
                .await;
                let row = sender_row().await;
                assert_eq!(row.stage, "waiting");
                assert_eq!(
                    row.reason.as_deref(),
                    Some(azami_formation::message::DIRECT_AGENT_UNAVAILABLE)
                );
                transport.maintain_direct_offers("node", generation).await;
                let still_unavailable = next_for(&mut stream, &delivery_id).await;
                assert!(!still_unavailable.retransmission);
                report(
                    &still_unavailable,
                    DirectDeliveryOutcome::NotHandedOff,
                    azami_formation::message::DIRECT_AGENT_UNAVAILABLE,
                )
                .await;
                transport.maintain_direct_offers("node", generation).await;
                let resumed = next_for(&mut stream, &delivery_id).await;
                assert!(!resumed.retransmission);
                assert_ne!(
                    resumed.direct_offer_reference,
                    still_unavailable.direct_offer_reference
                );
                assert_eq!(resumed.expected_session_id, target.0);
                assert_eq!(resumed.message.body.as_bytes(), body);
                report(&resumed, DirectDeliveryOutcome::HandedOff, "").await;
                transport.maintain_direct_offers("node", generation).await;
            } else {
                report(&replacement, DirectDeliveryOutcome::HandedOff, "").await;
            }
            observe(4, true).await;
            transport.push_direct_to(&prepared.recipient).await;
            while let Some(Some(Ok(offer))) = stream.next().now_or_never() {
                assert_ne!(
                    offer.delivery_id, delivery_id,
                    "the body must be offered only once after recovery"
                );
            }
        })
        .await;
    }
}

#[tokio::test]
async fn committed_seating_cleanup_respects_the_placement_after_restart() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    verify_committed_seating_cleanup(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_committed_seating_cleanup_respects_the_placement_after_restart() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    verify_committed_seating_cleanup(database.url()).await;
}

async fn verify_committed_seating_cleanup(url: &str) {
    use azami_formation::message::MessageRoute;
    use azami_protocol::azami::v1::{DirectDeliveryRoute, EndRunRequest};
    use azami_storage::messages::{MessageNotice, MessageOutcome, MessageScope};
    use sha2::Digest as _;

    let team = RunId("run:cleanup-placement".into());
    let lead = MemberId("leader".into());
    let original = MemberId("reviewer".into());
    let replacement = original.clone();
    let lead_role = RoleId("lead".into());
    let review = RoleId("review".into());
    let binding = |pane: &str| SeatBinding {
        node_id: "node".into(),
        pane_id: pane.into(),
        session_id: pane.into(),
        window_id: None,
    };
    let mut pending_at_restart = String::new();
    Fixture::with_notice_renderer(url, Some(|_, _, _, _, _| None)).await.run(async |fixture| {
        let transport = &fixture.transport;
        let storage = &transport.storage;
        let actor = SeatingActor::Operator { operator_id: "operator".into() };
        let start = transport.lifecycle.start_with_seating(
            &SeatingCommand { run: &team, command_id: "cleanup-seed", occurred_at: 1, actor: &actor },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n[[roles]]\nid = 'backup'\n",
                    ).unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "test".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: [
                    SeatingChange::Add { role: lead_role.clone(), member: lead.clone(), binding: binding("lead") },
                    SeatingChange::Add { role: review.clone(), member: original.clone(), binding: binding("review") },
                ].to_vec(),
            },
            |_| true,
        ).await.unwrap();
        let remember_window = async |member: &MemberId| {
            let seats = storage.direct_seats_for_team(&team).await.unwrap();
            let placement = seats[&member.0].3.clone();
            storage.remember_seating_windows(
                &team,
                &[(member.clone(), placement.clone(), "same-window".into())],
            ).await.unwrap();
            placement
        };
        let first_placement = remember_window(&original).await;
        let sender_binding = binding("lead");
        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &team, member: &lead, binding: &sender_binding,
            credential: (&fixture.origin, &credential), confirm_live: &|_| Ok(()), commit_gate: None,
        };
        let send = async |member: &MemberId| {
            let body = b"A Message for a seating cleanup test";
            let pending = storage.prepare_message(scope, MessageRoute::OwnMember(member.clone()), Sha256::digest(body).into()).await.unwrap();
            let recorded = storage.submit_direct_message(scope, &pending.command_id, body, || Ok(())).await.unwrap();
            format!("delivery:{}", recorded.receipt.id)
        };
        let claim = async |id: &str, member: &MemberId| {
            storage.claim_direct_offer(id, "node", "same-window", "review", member, "fixture-ref")
                .await.unwrap()
        };

        transport.connections.connect(
            "node", "cleanup-generation", WorkerResources::default(),
            vec![
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY.into(),
            ],
        );
        let mut stream = transport.connections.subscribe("node", "cleanup-generation").unwrap();
        let (_, gate) = transport.connections.direct_gate("node").unwrap();
        let issue = |id: &str, placement: String, member: &MemberId| {
            transport.connections.send_direct("node", "cleanup-generation", placement, Delivery {
                delivery_id: id.into(),
                action: DeliveryAction::DirectHandOff.into(),
                run_id: team.0.clone(),
                member_id: member.0.clone(),
                pane_id: "review".into(),
                window_id: Some("same-window".into()),
                expected_session_id: "review".into(),
                ..Default::default()
            }, None);
        };
        let old = send(&original).await;
        let closing_notice = "delivery:message:team-close-notice:cleanup-test";
        assert!(claim(&old, &original).await.is_some());
        issue(closing_notice, first_placement.clone(), &original);
        assert_eq!(next(&mut stream).await.delivery_id, closing_notice);
        issue(&old, first_placement, &original);
        let old_offer = next(&mut stream).await;
        assert_eq!(old_offer.delivery_id, old);

        let held = gate.lock().await;
        let backup = RoleId("backup".into());
        let reseat = [SeatingChange::Reseat {
            source: review.clone(), destination: backup.clone(),
            member: original.clone(), binding: binding("review"),
        }];
        let moved = transport.lifecycle.apply_seating_plan(
            &SeatingCommand { run: &team, command_id: "cleanup-away", occurred_at: 2, actor: &actor },
            &start.projection.seating_revision(&reseat), &reseat, |_| true,
        ).await.unwrap();

        let reseat = [SeatingChange::Reseat {
            source: backup, destination: review.clone(),
            member: replacement.clone(), binding: binding("review"),
        }];
        let returned = transport.lifecycle.apply_seating_plan(
            &SeatingCommand { run: &team, command_id: "cleanup-return", occurred_at: 3, actor: &actor },
            &moved.projection.seating_revision(&reseat), &reseat, |_| true,
        ).await.unwrap();
        transport.wake_committed_seating(returned.sequences.first());
        let new_placement = remember_window(&replacement).await;
        let fresh = send(&replacement).await;
        assert!(claim(&fresh, &replacement).await.is_some());
        // Model a newer offer already registered on this subscription before
        // the old cleanup acquires its gate.
        issue(&fresh, new_placement, &replacement);
        let unavailable_offer = next(&mut stream).await;
        assert_eq!(unavailable_offer.delivery_id, fresh);
        let observe_review = |generation: &str| {
            transport.connections.report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "review".into(),
                                window_id: Some("same-window".into()),
                                session: ObservedSession {
                                    session_id: "review".into(),
                                    ..Default::default()
                                }.into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            ).unwrap();
        };
        observe_review("cleanup-generation");
        let waiting = send(&replacement).await;
        let (notice_reached, notice_wait) = tokio::sync::oneshot::channel();
        *transport.direct_dispatch.before_pending_window_notice.lock().unwrap() = Some(notice_reached);
        transport.direct_dispatch.fail_pending_window_notice.store(true, std::sync::atomic::Ordering::Relaxed);
        drop(held);
        let withdrawal = next(&mut stream).await;
        assert_eq!(withdrawal.action.as_known(), Some(DeliveryAction::WithdrawDirect));
        assert_eq!(withdrawal.delivery_id, old);
        let delivery = tokio::time::timeout(Duration::from_secs(3), stream.next())
            .await.expect("ordinary Message must be offered despite the failed window notice")
            .unwrap().unwrap();
        assert_eq!(delivery.action.as_known(), Some(DeliveryAction::DirectHandOff));
        assert_eq!(delivery.delivery_id, waiting);
        let release_notice = tokio::time::timeout(Duration::from_secs(3), notice_wait)
            .await.expect("window notice must still be attempted").unwrap();
        let after_dispatch = tokio::time::timeout(Duration::from_secs(1), gate.lock())
            .await.expect("window notices must not hold the dispatch gate");
        drop(after_dispatch);
        release_notice.resume.send(()).unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(50), stream.next()).await.is_err());

        fixture.rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
            .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                delivery_id: fresh.clone(),
                connection_generation: "cleanup-generation".into(),
                outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                reason: azami_formation::message::DIRECT_AGENT_UNAVAILABLE.into(),
                window_id: unavailable_offer.window_id,
                direct_offer_reference: unavailable_offer.direct_offer_reference,
                ..Default::default()
            }).unwrap())
            .send().await.unwrap().error_for_status().unwrap();
        assert_eq!(
            azami_storage::test_fixtures::direct_input_evidence(storage, &fresh).await.unwrap().0,
            2,
            "the original offer ended before input",
        );
        pending_at_restart = send(&replacement).await;
        let removed = [SeatingChange::Vacate {
            role: review.clone(),
            member: replacement.clone(),
        }];
        transport.lifecycle.apply_seating_plan(
            &SeatingCommand { run: &team, command_id: "cleanup-remove-recipient", occurred_at: 4, actor: &actor },
            &returned.projection.seating_revision(&removed), &removed, |_| true,
        ).await.unwrap();
        assert_eq!(
            azami_storage::test_fixtures::direct_input_evidence(storage, &pending_at_restart).await.unwrap(),
            (2, true, Some("retired".into())),
            "member delete retires a Message that never had an offer",
        );
        assert_eq!(
            azami_storage::test_fixtures::direct_input_evidence(storage, &fresh).await.unwrap(),
            (2, true, Some("retired".into())),
            "the unavailable agent's offer cannot be reissued after deletion",
        );
        assert_eq!(
            azami_storage::test_fixtures::direct_input_evidence(storage, &waiting).await.unwrap(),
            (1, true, Some("direct".into())),
            "an offered Message with unresolved input must await its outcome",
        );
        let id = old.strip_prefix("delivery:").unwrap();
        let command = id.strip_prefix("message:").unwrap();
        let stage = async || {
            let sent = storage.sent_messages(scope, false).await.unwrap();
            sent.messages.into_iter().find(|row| row.message_id == id).unwrap().stage
        };
        assert_eq!(stage().await, "unknown");
        let refusal = async |reference| {
            fixture.rpc("DirectDeliveryService/ReportDirectDeliveryOutcome", "directory-worker")
                .body(encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    delivery_id: old.clone(),
                    connection_generation: "cleanup-generation".into(),
                    outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                    route: DirectDeliveryRoute::SessionSocket.into(),
                    reason: "Stopped before input".into(),
                    window_id: old_offer.window_id.clone(),
                    direct_offer_reference: reference,
                    reconciliation_pending: Some(false),
                    ..Default::default()
                }).unwrap())
                .send().await.unwrap().error_for_status().unwrap();
        };
        refusal(Some("a different offer".into())).await;
        assert_eq!(stage().await, "unknown");
        refusal(old_offer.direct_offer_reference.clone()).await;
        refusal(old_offer.direct_offer_reference.clone()).await;
        assert_eq!(stage().await, "not_delivered");
        let MessageOutcome::Recorded(recorded) = storage.lookup_message(scope, command).await.unwrap() else {
            panic!("the original Message must remain available");
        };
        assert!(matches!(recorded.notice, MessageNotice::Direct { stage: "not_delivered", .. }));
        assert!(claim(&old, &replacement).await.is_none(), "the retired Message cannot be offered again");

        let lead_placement = remember_window(&lead).await;
        let held_at_close = send(&lead).await;
        assert!(storage.claim_direct_offer(
            &held_at_close, "node", "same-window", "lead", &lead, "held-before-close",
        ).await.unwrap().is_some());
        assert!(storage.record_direct_message_outcome(
            &held_at_close,
            "node",
            ("same-window", Some(&lead_placement)),
            (&fixture.origin, &credential),
            azami_storage::messages::DirectMessageOutcome::BeforeInput(Some(
                azami_formation::message::DIRECT_AGENT_UNAVAILABLE,
            )),
        ).await.unwrap().0);
        assert_eq!(
            azami_storage::test_fixtures::direct_input_evidence(storage, &held_at_close).await.unwrap().0,
            2,
            "the same-Team Message was offered and definitively unsubmitted before close",
        );

        fixture.seed("run:cleanup-sender", "operator").await;
        let other_team = RunId("run:cleanup-sender".into());
        let other_sender = SeatBinding { pane_id: other_team.0.clone(), session_id: other_team.0.clone(), ..sender_binding.clone() };
        let other_scope = MessageScope {
            team: &other_team,
            binding: &other_sender,
            ..scope
        };
        let body = b"A Message waiting for the Team that is about to close";
        let pending = storage.prepare_message(other_scope, MessageRoute::TeamCoordinator(team.clone()), Sha256::digest(body).into()).await.unwrap();
        let closed = storage.submit_direct_message(other_scope, &pending.command_id, body, || Ok(())).await.unwrap();
        let closed_delivery = format!("delivery:{}", closed.receipt.id);
        let held = gate.lock().await;
        let cleanup_projection = transport.lifecycle.load_run(&team).await.unwrap().unwrap();
        let cleanup_role = cleanup_projection.start_facts().definition.coordinator.clone();
        let cleanup_lead = cleanup_projection.occupant(&cleanup_role).unwrap().clone();
        let cleanup_coordinator = RunPrincipal {
            run: team.clone(),
            member: cleanup_lead.clone(),
            role: cleanup_role,
            binding: cleanup_projection.seat_binding(&cleanup_lead).unwrap().clone(),
            placement_event: None,
        };
        crate::run_commands::end_run_with_authority(
            &transport.lifecycle,
            &cleanup_coordinator,
            EndRunRequest {
                run_id: team.0.clone(),
                command_id: "cleanup-end".into(),
                ..Default::default()
            },
            None,
            Some(transport),
        ).await.unwrap();
        assert_eq!(
            azami_storage::test_fixtures::direct_input_evidence(storage, &closed_delivery).await.unwrap(),
            (2, true, Some("retired".into())),
            "team close retires a Message that never had an offer",
        );
        assert_eq!(
            azami_storage::test_fixtures::direct_input_evidence(storage, &held_at_close).await.unwrap(),
            (2, true, Some("retired".into())),
            "team close retires a definitively unsubmitted same-Team Message",
        );
        assert_eq!(
            azami_storage::test_fixtures::fixture_direct_message_notice_count(storage, &held_at_close)
                .await.unwrap(),
            0,
            "the closed Team has no sender to notify",
        );
        assert!(claim(&pending_at_restart, &replacement).await.is_none());
        drop(stream);
        transport.connections.connect(
            "node", "replacement-generation", WorkerResources::default(),
            vec![WORKER_DIRECT_DELIVERY_CAPABILITY.into(), WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let mut replacement_stream = transport.connections.subscribe("node", "replacement-generation").unwrap();
        observe_review("replacement-generation");
        drop(held);
        transport.push_direct_node("node", None).await;
        assert!(tokio::time::timeout(Duration::from_millis(250), replacement_stream.next()).await.is_err());
        Fixture::stop_http(&mut fixture.server).await;
    }).await;

    Fixture::start(url, None, None, false)
        .await
        .run(async |fixture| {
            let storage = &fixture.transport.storage;
            assert!(
                fixture
                    .transport
                    .lifecycle
                    .load_run(&team)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_ended()
            );
            assert!(
                storage
                    .waiting_direct_messages("node", Some("review"))
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert!(
                storage
                    .claim_direct_offer(
                        &pending_at_restart,
                        "node",
                        "same-window",
                        "review",
                        &replacement,
                        "fixture-ref",
                    )
                    .await
                    .unwrap()
                    .is_none()
            );
            let connections = &fixture.transport.connections;
            connections.connect(
                "node",
                "restarted",
                WorkerResources::default(),
                vec![
                    WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                    WORKER_OBSERVATIONS_CAPABILITY.into(),
                ],
            );
            let mut stream = connections.subscribe("node", "restarted").unwrap();
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "restarted".into(),
                        sequence: 1,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: vec![ObservedPane {
                                    pane_id: "review".into(),
                                    window_id: Some("same-window".into()),
                                    session: ObservedSession {
                                        session_id: "review".into(),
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
            fixture.transport.push_direct_node("node", None).await;
            assert!(
                tokio::time::timeout(Duration::from_millis(50), stream.next())
                    .await
                    .is_err()
            );
        })
        .await;
}

#[tokio::test]
async fn heartbeat_reoffers_the_message_backlog_in_ledger_order() {
    assert_eq!(
        recover_message_backlog(BacklogRetry::Heartbeat).await,
        (
            vec![],
            vec!["Older Message".to_owned(), "Newer Message".to_owned()]
        ),
    );
}

#[tokio::test]
async fn a_new_message_does_not_overtake_the_initial_agent_retry() {
    assert_eq!(
        recover_message_backlog(BacklogRetry::Initial).await,
        (
            vec![],
            vec!["Older Message".to_owned(), "Newer Message".to_owned()]
        ),
    );
}

#[tokio::test]
async fn a_new_message_does_not_overtake_the_second_agent_refusal() {
    assert_eq!(
        recover_message_backlog(BacklogRetry::SecondRefusal).await,
        (
            vec![],
            vec!["Older Message".to_owned(), "Newer Message".to_owned()]
        ),
    );
}

#[tokio::test]
async fn a_new_task_does_not_overtake_the_second_agent_refusal() {
    assert_task_waits_behind_message(false).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_a_new_task_does_not_overtake_the_second_agent_refusal() {
    assert_task_waits_behind_message(true).await;
}

async fn assert_task_waits_behind_message(postgres: bool) {
    for reason in [
        azami_formation::message::DIRECT_AGENT_UNAVAILABLE,
        azami_formation::message::DIRECT_RECEIVER_BUSY,
    ] {
        assert_eq!(
            recover_message_backlog_on(BacklogRetry::SecondRefusalThenTask(reason), postgres)
                .await
                .0,
            Vec::<String>::new(),
            "a Task must wait behind the Message that holds its window: {reason}",
        );
    }
}

#[tokio::test]
async fn direct_stream_rechecks_a_held_message_at_the_remaining_deadline() {
    assert_eq!(
        recover_message_backlog(BacklogRetry::Deadline).await,
        (
            vec![],
            vec!["Older Message".to_owned(), "Newer Message".to_owned()]
        ),
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BacklogRetry {
    Heartbeat,
    Initial,
    SecondRefusal,
    SecondRefusalThenTask(&'static str),
    Deadline,
}

async fn recover_message_backlog(mode: BacklogRetry) -> (Vec<String>, Vec<String>) {
    recover_message_backlog_on(mode, false).await
}

async fn recover_message_backlog_on(
    mode: BacklogRetry,
    postgres: bool,
) -> (Vec<String>, Vec<String>) {
    use azami_formation::message::MessageRoute;
    use azami_storage::messages::MessageScope;
    use futures_util::FutureExt as _;

    let mut observed = (Vec::new(), Vec::new());
    let check = async |fixture: &mut Fixture| {
        let sender = RunId("run:backlog-sender".into());
        let receiver = RunId("run:backlog-receiver".into());
        for team in [&sender, &receiver] {
            fixture.seed(&team.0, "owner").await;
        }

        let transport = &fixture.transport;
        let storage = &transport.storage;
        let generation = "backlog-generation";
        let mut capabilities = vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY.into(),
        ];
        if matches!(mode, BacklogRetry::SecondRefusalThenTask(_)) {
            capabilities.extend([
                azami_protocol::WORKER_DELIVERY_INPUT_CAPABILITY.into(),
                azami_protocol::WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                azami_protocol::WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
                azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY.into(),
                azami_protocol::WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
            ]);
        }
        transport
            .connections
            .connect("node", generation, WorkerResources::default(), capabilities);
        let mut stream = transport.connections.subscribe("node", generation).unwrap();
        observe_closure_window(fixture, &receiver.0, generation).await;

        // Drive each dispatch explicitly. Refusals and the heartbeat still
        // use the normal state transitions, without racing the retry timer.
        let retry = transport
            .connections
            .direct_retry("node", generation)
            .unwrap();
        retry.lock().unwrap().running = mode != BacklogRetry::Deadline;

        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &sender,
            member: &MemberId("leader".into()),
            binding: &SeatBinding {
                node_id: "node".into(),
                pane_id: sender.0.clone(),
                session_id: sender.0.clone(),
                window_id: None,
            },
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let send = async |body: &str, dispatch: bool| {
            let prepared = storage
                .prepare_message(
                    scope,
                    MessageRoute::TeamCoordinator(receiver.clone()),
                    Sha256::digest(body).into(),
                )
                .await
                .unwrap();
            let recorded = storage
                .submit_direct_message(scope, &prepared.command_id, body.as_bytes(), || Ok(()))
                .await
                .unwrap();
            if dispatch {
                transport.push_direct_to(&prepared.recipient).await;
            }
            format!("delivery:{}", recorded.receipt.id)
        };
        let reason = match mode {
            BacklogRetry::SecondRefusalThenTask(reason) => reason,
            _ => azami_formation::message::DIRECT_AGENT_UNAVAILABLE,
        };
        let refuse = async |offer: &Delivery| {
            fixture
                .rpc(
                    "DirectDeliveryService/ReportDirectDeliveryOutcome",
                    "directory-worker",
                )
                .body(
                    encode_proto(&ReportDirectDeliveryOutcomeRequest {
                        connection_generation: generation.into(),
                        delivery_id: offer.delivery_id.clone(),
                        window_id: offer.window_id.clone(),
                        direct_offer_reference: offer.direct_offer_reference.clone(),
                        outcome: DirectDeliveryOutcome::NotHandedOff.into(),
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
        let freeze_retry_clock = async |id: &str, elapsed| {
            let rows = storage
                .waiting_direct_messages_for_window("node", None, None)
                .await
                .unwrap();
            let outcome_ms = rows
                .ready
                .iter()
                .find(|row| row.delivery_id == id)
                .unwrap()
                .agent_unavailable_ms
                .unwrap();
            *transport
                .direct_dispatch
                .agent_retry_as_of_ms
                .lock()
                .unwrap() = Some(outcome_ms + elapsed);
        };
        let drain = |stream: &mut ServiceStream<Delivery>| {
            let mut bodies = Vec::new();
            while let Some(Some(Ok(offer))) = stream.next().now_or_never() {
                assert!(!offer.retransmission);
                bodies.push(offer.message.body.clone());
            }
            bodies
        };

        let older = send("Older Message", true).await;
        let older_first = next_for(&mut stream, &older).await;
        if mode == BacklogRetry::Deadline {
            let next_scan = || {
                let (pause, reached) = tokio::sync::oneshot::channel();
                *transport
                    .direct_dispatch
                    .before_waiting_direct_read
                    .lock()
                    .unwrap() = Some(pause);
                async move {
                    tokio::time::timeout(Duration::from_secs(2), reached)
                        .await
                        .unwrap()
                        .unwrap()
                }
            };
            let first = next_scan();
            refuse(&older_first).await;
            let newer = send("Newer Message", false).await;
            let first = first.await;
            freeze_retry_clock(&older, 200).await;
            let second = next_scan();
            let before = tokio::time::Instant::now();
            first.send(()).unwrap();
            let second = second.await;
            let elapsed = before.elapsed();
            freeze_retry_clock(&older, 250).await;
            second.send(()).unwrap();
            assert!(
                elapsed >= Duration::from_millis(50) && elapsed < Duration::from_millis(250),
                "50 ms of the short hold remained, but the stream waited {elapsed:?}"
            );
            for delivery in [&older, &newer] {
                let offer = next(&mut stream).await;
                assert_eq!(&offer.delivery_id, delivery);
                observed.1.push(offer.message.body.clone());
            }
            return;
        }
        if mode == BacklogRetry::Heartbeat {
            let newer = send("Newer Message", true).await;
            let newer_first = next_for(&mut stream, &newer).await;
            refuse(&older_first).await;
            refuse(&newer_first).await;
            freeze_retry_clock(&newer, 250).await;
            transport.push_direct_node("node", None).await;
            let older_second = next_for(&mut stream, &older).await;
            let newer_second = next_for(&mut stream, &newer).await;

            refuse(&newer_second).await;
            azami_storage::test_fixtures::age_fixture_direct_outcome(storage, &newer)
                .await
                .unwrap();
            refuse(&older_second).await;
            freeze_retry_clock(&older, 200).await;
            transport.maintain_direct_offers("node", generation).await;
        } else {
            refuse(&older_first).await;
            if matches!(
                mode,
                BacklogRetry::SecondRefusal | BacklogRetry::SecondRefusalThenTask(_)
            ) {
                freeze_retry_clock(&older, 250).await;
                transport.push_direct_node("node", None).await;
                refuse(&next_for(&mut stream, &older).await).await;
            }
            if matches!(mode, BacklogRetry::SecondRefusalThenTask(_)) {
                use azami_protocol::azami::v1::CreateAssignmentRequest;

                // Hold for the test independently of HTTP or database scheduling.
                azami_storage::test_fixtures::hold_fixture_direct_outcome(storage, &older)
                    .await
                    .unwrap();
                let assignment = CreateAssignmentRequest {
                    command_id: "task-after-message-refusal".into(),
                    run_id: receiver.0.clone(),
                    member_id: "leader".into(),
                    summary: "New Task".into(),
                    acceptance_criteria: vec!["Wait for the older Message".into()],
                    ..Default::default()
                };
                let response = super::window_seating::write_for_window(
                    fixture,
                    &receiver,
                    (&receiver.0, &receiver.0),
                    Intent::TaskCreate {
                        recipient: &assignment.member_id,
                        summary: &assignment.summary,
                        editable_paths: &assignment.editable_paths,
                        acceptance: &assignment.acceptance_criteria,
                    },
                    Some(&assignment.member_id),
                    &assignment.command_id,
                    assignment.clone().into(),
                )
                .await
                .error_for_status()
                .unwrap();
                let response: ExecuteFormationEntryResponse =
                    decode_proto(&response.bytes().await.unwrap()).unwrap();
                let Some(execute_formation_entry_response::Result::CreatedTask(task)) =
                    response.result
                else {
                    panic!("expected recorded Task");
                };
                assert_eq!(
                    task.delivery_deferral_reason.as_known(),
                    Some(DeliveryDeferralReason::WorkerAtCapacity)
                );
                observed.0 = drain(&mut stream);
                let mut recovery = transport.connections.step_deferred_recovery(
                    Arc::clone(&transport.storage),
                    Arc::clone(&transport.lifecycle),
                    generation,
                );
                assert!(
                    recovery().await.unwrap().is_none(),
                    "a recovery check must also wait"
                );
                azami_storage::test_fixtures::age_fixture_direct_outcome(storage, &older)
                    .await
                    .unwrap();
                freeze_retry_clock(&older, 250).await;
                transport.maintain_direct_offers("node", generation).await;
                transport.push_direct_node("node", None).await;
                let retried = next_for(&mut stream, &older).await;
                assert_eq!(retried.message.body, "Older Message");

                // Recovery resumes its bounded scan at the last inspected cursor.
                let check = match recovery().await.unwrap() {
                    Some(check) => check,
                    None => recovery()
                        .await
                        .unwrap()
                        .expect("Task wakes after the hold"),
                };
                assert_eq!(check.delivery_id, "delivery:task-after-message-refusal");
                assert_eq!(check.action.as_known(), Some(DeliveryAction::CheckRecovery));
                transport
                    .connections
                    .complete_recovery_check(
                        storage,
                        "node",
                        (generation, &check.recovery_check_id, &check.delivery_id),
                        azami_formation::DeliveryRecoveryOutcome::Ready,
                        (&fixture.origin, &credential),
                    )
                    .await
                    .unwrap();
                let task = recovery()
                    .await
                    .unwrap()
                    .expect("Task is offered after readiness");
                assert_eq!(task.action.as_known(), Some(DeliveryAction::HandOff));
                assert_eq!(task.message.body, "New Task");
                return;
            }
            freeze_retry_clock(&older, 0).await;
            send("Newer Message", true).await;
            observed.0 = drain(&mut stream);
            freeze_retry_clock(&older, 250).await;
            if mode == BacklogRetry::SecondRefusal {
                transport.maintain_direct_offers("node", generation).await;
            }
        }
        transport.push_direct_node("node", None).await;
        observed.1 = drain(&mut stream);
    };
    if postgres {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        Fixture::with_database(database.url())
            .await
            .run(check)
            .await;
    } else {
        Fixture::sqlite(check).await;
    }
    observed
}

#[tokio::test]
async fn sqlite_message_write_replies_with_the_destination_gate_held() {
    Fixture::sqlite(message_write_with_held_dispatch).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_message_write_replies_with_the_destination_gate_held() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(message_write_with_held_dispatch)
        .await;
}

#[tokio::test]
async fn sqlite_message_write_replies_with_an_offline_destination() {
    Fixture::sqlite(message_write_without_a_live_destination).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_message_write_replies_with_an_offline_destination() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(message_write_without_a_live_destination)
        .await;
}

#[tokio::test]
async fn heartbeat_without_delivery_polling_keeps_unstarted_work_waiting() {
    use azami_protocol::azami::v1::{
        CreateAssignmentRequest, TaskCreateDeliveryStatus, TeamMessageRequest,
        WorkerHeartbeatRequest, team_message_request::Action,
    };
    use azami_storage::messages::{MessageNotice, MessageOutcome, MessageScope};
    use azami_storage::test_fixtures::{
        direct_delivery_row_counts, fixture_direct_message_notice_count,
    };

    // Shorten only the Worker lease so clock advances do not expire the
    // independent Ledger reader lease used by the fixture's HTTP router.
    Fixture::sqlite_with_worker_lease(Duration::from_secs(2), async |fixture| {
        // Keep the subscription connected without polling any of its offers.
        let _offers = message_reply_nodes_with_capabilities(
            fixture,
            true,
            &[
                azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES.as_slice(),
                &[azami_protocol::WORKER_DIRECT_RECONCILIATION_CAPABILITY],
            ]
            .concat(),
        )
        .await;
        let transport = &fixture.transport;
        let storage = &transport.storage;
        let receiver = RunId(MESSAGE_REPLY_RECIPIENT.into());
        let (message, request) = prepare_message_write(fixture, "Waiting for input").await;
        let receipt = recorded_message_reply(request.send().await.unwrap()).await;
        assert_eq!(receipt.delivery_stage.as_deref(), Some("waiting"));
        let delivery = format!("delivery:{}", receipt.message_id);

        let task = CreateAssignmentRequest {
            command_id: "unpolled-task".into(),
            run_id: receiver.0.clone(),
            member_id: "leader".into(),
            summary: "Waiting for the worker".into(),
            acceptance_criteria: vec!["Record progress".into()],
            ..Default::default()
        };
        let task_delivery = DeliveryId(format!("delivery:{}", task.command_id));
        let coordinator = MemberId("leader".into());
        let run = transport
            .lifecycle
            .load_run(&receiver)
            .await
            .unwrap()
            .unwrap();
        let created = crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            &transport.connections,
            RunPrincipal {
                run: receiver.clone(),
                role: RoleId("lead".into()),
                binding: run.seat_binding(&coordinator).unwrap().clone(),
                member: coordinator,
                placement_event: None,
            },
            task,
            None,
            Some(transport),
        )
        .await
        .unwrap()
        .body;
        assert_eq!(
            created.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Queued)
        );

        let credential = digest("directory-worker");
        let sender = RunId(MESSAGE_REPLY_SENDER.into());
        let author = MemberId("leader".into());
        let message_stage = async || {
            let run = transport
                .lifecycle
                .load_run(&sender)
                .await
                .unwrap()
                .unwrap();
            let source = MessageScope {
                team: &sender,
                member: &author,
                binding: run.seat_binding(&author).unwrap(),
                credential: (&fixture.origin, &credential),
                confirm_live: &|_| Ok(()),
                commit_gate: None,
            };
            let MessageOutcome::Recorded(entry) =
                storage.lookup_message(source, &message).await.unwrap()
            else {
                panic!("the original Message must remain visible");
            };
            let MessageNotice::Direct { stage, .. } = entry.notice else {
                panic!("the Message uses direct delivery");
            };
            (stage, entry.notice)
        };
        let task_outcome = async || {
            let run = transport
                .lifecycle
                .load_run(&receiver)
                .await
                .unwrap()
                .unwrap();
            (
                run.delivery_receipts(&task_delivery).len(),
                run.has_unresolved_delivery_input(&task_delivery),
                run.delivery_is_pending(&task_delivery),
                run.delivery_deferral_reason(&task_delivery),
            )
        };
        let lease = transport.connections.lease_timeout;
        let before = direct_delivery_row_counts(storage).await.unwrap().0;
        let original_task = task_outcome().await;
        assert_eq!(original_task, (0, false, true, None));

        // Advance two lease periods with only the heartbeat renewed. Keep
        // the real HTTP and SQLite operations outside the paused clock.
        for _ in 0..4 {
            tokio::time::pause();
            tokio::time::advance(lease / 2).await;
            tokio::time::resume();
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
        let last_heartbeat = Instant::now();
        let mut expiry = crate::workers::InputExpirySweep::default();
        expiry.sweep(transport, last_heartbeat).await;
        transport.sweep_disconnected_messages(last_heartbeat).await;
        let lookup = TeamMessageRequest {
            action: Some(Action::Lookup(Box::new(LookupTeamMessage {
                command_id: message.clone(),
                ..Default::default()
            }))),
            ..Default::default()
        };
        let (proof, _) = prepare_message_reply(fixture, Intent::MessageRead(&lookup), None).await;
        let live = recorded_message_reply(
            execute_message_reply(fixture, proof, Command::ReadMessage(Box::new(lookup)))
                .send()
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(live.delivery_stage.as_deref(), Some("waiting"));
        assert_eq!(task_outcome().await, original_task);
        assert_eq!(direct_delivery_row_counts(storage).await.unwrap().0, before);

        // Stop heartbeats as the Worker now does after a prolonged stall.
        tokio::time::pause();
        tokio::time::advance(lease).await;
        let expired_at = Instant::now();
        tokio::time::resume();
        for _ in 0..2 {
            expiry.sweep(transport, expired_at).await;
            transport.sweep_disconnected_messages(expired_at).await;
            assert_eq!(
                fixture_direct_message_notice_count(storage, &delivery)
                    .await
                    .unwrap(),
                1
            );
        }
        let (stage, notice) = message_stage().await;
        assert_eq!(stage, "unknown", "{notice:?}");
        assert_eq!(task_outcome().await, original_task);
        assert_eq!(
            direct_delivery_row_counts(storage).await.unwrap().0,
            before + 1
        );
    })
    .await;
}

const MESSAGE_REPLY_SENDER: &str = "run:sender";
const MESSAGE_REPLY_RECIPIENT: &str = "run:recipient";
const MESSAGE_REPLY_BUDGET: Duration = Duration::from_secs(10);

async fn message_reply_nodes(fixture: &Fixture, online: bool) -> ServiceStream<Delivery> {
    message_reply_nodes_with_capabilities(fixture, online, &[]).await
}

async fn message_reply_nodes_with_capabilities(
    fixture: &Fixture,
    online: bool,
    additional: &[&str],
) -> ServiceStream<Delivery> {
    fixture.seed(MESSAGE_REPLY_SENDER, "owner").await;
    let node = if online { "node" } else { "offline-node" };
    if !online {
        azami_storage::test_fixtures::seed_enrolled_worker(
            &fixture.transport.storage,
            node,
            &fixture.origin,
            &digest("offline-worker"),
        )
        .await
        .unwrap();
    }
    fixture
        .seed_team(
            MESSAGE_REPLY_RECIPIENT,
            "owner",
            MESSAGE_REPLY_RECIPIENT,
            node,
            Some("recipient-window"),
            None,
        )
        .await;
    let connections = &fixture.transport.connections;
    connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ]
        .into_iter()
        .chain(additional.iter().map(|capability| (*capability).into()))
        .collect(),
    );
    let offers = connections.subscribe("node", "generation").unwrap();
    let panes = [
        (MESSAGE_REPLY_SENDER, "sender-window"),
        (MESSAGE_REPLY_RECIPIENT, "recipient-window"),
    ]
    .into_iter()
    .take(if online { 2 } else { 1 })
    .map(|(pane, window)| ObservedPane {
        pane_id: pane.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: pane.into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    })
    .collect();
    connections
        .report_observations(
            "node",
            ReportObservationsRequest {
                connection_generation: "generation".into(),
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
    offers
}

async fn prepare_message_reply(
    fixture: &Fixture,
    intent: Intent<'_>,
    message_write: Option<PrepareTeamMessage>,
) -> (axum::http::HeaderValue, PrepareFormationEntryResponse) {
    let prepared = fixture
        .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
        .body(
            encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: MESSAGE_REPLY_SENDER.into(),
                pane_id: MESSAGE_REPLY_SENDER.into(),
                session_id: MESSAGE_REPLY_SENDER.into(),
                message_write: message_write.into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    if !prepared.status().is_success() {
        panic!(
            "Message preparation failed: {}",
            prepared.text().await.unwrap()
        );
    }
    let proof = prepared.headers()[FORMATION_PREPARATION_HEADER].clone();
    let preparation = decode_proto(&prepared.bytes().await.unwrap()).unwrap();
    (proof, preparation)
}

fn execute_message_reply(
    fixture: &Fixture,
    proof: axum::http::HeaderValue,
    command: Command,
) -> reqwest::RequestBuilder {
    fixture
        .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
        .timeout(MESSAGE_REPLY_BUDGET + Duration::from_secs(1))
        .header(FORMATION_PREPARATION_HEADER, proof)
        .body(
            encode_proto(&ExecuteFormationEntryRequest {
                command: Some(command),
                ..Default::default()
            })
            .unwrap(),
        )
}

async fn prepare_message_write(fixture: &Fixture, body: &str) -> (String, reqwest::RequestBuilder) {
    let body_sha256: [u8; 32] = Sha256::digest(body.as_bytes()).into();
    let (proof, preparation) = prepare_message_reply(
        fixture,
        Intent::MessageWrite(body_sha256),
        Some(PrepareTeamMessage {
            destination: Some(Destination::CoordinatorTeamId(
                MESSAGE_REPLY_RECIPIENT.into(),
            )),
            body_sha256: body_sha256.to_vec(),
            ..Default::default()
        }),
    )
    .await;
    let id = preparation.message_command_id;
    let request = execute_message_reply(
        fixture,
        proof,
        Command::SubmitMessage(Box::new(SubmitTeamMessage {
            command_id: id.clone(),
            body: body.as_bytes().to_vec(),
            ..Default::default()
        })),
    );
    (id, request)
}

async fn recorded_message_reply(
    response: reqwest::Response,
) -> azami_protocol::azami::v1::TeamMessageReceipt {
    use azami_protocol::azami::v1::execute_formation_entry_response::Result::Message;
    use azami_protocol::azami::v1::team_message_response::Result::Recorded;

    let response = response.error_for_status().unwrap();
    let response: ExecuteFormationEntryResponse =
        decode_proto(&response.bytes().await.unwrap()).unwrap();
    let Some(Message(message)) = response.result else {
        panic!("expected a Message reply");
    };
    let Some(Recorded(receipt)) = message.result else {
        panic!("expected the original recorded Message receipt");
    };
    *receipt
}

async fn lookup_message_reply(
    fixture: &Fixture,
    id: &str,
) -> azami_protocol::azami::v1::TeamMessageReceipt {
    use azami_protocol::azami::v1::{TeamMessageRequest, team_message_request::Action};

    let request = TeamMessageRequest {
        action: Some(Action::Lookup(Box::new(LookupTeamMessage {
            command_id: id.into(),
            ..Default::default()
        }))),
        ..Default::default()
    };
    let (proof, _) = prepare_message_reply(fixture, Intent::MessageRead(&request), None).await;
    recorded_message_reply(
        execute_message_reply(fixture, proof, Command::ReadMessage(Box::new(request)))
            .send()
            .await
            .unwrap(),
    )
    .await
}

async fn confirm_message_handoff(fixture: &Fixture, offer: Delivery) {
    fixture
        .rpc(
            "DirectDeliveryService/ReportDirectDeliveryOutcome",
            "directory-worker",
        )
        .body(
            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                delivery_id: offer.delivery_id,
                connection_generation: "generation".into(),
                window_id: offer.window_id,
                direct_offer_reference: offer.direct_offer_reference,
                outcome: DirectDeliveryOutcome::HandedOff.into(),
                route: azami_protocol::azami::v1::DirectDeliveryRoute::SessionSocket.into(),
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

async fn message_write_without_a_live_destination(fixture: &mut Fixture) {
    let _offers = message_reply_nodes(fixture, false).await;
    azami_storage::test_fixtures::place_direct_notice_sender(
        &fixture.transport.storage,
        MESSAGE_REPLY_RECIPIENT,
        "leader",
        &SeatBinding {
            node_id: "offline-node".into(),
            pane_id: MESSAGE_REPLY_RECIPIENT.into(),
            session_id: MESSAGE_REPLY_RECIPIENT.into(),
            window_id: Some("recipient-window".into()),
        },
    )
    .await
    .unwrap();
    let (command, request) = prepare_message_write(fixture, "Message for an offline Worker").await;
    let receipt = recorded_message_reply(request.send().await.unwrap()).await;
    assert_eq!(receipt.notice_state, "pending");
    assert_eq!(receipt.delivery_stage.as_deref(), Some("waiting"));
    assert_eq!(receipt.notice_reason.as_deref(), Some("worker_offline"));
    let lookup = lookup_message_reply(fixture, &command).await;
    assert_eq!(lookup.message_id, receipt.message_id);
    assert_eq!(lookup.delivery_stage, receipt.delivery_stage);
    assert_eq!(lookup.notice_reason, receipt.notice_reason, "{lookup:?}");

    fixture.transport.connections.connect(
        "offline-node",
        "recipient-generation",
        WorkerResources::default(),
        vec![WORKER_DIRECT_DELIVERY_CAPABILITY.into()],
    );
    let connected = lookup_message_reply(fixture, &command).await;
    assert_eq!(connected.delivery_stage, receipt.delivery_stage);
    assert_eq!(connected.notice_reason, None);
}

async fn message_write_with_held_dispatch(fixture: &mut Fixture) {
    use futures_util::FutureExt as _;

    let mut offers = message_reply_nodes(fixture, true).await;
    let (failed_id, failed) = prepare_message_write(fixture, " \n").await;
    let (_, first) =
        prepare_message_write(fixture, "First Message committed before dispatch").await;
    let storage = &fixture.transport.storage;
    let dispatch = &fixture.transport.direct_dispatch;
    let before = dispatch
        .node_dispatches
        .load(std::sync::atomic::Ordering::Relaxed);
    let failed = failed.send().await.unwrap();
    assert_eq!(failed.status(), reqwest::StatusCode::BAD_REQUEST);
    assert!(failed.text().await.unwrap().contains("message_body_blank"));
    assert!(
        storage
            .waiting_direct_messages("node", Some(MESSAGE_REPLY_RECIPIENT))
            .await
            .unwrap()
            .is_empty(),
        "a refused write must leave no delivery for its command {failed_id}"
    );
    assert_eq!(
        dispatch
            .node_dispatches
            .load(std::sync::atomic::Ordering::Relaxed),
        before,
        "a refused write must never start direct dispatch",
    );

    let (holding, held) = tokio::sync::oneshot::channel();
    *dispatch.before_waiting_direct_read.lock().unwrap() = Some(holding);
    let reply = tokio::time::timeout(MESSAGE_REPLY_BUDGET, first.send());
    tokio::pin!(reply, held);
    let (early, release) = tokio::select! {
        response = &mut reply => (Some(response), held.await.unwrap()),
        release = &mut held => (None, release.unwrap()),
    };
    let waiting = storage
        .waiting_direct_messages("node", Some(MESSAGE_REPLY_RECIPIENT))
        .await
        .unwrap();
    assert_eq!(waiting.len(), 1, "one Message is already committed");
    assert_eq!(waiting[0].body, "First Message committed before dispatch");
    let first_receipt = recorded_message_reply(
        match early {
            Some(response) => response,
            None => reply.await,
        }
        .expect("recorded Message must reply by the 10-second RPC deadline with the gate held")
        .unwrap(),
    )
    .await;
    assert_eq!(first_receipt.delivery_stage.as_deref(), Some("waiting"));

    let (second_id, second) =
        prepare_message_write(fixture, "Second Message committed before dispatch").await;
    let second_receipt = recorded_message_reply(second.send().await.unwrap()).await;
    assert_eq!(second_receipt.delivery_stage.as_deref(), Some("waiting"));
    assert_eq!(
        storage
            .waiting_direct_messages("node", Some(MESSAGE_REPLY_RECIPIENT))
            .await
            .unwrap()
            .len(),
        2,
    );
    assert!(offers.next().now_or_never().is_none());

    let mut drain = std::pin::pin!(crate::quiesce_api(
        &fixture.phase,
        &fixture.active,
        Instant::now() + Duration::from_secs(5),
        std::future::pending(),
        std::future::pending(),
    ));
    assert!(drain.as_mut().now_or_never().is_none());
    assert!(*fixture.phase.borrow() == crate::ServerPhase::Quiescing);
    release.send(()).unwrap();
    let first_offer = next(&mut offers).await;
    let second_offer = next(&mut offers).await;
    for (offer, receipt, expected) in [
        (
            &first_offer,
            first_receipt,
            "First Message committed before dispatch",
        ),
        (
            &second_offer,
            second_receipt,
            "Second Message committed before dispatch",
        ),
    ] {
        assert_eq!(
            offer.delivery_id,
            format!("delivery:{}", receipt.message_id)
        );
        assert_eq!(offer.pane_id, MESSAGE_REPLY_RECIPIENT);
        assert!(offer.message.body.contains(expected));
        assert!(!offer.retransmission);
    }
    tokio::time::timeout(Duration::from_secs(3), drain)
        .await
        .unwrap();
    assert!(*fixture.phase.borrow() == crate::ServerPhase::Draining);
    assert!(
        offers.next().now_or_never().is_none(),
        "dispatch must offer each body once"
    );

    // Reopen the test API after proving the in-flight dispatch survives quiescing.
    fixture.phase.send_replace(crate::ServerPhase::Ready);
    let first_id = first_offer
        .delivery_id
        .strip_prefix("delivery:message:")
        .unwrap()
        .to_owned();
    for (id, offer) in [
        (first_id.as_str(), first_offer),
        (second_id.as_str(), second_offer),
    ] {
        confirm_message_handoff(fixture, offer).await;
        assert_eq!(
            lookup_message_reply(fixture, id)
                .await
                .delivery_stage
                .as_deref(),
            Some("handed_off"),
        );
    }

    let (unknown_id, unknown) = prepare_message_write(fixture, "Commit acknowledgement lost").await;
    let (_, gate) = fixture.transport.connections.direct_gate("node").unwrap();
    let held = gate.lock().await;
    storage.lose_next_prepared_commit_acknowledgement();
    let response = tokio::time::timeout(Duration::from_secs(2), unknown.send()).await;
    drop(held);
    let response = response
        .expect("unknown commit must not wait for the destination gate")
        .unwrap();
    assert!(!response.status().is_success());
    assert!(
        response
            .text()
            .await
            .unwrap()
            .contains("message_commit_unknown")
    );
    let offer = next(&mut offers).await;
    assert_eq!(offer.delivery_id, format!("delivery:message:{unknown_id}"));
    assert!(!offer.retransmission);
    assert!(offers.next().now_or_never().is_none());
}

#[tokio::test]
#[ignore = "manual dispatch timing"]
async fn sqlite_message_dispatch_reply_samples() {
    Fixture::sqlite(sample_message_dispatch_reply).await;
}

#[tokio::test]
#[ignore = "manual dispatch timing; requires a disposable PostgreSQL service"]
async fn postgres_message_dispatch_reply_samples() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(sample_message_dispatch_reply)
        .await;
}

async fn sample_message_dispatch_reply(fixture: &mut Fixture) {
    use azami_formation::message::MessageRoute;
    use azami_protocol::azami::v1::team_message_response::Result::Recorded;
    use azami_storage::messages::MessageScope;

    let mut offers = message_reply_nodes(fixture, true).await;
    let transport = &fixture.transport;
    let source = MessageScope {
        team: &RunId(MESSAGE_REPLY_SENDER.into()),
        member: &MemberId("leader".into()),
        binding: &SeatBinding {
            node_id: "node".into(),
            pane_id: MESSAGE_REPLY_SENDER.into(),
            session_id: MESSAGE_REPLY_SENDER.into(),
            window_id: None,
        },
        credential: (&fixture.origin, &digest("directory-worker")),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    for sample in -5..25 {
        let body = format!("Direct dispatch sample {sample}");
        let prepared = transport
            .storage
            .prepare_message(
                source,
                MessageRoute::TeamCoordinator(RunId(MESSAGE_REPLY_RECIPIENT.into())),
                Sha256::digest(body.as_bytes()).into(),
            )
            .await
            .unwrap();
        let receipt = transport
            .storage
            .submit_direct_message(source, &prepared.command_id, body.as_bytes(), || Ok(()))
            .await;
        let started = Instant::now();
        let reply = transport
            .finish_message_delivery(receipt, None)
            .await
            .unwrap();
        let elapsed_us = started.elapsed().as_micros();
        let Recorded(receipt) = reply else {
            panic!("the sample must record its Message");
        };
        let offer = next(&mut offers).await;
        assert_eq!(
            offer.delivery_id,
            format!("delivery:{}", receipt.message_id)
        );
        assert!(offer.message.body.contains(&body));
        assert!(!offer.retransmission);
        confirm_message_handoff(fixture, offer).await;
        let lookup = lookup_message_reply(fixture, &prepared.command_id).await;
        assert_eq!(receipt.delivery_stage.as_deref(), Some("waiting"));
        assert_eq!(receipt.notice_state, "pending");
        assert_eq!(lookup.delivery_stage.as_deref(), Some("handed_off"));
        if sample >= 0 {
            println!("DISPATCH\t{sample}\t{elapsed_us}\twaiting\tpending\thanded_off");
        }
    }
}

#[tokio::test]
async fn sqlite_blocked_message_dispatch_preserves_other_team_writes() {
    Fixture::sqlite(blocked_message_dispatch_preserves_other_team_writes).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_blocked_message_dispatch_preserves_other_team_writes() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(blocked_message_dispatch_preserves_other_team_writes)
        .await;
}

async fn blocked_message_dispatch_preserves_other_team_writes(fixture: &mut Fixture) {
    use azami_application::{RunCommand, RunPrincipal};
    use azami_formation::{Task, TaskId};
    use azami_protocol::azami::v1::{CreateAssignmentRequest, ReportKind, SubmitReportRequest};

    const CAPACITY: usize = 4;
    const TEAM: &str = "run:independent";
    const AUTHOR: &str = "independent-author";
    const BEARER: &str = "independent-worker";
    const SUMMARY: &str = "Work on the independent Team";
    const REPORT: &str = "Progress on the independent Team";
    const MESSAGE: &str = "An independent Message";

    let mut blocked_offers = message_reply_nodes(fixture, true).await;
    let transport = &fixture.transport;
    *transport.formation_preparations.lock().unwrap() =
        crate::workers::formation_entry::FormationPreparations::new(CAPACITY);
    azami_storage::test_fixtures::seed_enrolled_worker(
        &transport.storage,
        "independent-node",
        &fixture.origin,
        &digest(BEARER),
    )
    .await
    .unwrap();
    transport.lifecycle.start_with_seating(
        &SeatingCommand {
            run: &RunId(TEAM.into()), command_id: "start-independent", occurred_at: 1,
            actor: &SeatingActor::Operator { operator_id: "owner".into() },
        },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml("version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'author'\n").unwrap(),
                definition_digest: "independent".into(), azami_version: "test".into(),
                policy_version: "1".into(), enrolled_create: None,
            },
            operator_id: "owner".into(), communication_tag: None, source_run: None,
            seats: [("lead", "leader", TEAM), ("author", "author", AUTHOR)].into_iter()
                .map(|(role, member, pane)| SeatingChange::Add {
                    role: RoleId(role.into()), member: MemberId(member.into()),
                    binding: SeatBinding { node_id: "independent-node".into(), pane_id: pane.into(),
                        session_id: pane.into(), window_id: None },
                }).collect(),
        },
        |_| true,
    ).await.unwrap();
    let connections = &transport.connections;
    connections.connect(
        "independent-node",
        "independent-generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let _independent_offers = connections
        .subscribe("independent-node", "independent-generation")
        .unwrap();
    connections
        .report_observations(
            "independent-node",
            ReportObservationsRequest {
                connection_generation: "independent-generation".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: [TEAM, AUTHOR]
                            .into_iter()
                            .map(|pane| ObservedPane {
                                pane_id: pane.into(),
                                window_id: Some(format!("window-{pane}")),
                                session: ObservedSession {
                                    session_id: pane.into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            })
                            .collect(),
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();

    let prepare = async |pane: &str,
                         intent: Intent<'_>,
                         command: &str,
                         targets: Vec<String>,
                         draft: Option<PrepareTeamMessage>| {
        let prepared = fixture
            .rpc("WorkerService/PrepareFormationEntry", BEARER)
            .body(
                encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: TEAM.into(),
                    pane_id: pane.into(),
                    session_id: pane.into(),
                    command_id: command.into(),
                    target_ids: targets,
                    message_write: draft.into(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        if !prepared.status().is_success() {
            panic!(
                "independent prepare for {command}: {}",
                prepared.text().await.unwrap()
            );
        }
        let proof = prepared.headers()[FORMATION_PREPARATION_HEADER].clone();
        let response: PrepareFormationEntryResponse =
            decode_proto(&prepared.bytes().await.unwrap()).unwrap();
        (proof, response)
    };
    let execute = async |proof, command| {
        fixture
            .rpc("WorkerService/ExecuteFormationEntry", BEARER)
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
    };
    let create = async |id: &str| {
        let acceptance = vec!["Record progress".into()];
        let (proof, _) = prepare(
            TEAM,
            Intent::TaskCreate {
                recipient: "author",
                summary: SUMMARY,
                editable_paths: &[],
                acceptance: &acceptance,
            },
            id,
            vec!["author".into()],
            None,
        )
        .await;
        execute(
            proof,
            Command::CreateTask(Box::new(CreateAssignmentRequest {
                command_id: id.into(),
                run_id: TEAM.into(),
                member_id: "author".into(),
                summary: SUMMARY.into(),
                acceptance_criteria: acceptance,
                ..Default::default()
            })),
        )
        .await
    };
    let team = RunId(TEAM.into());
    let task = "task:independent-existing";
    transport
        .lifecycle
        .create_task(
            &RunCommand {
                run: &team,
                command_id: "independent-existing",
                occurred_at: 2,
            },
            &RunPrincipal {
                run: team.clone(),
                member: MemberId("leader".into()),
                role: RoleId("lead".into()),
                binding: SeatBinding {
                    node_id: "independent-node".into(),
                    pane_id: TEAM.into(),
                    session_id: TEAM.into(),
                    window_id: None,
                },
                placement_event: None,
            },
            Task {
                id: TaskId(task.into()),
                member: MemberId("author".into()),
                summary: SUMMARY.into(),
                touching: vec![],
                acceptance: vec!["Record progress".into()],
            },
        )
        .await
        .unwrap();

    let (_, gate) = connections.direct_gate("node").unwrap();
    let held = gate.lock().await;
    let mut ids = Vec::new();
    for n in 0..CAPACITY {
        let (id, request) = prepare_message_write(fixture, &format!("Blocked Message {n}")).await;
        let receipt = recorded_message_reply(request.send().await.unwrap()).await;
        assert_eq!(receipt.delivery_stage.as_deref(), Some("waiting"));
        ids.push(format!("delivery:message:{id}"));
    }
    let blocked_attempts = transport
        .direct_dispatch
        .node_dispatches
        .load(std::sync::atomic::Ordering::Relaxed);

    let body_sha256: [u8; 32] = Sha256::digest(MESSAGE.as_bytes()).into();
    let (proof, response) = prepare(
        TEAM,
        Intent::MessageWrite(body_sha256),
        "",
        vec![],
        Some(PrepareTeamMessage {
            destination: Some(Destination::OwnCoordinator(true)),
            body_sha256: body_sha256.to_vec(),
            ..Default::default()
        }),
    )
    .await;
    let message = execute(
        proof,
        Command::SubmitMessage(Box::new(SubmitTeamMessage {
            command_id: response.message_command_id,
            body: MESSAGE.as_bytes().to_vec(),
            ..Default::default()
        })),
    )
    .await;
    let new_task = create("independent-new").await;
    let (proof, _) = prepare(
        AUTHOR,
        Intent::TaskWrite {
            task: Some(task),
            kind: ReportKind::Progress,
            body: REPORT.as_bytes(),
        },
        "independent-report",
        vec![task.into()],
        None,
    )
    .await;
    let report = execute(
        proof,
        Command::WriteTask(Box::new(SubmitReportRequest {
            command_id: "independent-report".into(),
            assignment_id: task.into(),
            kind: ReportKind::Progress.into(),
            body: REPORT.into(),
            ..Default::default()
        })),
    )
    .await;
    drop(held);

    assert_eq!(
        [message.status(), new_task.status(), report.status()],
        [reqwest::StatusCode::OK; 3],
        "Message write, Task create, and Task write on an independent Team",
    );
    assert_eq!(
        blocked_attempts, 1,
        "only one dispatch can wait on the held gate"
    );
    for id in ids {
        assert_eq!(next(&mut blocked_offers).await.delivery_id, id);
    }
}

#[tokio::test]
async fn sqlite_message_holds_its_write_slot_only_until_the_seat_read_returns() {
    Fixture::sqlite(message_holds_its_write_slot_only_until_the_seat_read_returns).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_message_holds_its_write_slot_only_until_the_seat_read_returns() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(message_holds_its_write_slot_only_until_the_seat_read_returns)
        .await;
}

async fn message_holds_its_write_slot_only_until_the_seat_read_returns(fixture: &mut Fixture) {
    let mut offers = message_reply_nodes(fixture, true).await;
    let transport = &fixture.transport;
    *transport.formation_preparations.lock().unwrap() =
        crate::workers::formation_entry::FormationPreparations::new(1);
    let (reached, seat_read) = tokio::sync::oneshot::channel();
    *transport
        .direct_dispatch
        .before_recipient_seat_read
        .lock()
        .unwrap() = Some(reached);
    let (first_id, first) =
        prepare_message_write(fixture, "A Message with a blocked seat read").await;
    let (response, resume_seat_read) = tokio::join!(first.send(), seat_read);
    let first_receipt = recorded_message_reply(response.unwrap()).await;
    assert_eq!(first_receipt.delivery_stage.as_deref(), Some("waiting"));

    let (second_id, second) =
        prepare_message_write(fixture, "A Message retrying after the seat read").await;
    let refused = second.try_clone().unwrap().send().await.unwrap();
    let blocked_status = refused.status();

    let (reached, gate_wait) = tokio::sync::oneshot::channel();
    *transport
        .direct_dispatch
        .before_waiting_direct_read
        .lock()
        .unwrap() = Some(reached);
    resume_seat_read.unwrap().send(()).unwrap();
    let release_gate = tokio::time::timeout(Duration::from_secs(3), gate_wait)
        .await
        .unwrap()
        .unwrap();
    let accepted = second.send().await.unwrap();
    release_gate.send(()).unwrap();

    assert_eq!(
        blocked_status,
        reqwest::StatusCode::SERVICE_UNAVAILABLE,
        "the blocked seat read must still own the only write slot",
    );
    assert_eq!(
        recorded_message_reply(accepted)
            .await
            .delivery_stage
            .as_deref(),
        Some("waiting")
    );
    for id in [first_id, second_id] {
        assert_eq!(
            next(&mut offers).await.delivery_id,
            format!("delivery:message:{id}")
        );
    }
}

#[tokio::test]
async fn sqlite_message_waking_a_finishing_runner_gets_a_second_read() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    Fixture::with_notice_renderer(database.url(), Some(|_, _, _, _, _| None))
        .await
        .run(message_waking_a_finishing_runner_gets_a_second_read)
        .await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_message_waking_a_finishing_runner_gets_a_second_read() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_notice_renderer(database.url(), Some(|_, _, _, _, _| None))
        .await
        .run(message_waking_a_finishing_runner_gets_a_second_read)
        .await;
}

async fn message_waking_a_finishing_runner_gets_a_second_read(fixture: &mut Fixture) {
    use std::sync::atomic::Ordering::Relaxed;

    let mut offers = message_reply_nodes(fixture, true).await;
    let transport = &fixture.transport;
    let dispatcher = &transport.direct_dispatch;
    let pause_notice = || {
        let (reached, addressing) = tokio::sync::oneshot::channel();
        *dispatcher.before_pending_window_notice.lock().unwrap() = Some(reached);
        addressing
    };

    // Fail the first notice attempt so the existing runner will address
    // notices after its ordinary read. Use that existing pause to stop it
    // before it decides whether another ordinary read is needed.
    dispatcher.fail_pending_window_notice.store(true, Relaxed);
    let initial_notice = pause_notice();
    transport.push_direct_node("node", None).await;
    let initial_notice = tokio::time::timeout(Duration::from_secs(3), initial_notice)
        .await
        .unwrap()
        .unwrap();
    let finishing = pause_notice();
    let retry = transport
        .connections
        .direct_retry("node", "generation")
        .unwrap();
    dispatcher.direct_read_done.store(false, Relaxed);
    tokio::time::pause();
    initial_notice.resume.send(()).unwrap();
    let (_, succeeded) = initial_notice.finished.await.unwrap();
    assert!(!succeeded);
    assert!(retry.lock().unwrap().running);
    transport.queue_observed_direct_dispatch(
        "node",
        "generation",
        true,
        &std::collections::HashSet::new(),
        Default::default(),
    );
    tokio::time::resume();
    let finishing = tokio::time::timeout(Duration::from_secs(3), finishing)
        .await
        .unwrap()
        .unwrap();
    assert!(
        dispatcher.direct_read_done.load(Relaxed),
        "the runner must already have read its first batch"
    );
    dispatcher.fail_pending_window_notice.store(false, Relaxed);

    let (id, request) =
        prepare_message_write(fixture, "Message committed before the runner finishes").await;
    let receipt = recorded_message_reply(request.send().await.unwrap()).await;
    assert_eq!(receipt.delivery_stage.as_deref(), Some("waiting"));
    assert_eq!(
        transport
            .storage
            .waiting_direct_messages("node", Some(MESSAGE_REPLY_RECIPIENT))
            .await
            .unwrap()
            .len(),
        1,
    );
    let (reached, second_read) = tokio::sync::oneshot::channel();
    *dispatcher.before_waiting_direct_read.lock().unwrap() = Some(reached);
    finishing.resume.send(()).unwrap();
    let resume = tokio::time::timeout(Duration::from_secs(3), second_read)
        .await
        .expect("a wake joined at the end of the pass must trigger another read")
        .unwrap();
    assert_eq!(
        lookup_message_reply(fixture, &id)
            .await
            .delivery_stage
            .as_deref(),
        Some("waiting")
    );
    resume.send(()).unwrap();
    let offer = next(&mut offers).await;
    assert_eq!(offer.delivery_id, format!("delivery:message:{id}"));
    assert_eq!(
        lookup_message_reply(fixture, &id)
            .await
            .delivery_stage
            .as_deref(),
        Some("waiting")
    );
    confirm_message_handoff(fixture, offer).await;
    assert_eq!(
        lookup_message_reply(fixture, &id)
            .await
            .delivery_stage
            .as_deref(),
        Some("handed_off")
    );
}

#[tokio::test]
async fn sqlite_sent_list_explains_a_recipient_without_a_visible_conversation() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    sent_list_explains_a_recipient_without_a_visible_conversation(database.url()).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_sent_list_explains_a_recipient_without_a_visible_conversation() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    sent_list_explains_a_recipient_without_a_visible_conversation(database.url()).await;
}

async fn sent_list_reasons(fixture: &Fixture, message_id: &str) -> Vec<Option<String>> {
    use azami_protocol::azami::v1::{
        ListSentTeamMessages, TeamMessageRequest,
        execute_formation_entry_response::Result as Entry, team_message_request::Action,
        team_message_response::Result as MessageResult,
    };

    let mut reasons = Vec::new();
    for undelivered in [false, true] {
        let request = TeamMessageRequest {
            action: Some(Action::ListSent(Box::new(ListSentTeamMessages {
                undelivered,
                ..Default::default()
            }))),
            ..Default::default()
        };
        let (proof, _) = prepare_message_reply(fixture, Intent::MessageRead(&request), None).await;
        let response =
            execute_message_reply(fixture, proof, Command::ReadMessage(Box::new(request)))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        let response: ExecuteFormationEntryResponse =
            decode_proto(&response.bytes().await.unwrap()).unwrap();
        let Some(Entry::Message(message)) = response.result else {
            panic!("expected a Message reply");
        };
        let Some(MessageResult::Sent(page)) = message.result else {
            panic!("expected the sent list");
        };
        let item = page
            .messages
            .iter()
            .find(|item| item.receipt.message_id == message_id)
            .expect("the Message stays listed");
        assert_eq!(item.receipt.delivery_stage.as_deref(), Some("waiting"));
        reasons.push(item.receipt.notice_reason.clone());
    }
    reasons
}

async fn sent_list_explains_a_recipient_without_a_visible_conversation(url: &str) {
    use futures_util::FutureExt as _;

    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            let _sender = message_reply_nodes(fixture, false).await;
            let place = async |session: &str| {
                azami_storage::test_fixtures::place_direct_notice_sender(
                    &fixture.transport.storage,
                    MESSAGE_REPLY_RECIPIENT,
                    "leader",
                    &SeatBinding {
                        node_id: "offline-node".into(),
                        pane_id: MESSAGE_REPLY_RECIPIENT.into(),
                        session_id: session.into(),
                        window_id: Some("recipient-window".into()),
                    },
                )
                .await
                .unwrap();
            };
            place(MESSAGE_REPLY_RECIPIENT).await;
            let (_, request) = prepare_message_write(fixture, "Waiting for a conversation").await;
            let message_id = recorded_message_reply(request.send().await.unwrap())
                .await
                .message_id;
            let both = |reason: Option<&str>| vec![reason.map(str::to_owned); 2];
            assert_eq!(
                sent_list_reasons(fixture, &message_id).await,
                both(Some("worker_offline"))
            );

            let connections = &fixture.transport.connections;
            connections.connect(
                "offline-node",
                "recipient-generation",
                WorkerResources::default(),
                vec![
                    WORKER_OBSERVATIONS_CAPABILITY.into(),
                    WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                ],
            );
            let mut offers = connections
                .subscribe("offline-node", "recipient-generation")
                .unwrap();
            let observe = async |sequence, panes: &[(&str, Option<&str>)]| {
                let panes = panes
                    .iter()
                    .map(|&(pane, session)| ObservedPane {
                        pane_id: pane.into(),
                        window_id: Some("recipient-window".into()),
                        session: session
                            .map(|session| ObservedSession {
                                session_id: session.into(),
                                ..Default::default()
                            })
                            .into(),
                        ..Default::default()
                    })
                    .collect();
                fixture
                    .transport
                    .connections
                    .report_observations(
                        "offline-node",
                        ReportObservationsRequest {
                            connection_generation: "recipient-generation".into(),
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
                fixture
                    .transport
                    .push_direct_node("offline-node", None)
                    .await;
            };
            let seated = (MESSAGE_REPLY_RECIPIENT, Some(MESSAGE_REPLY_RECIPIENT));
            let mut seen = Vec::new();
            observe(1, &[(MESSAGE_REPLY_RECIPIENT, None)]).await;
            seen.push(sent_list_reasons(fixture, &message_id).await);
            observe(2, &[seated, ("copy", Some("copy"))]).await;
            seen.push(sent_list_reasons(fixture, &message_id).await);
            assert!(offers.next().now_or_never().is_none());
            assert_eq!(seen, vec![both(Some("observation_unavailable")); 2]);

            observe(3, &[seated]).await;
            let delivery = format!("delivery:{message_id}");
            let offer = next_for(&mut offers, &delivery).await;
            assert!(!offer.retransmission);
            assert_eq!(sent_list_reasons(fixture, &message_id).await, both(None));
            observe(4, &[seated]).await;
            while let Some(frame) = offers.next().now_or_never() {
                assert_ne!(frame.unwrap().unwrap().delivery_id, delivery);
            }

            place("").await;
            observe(5, &[(MESSAGE_REPLY_RECIPIENT, None)]).await;
            let (_, request) = prepare_message_write(fixture, "Before the first turn").await;
            let unstarted = recorded_message_reply(request.send().await.unwrap())
                .await
                .message_id;
            assert_eq!(
                sent_list_reasons(fixture, &unstarted).await,
                both(Some("awaiting_first_turn"))
            );
        })
        .await;
}

#[tokio::test]
async fn sqlite_seat_retry_during_in_flight_seat_read_gets_a_second_lookup() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    Fixture::with_database(database.url())
        .await
        .run(seat_retry_during_in_flight_seat_read_gets_a_second_lookup)
        .await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_seat_retry_during_in_flight_seat_read_gets_a_second_lookup() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(seat_retry_during_in_flight_seat_read_gets_a_second_lookup)
        .await;
}

async fn seat_retry_during_in_flight_seat_read_gets_a_second_lookup(fixture: &mut Fixture) {
    use std::collections::HashSet;
    use std::sync::atomic::Ordering::Relaxed;

    let _sender = message_reply_nodes(fixture, false).await;
    let transport = &fixture.transport;
    let dispatcher = &transport.direct_dispatch;
    let connections = &transport.connections;
    azami_storage::test_fixtures::place_direct_notice_sender(
        &transport.storage,
        MESSAGE_REPLY_RECIPIENT,
        "leader",
        &SeatBinding {
            node_id: "offline-node".into(),
            pane_id: MESSAGE_REPLY_RECIPIENT.into(),
            session_id: MESSAGE_REPLY_RECIPIENT.into(),
            window_id: Some("recipient-window".into()),
        },
    )
    .await
    .unwrap();
    connections.connect(
        "offline-node",
        "recipient-generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    connections
        .report_observations(
            "offline-node",
            ReportObservationsRequest {
                connection_generation: "recipient-generation".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: MESSAGE_REPLY_RECIPIENT.into(),
                            window_id: Some("recipient-window".into()),
                            session: ObservedSession {
                                session_id: MESSAGE_REPLY_RECIPIENT.into(),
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

    let retry_gate = dispatcher.seat_retry_gate.lock().await;
    dispatcher.fail_seat.store(true, Relaxed);
    let (first_id, first) =
        prepare_message_write(fixture, "First Message fails its initial seat lookup").await;
    let first_receipt = recorded_message_reply(first.send().await.unwrap()).await;
    assert_eq!(first_receipt.delivery_stage.as_deref(), Some("waiting"));
    tokio::time::timeout(Duration::from_secs(1), async {
        while dispatcher.pending_recipients.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the first failed seat lookup must register a recipient retry");

    let (reached, first_seat_read) = tokio::sync::oneshot::channel();
    *dispatcher.before_recipient_seat_read.lock().unwrap() = Some(reached);
    drop(retry_gate);
    let resume_first = tokio::time::timeout(Duration::from_secs(3), first_seat_read)
        .await
        .expect("the recipient retry must enter recipient_seat")
        .unwrap();

    let (second_id, second) = prepare_message_write(
        fixture,
        "Second Message requests a seat retry while the first lookup is in flight",
    )
    .await;
    let (second_reached, second_seat_read) = tokio::sync::oneshot::channel();
    *dispatcher.before_recipient_seat_read.lock().unwrap() = Some(second_reached);
    let second_receipt = recorded_message_reply(second.send().await.unwrap()).await;
    assert_eq!(second_receipt.delivery_stage.as_deref(), Some("waiting"));
    let resume_second_initial = tokio::time::timeout(Duration::from_secs(3), second_seat_read)
        .await
        .expect("the second Message must reach its initial seat lookup")
        .unwrap();

    tokio::time::pause();
    resume_second_initial.send(()).unwrap();
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    resume_first.send(()).unwrap();
    let after_first = dispatcher.seat_retry_gate.lock().await;
    dispatcher.fail_seat.store(false, Relaxed);
    let mut offers = connections
        .subscribe("offline-node", "recipient-generation")
        .unwrap();
    drop(after_first);
    tokio::time::resume();

    let expected: HashSet<String> = [first_id, second_id]
        .into_iter()
        .map(|id| format!("delivery:message:{id}"))
        .collect();
    let mut received = HashSet::new();
    while received.len() < expected.len() {
        let offer = tokio::time::timeout(Duration::from_millis(800), offers.next())
            .await
            .expect("a seat retry requested during an in-flight seat read must wake the recipient")
            .unwrap()
            .unwrap();
        received.insert(offer.delivery_id);
    }
    assert_eq!(received, expected);

    let retry = connections
        .direct_retry("offline-node", "recipient-generation")
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while !dispatcher.pending_recipients.lock().unwrap().is_empty()
            || retry.lock().unwrap().running
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the follow-up seat retry must settle before teardown");
}

#[tokio::test]
async fn sqlite_window_notice_waking_an_in_flight_pass_gets_a_second_address() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let render: crate::WindowTaskNoticeRenderer =
        |_, _, _, _, tasks| Some(format!("Window closed during {}", tasks[0].0));
    Fixture::with_notice_renderer(database.url(), Some(render))
        .await
        .run(window_notice_waking_an_in_flight_pass_gets_a_second_address)
        .await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_window_notice_waking_an_in_flight_pass_gets_a_second_address() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let render: crate::WindowTaskNoticeRenderer =
        |_, _, _, _, tasks| Some(format!("Window closed during {}", tasks[0].0));
    Fixture::with_notice_renderer(database.url(), Some(render))
        .await
        .run(window_notice_waking_an_in_flight_pass_gets_a_second_address)
        .await;
}

async fn window_notice_waking_an_in_flight_pass_gets_a_second_address(fixture: &mut Fixture) {
    use azami_application::RunCommand;
    use azami_formation::{Task, TaskId};
    use std::collections::HashSet;
    use std::sync::atomic::Ordering::Relaxed;

    let render: crate::WindowTaskNoticeRenderer =
        |_, _, _, _, tasks| Some(format!("Window closed during {}", tasks[0].0));
    let transport = &fixture.transport;
    let lifecycle = &transport.lifecycle;
    let dispatcher = &transport.direct_dispatch;
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let coordinator_for = async |run: &RunId| {
        let projection = lifecycle.load_run(run).await.unwrap().unwrap();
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
    let seed_pending_notice = async |suffix: &str, task_id: &str| {
        let run = RunId(format!("run:notice-{suffix}"));
        let lead_pane = format!("lead-{suffix}");
        let lost_pane = format!("lost-{suffix}");
        let lead_binding = SeatBinding {
            node_id: "node".into(),
            pane_id: lead_pane.clone(),
            window_id: Some(format!("{lead_pane}-window")),
            session_id: format!("{lead_pane}-session"),
        };
        let lost_binding = SeatBinding {
            node_id: "node".into(),
            pane_id: lost_pane.clone(),
            window_id: Some(format!("{lost_pane}-window")),
            session_id: format!("{lost_pane}-session"),
        };
        let principal = RunPrincipal {
            run: run.clone(),
            member: MemberId("lead".into()),
            role: RoleId("lead".into()),
            binding: lead_binding.clone(),
            placement_event: None,
        };
        lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: &format!("start-{suffix}"),
                    occurred_at: 1,
                    actor: &actor,
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'lost'\n",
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
                        SeatingChange::Add {
                            role: RoleId("lead".into()),
                            member: MemberId("lead".into()),
                            binding: lead_binding.clone(),
                        },
                        SeatingChange::Add {
                            role: RoleId("lost".into()),
                            member: MemberId("lost".into()),
                            binding: lost_binding.clone(),
                        },
                    ],
                },
                |_| true,
            )
            .await
            .unwrap();
        lifecycle
            .create_task(
                &RunCommand {
                    run: &run,
                    command_id: &format!("work-{suffix}"),
                    occurred_at: 2,
                },
                &principal,
                Task {
                    id: TaskId(task_id.into()),
                    member: MemberId("lost".into()),
                    summary: "Continue the work".into(),
                    touching: Vec::new(),
                    acceptance: vec!["Report the result".into()],
                },
            )
            .await
            .unwrap();
        let unplace = SeatingChange::Transfer {
            role: RoleId("lead".into()),
            outgoing: MemberId("lead".into()),
            successor: MemberId("standby".into()),
            binding: SeatBinding {
                node_id: "other-node".into(),
                pane_id: format!("standby-{suffix}"),
                window_id: Some(format!("standby-{suffix}-window")),
                session_id: String::new(),
            },
            tasks: Vec::new(),
        };
        let revision = transport
            .storage
            .with_run_history(&run, |history, _| {
                history.seating_revision(std::slice::from_ref(&unplace))
            })
            .await
            .unwrap()
            .unwrap();
        lifecycle
            .apply_seating_plan(
                &SeatingCommand {
                    run: &run,
                    command_id: &format!("unplace-{suffix}"),
                    occurred_at: 3,
                    actor: &actor,
                },
                &revision,
                &[unplace],
                |_| true,
            )
            .await
            .unwrap();
        transport
            .storage
            .remember_direct_window(
                "node",
                &lost_pane,
                &lost_binding.session_id,
                lost_binding.window_id.as_deref().unwrap(),
            )
            .await
            .unwrap();
        assert!(
            transport
                .storage
                .record_window_task_notices(
                    "node",
                    lost_binding.window_id.as_deref().unwrap(),
                    std::future::ready(Some(())),
                    render,
                )
                .await
                .unwrap()
                .recipients
                .is_empty()
        );
        let pending = lifecycle
            .read_status_with_entry(&coordinator_for(&run).await, &run, None)
            .await
            .unwrap()
            .window_notices;
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].state, "waiting_for_placement");
        (run, lead_binding)
    };
    let return_coordinator = async |run: &RunId, suffix: &str, binding: SeatBinding| {
        let change = SeatingChange::Transfer {
            role: RoleId("lead".into()),
            outgoing: MemberId("standby".into()),
            successor: MemberId("returned-lead".into()),
            binding,
            tasks: Vec::new(),
        };
        let revision = transport
            .storage
            .with_run_history(run, |history, _| {
                history.seating_revision(std::slice::from_ref(&change))
            })
            .await
            .unwrap()
            .unwrap();
        lifecycle
            .apply_seating_plan(
                &SeatingCommand {
                    run,
                    command_id: &format!("return-{suffix}"),
                    occurred_at: 4,
                    actor: &actor,
                },
                &revision,
                &[change],
                |_| true,
            )
            .await
            .unwrap();
    };

    let (first_run, first_lead) = seed_pending_notice("first", "task:first").await;
    let (second_run, second_lead) = seed_pending_notice("second", "task:second").await;
    return_coordinator(&first_run, "first", first_lead).await;

    transport.connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let mut deliveries = transport
        .connections
        .subscribe("node", "generation")
        .unwrap();
    transport
        .connections
        .report_observations(
            "node",
            ReportObservationsRequest {
                connection_generation: "generation".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: ["lead-first", "lead-second"]
                            .into_iter()
                            .map(|pane| ObservedPane {
                                pane_id: pane.into(),
                                window_id: Some(format!("{pane}-window")),
                                session: ObservedSession {
                                    session_id: format!("{pane}-session"),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            })
                            .collect(),
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();

    let pause_notice = || {
        let (reached, addressing) = tokio::sync::oneshot::channel();
        *dispatcher.before_pending_window_notice.lock().unwrap() = Some(reached);
        addressing
    };
    dispatcher.fail_pending_window_notice.store(true, Relaxed);
    let initial = pause_notice();
    transport.push_direct_node("node", None).await;
    let initial = tokio::time::timeout(Duration::from_secs(3), initial)
        .await
        .expect("the initial window notice attempt must start")
        .unwrap();
    let retry_attempt = pause_notice();
    let (reached_seat, wait_seat) = tokio::sync::oneshot::channel();
    *dispatcher.before_recipient_seat_read.lock().unwrap() = Some(reached_seat);
    initial.resume.send(()).unwrap();
    let (_, succeeded) = initial.finished.await.unwrap();
    assert!(!succeeded);

    let retry = transport
        .connections
        .direct_retry("node", "generation")
        .unwrap();
    assert!(retry.lock().unwrap().running);
    let retry_attempt = tokio::time::timeout(Duration::from_secs(3), retry_attempt)
        .await
        .expect("the retry runner must start addressing pending window notices")
        .unwrap();
    dispatcher.fail_pending_window_notice.store(false, Relaxed);
    retry_attempt.resume.send(()).unwrap();
    let (_, succeeded) = retry_attempt.finished.await.unwrap();
    assert!(succeeded);
    let resume_seat = tokio::time::timeout(Duration::from_secs(3), wait_seat)
        .await
        .expect("the runner must pause while pushing the first addressed window notice")
        .unwrap();

    return_coordinator(&second_run, "second", second_lead).await;
    transport
        .push_direct_node("node", Some("lead-second"))
        .await;
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    resume_seat.send(()).unwrap();

    let expected: HashSet<String> = [
        "Window closed during task:first".to_owned(),
        "Window closed during task:second".to_owned(),
    ]
    .into();
    let mut bodies = HashSet::new();
    while bodies.len() < expected.len() {
        let offer = tokio::time::timeout(Duration::from_millis(800), deliveries.next())
            .await
            .expect("a window notice wake during an in-flight pass must address the newly placed notice")
            .unwrap()
            .unwrap();
        bodies.insert(offer.message.body.clone());
    }
    assert_eq!(bodies, expected);
    assert_ne!(
        lifecycle
            .read_status_with_entry(&coordinator_for(&second_run).await, &second_run, None)
            .await
            .unwrap()
            .window_notices[0]
            .state,
        "waiting_for_placement",
    );

    tokio::time::timeout(Duration::from_secs(1), async {
        while retry.lock().unwrap().running {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the subscription retry runner must stop once all window notices are addressed");
}

#[tokio::test]
async fn missed_shared_receiver_idle_recovers_once_on_heartbeat() {
    Fixture::sqlite(async |fixture| {
        use azami_formation::message::MessageRoute;
        use azami_protocol::azami::v1::DirectDeliveryRoute;
        use azami_storage::messages::MessageScope;
        use futures_util::FutureExt as _;
        use sha2::{Digest as _, Sha256};

        let sender = RunId("sender-team".into());
        let receiver = RunId("receiver-team".into());
        fixture.seed(&sender.0, "owner").await;
        fixture.seed(&receiver.0, "owner").await;
        let transport = &fixture.transport;
        let storage = &transport.storage;
        let generation = "agy-missed-idle-heartbeat";
        transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY.into(),
                azami_protocol::WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
            ],
        );
        let mut stream = transport.connections.subscribe("node", generation).unwrap();
        let window = format!("{}:window", receiver.0);
        transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: receiver.0.clone(),
                                window_id: Some(window.clone()),
                                session: ObservedSession {
                                    session_id: receiver.0.clone(),
                                    agent_runtime_id: Some("agy".into()),
                                    activity: Some("idle".into()),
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

        let retry = transport
            .connections
            .direct_retry("node", generation)
            .unwrap();
        retry.lock().unwrap().running = true;

        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &sender,
            member: &MemberId("leader".into()),
            binding: &SeatBinding {
                node_id: "node".into(),
                pane_id: sender.0.clone(),
                session_id: sender.0.clone(),
                window_id: None,
            },
            credential: (&fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let body = "Recover once on heartbeat when idle observation diff was missed.";
        let prepared = storage
            .prepare_message(
                scope,
                MessageRoute::TeamCoordinator(receiver.clone()),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let recorded = storage
            .submit_direct_message(scope, &prepared.command_id, body.as_bytes(), || Ok(()))
            .await
            .unwrap();
        let delivery = format!("delivery:{}", recorded.receipt.id);
        transport.push_direct_to(&prepared.recipient).await;

        let next_for = async |stream: &mut ServiceStream<Delivery>| {
            loop {
                let offer = tokio::time::timeout(Duration::from_secs(2), stream.next())
                    .await
                    .expect("expected direct offer")
                    .unwrap()
                    .unwrap();
                if offer.delivery_id == delivery {
                    return offer;
                }
            }
        };
        let refuse_busy = async |offer: &Delivery| {
            fixture
                .rpc(
                    "DirectDeliveryService/ReportDirectDeliveryOutcome",
                    "directory-worker",
                )
                .body(
                    encode_proto(&ReportDirectDeliveryOutcomeRequest {
                        connection_generation: generation.into(),
                        delivery_id: offer.delivery_id.clone(),
                        window_id: offer.window_id.clone(),
                        direct_offer_reference: offer.direct_offer_reference.clone(),
                        route: DirectDeliveryRoute::SessionSocket.into(),
                        outcome: DirectDeliveryOutcome::NotHandedOff.into(),
                        reason: azami_formation::message::DIRECT_RECEIVER_BUSY.into(),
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

        let pass_short_hold = async || {
            let rows = storage
                .waiting_direct_messages_for_window("node", None, None)
                .await
                .unwrap();
            let refused_ms = rows
                .ready
                .iter()
                .find(|row| row.delivery_id == delivery)
                .and_then(|row| row.agent_unavailable_ms)
                .expect("a busy refusal holds the Message for a short retry");
            *transport
                .direct_dispatch
                .agent_retry_as_of_ms
                .lock()
                .unwrap() = Some(refused_ms + 250);
        };

        // Two busy refusals park the offer in AwaitingAvailableAgent
        // without notifying the sender of failure.
        let first_attempt = next_for(&mut stream).await;
        refuse_busy(&first_attempt).await;
        pass_short_hold().await;
        transport.push_direct_node("node", None).await;
        let second_attempt = next_for(&mut stream).await;
        refuse_busy(&second_attempt).await;
        pass_short_hold().await;

        let row = storage
            .sent_messages(scope, false)
            .await
            .unwrap()
            .messages
            .into_iter()
            .find(|row| row.message_id == recorded.receipt.id)
            .unwrap();
        assert_eq!(
            (row.stage.as_str(), row.reason),
            ("waiting", None),
            "waiting for a busy recipient is not a delivery problem"
        );
        assert_eq!(
            azami_storage::test_fixtures::fixture_direct_message_notice_count(storage, &delivery)
                .await
                .unwrap(),
            0
        );

        // Without any ReportObservations("idle") diff, a normal push stays parked,
        // and WorkerHeartbeat (maintain_direct_offers) releases it once.
        transport.push_direct_node("node", None).await;
        assert!(stream.next().now_or_never().is_none());

        transport.maintain_direct_offers("node", generation).await;
        transport.push_direct_node("node", None).await;
        let recovered = next_for(&mut stream).await;
        assert!(!recovered.retransmission);

        fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    connection_generation: generation.into(),
                    delivery_id: recovered.delivery_id,
                    window_id: recovered.window_id,
                    direct_offer_reference: recovered.direct_offer_reference,
                    route: DirectDeliveryRoute::SessionSocket.into(),
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();

        transport.maintain_direct_offers("node", generation).await;
        transport.push_direct_node("node", None).await;
        assert!(stream.next().now_or_never().is_none());
        retry.lock().unwrap().running = false;
    })
    .await;
}
