//! Relay two owned Member operations over the authorized Worker's connection.

use azami_client::{
    Client, ClientError, ReadInboxRequest, ReportKind, SubmitReportRequest,
    formation_entry::{
        FormationEntryActor, Intent, PrepareFormationEntryRequest,
        execute_formation_entry_request::Command,
        execute_formation_entry_response::Result as Entry,
    },
};
use azami_mcp::{Rejection, Reply, Request, Task};
use tokio::sync::watch;

/// The Worker hands this channel the authorized seat selection and its own
/// already configured Client. Tool parameters cannot change the selection.
#[derive(Clone)]
pub(crate) struct MemberTools {
    worker: Client,
    pane_id: String,
    session_id: String,
    generation: String,
    seat: FormationEntryActor,
    live: watch::Receiver<bool>,
    #[cfg(unix)]
    verifier: azami_plugin_herdr::OwnedLaunchVerifier,
}

struct PendingResult<'a>(Option<&'a str>);

impl Drop for PendingResult<'_> {
    fn drop(&mut self) {
        if let Some(command_id) = self.0 {
            tracing::warn!(command_id, "Owned Member Result outcome is unknown");
        }
    }
}

impl MemberTools {
    pub(crate) async fn select(
        worker: Client,
        pane_id: String,
        session_id: String,
        generation: String,
        selection: FormationEntryActor,
        live: watch::Receiver<bool>,
        #[cfg(unix)] verifier: azami_plugin_herdr::OwnedLaunchVerifier,
    ) -> Result<Self, Rejection> {
        if !session_id.starts_with("owned:")
            || pane_id.is_empty()
            || !*live.borrow()
            || live.has_changed().is_err()
        {
            return Err(Rejection::Unavailable);
        }
        let intent = Intent::TaskList {
            cursor: None,
            open_only: true,
        };
        let prepared = worker
            .clone()
            .prepare_owned_formation_entry(PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: selection.team_id.clone(),
                pane_id: pane_id.clone(),
                session_id: session_id.clone(),
                payload_digest: intent.payload_digest().to_vec(),
                owned_actor: selection.into(),
                owned_generation: generation.clone(),
                ..Default::default()
            })
            .await
            .map_err(|_| Rejection::Unavailable)?;
        let [seat] = prepared.scope.actors.as_slice() else {
            return Err(Rejection::Unavailable);
        };
        if seat.team_id.is_empty()
            || seat.member_id.is_empty()
            || seat.placement_event_id.is_empty()
        {
            return Err(Rejection::Unavailable);
        }
        let tools = Self {
            worker,
            pane_id,
            session_id,
            generation,
            seat: seat.clone(),
            live,
            #[cfg(unix)]
            verifier,
        };
        tools.ensure_live().await?;
        Ok(tools)
    }

    async fn ensure_live(&self) -> Result<(), Rejection> {
        if !*self.live.borrow() || self.live.has_changed().is_err() {
            return Err(Rejection::Unavailable);
        }
        #[cfg(unix)]
        if !self.verifier.verify().await {
            return Err(Rejection::Unavailable);
        }
        Ok(())
    }

    fn execute(
        &self,
        intent: Intent<'_>,
        targets: Vec<String>,
        command_id: Option<String>,
        command: Command,
    ) -> impl std::future::Future<Output = Result<Entry, Rejection>> + Send + use<> {
        let tools = self.clone();
        let prepare = PrepareFormationEntryRequest {
            version: 1,
            route: i32::from(intent.route() as u8).into(),
            team_id: self.seat.team_id.clone(),
            pane_id: self.pane_id.clone(),
            session_id: self.session_id.clone(),
            target_ids: targets,
            command_id: command_id.clone().unwrap_or_default(),
            payload_digest: intent.payload_digest().to_vec(),
            owned_actor: self.seat.clone().into(),
            owned_generation: self.generation.clone(),
            ..Default::default()
        };
        async move {
            tools.ensure_live().await?;
            let prepared = tools
                .worker
                .clone()
                .prepare_owned_formation_entry(prepare)
                .await
                .map_err(|_| Rejection::Unavailable)?;
            if !matches!(prepared.scope.actors.as_slice(), [actor]
            if actor.team_id == tools.seat.team_id
                && actor.member_id == tools.seat.member_id
                && actor.placement_event_id == tools.seat.placement_event_id)
            {
                return Err(Rejection::Unavailable);
            }
            tools.ensure_live().await?;
            let mut pending = PendingResult(command_id.as_deref());
            let reply = match (prepared.execute_owned(command).await, command_id.as_deref()) {
                (Ok(reply), _) => {
                    pending.0 = None;
                    reply
                }
                (Err(ClientError::OutcomeUnknown), Some(command_id)) => {
                    return Err(Rejection::OutcomeUnknown {
                        command_id: command_id.into(),
                    });
                }
                (Err(_), command_id) => {
                    pending.0 = None;
                    return Err(if command_id.is_some() {
                        Rejection::ResultRefused
                    } else {
                        Rejection::Unavailable
                    });
                }
            };
            tools.ensure_live().await?;
            Ok(reply)
        }
    }

    pub(crate) async fn dispatch(self, request: Request) -> Result<Reply, Rejection> {
        match request {
            Request::TaskList { cursor } => {
                let open_only = true;
                let reply = self
                    .execute(
                        Intent::TaskList {
                            cursor: cursor.as_deref(),
                            open_only,
                        },
                        Vec::new(),
                        None,
                        Command::ListTasks(Box::new(ReadInboxRequest {
                            run_id: self.seat.team_id.clone(),
                            cursor: cursor.clone(),
                            open_only,
                            ..Default::default()
                        })),
                    )
                    .await?;
                let Entry::TaskList(mut reply) = reply else {
                    return Err(Rejection::Unavailable);
                };
                let [page] = reply.contexts.as_mut_slice() else {
                    return Err(Rejection::Unavailable);
                };
                let tasks = std::mem::take(&mut page.entries)
                    .into_iter()
                    .filter(|entry| entry.assignee_member_id == self.seat.member_id)
                    .map(|entry| Task {
                        task_id: entry.assignment_id,
                        summary: entry.summary,
                        acceptance_criteria: entry.acceptance,
                        editable_paths: entry.touching,
                    })
                    .collect();
                Ok(Reply::Tasks {
                    tasks,
                    next_cursor: page.next_cursor.take(),
                })
            }
            Request::TaskResult { task_id, body } => {
                let mut nonce = [0_u8; 16];
                getrandom::fill(&mut nonce).map_err(|_| Rejection::ResultRefused)?;
                let command_id = format!("report-{}", hex::encode(nonce));
                let reply = self
                    .execute(
                        Intent::TaskWrite {
                            task: Some(&task_id),
                            kind: ReportKind::Result,
                            body: body.as_bytes(),
                        },
                        vec![task_id.clone()],
                        Some(command_id.clone()),
                        Command::WriteTask(Box::new(SubmitReportRequest {
                            assignment_id: task_id.clone(),
                            command_id: command_id.clone(),
                            kind: ReportKind::Result.into(),
                            body: body.clone(),
                            ..Default::default()
                        })),
                    )
                    .await?;
                let Entry::WrittenTask(reply) = reply else {
                    return Err(Rejection::OutcomeUnknown { command_id });
                };
                Ok(Reply::Result {
                    report_id: reply.report_id,
                })
            }
        }
    }
}

