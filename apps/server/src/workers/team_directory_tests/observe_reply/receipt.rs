use super::*;
use azami_protocol::WORKER_DELIVERY_RECEIPTS_CAPABILITY;
use azami_protocol::azami::v1::{
    DeliveryAction, DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage,
    RecordDeliveryReceiptRequest, RecordDeliveryReceiptRequestOwnedView,
};
use std::{future::poll_fn, task::Poll};

#[tokio::test]
async fn message_start_receipt_leaves_admission_available_during_withdrawal() {
    Fixture::sqlite(exercise_message_start_receipt).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_message_start_receipt_leaves_admission_available_during_withdrawal() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(exercise_message_start_receipt)
        .await;
}

async fn exercise_message_start_receipt(fixture: &mut Fixture) {
    // Withdrawal acquires Node gates in name order. The recipient gate is
    // acquired first, then withdrawal waits on the unrelated dispatch.
    const BLOCKED: &str = "z-blocked-node";
    let generation = GENERATIONS[0];
    seed_control(fixture).await;
    fixture
        .seed_team("sender", "operator", "sender", CONTROL, None, None)
        .await;
    fixture.seed_at_session(PANE, "operator", SESSION).await;
    let transport = &fixture.transport;
    let connections = &transport.connections;
    connections.connect(
        PRIMARY,
        generation,
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
        ],
    );
    let mut recipient = connections.subscribe(PRIMARY, generation).unwrap();
    project(fixture, generation, vec![pane(Some(SESSION))]);
    let delivery = record_message(fixture, "Confirm the Message start").await;
    transport.push_direct_node(PRIMARY, None).await;
    let offer = next_offer(&mut recipient).await;
    assert_eq!(offer.delivery_id, delivery);
    assert!(!offer.short_reference.is_empty());
    let (_, recipient_gate) = connections.direct_gate(PRIMARY).unwrap();
    drop(recipient_gate.try_lock().unwrap());

    connections.connect(
        BLOCKED,
        "blocked",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let _blocked_subscription = connections.subscribe(BLOCKED, "blocked").unwrap();
    connections
        .report_observations(
            BLOCKED,
            ReportObservationsRequest {
                connection_generation: "blocked".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::default())),
                ..Default::default()
            },
        )
        .unwrap();
    let (reached, holding) = oneshot::channel();
    *transport
        .direct_dispatch
        .before_waiting_direct_read
        .lock()
        .unwrap() = Some(reached);
    let dispatch = transport.push_direct_node(BLOCKED, None);
    tokio::pin!(dispatch);
    let resume = tokio::select! {
        signal = holding => signal.unwrap(),
        () = &mut dispatch => panic!("unrelated dispatch returned before reaching its gate"),
    };

    let request =
        RecordDeliveryReceiptRequestOwnedView::from_owned(&RecordDeliveryReceiptRequest {
            command_id: format!("hook-turn-started:{}", offer.short_reference),
            connection_generation: Some(generation.into()),
            receipt: DeliveryReceipt {
                delivery_id: offer.short_reference.clone(),
                stage: ReceiptStage::TurnStarted.into(),
                source: ReceiptSource::AgentHook.into(),
                ..Default::default()
            }
            .into(),
            hook_evidence: DeliveryHookEvidence {
                session_id: SESSION.into(),
                token_digest: Sha256::digest(offer.short_reference.as_bytes()).to_vec(),
                ..Default::default()
            }
            .into(),
            require_input_admission: true,
            ..Default::default()
        })
        .unwrap();
    let receipt = transport.record_delivery_receipt(
        context(fixture, "directory-worker"),
        ServiceRequest::from_parts(request.view(), request.bytes()),
    );
    tokio::pin!(receipt);
    poll_fn(|cx| match receipt.as_mut().poll(cx) {
        Poll::Ready(Ok(_)) => {
            panic!("Receipt returned before its withdrawal obtained the held gate")
        }
        Poll::Ready(Err(error)) => panic!("the Server refused the fixture Receipt: {error:?}"),
        Poll::Pending if recipient_gate.try_lock().is_err() => Poll::Ready(()),
        Poll::Pending => Poll::Pending,
    })
    .await;

    let can_admit = transport.admission.try_lock().is_ok();
    let observation = ReportObservationsRequestOwnedView::from_owned(&ReportObservationsRequest {
        connection_generation: "control".into(),
        sequence: 1,
        report: Some(report_observations_request::Report::Snapshot(Box::default())),
        ..Default::default()
    })
    .unwrap();
    let observe = transport.report_observations(
        context(fixture, "control-worker"),
        ServiceRequest::from_parts(observation.view(), observation.bytes()),
    );
    let beat = heartbeat(fixture, "control-worker", "control");
    tokio::pin!(observe, beat);
    if can_admit {
        let (heartbeat_replied, observation_reply) = tokio::join!(&mut beat, &mut observe);
        assert!(heartbeat_replied);
        assert!(observation_reply.is_ok());
        assert!(futures_util::poll!(&mut receipt).is_pending());
        resume.send(()).unwrap();
        let ((), result) = tokio::join!(&mut dispatch, &mut receipt);
        assert!(result.is_ok());
    } else {
        // Both handlers start by taking admission. The Receipt is its only
        // holder here, and neither handler can reach authentication.
        assert!(futures_util::poll!(&mut beat).is_pending());
        assert!(futures_util::poll!(&mut observe).is_pending());
        resume.send(()).unwrap();
        let ((), result, heartbeat_replied, observation_reply) =
            tokio::join!(&mut dispatch, &mut receipt, &mut beat, &mut observe);
        assert!(result.is_ok());
        assert!(heartbeat_replied);
        assert!(observation_reply.is_ok());
    }

    let withdrawal = next_offer(&mut recipient).await;
    assert_eq!(withdrawal.delivery_id, delivery);
    assert_eq!(
        withdrawal.action.as_known(),
        Some(DeliveryAction::WithdrawDirect)
    );
    transport.push_direct_node(PRIMARY, None).await;
    assert!(recipient.next().now_or_never().is_none());
    assert!(
        can_admit,
        "Message start Receipt blocked another Node's heartbeat and observation until unrelated dispatch resumed"
    );
}
