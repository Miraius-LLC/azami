use super::{Http, Process, elapsed_ms, log_to, output, poll, ports, random_hex, scratch, seconds};
use crate::experiments::{Result, digest, file_digest, invalid, read_output};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, Permissions},
    io::{self, BufRead as _, BufReader, Read as _, Seek as _, Write as _},
    os::unix::{
        fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _, symlink},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const SESSION: &str = "20000000-0000-4000-8000-000000000001";
const WORKER_PATH: &str = "/usr/bin:/bin:/usr/sbin";
type Environment = BTreeMap<String, String>;

struct ProviderState {
    snapshots: usize,
    by_pid: BTreeSet<u32>,
    subscriptions: Vec<UnixStream>,
    pause_unless: Option<[u32; 2]>,
    paused: bool,
    release: bool,
}

struct Provider {
    state: Arc<(Mutex<ProviderState>, Condvar)>,
    stopping: Arc<AtomicBool>,
    listener: Option<thread::JoinHandle<()>>,
}

impl Provider {
    fn start(path: &Path) -> Result<Self> {
        let socket = UnixListener::bind(path)?;
        socket.set_nonblocking(true)?;
        let state = Arc::new((
            Mutex::new(ProviderState {
                snapshots: 0,
                by_pid: BTreeSet::new(),
                subscriptions: Vec::new(),
                pause_unless: None,
                paused: false,
                release: false,
            }),
            Condvar::new(),
        ));
        let stopping = Arc::new(AtomicBool::new(false));
        let accept_state = Arc::clone(&state);
        let stop = Arc::clone(&stopping);
        let listener = thread::spawn(move || {
            while !stop.load(Ordering::Acquire) {
                match socket.accept() {
                    Ok((peer, _)) => {
                        let state = Arc::clone(&accept_state);
                        thread::spawn(move || {
                            let _ = Self::handle(peer, &state);
                        });
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            state,
            stopping,
            listener: Some(listener),
        })
    }

    fn handle(mut peer: UnixStream, state: &(Mutex<ProviderState>, Condvar)) -> Result<()> {
        peer.set_nonblocking(false)?;
        peer.set_read_timeout(Some(seconds(18)))?;
        peer.set_write_timeout(Some(seconds(5)))?;
        let pid = peer_pid(&peer);
        let mut line = String::new();
        BufReader::new(&peer).read_line(&mut line)?;
        if line.is_empty() {
            return Ok(());
        }
        let request: Value = serde_json::from_str(&line)?;
        let subscription = request["method"] == "events.subscribe";
        let result = if request["method"] == "session.snapshot" {
            let mut guard = state.0.lock().unwrap();
            if guard
                .pause_unless
                .is_some_and(|known| pid.is_none_or(|pid| !known.contains(&pid)))
                && !guard.paused
            {
                guard.paused = true;
                state.1.notify_all();
                guard = state.1.wait_while(guard, |state| !state.release).unwrap();
            }
            guard.snapshots += 1;
            if let Some(pid) = pid {
                guard.by_pid.insert(pid);
            }
            json!({"type":"session_snapshot","snapshot":{"panes":[{"pane_id":"fixture:pane","terminal_id":"fixture-terminal","label":"Fixture","agent_status":"idle",
                "agent_session":{"kind":"id","source":"herdr:codex","agent":"codex","value":SESSION}}]}})
        } else if subscription {
            json!({"type":"subscription_started"})
        } else {
            json!({"type":"unsupported"})
        };
        writeln!(peer, "{}", json!({"id":request["id"],"result":result}))?;
        if subscription {
            state.0.lock().unwrap().subscriptions.push(peer);
        }
        Ok(())
    }

    fn disconnect(&self) -> usize {
        let mut state = self.state.0.lock().unwrap();
        let snapshots = state.snapshots;
        state.subscriptions.clear();
        snapshots
    }

    fn release(&self) {
        self.state.0.lock().unwrap().release = true;
        self.state.1.notify_all();
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.release();
        self.stopping.store(true, Ordering::Release);
        if let Some(listener) = self.listener.take() {
            let _ = listener.join();
        }
        self.disconnect();
    }
}

#[cfg(target_os = "linux")]
fn peer_pid(peer: &UnixStream) -> Option<u32> {
    let credential =
        nix::sys::socket::getsockopt(peer, nix::sys::socket::sockopt::PeerCredentials).ok()?;
    u32::try_from(credential.pid()).ok()
}

#[cfg(target_os = "macos")]
fn peer_pid(_: &UnixStream) -> Option<u32> {
    None
}

fn command(binary: &Path, environment: &Environment) -> Command {
    let mut command = Command::new(binary);
    command.env_clear().envs(environment);
    command
}

pub(super) fn input_result(
    command: &mut Command,
    payload: &[u8],
    budget: u64,
) -> Result<(ExitStatus, Vec<u8>)> {
    let mut input = tempfile::tempfile()?;
    input.write_all(payload)?;
    input.rewind()?;
    let stderr = tempfile::tempfile()?;
    let mut process = Process::start(command.stdin(input).stderr(stderr.try_clone()?))?;
    let status = process.wait(budget)?;
    Ok((status, read_output(stderr)?))
}

fn hook(binary: &Path, env: &Environment, name: &str) -> Result<Value> {
    let payload = json!({"hook_event_name":"UserPromptSubmit","session_id":SESSION,
        "prompt":format!("fixture\n\n[azami-delivery:v1 {name} {}]","a".repeat(64))});
    let start = Instant::now();
    let (status, error) = input_result(
        command(binary, env).arg("hook-receipt"),
        &serde_json::to_vec(&payload)?,
        4,
    )?;
    if !status.success() {
        return Err(invalid(format!("fixture hook failed with {status}")));
    }
    Ok(json!({"ms":elapsed_ms(start,1),"diagnostic":String::from_utf8_lossy(&error).trim()}))
}

fn saved(data: &Path, suffixes: &[&str], marker: &str) -> Result<usize> {
    let mut count = 0;
    for entry in fs::read_dir(data)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            count += saved(&entry.path(), suffixes, marker)?;
        } else if suffixes
            .iter()
            .any(|suffix| entry.file_name().to_string_lossy().ends_with(suffix))
            && fs::read(entry.path())?
                .windows(marker.len())
                .any(|window| window == marker.as_bytes())
        {
            count += 1;
        }
    }
    Ok(count)
}

fn node_path(data: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(data)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            node_path(&entry.path(), paths)?;
        } else if entry.file_name() == "node-id" {
            paths.push(entry.path());
        }
    }
    Ok(())
}

