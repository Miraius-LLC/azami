//! Deployment-bound administration over a private Unix socket.

use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, ErrorKind, Read as _, Write as _},
    os::unix::fs::{FileTypeExt as _, MetadataExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use azami_storage::{
    LedgerError, Storage,
    code_enrollment::{self as enrollment, ClientStatus, Digest, Reply},
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    time::timeout,
};

use crate::{ApiAdmission, ServerPhase, config::EnrollmentAdmin};

const SOCKET: &str = "enrollment.sock";
const IDENTITY: &str = "enrollment.instance";
const LOCK: &str = "enrollment.lock";
const FRAME_LIMIT: usize = 8192;
const DEADLINE: Duration = Duration::from_secs(15);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Preview {
        code: String,
    },
    Decide {
        handle: String,
        phrase: Option<String>,
    },
    ApprovalStatus {
        handle: String,
    },
    Cancel {
        attempt: String,
    },
    ClientStatus {
        credential_id: String,
    },
    RevokeClient {
        credential_id: String,
    },
    RevokeWorker {
        node_id: String,
    },
    Reset,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Preview(enrollment::Preview),
    Attempt(enrollment::Attempt),
    ClientStatus(ClientStatus),
    Changed,
    Refused(enrollment::Refusal),
    OutcomeUnknown,
}

