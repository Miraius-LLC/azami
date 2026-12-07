use azami_protocol::azami::v1::{HandshakeRequest, PeerCompatibility};
use buffa::Message;

#[test]
fn handshake_round_trips_through_protobuf() {
    let request = HandshakeRequest {
        peer: PeerCompatibility {
            version: 3,
            minimum_supported_version: 1,
            capabilities: vec!["delivery.receipts".to_owned()],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };

    let wire = request.encode_to_vec();
    let decoded =
        HandshakeRequest::decode(&mut wire.as_slice()).expect("decode the generated handshake");
    assert_eq!(decoded, request);
}