fn join_legacy_fixture(
    origin: &str,
    api: u16,
    secret: &str,
    binary: &Path,
    env: &Environment,
    root: &Path,
) -> Result<()> {
    let response = Http::connect(api, Duration::from_millis(500))?.request(
        "POST",
        "/worker/pairing",
        &[("Authorization", &format!("Bearer {secret}"))],
        b"",
    )?;
    let token = response
        .headers
        .get("azami-enrollment-credential")
        .filter(|token| !token.is_empty())
        .ok_or_else(|| invalid("fixture enrollment credential missing"))?;
    if response.status != 201 {
        return Err(invalid("fixture pairing failed"));
    }
    let mut join = command(binary, env);
    join.args(["worker", "join", origin, "--json"])
        .stdout(Stdio::null())
        .current_dir(root);
    if !input_result(&mut join, format!("{token}\n").as_bytes(), 10)?
        .0
        .success()
    {
        return Err(invalid("fixture Worker join failed"));
    }
    Ok(())
}

struct Trial<'a> {
    root: &'a Path,
    binary: &'a Path,
    origin: String,
    api: u16,
    health: u16,
    secret: String,
    env: Environment,
    provider: Provider,
}

fn private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(path)
}

impl<'a> Trial<'a> {
    fn new(root: &'a Path, db: &Path, binary: &'a Path, locale: &str) -> Result<Self> {
        let home = root.join("home");
        let runtime = root.join("runtime");
        let data = root.join("data");
        for path in [&home, &runtime, &data] {
            private_dir(path)?;
        }
        let provider_path = root.join("provider.sock");
        let (api, health) = ports()?;
        let origin = format!("http://127.0.0.1:{api}");
        let secret = random_hex::<24>()?;
        fs::write(
            root.join("server.toml"),
            format!(
                "listen = \"127.0.0.1:{api}\"\nhealth_port = {health}\ndatabase_url = \"sqlite://{}/ledger?mode=rwc\"\nclient_token_sha256 = \"{}\"\n",
                db.display(),
                digest(secret.as_bytes())
            ),
        )?;
        let env = BTreeMap::from([
            ("HOME".into(), home.to_string_lossy().into_owned()),
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("LC_ALL".into(), locale.into()),
            (
                "XDG_RUNTIME_DIR".into(),
                runtime.to_string_lossy().into_owned(),
            ),
            ("XDG_DATA_HOME".into(), data.to_string_lossy().into_owned()),
            ("AZAMI_SERVER_URL".into(), origin.clone()),
            (
                "AZAMI_WORKER_PROVIDER_SOCKET".into(),
                provider_path.to_string_lossy().into_owned(),
            ),
        ]);
        Ok(Self {
            root,
            binary,
            origin,
            api,
            health,
            secret,
            env,
            provider: Provider::start(&provider_path)?,
        })
    }

