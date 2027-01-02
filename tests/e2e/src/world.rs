use std::{
    fs,
    future::Future,
    io,
    net::TcpListener,
    os::unix::fs::FileTypeExt as _,
    path::{Path, PathBuf},
    pin::Pin,
    process::Stdio,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair, KeyUsagePurpose};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    time::{Instant, timeout_at},
};

use crate::trace::Signal;

#[path = "../../support/pty.rs"]
mod pty;
mod restore;

pub mod departure;
pub mod formation;
pub(crate) mod rpc_fault;
mod seat_evidence;

use seat_evidence::{Proof, SeatHistory, observed_seats};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub type TerminalLauncher<'a> =
    dyn Fn(Command) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> + 'a;

pub(crate) enum LaunchTerminal<'a> {
    Reuse(Box<Terminal>),
    External(&'a TerminalLauncher<'a>),
}

pub struct Terminal {
    master: fs::File,
    slave: fs::File,
    owner: Option<TerminalOwner>,
    retained: Option<std::sync::Arc<RetainedTerminal>>,
}

struct RetainedTerminal {
    endpoint: PathBuf,
    _owner: Child,
}

struct TerminalOwner {
    child: Child,
    control: BufReader<UnixStream>,
}

impl TerminalOwner {
    async fn agent_status(&mut self) -> io::Result<Option<i32>> {
        let mut line = String::new();
        self.control.read_line(&mut line).await?;
        Ok(serde_json::from_str(&line)?)
    }
}

impl Terminal {
    pub(crate) fn duplicate(&self) -> io::Result<Self> {
        Ok(Self {
            master: self.master.try_clone()?,
            slave: self.slave.try_clone()?,
            owner: None,
            retained: self.retained.clone(),
        })
    }

    pub(crate) async fn close_retained(mut self) -> Result<()> {
        let retained = self
            .retained
            .take()
            .and_then(std::sync::Arc::into_inner)
            .ok_or_else(|| io::Error::other("the retained terminal still has another owner"))?;
        let mut owner = retained._owner;
        owner.kill().await?;
        Ok(())
    }

    pub(crate) fn request_agent_exit(&self) -> io::Result<()> {
        use std::io::Write as _;
        (&self.master).write_all(b"/exit\r")
    }

    pub(crate) fn tty(&self) -> io::Result<std::ffi::CString> {
        Ok(rustix::termios::ttyname(&self.slave, Vec::new())?)
    }

