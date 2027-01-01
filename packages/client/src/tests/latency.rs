use std::sync::Mutex;

use azami_protocol::azami::v1::{
    FORMATION_SERVICE_START_RUN_SPEC, FormationServiceClient, HandshakeServiceClient,
    StartRunRequest, StartRunResponse,
};
use connectrpc::{ErrorCode, client::ClientConfig};
use tokio::time::{Instant, sleep, timeout_at};

use super::{
    Arc, Bytes, Client, Credential, HANDSHAKE_SERVICE_HANDSHAKE_SPEC, HandshakeRequest, HeaderMap,
    IntoResponse, Message, PeerCompatibility, Router, SecretString, State, StatusCode, TestServer,
    UNARY_RETRY_DELAY, handshake_response, header, post, protobuf,
};
use crate::{
    HIGHEST_WIRE_VERSION, MINIMUM_WIRE_VERSION, OriginTransport, call_options, negotiated_version,
    validate_origin,
};

const BUDGET_MS: u64 = 5_000;
const FIXTURE_TOKEN: &str = "fixture-credential";
const PAIRS: usize = 100;

#[derive(Clone, Copy, Debug)]
enum Operation {
    Cold,
    Warm,
    Recovery,
}

impl Operation {
    fn counts(self) -> (usize, usize, usize) {
        match self {
            Self::Cold => (1, 0, 0),
            Self::Warm => (1, 1, 1),
            Self::Recovery => (2, 2, 1),
        }
    }
}

struct Sample {
    operation: Operation,
    request: StartRunRequest,
    handshakes: usize,
    starts: usize,
    commits: usize,
}

async fn direct(
    origin: &http::Uri,
    credential: &Credential,
    operation: Operation,
    request: &StartRunRequest,
) -> Vec<u8> {
    let deadline = Instant::now() + std::time::Duration::from_millis(BUDGET_MS);
    for attempt in 0..=1 {
        let bearer = credential.bearer_header().unwrap();
        let transport = OriginTransport::new(None).unwrap();
        let config = ClientConfig::new(origin.clone());
        let stub = HandshakeServiceClient::new(transport.clone(), config.clone());
        let handshake = HandshakeRequest {
            peer: PeerCompatibility {
                minimum_supported_version: MINIMUM_WIRE_VERSION,
                version: HIGHEST_WIRE_VERSION,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let options = call_options(&bearer, deadline).unwrap();
        let reply = timeout_at(deadline, stub.handshake_with_options(handshake, options))
            .await
            .unwrap()
            .unwrap();
        let version = negotiated_version(&reply.into_owned()).unwrap();
        assert_eq!(version, 1);
        if matches!(operation, Operation::Cold) {
            return version.to_le_bytes().to_vec();
        }

        let stub = FormationServiceClient::new(transport, config);
        let options = call_options(&bearer, deadline).unwrap();
        let reply = timeout_at(
            deadline,
            stub.start_run_with_options(request.clone(), options),
        )
        .await
        .unwrap();
        match reply {
            Ok(reply) => return reply.into_owned().encode_to_vec(),
            Err(error) => {
                assert_eq!(attempt, 0);
                assert!(matches!(operation, Operation::Recovery));
                assert_eq!(error.code, ErrorCode::Unavailable);
                assert!(deadline.saturating_duration_since(Instant::now()) > UNARY_RETRY_DELAY);
                sleep(UNARY_RETRY_DELAY).await;
            }
        }
    }
    unreachable!("each recovery has exactly one retry");
}

#[tokio::test]
#[ignore = "opt-in loopback latency experiment"]
async fn connect_latency() {
    let sample = Arc::new(Mutex::new(None::<Sample>));
    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(
                |State(sample): State<Arc<Mutex<Option<Sample>>>>,
                 headers: HeaderMap,
                 body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                    let request = HandshakeRequest::decode(&mut body.as_ref()).unwrap();
                    let peer = request.peer.as_option().unwrap();
                    assert_eq!((peer.minimum_supported_version, peer.version), (1, 1));
                    sample.lock().unwrap().as_mut().unwrap().handshakes += 1;
                    handshake_response(1, 1, 1)
                },
            ),
        )
        .route(
            FORMATION_SERVICE_START_RUN_SPEC.procedure,
            post(
                |State(sample): State<Arc<Mutex<Option<Sample>>>>,
                 headers: HeaderMap,
                 body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                    let request = StartRunRequest::decode(&mut body.as_ref()).unwrap();
                    let mut guard = sample.lock().unwrap();
                    let sample = guard.as_mut().unwrap();
                    assert_eq!(request, sample.request);
                    sample.starts += 1;
                    if sample.starts == 1 {
                        sample.commits += 1;
                        if matches!(sample.operation, Operation::Recovery) {
                            return StatusCode::SERVICE_UNAVAILABLE.into_response();
                        }
                    }
                    protobuf(&run_reply())
                },
            ),
        )
        .with_state(sample.clone());
    let server = TestServer::start(router).await;
    let credential = || Credential::Client(SecretString::from(FIXTURE_TOKEN));
    let baseline = credential();
    let origin = validate_origin(&server.origin).unwrap();
    let client = Client::new(&server.origin, BUDGET_MS, credential()).unwrap();
    let mut samples = Vec::new();

    for (series, compare_client) in [("AA", false), ("AB", true)] {
        for operation in [Operation::Cold, Operation::Warm, Operation::Recovery] {
            for pair in 0..PAIRS + 5 {
                let order = if pair % 2 == 0 { [0, 1] } else { [1, 0] };
                for arm in order {
                    let request = StartRunRequest {
                        command_id: "fixture-command".to_owned(),
                        formation_toml: "version = 1".to_owned(),
                        ..Default::default()
                    };
                    *sample.lock().unwrap() = Some(Sample {
                        operation,
                        request: request.clone(),
                        handshakes: 0,
                        starts: 0,
                        commits: 0,
                    });
                    let started = Instant::now();
                    let bytes = if compare_client && arm == 1 {
                        match operation {
                            Operation::Cold => {
                                let _reader = client.clone().into_report_reader().await.unwrap();
                                1_u32.to_le_bytes().to_vec()
                            }
                            _ => client.start_run(request).await.unwrap().encode_to_vec(),
                        }
                    } else {
                        direct(&origin, &baseline, operation, &request).await
                    };
                    let elapsed = started.elapsed();
                    let trace = sample.lock().unwrap().take().unwrap();
                    assert_eq!(
                        (trace.handshakes, trace.starts, trace.commits),
                        operation.counts()
                    );
                    let expected = match operation {
                        Operation::Cold => 1_u32.to_le_bytes().to_vec(),
                        _ => run_reply().encode_to_vec(),
                    };
                    assert_eq!(bytes, expected);
                    if pair >= 5 {
                        samples.push((series, operation, pair - 5, arm, elapsed.as_nanos()));
                    }
                }
            }
        }
    }

    println!("series,operation,pair,arm,nanoseconds");
    for (series, operation, pair, arm, nanos) in samples {
        println!("{series},{operation:?},{pair},{arm},{nanos}");
    }
}

fn run_reply() -> StartRunResponse {
    StartRunResponse {
        run_id: "fixture-run".to_owned(),
        ..Default::default()
    }
}