    fn server(&self) -> Result<Process> {
        let mut server = command(self.binary, &self.env);
        server
            .args(["server", "start", "--config"])
            .arg(self.root.join("server.toml"))
            .current_dir(self.root);
        log_to(&mut server, &self.root.join("server.log"))?;
        Ok(Process::start(&mut server)?)
    }

    fn ready(&self) -> Result<()> {
        poll("Server ready", 10, || {
            Ok(Http::connect(self.health, Duration::from_millis(500))
                .ok()
                .and_then(|mut http| http.request("GET", "/readyz", &[], b"").ok())
                .filter(|response| response.status == 200)
                .map(|_| ()))
        })
    }

    fn child(&self, path: &Path, env: &Environment) -> Result<Process> {
        let mut worker = command(path, env);
        worker
            .args(["worker", "start"])
            .current_dir(&self.env["HOME"]);
        log_to(&mut worker, &self.root.join("worker.log"))?;
        Ok(Process::start(&mut worker)?)
    }

    fn enroll(&self) -> Result<()> {
        join_legacy_fixture(
            &self.origin,
            self.api,
            &self.secret,
            self.binary,
            &self.env,
            self.root,
        )
    }

    fn receipt(&self) -> PathBuf {
        Path::new(&self.env["XDG_RUNTIME_DIR"]).join("azami-hooks/receipt.sock")
    }
    fn data(&self) -> &Path {
        Path::new(&self.env["XDG_DATA_HOME"])
    }

    fn worker_ready(&self, worker: &mut Process, snapshots: usize, managed: bool) -> Result<()> {
        poll("Worker snapshot", 10, || {
            if let Some(status) = worker.0.try_wait()? {
                return Err(invalid(format!("Worker exited: {status}")));
            }
            let latest = self.provider.state.0.lock().unwrap();
            if latest.snapshots <= snapshots || !is_socket(&self.receipt()) {
                return Ok(None);
            }
            let seen = latest.by_pid.contains(&worker.id());
            drop(latest);
            let ready = if managed {
                install(
                    &self.receipt().with_file_name("install.sock"),
                    worker.id(),
                    "",
                    true,
                )
                .is_ok_and(|status| status["delivery_ready"] == true)
                    && children(worker.id())?.len() == 1
            } else {
                seen
            };
            Ok(ready.then_some(()))
        })
    }
}

fn is_socket(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.file_type().is_socket())
}

fn children(pid: u32) -> Result<Vec<u32>> {
    fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))?
        .split_whitespace()
        .map(|pid| {
            pid.parse()
                .map_err(|_| invalid("invalid fixture child PID"))
        })
        .collect()
}

fn pss(pid: u32) -> Result<u64> {
    fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))?
        .lines()
        .find_map(|line| line.strip_prefix("Pss:"))
        .and_then(|tail| tail.split_whitespace().next()?.parse().ok())
        .ok_or_else(|| invalid("no PSS sample"))
}

fn plan(env: &Environment, binary: &Path) -> Value {
    json!({"executable":binary,"config":null,"environment":env,"working_directory":env["HOME"],
        "provider_socket":env["AZAMI_WORKER_PROVIDER_SOCKET"],"provider_source":"environment"})
}

fn arguments(env: &Environment, binary: &Path, state: &Path) -> Vec<String> {
    ["/usr/bin/env".into(), "-i".into()]
        .into_iter()
        .chain(env.iter().map(|(key, value)| format!("{key}={value}")))
        .chain([
            format!("AZAMI_WORKER_SERVICE_STATE={}", state.display()),
            binary.to_string_lossy().into_owned(),
            "worker".into(),
            "start".into(),
        ])
        .collect()
}

fn secure_write(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    fs::write(path, bytes)?;
    fs::set_permissions(path, Permissions::from_mode(0o600))
}