    pub(crate) fn open() -> io::Result<Self> {
        let (master, slave) = pty::open_pty()?;
        Ok(Self {
            master,
            slave,
            owner: None,
            retained: None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentMode {
    Substitute,
    Real,
}

impl AgentMode {
    pub fn selected() -> Result<Self> {
        match std::env::var("AZAMI_E2E_AGENTS").as_deref() {
            Ok("substitute") | Err(std::env::VarError::NotPresent) => Ok(Self::Substitute),
            Ok("real") => Ok(Self::Real),
            _ => Err(io::Error::other("AZAMI_E2E_AGENTS must be substitute or real").into()),
        }
    }
}

/// Scene time available to product checks. Only official fixture prompts can
/// add back time, and no operation can extend the wall-clock limit.
#[derive(Clone)]
pub struct SceneDeadline {
    budget: Arc<Mutex<SceneBudget>>,
    limit: Instant,
}

struct SceneBudget {
    deadline: Instant,
    last_prompt_end: Option<Instant>,
}

impl From<Instant> for SceneDeadline {
    fn from(at: Instant) -> Self {
        Self {
            budget: Arc::new(Mutex::new(SceneBudget {
                deadline: at,
                last_prompt_end: None,
            })),
            limit: at,
        }
    }
}

impl SceneDeadline {
    pub fn at(&self) -> Instant {
        self.budget.lock().unwrap().deadline
    }

    pub fn within(&self, duration: Duration) -> Instant {
        self.at().min(Instant::now() + duration)
    }

    pub(crate) fn limit(&self) -> Instant {
        self.limit
    }

    pub async fn official_fixture_prompt(
        &self,
        prompt: impl Future<Output = Result<()>>,
    ) -> Result<()> {
        let started = Instant::now();
        if started >= self.at() {
            return Err(
                io::Error::other("the scene deadline expired before the fixture prompt").into(),
            );
        }
        timeout_at(self.limit, prompt).await??;
        self.credit_prompt_time(started, Instant::now());
        Ok(())
    }

    fn credit_prompt_time(&self, started: Instant, ended: Instant) {
        // Concurrent prompts must not both claim time in the same interval.
        let mut budget = self.budget.lock().unwrap();
        let previous = budget.last_prompt_end.unwrap_or(started);
        let elapsed = ended.saturating_duration_since(started.max(previous));
        budget.last_prompt_end = Some(ended.max(previous));
        budget.deadline = (budget.deadline + elapsed).min(self.limit);
    }
}

#[cfg(test)]
#[test]
fn fixture_prompts_only_credit_their_elapsed_time_up_to_the_scene_limit() {
    let started = Instant::now();
    let after = |seconds| started + Duration::from_secs(seconds);
    let deadline = SceneDeadline {
        limit: after(240),
        ..after(120).into()
    };
    let observer = deadline.clone();
    assert_eq!(observer.at(), after(120));
    deadline.credit_prompt_time(after(20), after(30));
    assert_eq!(observer.at(), after(130));
    deadline.credit_prompt_time(after(25), after(40));
    assert_eq!(observer.at(), after(140));
    deadline.credit_prompt_time(after(50), after(170));
    assert_eq!(observer.at(), after(240));
}

/// Owns a disposable enrolled Server. The caller chooses when to start the Worker.
pub struct World {
    server: Option<Child>,
    worker: Option<Child>,
    connected: std::sync::Arc<tokio::sync::Notify>,
    binary: PathBuf,
    pub peer: PathBuf,
    pub deadline: SceneDeadline,
    origin: String,
    agents: AgentMode,
    fixture_server: Option<crate::providers::agy::Server>,
    pub(crate) member_launcher: Option<Box<crate::providers::MemberLauncher>>,
    postgres: Option<Child>,
    root: std::sync::Arc<tempfile::TempDir>,
    codex_root: std::cell::OnceCell<tempfile::TempDir>,
    seat_history: Rc<SeatHistory>,
    rpc_relay: Option<rpc_fault::Relay>,
}

impl World {
    pub async fn start(binary: &Path, peer: &Path) -> Result<Self> {
        if AgentMode::selected()? != AgentMode::Substitute {
            return Err(
                io::Error::other("this scenario has no registered real agent launcher").into(),
            );
        }
        Self::start_isolated(binary, peer, AgentMode::Substitute, false).await
    }

    pub async fn start_real(binary: &Path, peer: &Path) -> Result<Self> {
        if std::env::var_os("AZAMI_E2E_AGENTS").is_some()
            && AgentMode::selected()? != AgentMode::Real
        {
            return Err(io::Error::other("real agents were not selected").into());
        }
        Self::start_isolated(binary, peer, AgentMode::Real, false).await
    }

    pub async fn start_with_rpc_faults(
        binary: &Path,
        peer: &Path,
        agents: AgentMode,
    ) -> Result<Self> {
        Self::start_isolated(binary, peer, agents, true).await
    }

    pub(crate) fn rpc_relay(&self) -> Result<&rpc_fault::Relay> {
        self.rpc_relay
            .as_ref()
            .ok_or_else(|| io::Error::other("RPC fault relay not started").into())
    }

    async fn start_isolated(
        binary: &Path,
        peer: &Path,
        agents: AgentMode,
        faults: bool,
    ) -> Result<Self> {
        let root = node_root()?;
        let path = root.path().canonicalize()?;
        let started = Instant::now();
        let deadline = match agents {
            AgentMode::Substitute => (started + crate::counts::SUBSTITUTE_SCENE_TIMEOUT).into(),
            AgentMode::Real => SceneDeadline {
                limit: started + crate::counts::REAL_SCENE_LIMIT,
                ..(started + crate::counts::REAL_SCENE_TIMEOUT).into()
            },
        };
        let binary = stage(binary, path.join("bin/azami"))?;
        let peer = stage(peer, path.join("bin/peer"))?;
        let fixture_server = if agents == AgentMode::Substitute {
            crate::providers::stage_substitutes(&path, &peer).await?
        } else {
            None
        };
        let api = TcpListener::bind("127.0.0.1:0")?;
        let health = TcpListener::bind("127.0.0.1:0")?;
        let port = api.local_addr()?.port();
        let server_origin = format!("https://localhost:{port}");
        let bootstrap = uuid::Uuid::new_v4().simple().to_string().repeat(2);
        install_tls(&path)?;
        let rpc_relay = if faults {
            Some(rpc_fault::Relay::start(&path, &server_origin).await?)
        } else {
            None
        };
        let origin = rpc_relay
            .as_ref()
            .map_or(server_origin, |relay| relay.origin.clone());
        let (database, postgres) = match std::env::var("AZAMI_E2E_LEDGER").as_deref() {
            Ok("postgres") => {
                let (database, child) = start_postgres(&path, deadline.at()).await?;
                (database, Some(child))
            }
            Ok("sqlite") | Err(std::env::VarError::NotPresent) => {
                ("sqlite://ledger.db?mode=rwc".into(), None)
            }
            _ => {
                return Err(io::Error::other("AZAMI_E2E_LEDGER must be sqlite or postgres").into());
            }
        };
        fs::write(
            path.join("server.toml"),
            format!(
                "listen = \"127.0.0.1:{port}\"\nhealth_port = {}\ndatabase_url = {database:?}\n             tls_cert = \"cert.pem\"\ntls_key = \"key.pem\"\n             [enrollment_admin]\nruntime_directory = {:?}\nhttps_origin = {origin:?}\nbootstrap_sha256 = {bootstrap:?}\n",
                health.local_addr()?.port(),
                path.join("admin"),
            ),
        )?;
        drop((api, health));
        let connected = std::sync::Arc::new(tokio::sync::Notify::new());
        let server = start_server(
            &path,
            &origin,
            &binary,
            deadline.at(),
            connected.clone(),
            "server.log",
        )
        .await?;
        let world = Self {
            server: Some(server),
            worker: None,
            connected,
            binary,
            peer,
            deadline,
            origin,
            agents,
            fixture_server,
            member_launcher: None,
            postgres,
            root: root.into(),
            codex_root: std::cell::OnceCell::new(),
            seat_history: Rc::default(),
            rpc_relay,
        };
        if agents == AgentMode::Real {
            crate::providers::stage_real(&world)?;
        }
        world.enroll(&world).await?;
        Ok(world)
    }

    /// Enroll a separate Node against this World's Server.
    pub async fn join_node(&self) -> Result<Option<Self>> {
        let root = node_root()?;
        let path = root.path();
        fs::copy(self.root().join("ca.pem"), path.join("ca.pem"))?;
        let binary = stage(&self.binary, path.join("bin/azami"))?;
        let peer = stage(&self.peer, path.join("bin/peer"))?;
        let fixture_server = if self.agents == AgentMode::Substitute {
            crate::providers::stage_substitutes(path, &peer).await?
        } else {
            None
        };
        let mut node = Self {
            server: None,
            worker: None,
            connected: self.connected.clone(),
            binary,
            peer,
            deadline: self.deadline.clone(),
            origin: self.origin.clone(),
            agents: self.agents,
            fixture_server,
            member_launcher: None,
            postgres: None,
            root: root.into(),
            codex_root: std::cell::OnceCell::new(),
            seat_history: Rc::default(),
            rpc_relay: None,
        };
        if node.agents == AgentMode::Real {
            crate::providers::stage_real(&node)?;
        }
        node.enroll(self).await?;
        node.start_worker().await?;
        Ok(Some(node))
    }

    pub(crate) fn reopen_unavailable_reason(&self) -> Option<&'static str> {
        (self.agents == AgentMode::Real)
            .then_some("the real launcher cannot reuse the original terminal")
    }

    pub fn with_member_launcher(mut self, launcher: Box<crate::providers::MemberLauncher>) -> Self {
        self.member_launcher = Some(launcher);
        self
    }

    pub fn api_address(&self) -> Result<std::net::SocketAddr> {
        let (_, port) = self
            .origin
            .rsplit_once(':')
            .ok_or_else(|| io::Error::other("missing fixture port"))?;
        Ok(([127, 0, 0, 1], port.parse()?).into())
    }

    pub fn command_in_sandbox(&self, program: &Path, profile: &Path) -> Result<Command> {
        command_in_profile(self.root(), &self.origin, program, profile)
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn agents(&self) -> AgentMode {
        self.agents
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }

    pub fn root(&self) -> &Path {
        self.root.path()
    }

    pub(crate) fn codex_root(&self) -> io::Result<&Path> {
        if let Some(directory) = self.codex_root.get() {
            return Ok(directory.path());
        }
        let directory = crate::providers::reserve_codex_root(self.root(), self.origin())?;
        Ok(self.codex_root.get_or_init(|| directory).path())
    }

    /// Keep the isolated directory alive while an external terminal host shuts down.
    pub fn root_lease(&self) -> std::sync::Arc<tempfile::TempDir> {
        self.root.clone()
    }

    pub fn cli(&self) -> Result<Command> {
        let mut command = self.command(&self.binary)?;
        command.args(["--lang", "en"]);
        Ok(command)
    }

    pub fn command(&self, program: &Path) -> Result<Command> {
        command(self.root(), &self.origin, program)
    }

    pub fn terminal(&self, program: &Path) -> Result<(Command, fs::File)> {
        self.terminal_with_profile(program, &self.root().join("sandbox.sb"))
    }

    pub fn terminal_with_profile(
        &self,
        program: &Path,
        profile: &Path,
    ) -> Result<(Command, fs::File)> {
        self.terminal_on_profile(program, profile, &Terminal::open()?)
    }

    pub(crate) fn terminal_on_profile(
        &self,
        program: &Path,
        profile: &Path,
        terminal: &Terminal,
    ) -> Result<(Command, fs::File)> {
        let command = self.terminal_command(program, profile, terminal)?;
        Ok((command, terminal.master.try_clone()?))
    }

    pub(crate) async fn retained_terminal(&self, name: &str) -> Result<Terminal> {
        let mut terminal = Terminal::open()?;
        let endpoint = self.root().join(format!("{name}.terminal.sock"));
        let mut ready = Console::new(terminal.master.try_clone()?)?;
        let mut command = Command::new(&self.peer);
        command
            .arg("terminal")
            .arg(&self.peer)
            .arg("retained-terminal")
            .arg(&endpoint)
            .stdin(terminal.slave.try_clone()?)
            .stdout(terminal.slave.try_clone()?)
            .stderr(terminal.slave.try_clone()?)
            .env_clear()
            .kill_on_drop(true);
        let mut owner = command.spawn()?;
        tokio::select! {
            result = ready.until("retained terminal ready", self.deadline.at()) => result?,
            status = owner.wait() => return Err(io::Error::other(format!("terminal owner exited: {}", status?)).into()),
        }
        terminal.retained = Some(std::sync::Arc::new(RetainedTerminal {
            endpoint,
            _owner: owner,
        }));
        Ok(terminal)
    }

    pub(crate) fn retained_launch(
        &self,
        terminal: &Terminal,
        original: Command,
        runtime: &Path,
    ) -> Result<Command> {
        let Some(retained) = &terminal.retained else {
            return Ok(original);
        };
        let command = original.as_std();
        let args = command.get_args().collect::<Vec<_>>();
        let prefix = args
            .iter()
            .position(|arg| *arg == "terminal")
            .ok_or_else(|| io::Error::other("missing ordinary terminal launcher"))?;
        let to_string = |s: &std::ffi::OsStr| {
            s.to_str()
                .map(str::to_owned)
                .ok_or_else(|| io::Error::other("non-UTF-8 terminal launch argument"))
        };
        let (program, before, after) = if prefix == 0 {
            (args[1], &args[..0], &args[2..])
        } else {
            (
                command.get_program(),
                &args[..prefix - 1],
                &args[prefix + 1..],
            )
        };
        let arguments = before
            .iter()
            .chain(after)
            .map(|s| to_string(s))
            .collect::<io::Result<Vec<_>>>()?;
        let environment = command
            .get_envs()
            .filter_map(|(key, value)| value.map(|value| (key, value)))
            .map(|(key, value)| Ok((to_string(key)?, to_string(value)?)))
            .collect::<io::Result<Vec<_>>>()?;
        let launch = serde_json::json!({
            "program": to_string(program)?,
            "args": arguments,
            "env": environment,
            "cwd": command.get_current_dir(),
            "pid_file": runtime.join("terminal-agent.pid"),
        });
        let request = runtime.join("terminal-request.json");
        fs::write(&request, serde_json::to_vec(&launch)?)?;
        let mut client = Command::new(&self.peer);
        client
            .arg("retained-terminal-client")
            .arg(&retained.endpoint)
            .arg(request)
            .env_clear()
            .kill_on_drop(true);
        Ok(client)
    }

    fn terminal_command(
        &self,
        program: &Path,
        profile: &Path,
        terminal: &Terminal,
    ) -> Result<Command> {
        let mut command = command_in_profile(self.root(), &self.origin, &self.peer, profile)?;
        command
            .arg("terminal")
            .arg(program)
            .stdin(terminal.slave.try_clone()?)
            .stdout(terminal.slave.try_clone()?)
            .stderr(terminal.slave.try_clone()?);
        Ok(command)
    }

    async fn start_terminal_owner(
        &self,
        terminal: &Terminal,
        directory: &Path,
    ) -> Result<TerminalOwner> {
        let control = directory.join("terminal.sock");
        let listener = UnixListener::bind(&control)?;
        let mut command =
            self.terminal_command(&self.peer, &self.root().join("sandbox.sb"), terminal)?;
        let mut child = command
            .args(["terminal-owner"])
            .arg(&control)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()?;
        let control = timeout_at(self.deadline.at(), async {
            tokio::select! {
                accepted = listener.accept() => accepted.map(|(stream, _)| stream),
                status = child.wait() => Err(io::Error::other(format!("terminal owner exited: {}", status?))),
            }
        }).await??;
        Ok(TerminalOwner {
            child,
            control: BufReader::new(control),
        })
    }

    pub async fn start_worker(&mut self) -> Result<()> {
        let command = self.cli()?;
        self.start_worker_with(command).await
    }

    pub async fn start_worker_with(&mut self, command: Command) -> Result<()> {
        self.spawn_worker(command)?;
        self.wait_for_worker().await
    }

    pub async fn start_worker_recording(&mut self, path: &Path) -> Result<()> {
        self.spawn_worker_with_stderr(self.cli()?, fs::File::create_new(path)?.into())?;
        self.wait_for_worker().await
    }

    pub(crate) fn spawn_managed_worker(&mut self, launcher: &Path) -> Result<()> {
        if self.worker.is_some() {
            return Err(io::Error::other("Worker is already running").into());
        }
        let launcher = stage(launcher, self.root().join("bin/managed-worker-fixture"))?;
        let process = self
            .managed_worker_command(&launcher)?
            .stdout(fs::File::create_new(
                self.root().join("managed-worker.log"),
            )?)
            .stderr(Stdio::inherit())
            .spawn()?;
        self.worker = Some(process);
        Ok(())
    }

    pub(crate) async fn managed_worker_status(&self) -> Result<Value> {
        let pid = self
            .worker
            .as_ref()
            .and_then(Child::id)
            .ok_or_else(|| io::Error::other("managed fixture host is not running"))?;
        let output = timeout_at(
            self.deadline.at(),
            self.managed_worker_command(&self.root().join("bin/managed-worker-fixture"))?
                .env("AZAMI_E2E_MANAGED_INSPECT", pid.to_string())
                .output(),
        )
        .await??;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let line = stdout
            .lines()
            .find_map(|line| line.strip_prefix("E2E_MANAGED_STATUS "))
            .filter(|_| output.status.success())
            .ok_or_else(|| io::Error::other(format!("managed fixture status failed: {stdout}")))?;
        Ok(serde_json::from_str(line)?)
    }

    pub(crate) async fn wait_for_managed_worker_exit(
        &mut self,
    ) -> Result<std::process::ExitStatus> {
        Ok(self
            .worker
            .as_mut()
            .ok_or_else(|| io::Error::other("managed fixture host was not started"))?
            .wait()
            .await?)
    }

    fn managed_worker_command(&self, launcher: &Path) -> Result<Command> {
        let mut command = self.command(launcher)?;
        command
            .args([
                "--exact",
                "managed_e2e::managed_worker_e2e_process",
                "--ignored",
                "--nocapture",
            ])
            .env("AZAMI_E2E_MANAGED_ROOT", self.root());
        Ok(command)
    }

    pub(crate) fn spawn_worker(&mut self, command: Command) -> Result<()> {
        self.spawn_worker_with_stderr(command, Stdio::inherit())
    }

    fn spawn_worker_with_stderr(&mut self, mut command: Command, stderr: Stdio) -> Result<()> {
        if self.worker.is_some() {
            return Err(io::Error::other("Worker is already running").into());
        }
        let worker = command
            .args(["worker", "start", "--json"])
            .stderr(stderr)
            .stdout(Stdio::null())
            .spawn()?;
        self.worker = Some(worker);
        Ok(())
    }

    pub(crate) async fn wait_for_worker(&mut self) -> Result<()> {
        let connection = Signal::begin("Worker connection");
        let worker = self
            .worker
            .as_mut()
            .ok_or_else(|| io::Error::other("Worker has not started"))?;
        timeout_at(self.deadline.at(), async {
            tokio::select! {
                () = self.connected.notified() => Ok(()),
                status = worker.wait() => Err(io::Error::other(format!("Worker exited: {}", status?))),
            }
        }).await.map_err(|_| io::Error::other("Server did not report a Worker connection"))??;
        connection.seen("Server reported the Worker connection");
        Ok(())
    }

    pub async fn stop_worker(&mut self) -> Result<()> {
        if let Some(mut worker) = self.worker.take() {
            worker.kill().await?;
            self.seat_history.restarted();
        }
        Ok(())
    }

    pub async fn restart_worker(&mut self, command: Command) -> Result<()> {
        let signal = Signal::begin("Worker restart");
        self.stop_worker().await?;
        self.start_worker_with(command).await?;
        signal.seen("replacement connected");
        Ok(())
    }

    pub(crate) async fn stop_worker_for_restart(&mut self) -> Result<()> {
        let worker = self
            .worker
            .as_mut()
            .ok_or_else(|| io::Error::other("Worker has not started"))?;
        stop_process(worker, self.deadline.at(), "Worker").await?;
        self.seat_history.restarted();
        self.worker.take();
        Ok(())
    }

    pub(crate) async fn stop_shared_agent_server(&mut self) -> Result<()> {
        let server = self
            .fixture_server
            .as_mut()
            .ok_or_else(|| io::Error::other("No shared agent fixture server"))?;
        server.stop_daemon().await?;
        Ok(())
    }

    pub(crate) async fn start_shared_agent_server(&mut self) -> Result<()> {
        let server = self
            .fixture_server
            .as_mut()
            .ok_or_else(|| io::Error::other("No shared agent fixture server"))?;
        server.start_daemon().await?;
        Ok(())
    }

    pub async fn stop_server(&mut self) -> Result<()> {
        let server = self
            .server
            .as_mut()
            .ok_or_else(|| io::Error::other("this Node does not own the Server"))?;
        if server.id().is_some() {
            stop_process(server, self.deadline.at(), "Server").await?;
            self.seat_history.restarted();
        }
        Ok(())
    }

    pub async fn restart_server(&mut self) -> Result<()> {
        self.stop_server().await?;
        self.start_server().await
    }

    pub async fn start_server(&mut self) -> Result<()> {
        let signal = Signal::begin("Server start");
        let server = self
            .server
            .as_mut()
            .ok_or_else(|| io::Error::other("this Node does not own the Server"))?;
        self.connected = std::sync::Arc::new(tokio::sync::Notify::new());
        *server = start_server(
            self.root.path(),
            &self.origin,
            &self.binary,
            self.deadline.at(),
            self.connected.clone(),
            "server-restart.log",
        )
        .await?;
        if self.worker.is_some() {
            self.wait_for_worker().await?;
            signal.seen("Worker reconnected");
        } else {
            signal.seen("Server ready");
        }
        Ok(())
    }

    pub(crate) fn replace_staged_binary(&self, next: &Path) -> Result<()> {
        let staged = stage(next, self.binary.with_file_name("azami-next"))?;
        fs::rename(staged, &self.binary)?;
        Ok(())
    }

    pub async fn finish(mut self) -> Result<()> {
        self.stop_worker().await?;
        if let Some(fixture) = &mut self.fixture_server {
            fixture.stop_daemon().await?;
        }
        if let Some(server) = &mut self.server
            && server.id().is_some()
        {
            server.kill().await?;
        }
        if let Some(postgres) = &mut self.postgres {
            if let Some(pid) = postgres
                .id()
                .and_then(|id| i32::try_from(id).ok())
                .and_then(rustix::process::Pid::from_raw)
            {
                rustix::process::kill_process(pid, rustix::process::Signal::INT)?;
            }
            timeout_at(self.deadline.at(), postgres.wait()).await??;
        }
        Ok(())
    }

    async fn enroll(&self, server: &Self) -> Result<()> {
        let (mut requester, master) = self.terminal(&self.binary)?;
        let mut request = requester
            .args(["--lang", "en", "node", "add", &self.origin, "--executable"])
            .arg(self.root().join("unavailable-worker"))
            .spawn()?;
        drop(requester);
        let mut request_terminal = Console::new(master)?;
        request_terminal
            .until("Waiting for approval.", self.deadline.at())
            .await?;
        let line = |prefix: &str| {
            request_terminal
                .output
                .lines()
                .find_map(|line| line.trim().strip_prefix(prefix))
                .map(str::trim)
                .map(str::to_owned)
                .ok_or_else(|| io::Error::other(format!("Enrollment did not print {prefix}")))
        };
        let code = line("Approval code ")?;

        let (mut approver, master) = server.terminal(&server.binary)?;
        let mut approve = approver
            .args([
                "--lang",
                "en",
                "server",
                "node",
                "add",
                "--config",
                "server.toml",
            ])
            .spawn()?;
        drop(approver);
        let mut approval = Console::new(master)?;
        approval.until("Approval code:", self.deadline.at()).await?;
        approval.send(&code)?;
        approval
            .until("Any other input exits:", self.deadline.at())
            .await?;
        approval.send("y")?;
        approval.until("Approved.", self.deadline.at()).await?;
        request_terminal
            .until("Registration is ready", self.deadline.at())
            .await?;
        // The deliberately absent installed Worker leaves the enrolled Node
        // available for a disposable foreground Worker.
        request_terminal
            .until_any(
                &[
                    "service_executable_unavailable",
                    "service_manager_unavailable",
                    "service_definition_conflict",
                ],
                self.deadline.at(),
            )
            .await?;
        timeout_at(self.deadline.at(), async {
            let approved = approve.wait().await?;
            let registered = request.wait().await?;
            if approved.success() && registered.code() == Some(5) {
                Ok(())
            } else {
                Err(io::Error::other(format!(
                    "Unexpected enrollment exits: approval {approved}, registration {registered}"
                )))
            }
        })
        .await??;
        Ok(())
    }

    pub(crate) async fn member_in_terminal(
        &self,
        name: &str,
        executable: &Path,
        args: &[&str],
        env: &[(&str, &str)],
        target: Option<LaunchTerminal<'_>>,
    ) -> Result<Member> {
        let (mut terminal, launcher) = match target {
            Some(LaunchTerminal::Reuse(terminal)) => (Some(*terminal), None),
            Some(LaunchTerminal::External(launcher)) => (None, Some(launcher)),
            None => (Some(Terminal::open()?), None),
        };
        let directory = self.root().join(name);
        fs::create_dir(&directory)?;
        let control = directory.join("cli.sock");
        let input = UnixListener::bind(directory.join("input.sock"))?;
        let transcript = directory.join("conversation.jsonl");
        let readiness = UnixListener::bind(&control)?;
        let mut environment = env
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect::<Vec<(String, String)>>();
        for (key, path) in [
            ("AZAMI_E2E_CONTROL", control),
            ("AZAMI_E2E_BINARY", self.binary.clone()),
            ("AZAMI_E2E_TRANSCRIPT", transcript.clone()),
            (
                "AZAMI_E2E_TERMINAL_TRANSCRIPT",
                directory.join("terminal-input"),
            ),
            ("AZAMI_E2E_INPUT_EVENT", directory.join("input.sock")),
            (
                "AZAMI_E2E_PROVIDER_SOCKET",
                directory.join("provider-socket"),
            ),
        ] {
            environment.push((
                key.into(),
                path.into_os_string()
                    .into_string()
                    .map_err(|_| io::Error::other("non-UTF-8 fixture path"))?,
            ));
        }
        for fault in ["AZAMI_E2E_DROP_INPUT", "AZAMI_E2E_DUPLICATE_INPUT"] {
            if let Ok(target) = std::env::var(fault) {
                let (window, body) = target.split_once(':').unwrap_or((&target, "1"));
                if window == name {
                    environment.push((fault.into(), body.into()));
                }
            }
        }
        if let Ok(route) = std::env::var("AZAMI_E2E_MISROUTE_INPUT") {
            let (from, to) = route
                .split_once(':')
                .filter(|(_, to)| {
                    matches!(
                        std::path::Path::new(to)
                            .components()
                            .collect::<Vec<_>>()
                            .as_slice(),
                        [std::path::Component::Normal(_)]
                    )
                })
                .ok_or_else(|| {
                    io::Error::other("Use AZAMI_E2E_MISROUTE_INPUT=SOURCE:DESTINATION")
                })?;
            if from == name {
                let destination = self.root().join(to);
                let destination = destination
                    .to_str()
                    .ok_or_else(|| io::Error::other("non-UTF-8 fixture path"))?;
                environment.push(("AZAMI_E2E_MISROUTE_INPUT".into(), destination.into()));
            }
        }
        let stderr = directory.join("stderr.log");
        let control = Signal::begin("fixture terminal CLI connection");
        let stream = timeout_at(self.deadline.at(), async {
            if let Some(launcher) = launcher {
                let mut command = self.command(executable).map_err(io::Error::other)?;
                command.args(args).envs(environment);
                launcher(command).await.map_err(|error| {
                    control.tool_failed("the fixture terminal launcher rejected the agent command");
                    io::Error::other(error)
                })?;
                return Ok(readiness.accept().await?.0);
            }
            let terminal = terminal
                .as_mut()
                .expect("an ordinary terminal has an owner");
            if terminal.owner.is_none() {
                terminal.owner = Some(
                    self.start_terminal_owner(terminal, &directory)
                        .await
                        .map_err(io::Error::other)?,
                );
            }
            let owner = terminal.owner.as_mut().expect("started terminal owner");
            let launch = json!({
                "program": executable, "args": args, "env": environment,
                "stdout": directory.join("stdout.log"), "stderr": stderr,
            });
            owner
                .control
                .get_mut()
                .write_all(format!("{launch}\n").as_bytes())
                .await?;
            tokio::select! {
                result = readiness.accept() => result.map(|(stream, _)| stream),
                status = owner.agent_status() => {
                    let stderr = fs::read_to_string(stderr).unwrap_or_default();
                    Err(io::Error::other(format!(
                        "{name} exited before opening its CLI: {:?}: {}", status?, stderr.trim()
                    )))
                },
            }
        })
        .await
        .map_err(|_| io::Error::other(format!("{name} did not open its CLI")))??;
        control.seen("terminal control connected");
        let pid = stream
            .peer_cred()?
            .pid()
            .and_then(|pid| u32::try_from(pid).ok())
            .ok_or_else(|| io::Error::other("terminal peer PID is unavailable"))?;
        Ok(Member {
            provider: None,
            session_id: None,
            pid,
            window: MemberWindow::Substitute(SubstituteWindow {
                directory,
                terminal,
                cli: BufReader::new(stream),
                input,
                transcript,
            }),
            deadline: self.deadline.clone(),
            seat_history: self.seat_history.clone(),
        })
    }
}

async fn stop_process(child: &mut Child, deadline: Instant, label: &str) -> Result<()> {
    let pid = child
        .id()
        .and_then(|pid| i32::try_from(pid).ok())
        .and_then(rustix::process::Pid::from_raw)
        .ok_or_else(|| io::Error::other(format!("{label} is already stopped")))?;
    rustix::process::kill_process(pid, rustix::process::Signal::TERM)?;
    let status = timeout_at(deadline, child.wait())
        .await
        .map_err(|_| io::Error::other(format!("{label} did not stop after SIGTERM")))??;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{label} stopped with {status}")).into())
    }
}

fn node_root() -> Result<tempfile::TempDir> {
    #[cfg(target_os = "linux")]
    let parent = PathBuf::from(
        std::env::var_os("HOME").ok_or_else(|| io::Error::other("E2E requires a user home"))?,
    );
    #[cfg(not(target_os = "linux"))]
    let parent = Path::new("/tmp");
    // Linux Node enrollment checks the ancestors of XDG_CONFIG_HOME.
    let root = tempfile::Builder::new().prefix("aze-").tempdir_in(parent)?;
    let path = root.path().canonicalize()?;
    for name in ["home", "config", "data", "runtime", "admin", "bin"] {
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new().mode(0o700).create(path.join(name))?;
    }
    #[cfg(target_os = "macos")]
    fs::write(
        path.join("sandbox.sb"),
        format!(
            r#"(version 1)
(allow default)
(deny network-outbound (remote ip))
(allow network-outbound (remote ip "localhost:*"))
(deny process-exec (literal "/bin/launchctl"))
(deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.securityd.xpc") (global-name "com.apple.SecurityServer"))
(deny file-write* (subpath {}))
"#,
            json!(std::env::var("HOME")?),
        ),
    )?;
    Ok(root)
}

fn stage(source: &Path, destination: PathBuf) -> io::Result<PathBuf> {
    fs::copy(source, &destination)?;
    Ok(destination)
}

async fn start_postgres(root: &Path, deadline: Instant) -> Result<(String, Child)> {
    let bindir = std::env::var_os("AZAMI_E2E_POSTGRES_BIN")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("runner did not resolve PostgreSQL 19"))?;
    let postgres = bindir.join("postgres");
    let data = root.join("pg-data");
    let socket = root.join("pg-socket");
    fs::create_dir(&socket)?;
    let password = root.join("pg-password");
    fs::write(&password, uuid::Uuid::new_v4().simple().to_string())?;
    let database_command = |program: &Path| {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", root.join("home"))
            .env("LANG", "C")
            .arg("-D")
            .arg(&data)
            .kill_on_drop(true);
        command
    };
    let init = timeout_at(
        deadline,
        database_command(&bindir.join("initdb"))
            .args(["-U", "postgres", "--auth=scram-sha-256"])
            .arg("--pwfile")
            .arg(&password)
            .args(["--no-locale", "-E", "UTF8"])
            .output(),
    )
    .await??;
    if !init.status.success() {
        return Err(io::Error::other(format!(
            "isolated initdb failed: {}",
            String::from_utf8_lossy(&init.stderr)
        ))
        .into());
    }
    let mut child = database_command(&postgres)
        .args(["-h", "", "-k"])
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    follow(
        &mut child,
        deadline,
        "database system is ready to accept connections",
        root.join("postgres.log"),
        std::sync::Arc::new(tokio::sync::Notify::new()),
    )
    .await?;
    require_postgres_password(&bindir.join("psql"), &socket, deadline).await?;
    Ok((postgres_url(root, "postgres")?, child))
}

/// The password stays in private files and the Server configuration, never in arguments or logs.
fn postgres_url(root: &Path, database: &str) -> io::Result<String> {
    Ok(format!(
        "postgresql://postgres:{}@localhost/{database}?host={}&sslmode=disable",
        fs::read_to_string(root.join("pg-password"))?,
        root.join("pg-socket").display()
    ))
}

/// Replacement and restore scenes must authenticate the way a deployed Ledger does.
async fn require_postgres_password(psql: &Path, socket: &Path, deadline: Instant) -> Result<()> {
    let mut command = Command::new(psql);
    command
        .env_clear()
        .env("LC_ALL", "C")
        .env("PGHOST", socket)
        .env("PGUSER", "postgres")
        .env("PGPASSFILE", socket.join("absent"))
        .args(["-X", "-w", "-d", "postgres", "-c", "SELECT 1"])
        .kill_on_drop(true);
    let output = timeout_at(deadline, command.output()).await??;
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    if output.status.success() || !diagnostic.contains("no password supplied") {
        return Err(io::Error::other(format!(
            "isolated PostgreSQL did not require a password: {diagnostic}"
        ))
        .into());
    }
    Ok(())
}

fn command(root: &Path, origin: &str, program: &Path) -> Result<Command> {
    command_in_profile(root, origin, program, &root.join("sandbox.sb"))
}

fn command_in_profile(
    root: &Path,
    origin: &str,
    program: &Path,
    _profile: &Path,
) -> Result<Command> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command.arg("-f").arg(_profile).arg(program);
        command
    };
    #[cfg(not(target_os = "macos"))]
    let mut command = Command::new(program);
    command
        .env_clear()
        .current_dir(root)
        .env(
            "PATH",
            std::env::join_paths([root.join("bin"), "/usr/bin".into(), "/bin".into()])?,
        )
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .env("TMPDIR", root)
        .env("SSL_CERT_FILE", root.join("ca.pem"))
        .env("AZAMI_SERVER_URL", origin)
        .env("RUST_LOG", "info")
        .env("TERM", "xterm-256color")
        .env("LANG", "en_US.UTF-8")
        .kill_on_drop(true);
    if let Some(endpoint) = crate::providers::agy::endpoint(root) {
        command.env(crate::providers::agy::SERVER_ENV, endpoint);
    }
    Ok(command)
}

async fn start_server(
    root: &Path,
    origin: &str,
    binary: &Path,
    deadline: Instant,
    connected: std::sync::Arc<tokio::sync::Notify>,
    log: &str,
) -> Result<Child> {
    let mut server = command(root, origin, binary)?
        .args(["--lang", "en", "server", "start", "--config", "server.toml"])
        .stderr(Stdio::inherit())
        .stdout(Stdio::piped())
        .spawn()?;
    follow(
        &mut server,
        deadline,
        "Server listening",
        root.join(log),
        connected,
    )
    .await?;
    Ok(server)
}

async fn follow(
    child: &mut Child,
    deadline: Instant,
    expected: &str,
    log: PathBuf,
    connected: std::sync::Arc<tokio::sync::Notify>,
) -> Result<()> {
    use std::io::Write as _;
    let stream: Box<dyn tokio::io::AsyncRead + Send + Unpin> =
        if let Some(stderr) = child.stderr.take() {
            Box::new(stderr)
        } else {
            Box::new(
                child
                    .stdout
                    .take()
                    .ok_or_else(|| io::Error::other("missing child output"))?,
            )
        };
    let mut lines = BufReader::new(stream).lines();
    let mut file = fs::File::create(log)?;
    loop {
        let line = timeout_at(deadline, lines.next_line())
            .await
            .map_err(|_| io::Error::other(format!("timed out waiting for {expected}")))??;
        let Some(line) = line else {
            return Err(io::Error::other(format!("process ended before {expected}")).into());
        };
        writeln!(file, "{line}")?;
        if line.to_lowercase().contains(&expected.to_lowercase()) {
            break;
        }
    }
    tokio::spawn(async move {
        while let Ok(Some(line)) = lines.next_line().await {
            if serde_json::from_str::<Value>(&line)
                .is_ok_and(|value| value["fields"]["event"] == "worker_connected")
            {
                connected.notify_one();
            }
            let _ = writeln!(file, "{line}");
        }
    });
    Ok(())
}

fn install_tls(root: &Path) -> Result<()> {
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let ca_key = KeyPair::generate()?;
    let issuer = CertifiedIssuer::self_signed(params, ca_key)?;
    let key = KeyPair::generate()?;
    let leaf = CertificateParams::new(vec!["localhost".into()])?.signed_by(&key, &issuer)?;
    fs::write(root.join("ca.pem"), issuer.pem())?;
    fs::write(root.join("cert.pem"), leaf.pem())?;
    fs::write(root.join("key.pem"), key.serialize_pem())?;
    Ok(())
}

pub struct Console {
    master: fs::File,
    output: String,
}

impl Console {
    pub fn new(master: fs::File) -> Result<Self> {
        use rustix::fs::{OFlags, fcntl_setfl};
        fcntl_setfl(&master, OFlags::NONBLOCK)?;
        Ok(Self {
            master,
            output: String::new(),
        })
    }

