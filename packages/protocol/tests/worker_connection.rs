use azami_protocol::WORKER_CONNECTION_CAPABILITY;
use azami_protocol::azami::v1::{
    Delivery, DeliveryAction, DeliveryReceipt, EnrollRequest, EnrollResponse, EnrollmentScope,
    HandshakeRequest, HandshakeResponse, PeerCompatibility, ReceiptSource, ReceiptStage,
    RecordDeliveryReceiptRequest, SubscribeDeliveriesRequest, WorkerConnection, WorkerHandshake,
    WorkerHeartbeatRequest, WorkerResources, enroll_response, handshake_response,
};
use buffa::{Message, MessageField};

fn roundtrip<T: Message + Default>(message: &T) -> T {
    T::decode_from_slice(&message.encode_to_vec()).expect("decode wire message")
}

#[test]
fn direct_outcome_offer_reference_leaves_field_seven_for_codex_checks() {
    use azami_protocol::azami::v1::ReportDirectDeliveryOutcomeRequest;

    let request = ReportDirectDeliveryOutcomeRequest {
        direct_offer_reference: Some("ref".into()),
        ..Default::default()
    };
    assert_eq!(request.encode_to_vec(), b"\x42\x03ref");
}

#[test]
fn pairing_confirmation_keeps_scope_and_node_binding() {
    let request = EnrollRequest {
        scope: EnrollmentScope::Worker.into(),
        ..Default::default()
    };
    let response = EnrollResponse {
        outcome: Some(enroll_response::Outcome::Enrolled(Box::new(
            azami_protocol::azami::v1::Enrollment {
                scope: request.scope,
                node_id: Some("node-1".to_owned()),
                ..Default::default()
            },
        ))),
        ..Default::default()
    };

    assert_eq!(roundtrip(&request), request);
    assert_eq!(roundtrip(&response), response);
}

#[test]
fn a_legacy_peer_omits_worker_extensions() {
    // HandshakeRequest containing PeerCompatibility { version: 1,
    // minimum_supported_version: 1 }, produced before Worker fields existed.
    let request = HandshakeRequest::decode_from_slice(&[0x0a, 4, 8, 1, 16, 1])
        .expect("decode legacy handshake");
    assert_eq!(request.peer.as_option().expect("peer").version, 1);
    assert!(request.worker.is_unset());
    let stream =
        SubscribeDeliveriesRequest::decode_from_slice(&[]).expect("decode legacy stream request");
    assert!(stream.connection_generation.is_none());
}

