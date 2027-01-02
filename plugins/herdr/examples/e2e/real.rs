//! Start the real host in a private local session through its public CLI.

use azami_e2e::{
    Member, Result, World,
    providers::{HostProfileSetup, Provider},
    world::SceneDeadline,
};
use azami_plugin::unix_process::{process_info, worker_effective_uid};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    ffi::OsStr,
    fs, io,
    io::Write as _,
    num::NonZeroU64,
    os::unix::{ffi::OsStrExt as _, fs::FileTypeExt},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::UnixStream,
    process::Command,
    time::{Instant, sleep, timeout_at},
};

/// Stop waiting for fixture processes that do not exit.
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

#[cfg(test)]
fn executable() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt as _;
    let runnable = |path: &Path| {
        path.metadata()
            .is_ok_and(|entry| entry.is_file() && entry.permissions().mode() & 0o111 != 0)
    };
    if let Some(path) = env::var_os("AZAMI_TEST_HERDR").map(PathBuf::from) {
        return runnable(&path).then_some(path);
    }
    env::split_paths(&env::var_os("PATH")?)
        .map(|directory| directory.join("herdr"))
        .find(|path| runnable(path))
}

use azami_e2e::providers::HostedCodexStart;

pub(super) struct Session {
    root: PathBuf,
    fixture: Arc<tempfile::TempDir>,
    codex_start: HostedCodexStart,
    /// Variables that this host passes on from the process that opened it.
    pub(super) inherited: Vec<(&'static str, String)>,
    executable: PathBuf,
    server: Child,
    socket: PathBuf,
    deadline: SceneDeadline,
    foreground_helpers: bool,
    late_session_report: bool,
}

impl Session {
    pub(super) async fn start(executable: &Path, world: &World) -> io::Result<Self> {
        let detection = env::var_os("AZAMI_E2E_HERDR_DETECTION_SOURCE");
        Self::start_in(
            executable,
            world.root_lease(),
            world.deadline.clone(),
            detection.as_deref().map(Path::new),
        )
        .await
    }

    pub(super) async fn start_with_agent_detection(
        executable: &Path,
        world: &World,
    ) -> io::Result<Self> {
        let state = || {
            env::var_os("XDG_STATE_HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
                })
        };
        let detection = env::var_os("AZAMI_E2E_HERDR_DETECTION_SOURCE")
            .map(PathBuf::from)
            .or_else(|| state().map(|state| state.join("herdr/agent-detection/remote")))
            .ok_or_else(|| io::Error::other("cannot locate the Herdr agent detection cache"))?;
        Self::start_in(
            executable,
            world.root_lease(),
            world.deadline.clone(),
            Some(&detection),
        )
        .await
    }

    async fn start_in(
        executable: &Path,
        fixture: Arc<tempfile::TempDir>,
        deadline: SceneDeadline,
        detection: Option<&Path>,
    ) -> io::Result<Self> {
        let executable = executable.canonicalize()?;
        let root = fixture.path().canonicalize()?.join("host");
        fs::create_dir(&root)?;
        for name in ["config", "data", "state", "cache", "runtime"] {
            fs::create_dir(root.join(name))?;
        }
        if let Some(source) = detection {
            let destination = root.join("state/herdr/agent-detection/remote");
            fs::create_dir_all(&destination)?;
            for name in ["claude.toml", "codex.toml"] {
                fs::copy(source.join(name), destination.join(name))?;
            }
            let config = root.join("config/herdr");
            fs::create_dir_all(&config)?;
            fs::write(
                config.join("config.toml"),
                "[update]\nversion_check = false\nmanifest_check = false\n",
            )?;
        }
        write_codex_first_input_hook(&root, &executable)?;
        Self::start_server(executable, root, fixture, deadline).await
    }

    pub(super) async fn attach(executable: &Path, world: World) -> Result<(World, Rc<Self>)> {
        let host = Rc::new(Self::start(executable, &world).await?);
        host.enable_worker(&world)?;
        let owner = Rc::downgrade(&host);
        let world =
            world.with_member_launcher(Box::new(move |world, provider, name, environment| {
                let owner = owner.clone();
                Box::pin(async move {
                    let host = owner
                        .upgrade()
                        .ok_or_else(|| io::Error::other("the terminal host was stopped"))?;
                    let pane = host.workspace_pane(world.root()).await?;
                    host.invoke(&["pane", "rename", &pane, name]).await?;
                    if world.agents() == azami_e2e::world::AgentMode::Real {
                        if !environment.is_empty() {
                            return Err(io::Error::other(
                                "the real hosted agent does not support substitute controls",
                            )
                            .into());
                        }
                        return host
                            .start_real_member(world, provider, name, &pane, false)
                            .await;
                    }
                    let launch = |command| -> std::pin::Pin<
                        Box<dyn std::future::Future<Output = Result<()>> + '_>,
                    > {
                        Box::pin(host.launch_substitute(&pane, command))
                    };
                    provider
                        .start_in_with(world, name, &launch, environment)
                        .await
                })
            }));
        Ok((world, host))
    }

