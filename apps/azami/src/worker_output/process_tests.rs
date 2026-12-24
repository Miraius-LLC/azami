//! Exercise the executable's invocation, transport, final output and teardown
//! in a subprocess. The control socket is independent of stdout and stderr.

use super::*;
use azami_protocol::azami::v1::{SubscribeDeliveriesRequest, WorkerHeartbeatRequest};
use buffa::Message as _;
use rustix::{
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    process::{Pid, Signal, kill_process},
};
use std::{fs::File, os::unix::net::UnixDatagram, path::Path, process::Stdio, sync::OnceLock};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{TcpListener, TcpStream},
    process::{Child, Command},
    sync::mpsc as async_mpsc,
    task::JoinSet,
    time::timeout,
};

const CONTROL: &str = "AZAMI_TEST_DIAGNOSTIC_CONTROL";
const CHILD: &str = "worker_output::process_tests::invocation_child";
const LIMIT: Duration = Duration::from_secs(8);
const WAIT_FOR_WRITER: &str = "AZAMI_TEST_DIAGNOSTIC_WAIT_FOR_WRITER";
static WRITER_STARTED: OnceLock<()> = OnceLock::new();
#[cfg(target_os = "macos")]
const EXIT_TOLERANCE: Duration = Duration::from_millis(150);
#[cfg(target_os = "macos")]
const MANAGED_WRITER_DELAY: Duration = Duration::from_millis(250);

pub(crate) fn mark(label: &str) {
    mark_at(label, Instant::now());
}

pub(crate) fn mark_at(label: &str, now: Instant) {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    if let Some(path) = std::env::var_os(CONTROL) {
        let elapsed = now.duration_since(*EPOCH.get_or_init(|| now));
        let socket = UnixDatagram::unbound().unwrap();
        socket.set_nonblocking(true).unwrap();
        socket
            .send_to(format!("{label} {}", elapsed.as_nanos()).as_bytes(), path)
            .unwrap();
    }
}

pub(crate) fn mark_writer_started() {
    mark("before-write");
    let _ = WRITER_STARTED.set(());
}

