use super::*;
use azami_formation::RunTransition;
use azami_protocol::{
    FORMATION_PREPARATION_HEADER, WORKER_DIRECT_DELIVERY_CAPABILITY,
    azami::v1::{
        DeliveryAction, DirectDeliveryOutcome, ExecuteFormationEntryRequest,
        ExecuteFormationEntryResponse, PrepareFormationEntryRequest, PrepareFormationEntryResponse,
        PrepareTeamMessage, ReportDirectDeliveryOutcomeRequest, SubmitTeamMessage,
        execute_formation_entry_request::Command, prepare_team_message::Destination,
    },
    formation_entry::Intent,
};
use futures_util::StreamExt as _;
use sha2::Sha256;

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
    for team in ["a", "run:b", "run:c"] {
        fixture.seed(team, "owner").await;
    }
    let connect = |generation: &str| {
        fixture.transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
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
    let observe = async |generation: &str| {
        let panes = [
            ("a", "a"),
            ("run:b", "new-conversation"),
            ("run:c", "run:c"),
        ]
        .into_iter()
        .map(|(pane, session)| ObservedPane {
            pane_id: pane.into(),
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
        assert_eq!(receipt.notice_state, "pending");
        receipt.message_id
    };
    let report =
        async |generation: &str, id: &str, outcome: DirectDeliveryOutcome, reason: &str| {
            fixture
                .rpc(
                    "DirectDeliveryService/ReportDirectDeliveryOutcome",
                    "directory-worker",
                )
                .body(
                    encode_proto(&ReportDirectDeliveryOutcomeRequest {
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
    observe("generation").await;
    let message = send("run:b", "全文が届きます。\nSecond line.").await;
    let original = next(&mut first).await;
    assert_eq!(
        original.action.as_known(),
        Some(DeliveryAction::DirectHandOff)
    );
    assert_eq!(original.pane_id, "run:b");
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
    observe("replacement").await;
    let retry = next(&mut replacement).await;
    assert_eq!(retry.delivery_id, original.delivery_id);
    assert_eq!(retry.short_reference, original.short_reference);
    assert_eq!(retry.message.body, original.message.body);
    assert_eq!(next(&mut replacement).await.message.message_id, later);
    assert!(
        !report(
            "generation",
            &original.delivery_id,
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
    assert_eq!(legacy.len(), 2);
    assert!(
        legacy
            .iter()
            .any(|offer| offer.delivery.0 == retry.delivery_id)
    );
    assert!(
        !legacy
            .iter()
            .any(|offer| offer.delivery.0 == independent.delivery_id)
    );
}

async fn next(stream: &mut ServiceStream<Delivery>) -> Delivery {
    tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}