    async fn start_server(
        executable: PathBuf,
        root: PathBuf,
        fixture: Arc<tempfile::TempDir>,
        deadline: SceneDeadline,
    ) -> io::Result<Self> {
        let log = fs::File::options()
            .create(true)
            .append(true)
            .open(root.join("server.log"))?;
        let server = command_at(&root, &executable)
            .into_std()
            .arg("server")
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        let mut session = Self {
            root,
            fixture,
            executable,
            server,
            socket: PathBuf::new(),
            codex_start: HostedCodexStart::default(),
            inherited: Vec::new(),
            deadline,
            foreground_helpers: false,
            late_session_report: false,
        };
        session.socket = session.wait_ready().await?;
        Ok(session)
    }

    pub(super) fn with_codex_start(mut self, start: HostedCodexStart) -> Self {
        self.codex_start = start;
        self
    }

    pub(super) fn with_foreground_helpers(mut self) -> Self {
        self.foreground_helpers = true;
        self
    }

    /// Leave it to the scene to tell Herdr which conversation a Claude Code window holds.
    pub(super) fn with_late_session_report(mut self, late: bool) -> Self {
        self.late_session_report = late;
        self
    }

    pub(super) fn socket(&self) -> &Path {
        &self.socket
    }

    pub(super) async fn invoke(&self, args: &[&str]) -> io::Result<Value> {
        let output = self.output(args).await?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "Herdr {args:?} exited {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        if output.stdout.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&output.stdout).map_err(|error| {
            io::Error::other(format!("Herdr {args:?} returned invalid JSON: {error}"))
        })
    }

    pub(super) async fn workspace_pane(&self, directory: &Path) -> io::Result<String> {
        let directory = directory
            .to_str()
            .ok_or_else(|| io::Error::other("fixture path is not UTF-8"))?;
        let workspace = self
            .invoke(&["workspace", "create", "--cwd", directory, "--no-focus"])
            .await?;
        workspace["result"]["root_pane"]["pane_id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other("workspace creation omitted its pane ID"))
    }

    pub(super) async fn start_member(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        pane: &str,
    ) -> Result<Member> {
        self.launch_member(world, provider, name, pane, None).await
    }

    async fn launch_member(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        pane: &str,
        session: Option<&str>,
    ) -> Result<Member> {
        let launch = |mut command: Command| -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + '_>> {
            if self.foreground_helpers && provider.terminal_agent() == "claude" && name.starts_with("main-a-") {
                command.env("AZAMI_E2E_FOREGROUND_HELPER", world.root().join(name).join("caffeinate"));
            }
            Box::pin(self.launch_substitute(pane, command))
        };
        let member = match session {
            Some(session) => {
                provider
                    .start_in_session(world, name, &launch, session)
                    .await?
            }
            None => {
                provider
                    .start_in_with_codex_start(world, name, &launch, self.codex_start)
                    .await?
            }
        };
        if matches!(
            self.codex_start,
            HostedCodexStart::Resume | HostedCodexStart::Ordinary
        ) && provider.hosted_substitute_resumes()
        {
            // This substitute resumes an existing conversation without sending a prompt.
            let session = member
                .session_id()
                .ok_or_else(|| io::Error::other("missing resumed substitute conversation"))?;
            self.report_substitute_session(pane, provider, session)
                .await?;
        }
        Ok(member)
    }

    /// Start a window in `terminal` whose environment names another pane.
    pub(super) async fn start_member_inside(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        terminal: &str,
        pane: &str,
    ) -> Result<Member> {
        let launch = |command: Command| -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<()>> + '_>,
        > { Box::pin(self.launch(terminal, command)) };
        provider
            .start_in_with(world, name, &launch, &[("HERDR_PANE_ID", pane)])
            .await
    }

    pub(super) async fn start_ordinary_codex_with_held_pickup(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        pane: &str,
        prefix: &str,
    ) -> Result<(Member, Box<dyn azami_e2e::providers::HeldTurn>)> {
        let launch = |command: Command| -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<()>> + '_>,
        > { Box::pin(self.launch_substitute(pane, command)) };
        let (member, gate) = provider
            .start_in_ordinary_codex_with_held_pickup(world, name, &launch, prefix)
            .await?;
        let session = member
            .session_id()
            .ok_or_else(|| io::Error::other("missing ordinary Codex substitute conversation"))?;
        self.report_substitute_session(pane, provider, session)
            .await?;
        Ok((member, gate))
    }

    pub(super) async fn report_substitute_session(
        &self,
        pane: &str,
        provider: &Provider,
        session: &str,
    ) -> io::Result<()> {
        let agent = provider.terminal_agent();
        let source = format!("herdr:{agent}");
        self.invoke(&[
            "pane",
            "report-agent-session",
            pane,
            "--source",
            &source,
            "--agent",
            agent,
            "--agent-session-id",
            session,
            "--session-start-source",
            "startup",
        ])
        .await
        .map(drop)
    }

    pub(super) async fn resume_member(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        pane: &str,
        session: &str,
    ) -> Result<Member> {
        self.launch_member(world, provider, name, pane, Some(session))
            .await
    }

    pub(super) async fn launch_substitute(&self, pane: &str, mut command: Command) -> Result<()> {
        // Claude 2.1.358 reports at SessionStart before Herdr 0.9.5 detects the agent.
        // See docs/experiments/herdr/claude-initial-adoption.md; recheck this order with --real.
        let launch_value = |name: &str| {
            command.as_std().get_envs().find_map(|(key, value)| {
                (key == name)
                    .then_some(value)
                    .flatten()
                    .and_then(OsStr::to_str)
            })
        };
        if let Some(session) =
            launch_value("CLAUDE_CODE_SESSION_ID").filter(|_| !self.late_session_report)
        {
            let source = launch_value("AZAMI_E2E_CLAUDE_SESSION_SOURCE")
                .ok_or_else(|| io::Error::other("missing Claude fixture SessionStart source"))?;
            self.invoke(&[
                "pane",
                "report-agent-session",
                pane,
                "--source",
                "herdr:claude",
                "--agent",
                "claude",
                "--agent-session-id",
                session,
                "--session-start-source",
                source,
            ])
            .await?;
        }
        command.env(
            "AZAMI_E2E_CODEX_FIRST_INPUT_HOOK",
            self.root.join("codex-first-input.sh"),
        );
        self.launch(pane, command).await
    }

    pub(super) async fn launch(&self, pane: &str, command: Command) -> Result<()> {
        let command = command.as_std();
        // The host joins pane-run arguments into shell text. Put the command
        // in a fixture file so the shell sees one quoted word per argument.
        let mut launcher = tempfile::Builder::new()
            .prefix("pane-launch-")
            .tempfile_in(&self.root)?;
        if let Some(directory) = command.get_current_dir() {
            write!(launcher, "cd")?;
            write_shell_word(&mut launcher, directory.as_os_str())?;
            writeln!(launcher, " || exit")?;
        }
        write!(launcher, "exec /usr/bin/env -i HERDR_ENV=1")?;
        write_shell_word(&mut launcher, OsStr::new(&format!("HERDR_PANE_ID={pane}")))?;
        write_shell_word(
            &mut launcher,
            OsStr::new(&format!("HERDR_SOCKET_PATH={}", self.socket().display())),
        )?;
        for (name, value) in &self.inherited {
            write_shell_word(&mut launcher, OsStr::new(&format!("{name}={value}")))?;
        }
        for (name, value) in command.get_envs() {
            if let Some(value) = value {
                let mut entry = name.to_owned();
                entry.push("=");
                entry.push(value);
                write_shell_word(&mut launcher, &entry)?;
            }
        }
        write_shell_word(&mut launcher, command.get_program())?;
        for argument in command.get_args() {
            write_shell_word(&mut launcher, argument)?;
        }
        writeln!(launcher)?;
        let (_, script) = launcher.keep()?;
        let mut launch = b"/bin/sh".to_vec();
        write_shell_word(&mut launch, script.as_os_str())?;
        let launch = String::from_utf8(launch)?;
        let output = timeout_at(
            self.deadline.at(),
            command_at(&self.root, &self.executable)
                .args(["pane", "run", pane, &launch])
                .output(),
        )
        .await??;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "Herdr pane run: {}",
                String::from_utf8_lossy(&output.stderr)
            ))
            .into());
        }
        Ok(())
    }

    pub(super) fn enable_worker(&self, world: &World) -> io::Result<()> {
        let config = world.root().join("config");
        fs::create_dir_all(config.join("azami"))?;
        fs::create_dir_all(config.join("herdr"))?;
        fs::write(
            config.join("azami/config.toml"),
            format!(
                "version = 1\n[plugins.herdr.worker]\nenabled = true\nsocket = {}\n",
                json!(self.socket())
            ),
        )?;
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("popup/herdr-plugin.toml")
            .canonicalize()?;
        fs::write(
            config.join("herdr/plugins.json"),
            json!([{"plugin_id": "azami", "manifest_path": manifest, "enabled": true}]).to_string(),
        )
    }

    pub(super) async fn finish(host: Rc<Self>, world: World) -> Result<()> {
        let stop = Rc::into_inner(host)
            .ok_or_else(|| io::Error::other("a launcher still holds the terminal host"))?
            .stop()
            .await;
        let finish = world.finish().await;
        stop?;
        finish
    }

    pub(super) async fn stop(mut self) -> io::Result<()> {
        tokio::task::spawn_blocking(move || self.shutdown())
            .await
            .map_err(io::Error::other)?
    }

    fn shutdown(&mut self) -> io::Result<()> {
        if self.server.try_wait()?.is_some() {
            return Ok(());
        }
        let descendants = OwnedProcesses::descendants(self.server.id());
        // The scene deadline may already have expired. Stop the host normally
        // before reaping descendants that escaped its terminal groups.
        let stopped = if self.socket.is_empty() {
            Ok(())
        } else {
            self.stop_terminals()
        };
        let server = (|| {
            if self.server.try_wait()?.is_none() {
                self.server.kill()?;
                self.server.wait()?;
            }
            Ok(())
        })();
        let children = descendants.and_then(OwnedProcesses::reap);
        stopped.and(server).and(children)
    }

    fn stop_terminals(&mut self) -> io::Result<()> {
        let deadline = std::time::Instant::now() + HANG_GUARD;
        let mut stop = command_at(&self.root, &self.executable)
            .into_std()
            .args(["server", "stop"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let result = (|| loop {
            if let Some(status) = stop.try_wait()? {
                if !status.success() {
                    break Err(io::Error::other(format!(
                        "isolated Herdr stop exited {status}"
                    )));
                }
                if let Some(exit) = self.server.try_wait()? {
                    break if exit.success() && !self.socket.exists() {
                        Ok(())
                    } else {
                        Err(io::Error::other("isolated Herdr did not close its socket"))
                    };
                }
            }
            if std::time::Instant::now() >= deadline {
                break Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "isolated Herdr stop timed out",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        })();
        if result.is_err() {
            let _ = stop.kill();
            let _ = stop.wait();
        }
        result
    }

    pub(super) fn disable_agent_resume_on_restore(&self) -> io::Result<()> {
        let config = self.root.join("config/herdr");
        fs::create_dir_all(&config)?;
        // Restore shells so the headless scene can explicitly resume its substitute agents.
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(config.join("config.toml"))?
            .write_all(b"\n[session]\nresume_agents_on_restore = false\n")
    }

    pub(super) fn prepare_automatic_resume(&self, providers: [&Provider; 2]) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt as _;
        let bin = self.root.join("bin");
        fs::create_dir(&bin)?;
        for provider in providers {
            let launcher = bin.join(provider.terminal_agent());
            // Herdr supplies the original conversation to the fixture in its normal resume argv.
            fs::write(&launcher, b"#!/bin/sh\nprintf 'azami-resumed:%s\\n' \"$2\"\nIFS= read -r launch || exit 1\nexec /bin/sh -c \"$launch\"\n")?;
            fs::set_permissions(launcher, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    pub(super) fn attach_screen(&self, world: &World) -> Result<tokio::process::Child> {
        let (mut client, mut output) = world.terminal(Path::new("/bin/sh"))?;
        let settings = command_at(&self.root, &self.executable);
        client.current_dir(&self.root).env_clear().envs(
            settings
                .as_std()
                .get_envs()
                .filter_map(|(name, value)| Some((name, value?))),
        );
        let child = client
            .args(["-c", "stty rows 42 cols 120 && exec \"$@\"", "sh"])
            .arg(&self.executable)
            .args(settings.as_std().get_args())
            .spawn()?;
        tokio::task::spawn_blocking(move || io::copy(&mut output, &mut io::sink()));
        Ok(child)
    }

    /// Wait until Herdr itself lists the agent and its conversation in this pane.
    pub(super) async fn detected_agent(&self, pane: &str) -> io::Result<()> {
        timeout_at(self.deadline.at(), async {
            let mut probes = tokio::time::interval(Duration::from_millis(20));
            loop {
                probes.tick().await;
                let shown = self.invoke(&["pane", "get", pane]).await?;
                let row = &shown["result"]["pane"];
                if row["agent"].is_string() && row["agent_session"].is_object() {
                    return Ok(());
                }
            }
        })
        .await?
    }

    pub(super) async fn restored_process(&self, pane: &str, session: &str) -> io::Result<Value> {
        let args = ["pane", "process-info", "--pane", pane];
        if !self.root.join("bin").is_dir() {
            return self.invoke(&args).await;
        }
        let marker = format!("azami-resumed:{session}");
        timeout_at(self.deadline.at(), async {
            let mut probes = tokio::time::interval(Duration::from_millis(20));
            loop {
                probes.tick().await;
                match self.invoke(&args).await {
                    Ok(process) => {
                        self.invoke(&["pane", "wait-output", pane, "--match", &marker])
                            .await?;
                        return Ok(process);
                    }
                    Err(error) if error.to_string().contains("pane_not_found") => {}
                    Err(error) => return Err(error),
                }
            }
        })
        .await?
    }

    pub(super) async fn restart(self) -> Result<Self> {
        self.restart_after(async { Ok(()) }).await
    }

    /// Run one step while the host is down, as when another service starts first.
    pub(super) async fn restart_after(
        self,
        step: impl Future<Output = Result<()>>,
    ) -> Result<Self> {
        let executable = self.executable.clone();
        let root = self.root.clone();
        let fixture = self.fixture.clone();
        let deadline = self.deadline.clone();
        self.stop().await?;
        step.await?;
        Ok(Self::start_server(executable, root, fixture, deadline).await?)
    }

    pub(super) async fn output(&self, args: &[&str]) -> io::Result<std::process::Output> {
        timeout_at(
            self.deadline.at(),
            command_at(&self.root, &self.executable).args(args).output(),
        )
        .await?
    }

    async fn wait_ready(&mut self) -> io::Result<PathBuf> {
        loop {
            if let Some(status) = self.server.try_wait()? {
                return Err(io::Error::other(format!("isolated Herdr exited {status}")));
            }
            let output = self.output(&["status", "server", "--json"]).await?;
            if output.status.success() {
                let status: Value =
                    serde_json::from_slice(&output.stdout).map_err(io::Error::other)?;
                if status["running"] == true {
                    let socket = status["socket"].as_str().ok_or_else(|| {
                        io::Error::other("Herdr readiness omitted its socket path")
                    })?;
                    let socket = Path::new(socket).canonicalize()?;
                    if !socket.starts_with(&self.root)
                        || !socket.metadata()?.file_type().is_socket()
                    {
                        return Err(io::Error::other(
                            "Herdr selected a socket outside its fixture",
                        ));
                    }
                    return Ok(socket);
                }
            }
            timeout_at(self.deadline.at(), sleep(Duration::from_millis(20))).await?;
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            eprintln!("isolated Herdr cleanup: {error}");
        }
    }
}

struct OwnedProcesses {
    uid: u32,
    processes: Vec<(Pid, NonZeroU64)>,
}

impl OwnedProcesses {
    fn descendants(root: u32) -> io::Result<Self> {
        let uid = worker_effective_uid().ok_or_else(|| io::Error::other("missing fixture UID"))?;
        let list = std::process::Command::new("/bin/ps")
            .args(["-ax", "-o", "pid=,ppid="])
            .output()?;
        if !list.status.success() {
            return Err(io::Error::other("could not list fixture descendants"));
        }
        let mut children = BTreeMap::<u32, Vec<Pid>>::new();
        for line in String::from_utf8_lossy(&list.stdout).lines() {
            let mut fields = line.split_whitespace();
            let pid = fields
                .next()
                .and_then(|field| field.parse().ok())
                .and_then(Pid::from_raw);
            let parent = fields.next().and_then(|field| field.parse().ok());
            if let (Some(pid), Some(parent)) = (pid, parent) {
                children.entry(parent).or_default().push(pid);
            }
        }
        let mut parents = vec![root];
        let mut processes = Vec::new();
        while let Some(parent) = parents.pop() {
            for pid in children.remove(&parent).unwrap_or_default() {
                if let Some(info) = process_info(pid.as_raw_pid().cast_unsigned())
                    && info.uid == uid
                    && info.parent == parent
                    && !info.exited
                {
                    processes.push((pid, info.generation));
                    parents.push(pid.as_raw_pid().cast_unsigned());
                }
            }
        }
        Ok(Self { uid, processes })
    }

    fn alive(&self, pid: Pid, generation: NonZeroU64) -> bool {
        process_info(pid.as_raw_pid().cast_unsigned()).is_some_and(|info| {
            info.uid == self.uid && info.generation == generation && !info.exited
        })
    }

    fn reap(self) -> io::Result<()> {
        let mut result: io::Result<()> = Ok(());
        for &(pid, generation) in self.processes.iter().rev() {
            if self.alive(pid, generation)
                && let Err(error) = kill_process(pid, Signal::KILL)
                && error != rustix::io::Errno::SRCH
            {
                result = Err(error.into());
            }
        }
        result?;
        let deadline = std::time::Instant::now() + HANG_GUARD;
        while self
            .processes
            .iter()
            .any(|&(pid, generation)| self.alive(pid, generation))
        {
            if std::time::Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "fixture descendants did not exit",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}

fn write_shell_word(mut output: impl io::Write, word: &OsStr) -> io::Result<()> {
    output.write_all(b" '")?;
    for byte in word.as_bytes() {
        if *byte == b'\'' {
            output.write_all(b"'\\''")?;
        } else {
            output.write_all(std::slice::from_ref(byte))?;
        }
    }
    output.write_all(b"'")
}

fn command_at(root: &Path, executable: &Path) -> Command {
    let mut command = Command::new(executable);
    command
        .kill_on_drop(true)
        .env_clear()
        .current_dir(root)
        .env("HOME", root)
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", root.join("bin").display()),
        )
        .env("SHELL", "/bin/sh")
        .env("TERM", "xterm-256color")
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .args(["--session", "azami-e2e"]);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn prompt_detection_uses_the_scene_deadline() -> Result<()> {
        let root = tempfile::Builder::new().prefix("aze-").tempdir_in("/tmp")?;
        let socket = root.path().join("herdr.sock");
        let _listener = tokio::net::UnixListener::bind(&socket)?;
        let expires = Instant::now() + Duration::from_secs(1);
        let deadline = SceneDeadline::from(expires);

        let error = send_prompt(
            root.path(),
            &root.path().join("herdr"),
            &socket,
            "fixture-pane",
            "fixture prompt",
            &deadline,
        )
        .await
        .unwrap_err();

        assert_eq!(
            error.downcast_ref::<io::Error>().map(io::Error::kind),
            Some(io::ErrorKind::TimedOut),
            "{error}"
        );
        assert_eq!(deadline.at(), expires);
        Ok(())
    }

    #[tokio::test]
    async fn private_session_cleans_up_after_scene_error_and_timeout() -> Result<()> {
        use rustix::process::test_kill_process;

        let Some(executable) = executable() else {
            eprintln!("SKIP: the isolated fixture test requires Herdr");
            return Ok(());
        };
        let mut failures = Vec::new();
        for ending in ["success", "error", "timeout"] {
            let root = Arc::new(tempfile::Builder::new().prefix("aze-").tempdir_in("/tmp")?);
            let path = root.path().to_owned();
            let deadline = Instant::now() + Duration::from_secs(8);
            let mut session =
                Session::start_in(&executable, root.clone(), deadline.into(), None).await?;
            let pane = session.workspace_pane(&path).await?;
            let ready = path.join("ready");
            let detached = path.join("detached");
            let mut agent = Command::new("/bin/sh");
            agent.args([
                "-c",
                "trap '' HUP TERM; \"$1\" --ignored --exact real::tests::detached_fixture_agent & echo $$ > \"$2\"; wait",
                "fixture-agent",
            ]);
            agent
                .arg(env::current_exe()?)
                .arg(&ready)
                .env("AZAMI_E2E_DETACHED_PID", &detached);
            session.launch(&pane, agent).await?;
            let mut pids = Vec::new();
            for marker in [ready, detached] {
                let pid = timeout_at(deadline, async {
                    let mut observe = tokio::time::interval(Duration::from_millis(10));
                    loop {
                        if let Ok(value) = fs::read_to_string(&marker)
                            && let Ok(pid) = value.trim().parse()
                            && let Some(pid) = Pid::from_raw(pid)
                        {
                            break pid;
                        }
                        observe.tick().await;
                    }
                })
                .await?;
                assert!(test_kill_process(pid).is_ok(), "fixture agent never ran");
                pids.push(pid);
            }
            // A host can outlive the World that originally owned the directory.
            drop(root);
            let shutdown = match ending {
                "success" => session.stop().await,
                "timeout" => {
                    session.deadline = Instant::now().into();
                    assert!(
                        timeout_at(session.deadline.at(), std::future::pending::<()>())
                            .await
                            .is_err()
                    );
                    session.stop().await
                }
                _ => {
                    // An early scene error drops the host before explicit shutdown.
                    drop(session);
                    Ok(())
                }
            };
            let gone = timeout_at(Instant::now() + Duration::from_secs(1), async {
                let mut observe = tokio::time::interval(Duration::from_millis(10));
                while pids.iter().any(|pid| {
                    process_info(pid.as_raw_pid().cast_unsigned()).is_some_and(|info| !info.exited)
                }) {
                    observe.tick().await;
                }
            })
            .await
            .is_ok();
            eprintln!(
                "{ending}: shutdown={shutdown:?}, pane exited={gone}, root removed={}",
                !path.exists()
            );
            if !gone {
                for pid in pids {
                    let _ = kill_process(pid, Signal::KILL);
                }
            }
            if shutdown.is_err() || !gone || path.exists() {
                failures.push(ending);
            }
        }
        assert!(failures.is_empty(), "fixture cleanup failed: {failures:?}");
        Ok(())
    }

    #[test]
    #[ignore = "spawned by the isolated Herdr cleanup regression"]
    fn detached_fixture_agent() {
        let Some(pid_file) = env::var_os("AZAMI_E2E_DETACHED_PID") else {
            return;
        };
        let pid = rustix::process::setsid().unwrap();
        fs::write(pid_file, pid.as_raw_pid().to_string()).unwrap();
        std::thread::park_timeout(Duration::from_secs(30));
    }

    #[tokio::test]
    async fn private_real_session_can_move_and_close_the_same_pane() {
        let Some(executable) = executable() else {
            eprintln!("SKIP: the isolated fixture test requires Herdr");
            return;
        };
        let root = Arc::new(tempfile::tempdir_in("/tmp").unwrap());
        let deadline = Instant::now() + Duration::from_secs(15);
        let session = Session::start_in(&executable, root.clone(), deadline.into(), None)
            .await
            .unwrap();
        assert!(
            session
                .socket()
                .starts_with(root.path().canonicalize().unwrap())
        );
        let directory = root.path().to_str().unwrap();
        let created = session
            .invoke(&["workspace", "create", "--cwd", directory, "--no-focus"])
            .await
            .unwrap();
        let pane = created["result"]["root_pane"]["pane_id"].as_str().unwrap();
        let first = session.invoke(&["pane", "get", pane]).await.unwrap();
        session
            .invoke(&["pane", "move", pane, "--new-workspace", "--no-focus"])
            .await
            .unwrap();
        let moved = session.invoke(&["pane", "get", pane]).await.unwrap();
        let moved_pane = &moved["result"]["pane"];
        let moved_id = moved_pane["pane_id"].as_str().unwrap();
        assert_ne!(moved_id, pane, "the public pane ID follows its workspace");
        let terminal = first["result"]["pane"]["terminal_id"]
            .as_str()
            .expect("original terminal ID");
        assert_eq!(
            moved_pane["terminal_id"], terminal,
            "the same terminal moved"
        );
        assert_ne!(
            moved["result"]["pane"]["workspace_id"],
            first["result"]["pane"]["workspace_id"]
        );
        session.invoke(&["pane", "close", moved_id]).await.unwrap();
        assert!(session.invoke(&["pane", "get", moved_id]).await.is_err());
        session.stop().await.unwrap();
    }

    #[tokio::test]
    async fn private_real_server_restores_the_workspace_after_restart() {
        let Some(executable) = executable() else {
            eprintln!("SKIP: the isolated fixture test requires Herdr");
            return;
        };
        let directory = Arc::new(tempfile::tempdir_in("/tmp").unwrap());
        let deadline = Instant::now() + Duration::from_secs(15);
        let session = Session::start_in(&executable, directory.clone(), deadline.into(), None)
            .await
            .unwrap();
        let pane = session.workspace_pane(directory.path()).await.unwrap();
        session
            .invoke(&["pane", "rename", &pane, "before-restart"])
            .await
            .unwrap();
        let old_process = session
            .invoke(&["pane", "process-info", "--pane", &pane])
            .await
            .unwrap();
        let old_pane = session.invoke(&["pane", "get", &pane]).await.unwrap();
        let root = session.root.clone();
        session.stop().await.unwrap();
        let session = Session::start_server(
            executable.canonicalize().unwrap(),
            root,
            directory,
            deadline.into(),
        )
        .await
        .unwrap();
        let after = session.invoke(&["pane", "get", &pane]).await.unwrap();
        assert_eq!(after["result"]["pane"]["label"], "before-restart");
        let restored = after["result"]["pane"]["pane_id"].as_str().unwrap();
        let new_process = session
            .invoke(&["pane", "process-info", "--pane", restored])
            .await
            .unwrap();
        println!(
            "Herdr restart kept terminal ID: {}; kept shell process: {}",
            after["result"]["pane"]["terminal_id"] == old_pane["result"]["pane"]["terminal_id"],
            new_process["result"]["process_info"]["shell_pid"]
                == old_process["result"]["process_info"]["shell_pid"],
        );
        println!("Herdr restart pane ID: {pane} -> {restored}, process info: {new_process}");
        session
            .invoke(&[
                "pane",
                "run",
                restored,
                "printf '%s%s\\n' restored- fixture-shell",
            ])
            .await
            .unwrap();
        session
            .invoke(&[
                "pane",
                "wait-output",
                restored,
                "--match",
                "restored-fixture-shell",
                "--timeout",
                "1000",
            ])
            .await
            .unwrap();
        session.stop().await.unwrap();
    }
}

impl Session {
    async fn install_agent_integration(&self, agent: &str, profile: PathBuf) -> Result<()> {
        let output = timeout_at(
            self.deadline.at(),
            command_at(&self.root, &self.executable)
                .env("CLAUDE_CONFIG_DIR", &profile)
                .env("CODEX_HOME", &profile)
                .args(["integration", "install", agent])
                .output(),
        )
        .await??;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "Herdr integration install {agent}: {}",
                String::from_utf8_lossy(&output.stderr)
            ))
            .into());
        }
        Ok(())
    }

    pub(super) async fn start_real_member(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        pane: &str,
        direct: bool,
    ) -> Result<Member> {
        self.start_real_member_using(world, provider, name, pane, direct, false)
            .await
    }

    pub(super) async fn start_real_member_using(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        pane: &str,
        direct: bool,
        shared_codex: bool,
    ) -> Result<Member> {
        self.launch_real_member(world, provider, name, pane, (direct, shared_codex), None)
            .await
    }

    pub(super) async fn resume_real_codex(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        pane: &str,
        session: &str,
    ) -> Result<Member> {
        self.launch_real_member(world, provider, name, pane, (true, true), Some(session))
            .await
    }

    pub(super) async fn resume_real_claude(
        &self,
        world: &World,
        provider: &Provider,
        original_name: &str,
        pane: &str,
        session: &str,
    ) -> Result<Member> {
        self.launch_real_member(
            world,
            provider,
            original_name,
            pane,
            (false, false),
            Some(session),
        )
        .await
    }

    async fn launch_real_member(
        &self,
        world: &World,
        provider: &Provider,
        name: &str,
        pane: &str,
        (direct, shared_codex): (bool, bool),
        session: Option<&str>,
    ) -> Result<Member> {
        let directory = world.root().canonicalize()?.join(name);
        if session.is_none() || shared_codex {
            fs::create_dir(&directory)?;
        }
        let setup: &HostProfileSetup<'_> =
            &|profile| Box::pin(self.install_agent_integration(provider.terminal_agent(), profile));
        let direct = direct && !(shared_codex && env::var_os("AZAMI_E2E_MANAGED_RESUME").is_some());
        let mut launch = if shared_codex {
            provider
                .prepare_shared_codex_host(world, &directory, direct, setup)
                .await?
        } else if let Some(session) = session {
            provider
                .prepare_resumed_claude_host(world, &directory, session, setup)
                .await?
        } else {
            provider
                .prepare_host(world, &directory, direct, setup)
                .await?
        };
        if let Some(session) = session.filter(|_| shared_codex) {
            launch.command.args(["resume", session]);
        }
        self.launch(pane, launch.command).await?;
        let readiness_deadline = if direct && env::var_os("AZAMI_E2E_COLD_WINDOW_MODAL").is_some() {
            self.deadline
                .at()
                .min(Instant::now() + Duration::from_secs(8))
        } else {
            self.deadline.at()
        };
        let screen = timeout_at(readiness_deadline, async {
            loop {
                let output = self
                    .output(&["pane", "read", pane, "--source", "visible"])
                    .await?;
                let visible = String::from_utf8_lossy(&output.stdout);
                if launch.ready.iter().any(|text| visible.contains(text)) {
                    return Ok::<_, io::Error>(());
                }
                if visible.contains("agent_launch_failed")
                    || visible.contains("Operation not permitted")
                {
                    return Err(io::Error::other(format!(
                        "real agent failed to start: {visible}"
                    )));
                }
            }
        })
        .await;
        if !matches!(screen, Ok(Ok(()))) {
            let latest = self
                .output(&["pane", "read", pane, "--source", "visible"])
                .await
                .ok();
            return Err(io::Error::other(format!(
                "real agent window {name} did not start: {screen:?}; {latest:?}"
            ))
            .into());
        }
        let process = self
            .invoke(&["pane", "process-info", "--pane", pane])
            .await?;
        let pid = process["result"]["process_info"]["shell_pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok())
            .ok_or_else(|| io::Error::other(format!("missing pane process: {process}")))?;
        let (root, executable, socket, pane) = (
            self.root.clone(),
            self.executable.clone(),
            self.socket.clone(),
            pane.to_owned(),
        );
        let deadline = self.deadline.clone();
        let prompt_deadline = deadline.clone();
        let conversation = azami_e2e::real::RealConversation::new(
            launch.profile,
            launch.inputs,
            launch.model,
            launch.control,
            Box::new(move |text| {
                let (root, executable, socket, pane) = (
                    root.clone(),
                    executable.clone(),
                    socket.clone(),
                    pane.clone(),
                );
                let deadline = prompt_deadline.clone();
                Box::pin(async move {
                    send_prompt(&root, &executable, &socket, &pane, &text, &deadline).await
                })
            }),
            deadline,
        )
        .with_turn_completion(launch.finish_turn)
        .with_input_timeout(launch.input_timeout);
        Ok(provider.external_conversation(conversation, pid, name.to_owned(), world))
    }

    pub(super) async fn await_reported_agent(&self, pane: &str, agent: &str) -> io::Result<()> {
        await_agent_detection(
            &self.root,
            &self.executable,
            &self.socket,
            pane,
            Some(agent),
        )
        .await
    }

    pub(super) async fn submit_prompt(&self, pane: &str, text: &str) -> Result<()> {
        send_prompt(
            &self.root,
            &self.executable,
            &self.socket,
            pane,
            text,
            &self.deadline,
        )
        .await
    }
}

async fn send_prompt(
    root: &Path,
    executable: &Path,
    socket: &Path,
    pane: &str,
    text: &str,
    deadline: &SceneDeadline,
) -> Result<()> {
    timeout_at(
        deadline.at(),
        await_agent_detection(root, executable, socket, pane, None),
    )
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "Herdr agent detection timed out"))??;
    deadline
        .official_fixture_prompt(async {
            let output = command_at(root, executable)
                .args(["agent", "prompt", pane, text])
                .output()
                .await?;
            if !output.status.success() {
                return Err(io::Error::other(format!(
                    "Herdr agent prompt failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                ))
                .into());
            }
            Ok(())
        })
        .await
}

async fn await_agent_detection(
    root: &Path,
    executable: &Path,
    socket: &Path,
    pane: &str,
    expected: Option<&str>,
) -> io::Result<()> {
    // Subscribe before the first read so detection between the read and wait is retained.
    let mut events = UnixStream::connect(socket).await?;
    let subscribe = json!({
        "id": "prompt-ready",
        "method": "events.subscribe",
        "params": {"subscriptions": [{"type": "pane.agent_detected"}, {"type": "pane.updated"}]},
    });
    events
        .write_all(format!("{subscribe}\n").as_bytes())
        .await?;
    let mut events = BufReader::new(events).lines();
    let next_frame = |line: Option<String>| -> io::Result<Value> {
        let line = line.ok_or_else(|| io::Error::other("Herdr detection events disconnected"))?;
        serde_json::from_str(&line).map_err(io::Error::other)
    };
    let subscribed = next_frame(events.next_line().await?)?;
    if subscribed["result"]["type"] != "subscription_started" {
        return Err(io::Error::other(format!(
            "Herdr detection subscription failed: {subscribed}"
        )));
    }
    loop {
        let status = command_at(root, executable)
            .args(["agent", "get", pane])
            .output()
            .await?;
        if status.status.success() {
            let Some(expected) = expected else {
                return Ok(());
            };
            let reply: Value = serde_json::from_slice(&status.stdout).map_err(io::Error::other)?;
            if reply["result"]["agent"]["agent"] == expected {
                return Ok(());
            }
        } else {
            let failure = String::from_utf8_lossy(&status.stderr);
            let error: Value = serde_json::from_str(&failure)
                .map_err(|_| io::Error::other(format!("Herdr agent get failed: {failure}")))?;
            if error["error"]["code"] != "agent_not_found" {
                return Err(io::Error::other(format!("Herdr agent get failed: {error}")));
            }
        }
        loop {
            let frame = next_frame(events.next_line().await?)?;
            let data = &frame["data"];
            if frame["error"]["code"] == "events_lost"
                || data["pane_id"] == pane
                || data["pane"]["pane_id"] == pane
            {
                break;
            }
        }
    }
}

fn write_codex_first_input_hook(root: &Path, herdr: &Path) -> io::Result<()> {
    // Codex 0.180.0 on Herdr 0.9.5 first reports after input, alongside a pane update.
    // See docs/experiments/herdr/idle-agent-session-registration.md; recheck with --real.
    let mut hook = fs::File::create(root.join("codex-first-input.sh"))?;
    writeln!(hook, "set -eu")?;
    writeln!(hook, r#"test -S "${{HERDR_SOCKET_PATH:?}}""#)?;
    write_shell_word(&mut hook, herdr.as_os_str())?;
    writeln!(
        hook,
        r#" pane report-agent-session "$HERDR_PANE_ID" --source herdr:codex --agent codex --session-start-source startup --agent-session-id "$1""#,
    )?;
    writeln!(hook, r#"printf '\033]2;Codex conversation\007' > /dev/tty"#)
}