pub(crate) fn wait_for_writer_if_requested() {
    if std::env::var_os(WAIT_FOR_WRITER).is_some() {
        WRITER_STARTED.wait();
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn delay_managed_writer_if_requested() {
    if std::env::var_os("AZAMI_TEST_DIAGNOSTIC_DELAY_WRITER").is_some() {
        thread::sleep(MANAGED_WRITER_DELAY);
    }
}

pub(crate) fn hold_stderr_if_requested() {
    if std::env::var_os("AZAMI_TEST_DIAGNOSTIC_LOCK").is_some() {
        let (held, ready) = mpsc::channel();
        thread::spawn(move || {
            let _lock = io::stderr().lock();
            held.send(()).unwrap();
            thread::park();
        });
        ready.recv_timeout(LIMIT).unwrap();
    }
}

#[test]
fn invocation_child() {
    let Some(control) = std::env::var_os(CONTROL) else {
        return;
    };
    let control = std::path::PathBuf::from(control);
    let gate = UnixDatagram::bind(control.with_extension("go")).unwrap();
    gate.set_read_timeout(Some(LIMIT)).unwrap();
    mark("child-ready");
    gate.recv(&mut [0; 1]).unwrap();
    let code = crate::run_parsed(azami_cli::ParsedInvocation {
        language: Language::English,
        language_option: None,
        command: Ok(Some(azami_cli::Command::Worker {
            action: azami_cli::WorkerCommand::Start {
                config: Some("worker.toml".into()),
            },
        })),
        json: true,
    });
    mark("invocation-returned");
    std::process::exit(i32::from(code));
}

fn output_pipe() -> (File, File) {
    let (reader, writer) = rustix::pipe::pipe().unwrap();
    for fd in [&reader, &writer] {
        rustix::io::fcntl_setfd(fd, rustix::io::FdFlags::CLOEXEC).unwrap();
    }
    (reader.into(), writer.into())
}

fn fill_pipe(mut writer: &File) {
    let flags = fcntl_getfl(writer).unwrap();
    fcntl_setfl(writer, flags | OFlags::NONBLOCK).unwrap();
    for chunk in [&[0; 4096][..], &[0; 1][..]] {
        loop {
            match writer.write(chunk) {
                Ok(n) => assert!(n > 0),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => panic!("pipe prefill: {error}"),
            }
        }
    }
    fcntl_setfl(writer, flags).unwrap();
}

fn command(home: &Path, origin: &str, control: &Path) -> Command {
    let data = home.join("data");
    let config = home.join("config");
    let runtime = home.join("runtime");
    std::fs::create_dir(&runtime).unwrap();
    let target =
        azami_config::CredentialTarget::new(origin, azami_config::CredentialScope::Worker).unwrap();
    azami_config::CredentialStore::new(
        azami_config::credential_directory(Some(&data), None),
        azami_config::OsKeyring,
    )
    .save_enrollment(&target, Ok("fixture-worker".into()))
    .unwrap();
    azami_config::save_worker_origin(&config.join("azami/worker-origin"), origin).unwrap();
    std::fs::write(home.join("worker.toml"),
        "[worker]\nheartbeat_interval_ms = 25\nreconnect_initial_delay_ms = 1\nreconnect_max_delay_ms = 1\n").unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", CHILD, "--nocapture"])
        .env_clear()
        // libtest invokes the executable path on a secondary thread.
        .env("RUST_MIN_STACK", "16777216")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", config)
        .env("XDG_DATA_HOME", data)
        .env("XDG_RUNTIME_DIR", runtime)
        .env(CONTROL, control)
        .current_dir(home)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    child
}

async fn marker(socket: &tokio::net::UnixDatagram, expected: &str) -> Duration {
    wait_for_marker(socket, expected, true).await
}

async fn wait_for_marker(
    socket: &tokio::net::UnixDatagram,
    expected: &str,
    writer_blocked: bool,
) -> Duration {
    timeout(LIMIT, async {
        let mut buffer = [0; 128];
        loop {
            let len = socket.recv(&mut buffer).await.unwrap();
            let message = std::str::from_utf8(&buffer[..len]).unwrap();
            let (label, timestamp) = message.split_once(' ').unwrap();
            assert!(
                !writer_blocked || label != "after-write",
                "writer progressed on an undrained pipe"
            );
            if label == expected {
                return Duration::from_nanos(timestamp.parse().unwrap());
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("missing control marker: {expected}"))
}

async fn check_exit(
    child: &mut Child,
    control: &tokio::net::UnixDatagram,
    cleaned: Duration,
    code: i32,
) {
    let wait_started = marker(control, "writer-wait-started").await;
    let wait_until = marker(control, "writer-wait-until").await;
    // Check the budget supplied to the writer wait. Scheduling can delay
    // either starting the wait or resuming the child after it expires.
    assert_eq!(wait_until, wait_started.max(cleaned + EXIT_BUDGET));
    marker(control, "writer-wait-expired").await;
    marker(control, "invocation-returned").await;
    assert_eq!(
        timeout(LIMIT, child.wait()).await.unwrap().unwrap().code(),
        Some(code)
    );
}

#[derive(Debug)]
enum Event {
    Handshake(async_mpsc::UnboundedSender<()>),
    Subscribe(String, async_mpsc::UnboundedSender<Option<&'static str>>),
    Deferral(Vec<u8>),
    Heartbeat(String),
}

fn field(message: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
    message.extend([tag, u8::try_from(bytes.len()).unwrap()]);
    message.extend(bytes);
}

async fn serve_request(
    stream: TcpStream,
    events: async_mpsc::UnboundedSender<Event>,
    deny: bool,
    generation: Arc<std::sync::atomic::AtomicUsize>,
) -> io::Result<()> {
    use std::sync::atomic::Ordering::Relaxed;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).await? == 0 {
        // A bounded probe can close before it sends a request.
        return Ok(());
    }
    let path = line
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    let mut body_len = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).await?;
        if line.trim_end().is_empty() {
            break;
        }
        if let Some((header, value)) = line.split_once(':')
            && header.eq_ignore_ascii_case("content-length")
        {
            body_len = value.trim().parse().unwrap();
        }
    }
    let mut request = vec![0; body_len];
    reader.read_exact(&mut request).await?;
    let mut stream = reader.into_inner();
    let mut body = Vec::new();
    let mut status = "200 OK";
    let mut content = "application/proto";
    if path.ends_with("/Handshake") {
        if deny {
            let (send, mut response) = async_mpsc::unbounded_channel();
            events.send(Event::Handshake(send)).unwrap();
            response.recv().await.expect("fixture handshake response");
            status = "401 Unauthorized";
            content = "application/json";
            body.extend(br#"{"code":"unauthenticated"}"#);
        } else {
            let mut peer = vec![8, 1, 16, 1];
            for capability in [
                "worker.connection-generation",
                "worker.delivery-offers",
                "worker.delivery-receipts",
                "worker.delivery-input",
            ] {
                field(&mut peer, 26, capability.as_bytes());
            }
            let generation = format!("generation-{}", generation.fetch_add(1, Relaxed) + 1);
            let mut connection = Vec::new();
            field(&mut connection, 10, b"fixture-node");
            field(&mut connection, 18, generation.as_bytes());
            body.extend([16, 1]);
            field(&mut body, 10, &peer);
            field(&mut body, 34, &connection);
        }
    } else if path.ends_with("/SubscribeDeliveries") {
        let (send, mut commands) = async_mpsc::unbounded_channel();
        let (header, payload) = request.split_at(5);
        assert_eq!(header[0], 0);
        assert_eq!(
            u32::from_be_bytes(header[1..].try_into().unwrap()) as usize,
            payload.len()
        );
        let generation = SubscribeDeliveriesRequest::decode_from_slice(payload)
            .unwrap()
            .connection_generation
            .unwrap();
        events.send(Event::Subscribe(generation, send)).unwrap();
        stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: application/connect+proto\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n").await?;
        while let Some(Some(id)) = commands.recv().await {
            let mut offer = vec![56, 4]; // FencedHandOff
            field(&mut offer, 10, id.as_bytes());
            field(&mut offer, 18, b"run:fixture");
            field(&mut offer, 26, b"task:fixture");
            field(&mut offer, 34, b"member-1");
            field(&mut offer, 42, b"fixture-pane");
            let mut message = Vec::new();
            field(&mut message, 18, b"Fixture work");
            field(&mut offer, 50, &message);
            field(&mut offer, 66, b"fixture-session");
            let mut frame = vec![0];
            frame.extend(u32::try_from(offer.len()).unwrap().to_be_bytes());
            frame.extend(offer);
            stream
                .write_all(format!("{:x}\r\n", frame.len()).as_bytes())
                .await?;
            stream.write_all(&frame).await?;
            stream.write_all(b"\r\n").await?;
        }
        return Ok(());
    } else if path.ends_with("/ReportDeliveryDeferral") {
        events.send(Event::Deferral(request)).unwrap();
        field(&mut body, 10, b"fixture-event");
    } else if path.ends_with("/WorkerHeartbeat") {
        let generation = WorkerHeartbeatRequest::decode_from_slice(&request)
            .unwrap()
            .connection_generation;
        events.send(Event::Heartbeat(generation)).unwrap();
    } else {
        panic!("unexpected fixture RPC: {path}");
    }
    stream.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: {content}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).as_bytes()).await?;
    stream.write_all(&body).await
}

async fn peer(deny: bool) -> (String, async_mpsc::UnboundedReceiver<Event>, JoinSet<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (events, incoming) = async_mpsc::unbounded_channel();
    let mut tasks = JoinSet::new();
    tasks.spawn(async move {
        let mut connections = JoinSet::new();
        let generation = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let (stream, _) = accepted.unwrap();
                    let events = events.clone();
                    let generation = generation.clone();
                    connections.spawn(async move {
                        let _ = serve_request(stream, events, deny, generation).await;
                    });
                }
                Some(done) = connections.join_next() => { done.unwrap(); }
            }
        }
    });
    (origin, incoming, tasks)
}