fn managed_definition(env: &Environment, binary: &Path) -> Result<(Environment, PathBuf)> {
    let home = Path::new(&env["HOME"]);
    let state = home.join(".local/state/azami/worker");
    private_dir(&state)?;
    let unit = home.join(".config/systemd/user/azami-worker.service");
    private_dir(unit.parent().unwrap())?;
    let args = arguments(env, binary, &state)
        .iter()
        .map(|arg| format!("\"{arg}\""))
        .collect::<Vec<_>>()
        .join(" ");
    let service = format!(
        "[Unit]\nDescription=Azami Worker\n\n[Service]\nType=exec\nExecStart={args}\nWorkingDirectory={}\nUMask=0077\nRestart=no\nKillSignal=SIGTERM\nKillMode=control-group\nTimeoutStopSec=30\nSendSIGKILL=no\nStandardOutput=journal\nStandardError=journal\n\n[Install]\nWantedBy=default.target\n",
        home.display()
    );
    secure_write(&unit, &service)?;
    secure_write(
        &state.join("ownership.json"),
        serde_json::to_vec(&json!({
            "schema":1,"label":"azami-worker.service","plist_sha256":digest(service.as_bytes()),"plan":plan(env,binary)
        }))?,
    )?;
    let mut env = env.clone();
    env.insert(
        "AZAMI_WORKER_SERVICE_STATE".into(),
        state.to_string_lossy().into_owned(),
    );
    Ok((env, state))
}

fn install(path: &Path, host_pid: u32, target: &str, inspect: bool) -> Result<Value> {
    let mut connection = UnixStream::connect(path)?;
    connection.set_read_timeout(Some(seconds(16)))?;
    connection.set_write_timeout(Some(seconds(4)))?;
    let bytes = serde_json::to_vec(
        &json!({"version":1,"host_pid":host_pid,"target":target,"inspect":inspect}),
    )?;
    connection.write_all(
        &u32::try_from(bytes.len())
            .map_err(|_| invalid("oversize install request"))?
            .to_be_bytes(),
    )?;
    connection.write_all(&bytes)?;
    let mut length = [0; 4];
    connection.read_exact(&mut length)?;
    let mut result = vec![0; u32::from_be_bytes(length) as usize];
    connection.read_exact(&mut result)?;
    Ok(serde_json::from_slice(&result)?)
}

fn candidate(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    fs::write(path, bytes)?;
    fs::set_permissions(path, Permissions::from_mode(0o700))
}

fn no_diagnostic(reply: &Value) -> bool {
    reply["diagnostic"] == ""
}

fn scoped_pass(condition: bool, description: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(invalid(description))
    }
}

fn replacement(trial: &Trial<'_>, worker: &Process, image: &Path, index: usize) -> Result<()> {
    let receipt = trial.receipt();
    let inode = receipt.metadata()?.ino();
    let control = receipt.with_file_name("install.sock");
    let old = children(worker.id())?;
    let [old_child] = old.as_slice() else {
        return Err(invalid("expected one managed child"));
    };
    let temporary = trial.root.join("replacement");
    candidate(&temporary, "#!/bin/sh\nexit 42\n")?;
    fs::rename(&temporary, image)?;
    let rejected = install(&control, worker.id(), &file_digest(image)?.1, false)?;
    scoped_pass(
        rejected == "child_unavailable" && children(worker.id())? == old,
        "failed candidate replaced the old child",
    )?;
    scoped_pass(
        no_diagnostic(&hook(
            trial.binary,
            &trial.env,
            "fixture-old-still-serving",
        )?),
        "old child did not receive hook",
    )?;
    let mut bytes = fs::read(trial.binary)?;
    bytes.extend_from_slice(b"isolated fixture\n");
    candidate(&temporary, &bytes)?;
    fs::rename(&temporary, image)?;
    let digest = file_digest(image)?.1;
    let started = Instant::now();
    trial.provider.state.0.lock().unwrap().pause_unless = Some([worker.id(), *old_child]);
    let pid = worker.id();
    let (activation, replies, durable) = thread::scope(|scope| -> Result<_> {
        let update = scope.spawn(|| install(&control, pid, &digest, false));
        let check = (|| -> Result<_> {
            poll("candidate paused", 8, || {
                Ok(trial.provider.state.0.lock().unwrap().paused.then_some(()))
            })?;
            let paused = Instant::now();
            scoped_pass(
                !children(pid)?.contains(old_child)
                    && install(&control, pid, "", true)?["delivery_ready"] == false,
                "candidate was advertised before readiness",
            )?;
            let mut replies = Vec::new();
            let mut durable = 0;
            for attempt in 0..3 {
                let marker = format!("fixture-replace-{attempt}");
                let reply = hook(trial.binary, &trial.env, &marker)?;
                scoped_pass(no_diagnostic(&reply), "hook failed during activation")?;
                replies.push(reply);
                durable += saved(trial.data(), &[".receipt"], &marker)?;
            }
            scoped_pass(
                durable == 3,
                "activation did not preserve exactly three durable hooks",
            )?;
            thread::sleep(Duration::from_millis(1500).saturating_sub(paused.elapsed()));
            Ok((replies, durable))
        })();
        trial.provider.release();
        let activation = update
            .join()
            .map_err(|_| invalid("activation trial panicked"))??;
        let (replies, durable) = check?;
        Ok((activation, replies, durable))
    })?;
    scoped_pass(
        receipt.metadata()?.ino() == inode
            && children(worker.id())?.as_slice().len() == 1
            && children(worker.id())?[0] != *old_child,
        "activation changed receipt inode or retained old child",
    )?;
    println!(
        "{}",
        json!({"sample":index,"mode":"managed","activation":activation,
        "activation_ms_including_hook_samples":elapsed_ms(started,1),"during_hooks":replies,"durable_in_gap":durable,
        "failed_candidate":rejected,"old_child_stayed":true})
    );
    Ok(())
}

