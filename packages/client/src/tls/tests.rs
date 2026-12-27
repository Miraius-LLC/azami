use std::{sync::Arc, time::Duration};

use rcgen::{
    BasicConstraints, Certificate, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer,
    KeyPair, KeyUsagePurpose, date_time_ymd,
};
use rustls::{
    CertificateError, Error,
    client::danger::ServerCertVerifier as _,
    pki_types::{ServerName, UnixTime},
};
use rustls_platform_verifier::Verifier;

fn fixture_ca() -> (Certificate, Issuer<'static, KeyPair>) {
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let key = KeyPair::generate().unwrap();
    let cert = params.self_signed(&key).unwrap();
    (cert, Issuer::new(params, key))
}

fn january_first(year: i32) -> UnixTime {
    let timestamp = date_time_ymd(year, 1, 1)
        .unix_timestamp()
        .try_into()
        .unwrap();
    UnixTime::since_unix_epoch(Duration::from_secs(timestamp))
}

#[test]
#[allow(
    deprecated,
    reason = "Use the same explicit provider as the production TLS configuration"
)]
fn platform_verification_checks_trust_hostname_and_expiration() {
    let (root, issuer) = fixture_ca();
    let (_, unrelated_issuer) = fixture_ca();
    let verifier = Verifier::new_with_extra_roots(
        [root.der().clone()],
        Arc::new(rustls::crypto::ring::default_provider()),
    )
    .unwrap();

    let mut params = CertificateParams::new(vec!["server.example.test".into()]).unwrap();
    params.not_before = date_time_ymd(2025, 1, 1);
    params.not_after = date_time_ymd(2027, 1, 1);
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let leaf_key = KeyPair::generate().unwrap();
    let leaf = params.signed_by(&leaf_key, &issuer).unwrap();
    let untrusted_leaf = params.signed_by(&leaf_key, &unrelated_issuer).unwrap();
    let name = ServerName::try_from("server.example.test").unwrap();
    let wrong_name = ServerName::try_from("different.example.test").unwrap();
    let valid_time = january_first(2026);

    verifier
        .verify_server_cert(leaf.der(), &[], &name, &[], valid_time)
        .unwrap();
    assert!(matches!(
        verifier.verify_server_cert(untrusted_leaf.der(), &[], &name, &[], valid_time),
        Err(Error::InvalidCertificate(_))
    ));
    assert!(matches!(
        verifier.verify_server_cert(leaf.der(), &[], &wrong_name, &[], valid_time),
        Err(Error::InvalidCertificate(CertificateError::NotValidForName))
    ));
    assert!(matches!(
        verifier.verify_server_cert(leaf.der(), &[], &name, &[], january_first(2028)),
        Err(Error::InvalidCertificate(_))
    ));
}

/// Wait for the production transport to receive HTTP/2 headers before resetting
/// the stream. No response DATA is sent.
#[allow(
    deprecated,
    reason = "Use the same explicit provider as the production TLS configuration"
)]
pub(crate) async fn http2_unary_response_reset() -> connectrpc::ConnectError {
    use std::{
        io::{Read as _, Write as _},
        sync::mpsc,
    };

    use azami_protocol::azami::v1::{ExecuteFormationEntryRequest, WorkerServiceClient};
    use connectrpc::{
        ConnectError,
        client::{BoxFuture, ClientBody, ClientConfig, ClientTransport},
    };
    use http::{Request, Response, Version};
    use rustls::pki_types::PrivatePkcs8KeyDer;

    use crate::{ObservedBody, OriginTransport};

    #[derive(Clone)]
    struct SignalHeaders(OriginTransport, mpsc::Sender<()>);

    impl ClientTransport for SignalHeaders {
        type ResponseBody = ObservedBody;
        type Error = ConnectError;

        fn send(
            &self,
            request: Request<ClientBody>,
        ) -> BoxFuture<'static, Result<Response<Self::ResponseBody>, Self::Error>> {
            let response = self.0.send(request);
            let received = self.1.clone();
            Box::pin(async move {
                let response = response.await?;
                assert_eq!(response.version(), Version::HTTP_2);
                received.send(()).unwrap();
                Ok(response)
            })
        }
    }

    let (root, issuer) = fixture_ca();
    let key = KeyPair::generate().unwrap();
    let params = CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
    let certificate = params.signed_by(&key, &issuer).unwrap();
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![certificate.der().clone()],
        PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
    )
    .unwrap();
    config.alpn_protocols = vec![b"h2".to_vec()];

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let deadline = Duration::from_secs(5);
    let (received, headers) = mpsc::channel();
    let (finished, exchange) = mpsc::channel();
    let server = tokio::spawn(async move {
        let (socket, _) = tokio::time::timeout(deadline, listener.accept())
            .await
            .unwrap()
            .unwrap();
        let socket = socket.into_std().unwrap();
        socket.set_nonblocking(false).unwrap();
        tokio::task::spawn_blocking(move || {
            socket.set_read_timeout(Some(deadline)).unwrap();
            socket.set_write_timeout(Some(deadline)).unwrap();
            let connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
            let mut socket = rustls::StreamOwned::new(connection, socket);
            let mut preface = [0; 24];
            socket.read_exact(&mut preface).unwrap();
            assert_eq!(&preface, b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
            assert_eq!(socket.conn.alpn_protocol(), Some(b"h2".as_slice()));

            socket.write_all(&[0, 0, 0, 4, 0, 0, 0, 0, 0]).unwrap(); // SETTINGS
            socket.flush().unwrap();
            let mut header = [0; 9];
            loop {
                socket.read_exact(&mut header).unwrap();
                let length = u32::from_be_bytes([0, header[0], header[1], header[2]]);
                let mut payload = vec![0; usize::try_from(length).unwrap()];
                socket.read_exact(&mut payload).unwrap();
                if header[3] == 1 {
                    break;
                }
            }
            assert_eq!(&header[5..], &[0, 0, 0, 1]);
            // HEADERS on stream 1 with :status 200 and content-type application/proto.
            socket
                .write_all(b"\0\0\x15\x01\x04\0\0\0\x01\x88\x0f\x10\x11application/proto")
                .unwrap();
            socket.flush().unwrap();
            headers.recv_timeout(deadline).unwrap();
            // RST_STREAM, stream 1, INTERNAL_ERROR.
            socket
                .write_all(&[0, 0, 4, 3, 0, 0, 0, 0, 1, 0, 0, 0, 2])
                .unwrap();
            socket.flush().unwrap();
            exchange.recv_timeout(deadline).unwrap();
        })
        .await
        .unwrap();
    });

    let mut roots = rustls::RootCertStore::empty();
    roots.add(root.der().clone()).unwrap();
    let transport = SignalHeaders(OriginTransport::new(Some(&roots)).unwrap(), received);
    let client = WorkerServiceClient::new(transport, ClientConfig::new(origin.parse().unwrap()));
    let result = tokio::time::timeout(
        deadline,
        client.execute_formation_entry(ExecuteFormationEntryRequest::default()),
    )
    .await;
    let _ = finished.send(());
    server.await.unwrap();
    result.unwrap().unwrap_err()
}