    pub async fn until(&mut self, expected: &str, deadline: Instant) -> Result<()> {
        self.until_any(&[expected], deadline).await
    }

    async fn until_any(&mut self, expected: &[&str], deadline: Instant) -> Result<()> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        use std::io::Read as _;

        let mut master = self.master.try_clone()?;
        let mut output = self.output.as_bytes().to_vec();
        let expected: Vec<_> = expected.iter().map(|value| (*value).to_owned()).collect();
        self.output = tokio::task::spawn_blocking(move || -> io::Result<String> {
            loop {
                let text = String::from_utf8_lossy(&output);
                if expected.iter().any(|marker| text.contains(marker)) {
                    return Ok(text.into_owned());
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                let interval = Timespec {
                    tv_sec: remaining.as_secs() as i64,
                    tv_nsec: remaining.subsec_nanos().into(),
                };
                let mut fds = [PollFd::new(&master, PollFlags::IN)];
                if remaining.is_zero() || poll(&mut fds, Some(&interval))? == 0 {
                    return Err(io::Error::other(format!(
                        "console did not reach {expected:?}"
                    )));
                }
                let mut buffer = [0; 2048];
                match master.read(&mut buffer) {
                    Ok(count) if count > 0 => output.extend_from_slice(&buffer[..count]),
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    outcome => {
                        return Err(io::Error::other(format!(
                            "console ended before {expected:?}: {outcome:?}\n{}",
                            String::from_utf8_lossy(&output[output.len().saturating_sub(2048)..])
                        )));
                    }
                }
            }
        })
        .await??;
        Ok(())
    }