/// Use the same attempt projection as the HTTPS approval path.
pub fn approval_attempt(
    value: enrollment::Attempt,
) -> azami_protocol::azami::v1::CodeEnrollmentAttempt {
    crate::workers::code_enrollment::attempt(value)
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Local enrollment administration is not configured")]
    MissingConfiguration,
    #[error("Use the Server service UID and its canonical owner-only enrollment directory")]
    UnsafeEndpoint,
    #[error("The selected enrollment deployment or instance could not be verified")]
    WrongInstance,
    #[error("The enrollment administration exchange failed")]
    Connection(#[source] io::Error),
    #[error("The enrollment administration response did not arrive")]
    ResponseLost,
}

#[derive(Serialize, Deserialize, Eq, PartialEq)]
struct Identity {
    origin: String,
    instance: String,
    deployment: PathBuf,
    device: u64,
    inode: u64,
}

#[derive(Serialize, Deserialize)]
struct Frame {
    identity: Identity,
    request: Request,
}

pub(crate) struct Endpoint {
    listener: UnixListener,
    identity: Identity,
    directory: PathBuf,
    uid: u32,
    _lock: File,
}

impl Endpoint {
    pub(crate) fn bind(config: &EnrollmentAdmin, deployment: Option<&Path>) -> Result<Self, Error> {
        let deployment = deployment_path(deployment)?;
        let uid = nix::unistd::geteuid().as_raw();
        let directory = config.runtime_directory.clone();
        verify_directory(&directory, uid)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(nix::libc::O_NOFOLLOW)
            .open(directory.join(LOCK))
            .map_err(Error::Connection)?;
        let metadata = lock.metadata().map_err(Error::Connection)?;
        if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o777 != 0o600 {
            return Err(Error::UnsafeEndpoint);
        }
        lock.try_lock().map_err(|_| Error::UnsafeEndpoint)?;
        let socket = directory.join(SOCKET);
        let instance = directory.join(IDENTITY);
        // Only a process owning the deployment lock may replace its stale endpoints.
        remove_owned(&socket, uid, true)?;
        remove_owned(&instance, uid, false)?;
        let listener = UnixListener::bind(&socket).map_err(Error::Connection)?;
        let setup = (|| {
            let metadata = socket_metadata(&socket, uid)?;
            let identity = Identity {
                origin: config.origin.clone(),
                instance: uuid::Uuid::new_v4().to_string(),
                deployment,
                device: metadata.dev(),
                inode: metadata.ino(),
            };
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&instance)
                .map_err(Error::Connection)?;
            file.write_all(&encode(&identity)?)
                .map_err(Error::Connection)?;
            Ok(identity)
        })();
        let identity = match setup {
            Ok(identity) => identity,
            Err(error) => {
                let _ = remove_owned(&socket, uid, true);
                let _ = remove_owned(&instance, uid, false);
                return Err(error);
            }
        };
        Ok(Self {
            listener,
            identity,
            directory,
            uid,
            _lock: lock,
        })
    }

    pub(crate) async fn serve(
        &self,
        config: &EnrollmentAdmin,
        code_key: Option<Digest>,
        storage: &Arc<Storage>,
        workers: &crate::workers::WorkerTransport,
        admission: &ApiAdmission,
    ) -> io::Result<()> {
        loop {
            let (mut stream, _) = self.listener.accept().await?;
            if !stream.peer_cred().is_ok_and(|peer| peer.uid() == self.uid) {
                continue;
            }
            let identity = encode(&self.identity).map_err(io::Error::other)?;
            if !matches!(
                timeout(DEADLINE, stream.write_all(&identity)).await,
                Ok(Ok(()))
            ) {
                continue;
            }
            let Ok(Ok(frame)) = timeout(DEADLINE, read_frame::<Frame>(&mut stream)).await else {
                continue;
            };
            if frame.identity != self.identity {
                continue;
            }
            let response = {
                let _admission = admission.active.read().await;
                if *admission.phase.borrow() != ServerPhase::Ready || !admission.reader.is_current()
                {
                    Response::Refused(enrollment::Refusal::RegistryUnavailable)
                } else {
                    execute(config, code_key.as_ref(), storage, workers, frame.request).await
                }
            };
            if let Ok(bytes) = encode(&response) {
                let _ = timeout(DEADLINE, stream.write_all(&bytes)).await;
            }
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = remove_owned(&self.directory.join(IDENTITY), self.uid, false);
        let _ = remove_owned(&self.directory.join(SOCKET), self.uid, true);
    }
}

pub async fn request(config: &crate::Config, request: Request) -> Result<Response, Error> {
    let deployment = deployment_path(config.deployment_file())?;
    let config = config
        .enrollment_admin
        .as_ref()
        .ok_or(Error::MissingConfiguration)?;
    let uid = nix::unistd::geteuid().as_raw();
    verify_directory(&config.runtime_directory, uid)?;
    let socket = config.runtime_directory.join(SOCKET);
    let identity = identity_file(&config.runtime_directory.join(IDENTITY), uid)?;
    let matches_socket = || -> Result<bool, Error> {
        let metadata = socket_metadata(&socket, uid)?;
        Ok(metadata.dev() == identity.device && metadata.ino() == identity.inode)
    };
    if identity.origin != config.origin || identity.deployment != deployment || !matches_socket()? {
        return Err(Error::WrongInstance);
    }
    let mut stream = timeout(DEADLINE, UnixStream::connect(&socket))
        .await
        .map_err(|_| Error::WrongInstance)?
        .map_err(Error::Connection)?;
    if !stream.peer_cred().is_ok_and(|peer| peer.uid() == uid) || !matches_socket()? {
        return Err(Error::WrongInstance);
    }
    let remote = timeout(DEADLINE, read_frame::<Identity>(&mut stream))
        .await
        .map_err(|_| Error::WrongInstance)??;
    if identity != remote {
        return Err(Error::WrongInstance);
    }
    let frame = encode(&Frame { identity, request })?;
    timeout(DEADLINE, stream.write_all(&frame))
        .await
        .map_err(|_| Error::ResponseLost)?
        .map_err(|_| Error::ResponseLost)?;
    timeout(DEADLINE, read_frame(&mut stream))
        .await
        .map_err(|_| Error::ResponseLost)?
        .map_err(|_| Error::ResponseLost)
}

fn deployment_path(path: Option<&Path>) -> Result<PathBuf, Error> {
    fs::canonicalize(path.ok_or(Error::MissingConfiguration)?).map_err(Error::Connection)
}

fn verify_directory(path: &Path, uid: u32) -> Result<(), Error> {
    let metadata = fs::symlink_metadata(path).map_err(Error::Connection)?;
    let canonical = fs::canonicalize(path).map_err(Error::Connection)?;
    if !metadata.is_dir()
        || metadata.uid() != uid
        || metadata.mode() & 0o777 != 0o700
        || path != canonical
    {
        return Err(Error::UnsafeEndpoint);
    }
    Ok(())
}

fn socket_metadata(path: &Path, uid: u32) -> Result<Metadata, Error> {
    let metadata = fs::symlink_metadata(path).map_err(Error::Connection)?;
    if !metadata.file_type().is_socket() || metadata.uid() != uid {
        return Err(Error::UnsafeEndpoint);
    }
    Ok(metadata)
}

fn identity_file(path: &Path, uid: u32) -> Result<Identity, Error> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)
        .map_err(Error::Connection)?;
    let metadata = file.metadata().map_err(Error::Connection)?;
    if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o777 != 0o600 {
        return Err(Error::UnsafeEndpoint);
    }
    serde_json::from_reader(file.take(FRAME_LIMIT as u64)).map_err(|_| Error::WrongInstance)
}

fn remove_owned(path: &Path, uid: u32, socket: bool) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.uid() == uid
                && if socket {
                    metadata.file_type().is_socket()
                } else {
                    metadata.is_file() && metadata.mode() & 0o777 == 0o600
                } =>
        {
            fs::remove_file(path).map_err(Error::Connection)
        }
        Ok(_) => Err(Error::UnsafeEndpoint),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Error::Connection(error)),
    }
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, Error> {
    let mut bytes = serde_json::to_vec(value).map_err(|_| Error::WrongInstance)?;
    if bytes.len() >= FRAME_LIMIT {
        return Err(Error::WrongInstance);
    }
    bytes.push(b'\n');
    Ok(bytes)
}

