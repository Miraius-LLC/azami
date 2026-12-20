use super::*;
use azami_formation::RunTransition;
use azami_protocol::{
    FORMATION_PREPARATION_HEADER, WORKER_DELIVERY_OFFERS_CAPABILITY,
    WORKER_DELIVERY_RECEIPTS_CAPABILITY, WORKER_DIRECT_DELIVERY_CAPABILITY,
    azami::v1::{
        DeliveryAction, DeliveryDeferralReason, DirectDeliveryOutcome,
        ExecuteFormationEntryRequest, ExecuteFormationEntryResponse, PrepareFormationEntryRequest,
        PrepareFormationEntryResponse, PrepareTeamMessage, ReportDeliveryDeferralRequest,
        ReportDirectDeliveryOutcomeRequest, SubmitTeamMessage,
        execute_formation_entry_request::Command, prepare_team_message::Destination,
    },
    formation_entry::Intent,
};
use futures_util::StreamExt as _;
use sha2::Sha256;

#[tokio::test]
async fn closure_correction_dispatch_continues_after_the_handoff_deadline() {
    let fixture = Fixture::new().await;
    let transport = &fixture.transport;
    fixture.seed("a", "owner").await;
    let team = RunId("a".into());
    let principal = RunPrincipal::Operator {
        operator_id: "owner".into(),
    };
    transport
        .lifecycle
        .rename_team(
            &principal,
            &team,
            "name-closure-fixture",
            2,
            &azami_formation::TeamName::parse("closure-fixture").unwrap(),
            || Ok(()),
        )
        .await
        .unwrap();
    transport.connections.connect(
        "node",
        "generation",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let mut deliveries = transport
        .connections
        .subscribe("node", "generation")
        .unwrap();
    fixture
        .rpc("WorkerService/ReportObservations", "directory-worker")
        .body(
            encode_proto(&ReportObservationsRequest {
                connection_generation: "generation".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: "a".into(),
                            window_id: Some("closure-window".into()),
                            session: ObservedSession {
                                session_id: "a".into(),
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
    let command = azami_application::RunCommand {
        run: &team,
        command_id: "close-fixture",
        occurred_at: 3,
    };
    let recipients = transport
        .lifecycle
        .register_end_notices(&command, &principal, None, |_| Some("Advance".into()), None)
        .await
        .unwrap()
        .unwrap();
    transport.push_direct_node("node", Some("a")).await;
    let mut next = async || {
        tokio::time::timeout(Duration::from_secs(2), deliveries.next())
            .await
            .expect("the Worker received an offer")
            .unwrap()
            .unwrap()
    };
    assert_eq!(next().await.message.body, "Advance");

    let (_, gate) = transport.connections.direct_gate("node").unwrap();
    let held = gate.lock().await;
    let mut refusal = std::pin::pin!(transport.cancel_closure_notices(
        &team,
        command.command_id,
        &recipients,
        tokio::time::Instant::now(),
        |_| Some("Correction".into()),
    ));
    assert!(futures_util::poll!(&mut refusal).is_pending());
    // Queue a second holder behind withdrawal and ahead of correction dispatch.
    let mut busy = std::pin::pin!(gate.lock());
    assert!(futures_util::poll!(&mut busy).is_pending());
    drop(held);
    let roles = tokio::time::timeout(Duration::from_secs(2), refusal)
        .await
        .expect("the refusal did not wait for the blocked correction dispatch");
    assert_eq!(roles, ["lead"]);
    let waiting = transport
        .storage
        .waiting_direct_messages("node", Some("a"))
        .await
        .unwrap();
    assert_eq!(
        waiting
            .iter()
            .map(|notice| notice.body.as_str())
            .collect::<Vec<_>>(),
        ["Correction"],
    );
    drop(busy.await);

    let withdrawn = next().await;
    assert_eq!(
        withdrawn.action.as_known(),
        Some(DeliveryAction::WithdrawDirect)
    );
    assert_eq!(next().await.message.body, "Correction");
}

#[tokio::test]
async fn sqlite_direct_delivery_uses_committed_messages_and_waiting_outcomes() {
    direct_delivery("sqlite://:memory:").await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_direct_delivery_uses_committed_messages_and_waiting_outcomes() {
    let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    direct_delivery(&url).await;
}

async fn direct_delivery(url: &str) {
    let fixture = Fixture::with_database(url).await;
    for team in ["a", "run:b", "run:c", "run:legacy"] {
        fixture.seed(team, "owner").await;
    }
    let connect = |generation: &str| {
        fixture.transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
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
        let panes = [
            ("a", "a", "sender-window"),
            (receiver_pane, session, window),
            (
                "run:c",
                if generation == "restarted" {
                    "cleared-independent"
                } else {
                    "run:c"
                },
                "independent-window",
            ),
            (
                "run:legacy",
                if sequence >= 3 {
                    "run:legacy"
                } else {
                    "different-session"
                },
                "legacy-window",
            ),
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
    let send = async |team: &str, text: &str| {
        let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        let intent = Intent::MessageWrite(digest);
        let prepared = fixture
            .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
            .body(
                encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: "a".into(),
                    pane_id: "a".into(),
                    session_id: "a".into(),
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
            .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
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
            .unwrap()
            .error_for_status()
            .unwrap();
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
    let report = async |generation: &str,
                        id: &str,
                        window: &str,
                        outcome: DirectDeliveryOutcome,
                        reason: &str| {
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
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };

    let mut first = connect("generation");
    observe("generation", 1, "run:b", "run:b", "recipient-window").await;
    observe(
        "generation",
        2,
        "run:b",
        "new-conversation",
        "recipient-window",
    )
    .await;
    let message = send("run:b", "全文が届きます。\nSecond line.").await;
    let original = next(&mut first).await;
    assert_eq!(
        original.action.as_known(),
        Some(DeliveryAction::DirectHandOff)
    );
    assert_eq!(original.pane_id, "run:b");
    assert_eq!(original.window_id.as_deref(), Some("recipient-window"));
    assert!(original.expected_session_id.is_empty());
    assert_eq!(original.message.message_id, message);
    assert_eq!(original.message.body, "全文が届きます。\nSecond line.");
    assert!(!original.short_reference.is_empty());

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
    let later = send("run:b", "Second waiting Message").await;
    assert_eq!(next(&mut first).await.message.message_id, later);
    drop(first);

    let mut replacement = connect("replacement");
    observe(
        "replacement",
        1,
        "run:b",
        "new-conversation",
        "recipient-window",
    )
    .await;
    let retry = next(&mut replacement).await;
    assert_eq!(retry.delivery_id, original.delivery_id);
    assert_eq!(retry.short_reference, original.short_reference);
    assert_eq!(retry.message.body, original.message.body);
    assert_eq!(next(&mut replacement).await.message.message_id, later);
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
    let failure = next(&mut replacement).await;
    assert_eq!(failure.pane_id, "a");
    assert!(failure.message.body.contains(reason));
    assert!(failure.message.body.contains(&retry.delivery_id));

    // Both the original and its failure notice remain waiting until accepted.
    let waiting = fixture
        .transport
        .storage
        .waiting_direct_messages("node", None)
        .await
        .unwrap();
    assert_eq!(waiting.iter().filter(|row| row.pane_id == "a").count(), 1);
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
        3
    );
    assert!(!events.iter().any(|row| matches!(
        row.entry.event.transition,
        RunTransition::RegisterMessageNotice { .. }
    )));

    let digest = digest("directory-worker");
    for _ in 0..2 {
        fixture
            .transport
            .storage
            .resume_legacy_message_notices("node", (&fixture.origin, &digest))
            .await
            .unwrap();
    }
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
    observe("unrelated", 1, "run:b", "run:b", "unrelated-window").await;
    let notices = [next(&mut unrelated).await, next(&mut unrelated).await];
    assert!(notices.iter().all(|notice| {
        notice.pane_id == "a" && notice.window_id.as_deref() == Some("sender-window")
    }));
    assert!(
        notices
            .iter()
            .any(|notice| notice.message.body.contains("no longer available"))
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err()
    );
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
    let returned = next(&mut unrelated).await;
    assert_eq!(returned.pane_id, "moved-pane");
    assert_eq!(returned.delivery_id, original.delivery_id);
    assert_eq!(next(&mut unrelated).await.message.message_id, later);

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
            true,
            true,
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
        3,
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
    fixture.transport.storage.sweep_messages().await.unwrap();

    // Exercise actual issuance and the Outcome RPC in one connection. Keeping
    // the Ledger's seat at the original window also verifies that the stale
    // outcome is dropped before reaching the writer.
    let mut reoffered = adopted.clone();
    reoffered.window_id = Some("reassigned-window".into());
    fixture
        .transport
        .connections
        .send_direct("node", "unrelated", reoffered);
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
    fixture
        .transport
        .connections
        .send_direct("node", "unrelated", adopted.clone());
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
    assert_eq!(
        fixture
            .transport
            .storage
            .waiting_direct_messages("node", Some("run:c"))
            .await
            .unwrap()
            .into_iter()
            .map(|item| item.delivery_id)
            .collect::<Vec<_>>(),
        std::slice::from_ref(&started.delivery_id)
    );
    for _ in 0..2 {
        report(
            "unrelated",
            &started.delivery_id,
            "independent-window",
            DirectDeliveryOutcome::HandedOff,
            "",
        )
        .await
        .error_for_status()
        .unwrap();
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
        tokio::time::timeout(Duration::from_millis(50), unrelated.next())
            .await
            .is_err()
    );

    let message = send("run:c", "The hook arrives after Worker replacement").await;
    let offered = next(&mut unrelated).await;
    assert_eq!(offered.message.message_id, message);
    drop(unrelated);
    let mut restarted = connect("restarted");
    let hook = async |session: &str| {
        let reference = &offered.short_reference;
        let digest = Sha256::digest(reference.as_bytes());
        fixture
            .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
            .body(
                encode_proto(&RecordDeliveryReceiptRequest {
                    command_id: format!("hook-turn-started:{reference}"),
                    connection_generation: Some("restarted".into()),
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
    assert!(!hook("another-session").await.status().is_success());
    for _ in 0..2 {
        hook("run:c").await.error_for_status().unwrap();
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
    hook("cleared-independent")
        .await
        .error_for_status()
        .unwrap();
    // Another observed conversation on the same Node is still unrelated.
    assert!(!hook("cleared-conversation").await.status().is_success());
}

async fn next(stream: &mut ServiceStream<Delivery>) -> Delivery {
    tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}