async fn matching<T>(
    incoming: &mut async_mpsc::UnboundedReceiver<Event>,
    mut select: impl FnMut(Event) -> Option<T>,
) -> T {
    timeout(LIMIT, async {
        loop {
            if let Some(value) = select(incoming.recv().await.unwrap()) {
                return value;
            }
        }
    })
    .await
    .unwrap()
}

async fn subscribe(
    incoming: &mut async_mpsc::UnboundedReceiver<Event>,
) -> (String, async_mpsc::UnboundedSender<Option<&'static str>>) {
    matching(incoming, |event| match event {
        Event::Subscribe(generation, sender) => Some((generation, sender)),
        _ => None,
    })
    .await
}

async fn delivery(
    incoming: &mut async_mpsc::UnboundedReceiver<Event>,
    offers: &async_mpsc::UnboundedSender<Option<&'static str>>,
    id: &'static str,
) {
    offers.send(Some(id)).unwrap();
    deferral(incoming, id).await;
}

async fn deferral(incoming: &mut async_mpsc::UnboundedReceiver<Event>, id: &str) {
    matching(incoming, |event| match event {
        Event::Deferral(body) if body.windows(id.len()).any(|bytes| bytes == id.as_bytes()) => {
            Some(())
        }
        _ => None,
    })
    .await;
}