fn linux_case(binary: &Path, mode: &str, index: usize) -> Result<()> {
    let directory = scratch("/tmp", "azwp-")?;
    let database = scratch("/dev/shm", "azwp-")?;
    let root = directory.path();
    let trial = Trial::new(root, database.path(), binary, "C.UTF-8")?;
    let image = root.join("azami");
    symlink(binary, &image)?;
    let managed = mode == "managed";
    let env = if managed {
        managed_definition(&trial.env, &image)?.0
    } else {
        trial.env.clone()
    };
    let mut server = trial.server()?;
    trial.ready()?;
    trial.enroll()?;
    let mut worker = trial.child(&image, &env)?;
    trial.worker_ready(&mut worker, 0, managed)?;
    thread::sleep(Duration::from_millis(400));
    let snapshots = trial.provider.state.0.lock().unwrap().snapshots;
    let mut selected = vec![worker.id()];
    selected.extend(children(worker.id())?);
    let memory = selected.into_iter().map(pss).collect::<Result<Vec<_>>>()?;
    println!(
        "{}",
        json!({"sample":index,"mode":mode,"pss_kib_by_role":memory,"before_hook":hook(binary,&trial.env,"fixture-before")?})
    );
    if managed {
        replacement(&trial, &worker, &image, index)?;
    } else {
        worker.stop();
        scoped_pass(
            !trial.receipt().exists(),
            "receipt socket remained after stop",
        )?;
        let started = Instant::now();
        let mut replies = Vec::new();
        for attempt in 0..3 {
            let reply = hook(binary, &trial.env, &format!("fixture-gap-{attempt}"))?;
            scoped_pass(
                reply["diagnostic"]
                    .as_str()
                    .is_some_and(|text| text.contains("socket not found")),
                "standalone hook unexpectedly reached a socket",
            )?;
            replies.push(reply);
        }
        let durable = saved(trial.data(), &[".receipt"], "fixture-gap-")?;
        scoped_pass(durable == 0, "standalone gap unexpectedly persisted a hook")?;
        let bad = root.join("broken");
        candidate(&bad, "#!/bin/sh\nexit 42\n")?;
        scoped_pass(
            trial.child(&bad, &env)?.wait(8)?.code() == Some(42),
            "candidate exit differed",
        )?;
        thread::sleep(Duration::from_millis(1500).saturating_sub(started.elapsed()));
        worker = trial.child(&image, &env)?;
        trial.worker_ready(&mut worker, snapshots, managed)?;
        println!(
            "{}",
            json!({"sample":index,"mode":mode,"during_hooks":replies,"durable_in_gap":durable,
            "fallback_snapshot_ms":elapsed_ms(started,1),"candidate_exit":42})
        );
    }
    let snapshots = trial.provider.disconnect();
    let started = Instant::now();
    trial.worker_ready(&mut worker, snapshots, managed)?;
    let elapsed = elapsed_ms(started, 1);
    println!(
        "{}",
        json!({"sample":index,"mode":mode,"provider_resnapshot_ms":elapsed,"after_hook":hook(binary,&trial.env,"fixture-after")?})
    );
    server.stop();
    let snapshots = trial.provider.state.0.lock().unwrap().snapshots;
    let _server = trial.server()?;
    trial.ready()?;
    let started = Instant::now();
    trial.worker_ready(&mut worker, snapshots, managed)?;
    println!(
        "{}",
        json!({"sample":index,"mode":mode,"snapshot_after_server_ready_ms":elapsed_ms(started,1)})
    );
    Ok(())
}