async fn read_frame<T: serde::de::DeserializeOwned>(stream: &mut UnixStream) -> Result<T, Error> {
    let mut bytes = Vec::new();
    BufReader::new(stream.take(FRAME_LIMIT as u64))
        .read_until(b'\n', &mut bytes)
        .await
        .map_err(Error::Connection)?;
    if bytes.last() != Some(&b'\n') {
        return Err(Error::WrongInstance);
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::WrongInstance)
}

async fn execute(
    config: &EnrollmentAdmin,
    key: Option<&Digest>,
    storage: &Storage,
    workers: &crate::workers::WorkerTransport,
    request: Request,
) -> Response {
    use enrollment::Refusal;
    let authority = config.bootstrap;
    let origin = config.origin.as_str();
    let operation = match &request {
        Request::ClientStatus { credential_id } => {
            return match storage.enrolled_client_status(origin, credential_id).await {
                Ok(status) => Response::ClientStatus(status),
                Err(_) => Response::Refused(Refusal::RegistryUnavailable),
            };
        }
        Request::RevokeClient { credential_id } => {
            return change(
                storage
                    .revoke_enrolled_client(origin, credential_id, &authority)
                    .await,
            );
        }
        Request::RevokeWorker { node_id } => {
            return change(
                workers
                    .revoke_worker_locally(origin, node_id, &authority)
                    .await,
            );
        }
        Request::Reset => return change(storage.reset_enrollment_registry(&authority).await),
        Request::Preview { code } => enrollment::Request::Preview { authority, code },
        Request::Decide { handle, phrase } => enrollment::Request::Decide {
            authority,
            handle,
            decision: phrase
                .as_deref()
                .map_or(enrollment::Decision::Deny, enrollment::Decision::Approve),
        },
        Request::ApprovalStatus { handle } => {
            enrollment::Request::ApprovalStatus { authority, handle }
        }
        Request::Cancel { attempt } => enrollment::Request::CancelByOperator {
            authority,
            id: attempt,
        },
    };
    let Some(code_key) = key else {
        return Response::Refused(Refusal::RegistryUnavailable);
    };
    match storage
        .code_enrollment(
            enrollment::Registry {
                origin,
                source: "local",
                code_key,
            },
            operation,
        )
        .await
    {
        Ok(Ok(Reply::Preview(preview))) => Response::Preview(preview),
        Ok(Ok(Reply::Attempt(attempt))) => Response::Attempt(attempt),
        Ok(Err(error)) => Response::Refused(error),
        Err(LedgerError::CommitUnknown) => Response::OutcomeUnknown,
        _ => Response::Refused(Refusal::RegistryUnavailable),
    }
}