    pub fn send(&self, input: &str) -> Result<()> {
        use std::io::Write as _;
        writeln!(&self.master, "{input}")?;
        Ok(())
    }
}

pub struct Member {
    provider: Option<&'static str>,
    session_id: Option<String>,
    pub pid: u32,
    window: MemberWindow,
    deadline: SceneDeadline,
    seat_history: Rc<SeatHistory>,
}

enum MemberWindow {
    Substitute(SubstituteWindow),
    Real(crate::real::TerminalConversation),
    ExternalReal(Box<crate::real::RealConversation<'static>>, String),
}

struct SubstituteWindow {
    directory: PathBuf,
    terminal: Option<Terminal>,
    cli: BufReader<UnixStream>,
    input: UnixListener,
    transcript: PathBuf,
}

impl Member {
    pub(crate) fn real_conversation(
        provider: &'static str,
        conversation: crate::real::TerminalConversation,
        world: &World,
    ) -> Result<Self> {
        let pid = conversation
            .pid()
            .ok_or_else(|| io::Error::other("agent exited"))?;
        Ok(Self {
            provider: Some(provider),
            session_id: None,
            pid,
            window: MemberWindow::Real(conversation),
            deadline: world.deadline.clone(),
            seat_history: world.seat_history.clone(),
        })
    }