#[cfg(unix)]
mod unix {
    use std::{ffi::OsStr, io, path::Path, process::ExitCode, time::Duration};

    use azami_mcp::{Rejection, Request};
    use serde::Serialize;
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::UnixStream,
        sync::{mpsc, oneshot, watch},
        time::timeout,
    };

    pub(crate) const TOOL: &str = "--azami-owned-mcp";
    pub(crate) const ENDPOINT: &str = "AZAMI_OWNED_MCP_ENDPOINT";
    pub(crate) const REFERENCE: &str = "AZAMI_OWNED_MCP_REFERENCE";

    #[derive(Serialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub(crate) enum Hello<'a> {
        Probe,
        Owner {
            key: &'a [u8; 32],
            id: &'a [u8; 16],
            pane: &'a str,
            provider_pid: u32,
            provider_image: (u64, u64),
            epoch: &'a str,
        },
        Tool {
            key: &'a [u8; 32],
        },
    }

    pub(crate) async fn connect(path: &Path, hello: Hello<'_>) -> io::Result<UnixStream> {
        let mut stream = UnixStream::connect(path).await?;
        let mut frame = zeroize::Zeroizing::new(serde_json::to_vec(&hello)?);
        let len = u16::try_from(frame.len()).map_err(|_| io::ErrorKind::InvalidData)?;
        stream.write_u16(len).await?;
        stream.write_all(&frame).await?;
        zeroize::Zeroize::zeroize(&mut *frame);
        Ok(stream)
    }

    pub(crate) async fn acknowledged(
        stream: &mut (impl tokio::io::AsyncRead + Unpin),
    ) -> io::Result<()> {
        if stream.read_u8().await? != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    pub(crate) fn invocation() -> Option<ExitCode> {
        let mut args = std::env::args_os().skip(1);
        if args.next()?.as_os_str() != OsStr::new(TOOL) || args.next().is_some() {
            return None;
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        let Ok(runtime) = runtime else {
            return Some(ExitCode::FAILURE);
        };
        let result = runtime.block_on(run_adapter());
        runtime.shutdown_timeout(Duration::from_millis(100));
        Some(if result.is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }

    async fn run_adapter() -> io::Result<()> {
        let endpoint = std::env::var_os(ENDPOINT).ok_or(io::ErrorKind::PermissionDenied)?;
        let reference = zeroize::Zeroizing::new(
            std::env::var(REFERENCE).map_err(|_| io::ErrorKind::PermissionDenied)?,
        );
        let mut key = zeroize::Zeroizing::new([0_u8; 32]);
        hex::decode_to_slice(reference.as_bytes(), &mut *key)
            .map_err(|_| io::ErrorKind::PermissionDenied)?;
        let stream = timeout(
            Duration::from_secs(5),
            connect(Path::new(&endpoint), Hello::Tool { key: &key }),
        )
        .await??;
        drop(key);
        drop(reference);
        let (mut read, mut write) = stream.into_split();
        let (_live, receiver) = watch::channel(true);
        let (requests, mut pending) = mpsc::channel::<(
            Request,
            oneshot::Sender<Result<azami_mcp::Reply, Rejection>>,
        )>(1);
        let relay = async {
            acknowledged(&mut read).await?;
            let mut response = None;
            loop {
                tokio::select! {
                    biased;
                    reply = super::read_frame(&mut read) => {
                        let reply = match reply {
                            Ok(reply) => reply,
                            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                            Err(error) => return Err(error),
                        };
                        let respond: oneshot::Sender<_> = response.take()
                            .ok_or(io::ErrorKind::InvalidData)?;
                        let _ = respond.send(reply);
                    }
                    request = pending.recv(), if response.is_none() => {
                        let Some((request, respond)) = request else { return Ok(()) };
                        super::write_frame(&mut write, &request).await?;
                        response = Some(respond);
                    }
                }
            }
        };
        let stdio = azami_mcp::serve(
            tokio::io::stdin(),
            tokio::io::stdout(),
            receiver,
            async |request| {
                let (send, receive) = oneshot::channel();
                requests
                    .send((request, send))
                    .await
                    .map_err(|_| Rejection::Unavailable)?;
                receive.await.map_err(|_| Rejection::Unavailable)?
            },
        );
        tokio::select! {
            biased;
            result = relay => result,
            result = stdio => result,
        }
    }
}

#[cfg(unix)]
pub(crate) use unix::{ENDPOINT, Hello, REFERENCE, TOOL, acknowledged, connect, invocation};

const MAX_LOCAL_FRAME: usize = 1024 * 1024;

async fn read_frame<T: serde::de::DeserializeOwned>(
    input: &mut (impl tokio::io::AsyncRead + Unpin),
) -> std::io::Result<T> {
    use tokio::io::AsyncReadExt as _;
    let len = input.read_u32().await? as usize;
    if len == 0 || len > MAX_LOCAL_FRAME {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut frame = vec![0; len];
    input.read_exact(&mut frame).await?;
    Ok(serde_json::from_slice(&frame)?)
}

fn write_frame<'a, W: tokio::io::AsyncWrite + Unpin + Send, T: serde::Serialize>(
    output: &'a mut W,
    value: &T,
) -> impl std::future::Future<Output = std::io::Result<()>> + Send + use<'a, W, T> {
    use tokio::io::AsyncWriteExt as _;
    let frame = serde_json::to_vec(value);
    async move {
        let frame = frame?;
        if frame.len() > MAX_LOCAL_FRAME {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        output
            .write_u32(u32::try_from(frame.len()).map_err(|_| std::io::ErrorKind::InvalidData)?)
            .await?;
        output.write_all(&frame).await?;
        output.flush().await
    }
}

/// Dispatch over the exact stream whose peer the Worker already verified.
#[cfg(unix)]
pub(crate) async fn serve_verified(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
    worker: Client,
    pane_id: String,
    session_id: String,
    generation: String,
    selection: FormationEntryActor,
    verification: (
        watch::Receiver<bool>,
        azami_plugin_herdr::OwnedLaunchVerifier,
    ),
) -> std::io::Result<()> {
    let (live, verifier) = verification;
    let (mut read, mut write) = tokio::io::split(stream);
    let mut lifetime = live.clone();
    let session = async move {
        let mut pinned = None;
        loop {
            let request = read_frame(&mut read).await?;
            if pinned.is_none() {
                match MemberTools::select(
                    worker.clone(),
                    pane_id.clone(),
                    session_id.clone(),
                    generation.clone(),
                    selection.clone(),
                    live.clone(),
                    verifier.clone(),
                )
                .await
                {
                    Ok(tools) => pinned = Some(tools),
                    Err(error) => {
                        write_frame(&mut write, &Err::<Reply, _>(error)).await?;
                        continue;
                    }
                }
            }
            let Some(tools) = &pinned else { return Ok(()) };
            let reply = tools.clone().dispatch(request).await;
            if !verifier.verify().await {
                return Ok(());
            }
            write_frame(&mut write, &reply).await?;
        }
    };
    tokio::select! {
        biased;
        _ = lifetime.wait_for(|active| !*active) => Ok(()),
        result = session => result,
    }
}
#[cfg(unix)]
async fn supported_epoch(endpoint: &std::path::Path) -> Option<String> {
    use std::{io, time::Duration};
    use tokio::io::AsyncReadExt as _;

    tokio::time::timeout(Duration::from_millis(500), async {
        let mut stream = connect(endpoint, Hello::Probe).await?;
        acknowledged(&mut stream).await?;
        let len = stream.read_u16().await? as usize;
        if !(1..=256).contains(&len) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; len];
        stream.read_exact(&mut bytes).await?;
        String::from_utf8(bytes).map_err(io::Error::other)
    })
    .await
    .ok()
    .and_then(Result::ok)
}

#[cfg(unix)]
pub(crate) struct Launch {
    endpoint: std::path::PathBuf,
    reference: zeroize::Zeroizing<[u8; 32]>,
    pane: String,
    epoch: String,
    executable: std::path::PathBuf,
    image: (u64, u64),
}

#[cfg(unix)]
impl Launch {
    pub(crate) async fn from_environment() -> std::io::Result<Option<Self>> {
        use std::{io, os::unix::fs::MetadataExt as _};
        let Ok(pane) = std::env::var("HERDR_PANE_ID") else {
            return Ok(None);
        };
        if pane.is_empty() {
            return Ok(None);
        }
        let Ok(receipt) = crate::validated_receipt_socket_path(crate::Failure::HookInstallFailed)
        else {
            return Ok(None);
        };
        let endpoint = receipt.with_file_name("owned.sock");
        let Some(epoch) = supported_epoch(&endpoint).await else {
            return Ok(None);
        };
        let Some(executable) = azami_cli::skills::executable_on_path("codex") else {
            return Ok(None);
        };
        let executable = executable.canonicalize()?;
        let metadata = executable.metadata()?;
        let mut reference = zeroize::Zeroizing::new([0_u8; 32]);
        getrandom::fill(&mut *reference).map_err(|_| io::ErrorKind::Other)?;
        Ok(Some(Self {
            endpoint,
            reference,
            pane,
            epoch,
            executable,
            image: (metadata.dev(), metadata.ino()),
        }))
    }

    pub(crate) fn configure(&self, command: &mut tokio::process::Command) {
        command
            .env(CODEX_IMAGE, &self.executable)
            .env(ENDPOINT, &self.endpoint)
            .env(REFERENCE, hex::encode(self.reference.as_slice()));
    }

    pub(crate) async fn register(
        &self,
        id: &[u8; 16],
        provider_pid: u32,
    ) -> std::io::Result<tokio::net::UnixStream> {
        let mut worker = connect(
            &self.endpoint,
            Hello::Owner {
                key: &self.reference,
                id,
                pane: &self.pane,
                provider_pid,
                provider_image: self.image,
                epoch: &self.epoch,
            },
        )
        .await?;
        acknowledged(&mut worker).await?;
        Ok(worker)
    }
}

#[cfg(unix)]
pub(crate) const CODEX_IMAGE: &str = "AZAMI_OWNED_CODEX_IMAGE";

#[cfg(unix)]
pub(crate) fn configure_codex(command: &mut tokio::process::Command) -> std::io::Result<()> {
    let application = std::env::current_exe()?;
    let application = application
        .to_str()
        .ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut server = toml::Table::new();
    server.insert("command".into(), toml::Value::String(application.into()));
    server.insert(
        "args".into(),
        toml::Value::Array(vec![toml::Value::String(TOOL.into())]),
    );
    server.insert(
        "env_vars".into(),
        toml::Value::Array(vec![
            toml::Value::String(ENDPOINT.into()),
            toml::Value::String(REFERENCE.into()),
        ]),
    );
    server.insert("required".into(), toml::Value::Boolean(true));
    command.arg("-c").arg(format!(
        "mcp_servers.azami_member={}",
        toml::Value::Table(server)
    ));
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_existing_socket_must_confirm_a_negotiated_generation() {
        use tokio::{
            io::{AsyncReadExt as _, AsyncWriteExt as _},
            net::UnixListener,
        };

        let root = tempfile::tempdir_in("/tmp").unwrap();
        let endpoint = root.path().join("owned.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        let worker = tokio::spawn(async move {
            for available in [false, true] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let len = stream.read_u16().await.unwrap();
                let mut hello = vec![0; usize::from(len)];
                stream.read_exact(&mut hello).await.unwrap();
                assert_eq!(hello, br#"{"kind":"probe"}"#);
                if available {
                    let epoch = b"negotiated-epoch";
                    stream.write_u8(1).await.unwrap();
                    stream
                        .write_u16(u16::try_from(epoch.len()).unwrap())
                        .await
                        .unwrap();
                    stream.write_all(epoch).await.unwrap();
                }
            }
        });
        assert_eq!(supported_epoch(&endpoint).await, None);
        assert_eq!(
            supported_epoch(&endpoint).await.as_deref(),
            Some("negotiated-epoch")
        );
        worker.await.unwrap();
    }

    #[test]
    fn codex_mcp_configuration_carries_only_environment_variable_names() {
        let mut command = tokio::process::Command::new("codex");
        let launch = Launch {
            endpoint: "/tmp/fixture-owned.sock".into(),
            reference: zeroize::Zeroizing::new([78; 32]),
            pane: "fixture-pane".into(),
            epoch: "fixture-epoch".into(),
            executable: "/tmp/codex".into(),
            image: (1, 2),
        };
        launch.configure(&mut command);
        configure_codex(&mut command).unwrap();
        let args: Vec<_> = command
            .as_std()
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        assert_eq!(args.len(), 2);
        assert_eq!(args[0], "-c");
        assert!(!args[1].contains("fixture-owned.sock"));
        assert!(!args[1].contains("4e4e4e4e"));
        let config: toml::Value = toml::from_str(args[1]).unwrap();
        let server = &config["mcp_servers"]["azami_member"];
        assert_eq!(server["args"].as_array().unwrap()[0].as_str(), Some(TOOL));
        assert_eq!(server["required"].as_bool(), Some(true));
        let names: Vec<_> = server["env_vars"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(toml::Value::as_str)
            .collect();
        assert_eq!(names, [ENDPOINT, REFERENCE]);
    }
}
