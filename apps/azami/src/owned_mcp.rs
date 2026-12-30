//! Relay two owned Member operations over the authorized Worker's connection.

use azami_client::{
    Client, ClientError, ListAssignmentReportsRequest, ReadInboxRequest, ReportKind,
    SubmitReportRequest,
    formation_entry::{
        FormationEntryActor, Intent, PrepareFormationEntryRequest,
        execute_formation_entry_request::Command,
        execute_formation_entry_response::Result as Entry,
    },
};
use azami_mcp::{Rejection, Reply, Request, Task};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::watch;

type ForegroundCheckFuture = Pin<Box<dyn Future<Output = bool> + Send>>;
type ForegroundCheck = dyn Fn() -> ForegroundCheckFuture + Send + Sync;

struct LaunchAuthority {
    live: watch::Receiver<bool>,
    foreground: Box<ForegroundCheck>,
    revoked: AtomicBool,
}

/// Authority for one owned launch, with a pinned seat for tools and Tasks.
pub(super) struct OwnedSeat {
    worker: Client,
    pane_id: String,
    session_id: String,
    generation: String,
    selection: FormationEntryActor,
    authority: Arc<LaunchAuthority>,
    pinned: tokio::sync::Mutex<Option<MemberTools>>,
    read_placement: bool,
}

impl OwnedSeat {
    /// Share one live launch and foreground check across tools and Delivery.
    pub(super) fn checked(
        worker: Client,
        pane_id: String,
        session_id: String,
        generation: String,
        selection: FormationEntryActor,
        (live, read_placement): (watch::Receiver<bool>, bool),
        foreground: impl Fn() -> ForegroundCheckFuture + Send + Sync + 'static,
    ) -> Self {
        Self {
            worker,
            pane_id,
            session_id,
            generation,
            selection,
            authority: Arc::new(LaunchAuthority {
                live,
                foreground: Box::new(foreground),
                revoked: AtomicBool::new(false),
            }),
            pinned: tokio::sync::Mutex::new(None),
            read_placement,
        }
    }

    async fn select(&self) -> Result<MemberTools, Rejection> {
        let mut pinned = self.pinned.lock().await;
        if let Some(tools) = pinned.as_ref() {
            return Ok(tools.clone());
        }
        let tools = self.resolve(&self.selection).await?;
        *pinned = Some(tools.clone());
        Ok(tools)
    }

    async fn resolve(&self, selection: &FormationEntryActor) -> Result<MemberTools, Rejection> {
        MemberTools::select(
            self.worker.clone(),
            self.pane_id.clone(),
            self.session_id.clone(),
            self.generation.clone(),
            selection.clone(),
            self.authority.clone(),
            self.read_placement,
        )
        .await
    }

    #[cfg(unix)]
    pub(super) async fn allows_delivery(&self, team: &str, member: &str) -> bool {
        let Ok(pinned) = self.select().await else {
            return false;
        };
        pinned.seat.team_id == team
            && pinned.seat.member_id == member
            && self
                .allows_placement(team, member, &pinned.seat.placement_event_id)
                .await
    }

    pub(super) async fn allows_placement(&self, team: &str, member: &str, placement: &str) -> bool {
        self.resolve(&FormationEntryActor {
            team_id: team.to_owned(),
            member_id: member.to_owned(),
            placement_event_id: placement.to_owned(),
            ..Default::default()
        })
        .await
        .is_ok_and(|current| current.seat.placement_event_id == placement)
            && self.authority.confirm().await
    }
}

impl LaunchAuthority {
    fn is_live(&self) -> bool {
        !self.revoked.load(Ordering::Relaxed)
            && *self.live.borrow()
            && self.live.has_changed().is_ok()
    }

    async fn confirm(&self) -> bool {
        let current = self.is_live() && (self.foreground)().await && self.is_live();
        if !current {
            self.revoked.store(true, Ordering::Relaxed);
        }
        current
    }
}

/// The Worker hands this channel the authorized seat selection and its own
/// already configured Client. Tool parameters cannot change the selection.
#[derive(Clone)]
pub(crate) struct MemberTools {
    worker: Client,
    pane_id: String,
    session_id: String,
    generation: String,
    seat: FormationEntryActor,
    authority: Arc<LaunchAuthority>,
}

struct ResultLookup {
    command_id: String,
    report_id: String,
    next_command: String,
}

impl ResultLookup {
    fn new(team_id: &str, task_id: &str, command_id: String) -> Self {
        let next_command =
            azami_cli::TaskReportsArgs::first_page_command(&ListAssignmentReportsRequest {
                run_id: team_id.to_owned(),
                assignment_id: task_id.to_owned(),
                ..Default::default()
            });
        Self {
            report_id: format!("report:{command_id}"),
            command_id,
            next_command,
        }
    }

    fn rejection(&self) -> Rejection {
        Rejection::OutcomeUnknown {
            command_id: self.command_id.clone(),
            report_id: self.report_id.clone(),
            next_command: self.next_command.clone(),
        }
    }
}

struct PendingResult(Option<ResultLookup>);