    pub(crate) fn external_real(
        provider: &'static str,
        conversation: crate::real::RealConversation<'static>,
        pid: u32,
        label: String,
        world: &World,
    ) -> Self {
        Self {
            provider: Some(provider),
            session_id: None,
            pid,
            window: MemberWindow::ExternalReal(Box::new(conversation), label),
            deadline: world.deadline.clone(),
            seat_history: world.seat_history.clone(),
        }
    }

    fn substitute(&self) -> Result<&SubstituteWindow> {
        match &self.window {
            MemberWindow::Substitute(window) => Ok(window),
            MemberWindow::Real(_) | MemberWindow::ExternalReal(..) => {
                Err(io::Error::other("requires a substitute window").into())
            }
        }
    }
    pub fn with_identity(
        mut self,
        provider: &'static str,
        session_id: impl Into<Option<String>>,
    ) -> Self {
        self.provider = Some(provider);
        self.session_id = session_id.into();
        self
    }

    pub fn provider(&self) -> Option<&str> {
        self.provider
    }

    /// Restrict a hosted Codex transcript to its window in a shared profile.
    pub fn use_codex_session(&mut self, session: &str) -> Result<()> {
        let MemberWindow::ExternalReal(window, _) = &mut self.window else {
            return Err(
                io::Error::other("shared Codex transcripts require a hosted real window").into(),
            );
        };
        window.use_codex_session(uuid::Uuid::parse_str(session)?);
        Ok(())
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub(crate) fn control_session_id(&self) -> Result<uuid::Uuid> {
        let MemberWindow::Real(window) = &self.window else {
            return Err(io::Error::other("the scenario requires a real terminal").into());
        };
        window.conversation.control_session_id()
    }

    pub fn agent_mode(&self) -> AgentMode {
        match self.window {
            MemberWindow::Substitute(_) => AgentMode::Substitute,
            MemberWindow::Real(_) | MemberWindow::ExternalReal(..) => AgentMode::Real,
        }
    }

    pub(crate) fn record_conversation_reset(&mut self, session: String) -> Result<()> {
        if session.is_empty() || self.session_id() == Some(session.as_str()) {
            return Err(io::Error::other("provider did not return a new conversation ID").into());
        }
        let previous = self.conversation_key();
        self.session_id = Some(session);
        self.seat_history.reset(&previous, self.conversation_key());
        Ok(())
    }

    /// Capture one CLI process outcome from the current window.
    pub async fn cli_response(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        self.wait_for_cli_turn().await?;
        self.cli_response_after_turn(args, stdin).await
    }

    pub(crate) async fn wait_for_cli_turn(&self) -> Result<()> {
        match &self.window {
            MemberWindow::Substitute(_) => Ok(()),
            MemberWindow::Real(window) => window.conversation.wait_for_cli_turn().await,
            MemberWindow::ExternalReal(window, _) => window.wait_for_cli_turn().await,
        }
    }

    pub(crate) async fn cli_response_after_turn(
        &mut self,
        args: &[&str],
        stdin: Option<&str>,
    ) -> Result<Value> {
        match &mut self.window {
            MemberWindow::Substitute(window) => {
                invoke_peer(&mut window.cli, self.deadline.at(), args, stdin).await
            }
            MemberWindow::Real(window) => {
                window
                    .conversation
                    .cli_response_after_turn(args, stdin)
                    .await
            }
            MemberWindow::ExternalReal(window, _) => {
                window.cli_response_after_turn(args, stdin).await
            }
        }
    }

    /// Run a command from inside this window with the process and environment of `request`.
    /// Run a command from this window, with changes to its environment.
    pub async fn invoke_inside(&mut self, request: Value) -> Result<Value> {
        let MemberWindow::Substitute(window) = &mut self.window else {
            return Err(io::Error::other("only a substitute runs a chosen command").into());
        };
        let deadline = self.deadline.at();
        exchange_with_peer(&mut window.cli, deadline, request, &[]).await
    }

    pub async fn invoke(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        let output = self.cli_response(args, stdin).await?;
        self.classify_cli_result(args, output).await
    }

    pub(crate) async fn invoke_text(
        &mut self,
        args: &[&str],
        language: &str,
        stdin: Option<&str>,
    ) -> Result<Value> {
        self.wait_for_cli_turn().await?;
        let output = match &mut self.window {
            MemberWindow::Substitute(window) => {
                let request =
                    json!({"args": args, "json": false, "stdin": stdin, "language": language});
                exchange_with_peer(&mut window.cli, self.deadline.at(), request, args).await?
            }
            MemberWindow::Real(window) => {
                window
                    .conversation
                    .cli_response(args, stdin, Some(language))
                    .await?
            }
            MemberWindow::ExternalReal(window, _) => {
                window.cli_response(args, stdin, Some(language)).await?
            }
        };
        if output["status"] != 0 {
            return Err(io::Error::other(format!("{args:?}: {}", output["stderr"])).into());
        }
        Ok(output)
    }

    fn conversation_key(&self) -> String {
        match (self.provider, self.session_id()) {
            (Some(provider), Some(session)) => format!("{provider}:{session}"),
            _ => self.pid.to_string(),
        }
    }

    pub(crate) async fn classify_cli_result(
        &mut self,
        args: &[&str],
        output: Value,
    ) -> Result<Value> {
        let key = self.conversation_key();
        if let Ok(result) = successful_cli_output(args, &output) {
            for seat in observed_seats(&result) {
                if self.seat_history.record(key.clone(), seat, self.pid) {
                    Signal::begin("verified public seat")
                        .seen("the caller matches the public placement");
                }
            }
            if let Some(proof) = self.seat_history.for_command(&key, args) {
                match args {
                    ["member", "move", member, ..] => self
                        .seat_history
                        .moved(&proof.seat.team, member.trim_start_matches("id=")),
                    ["member", "delete", member, ..] => self
                        .seat_history
                        .removed(&proof.seat.team, Some(member.trim_start_matches("id="))),
                    ["team", "close", ..] => self.seat_history.removed(&proof.seat.team, None),
                    _ => {}
                }
            }
            return Ok(result);
        }

        if let Some(reason) = seat_evidence::diagnostic(&output) {
            if self.provider_socket().is_ok_and(|(_, endpoint)| {
                endpoint
                    .with_extension("paused")
                    .metadata()
                    .is_ok_and(|entry| entry.file_type().is_socket())
            }) {
                Signal::begin("seated conversation")
                    .tool_failed("fixture parked the receiver's socket");
            } else if let Some(proof) = self.seat_history.for_command(&key, args) {
                if proof.window == self.pid
                    && proof.generation == self.seat_history.generation.get()
                {
                    Signal::begin("seat temporarily unavailable").product_failed(&format!(
                        "a previously verified seat refused the CLI: {reason}"
                    ));
                } else if let Some(restored) = self.observe_seat_return(&proof, &key).await? {
                    // Only the existing read can be satisfied by a later observation.
                    if args == ["member", "show", "--team", &proof.seat.team] {
                        return Ok(restored);
                    }
                }
            }
        }
        successful_cli_output(args, &output)
    }

    async fn observe_seat_return(&mut self, proof: &Proof, key: &str) -> Result<Option<Value>> {
        let signal = Signal::begin("seat temporarily unavailable");
        let deadline = self
            .deadline
            .at()
            .min(Instant::now() + Duration::from_secs(8));
        let args = ["member", "show", "--team", &proof.seat.team];
        let observation = timeout_at(deadline, async {
            loop {
                let output = self.cli_response(&args, None).await?;
                match successful_cli_output(&args, &output) {
                    Ok(result) => {
                        let seat = observed_seats(&result).find(|seat| {
                            seat.team == proof.seat.team && seat.member == proof.seat.member
                        });
                        if let Some(seat) = seat {
                            return Result::Ok((seat, result));
                        }
                    }
                    Err(error) if seat_evidence::diagnostic(&output).is_none() => {
                        return Err(error);
                    }
                    Err(_) => {}
                }
                tokio::task::yield_now().await;
            }
        })
        .await;
        match observation {
            Ok(Ok((seat, result))) => {
                self.seat_history.record(key.into(), seat, self.pid);
                signal.seen("the same Team and Member became visible in this conversation");
                Ok(Some(result))
            }
            Ok(Err(error)) if Instant::now() < deadline => {
                signal.missing();
                Err(error)
            }
            Ok(Err(_)) | Err(_) => {
                signal.product_failed("seat temporarily unavailable: the previous seat did not return by the deadline");
                Ok(None)
            }
        }
    }

    /// Send a fixture event to the substitute provider in this terminal.
    pub async fn provider_event(&mut self, event: &str) -> Result<Value> {
        let MemberWindow::Substitute(window) = &mut self.window else {
            return Err(io::Error::other("provider events require a substitute window").into());
        };
        let request = json!({"provider_event": event});
        exchange_with_peer(
            &mut window.cli,
            self.deadline.at(),
            request,
            &["provider event", event],
        )
        .await
    }

    pub async fn invoke_parallel(
        &mut self,
        args: &[&str],
        bodies: &[String],
    ) -> Result<Vec<Value>> {
        let request = Value::Array(
            bodies
                .iter()
                .map(|body| json!({"args": args, "stdin": body}))
                .collect(),
        );
        let MemberWindow::Substitute(window) = &mut self.window else {
            return Err(
                io::Error::other("parallel invocation requires a substitute window").into(),
            );
        };
        let output = exchange_with_peer(&mut window.cli, self.deadline.at(), request, args).await?;
        let rows = output
            .as_array()
            .ok_or_else(|| io::Error::other("Expected parallel CLI results"))?;
        if rows.len() != bodies.len() {
            return Err(io::Error::other("Unexpected number of parallel CLI results").into());
        }
        let mut results = Vec::with_capacity(rows.len());
        for row in rows {
            results.push(self.classify_cli_result(args, row.clone()).await?);
        }
        Ok(results)
    }

    pub async fn invoke_failure(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        let output = self.cli_response(args, stdin).await?;
        failed_cli_output(args, &output)
    }

    pub(crate) async fn expect_failure(&mut self, args: &[&str], code: &str) -> Result<Value> {
        let report = self.invoke_failure(args, None).await?;
        assert_eq!(report["code"], code, "{report}");
        Ok(report)
    }

    /// Wait for readiness reported by the public window inventory.
    pub async fn await_targets(&mut self, expected: usize) -> Result<()> {
        self.await_inventory(self.deadline.at(), None, |targets| {
            (targets.len() >= expected).then_some(())
        })
        .await
    }

    /// Wait for specific fixture windows, even if unrelated windows are already listed.
    pub async fn await_target_labels(&mut self, labels: &[&str]) -> Result<()> {
        self.await_inventory(self.deadline.at(), None, |targets| {
            labels
                .iter()
                .all(|label| targets.iter().any(|target| target["label"] == *label))
                .then_some(())
        })
        .await
    }

    pub(crate) async fn await_target_id(&mut self, id: &str) -> Result<()> {
        self.await_inventory(self.deadline.at(), None, |targets| {
            targets
                .iter()
                .any(|target| target["target_id"] == id)
                .then_some(())
        })
        .await
    }

    /// Wait for a particular target to become eligible for seating.
    pub async fn await_seating_target(&mut self, id: &str) -> Result<()> {
        self.await_seating_target_at(id, self.deadline.at()).await
    }

    /// Return the public seating ID for a window identified by its host.
    pub async fn await_adapter_seating_target(&mut self, source: &str) -> Result<String> {
        let directory = &self.substitute()?.directory;
        let root = directory
            .parent()
            .ok_or_else(|| io::Error::other("missing fixture root"))?;
        let socket = root.join("runtime/azami-hooks/receipt.sock");
        let request = json!({"resolve_targets": {"sources": [source]}}).to_string();
        let deadline = self
            .deadline
            .at()
            .min(Instant::now() + Duration::from_secs(8));
        let target = timeout_at(deadline, async {
            let mut poll = tokio::time::interval(Duration::from_millis(20));
            loop {
                let mut worker = UnixStream::connect(&socket).await?;
                worker.write_all(request.as_bytes()).await?;
                worker.shutdown().await?;
                let mut response = Vec::new();
                worker.read_to_end(&mut response).await?;
                let rows: Vec<Value> = serde_json::from_slice(&response)?;
                if let Some(target) = rows.iter().find_map(|row| {
                    (row["source"] == source && row["session"].as_str().is_some())
                        .then(|| row["target"].as_str())
                        .flatten()
                }) {
                    return Ok::<_, io::Error>(target.to_owned());
                }
                poll.tick().await;
            }
        })
        .await
        .map_err(|_| io::Error::other(format!("Worker did not resolve host window {source}")))??;
        self.await_seating_target_at(&target, deadline).await?;
        Ok(target)
    }

    async fn await_seating_target_at(&mut self, id: &str, deadline: Instant) -> Result<()> {
        let signal = Signal::begin("target readiness for seating");
        self.await_inventory(deadline, None, |targets| {
            targets
                .iter()
                .any(|target| {
                    (target["target_id"] == id || target["label"] == id)
                        && target["freshness"] == "current"
                        && target["eligible"] == true
                        && target["seating"]["status"] == "ready"
                })
                .then_some(())
        })
        .await
        .inspect_err(|_| signal.missing())?;
        signal.seen("the requested targets are eligible and ready");
        Ok(())
    }

    /// Wait until one public inventory for the selected Team satisfies the scene.
    pub async fn await_team_targets(
        &mut self,
        team_id: &str,
        ready: impl Fn(&[Value]) -> bool,
    ) -> Result<()> {
        self.await_inventory(self.deadline.at(), Some(team_id), |targets| {
            ready(targets).then_some(())
        })
        .await
    }

    pub(crate) async fn await_inventory<T>(
        &mut self,
        deadline: Instant,
        team_id: Option<&str>,
        ready: impl Fn(&[Value]) -> Option<T>,
    ) -> Result<T> {
        let signal = Signal::begin("window publication");
        let deadline = deadline.min(Instant::now() + Duration::from_secs(8));
        let mut last = Value::Null;
        let mut caller_verified = self
            .seat_history
            .has_current_window(&self.conversation_key(), self.pid);
        loop {
            let output = timeout_at(deadline, self.cli_response(&["pane", "list"], None))
                .await
                .map_err(|_| {
                    signal.missing();
                    io::Error::other(format!("window inventory deadline; last response: {last}"))
                })??;
            let field = if output["status"] == 0 {
                "stdout"
            } else {
                "stderr"
            };
            let report: Value = serde_json::from_str(output[field].as_str().unwrap_or(""))?;
            if output["status"] == 0 {
                caller_verified = true;
                let result = &report["result"];
                let direct = result["targets"]
                    .as_array()
                    .filter(|_| team_id.is_none())
                    .into_iter();
                let scoped = result["contexts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|context| team_id.is_none_or(|id| context["actor"]["team_id"] == id))
                    .filter_map(|context| context["result"]["targets"].as_array());
                if let Some(target) = direct.chain(scoped).find_map(|targets| ready(targets)) {
                    signal.seen("requested targets are visible");
                    return Ok(target);
                }
            } else {
                // Before the caller is published, an inventory probe can be refused.
                // Keep the original failure once the caller has been verified.
                let waiting_for_caller = !caller_verified
                    && matches!(
                        seat_evidence::diagnostic(&output).as_deref(),
                        Some("team_actor_required" | "member_observation_unavailable")
                    );
                if report["code"] != "client_unavailable" && !waiting_for_caller {
                    signal.missing();
                    if seat_evidence::diagnostic(&output).is_some() {
                        self.classify_cli_result(&["pane", "list"], output).await?;
                    }
                    return Err(
                        io::Error::other(format!("window inventory failed: {report}")).into(),
                    );
                }
            }
            if Instant::now() >= deadline {
                signal.missing();
                return Err(io::Error::other(format!(
                    "window inventory did not show the expected targets: {report}"
                ))
                .into());
            }
            last = report;
        }
    }

    fn provider_socket(&self) -> Result<(u32, PathBuf)> {
        Ok(serde_json::from_slice(&fs::read(
            self.substitute()?.directory.join("provider-socket"),
        )?)?)
    }

    pub(crate) fn external_label(&self) -> Option<&str> {
        if let MemberWindow::ExternalReal(_, label) = &self.window {
            return Some(label);
        }
        let window = self.substitute().ok()?;
        window
            .terminal
            .is_none()
            .then(|| window.directory.file_name()?.to_str())?
    }

    pub(crate) fn provider_pid(&self) -> Result<u32> {
        if matches!(
            self.window,
            MemberWindow::Real(_) | MemberWindow::ExternalReal(..)
        ) {
            return Ok(self.pid);
        }
        let (pid, _) = self.provider_socket()?;
        Ok(pid)
    }

    pub fn pause_delivery(&self) -> Result<PausedDelivery> {
        let endpoint = match &self.window {
            MemberWindow::Real(window) => window
                .delivery_socket
                .clone()
                .ok_or_else(|| io::Error::other("the terminal has no fixture delivery socket"))?,
            _ => self.provider_socket()?.1,
        };
        PausedDelivery::park(endpoint)
    }

    pub(crate) async fn await_terminal_exit(self) -> Result<()> {
        let MemberWindow::Real(window) = self.window else {
            return Err(io::Error::other("expected an ordinary real-agent terminal").into());
        };
        window.await_exit(self.deadline.at()).await
    }

    pub async fn close_terminal(self) -> Result<()> {
        let terminal = match self.window {
            MemberWindow::Substitute(window) => window.terminal,
            MemberWindow::Real(window) => return window.stop().await,
            MemberWindow::ExternalReal(..) => return Ok(()),
        };
        let Some(terminal) = terminal else {
            return Ok(());
        };
        let Terminal {
            master,
            slave,
            owner,
            ..
        } = terminal;
        drop(master);
        drop(slave);
        if let Some(mut owner) = owner {
            timeout_at(self.deadline.at(), owner.child.wait()).await??;
        }
        Ok(())
    }

    pub async fn end_agent(mut self) -> Result<Terminal> {
        self.end_conversation().await?;
        let MemberWindow::Substitute(window) = self.window else {
            unreachable!("only a substitute can end the conversation in place");
        };
        Ok(window.terminal.expect("stopped the ordinary agent"))
    }

    pub async fn end_conversation(&mut self) -> Result<()> {
        let signal = Signal::begin("agent exit");
        let MemberWindow::Substitute(window) = &mut self.window else {
            return Err(
                io::Error::other("in-place terminal restart requires a substitute window").into(),
            );
        };
        timeout_at(self.deadline.at(), async {
            window.cli.get_mut().write_all(b"{\"exit\":true}\n").await?;
            if let Some(terminal) = &mut window.terminal {
                let owner = terminal.owner.as_mut().expect("started terminal owner");
                let status = owner.agent_status().await?;
                if status != Some(0) {
                    return Err(io::Error::other(format!(
                        "agent did not exit cleanly: {status:?}"
                    )));
                }
            } else if !window.cli.fill_buf().await?.is_empty() {
                return Err(io::Error::other("agent replied instead of closing its CLI"));
            }
            Ok(())
        })
        .await??;
        signal.seen("agent exited");
        Ok(())
    }

    pub async fn sends_to(&mut self, recipient: &str, body: &str) -> Result<String> {
        let response = self
            .invoke(&["message", "write", "member", recipient], Some(body))
            .await?;
        response["result"]["message_id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| {
                io::Error::other(format!("send did not return a Message ID: {response}")).into()
            })
    }

    pub async fn conversation_shows_once(&self, body: &str) -> Result<()> {
        self.await_input(
            || {
                let inline = self.check_input_count(body)?;
                let read = self.has_notice_body(None, None, body)?.unwrap_or(false);
                crate::team::one_input(usize::from(inline) + usize::from(read))
            },
            body,
        )
        .await
    }

    /// Wait for a whole one-line payload, including within a formatted input.
    pub async fn await_input_line(&self, body: &str) -> Result<()> {
        self.await_input(|| self.has_input_line(body), body).await
    }

    pub(crate) async fn hold_model_response(
        &self,
        prompt: &str,
        marker: &str,
    ) -> Result<std::sync::Arc<crate::real::TurnHold>> {
        match &self.window {
            MemberWindow::ExternalReal(window, _) => {
                window.hold_model_response(prompt, marker).await
            }
            MemberWindow::Real(window) => {
                window
                    .conversation
                    .hold_model_response(prompt, marker)
                    .await
            }
            MemberWindow::Substitute(_) => Err(io::Error::other("no real conversation").into()),
        }
    }

    pub(crate) fn send_real_terminal_line(&self, line: &str) -> Result<()> {
        let MemberWindow::Real(window) = &self.window else {
            return Err(io::Error::other("expected an ordinary real-agent terminal").into());
        };
        Ok(window.send_terminal_line(line)?)
    }

    pub(crate) fn real_delivery_socket(&self) -> Result<&Path> {
        let MemberWindow::Real(window) = &self.window else {
            return Err(io::Error::other("expected an ordinary real-agent terminal").into());
        };
        window
            .delivery_socket
            .as_deref()
            .ok_or_else(|| io::Error::other("no real delivery socket").into())
    }

    pub async fn await_turn_after(&self, text: &str) -> Result<()> {
        match &self.window {
            MemberWindow::ExternalReal(window, _) => window.await_turn_after(text).await,
            MemberWindow::Real(window) => window.conversation.await_turn_after(text).await,
            MemberWindow::Substitute(_) => Err(io::Error::other("no real conversation").into()),
        }
    }

    pub async fn await_task_input(&self, task: &str, summary: &str) -> Result<()> {
        self.await_input(
            || crate::providers::has_task_input(self, task, summary),
            summary,
        )
        .await
    }

    /// Wait for the substitute to read actual terminal input.
    pub async fn await_terminal_input(&self, body: &str) -> Result<()> {
        self.await_input(|| Ok(self.terminal_input_count(body)? > 0), body)
            .await
    }

    pub fn terminal_input_count(&self, body: &str) -> io::Result<usize> {
        let MemberWindow::Substitute(window) = &self.window else {
            return Err(io::Error::other(
                "terminal-input recording requires a substitute window",
            ));
        };
        let input = fs::read(window.directory.join("terminal-input"))?;
        Ok(String::from_utf8_lossy(&input).matches(body).count())
    }

    pub(crate) async fn await_input(
        &self,
        matches: impl Fn() -> Result<bool>,
        body: &str,
    ) -> Result<()> {
        let input_timeout = match &self.window {
            MemberWindow::ExternalReal(window, _) => window.input_timeout(),
            _ => crate::team::DEFAULT_INPUT_TIMEOUT,
        };
        self.await_input_before(
            matches,
            body,
            self.deadline.at().min(Instant::now() + input_timeout),
        )
        .await
    }

    pub(crate) fn input_deadline(&self, wait: Duration) -> Instant {
        self.deadline.at().min(Instant::now() + wait)
    }

    pub(crate) async fn await_input_before(
        &self,
        matches: impl Fn() -> Result<bool>,
        body: &str,
        deadline: Instant,
    ) -> Result<()> {
        let mut flush = tokio::time::interval(Duration::from_millis(20));
        crate::team::wait_for_conversation_input(
            deadline,
            matches,
            async || {
                match &self.window {
                    MemberWindow::Substitute(window) => {
                        window.input.accept().await?;
                    }
                    MemberWindow::Real(_) | MemberWindow::ExternalReal(..) => {
                        flush.tick().await;
                    }
                }
                Ok(())
            },
            || io::Error::other(format!("input {body:?} did not reach the conversation")),
        )
        .await
    }

    pub(crate) fn has_matching_input(&self, matches: impl Fn(&str) -> bool) -> Result<bool> {
        self.check_input(|input| usize::from(matches(input)))
    }

    pub(crate) fn has_delivery_notice(
        &self,
        kind: crate::team::NoticeKind,
        id: &str,
    ) -> Result<bool> {
        if !crate::providers::reads_notices(self) {
            return Ok(false);
        }
        self.has_matching_input(|input| crate::providers::agy::notice::names_item(input, kind, id))
    }

    pub(crate) fn observed_notice_read(
        &self,
        kind: crate::team::NoticeKind,
        id: &str,
    ) -> Result<Option<Value>> {
        if !crate::providers::reads_notices(self) {
            return Ok(None);
        }
        let reads = crate::providers::agy::notice::observed(&self.substitute()?.directory)?;
        let mut matching = reads
            .iter()
            .filter(|read| read.kind == kind && read.id == id);
        let Some(first) = matching.next() else {
            return Ok(None);
        };
        if matching.next().is_some() {
            return Err(
                io::Error::other(format!("the recipient read notice {id} more than once")).into(),
            );
        }
        if !crate::providers::agy::notice::has_notice(&self.inputs()?, first)? {
            return Err(io::Error::other(format!(
                "no single matching notice in the conversation for {id}"
            ))
            .into());
        }
        Ok(Some(first.response.clone()))
    }

    pub(crate) fn has_notice_body(
        &self,
        kind: Option<crate::team::NoticeKind>,
        id: Option<&str>,
        body: &str,
    ) -> Result<Option<bool>> {
        if !crate::providers::reads_notices(self) {
            return Ok(None);
        }
        let reads = crate::providers::agy::notice::observed(&self.substitute()?.directory)?;
        crate::providers::agy::notice::has_body(&self.inputs()?, &reads, kind, id, body).map(Some)
    }

    pub fn check_input_count(&self, body: &str) -> Result<bool> {
        self.check_input(|input| usize::from(input.contains(body)))
    }

    /// Check that the agent has received no input without sending a CLI command.
    pub fn verify_unprompted(&self) -> Result<()> {
        let signal = Signal::begin("conversation before first input");
        if self.inputs()?.is_empty() {
            signal.seen("no complete input in the conversation");
            Ok(())
        } else {
            signal.missing();
            Err(io::Error::other("the conversation already contains input").into())
        }
    }

    /// Check a one-line payload without counting excerpts in delivery notices.
    pub fn has_input_line(&self, body: &str) -> Result<bool> {
        let inline =
            self.check_input(|input| input.lines().filter(|line| *line == body).count())?;
        let read = self.has_notice_body(None, None, body)?.unwrap_or(false);
        crate::team::one_input(usize::from(inline) + usize::from(read))
    }

    pub(crate) fn input_containing_line(&self, marker: &str) -> Result<String> {
        let mut matches = self
            .inputs()?
            .into_iter()
            .filter(|input| input.lines().any(|line| line == marker));
        let input = matches
            .next()
            .ok_or_else(|| io::Error::other("Missing input line"))?;
        if matches.next().is_some() {
            return Err(io::Error::other("More than one input contains the line").into());
        }
        Ok(input)
    }

    pub(crate) async fn invoke_no_output(&mut self, args: &[&str], stdin: &str) -> Result<()> {
        let output = self.cli_response(args, Some(stdin)).await?;
        if output["status"] != 0 {
            return Err(io::Error::other(format!("{args:?}: {}", output["stderr"])).into());
        }
        Ok(())
    }

    pub(crate) fn real_inputs(&self) -> Result<Vec<crate::real::ConversationInput>> {
        match &self.window {
            MemberWindow::Real(window) => Ok(window.conversation.inputs()?),
            MemberWindow::ExternalReal(window, _) => Ok(window.inputs()?),
            MemberWindow::Substitute(_) => {
                Err(io::Error::other("Expected a real conversation").into())
            }
        }
    }

    pub fn inputs(&self) -> Result<Vec<String>> {
        if let MemberWindow::Substitute(window) = &self.window {
            return conversation_inputs(&window.transcript);
        }
        Ok(self
            .real_inputs()?
            .into_iter()
            .map(|input| input.text)
            .collect())
    }

    fn check_input(&self, matches: impl Fn(&str) -> usize) -> Result<bool> {
        check_inputs(&self.inputs()?, matches)
    }

    pub async fn stop(self) -> Result<()> {
        self.close_terminal().await
    }
}

fn conversation_inputs(path: &Path) -> Result<Vec<String>> {
    let transcript = match fs::read(path) {
        Ok(transcript) => transcript,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    // The appended fragment may end in the middle of a UTF-8 character.
    transcript
        .split_inclusive(|byte| *byte == b'\n')
        .take_while(|frame| frame.ends_with(b"\n"))
        .map(|frame| serde_json::from_slice(frame).map_err(Into::into))
        .collect()
}

fn check_inputs(inputs: &[String], matches: impl Fn(&str) -> usize) -> Result<bool> {
    crate::team::one_input(inputs.iter().map(|input| matches(input)).sum())
}

pub async fn invoke_peer(
    stream: &mut BufReader<UnixStream>,
    deadline: Instant,
    args: &[&str],
    stdin: Option<&str>,
) -> Result<Value> {
    exchange_with_peer(stream, deadline, json!({"args":args,"stdin":stdin}), args).await
}

pub(crate) fn failed_cli_output(args: &[&str], output: &Value) -> Result<Value> {
    if output["status"] == 0 {
        return Err(io::Error::other(format!(
            "{args:?} unexpectedly succeeded: {}",
            output["stdout"]
        ))
        .into());
    }
    let report: Value = serde_json::from_str(output["stderr"].as_str().unwrap_or(""))?;
    assert_eq!(output["status"], report["exit_code"], "{output}");
    Ok(report)
}

pub(crate) fn successful_cli_output(args: &[&str], output: &Value) -> Result<Value> {
    if output["status"] != 0 {
        return Err(io::Error::other(format!("{args:?}: {}", output["stderr"])).into());
    }
    Ok(serde_json::from_str(
        output["stdout"].as_str().unwrap_or(""),
    )?)
}

pub(crate) async fn exchange_with_peer(
    stream: &mut BufReader<UnixStream>,
    deadline: Instant,
    request: Value,
    args: &[&str],
) -> Result<Value> {
    let command = match args {
        ["team" | "member" | "pane" | "task" | "message", _, ..] => {
            format!("CLI {}/{} result", args[0], args[1])
        }
        _ => String::from("CLI result"),
    };
    let signal = Signal::begin(command);
    let mut line = request.to_string();
    line.push('\n');
    let mut response = String::new();
    let bytes = timeout_at(deadline, async {
        stream.get_mut().write_all(line.as_bytes()).await?;
        stream.read_line(&mut response).await
    })
    .await
    .map_err(|_| io::Error::other(format!("CLI timed out: {args:?}")))??;
    if bytes == 0 {
        signal.tool_failed("the harness CLI peer closed before returning a result");
    }
    let output: Value = serde_json::from_str(&response)
        .map_err(|error| io::Error::other(format!("No CLI reply for {args:?}: {error}")))?;
    if let Some(status) = output["status"].as_i64() {
        signal.seen(&format!("exit {status}"));
    } else if let Some(results) = output.as_array() {
        let exits: Vec<_> = results
            .iter()
            .map(|result| result["status"].as_i64())
            .collect();
        signal.seen(&format!("parallel exit codes {exits:?}"));
    } else {
        signal.seen("peer replied");
    }
    Ok(output)
}

pub struct PausedDelivery {
    endpoint: PathBuf,
    parked: PathBuf,
}

impl PausedDelivery {
    fn park(endpoint: PathBuf) -> Result<Self> {
        let parked = endpoint.with_extension("paused");
        let kind = fs::symlink_metadata(&endpoint)?.file_type();
        if !(kind.is_socket() || kind.is_symlink()) || parked.symlink_metadata().is_ok() {
            return Err(io::Error::other("cannot park the fixture delivery socket").into());
        }
        // A connected terminal retains its file descriptor. Rename only the
        // provider's listener path (or its private alias) for new submissions.
        fs::rename(&endpoint, &parked)?;
        Ok(Self { endpoint, parked })
    }

    pub fn resume(self) -> Result<()> {
        if self.endpoint.symlink_metadata().is_ok() {
            return Err(io::Error::other("the fixture delivery socket was replaced").into());
        }
        fs::rename(&self.parked, &self.endpoint)?;
        Ok(())
    }
}

impl Drop for PausedDelivery {
    fn drop(&mut self) {
        if self.endpoint.symlink_metadata().is_err() {
            let _ = fs::rename(&self.parked, &self.endpoint);
        }
    }
}

#[cfg(test)]
mod transcript_tests {
    use super::*;

    #[test]
    fn conversation_reads_only_newline_terminated_frames() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let transcript = directory.path().join("conversation.jsonl");

        let mut bytes = b"\"First input\"\n\"".to_vec();
        bytes.push(0xe3);
        fs::write(&transcript, &bytes)?;
        assert_eq!(conversation_inputs(&transcript)?, ["First input"]);

        bytes.extend_from_slice(&[0x81, 0x82, b'"']);
        fs::write(&transcript, &bytes)?;
        assert_eq!(conversation_inputs(&transcript)?, ["First input"]);

        bytes.push(b'\n');
        fs::write(&transcript, &bytes)?;
        assert_eq!(conversation_inputs(&transcript)?, ["First input", "あ"]);

        bytes.extend_from_slice(b"malformed\n");
        fs::write(&transcript, &bytes)?;
        assert!(conversation_inputs(&transcript).is_err());
        Ok(())
    }

    #[test]
    fn conversation_rejects_missing_and_duplicate_input() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let transcript = directory.path().join("conversation.jsonl");
        let body = "Expected input.";
        let matches = |input: &str| input.lines().filter(|line| *line == body).count();
        assert!(!check_inputs(&conversation_inputs(&transcript)?, matches)?);
        let unrelated = json!("Another Message.");
        let expected = json!(body);
        fs::write(&transcript, format!("{unrelated}\n{expected}\n"))?;
        assert!(check_inputs(&conversation_inputs(&transcript)?, matches)?);
        fs::write(
            &transcript,
            format!("{unrelated}\n{expected}\n{expected}\n"),
        )?;
        let error = check_inputs(&conversation_inputs(&transcript)?, matches)
            .expect_err("duplicate input accepted");
        assert_eq!(error.to_string(), "conversation received 2 copies");
        let doubled = json!(format!("{body}\n{body}"));
        fs::write(&transcript, format!("{doubled}\n"))?;
        assert!(check_inputs(&conversation_inputs(&transcript)?, matches).is_err());
        Ok(())
    }
}

#[cfg(test)]
mod seat_recovery_tests {
    use super::*;

