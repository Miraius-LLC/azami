use std::{env, fs, sync::Arc, time::Instant};

use azami_client::{CaCertificates, Client, Credential};
use rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
use sqlx::{Connection, PgConnection};
use tokio::net::TcpStream;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    for _ in 0..2 {
        let start = Instant::now();
        match args[1].as_str() {
            "random" => {
                #[cfg(aws_provider)]
                let provider = rustls::crypto::aws_lc_rs::default_provider();
                #[cfg(not(aws_provider))]
                let provider = rustls::crypto::ring::default_provider();
                let mut bytes = [0u8; 32];
                let fill_started = Instant::now();
                provider.secure_random.fill(&mut bytes).map_err(|_| "RNG operation failed")?;
                std::hint::black_box(bytes);
                println!("{}\t{}", fill_started.elapsed().as_nanos(), fill_started.duration_since(start).as_nanos());
            }
            "auth" => {
                let cert = fs::read(&args[3])?;
                let credential = Credential::Worker("tls-lab-synthetic-credential".into());
                let client = Client::new(&args[2], 2_000, credential)?
                    .with_private_ca(CaCertificates::from_pem(&cert)?)?;
                let enrolled = client.inspect_worker_enrollment().await?;
                assert_eq!(enrolled.node_id, "node:fixture");
                assert!(enrolled.teams.is_empty());
                println!("{}\tworker-enrollment", start.elapsed().as_nanos());
            }
            "handshake" => {
                let mut roots = rustls::RootCertStore::empty();
                for cert in CertificateDer::pem_file_iter(&args[3])? {
                    roots.add(cert?)?;
                }
                #[cfg(aws_provider)]
                let provider = rustls::crypto::aws_lc_rs::default_provider();
                #[cfg(not(aws_provider))]
                let provider = rustls::crypto::ring::default_provider();
                let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
                    .with_safe_default_protocol_versions()?
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
                let tcp = TcpStream::connect(&args[2]).await?;
                tcp.set_nodelay(true)?;
                let tls_started = Instant::now();
                let tls = tokio_rustls::TlsConnector::from(Arc::new(tls))
                    .connect(ServerName::try_from("127.0.0.1")?, tcp)
                    .await?;
                let (_, connection) = tls.get_ref();
                println!(
                    "{}\t{:?}\t{:?}\t{}",
                    tls_started.elapsed().as_nanos(),
                    connection.protocol_version(),
                    connection.negotiated_key_exchange_group().map(|group| group.name()),
                    tls_started.duration_since(start).as_nanos(),
                );
            }
            "postgres" => {
                let options = args[2].parse::<sqlx::postgres::PgConnectOptions>()?;
                let start = Instant::now();
                let mut pg = PgConnection::connect_with(&options).await?;
                let duration = start.elapsed().as_nanos();
                let encrypted: bool = sqlx::query_scalar(
                    "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
                )
                .fetch_one(&mut pg)
                .await?;
                assert!(encrypted, "connection has no TLS");
                pg.close().await?;
                println!("{duration}\tverified");
            }
            _ => panic!("unknown probe"),
        }
    }
    Ok(())
}