pub(super) fn single_process(binary: &str) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Err(invalid("the single-process trial requires Linux"));
    }
    let binary = Path::new(binary).canonicalize()?;
    for (index, mode) in ["managed", "standalone", "standalone", "managed"]
        .into_iter()
        .enumerate()
    {
        linux_case(&binary, mode, index + 1)?;
    }
    Ok(())
}

pub(super) fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) fn plist(content: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>{content}</dict></plist>
"#
    )
}

pub(super) fn xml_arguments(args: &[String]) -> String {
    args.iter()
        .map(|arg| format!("<string>{}</string>", xml_escape(arg)))
        .collect()
}

pub(super) struct LaunchAgent {
    domain: String,
    target: String,
    definition: PathBuf,
    registered: bool,
}

impl LaunchAgent {
    pub(super) fn new(label: &str, definition: PathBuf) -> Self {
        let domain = format!("gui/{}", rustix::process::getuid().as_raw());
        let target = format!("{domain}/{label}");
        Self {
            domain,
            target,
            definition,
            registered: false,
        }
    }

    pub(super) fn bootstrap(&mut self) -> Result<()> {
        output(
            Command::new("/bin/launchctl")
                .args(["bootstrap", &self.domain])
                .arg(&self.definition),
            18,
        )?;
        self.registered = true;
        Ok(())
    }

    pub(super) fn signal(&self) -> Result<()> {
        output(
            Command::new("/bin/launchctl").args(["kill", "SIGTERM", &self.target]),
            18,
        )?;
        Ok(())
    }

    pub(super) fn restart(&self) -> Result<()> {
        output(
            Command::new("/bin/launchctl").args(["kickstart", &self.target]),
            18,
        )?;
        Ok(())
    }

    pub(super) fn stop(&mut self) -> Result<()> {
        if self.registered {
            output(
                Command::new("/bin/launchctl").args(["bootout", &self.target]),
                18,
            )?;
            self.registered = false;
        }
        Ok(())
    }
}

impl Drop for LaunchAgent {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn mac_definition(env: &Environment, image: &Path) -> Result<(PathBuf, LaunchAgent)> {
    let home = Path::new(&env["HOME"]);
    let label = format!("org.azami.stage1.fixture.{}", random_hex::<4>()?);
    let state = home.join("Library/Application Support/azami").join(&label);
    private_dir(&state)?;
    for name in [
        "startup.log",
        "stdout.log",
        "stdout.log.1",
        "stderr.log",
        "stderr.log.1",
    ] {
        secure_write(&state.join(name), [])?;
    }
    let definition = home
        .join("Library/LaunchAgents")
        .join(format!("{label}.plist"));
    private_dir(definition.parent().unwrap())?;
    let args = xml_arguments(&arguments(env, image, &state));
    let home = xml_escape(&home.to_string_lossy());
    let stderr = xml_escape(&state.join("startup.log").to_string_lossy());
    let content = plist(&format!(
        r#"
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array>{args}</array>
<key>WorkingDirectory</key><string>{home}</string>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><false/>
<key>ExitTimeOut</key><integer>30</integer>
<key>Umask</key><integer>63</integer>
<key>StandardOutPath</key><string>/dev/null</string>
<key>StandardErrorPath</key><string>{stderr}</string>
"#
    ));
    secure_write(&definition, &content)?;
    secure_write(
        &state.join("ownership.json"),
        serde_json::to_vec(&json!({
            "schema":1,"label":label,"plan":plan(env,image),"plist_sha256":digest(content.as_bytes()),"worker_path":WORKER_PATH
        }))?,
    )?;
    Ok((state, LaunchAgent::new(&label, definition)))
}

pub(super) fn mac_footprint(pid: u32) -> Result<serde_json::Map<String, Value>> {
    let vm = output(
        Command::new("/usr/bin/vmmap").args(["-summary", &pid.to_string()]),
        5,
    )?;
    let fields = vm
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            if !matches!(key, "Physical footprint" | "Physical footprint (peak)") {
                return None;
            }
            Some((
                key.to_owned(),
                Value::String(value.split_whitespace().next()?.to_owned()),
            ))
        })
        .collect();
    Ok(fields)
}

struct StageWorker {
    state: PathBuf,
    env: Environment,
    launch: Option<LaunchAgent>,
    process: Option<Process>,
}