    fn fixture(budget: Duration) -> Result<(tempfile::TempDir, Member, BufReader<UnixStream>)> {
        let directory = tempfile::tempdir()?;
        let (control, peer) = UnixStream::pair()?;
        let member = Member {
            provider: Some("fixture"),
            session_id: Some("conversation".into()),
            pid: 10,
            window: MemberWindow::Substitute(SubstituteWindow {
                directory: directory.path().to_owned(),
                terminal: None,
                cli: BufReader::new(control),
                input: UnixListener::bind(directory.path().join("input.sock"))?,
                transcript: directory.path().join("conversation.jsonl"),
            }),
            deadline: (Instant::now() + budget).into(),
            seat_history: Rc::default(),
        };
        Ok((directory, member, BufReader::new(peer)))
    }

    async fn answer_inventory(peer: &mut BufReader<UnixStream>, response: &Value) -> Result<()> {
        let mut request = String::new();
        peer.read_line(&mut request).await?;
        let request: Value = serde_json::from_str(&request)?;
        assert_eq!(request["args"], json!(["pane", "list"]));
        peer.get_mut()
            .write_all(format!("{response}\n").as_bytes())
            .await?;
        Ok(())
    }

    #[tokio::test]
    async fn publication_wait_accepts_the_requested_window_after_the_initial_refusal() -> Result<()>
    {
        let (_directory, mut member, mut peer) = fixture(Duration::from_secs(2))?;
        let denial = json!({"status": 6,
            "stderr": json!({"code": "team_actor_required"}).to_string()});
        let ready = json!({"status": 0,
            "stdout": json!({"result":{"targets":[{"label":"expected"}]}}).to_string()});
        let serve = async {
            answer_inventory(&mut peer, &denial).await?;
            answer_inventory(&mut peer, &ready).await
        };
        let (publication, served) = tokio::join!(member.await_target_labels(&["expected"]), serve);
        publication.and(served)
    }