#[cfg(test)]
pub(super) fn drop_test_pending_result() {
    drop(PendingResult(Some(ResultLookup::new(
        "run:result-fixture",
        "task:result-fixture",
        "report-fixture".into(),
    ))));
}

impl Drop for PendingResult {
    fn drop(&mut self) {
        if let Some(lookup) = &self.0 {
            tracing::warn!(
                target: crate::worker_output::OWNED_RESULT_DIAGNOSTIC,
                command_id = %lookup.command_id,
                report_id = %lookup.report_id,
                next_command = %lookup.next_command,
                "Owned Member Result outcome is unknown. Ask an authorized coordinator to inspect the Task history."
            );
        }
    }
}

impl MemberTools {
    async fn select(
        worker: Client,
        pane_id: String,
        session_id: String,
        generation: String,
        selection: FormationEntryActor,
        authority: Arc<LaunchAuthority>,
        read_placement: bool,
    ) -> Result<Self, Rejection> {
        if !matches!(
            azami_client::ExternalSession::classify(&session_id),
            azami_client::ExternalSession::Owned { .. }
        ) || pane_id.is_empty()
            || !authority.is_live()
        {
            return Err(Rejection::Unavailable);
        }
        let intent = Intent::TaskList {
            cursor: None,
            open_only: true,
        };
        let request = PrepareFormationEntryRequest {
            version: 1,
            route: i32::from(intent.route() as u8).into(),
            team_id: selection.team_id.clone(),
            pane_id: pane_id.clone(),
            session_id: session_id.clone(),
            payload_digest: intent.payload_digest().to_vec(),
            owned_actor: selection.clone().into(),
            owned_generation: generation.clone(),
            ..Default::default()
        };
        let seat = if read_placement {
            worker
                .read_owned_placement(request)
                .await
                .map_err(|_| Rejection::Unavailable)?
        } else {
            let prepared = worker
                .clone()
                .prepare_owned_formation_entry(request)
                .await
                .map_err(|_| Rejection::Unavailable)?;
            let [seat] = prepared.scope.actors.as_slice() else {
                return Err(Rejection::Unavailable);
            };
            seat.clone()
        };
        if seat.team_id.is_empty()
            || seat.member_id.is_empty()
            || seat.placement_event_id.is_empty()
            || (!selection.team_id.is_empty() && seat.team_id != selection.team_id)
            || (!selection.member_id.is_empty() && seat.member_id != selection.member_id)
        {
            return Err(Rejection::Unavailable);
        }
        let tools = Self {
            worker,
            pane_id,
            session_id,
            generation,
            seat,
            authority,
        };
        tools.ensure_live()?;
        Ok(tools)
    }

    fn ensure_live(&self) -> Result<(), Rejection> {
        if !self.authority.is_live() {
            return Err(Rejection::Unavailable);
        }
        Ok(())
    }

    fn execute(
        &self,
        intent: Intent<'_>,
        targets: Vec<String>,
        lookup: Option<ResultLookup>,
        command: Command,
    ) -> impl std::future::Future<Output = Result<(Entry, PendingResult), Rejection>> + Send + use<>
    {
        let tools = self.clone();
        let prepare = PrepareFormationEntryRequest {
            version: 1,
            route: i32::from(intent.route() as u8).into(),
            team_id: self.seat.team_id.clone(),
            pane_id: self.pane_id.clone(),
            session_id: self.session_id.clone(),
            target_ids: targets,
            command_id: lookup
                .as_ref()
                .map(|lookup| lookup.command_id.clone())
                .unwrap_or_default(),
            payload_digest: intent.payload_digest().to_vec(),
            owned_actor: self.seat.clone().into(),
            owned_generation: self.generation.clone(),
            ..Default::default()
        };
        async move {
            tools.ensure_live()?;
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
            if !tools.authority.confirm().await {
                return Err(Rejection::Unavailable);
            }
            let mut pending = PendingResult(lookup);
            let reply = match prepared.execute_owned(command).await {
                Ok(reply) => reply,
                Err(ClientError::OutcomeUnknown) => {
                    return Err(pending
                        .0
                        .as_ref()
                        .map_or(Rejection::Unavailable, ResultLookup::rejection));
                }
                Err(_) => {
                    return Err(if pending.0.take().is_some() {
                        Rejection::ResultRefused
                    } else {
                        Rejection::Unavailable
                    });
                }
            };
            tools.ensure_live()?;
            Ok((reply, pending))
        }
    }

    async fn dispatch(self, request: Request) -> Result<(Reply, PendingResult), Rejection> {
        match request {
            Request::TaskList { cursor } => {
                let open_only = true;
                let (reply, pending) = self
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
                Ok((task_reply(page, &self.seat.member_id)?, pending))
            }
            Request::TaskResult { task_id, body } => {
                let mut nonce = [0_u8; 16];
                getrandom::fill(&mut nonce).map_err(|_| Rejection::ResultRefused)?;
                let command_id = format!("report-{}", hex::encode(nonce));
                let lookup = ResultLookup::new(&self.seat.team_id, &task_id, command_id.clone());
                let (reply, pending) = self
                    .execute(
                        Intent::TaskWrite {
                            task: Some(&task_id),
                            kind: ReportKind::Result,
                            body: body.as_bytes(),
                        },
                        vec![task_id.clone()],
                        Some(lookup),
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
                    return Err(pending
                        .0
                        .as_ref()
                        .map_or(Rejection::Unavailable, ResultLookup::rejection));
                };
                Ok((
                    Reply::Result {
                        report_id: reply.report_id,
                    },
                    pending,
                ))
            }
        }
    }
}