fn change(result: Result<bool, LedgerError>) -> Response {
    use enrollment::Refusal;
    match result {
        Ok(true) => Response::Changed,
        Ok(false) => Response::Refused(Refusal::AuthorityRejected),
        Err(LedgerError::CommitUnknown) => Response::OutcomeUnknown,
        Err(_) => Response::Refused(Refusal::RegistryUnavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn configuration(root: &Path, name: &str, origin: &str) -> crate::Config {
        let path = root.join(name);
        let directory = root.join("run");
        fs::write(&path, format!(
            "tls_cert = 'fixture.pem'\ntls_key = 'fixture.key'\n[enrollment_admin]\nruntime_directory = {:?}\nhttps_origin = {origin:?}\nbootstrap_sha256 = {:?}\n",
            directory.display().to_string(),
            "12".repeat(32),
        )).unwrap();
        crate::Config::load(Some(&path), None, None).unwrap()
    }

    #[tokio::test]
    async fn admin_socket_pins_deployment_and_keeps_status_independent_of_operator_authentication()
    {
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let runtime = directory.join("run");
        fs::create_dir(&runtime).unwrap();
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o750)).unwrap();
        let origin = "https://server.example";
        let config = configuration(&directory, "server.toml", origin);
        let admin = config.enrollment_admin.as_ref().unwrap();
        assert!(matches!(
            Endpoint::bind(admin, config.deployment_file()),
            Err(Error::UnsafeEndpoint)
        ));
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
        let endpoint = Endpoint::bind(admin, config.deployment_file()).unwrap();
        assert!(Endpoint::bind(admin, config.deployment_file()).is_err());

        let url = format!(
            "sqlite://{}?mode=rwc",
            directory.join("ledger.db").display()
        );
        let storage = Arc::new(
            Storage::open_ledger(&url, azami_storage::MigrationMode::Explicit)
                .await
                .unwrap(),
        );
        let (phase, observed_phase) = tokio::sync::watch::channel(ServerPhase::Ready);
        let admission = ApiAdmission {
            reader: Arc::new(
                storage
                    .register_ledger_reader_with_progress(|_| {})
                    .await
                    .unwrap(),
            ),
            phase: observed_phase,
            active: Arc::new(tokio::sync::RwLock::new(())),
        };
        let workers = crate::workers::WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            azami_config::ServerCredentialLifetimes::resolve(None, None).unwrap(),
            crate::config::TokenHashes {
                client: None,
                worker: None,
            },
        );
        let code_key = [23; 32];
        let candidate = [24; 32];
        let proof = [25; 32];
        storage
            .configure_enrollment_registry(Some(&admin.bootstrap), None, Some(&code_key), false)
            .await
            .unwrap();
        let registry = || enrollment::Registry {
            origin,
            source: "fixture",
            code_key: &code_key,
        };
        let Ok(Reply::Started(started)) = storage
            .code_enrollment(
                registry(),
                enrollment::Request::Start(enrollment::Start {
                    id: "client-status-test",
                    requester: proof,
                    candidates: vec![(enrollment::Scope::Client, candidate)],
                    label: None,
                    replacement: None,
                    current_worker: None,
                }),
            )
            .await
            .unwrap()
        else {
            panic!("expected a pending Client")
        };
        let serve = endpoint.serve(admin, Some(code_key), &storage, &workers, &admission);
        let lookup = || Request::ClientStatus {
            credential_id: "credential:missing".into(),
        };
        let checks = async {
            let other = configuration(&directory, "other.toml", origin);
            assert!(matches!(
                request(&other, lookup()).await,
                Err(Error::WrongInstance)
            ));
            let other_origin = configuration(&directory, "server.toml", "https://other.example");
            assert!(matches!(
                request(&other_origin, lookup()).await,
                Err(Error::WrongInstance)
            ));
            assert!(matches!(
                request(&config, lookup()).await.unwrap(),
                Response::ClientStatus(ClientStatus::Unknown),
            ));
            let Response::Preview(preview) = request(
                &config,
                Request::Preview {
                    code: started.code.unwrap(),
                },
            )
            .await
            .unwrap() else {
                panic!("expected a Client preview")
            };
            assert!(matches!(request(&config, Request::Decide {
                handle: preview.handle,
                phrase: started.phrase,
            }).await.unwrap(), Response::Attempt(attempt) if attempt.state == enrollment::State::Approved));
            let Ok(Reply::Completed { attempt, .. }) = storage
                .code_enrollment(
                    registry(),
                    enrollment::Request::Complete(
                        enrollment::Proof {
                            lookup: enrollment::Lookup::Attempt(&started.attempt.id),
                            requester: Some(proof),
                        },
                        vec![(enrollment::Scope::Client, candidate)],
                    ),
                )
                .await
                .unwrap()
            else {
                panic!("expected a completed Client")
            };
            let id = &attempt.effects[0].credential_id;
            let status = || Request::ClientStatus {
                credential_id: id.clone(),
            };
            assert!(matches!(
                request(&config, status()).await.unwrap(),
                Response::ClientStatus(ClientStatus::Active)
            ));
            storage.lose_next_prepared_commit_acknowledgement();
            assert!(matches!(
                storage
                    .revoke_own_enrolled_client(origin, id, &candidate)
                    .await,
                Err(LedgerError::CommitUnknown)
            ));
            assert!(
                !storage
                    .authenticate_enrolled_client(origin, &candidate)
                    .await
                    .unwrap()
            );
            assert!(matches!(
                request(&config, status()).await.unwrap(),
                Response::ClientStatus(ClientStatus::Revoked)
            ));
            phase.send_replace(ServerPhase::Draining);
            assert!(matches!(
                request(&config, lookup()).await.unwrap(),
                Response::Refused(enrollment::Refusal::RegistryUnavailable),
            ));

            let socket = runtime.join(SOCKET);
            fs::rename(&socket, runtime.join("retired.sock")).unwrap();
            let replacement = UnixListener::bind(&socket).unwrap();
            assert!(matches!(
                request(&config, lookup()).await,
                Err(Error::WrongInstance)
            ));
            drop(replacement);
        };
        tokio::select! {
            () = checks => {},
            result = serve => panic!("local endpoint stopped: {result:?}"),
        }
        drop(endpoint);
        assert!(!runtime.join(SOCKET).exists());
        assert!(!runtime.join(IDENTITY).exists());
    }
}