    #[tokio::test]
    async fn seating_wait_requires_the_requested_window_to_be_ready() -> Result<()> {
        let (_directory, mut member, mut peer) = fixture(Duration::from_secs(2))?;
        let inventory = |target: Value| {
            json!({"status": 0,
                "stdout": json!({"result": {"targets": [target]}}).to_string()})
        };
        let pending = inventory(json!({"target_id": "pane", "freshness": "current",
            "eligible": false, "seating": {"status": "identity_pending"}}));
        let other = inventory(json!({"target_id": "other", "freshness": "current",
            "eligible": true, "seating": {"status": "ready"}}));
        let ready = inventory(json!({"target_id": "pane", "freshness": "current",
            "eligible": true, "seating": {"status": "ready"}}));
        let serve = async {
            for response in [&pending, &other, &ready] {
                answer_inventory(&mut peer, response).await?;
            }
            Result::Ok(())
        };
        let seating = member.await_seating_target("pane");
        tokio::pin!(seating);
        tokio::select! {
            biased;
            result = serve => result?,
            result = &mut seating => {
                result?;
                panic!("seating became ready before the matching reply");
            }
        }
        seating.await
    }

    #[tokio::test]
    async fn publication_wait_reaches_the_deadline_if_the_requested_window_never_appears()
    -> Result<()> {
        let (_directory, mut member, mut peer) = fixture(Duration::from_millis(120))?;
        let unrelated = json!({"status": 0,
            "stdout": json!({"result":{"targets":[{"label":"different"}]}}).to_string()});
        let mut observed = false;
        let serve = async {
            loop {
                answer_inventory(&mut peer, &unrelated).await?;
                observed = true;
                tokio::task::yield_now().await;
            }
        };
        let result = tokio::select! {
            outcome = member.await_target_labels(&["expected"]) => outcome,
            served = serve => return served,
        };
        let error = result.expect_err("publication passed without the requested window");
        // The deadline can expire between inventories or while one is being read.
        let message = error.to_string();
        assert!(
            message.contains("expected targets") || message.contains("CLI timed out"),
            "{message}"
        );
        assert!(
            observed,
            "never exercised the inventory without the requested window"
        );
        assert!(Instant::now() >= member.deadline.at());
        Ok(())
    }