mod local {
    use std::{ffi::OsStr, io, path::Path, process::ExitCode, time::Duration};

    use azami_mcp::{Rejection, Request};
    use serde::Serialize;
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        sync::{mpsc, oneshot, watch},
        time::timeout,
    };

    #[cfg(unix)]
    pub(crate) type Stream = tokio::net::UnixStream;
    #[cfg(windows)]
    pub(crate) type Stream = crate::owned_worker::windows::OwnedPipe;

    pub(crate) const TOOL: &str = "--azami-owned-mcp";
    pub(crate) const ENDPOINT: &str = "AZAMI_OWNED_MCP_ENDPOINT";
    pub(crate) const REFERENCE: &str = "AZAMI_OWNED_MCP_REFERENCE";

    #[cfg(windows)]
    fn disabled(value: &bool) -> bool {
        !*value
    }

    #[derive(Serialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub(crate) enum Hello<'a> {
        #[cfg(windows)]
        Probe,
        Caller,
        #[cfg(windows)]
        Owner {
            key: &'a [u8; 32],
            id: &'a [u8; 16],
            pane: &'a str,
            provider_pid: u32,
            provider_image: (u64, u64),
            epoch: &'a str,
            #[serde(skip_serializing_if = "str::is_empty")]
            team: &'a str,
            #[serde(skip_serializing_if = "str::is_empty")]
            member: &'a str,
            #[serde(skip_serializing_if = "disabled")]
            message_delivery_supported: bool,
        },
        Tool {
            key: &'a [u8; 32],
        },
    }

    pub(crate) async fn connect(path: &Path, hello: Hello<'_>) -> io::Result<Stream> {
        #[cfg(unix)]
        let mut stream = {
            let stream = Stream::connect(path).await?;
            if Some(stream.peer_cred()?.uid()) != azami_plugin::unix_process::worker_effective_uid()
            {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            stream
        };
        #[cfg(windows)]
        let mut stream = crate::owned_worker::windows::connect(
            path,
            crate::owned_worker::windows::image(&std::env::current_exe()?)?,
        )?;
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
        #[cfg(target_os = "macos")]
        let _executable_pin = std::env::current_exe()
            .ok()
            .and_then(|path| std::fs::File::open(path).ok());
        let endpoint = std::env::var_os(ENDPOINT).ok_or(io::ErrorKind::PermissionDenied)?;
        let reference = zeroize::Zeroizing::new(
            std::env::var(REFERENCE).map_err(|_| io::ErrorKind::PermissionDenied)?,
        );
        let mut key = zeroize::Zeroizing::new([0_u8; 32]);
        hex::decode_to_slice(reference.as_bytes(), &mut *key)
            .map_err(|_| io::ErrorKind::PermissionDenied)?;
        let mut stream = timeout(
            Duration::from_secs(5),
            connect(Path::new(&endpoint), Hello::Tool { key: &key }),
        )
        .await??;
        drop(reference);
        let (_live, receiver) = watch::channel(true);
        let (requests, mut pending) = mpsc::channel::<Call>(1);
        let relay = async {
            acknowledged(&mut stream).await?;
            #[cfg(windows)]
            return relay_calls(stream, &mut pending).await;
            #[cfg(unix)]
            loop {
                let _ = relay_calls(stream, &mut pending).await;
                let reconnect = super::wait_for_reconnect(|| async {
                    timeout(Duration::from_secs(2), async {
                        let mut stream =
                            connect(Path::new(&endpoint), Hello::Tool { key: &key }).await?;
                        acknowledged(&mut stream).await?;
                        stream.write_u8(1).await?;
                        Ok(stream)
                    })
                    .await?
                });
                stream = tokio::select! {
                    biased;
                    () = reject_calls(&mut pending) => return Ok(()),
                    stream = reconnect => stream,
                };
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

    type Call = (
        Request,
        oneshot::Sender<Result<azami_mcp::Reply, Rejection>>,
    );

    async fn relay_calls(stream: Stream, pending: &mut mpsc::Receiver<Call>) -> io::Result<()> {
        let (mut read, mut write) = tokio::io::split(stream);
        let mut response: Option<oneshot::Sender<_>> = None;
        loop {
            tokio::select! {
                biased;
                reply = super::read_frame(&mut read) => {
                    let reply = match reply {
                        Ok(reply) => reply,
                        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                        Err(error) => return Err(error),
                    };
                    let respond = response.take().ok_or(io::ErrorKind::InvalidData)?;
                    let _ = respond.send(reply);
                }
                request = pending.recv(), if response.is_none() => {
                    let Some((request, respond)) = request else { return Ok(()) };
                    super::write_frame(&mut write, &request).await?;
                    response = Some(respond);
                }
            }
        }
    }

    #[cfg(unix)]
    async fn reject_calls(pending: &mut mpsc::Receiver<Call>) {
        while let Some((_, reply)) = pending.recv().await {
            let _ = reply.send(Err(Rejection::Unavailable));
        }
    }
}

#[cfg(windows)]
pub(crate) use local::{ENDPOINT, REFERENCE, TOOL, acknowledged};
pub(crate) use local::{Hello, Stream, connect, invocation};

const MAX_LOCAL_FRAME: usize = 1024 * 1024;

fn task_reply(
    page: &mut azami_client::ReadInboxResponse,
    member: &str,
) -> Result<Reply, Rejection> {
    let mut entries = std::mem::take(&mut page.entries)
        .into_iter()
        .filter(|entry| entry.assignee_member_id == member)
        .peekable();
    let mut next_cursor = page.next_cursor.take();
    let mut last_cursor = None;
    let mut tasks = Vec::new();
    let mut task_bytes = 0;
    while let Some(entry) = entries.next() {
        let candidate_cursor = if entries.peek().is_some() {
            &entry.cursor
        } else {
            &next_cursor
        };
        let envelope = Ok::<_, Rejection>(Reply::Tasks {
            tasks: Vec::new(),
            next_cursor: candidate_cursor.clone(),
        });
        let envelope_bytes = serde_json::to_vec(&envelope)
            .map_err(|_| Rejection::Unavailable)?
            .len();
        let task = Task {
            task_id: entry.assignment_id,
            summary: entry.summary,
            acceptance_criteria: entry.acceptance,
            editable_paths: entry.touching,
        };
        // The empty envelope already includes the array brackets.
        let added = usize::from(!tasks.is_empty())
            + serde_json::to_vec(&task)
                .map_err(|_| Rejection::Unavailable)?
                .len();
        if envelope_bytes + task_bytes + added > MAX_LOCAL_FRAME {
            next_cursor = Some(last_cursor.ok_or(Rejection::Unavailable)?);
            break;
        }
        task_bytes += added;
        last_cursor = entry.cursor;
        tasks.push(task);
    }
    Ok(Reply::Tasks { tasks, next_cursor })
}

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

#[cfg(test)]
async fn serve_checked(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
    worker: Client,
    pane_id: String,
    session_id: String,
    generation: String,
    selection: FormationEntryActor,
    (live, foreground): (
        watch::Receiver<bool>,
        impl Fn() -> ForegroundCheckFuture + Send + Sync + 'static,
    ),
) -> std::io::Result<()> {
    serve_seat(
        stream,
        &OwnedSeat::checked(
            worker,
            pane_id,
            session_id,
            generation,
            selection,
            (live, false),
            foreground,
        ),
    )
    .await
}

pub(super) async fn serve_seat(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
    seat: &OwnedSeat,
) -> std::io::Result<()> {
    let (mut read, mut write) = tokio::io::split(stream);
    let mut lifetime = seat.authority.live.clone();
    let session = async move {
        loop {
            let request = read_frame(&mut read).await?;
            let tools = match seat.select().await {
                Ok(tools) => tools,
                Err(error) => {
                    if !seat.authority.confirm().await {
                        return Ok(());
                    }
                    write_frame(&mut write, &Err::<Reply, _>(error)).await?;
                    continue;
                }
            };
            let reply = tools.dispatch(request).await;
            if !seat.authority.confirm().await {
                return Ok(());
            }
            match reply {
                Ok((reply, mut pending)) => {
                    write_frame(&mut write, &Ok::<_, Rejection>(reply)).await?;
                    pending.0 = None;
                }
                Err(error) => write_frame(&mut write, &Err::<Reply, _>(error)).await?,
            }
        }
    };
    tokio::select! {
        biased;
        _ = lifetime.wait_for(|active| !*active) => Ok(()),
        result = session => result,
    }
}
#[cfg(windows)]
struct WorkerEpoch {
    generation: String,
    messages: bool,
}

#[cfg(windows)]
async fn supported_epoch(endpoint: &std::path::Path) -> Option<WorkerEpoch> {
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
        let epoch = String::from_utf8(bytes).map_err(io::Error::other)?;
        let support = async |stream: &mut Stream| match stream.read_u8().await {
            Ok(version) => Ok(version == 1),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(error) => Err(error),
        };
        // The first wire flag describes automatic Tasks, which Windows does not offer.
        support(&mut stream).await?;
        let message_delivery = support(&mut stream).await?;
        Ok::<_, io::Error>(WorkerEpoch {
            generation: epoch,
            messages: message_delivery,
        })
    })
    .await
    .ok()
    .and_then(Result::ok)
}

#[cfg(windows)]
pub(crate) struct Launch {
    endpoint: std::path::PathBuf,
    reference: zeroize::Zeroizing<[u8; 32]>,
    pane: String,
    epoch: String,
    message_delivery: bool,
    executable: std::path::PathBuf,
    image: (u64, u64),
    selection: FormationEntryActor,
}

#[cfg(windows)]
impl Launch {
    pub(crate) async fn from_environment(
        selection: FormationEntryActor,
        target: Option<azami_plugin::TargetId>,
    ) -> std::io::Result<Option<Self>> {
        let require_seat = !selection.team_id.is_empty();
        let resolved = Self::for_supported_worker(selection, target).await?;
        if require_seat && resolved.is_none() {
            return Err(std::io::ErrorKind::NotConnected.into());
        }
        Ok(resolved)
    }

    async fn for_supported_worker(
        selection: FormationEntryActor,
        target: Option<azami_plugin::TargetId>,
    ) -> std::io::Result<Option<Self>> {
        use std::io;
        let Some(pane) = target.map(|target| target.0) else {
            return Ok(None);
        };
        let Ok(endpoint) = crate::owned_worker::windows::rendezvous() else {
            return Ok(None);
        };
        let Some((executable, image)) = azami_cli::skills::executable_on_path("codex.exe")
            .as_deref()
            .and_then(native_image)
        else {
            return Ok(None);
        };
        let Some(epoch) = supported_epoch(&endpoint).await else {
            return Ok(None);
        };
        let mut reference = zeroize::Zeroizing::new([0_u8; 32]);
        getrandom::fill(&mut *reference).map_err(|_| io::ErrorKind::Other)?;
        Ok(Some(Self {
            endpoint,
            reference,
            pane,
            epoch: epoch.generation,
            message_delivery: epoch.messages,
            executable,
            image,
            selection,
        }))
    }

    pub(crate) fn configure(&self, command: &mut tokio::process::Command) {
        command
            .env(ENDPOINT, &self.endpoint)
            .env(REFERENCE, hex::encode(self.reference.as_slice()));
    }

    pub(crate) fn executable(&self) -> &std::path::Path {
        &self.executable
    }

    pub(crate) async fn register(
        &self,
        id: &[u8; 16],
        provider_pid: u32,
    ) -> std::io::Result<Stream> {
        let mut worker = connect(
            &self.endpoint,
            Hello::Owner {
                key: &self.reference,
                id,
                pane: &self.pane,
                provider_pid,
                provider_image: self.image,
                epoch: &self.epoch,
                team: &self.selection.team_id,
                member: &self.selection.member_id,
                message_delivery_supported: self.message_delivery,
            },
        )
        .await?;
        acknowledged(&mut worker).await?;
        Ok(worker)
    }

    pub(crate) fn message_delivery_supported(&self) -> bool {
        self.message_delivery
    }
}

#[cfg(unix)]
async fn wait_for_reconnect<T>(mut connect: impl AsyncFnMut() -> std::io::Result<T>) -> T {
    use std::time::Duration;

    let mut delay = Duration::from_millis(100);
    loop {
        if let Ok(result) = connect().await {
            return result;
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(1));
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(super) struct OwnedMemberCaller(pub String);

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
impl azami_plugin::WorkerHost for OwnedMemberCaller {
    fn observe(
        &self,
    ) -> azami_plugin::HostFuture<
        '_,
        Result<azami_plugin::ObservationSubscription, azami_plugin::HostUnavailable>,
    > {
        Box::pin(std::future::ready(Err(azami_plugin::HostUnavailable)))
    }

    fn member_binding_at<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
        _: Option<&'a azami_plugin::SessionId>,
    ) -> azami_plugin::HostFuture<
        'a,
        Result<Option<azami_plugin::SessionId>, azami_plugin::HostUnavailable>,
    > {
        Box::pin(async move {
            Ok(native_caller()
                .await
                .filter(|(pane, _, generation)| pane == &target.0 && generation == &self.0)
                .map(|(_, session, _)| azami_plugin::SessionId(session)))
        })
    }

    fn submit<'a>(
        &'a self,
        _: azami_plugin::Submission<'a>,
    ) -> azami_plugin::HostFuture<'a, azami_plugin::SubmissionOutcome> {
        Box::pin(std::future::ready(
            azami_plugin::SubmissionOutcome::Unavailable,
        ))
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(super) async fn native_caller() -> Option<(String, String, String)> {
    use tokio::io::AsyncReadExt as _;

    #[cfg(unix)]
    let endpoint =
        crate::owned_worker::socket_path(&azami_worker::hook_receipts::socket_path().ok()?);
    #[cfg(windows)]
    let endpoint = crate::owned_worker::windows::rendezvous().ok()?;
    tokio::time::timeout(std::time::Duration::from_millis(500), async {
        let mut stream = connect(&endpoint, Hello::Caller).await.ok()?;
        let length = usize::from(stream.read_u16().await.ok()?);
        if !(1..=1024).contains(&length) {
            return None;
        }
        let mut bytes = vec![0; length];
        stream.read_exact(&mut bytes).await.ok()?;
        serde_json::from_slice(&bytes).ok()
    })
    .await
    .ok()?
}

#[cfg(windows)]
fn native_image(path: &std::path::Path) -> Option<(std::path::PathBuf, (u64, u64))> {
    let executable = path.canonicalize().ok()?;
    let image = crate::owned_worker::windows::image(&executable).ok()?;
    Some((executable, image))
}

#[cfg(windows)]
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
        "mcp_servers.{}={}",
        azami_mcp::MEMBER_SERVER_NAME,
        toml::Value::Table(server)
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn owned_reconnect_waits_for_a_generation_after_a_long_outage() {
        use std::{io::ErrorKind, time::Duration};
        use tokio::time::Instant;

        let started = Instant::now();
        let outage = Duration::from_secs(65);
        let generation = tokio::time::timeout(
            outage + Duration::from_secs(2),
            wait_for_reconnect(|| async {
                if started.elapsed() < outage {
                    return Err(ErrorKind::NotConnected.into());
                }
                Ok("fresh-generation")
            }),
        )
        .await
        .unwrap();
        assert_eq!(generation, "fresh-generation");
    }

    #[cfg(windows)]
    #[test]
    fn codex_mcp_configuration_carries_only_environment_variable_names() {
        let mut command = tokio::process::Command::new("codex");
        let launch = Launch {
            endpoint: "/tmp/fixture-owned.sock".into(),
            reference: zeroize::Zeroizing::new([78; 32]),
            pane: "fixture-pane".into(),
            epoch: "fixture-epoch".into(),
            message_delivery: false,
            executable: "/tmp/codex".into(),
            image: (1, 2),
            selection: FormationEntryActor {
                team_id: "fixture-team".into(),
                member_id: "fixture-member".into(),
                ..Default::default()
            },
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
        for id in [&launch.selection.team_id, &launch.selection.member_id] {
            assert!(!args[1].contains(id));
            assert!(!command.as_std().get_envs().any(|(_, value)| {
                value.is_some_and(|value| value.to_string_lossy().contains(id))
            }));
        }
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

    #[test]
    fn unknown_result_names_the_original_report_in_the_coordinator_read() {
        let lookup = ResultLookup::new("run:example", "task:assigned", "report-original".into());
        let rejection = lookup.rejection();
        let payload = serde_json::to_value(&rejection).unwrap();
        assert_eq!(payload["command_id"], "report-original");
        assert_eq!(payload["report_id"], "report:report-original");
        assert_eq!(
            payload["next_command"],
            azami_cli::TaskReportsArgs::first_page_command(&ListAssignmentReportsRequest {
                run_id: "run:example".into(),
                assignment_id: "task:assigned".into(),
                ..Default::default()
            })
        );
        assert!(
            payload["next_command"]
                .as_str()
                .unwrap()
                .ends_with(" --history")
        );
        assert!(rejection.to_string().contains("authorized coordinator"));
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn automatic_delivery_uses_the_mcp_placement_even_when_the_pane_has_other_seats() {
        use axum::{Router, body::Body, response::Response, routing::post};
        use azami_client::{Credential, formation_entry::PrepareFormationEntryResponse};
        use azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION;
        let changed = Arc::new(AtomicBool::new(false));
        let router = Router::new().route(
            "/azami.v1.WorkerService/PrepareFormationEntry",
            post({
                let changed = Arc::clone(&changed);
                move || async move {
                    let actor = FormationEntryActor {
                        team_id: "run:a".into(),
                        member_id: "member-a".into(),
                        placement_event_id: if changed.load(Ordering::SeqCst) {
                            "new-placement".into()
                        } else {
                            "original-placement".into()
                        },
                        ..Default::default()
                    };
                    let reply = PrepareFormationEntryResponse {
                        version: OWNED_PLACEMENT_READ_VERSION,
                        actors: vec![actor],
                        ..Default::default()
                    };
                    Response::builder()
                        .header("content-type", "application/proto")
                        .body(Body::from(connectrpc::codec::encode_proto(&reply).unwrap()))
                        .unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let worker = Client::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            2_000,
            Credential::Worker("fixture-worker".into()),
        )
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let (_live, active) = watch::channel(true);
        let foreground = Arc::new(AtomicBool::new(true));
        let seat = OwnedSeat::checked(
            worker,
            "pane".into(),
            "owned:codex:0123456789abcdef0123456789abcdef".into(),
            "generation".into(),
            FormationEntryActor::default(),
            (active, true),
            {
                let foreground = Arc::clone(&foreground);
                move || Box::pin(std::future::ready(foreground.load(Ordering::SeqCst)))
            },
        );
        let mcp = seat.select().await.unwrap();
        assert_eq!(mcp.seat.team_id, "run:a");
        assert!(!seat.allows_delivery("run:b", "member-b").await);
        assert!(!seat.allows_delivery("run:a", "another").await);
        assert!(seat.allows_delivery("run:a", "member-a").await);
        changed.store(true, Ordering::SeqCst);
        assert!(!seat.allows_delivery("run:a", "member-a").await);
        assert_eq!(
            seat.select().await.unwrap().seat.placement_event_id,
            "original-placement"
        );
        changed.store(false, Ordering::SeqCst);
        foreground.store(false, Ordering::SeqCst);
        assert!(!seat.allows_delivery("run:a", "member-a").await);
        server.abort();
    }

    #[tokio::test]
    async fn large_owned_task_list_resumes_after_the_last_returned_task() {
        use axum::{Router, body::Bytes, response::IntoResponse, routing::post};
        use azami_client::{
            Credential,
            formation_entry::{
                ExecuteFormationEntryRequest, ExecuteFormationEntryResponse,
                PrepareFormationEntryResponse,
            },
        };
        use azami_protocol::{
            FORMATION_ENTRY_CAPABILITY, FORMATION_PREPARATION_HEADER,
            azami::v1::{FormationEntryInboxes, InboxEntry},
        };

        let router = Router::new()
            .route(
                "/azami.v1.WorkerService/PrepareFormationEntry",
                post(|| async {
                    let reply = PrepareFormationEntryResponse {
                        version: 1,
                        actors: vec![FormationEntryActor {
                            team_id: "run:example".into(),
                            member_id: "member".into(),
                            placement_event_id: "placement".into(),
                            ..Default::default()
                        }],
                        capabilities: vec![FORMATION_ENTRY_CAPABILITY.into()],
                        ..Default::default()
                    };
                    (
                        [
                            ("content-type", "application/proto"),
                            (FORMATION_PREPARATION_HEADER, "fixture-proof"),
                        ],
                        connectrpc::codec::encode_proto(&reply).unwrap(),
                    )
                        .into_response()
                }),
            )
            .route(
                "/azami.v1.WorkerService/ExecuteFormationEntry",
                post(|body: Bytes| async move {
                    let request: ExecuteFormationEntryRequest =
                        connectrpc::codec::decode_proto(&body).unwrap();
                    let Some(Command::ListTasks(request)) = request.command else {
                        panic!("expected Task list");
                    };
                    let after = request.cursor.map_or(0, |cursor| cursor.parse().unwrap());
                    let entries = (after + 1..=50)
                        .map(|index| InboxEntry {
                            assignee_member_id: "member".into(),
                            assignment_id: format!("task:{index}"),
                            summary: "x".repeat(21 * 1024),
                            cursor: Some(index.to_string()),
                            ..Default::default()
                        })
                        .collect();
                    let reply = ExecuteFormationEntryResponse {
                        result: Some(Entry::TaskList(Box::new(FormationEntryInboxes {
                            contexts: vec![azami_client::ReadInboxResponse {
                                entries,
                                ..Default::default()
                            }],
                            ..Default::default()
                        }))),
                        ..Default::default()
                    };
                    (
                        [("content-type", "application/proto")],
                        connectrpc::codec::encode_proto(&reply).unwrap(),
                    )
                        .into_response()
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let worker = Client::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            2_000,
            Credential::Worker("fixture-worker".into()),
        )
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let (mut adapter, socket) = tokio::io::duplex(4096);
        let (live, receiver) = watch::channel(true);
        let relay = serve_checked(
            socket,
            worker,
            "pane".into(),
            "owned:codex:fedcba9876543210fedcba9876543210".into(),
            "generation".into(),
            Default::default(),
            (receiver, || -> ForegroundCheckFuture {
                Box::pin(async { true })
            }),
        );
        let adapter = async {
            let mut cursor = None;
            let mut received = 0;
            for _ in 0..2 {
                write_frame(&mut adapter, &Request::TaskList { cursor })
                    .await
                    .unwrap();
                let Reply::Tasks { tasks, next_cursor } =
                    read_frame::<Result<Reply, Rejection>>(&mut adapter)
                        .await
                        .unwrap()
                        .unwrap()
                else {
                    panic!("expected Task page");
                };
                assert!(!tasks.is_empty());
                for task in tasks {
                    received += 1;
                    assert_eq!(task.task_id, format!("task:{received}"));
                    assert_eq!(task.summary.len(), 21 * 1024);
                }
                cursor = next_cursor;
                if let Some(next) = &cursor {
                    assert_eq!(next, &received.to_string());
                } else {
                    break;
                }
            }
            assert_eq!(received, 50);
            assert!(cursor.is_none());
            live.send(false).unwrap();
        };
        let (relay, ()) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(relay, adapter)
        })
        .await
        .unwrap();
        relay.unwrap();
        server.abort();
    }

    #[test]
    fn oversized_owned_task_is_rejected_before_writing_a_reply() {
        let mut page = azami_client::ReadInboxResponse {
            entries: vec![azami_protocol::azami::v1::InboxEntry {
                assignee_member_id: "member".into(),
                summary: "x".repeat(MAX_LOCAL_FRAME),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(matches!(
            task_reply(&mut page, "member"),
            Err(Rejection::Unavailable)
        ));
    }

    #[tokio::test]
    async fn foreground_loss_after_prepare_prevents_result_execute() {
        foreground_loss(false, true).await;
    }

    #[tokio::test]
    async fn foreground_loss_after_execute_withholds_the_buffered_reply() {
        foreground_loss(true, true).await;
    }

    #[tokio::test]
    async fn foreground_loss_after_task_list_prepare_prevents_execute() {
        foreground_loss(false, false).await;
    }

    #[tokio::test]
    async fn foreground_loss_withholds_the_buffered_task_list() {
        foreground_loss(true, false).await;
    }

    async fn foreground_loss(after_execute: bool, writes_result: bool) {
        use axum::{Router, body::Body, response::Response, routing::post};
        use azami_client::{
            Credential, SubmitReportResponse,
            formation_entry::{ExecuteFormationEntryResponse, PrepareFormationEntryResponse},
        };
        use azami_protocol::{
            FORMATION_ENTRY_CAPABILITY, FORMATION_PREPARATION_HEADER,
            azami::v1::{FormationEntryInboxes, InboxEntry},
        };
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let foreground = Arc::new(AtomicBool::new(true));
        let prepares = Arc::new(AtomicUsize::new(0));
        let executes = Arc::new(AtomicUsize::new(0));
        let paused = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let router = Router::new()
            .route(
                "/azami.v1.WorkerService/PrepareFormationEntry",
                post({
                    let foreground = Arc::clone(&foreground);
                    let prepares = Arc::clone(&prepares);
                    let paused = Arc::clone(&paused);
                    let release = Arc::clone(&release);
                    move || async move {
                        if prepares.fetch_add(1, Ordering::SeqCst) == 1 && !after_execute {
                            paused.notify_one();
                            release.notified().await;
                            foreground.store(false, Ordering::SeqCst);
                        }
                        let reply = PrepareFormationEntryResponse {
                            version: 1,
                            actors: vec![FormationEntryActor {
                                team_id: "run:example".into(),
                                member_id: "member".into(),
                                placement_event_id: "placement".into(),
                                ..Default::default()
                            }],
                            capabilities: vec![FORMATION_ENTRY_CAPABILITY.into()],
                            ..Default::default()
                        };
                        Response::builder()
                            .header("content-type", "application/proto")
                            .header(FORMATION_PREPARATION_HEADER, "fixture-proof")
                            .body(Body::from(connectrpc::codec::encode_proto(&reply).unwrap()))
                            .unwrap()
                    }
                }),
            )
            .route(
                "/azami.v1.WorkerService/ExecuteFormationEntry",
                post({
                    let foreground = Arc::clone(&foreground);
                    let executes = Arc::clone(&executes);
                    let paused = Arc::clone(&paused);
                    let release = Arc::clone(&release);
                    move || async move {
                        executes.fetch_add(1, Ordering::SeqCst);
                        let result = if writes_result {
                            Entry::WrittenTask(Box::new(SubmitReportResponse {
                                report_id: "report:buffered".into(),
                                ..Default::default()
                            }))
                        } else {
                            Entry::TaskList(Box::new(FormationEntryInboxes {
                                contexts: vec![azami_client::ReadInboxResponse {
                                    entries: vec![InboxEntry {
                                        assignee_member_id: "member".into(),
                                        assignment_id: "task:buffered".into(),
                                        summary: "Buffered Task body".into(),
                                        ..Default::default()
                                    }],
                                    ..Default::default()
                                }],
                                ..Default::default()
                            }))
                        };
                        let reply = ExecuteFormationEntryResponse {
                            result: Some(result),
                            ..Default::default()
                        };
                        if after_execute {
                            paused.notify_one();
                            release.notified().await;
                            foreground.store(false, Ordering::SeqCst);
                        }
                        Response::builder()
                            .header("content-type", "application/proto")
                            .body(Body::from(connectrpc::codec::encode_proto(&reply).unwrap()))
                            .unwrap()
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let worker = Client::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            2_000,
            Credential::Worker("fixture-worker".into()),
        )
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let (mut adapter, socket) = tokio::io::duplex(4096);
        let (live, receiver) = watch::channel(true);
        let check = move || -> Pin<Box<dyn Future<Output = bool> + Send>> {
            let foreground = Arc::clone(&foreground);
            // A failed observation must stay final even if the pane returns.
            Box::pin(async move { foreground.swap(true, Ordering::SeqCst) })
        };
        let relay = serve_checked(
            socket,
            worker,
            "pane".into(),
            "owned:codex:fedcba9876543210fedcba9876543210".into(),
            "generation".into(),
            Default::default(),
            (receiver, check),
        );
        let adapter = async {
            let request = if writes_result {
                Request::TaskResult {
                    task_id: "task:assigned".into(),
                    body: "Result body".into(),
                }
            } else {
                Request::TaskList { cursor: None }
            };
            write_frame(&mut adapter, &request).await.unwrap();
            paused.notified().await;
            assert_eq!(executes.load(Ordering::SeqCst), usize::from(after_execute));
            release.notify_one();
            let error = read_frame::<Result<Reply, Rejection>>(&mut adapter)
                .await
                .err()
                .unwrap();
            assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
            assert!(
                *live.borrow(),
                "the lifetime channel stays open after foreground loss"
            );
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(relay, adapter)
        })
        .await
        .unwrap();
        result.unwrap();
        assert_eq!(prepares.load(Ordering::SeqCst), 2);
        assert_eq!(executes.load(Ordering::SeqCst), usize::from(after_execute));
        server.abort();
    }
}