impl StageWorker {
    fn start(&mut self, trial: &Trial<'_>) -> Result<()> {
        if let Some(launch) = &mut self.launch {
            launch.bootstrap()?;
        } else {
            self.process = Some(trial.child(trial.binary, &self.env)?);
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        if let Some(launch) = &mut self.launch {
            launch.stop()?;
        }
        if let Some(mut child) = self.process.take() {
            child.stop();
        }
        Ok(())
    }

    fn ready(&self, trial: &Trial<'_>, old: Option<u32>) -> Result<u32> {
        poll("Worker running build and receipt socket", 22, || {
            let Ok(bytes) = fs::read(self.state.join("running-build.json")) else {
                return Ok(None);
            };
            let identity: Value = serde_json::from_slice(&bytes)?;
            let pid = identity["pid"]
                .as_u64()
                .and_then(|pid| u32::try_from(pid).ok())
                .ok_or_else(|| invalid("invalid running PID"))?;
            let snapshots = trial.provider.state.0.lock().unwrap().snapshots;
            Ok((snapshots != 0
                && Some(pid) != old
                && self.process.as_ref().is_none_or(|child| child.id() == pid)
                && is_socket(&trial.receipt()))
            .then_some(pid))
        })
    }
}

fn stage_case(image: &Path, baseline: bool, index: usize) -> Result<()> {
    let mac = cfg!(target_os = "macos");
    let directory = scratch("/tmp", "azs1-")?;
    let database = scratch(if mac { "/tmp" } else { "/dev/shm" }, "azs1-")?;
    let trial = Trial::new(directory.path(), database.path(), image, "C")?;
    let mut worker = if mac {
        let (state, launch) = mac_definition(&trial.env, image)?;
        StageWorker {
            state,
            env: trial.env.clone(),
            launch: Some(launch),
            process: None,
        }
    } else {
        let (env, state) = managed_definition(&trial.env, image)?;
        let saved = state.join("ownership.json");
        let mut manifest: Value = serde_json::from_slice(&fs::read(&saved)?)?;
        manifest["worker_path"] = if baseline {
            Value::Null
        } else {
            json!(WORKER_PATH)
        };
        secure_write(&saved, serde_json::to_vec(&manifest)?)?;
        StageWorker {
            state,
            env,
            launch: None,
            process: None,
        }
    };
    let mut server = trial.server()?;
    let result = (|| -> Result<()> {
        trial.ready()?;
        trial.enroll()?;
        worker.start(&trial)?;
        let pid = worker.ready(&trial, None)?;
        thread::sleep(Duration::from_millis(400));
        let descendants = if mac {
            let output = Command::new("/usr/bin/pgrep")
                .args(["-P", &pid.to_string()])
                .output()?;
            String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .map(|pid| {
                    pid.parse::<u32>()
                        .map_err(|_| invalid("invalid descendant PID"))
                })
                .collect::<Result<Vec<_>>>()?
        } else {
            children(pid)?
        };
        scoped_pass(
            descendants.len() == usize::from(baseline),
            "unexpected Worker descendant count",
        )?;
        let memory = if mac {
            let mut values = mac_footprint(pid)?;
            scoped_pass(
                values.contains_key("Physical footprint"),
                "missing macOS physical footprint",
            )?;
            let rss = output(
                Command::new("/bin/ps").args(["-o", "rss=", "-p", &pid.to_string()]),
                2,
            )?
            .trim()
            .parse::<u64>()
            .map_err(|_| invalid("invalid RSS"))?;
            values.insert("rss_kib".into(), json!(rss));
            values
        } else {
            json!({"pss_kib":std::iter::once(pid).chain(descendants.iter().copied()).map(pss).collect::<Result<Vec<_>>>()?}).as_object().unwrap().clone()
        };
        if !baseline {
            let path_ok = if mac {
                output(
                    Command::new("/bin/ps").args(["eww", "-p", &pid.to_string()]),
                    2,
                )?
                .contains(&format!(" PATH={WORKER_PATH}"))
            } else {
                fs::read(format!("/proc/{pid}/environ"))?
                    .split(|byte| *byte == 0)
                    .any(|entry| entry == format!("PATH={WORKER_PATH}").as_bytes())
            };
            scoped_pass(path_ok, "Worker PATH differed")?;
        }
        let mut nodes = Vec::new();
        node_path(trial.data(), &mut nodes)?;
        let [node] = nodes.as_slice() else {
            return Err(invalid("expected one stored node-id"));
        };
        let enrollment = fs::read(node)?;
        let mut evidence = 0;
        if !baseline {
            server.stop();
            let marker = "fixture-persisted";
            let suffixes = [".receipt", ".late-receipt"];
            scoped_pass(
                no_diagnostic(&hook(image, &trial.env, marker)?)
                    && saved(trial.data(), &suffixes, marker)? > 0,
                "offline receipt was not saved",
            )?;
            worker.stop()?;
            worker.start(&trial)?;
            worker.ready(&trial, Some(pid))?;
            evidence = saved(trial.data(), &suffixes, marker)?;
            scoped_pass(
                fs::read(node)? == enrollment && evidence == 1,
                "Worker restart changed enrollment or saved evidence",
            )?;
            server = trial.server()?;
            trial.ready()?;
        }
        let mut result = json!({"platform":if mac {"Darwin"} else {"Linux"},"trial":index,"baseline":baseline,
            "worker_processes":1+descendants.len(),"spool_evidence_after_restart":evidence});
        result.as_object_mut().unwrap().extend(memory);
        println!("{result}");
        Ok(())
    })();
    if result.is_err() {
        for path in [
            trial.root.join("server.log"),
            trial.root.join("worker.log"),
            worker.state.join("startup.log"),
            worker.state.join("stderr.log"),
        ] {
            if let Ok(contents) = fs::read(&path) {
                eprintln!(
                    "{}",
                    String::from_utf8_lossy(&contents[contents.len().saturating_sub(2500)..])
                );
            }
        }
    }
    let stopped = worker.stop();
    result.and(stopped)
}

pub(super) fn stage_one(new: &str, old: Option<&str>) -> Result<()> {
    let new = Path::new(new).canonicalize()?;
    if cfg!(target_os = "macos") {
        for index in 1..=2 {
            stage_case(&new, false, index)?;
        }
    } else {
        let old = Path::new(
            old.ok_or_else(|| invalid("the Linux stage-one trial needs the old binary"))?,
        )
        .canonicalize()?;
        for (index, (image, baseline)) in [(&old, true), (&new, false), (&new, false), (&old, true)]
            .into_iter()
            .enumerate()
        {
            stage_case(image, baseline, index + 1)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_provider_keeps_the_one_pane_fixture_and_subscriptions() {
        let root = scratch("/tmp", "azr61-").unwrap();
        let path = root.path().join("provider.sock");
        let provider = Provider::start(&path).unwrap();
        let call = |id, method| {
            let mut peer = UnixStream::connect(&path).unwrap();
            peer.set_read_timeout(Some(seconds(2))).unwrap();
            writeln!(peer, "{}", json!({"id":id,"method":method})).unwrap();
            let mut line = String::new();
            BufReader::new(&peer).read_line(&mut line).unwrap();
            (serde_json::from_str::<Value>(&line).unwrap(), peer)
        };
        assert_eq!(
            call(1, "session.snapshot").0,
            json!({"id":1,"result":{"type":"session_snapshot","snapshot":{"panes":[{
                "pane_id":"fixture:pane","terminal_id":"fixture-terminal","label":"Fixture","agent_status":"idle",
                "agent_session":{"agent":"codex","kind":"id","source":"herdr:codex","value":SESSION},
            }]}}})
        );
        let (reply, mut stream) = call(2, "events.subscribe");
        assert_eq!(
            reply,
            json!({"id":2,"result":{"type":"subscription_started"}})
        );
        poll("subscribed fixture", 2, || {
            Ok((provider.state.0.lock().unwrap().subscriptions.len() == 1).then_some(()))
        })
        .unwrap();
        assert_eq!(provider.disconnect(), 1);
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn stage_one_counts_one_spooled_receipt_across_reopen() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("data");
        private_dir(&path).unwrap();
        fs::write(path.join("node-id"), "enrolled fixture").unwrap();
        fs::write(path.join("pending.late-receipt"), "fixture-persisted").unwrap();
        fs::write(path.join("unrelated.receipt"), "other marker").unwrap();
        fs::write(path.join("journal"), "fixture-persisted").unwrap();
        let reopen = || {
            let mut nodes = Vec::new();
            node_path(&path, &mut nodes).unwrap();
            assert_eq!(nodes.len(), 1);
            (
                fs::read(&nodes[0]).unwrap(),
                saved(&path, &[".receipt", ".late-receipt"], "fixture-persisted").unwrap(),
            )
        };
        let (enrollment, evidence) = reopen();
        assert_eq!(evidence, 1);
        assert_eq!(reopen(), (enrollment, 1));
    }
}
