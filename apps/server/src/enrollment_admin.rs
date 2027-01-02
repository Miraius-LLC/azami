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
    LedgerError, NodeInventoryPage, NodeRevocation, Storage,
    code_enrollment::{self as enrollment, Digest, Reply},
};
use hmac::{Hmac, KeyInit as _, Mac as _};
use secrecy::ExposeSecret as _;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    time::timeout,
};

use crate::{ApiAdmission, ProcessAction, ProcessControl, ProcessExit, config::EnrollmentAdmin};

const SOCKET: &str = "enrollment.sock";
const IDENTITY: &str = "enrollment.instance";
const LOCK: &str = "enrollment.lock";
const FRAME_LIMIT: usize = 8192;
const DEADLINE: Duration = Duration::from_secs(15);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Preview { code: String },
    Decide { handle: String, approve: bool },
    ApprovalStatus { handle: String },
    Cancel { attempt: String },
    ListNodes { after: String },
    RevokeWorker { node_id: String },
    Reset,
    Process(ProcessAction),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Preview(enrollment::Preview),
    Attempt(enrollment::Attempt),
    Nodes(NodeInventoryPage),
    NodeRevoked(NodeRevocation),
    Changed,
    RestartUnavailable,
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
    #[error("Another Server holds the enrollment administration lock")]
    LockHeld,
    #[error("The selected enrollment deployment or instance could not be verified")]
    WrongInstance,
    /// No request was sent. The same deployment may still be starting or changing its process.
    #[error("The selected Server is not accepting local administration")]
    Unreachable,
    #[error("The preview endpoint changed. Start the approval again and review a fresh preview.")]
    ApprovalEndpointChanged,
    #[error("The enrollment administration exchange failed")]
    Connection(#[source] io::Error),
    #[error("The enrollment administration response did not arrive")]
    ResponseLost,
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
struct Identity {
    origin: String,
    instance: String,
    deployment: PathBuf,
    ledger: Digest,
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
    pub(crate) fn bind(config: &crate::Config) -> Result<Self, Error> {
        let deployment = deployment_path(config.deployment_file())?;
        let admin = admin_config(config)?;
        let ledger = ledger_identity(config, admin)?;
        let uid = nix::unistd::geteuid().as_raw();
        let directory = enrollment_directory(config)?.to_owned();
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
        lock.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => Error::LockHeld,
            fs::TryLockError::Error(error) => Error::Connection(error),
        })?;
        let socket = directory.join(SOCKET);
        let instance = directory.join(IDENTITY);
        // Only a process owning the deployment lock may replace its stale endpoints.
        remove_owned(&socket, uid, true)?;
        remove_owned(&instance, uid, false)?;
        let listener = UnixListener::bind(&socket).map_err(Error::Connection)?;
        let setup = (|| {
            let metadata = socket_metadata(&socket, uid)?;
            let identity = Identity {
                origin: admin.origin.clone(),
                instance: uuid::Uuid::new_v4().to_string(),
                deployment,
                ledger,
                device: metadata.dev(),
                inode: metadata.ino(),
            };
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&instance)
                .map_err(Error::Connection)?;
            // The directory is private, and the file was created exclusively.
            // Normalize the mode even when a restrictive umask was inherited.
            use std::os::unix::fs::PermissionsExt as _;
            file.set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(Error::Connection)?;
            file.write_all(&encode(&identity)?)
                .map_err(Error::Connection)?;
            drop(file);
            if identity_file(&instance, uid)? != identity {
                return Err(Error::WrongInstance);
            }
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
        process_control: &ProcessControl,
    ) -> io::Result<ProcessExit> {
        loop {
            let (mut stream, _) = self.listener.accept().await?;
            if !stream.peer_cred().is_ok_and(|peer| peer.uid() == self.uid) {
                continue;
            }
            // Closing before naming this process tells the caller that nothing was sent.
            if !admission.is_ready() {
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
            let (response, action) = {
                let _admission = admission.active.read().await;
                if !admission.is_ready() {
                    (
                        Response::Refused(enrollment::Refusal::RegistryUnavailable),
                        None,
                    )
                } else {
                    match frame.request {
                        Request::Process(action) => match (action, process_control) {
                            (_, ProcessControl::Disabled) => (
                                Response::Refused(enrollment::Refusal::AuthorityRejected),
                                None,
                            ),
                            (ProcessAction::Stop, ProcessControl::Foreground(_)) => {
                                (Response::Changed, Some(ProcessExit::Stop))
                            }
                            (ProcessAction::Restart, ProcessControl::Foreground(installed)) => {
                                match restart_executable(installed.as_deref()).await {
                                    Some(executable) => {
                                        (Response::Changed, Some(ProcessExit::Restart(executable)))
                                    }
                                    None => (Response::RestartUnavailable, None),
                                }
                            }
                        },
                        request => (
                            execute(config, code_key.as_ref(), storage, workers, request).await,
                            None,
                        ),
                    }
                }
            };
            if let Ok(bytes) = encode_line(&response) {
                let _ = timeout(DEADLINE, stream.write_all(&bytes)).await;
            }
            if let Some(action) = action {
                return Ok(action);
            }
        }
    }
}

async fn restart_executable(installed: Option<&Path>) -> Option<PathBuf> {
    let executable = installed?.canonicalize().ok()?;
    // Check that the installed image can run before acknowledging a drain.
    let status = timeout(
        Duration::from_secs(3),
        tokio::process::Command::new(&executable)
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await
    .ok()?
    .ok()?;
    status.success().then_some(executable)
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = remove_owned(&self.directory.join(IDENTITY), self.uid, false);
        let _ = remove_owned(&self.directory.join(SOCKET), self.uid, true);
    }
}

pub async fn request(config: &crate::Config, request: Request) -> Result<Response, Error> {
    SelectedEndpoint::select(config)?.request(request).await
}

/// The local deployment and process used for one approval exchange.
pub struct SelectedEndpoint {
    config_path: PathBuf,
    identity: Identity,
    directory: PathBuf,
    uid: u32,
}

impl SelectedEndpoint {
    pub fn select(config: &crate::Config) -> Result<Self, Error> {
        let config_path = std::path::absolute(
            config
                .deployment_file()
                .ok_or(Error::MissingConfiguration)?,
        )
        .map_err(Error::Connection)?;
        let deployment = deployment_path(Some(&config_path))?;
        let admin = admin_config(config)?;
        let uid = nix::unistd::geteuid().as_raw();
        let directory = enrollment_directory(config)?.to_owned();
        verify_directory(&directory, uid)?;
        let identity = identity_file(&directory.join(IDENTITY), uid)?;
        if identity.origin != admin.origin
            || identity.deployment != deployment
            || identity.ledger != ledger_identity(config, admin)?
        {
            return Err(Error::WrongInstance);
        }
        Ok(Self {
            config_path,
            identity,
            directory,
            uid,
        })
    }

    /// Verify the running instance before any request is sent.
    async fn connect(&self) -> Result<UnixStream, Error> {
        let config =
            crate::Config::load(Some(&self.config_path), None, None).map_err(Error::Connection)?;
        let current = Self::select(&config)?;
        if current.identity != self.identity || current.directory != self.directory {
            return Err(Error::Unreachable);
        }
        let socket = self.directory.join(SOCKET);
        let matches_socket = || -> Result<bool, Error> {
            let metadata = socket_metadata(&socket, self.uid)?;
            Ok(metadata.dev() == self.identity.device && metadata.ino() == self.identity.inode)
        };
        if !matches_socket()? {
            return Err(Error::Unreachable);
        }
        let mut stream = timeout(DEADLINE, UnixStream::connect(&socket))
            .await
            .map_err(|_| Error::Unreachable)?
            .map_err(endpoint_error)?;
        let peer = stream.peer_cred().map_err(|_| Error::Unreachable)?;
        if peer.uid() != self.uid {
            return Err(Error::WrongInstance);
        }
        if !matches_socket()? {
            return Err(Error::Unreachable);
        }
        // A process that is leaving closes the connection before naming itself.
        let remote = timeout(DEADLINE, read_frame::<Identity>(&mut stream))
            .await
            .map_err(|_| Error::Unreachable)?
            .map_err(|_| Error::Unreachable)?;
        if self.identity != remote {
            // A new process can reuse the inode of the socket that it replaced.
            let replaced = Identity {
                instance: remote.instance.clone(),
                ..self.identity.clone()
            };
            return Err(if replaced == remote {
                Error::Unreachable
            } else {
                Error::WrongInstance
            });
        }
        Ok(stream)
    }

    pub async fn request(&self, request: Request) -> Result<Response, Error> {
        let stream = self.connect().await?;
        self.send(stream, request).await
    }

    async fn send(&self, mut stream: UnixStream, request: Request) -> Result<Response, Error> {
        let frame = encode(&Frame {
            identity: self.identity.clone(),
            request,
        })?;
        timeout(DEADLINE, stream.write_all(&frame))
            .await
            .map_err(|_| Error::ResponseLost)?
            .map_err(|_| Error::ResponseLost)?;
        timeout(DEADLINE, read_line(&mut stream))
            .await
            .map_err(|_| Error::ResponseLost)?
            .map_err(|_| Error::ResponseLost)
    }
}

/// A verified connection that has not carried a request yet.
pub struct Connection {
    endpoint: SelectedEndpoint,
    stream: UnixStream,
}

impl Connection {
    pub async fn open(config: &crate::Config) -> Result<Self, Error> {
        let endpoint = SelectedEndpoint::select(config)?;
        let stream = endpoint.connect().await?;
        Ok(Self { endpoint, stream })
    }

    /// Send once. The endpoint stays available for requests bound to the same process.
    pub async fn request(self, request: Request) -> (SelectedEndpoint, Result<Response, Error>) {
        let response = self.endpoint.send(self.stream, request).await;
        (self.endpoint, response)
    }
}

/// An endpoint that is absent or closed belongs to a Server that stopped or is starting.
fn endpoint_error(error: io::Error) -> Error {
    match error.kind() {
        ErrorKind::NotFound
        | ErrorKind::ConnectionRefused
        | ErrorKind::ConnectionReset
        | ErrorKind::BrokenPipe => Error::Unreachable,
        _ => Error::Connection(error),
    }
}

fn admin_config(config: &crate::Config) -> Result<&EnrollmentAdmin, Error> {
    config
        .enrollment_admin
        .as_ref()
        .ok_or(Error::MissingConfiguration)
}

fn enrollment_directory(config: &crate::Config) -> Result<&Path, Error> {
    config
        .enrollment_runtime_directory
        .as_deref()
        .ok_or(Error::MissingConfiguration)
}

fn ledger_identity(config: &crate::Config, admin: &EnrollmentAdmin) -> Result<Digest, Error> {
    let url = config
        .database_url
        .as_ref()
        .map_or(crate::config::DEFAULT_DATABASE_URL, |url| {
            url.expose_secret()
        });
    // Bind the effective Ledger selector without putting database credentials in
    // either frame. A relative SQLite path also depends on the working directory.
    let mut mac = Hmac::<Sha256>::new_from_slice(&admin.bootstrap).expect("fixed HMAC key");
    mac.update(b"azami local enrollment deployment\0");
    let postgres;
    let selector = if azami_storage::Backend::from_url(url) == Ok(azami_storage::Backend::Postgres)
    {
        postgres = azami_storage::postgres_ledger_selector(url)
            .map_err(|error| Error::Connection(io::Error::other(error)))?;
        postgres.as_slice()
    } else {
        url.as_bytes()
    };
    mac.update(&(selector.len() as u64).to_be_bytes());
    mac.update(selector);
    mac.update(&[u8::from(config.enrollment_recovery_required)]);
    if let Some(path) = url
        .strip_prefix("sqlite://")
        .or_else(|| url.strip_prefix("sqlite:"))
    {
        let path = path.split('?').next().unwrap_or_default();
        if path != ":memory:" && Path::new(path).is_relative() {
            let cwd = std::env::current_dir().map_err(Error::Connection)?;
            mac.update(cwd.as_os_str().as_encoded_bytes());
        }
    }
    Ok(mac.finalize().into_bytes().into())
}

fn deployment_path(path: Option<&Path>) -> Result<PathBuf, Error> {
    fs::canonicalize(path.ok_or(Error::MissingConfiguration)?).map_err(Error::Connection)
}

pub(crate) fn verify_directory(path: &Path, uid: u32) -> Result<(), Error> {
    let metadata = fs::symlink_metadata(path).map_err(Error::Connection)?;
    let canonical = fs::canonicalize(path).map_err(Error::Connection)?;
    if !metadata.is_dir()
        || metadata.uid() != uid
        || metadata.mode() & 0o777 != 0o700
        || path != canonical
    {
        return Err(Error::UnsafeEndpoint);
    }
    std::os::unix::net::SocketAddr::from_pathname(path.join(SOCKET)).map_err(Error::Connection)?;
    Ok(())
}

fn socket_metadata(path: &Path, uid: u32) -> Result<Metadata, Error> {
    let metadata = fs::symlink_metadata(path).map_err(endpoint_error)?;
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
        .map_err(endpoint_error)?;
    let metadata = file.metadata().map_err(Error::Connection)?;
    if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o777 != 0o600 {
        return Err(Error::UnsafeEndpoint);
    }
    serde_json::from_reader(file.take(FRAME_LIMIT as u64)).map_err(|error: serde_json::Error| {
        // The Server creates this file before it writes the identity.
        if error.is_eof() {
            Error::Unreachable
        } else {
            Error::WrongInstance
        }
    })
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
    let bytes = encode_line(value)?;
    if bytes.len() > FRAME_LIMIT {
        return Err(Error::WrongInstance);
    }
    Ok(bytes)
}

// An authenticated Server response can contain every Team affected by a
// revocation. Keep the frame bound on requests and the instance handshake.
fn encode_line(value: &impl Serialize) -> Result<Vec<u8>, Error> {
    let mut bytes = serde_json::to_vec(value).map_err(|_| Error::WrongInstance)?;
    bytes.push(b'\n');
    Ok(bytes)
}

async fn read_frame<T: serde::de::DeserializeOwned>(stream: &mut UnixStream) -> Result<T, Error> {
    read_line(stream.take(FRAME_LIMIT as u64)).await
}

async fn read_line<T: serde::de::DeserializeOwned>(
    stream: impl tokio::io::AsyncRead + Unpin,
) -> Result<T, Error> {
    let mut bytes = Vec::new();
    BufReader::new(stream)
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
        Request::ListNodes { after } => {
            if after.len() > 512 || after.chars().any(char::is_control) {
                return Response::Refused(Refusal::InvalidRequest);
            }
            return match storage.node_inventory(origin, after).await {
                Ok(page) => Response::Nodes(page),
                Err(_) => Response::Refused(Refusal::RegistryUnavailable),
            };
        }
        Request::RevokeWorker { node_id } => {
            return match workers
                .revoke_worker_locally(origin, node_id, &authority)
                .await
            {
                Ok(Some(revocation)) => Response::NodeRevoked(revocation),
                other => change(other.map(|_| false)),
            };
        }
        Request::Process(_) => return Response::Refused(Refusal::AuthorityRejected),
        Request::Reset => return change(storage.reset_enrollment_registry(&authority).await),
        Request::Preview { code } => enrollment::Request::Preview { authority, code },
        Request::Decide { handle, approve } => enrollment::Request::Decide {
            authority,
            handle,
            decision: if *approve {
                enrollment::Decision::Approve
            } else {
                enrollment::Decision::Deny
            },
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
        Ok(false) | Err(LedgerError::RunActorRequired) => {
            Response::Refused(Refusal::AuthorityRejected)
        }
        Err(LedgerError::CommitUnknown) => Response::OutcomeUnknown,
        Err(_) => Response::Refused(Refusal::RegistryUnavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerPhase;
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
    async fn admin_socket_rejects_different_postgres_targets_with_the_same_config() {
        const CHECK: &str = "AZAMI_TEST_ADMIN_POSTGRES_CONFIG";
        if let Some(path) = std::env::var_os(CHECK) {
            let config = crate::Config::load(Some(Path::new(&path)), None, None).unwrap();
            let accepted = std::env::var("AZAMI_TEST_ADMIN_POSTGRES_ACCEPT").unwrap() == "1";
            if accepted {
                assert!(SelectedEndpoint::select(&config).is_ok());
            } else {
                assert!(matches!(
                    SelectedEndpoint::select(&config),
                    Err(Error::WrongInstance)
                ));
            }
            return;
        }
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let runtime = directory.join("run");
        fs::create_dir(&runtime).unwrap();
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
        let config = configuration(&directory, "server.toml", "https://server.example");
        let path = config.deployment_file().unwrap();
        let original = fs::read_to_string(path).unwrap();
        fs::write(
            path,
            format!("database_url = 'postgres://fixture@localhost'\n{original}"),
        )
        .unwrap();
        let config = crate::Config::load(Some(path), None, None).unwrap();
        let endpoint = Endpoint::bind(&config).unwrap();
        for (key, value) in [
            ("PGDATABASE", "other_ledger"),
            ("PGHOSTADDR", "192.0.2.17"),
            ("PGOPTIONS", "-c search_path=other_ledger"),
        ] {
            let expected = std::env::var(key).unwrap_or_default();
            let different = if value == expected {
                match key {
                    "PGDATABASE" => "another_ledger",
                    "PGHOSTADDR" => "192.0.2.18",
                    _ => "-c search_path=another_ledger",
                }
            } else {
                value
            };
            for accepted in [true, false] {
                let mut command = std::process::Command::new(std::env::current_exe().unwrap());
                command
                    .args([
                        "--exact",
                        concat!(
                            module_path!(),
                            "::admin_socket_rejects_different_postgres_targets_with_the_same_config"
                        )
                        .trim_start_matches("azami_server::"),
                    ])
                    .env(CHECK, path)
                    .env(
                        "AZAMI_TEST_ADMIN_POSTGRES_ACCEPT",
                        if accepted { "1" } else { "0" },
                    );
                if !accepted {
                    command.env(key, different);
                }
                let output = command.output().unwrap();
                assert!(
                    output.status.success()
                        && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                    "{}",
                    String::from_utf8_lossy(&output.stdout)
                );
            }
        }
        drop(endpoint);
    }

    #[tokio::test]
    async fn valid_admin_directory_with_active_lock_is_not_unsafe() {
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let runtime = directory.join("run");
        fs::create_dir(&runtime).unwrap();
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
        let config = configuration(&directory, "server.toml", "https://server.example");
        let endpoint = Endpoint::bind(&config).unwrap();
        let incumbent = fs::metadata(runtime.join(SOCKET)).unwrap().ino();

        let failure = match Endpoint::bind(&config) {
            Ok(_) => panic!("a second server acquired the administration lock"),
            Err(error) => error,
        };

        assert_eq!(fs::metadata(runtime.join(SOCKET)).unwrap().ino(), incumbent);
        assert_eq!(
            identity_file(&runtime.join(IDENTITY), endpoint.uid)
                .unwrap()
                .instance,
            endpoint.identity.instance
        );
        assert!(matches!(failure, Error::LockHeld), "{failure}");
    }

    #[tokio::test]
    async fn admin_socket_pins_deployment_and_lists_node_lifecycle() {
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let runtime = directory.join("run");
        fs::create_dir(&runtime).unwrap();
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o750)).unwrap();
        let origin = "https://server.example";
        let config = configuration(&directory, "server.toml", origin);
        let admin = config.enrollment_admin.as_ref().unwrap();
        assert!(matches!(
            Endpoint::bind(&config),
            Err(Error::UnsafeEndpoint)
        ));
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
        let endpoint = Endpoint::bind(&config).unwrap();
        assert!(Endpoint::bind(&config).is_err());
        let identity_metadata = fs::metadata(runtime.join(IDENTITY)).unwrap();
        assert_eq!(identity_metadata.mode() & 0o777, 0o600);
        assert_eq!(identity_metadata.uid(), nix::unistd::geteuid().as_raw());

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
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        );
        let code_key = [23; 32];
        let candidate = [24; 32];
        let proof = [25; 32];
        storage
            .configure_enrollment_registry(Some(&admin.bootstrap), Some(&code_key), false)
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
                    id: "node-inventory-test",
                    requester: proof,
                    candidates: vec![(enrollment::Scope::Worker, candidate)],
                    label: None,
                    replacement: None,
                    current_worker: None,
                }),
            )
            .await
            .unwrap()
        else {
            panic!("expected a pending Node")
        };
        let serve = endpoint.serve(
            admin,
            Some(code_key),
            &storage,
            &workers,
            &admission,
            &ProcessControl::Disabled,
        );
        let lookup = || Request::ListNodes {
            after: String::new(),
        };
        let checks = async {
            let other = configuration(&directory, "other.toml", origin);
            assert!(matches!(
                request(&other, lookup()).await,
                Err(Error::WrongInstance)
            ));
            let config_path = directory.join("server.toml");
            let original = fs::read_to_string(&config_path).unwrap();
            let other_origin = configuration(&directory, "server.toml", "https://other.example");
            assert!(matches!(
                request(&other_origin, lookup()).await,
                Err(Error::WrongInstance)
            ));
            fs::write(&config_path, &original).unwrap();
            assert!(matches!(
                request(&config, lookup()).await.unwrap(),
                Response::Nodes(page) if page.entries.len() == 1
                    && page.entries[0].id == started.attempt.id && page.entries[0].state == "pending",
            ));
            let selected = SelectedEndpoint::select(&config).unwrap();
            let Response::Preview(preview) = selected
                .request(Request::Preview {
                    code: started.code.clone().unwrap(),
                })
                .await
                .unwrap()
            else {
                panic!("expected a Node preview")
            };
            let decide = || Request::Decide {
                handle: preview.handle.clone(),
                approve: true,
            };
            fs::write(
                &config_path,
                format!("database_url = 'sqlite://different.db'\n{original}"),
            )
            .unwrap();
            assert!(matches!(
                selected.request(decide()).await,
                Err(Error::WrongInstance)
            ));
            fs::write(&config_path, original).unwrap();
            assert!(matches!(selected.request(decide()).await.unwrap(),
                Response::Attempt(attempt) if attempt.state == enrollment::State::Approved));
            let Ok(Reply::Completed { attempt, .. }) = storage
                .code_enrollment(
                    registry(),
                    enrollment::Request::Complete(
                        enrollment::Proof {
                            lookup: enrollment::Lookup::Attempt(&started.attempt.id),
                            requester: Some(proof),
                        },
                        vec![(enrollment::Scope::Worker, candidate)],
                    ),
                )
                .await
                .unwrap()
            else {
                panic!("expected a completed Node")
            };
            let id = attempt.effects[0].node_id.as_ref().unwrap();
            assert!(matches!(
                request(&config, lookup()).await.unwrap(),
                Response::Nodes(page) if page.entries.len() == 1
                    && &page.entries[0].id == id && page.entries[0].state == "active"
            ));
            assert!(matches!(
                selected
                    .request(Request::RevokeWorker {
                        node_id: id.clone()
                    })
                    .await
                    .unwrap(),
                Response::NodeRevoked(revocation)
                    if revocation.coordinator_teams.as_ref().is_some_and(Vec::is_empty)
            ));
            assert!(
                storage
                    .authenticate_worker(origin, &candidate)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(matches!(
                request(&config, lookup()).await.unwrap(),
                Response::Nodes(page) if page.entries.is_empty()
            ));
            phase.send_replace(ServerPhase::Draining);
            assert!(matches!(
                request(&config, lookup()).await,
                Err(Error::Unreachable),
            ));

            let socket = runtime.join(SOCKET);
            fs::rename(&socket, runtime.join("retired.sock")).unwrap();
            let replacement = UnixListener::bind(&socket).unwrap();
            assert!(matches!(
                request(&config, lookup()).await,
                Err(Error::Unreachable)
            ));
            drop(replacement);
            (selected, preview.handle)
        };
        let (selected, approval_handle) = tokio::select! {
            result = checks => result,
            result = serve => panic!("local endpoint stopped: {result:?}"),
        };
        drop(endpoint);
        let replacement = Endpoint::bind(&config).unwrap();
        assert!(matches!(
            selected
                .request(Request::Decide {
                    handle: approval_handle,
                    approve: false,
                })
                .await,
            Err(Error::Unreachable)
        ));
        drop(replacement);
        assert!(!runtime.join(SOCKET).exists());
        assert!(!runtime.join(IDENTITY).exists());
    }
}