async fn heartbeat(incoming: &mut async_mpsc::UnboundedReceiver<Event>, generation: &str) {
    matching(incoming, |event| match event {
        Event::Heartbeat(observed) if observed == generation => Some(()),
        _ => None,
    })
    .await;
}

#[tokio::test]
async fn full_shared_pipe_preserves_worker_progress_and_success_exit() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let control_path = root.path().join("control");
    let control = tokio::net::UnixDatagram::bind(&control_path).unwrap();
    let (origin, mut events, _peer) = peer(false).await;
    let (_reader, writer) = output_pipe();
    let mut child = command(root.path(), &origin, &control_path)
        .stdout(writer.try_clone().unwrap())
        .stderr(writer.try_clone().unwrap())
        .spawn()
        .unwrap();
    marker(&control, "child-ready").await;
    control
        .send_to(b"go", control_path.with_extension("go"))
        .await
        .unwrap();
    let (first_generation, first) = subscribe(&mut events).await;
    fill_pipe(&writer);
    drop(writer);
    // Invalid IDs exercise the diagnostic before the no-route outcome,
    // without contacting a provider. The peer checks the actual deferral.
    first.send(Some("first\n")).unwrap();
    marker(&control, "before-write").await;
    deferral(&mut events, "first\n").await;
    delivery(&mut events, &first, "second\n").await;
    heartbeat(&mut events, &first_generation).await;
    first.send(None).unwrap();
    // The early reconnect may subscribe and time out. Only the generation
    // that enters the Worker loop sends a heartbeat.
    let mut subscriptions = std::collections::HashMap::new();
    let second = matching(&mut events, |event| match event {
        Event::Subscribe(generation, sender) => {
            subscriptions.insert(generation, sender);
            None
        }
        Event::Heartbeat(generation) if generation != first_generation => {
            subscriptions.remove(&generation)
        }
        _ => None,
    })
    .await;
    delivery(&mut events, &second, "third\n").await;
    kill_process(
        Pid::from_raw(i32::try_from(child.id().unwrap()).unwrap()).unwrap(),
        Signal::TERM,
    )
    .unwrap();
    let cleaned = marker(&control, "transport-cleaned").await;
    check_exit(&mut child, &control, cleaned, 0).await;
}

