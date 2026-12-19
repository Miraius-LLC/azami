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
fn omitted_worker_fields_stay_unset_on_decode() {
    let request = roundtrip(&HandshakeRequest {
        peer: PeerCompatibility {
            version: 1,
            minimum_supported_version: 1,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    });
    let peer = request.peer.as_option().expect("peer");
    assert_eq!(peer.version, 1);
    assert_eq!(peer.minimum_supported_version, 1);
    assert!(peer.capabilities.is_empty());
    assert!(request.worker.is_unset());

    let stream = roundtrip(&SubscribeDeliveriesRequest::default());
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
        action: DeliveryAction::FencedHandOff.into(),
        ..Default::default()
    };
    assert_eq!(
        roundtrip(&offer).action.as_known(),
        Some(DeliveryAction::FencedHandOff)
    );
    let legacy = roundtrip(&Delivery {
        action: DeliveryAction::HandOff.into(),
        ..offer.clone()
    });
    assert_eq!(legacy.action.as_known(), Some(DeliveryAction::HandOff));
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