#[test]
fn reconnect_changes_transport_generation_and_preserves_receipt_identity() {
    let request = HandshakeRequest {
        peer: PeerCompatibility {
            version: 1,
            minimum_supported_version: 1,
            capabilities: vec![WORKER_CONNECTION_CAPABILITY.to_owned()],
            ..Default::default()
        }
        .into(),
        worker: WorkerHandshake {
            heartbeat_interval_ms: 5_000,
            resources: WorkerResources {
                logical_cpus: Some(4),
                available_memory_bytes: Some(0),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    assert_eq!(roundtrip(&request), request);

    let handshake = |generation: &str| HandshakeResponse {
        outcome: Some(handshake_response::Outcome::NegotiatedVersion(1)),
        worker: MessageField::some(WorkerConnection {
            node_id: "node-1".to_owned(),
            generation: generation.to_owned(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let before = roundtrip(&handshake("before-restart"));
    let after = roundtrip(&handshake("after-restart"));
    assert_eq!(before.worker.node_id, after.worker.node_id);
    assert_ne!(before.worker.generation, after.worker.generation);

    let subscribe = SubscribeDeliveriesRequest {
        connection_generation: Some(after.worker.generation.clone()),
        ..Default::default()
    };
    let heartbeat = WorkerHeartbeatRequest {
        connection_generation: after.worker.generation.clone(),
        ..Default::default()
    };
    assert_eq!(roundtrip(&subscribe), subscribe);
    assert_eq!(roundtrip(&heartbeat), heartbeat);

    let offer = Delivery {
        delivery_id: "delivery-1".to_owned(),
        action: DeliveryAction::HandOff.into(),
        ..Default::default()
    };
    let reconcile = roundtrip(&Delivery {
        action: DeliveryAction::Reconcile.into(),
        ..offer.clone()
    });
    assert_eq!(reconcile.delivery_id, offer.delivery_id);
    assert_eq!(reconcile.action, DeliveryAction::Reconcile);

    let receipt = RecordDeliveryReceiptRequest {
        command_id: "receipt-command-1".to_owned(),
        receipt: DeliveryReceipt {
            delivery_id: reconcile.delivery_id,
            stage: ReceiptStage::Received.into(),
            source: ReceiptSource::Worker.into(),
            ..Default::default()
        }
        .into(),
        connection_generation: Some(before.worker.generation.clone()),
        ..Default::default()
    };
    let retry = roundtrip(&RecordDeliveryReceiptRequest {
        connection_generation: subscribe.connection_generation,
        ..receipt.clone()
    });
    assert_eq!(retry.command_id, receipt.command_id);
    assert_eq!(retry.receipt, receipt.receipt);
    assert_ne!(retry.connection_generation, receipt.connection_generation);
}

#[test]
fn direct_message_wire_coexists_with_owned_handoff() {
    use azami_protocol::azami::v1::{
        DIRECT_DELIVERY_SERVICE_REPORT_DIRECT_DELIVERY_OUTCOME_SPEC, DirectDeliveryOutcome,
        DirectDeliveryRoute, ReportDirectDeliveryOutcomeRequest, TeamMessageRequest,
        TeamMessageResponse, team_message_request, team_message_response,
    };

    // Encoded by protoc against the deployed schema at cf52b469. A returning
    // offer keeps the direct action, the original body, and its pickup reference.
    let direct_bytes = b"\x0a\x12delivery:message:m\x32\x12\x0a\x09message:m\x12\x05Hello\x38\x05\x42\x07session\x50\x02\x62\x08abcd1234\x7a\x06window\x80\x01\x01";
    let direct = Delivery::decode_from_slice(direct_bytes).unwrap();
    assert_eq!(direct.delivery_id, "delivery:message:m");
    assert_eq!(
        direct.action.as_known(),
        Some(DeliveryAction::DirectHandOff)
    );
    assert_eq!(direct.message.body, "Hello");
    assert_eq!(direct.short_reference, "abcd1234");
    assert_eq!(direct.window_id.as_deref(), Some("window"));
    assert!(direct.retransmission);
    assert!(direct.owned_binding_revision.is_none());
    assert_eq!(direct.encode_to_vec(), direct_bytes);

    let outcome_bytes = b"\x0a\x12delivery:message:m\x12\x06worker\x18\x01\x28\x01\x32\x06window";
    let outcome = ReportDirectDeliveryOutcomeRequest::decode_from_slice(outcome_bytes).unwrap();
    assert_eq!(
        DIRECT_DELIVERY_SERVICE_REPORT_DIRECT_DELIVERY_OUTCOME_SPEC.procedure,
        "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome"
    );
    assert_eq!(outcome.delivery_id, direct.delivery_id);
    assert_eq!(
        outcome.outcome.as_known(),
        Some(DirectDeliveryOutcome::HandedOff)
    );
    assert_eq!(
        outcome.route.as_known(),
        Some(DirectDeliveryRoute::SessionQueue)
    );
    assert_eq!(outcome.window_id, direct.window_id);
    assert_eq!(outcome.encode_to_vec(), outcome_bytes);

    let sent = TeamMessageRequest::decode_from_slice(b"\x2a\x02\x08\x01").unwrap();
    assert!(
        matches!(sent.action, Some(team_message_request::Action::ListSent(list)) if list.undelivered)
    );
    let reply_bytes = b"\x2a\x18\x0a\x16\x0a\x14\x0a\x09message:m\x4a\x07started";
    let reply = TeamMessageResponse::decode_from_slice(reply_bytes).unwrap();
    assert_eq!(reply.encode_to_vec(), reply_bytes);
    let Some(team_message_response::Result::Sent(page)) = reply.result else {
        panic!("expected the sent Message page");
    };
    assert_eq!(
        page.messages[0].receipt.message_id,
        direct.message.message_id
    );
    assert_eq!(
        page.messages[0].receipt.delivery_stage.as_deref(),
        Some("started")
    );

    // Encoded against 451bfe41. These additions use separate field/action numbers.
    let owned_bytes = b"\x38\x04\x72\x0eowned-revision";
    let owned = Delivery::decode_from_slice(owned_bytes).unwrap();
    assert_eq!(owned.action.as_known(), Some(DeliveryAction::FencedHandOff));
    assert_eq!(
        owned.owned_binding_revision.as_deref(),
        Some("owned-revision")
    );
    assert_eq!(owned.encode_to_vec(), owned_bytes);
}