    #[tokio::test]
    async fn publication_wait_preserves_a_refusal_after_the_callers_inventory_succeeded()
    -> Result<()> {
        let (_directory, mut member, mut peer) = fixture(Duration::from_secs(2))?;
        let unrelated = json!({"status":0,
            "stdout":json!({"result":{"targets":[{"label":"different"}]}}).to_string()});
        let denial = json!({"status":6,
            "stderr":json!({"code":"team_actor_required"}).to_string()});
        let serve = async {
            answer_inventory(&mut peer, &unrelated).await?;
            answer_inventory(&mut peer, &denial).await
        };
        let (result, served) = tokio::join!(member.await_target_labels(&["expected"]), serve);
        served?;
        let error = result.expect_err("an established caller's refusal was ignored");
        assert!(error.to_string().contains("team_actor_required"), "{error}");
        Ok(())
    }

    #[tokio::test]
    async fn denied_writes_are_not_replayed_while_a_previously_observed_seat_recovers() -> Result<()>
    {
        let (_directory, mut member, mut peer) = fixture(Duration::from_secs(2))?;
        let proof = json!({"status": 0, "stdout": json!({"result":{"contexts":[{
            "actor":{"team_id":"run:test","member_id":"reviewer"},
            "result":{"member_overview":{"members":[{
                "member_id":"reviewer","seat":{"node_id":"node","pane_id":"pane"}
            }]}}
        }]}}).to_string()});
        let denial = json!({"status": 15, "stderr": json!({"code": "client_member_credential_rejected",
            "diagnostic":{"reason":"member_observation_unavailable"}
        }).to_string()});
        let change = ["task", "close", "task:test", "--team", "run:test"];

        // An unconfirmed seat and a confirmed one return the original error.
        assert!(
            member
                .classify_cli_result(&change, denial.clone())
                .await
                .is_err()
        );
        member
            .classify_cli_result(&["member", "show", "--team", "run:test"], proof.clone())
            .await?;
        assert!(
            member
                .classify_cli_result(&change, denial.clone())
                .await
                .is_err()
        );

        member.seat_history.restarted();
        let cleanup = async {
            let mut request = String::new();
            peer.read_line(&mut request).await?;
            let request: Value = serde_json::from_str(&request)?;
            assert_eq!(
                request["args"],
                json!(["member", "show", "--team", "run:test"])
            );
            peer.get_mut()
                .write_all(format!("{proof}\n").as_bytes())
                .await?;
            Result::Ok(peer)
        };
        let (result, peer) =
            tokio::join!(member.classify_cli_result(&change, denial.clone()), cleanup);
        assert!(result.is_err());
        let _peer = peer?;
        member.seat_history.restarted();
        member.deadline = Instant::now().into();
        assert!(member.classify_cli_result(&change, denial).await.is_err());
        Ok(())
    }
}
