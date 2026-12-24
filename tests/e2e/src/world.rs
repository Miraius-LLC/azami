use std::{
    fs, io,
    net::TcpListener,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    time::{Instant, timeout_at},
};

#[path = "../../support/pty.rs"]
mod pty;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Owns a disposable enrolled Server. The caller chooses when to start the Worker.
pub struct World {
    server: Child,
    worker: Option<Child>,
    connected: std::sync::Arc<tokio::sync::Notify>,
    binary: PathBuf,
    pub peer: PathBuf,
    pub deadline: Instant,
    origin: String,
    root: tempfile::TempDir,
}

impl World {
    pub async fn start(binary: &Path, peer: &Path) -> Result<Self> {
        let root = tempfile::Builder::new().prefix("aze-").tempdir_in("/tmp")?;
        let path = root.path().canonicalize()?;
        for name in ["home", "config", "data", "runtime", "admin", "bin"] {
            use std::os::unix::fs::DirBuilderExt as _;
            fs::DirBuilder::new().mode(0o700).create(path.join(name))?;
        }
        let binary = stage(binary, path.join("bin/azami"))?;
        let peer = stage(peer, path.join("bin/peer"))?;
        rustix::fs::link(&peer, path.join("bin/codex"))?;
        rustix::fs::link(&peer, path.join("bin/claude"))?;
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
        let api = TcpListener::bind("127.0.0.1:0")?;
        let health = TcpListener::bind("127.0.0.1:0")?;
        let port = api.local_addr()?.port();
        let origin = format!("https://localhost:{port}");
        let bootstrap = uuid::Uuid::new_v4().simple().to_string().repeat(2);
        install_tls(&path)?;
        fs::write(
            path.join("server.toml"),
            format!(
                "listen = \"127.0.0.1:{port}\"\nhealth_port = {}\ndatabase_url = \"sqlite://ledger.db?mode=rwc\"\n             tls_cert = \"cert.pem\"\ntls_key = \"key.pem\"\n             [enrollment_admin]\nruntime_directory = {:?}\nhttps_origin = {origin:?}\nbootstrap_sha256 = {bootstrap:?}\n",
                health.local_addr()?.port(),
                path.join("admin"),
            ),
        )?;
        drop((api, health));
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut server = command(&path, &origin, &binary)?
            .args(["--lang", "en", "server", "start", "--config", "server.toml"])
            .stderr(Stdio::inherit())
            .stdout(Stdio::piped())
            .spawn()?;
        let connected = std::sync::Arc::new(tokio::sync::Notify::new());
        follow(
            &mut server,
            deadline,
            "Server listening",
            path.join("server.log"),
            connected.clone(),
        )
        .await?;
        let world = Self {
            server,
            worker: None,
            connected,
            binary,
            peer,
            deadline,
            origin,
            root,
        };
        world.enroll().await?;
        Ok(world)
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }

    pub fn root(&self) -> &Path {
        self.root.path()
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
        let (master, slave) = pty::open_pty()?;
        let mut command = command_in_profile(self.root(), &self.origin, &self.peer, profile)?;
        command
            .arg("terminal")
            .arg(program)
            .stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave);
        Ok((command, master))
    }

    pub async fn start_worker(&mut self) -> Result<()> {
        let command = self.cli()?;
        self.start_worker_with(command).await
    }

    pub async fn start_worker_with(&mut self, mut command: Command) -> Result<()> {
        if self.worker.is_some() {
            return Err(io::Error::other("Worker is already running").into());
        }
        let mut worker = command
            .args(["worker", "start", "--json"])
            .stderr(Stdio::inherit())
            .stdout(Stdio::null())
            .spawn()?;
        timeout_at(self.deadline, async {
            tokio::select! {
                () = self.connected.notified() => Ok(()),
                status = worker.wait() => Err(io::Error::other(format!("Worker exited: {}", status?))),
            }
        }).await.map_err(|_| io::Error::other("Server did not report a Worker connection"))??;
        self.worker = Some(worker);
        Ok(())
    }

    pub async fn stop_worker(&mut self) -> Result<()> {
        if let Some(mut worker) = self.worker.take() {
            worker.kill().await?;
        }
        Ok(())
    }

    pub async fn finish(mut self) -> Result<()> {
        self.stop_worker().await?;
        self.server.kill().await?;
        Ok(())
    }

    async fn enroll(&self) -> Result<()> {
        let (mut requester, master) = self.terminal(&self.binary)?;
        let mut request = requester
            .args(["--lang", "en", "node", "add", &self.origin, "--executable"])
            .arg(self.root().join("unavailable-worker"))
            .spawn()?;
        drop(requester);
        let mut request_terminal = Console::new(master)?;
        request_terminal
            .until("Waiting for approval.", self.deadline)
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
        let phrase = line("Verification phrase ")?;

        let (mut approver, master) = self.terminal(&self.binary)?;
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
        approval.until("Approval code:", self.deadline).await?;
        approval.send(&code)?;
        approval
            .until("Leave it blank to exit:", self.deadline)
            .await?;
        approval.send(&phrase)?;
        approval.until("Approved.", self.deadline).await?;
        request_terminal
            .until("Registration is ready", self.deadline)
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
                self.deadline,
            )
            .await?;
        timeout_at(self.deadline, async {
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

    pub async fn member(
        &self,
        name: &str,
        executable: &Path,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> Result<Member> {
        let directory = self.root().join(name);
        fs::create_dir(&directory)?;
        let control = directory.join("cli.sock");
        let input = UnixListener::bind(directory.join("input.sock"))?;
        let transcript = directory.join("conversation.jsonl");
        let readiness = UnixListener::bind(&control)?;
        let (mut command, master) = self.terminal(executable)?;
        command
            .args(args)
            .envs(env.iter().copied())
            .env("AZAMI_E2E_CONTROL", &control)
            .env("AZAMI_E2E_BINARY", &self.binary)
            .env("AZAMI_E2E_TRANSCRIPT", &transcript)
            .env("AZAMI_E2E_INPUT_EVENT", directory.join("input.sock"))
            .env("AZAMI_E2E_CLAUDE_SOCKET", directory.join("claude.sock"))
            .stdout(fs::File::create(directory.join("stdout.log"))?)
            .stderr(fs::File::create(directory.join("stderr.log"))?);
        if std::env::var("AZAMI_E2E_DROP_INPUT").as_deref() == Ok(name) {
            command.env("AZAMI_E2E_DROP_INPUT", "1");
        }
        let mut child = command.spawn()?;
        let stream = timeout_at(self.deadline, async {
            tokio::select! {
                result = readiness.accept() => result.map(|(stream, _)| stream),
                status = child.wait() => Err(io::Error::other(format!(
                    "{name} exited before opening its CLI: {}", status?
                ))),
            }
        })
        .await
        .map_err(|_| io::Error::other(format!("{name} did not open its CLI")))??;
        let pid = stream
            .peer_cred()?
            .pid()
            .and_then(|pid| u32::try_from(pid).ok())
            .ok_or_else(|| io::Error::other("terminal peer PID is unavailable"))?;
        Ok(Member {
            provider: None,
            session_id: None,
            pid,
            child,
            _terminal: master,
            cli: BufReader::new(stream),
            input,
            transcript,
            deadline: self.deadline,
        })
    }
}

fn stage(source: &Path, destination: PathBuf) -> io::Result<PathBuf> {
    fs::copy(source, &destination)?;
    Ok(destination)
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
    Ok(command)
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
    let ca = params.self_signed(&ca_key)?;
    let issuer = Issuer::new(params, ca_key);
    let key = KeyPair::generate()?;
    let leaf = CertificateParams::new(vec!["localhost".into()])?.signed_by(&key, &issuer)?;
    fs::write(root.join("ca.pem"), ca.pem())?;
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
                            "console ended before {expected:?}: {outcome:?}"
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
    child: Child,
    _terminal: fs::File,
    cli: BufReader<UnixStream>,
    input: UnixListener,
    transcript: PathBuf,
    deadline: Instant,
}

impl Member {
    pub fn with_identity(mut self, provider: &'static str, session_id: String) -> Self {
        self.provider = Some(provider);
        self.session_id = Some(session_id);
        self
    }

    pub fn provider(&self) -> Option<&str> {
        self.provider
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub async fn invoke(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        let output = invoke_peer(&mut self.cli, self.deadline, args, stdin).await?;
        if output["status"] != 0 {
            return Err(io::Error::other(format!("{args:?}: {}", output["stderr"])).into());
        }
        Ok(serde_json::from_str(
            output["stdout"].as_str().unwrap_or(""),
        )?)
    }

    /// Wait for readiness reported by the public window inventory.
    pub async fn await_targets(&mut self, expected: usize) -> Result<()> {
        let deadline = self.deadline.min(Instant::now() + Duration::from_secs(8));
        loop {
            let output = invoke_peer(&mut self.cli, deadline, &["pane", "list"], None).await?;
            let field = if output["status"] == 0 {
                "stdout"
            } else {
                "stderr"
            };
            let report: Value = serde_json::from_str(output[field].as_str().unwrap_or(""))?;
            if output["status"] == 0 {
                if report["result"]["targets"]
                    .as_array()
                    .is_some_and(|targets| targets.len() >= expected)
                {
                    return Ok(());
                }
            } else if report["code"] != "client_unavailable" {
                return Err(io::Error::other(format!("window inventory failed: {report}")).into());
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other(format!(
                    "window inventory did not show {expected} targets: {report}"
                ))
                .into());
            }
        }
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
        let deadline = self.deadline.min(Instant::now() + Duration::from_secs(8));
        timeout_at(deadline, async {
            loop {
                if self.check_input_count(body)? {
                    return Ok(());
                }
                self.input.accept().await?;
            }
        })
        .await
        .map_err(|_| io::Error::other("recorded Message did not reach the conversation"))?
    }

    pub fn check_input_count(&self, body: &str) -> Result<bool> {
        self.input_count_matching(|input| input.contains(body))
    }

    /// Check a one-line payload without counting excerpts in delivery notices.
    pub fn has_input_line(&self, body: &str) -> Result<bool> {
        self.input_count_matching(|input| input.lines().any(|line| line == body))
    }

    fn input_count_matching(&self, matches: impl Fn(&str) -> bool) -> Result<bool> {
        let transcript = match fs::read_to_string(&self.transcript) {
            Ok(transcript) => transcript,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let count = transcript
            .lines()
            .map(serde_json::from_str::<String>)
            .collect::<serde_json::Result<Vec<_>>>()?
            .iter()
            .filter(|text| matches(text))
            .count();
        match count {
            0 => Ok(false),
            1 => Ok(true),
            count => Err(io::Error::other(format!("conversation received {count} copies")).into()),
        }
    }

    pub async fn stop(mut self) -> Result<()> {
        self.child.kill().await?;
        Ok(())
    }
}

pub async fn invoke_peer(
    stream: &mut BufReader<UnixStream>,
    deadline: Instant,
    args: &[&str],
    stdin: Option<&str>,
) -> Result<Value> {
    let mut line = json!({"args":args,"stdin":stdin}).to_string();
    line.push('\n');
    let mut response = String::new();
    timeout_at(deadline, async {
        stream.get_mut().write_all(line.as_bytes()).await?;
        stream.read_line(&mut response).await
    })
    .await
    .map_err(|_| io::Error::other(format!("CLI timed out: {args:?}")))??;
    let output: Value = serde_json::from_str(&response)
        .map_err(|error| io::Error::other(format!("No CLI reply for {args:?}: {error}")))?;
    Ok(output)
}