#[tokio::test]
async fn full_shared_pipe_or_stderr_lock_preserves_operational_failure_exit() {
    for hold_lock in [false, true] {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let control_path = root.path().join("control");
        let control = tokio::net::UnixDatagram::bind(&control_path).unwrap();
        let (origin, mut events, _peer) = peer(true).await;
        let (_reader, writer) = output_pipe();
        let mut child = command(root.path(), &origin, &control_path);
        child
            .env("AZAMI_TEST_DIAGNOSTIC_MANAGED", "1")
            // The failing handshake need not produce output until finish
            // queues the error. Let the writer reach its blocked write
            // before observing the final wait, even on a busy host.
            .env(WAIT_FOR_WRITER, "1");
        if hold_lock {
            child.env("AZAMI_TEST_DIAGNOSTIC_LOCK", "1");
        }
        let mut child = child
            .stdout(writer.try_clone().unwrap())
            .stderr(writer.try_clone().unwrap())
            .spawn()
            .unwrap();
        marker(&control, "child-ready").await;
        control
            .send_to(b"go", control_path.with_extension("go"))
            .await
            .unwrap();
        let respond = failed_handshake(&mut events).await;
        if !hold_lock {
            fill_pipe(&writer);
        }
        drop(writer);
        respond.send(()).unwrap();
        let cleaned = marker(&control, "transport-cleaned").await;
        marker(&control, "before-write").await;
        let expected = Failure::WorkerSavedCredentialRejected.report().exit_code;
        check_exit(&mut child, &control, cleaned, i32::from(expected)).await;
    }
}

async fn failed_handshake(
    incoming: &mut async_mpsc::UnboundedReceiver<Event>,
) -> async_mpsc::UnboundedSender<()> {
    matching(incoming, |event| match event {
        Event::Handshake(send) => Some(send),
        _ => None,
    })
    .await
}

#[tokio::test]
async fn draining_pipe_preserves_operational_failure_json() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let control_path = root.path().join("control");
    let control = tokio::net::UnixDatagram::bind(&control_path).unwrap();
    let (origin, mut events, _peer) = peer(true).await;
    let child = command(root.path(), &origin, &control_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    marker(&control, "child-ready").await;
    control
        .send_to(b"go", control_path.with_extension("go"))
        .await
        .unwrap();
    failed_handshake(&mut events).await.send(()).unwrap();
    let output = timeout(LIMIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 2, "{stderr}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(stderr.lines().next().unwrap()).unwrap()["event"],
        "build_identity"
    );
    let failure = Failure::WorkerSavedCredentialRejected;
    let expected = serde_json::to_value(failure.report()).unwrap();
    let report: serde_json::Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
    assert_eq!(report, expected);
    assert_eq!(
        output.status.code(),
        Some(i32::from(failure.report().exit_code))
    );
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn managed_log_drop_spends_only_the_remaining_worker_output_budget() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let control_path = root.path().join("control");
    let control = tokio::net::UnixDatagram::bind(&control_path).unwrap();
    let (origin, mut events, _peer) = peer(true).await;
    let mut child = command(root.path(), &origin, &control_path)
        .env("AZAMI_TEST_DIAGNOSTIC_MANAGED", "1")
        .env("AZAMI_TEST_DIAGNOSTIC_DELAY_WRITER", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    marker(&control, "child-ready").await;
    control
        .send_to(b"go", control_path.with_extension("go"))
        .await
        .unwrap();
    failed_handshake(&mut events).await.send(()).unwrap();
    let cleaned = wait_for_marker(&control, "transport-cleaned", false).await;
    let written = wait_for_marker(&control, "after-write", false).await;
    let drain_started = wait_for_marker(&control, "managed-drain", false).await;
    let returned = wait_for_marker(&control, "invocation-returned", false).await;

    let writer_time = written.checked_sub(cleaned).unwrap();
    let drain_start = drain_started.checked_sub(cleaned).unwrap();
    let total = returned.checked_sub(cleaned).unwrap();
    assert!(writer_time >= MANAGED_WRITER_DELAY, "{writer_time:?}");
    assert!(
        drain_start >= writer_time && drain_start < EXIT_BUDGET,
        "{drain_start:?}"
    );
    // The downstream completion sender remains alive without sending. Returning
    // early would skip the remaining wait. Starting a new budget could take
    // at least 750 ms, beyond the 650 ms upper bound including tolerance.
    assert!(
        (EXIT_BUDGET..=EXIT_BUDGET + EXIT_TOLERANCE).contains(&total),
        "cleanup-to-return: {total:?}, managed drain started at {drain_start:?}"
    );

    let expected = Failure::WorkerSavedCredentialRejected.report().exit_code;
    assert_eq!(
        timeout(LIMIT, child.wait()).await.unwrap().unwrap().code(),
        Some(i32::from(expected))
    );
}
