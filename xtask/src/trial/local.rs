use super::processes::{Cleanup, INTERRUPTED, Processes, SIGNAL_COUNT, signals};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};
use thiserror::Error;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, TrialError>;
type Environment = BTreeMap<OsString, OsString>;

#[derive(Debug, Error)]
enum TrialError {
    #[error("trial_tool_missing: {0}; install the checkout prerequisites and Herdr, then retry")]
    Tool(&'static str),
    #[error("trial_stage_failed: {0}; child output was withheld to protect credentials")]
    Stage(&'static str),
    #[error("trial_io_failed: could not prepare or inspect private trial state")]
    Io(#[from] io::Error),
    #[error("trial_interrupted: stopping owned processes")]
    Interrupted,
}

impl TrialError {
    fn guidance(&self) -> &'static str {
        match self {
            Self::Tool(_) => {
                "Install the named prerequisite; see docs/development.md, Try the current checkout in isolation."
            }
            Self::Interrupted => {
                "Inspect result.json cleanup and session_removed before removing the private trial directory."
            }
            Self::Io(_) => {
                "Check free space and permissions of the printed trial directory; do not publish its contents."
            }
            Self::Stage(stage) if stage.starts_with("build") => {
                "Run cargo build --locked --package azami separately for compiler diagnostics."
            }
            Self::Stage(stage) if stage.starts_with("herdr") || stage.starts_with("pane") => {
                "Check the installed Herdr version and its command help. Keep all status/inspection commands scoped to the printed private HOME/XDG and named session; never query the main session."
            }
            Self::Stage(stage) if stage.contains("enrollment") => {
                "Check docs/getting-started.md, Enroll and start a Worker, and result.json stage exits. Do not print enrollment output or credential files; rerun with a new private trial."
            }
            Self::Stage(_) => {
                "Check result.json stage exits and the private server.toml paths/ports; see docs/getting-started.md, Start a local server. Raw child output is intentionally not retained."
            }
        }
    }
}

#[derive(Serialize)]
struct Stage {
    name: &'static str,
    exit: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum OperatorCleanup {
    EnrollmentNotStarted,
    Cleared,
    Unconfirmed,
}

struct Trial {
    root: PathBuf,
    repo: PathBuf,
    env: Environment,
    processes: Processes,
    stages: Vec<Stage>,
    identity: Value,
    herdr: PathBuf,
    session: String,
    provider_socket: Option<PathBuf>,
    operator_enrollment: Option<(PathBuf, String)>,
}

fn binary_digest(mut file: impl Read) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let size = match file.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if size == 0 {
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&buffer[..size]);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

fn tool(name: &'static str) -> Result<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(name))
        .find(|path| {
            path.is_file()
                && path
                    .metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        })
        .ok_or(TrialError::Tool(name))
}

fn environment(root: &Path) -> Environment {
    [
        ("HOME", root.join("home").into_os_string()),
        ("XDG_CONFIG_HOME", root.join("config").into_os_string()),
        ("XDG_DATA_HOME", root.join("data").into_os_string()),
        ("XDG_STATE_HOME", root.join("state").into_os_string()),
        ("XDG_CACHE_HOME", root.join("cache").into_os_string()),
        ("XDG_RUNTIME_DIR", root.join("run").into_os_string()),
        ("TMPDIR", root.join("tmp").into_os_string()),
        ("PATH", OsString::from("/usr/bin:/bin")),
        ("SHELL", OsString::from("/bin/sh")),
        ("LANG", OsString::from("en_US.UTF-8")),
        ("LC_ALL", OsString::from("en_US.UTF-8")),
        ("TERM", OsString::from("xterm-256color")),
    ]
    .into_iter()
    .map(|(key, value)| (OsString::from(key), value))
    .collect()
}

impl Trial {
    fn new() -> Result<Self> {
        Self::new_at(std::env::current_dir()?)
    }

    fn new_at(repo: PathBuf) -> Result<Self> {
        let herdr = tool("herdr")?;
        tool("git")?;
        for (path, label) in [
            ("/bin/ps", "ps"),
            ("/bin/sh", "POSIX shell"),
            ("/usr/bin/cc", "native linker (cc)"),
        ] {
            if !Path::new(path).is_file() {
                return Err(TrialError::Tool(label));
            }
        }
        let root = tempfile::Builder::new()
            .prefix("azt-")
            .tempdir_in("/var/tmp")?
            .keep()
            .canonicalize()?;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        for dir in [
            "home", "config", "data", "state", "cache", "run", "tmp", "work", "cargo",
        ] {
            fs::DirBuilder::new().mode(0o700).create(root.join(dir))?;
        }
        // Cargo runs xtask from the caller's checkout; do not pin a build-time worktree.
        let repo = repo.canonicalize()?;
        if !repo.join("apps/azami/Cargo.toml").is_file() {
            return Err(TrialError::Stage("checkout_root"));
        }
        let session = format!("trial-{}", root.file_name().unwrap().to_string_lossy());
        let env = environment(&root);
        println!("trial_root={}", root.display());
        Ok(Self {
            root,
            repo,
            env,
            processes: Processes::default(),
            stages: vec![],
            identity: json!({}),
            herdr,
            session,
            provider_socket: None,
            operator_enrollment: None,
        })
    }

    fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .envs(&self.env)
            .current_dir(self.root.join("work"));
        cmd
    }

    fn record(&mut self, name: &'static str, exit: i32) {
        println!("{name}: exit={exit}");
        self.stages.push(Stage { name, exit });
    }

    fn call(
        &mut self,
        cmd: &mut Command,
        name: &'static str,
        input: Option<&[u8]>,
        terminal: bool,
        timeout: Duration,
        record: bool,
    ) -> Result<(i32, Zeroizing<Vec<u8>>)> {
        let index = self.processes.spawn(cmd, name, input, true, terminal)?;
        let code = self.processes.wait(index, timeout).map_err(|error| {
            if error.kind() == io::ErrorKind::Interrupted {
                TrialError::Interrupted
            } else {
                TrialError::Stage(name)
            }
        })?;
        if record {
            self.record(name, code);
        }
        Ok((code, self.processes.output(index)))
    }

    fn checked(
        &mut self,
        cmd: &mut Command,
        name: &'static str,
        input: Option<&[u8]>,
        terminal: bool,
    ) -> Result<Zeroizing<Vec<u8>>> {
        let (code, output) =
            self.call(cmd, name, input, terminal, Duration::from_secs(30), true)?;
        if code != 0 {
            return Err(TrialError::Stage(name));
        }
        Ok(output)
    }

    fn git(&mut self, args: &[&str]) -> Result<Zeroizing<Vec<u8>>> {
        let mut cmd = self.command(tool("git")?);
        cmd.current_dir(&self.repo)
            .args(args)
            .env("GIT_OPTIONAL_LOCKS", "0");
        self.checked(&mut cmd, "source_identity", None, false)
    }

    fn build_command(&self, cargo: &Path, bin: &Path) -> Command {
        let mut cmd = self.command(cargo);
        cmd.env("CARGO_HOME", self.root.join("cargo"))
            .env("CARGO_TARGET_DIR", self.root.join("target"))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("RUSTC", bin.join("rustc"))
            .env("RUSTDOC", bin.join("rustdoc"))
            .args([
                "build",
                "--offline",
                "--locked",
                "--package",
                "azami",
                "--manifest-path",
            ])
            .arg(self.repo.join("Cargo.toml"));
        cmd
    }

    fn build(&mut self) -> Result<PathBuf> {
        let head = self.git(&["rev-parse", "HEAD"])?;
        let status = self.git(&["status", "--porcelain", "--untracked-files=normal"])?;
        self.identity =
            json!({"commit": String::from_utf8_lossy(&head).trim(), "dirty": !status.is_empty()});
        // Use the compiler that built this xtask, without inheriting mise hooks,
        // personal Cargo configuration, credentials, wrappers, or remote caches.
        let cargo = std::env::var_os("CARGO")
            .map(PathBuf::from)
            .ok_or(TrialError::Tool("cargo (invoke through cargo xtask trial)"))?;
        let bin = cargo.parent().ok_or(TrialError::Tool("Rust toolchain"))?;
        if !bin.join("rustc").is_file() {
            return Err(TrialError::Tool("installed Rust toolchain"));
        }
        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo")))
            .ok_or(TrialError::Tool("Cargo dependency cache"))?;
        let registry = cargo_home.join("registry");
        if !registry.is_dir() {
            return Err(TrialError::Tool(
                "Cargo registry cache (build this checkout first)",
            ));
        }
        symlink(registry.canonicalize()?, self.root.join("cargo/registry"))?;
        let mut cmd = self.build_command(&cargo, bin);
        let index = self
            .processes
            .spawn(&mut cmd, "build", None, false, false)?;
        let code = self
            .processes
            .wait(index, Duration::from_secs(1800))
            .map_err(|_| {
                if INTERRUPTED.load(Ordering::SeqCst) != 0 {
                    TrialError::Interrupted
                } else {
                    TrialError::Stage("build")
                }
            })?;
        self.record("build", code);
        if code != 0 {
            return Err(TrialError::Stage(
                "build (run cargo build --locked --package azami separately for compiler diagnostics)",
            ));
        }
        let binary = self.root.join("target/debug/azami");
        self.identity["sha256"] = json!(binary_digest(fs::File::open(&binary)?)?);
        self.identity["binary"] = json!(binary);
        // Preserve the observed source state; fail if a concurrent edit changed it.
        let after_head = self.git(&["rev-parse", "HEAD"])?;
        let after_status = self.git(&["status", "--porcelain", "--untracked-files=normal"])?;
        if head != after_head || status != after_status {
            return Err(TrialError::Stage("source_changed_during_build"));
        }
        Ok(binary)
    }

    fn wait_for(
        &mut self,
        name: &'static str,
        mut check: impl FnMut(&mut Self) -> Result<bool>,
    ) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            if INTERRUPTED.load(Ordering::SeqCst) != 0 {
                return Err(TrialError::Interrupted);
            }
            if check(self)? {
                self.record(name, 0);
                return Ok(());
            }
            if Instant::now() >= end {
                self.record(name, 1);
                return Err(TrialError::Stage(name));
            }
            thread::sleep(Duration::from_millis(200));
        }
    }

    fn herdr(&self) -> Command {
        let mut cmd = self.command(&self.herdr);
        cmd.args(["--session", &self.session]);
        cmd
    }

    fn exercise(&mut self, binary: &Path) -> Result<()> {
        let mut bootstrap = Zeroizing::new([0_u8; 32]);
        getrandom::fill(bootstrap.as_mut()).map_err(|_| TrialError::Stage("random_bootstrap"))?;
        let api = TcpListener::bind("127.0.0.1:0")?;
        let health = TcpListener::bind("127.0.0.1:0")?;
        let address = api.local_addr()?;
        let health_port = health.local_addr()?.port();
        let origin = format!("https://localhost:{}", address.port());
        let config = self.root.join("server.toml");
        let key = self.root.join("key.pem");
        let cert = self.root.join("cert.pem");
        let admin = self.root.join("run/admin");
        fs::create_dir(&admin)?;
        let ca = self.root.join("ca.pem");
        let mut cmd = self.command(Path::new("/bin/sh"));
        cmd.arg(self.repo.join(".config/localhost-tls.sh"))
            .arg(&self.root);
        self.checked(&mut cmd, "localhost_tls", None, false)?;
        let settings = format!(
            "listen = \"{address}\"\nhealth_port = {health_port}\ndatabase_url = \"sqlite://{}/ledger.db?mode=rwc\"\ntls_cert = {:?}\ntls_key = {:?}\ntls_ca = {:?}\n[enrollment_admin]\nruntime_directory = {:?}\nhttps_origin = {origin:?}\nbootstrap_sha256 = {:?}\n",
            self.root.display(),
            cert,
            key,
            ca,
            admin,
            hex(bootstrap.as_ref())
        );
        write_private(&config, settings.as_bytes())?;
        drop((api, health));
        let mut cmd = self.command(binary);
        cmd.args(["server", "start", "--config"]).arg(&config);
        let server = self
            .processes
            .spawn(&mut cmd, "server", None, false, false)?;
        self.wait_for("readiness", |trial| {
            if trial.processes.code(server)?.is_some() {
                return Err(TrialError::Stage("server"));
            }
            let mut cmd = trial.command(binary);
            cmd.args(["server", "check-ready", "--config"]).arg(&config);
            let (code, _) = trial.call(
                &mut cmd,
                "readiness_probe",
                None,
                false,
                Duration::from_secs(5),
                false,
            )?;
            Ok(code == 0)
        })?;
        let mut cmd = self.command(binary);
        cmd.args(["server", "trust-export", &origin, "--config"])
            .arg(&config);
        let trust = self.checked(&mut cmd, "enrollment_trust_export", None, false)?;
        let trust_file = self.root.join("trust.json");
        write_private(&trust_file, &trust)?;
        let mut cmd = self.command(binary);
        cmd.args(["worker", "trust-import"]).arg(&trust_file);
        self.checked(&mut cmd, "enrollment_trust_import", None, false)?;

        let mut cmd = self.command(binary);
        cmd.args(["--json", "config", "explain"])
            .env("AZAMI_SERVER_URL", &origin);
        let explanation = self.checked(&mut cmd, "enrollment_config", None, false)?;
        let explanation: Value = serde_json::from_slice(&explanation)
            .map_err(|_| TrialError::Stage("enrollment_config"))?;
        if !explanation["result"]["credential_source"].is_null() {
            return Err(TrialError::Stage("enrollment_origin_already_used"));
        }

        let mut cmd = self.command(&tool("bun")?);
        cmd.arg(self.repo.join(".config/trial/register.ts"))
            .arg(binary)
            .arg(&origin)
            .arg(&config);
        self.operator_enrollment = Some((binary.to_owned(), origin.clone()));
        let enrolled = self.checked(&mut cmd, "code_enrollment", None, false)?;
        let node = std::str::from_utf8(&enrolled)
            .map_err(|_| TrialError::Stage("enrollment_node"))?
            .trim()
            .to_owned();
        if node.is_empty() || node.lines().count() != 1 {
            return Err(TrialError::Stage("enrollment_node"));
        }
        // Runtime has no inherited Herdr selector. Named session, HOME and XDG
        // are private before the server starts, not merely checked afterward.
        let mut cmd = self.herdr();
        cmd.arg("server");
        let herdr = self
            .processes
            .spawn(&mut cmd, "herdr", None, false, false)?;
        let mut socket = PathBuf::new();
        self.wait_for("herdr_start", |trial| {
            if trial.processes.code(herdr)?.is_some() {
                return Err(TrialError::Stage("herdr"));
            }
            let mut cmd = trial.herdr();
            cmd.args(["status", "server", "--json"]);
            let (code, output) = trial.call(
                &mut cmd,
                "herdr_status",
                None,
                false,
                Duration::from_secs(5),
                false,
            )?;
            if code != 0 {
                return Ok(false);
            }
            let value: Value = serde_json::from_slice(&output)
                .map_err(|_| TrialError::Stage("herdr_status_format"))?;
            if value["running"] != true {
                return Ok(false);
            }
            socket = value["socket"]
                .as_str()
                .map(PathBuf::from)
                .ok_or(TrialError::Stage("herdr_socket"))?;
            if !socket
                .canonicalize()?
                .starts_with(trial.root.canonicalize()?)
                || !socket.metadata()?.file_type().is_socket()
            {
                return Err(TrialError::Stage("herdr_socket_isolation"));
            }
            Ok(true)
        })?;
        self.provider_socket = Some(socket.clone());
        let mut cmd = self.herdr();
        cmd.args(["workspace", "create", "--cwd"])
            .arg(self.root.join("work"))
            .args(["--label", "Azami trial", "--no-focus"]);
        let created = self.checked(&mut cmd, "pane_create", None, false)?;
        let value: Value =
            serde_json::from_slice(&created).map_err(|_| TrialError::Stage("pane_format"))?;
        let pane = value["result"]["root_pane"]["pane_id"]
            .as_str()
            .ok_or(TrialError::Stage("pane_id"))?
            .to_owned();
        let mut cmd = self.command(binary);
        cmd.args(["worker", "start"])
            .env("AZAMI_WORKER_PROVIDER_SOCKET", &socket);
        let worker = self
            .processes
            .spawn(&mut cmd, "worker", None, false, false)?;
        self.wait_for("worker_connected_and_pane_visible", |trial| {
            if trial.processes.code(worker)?.is_some() {
                return Err(TrialError::Stage("worker"));
            }
            let mut cmd = trial.command(binary);
            cmd.args(["--json", "pane", "list", "--operator"])
                .env("AZAMI_SERVER_URL", &origin);
            let (code, output) = trial.call(
                &mut cmd,
                "pane_read",
                None,
                false,
                Duration::from_secs(5),
                false,
            )?;
            if code != 0 {
                return Ok(false);
            }
            let value: Value = serde_json::from_slice(&output)
                .map_err(|_| TrialError::Stage("pane_read_format"))?;
            let rows = value["result"]["panes"]
                .as_array()
                .ok_or(TrialError::Stage("pane_read_format"))?;
            Ok(rows
                .iter()
                .any(|row| row["pane_id"] == pane && row["node_id"] == node))
        })?;
        for index in [server, herdr, worker] {
            if self.processes.code(index)?.is_some() {
                return Err(TrialError::Stage("service_exited_before_completion"));
            }
        }
        Ok(())
    }

    fn finish(&mut self, outcome: &Result<()>) -> Result<u8> {
        // Stop the enrollment helper before forgetting its credential. It can
        // have saved the credential even if it never reported a Node.
        let mut cleanup: Cleanup = self.processes.cleanup();
        let session_dir = self.root.join("config/herdr/sessions").join(&self.session);
        let clean = cleanup.remaining_pids.is_empty()
            && !cleanup.inspection_failed
            && !cleanup.signal_failed;
        let operator_origin = self
            .operator_enrollment
            .as_ref()
            .map(|(_, origin)| origin.clone());
        let operator_cleanup = match self.operator_enrollment.take() {
            None => OperatorCleanup::EnrollmentNotStarted,
            Some((binary, origin)) if clean => {
                let mut cmd = self.command(&binary);
                cmd.args(["--json", "operator", "forget"])
                    .env("AZAMI_SERVER_URL", origin);
                let forgotten = self
                    .processes
                    .spawn(&mut cmd, "operator_forget", None, false, false)
                    .and_then(|index| {
                        self.processes
                            .wait_for_cleanup(index, Duration::from_secs(5))
                    });
                if let Ok(code) = forgotten {
                    self.record("operator_forget", code);
                }
                cleanup = self.processes.cleanup();
                if matches!(forgotten, Ok(0)) {
                    OperatorCleanup::Cleared
                } else {
                    OperatorCleanup::Unconfirmed
                }
            }
            Some(_) => OperatorCleanup::Unconfirmed,
        };
        let credential_removed = operator_cleanup != OperatorCleanup::Unconfirmed;
        let session_removed = clean
            && (!session_dir.exists() || fs::remove_dir_all(&session_dir).is_ok())
            && self
                .provider_socket
                .as_ref()
                .is_none_or(|socket| !socket.exists());
        let signal = INTERRUPTED.load(Ordering::SeqCst);
        let exit = if !session_removed {
            1
        } else if signal != 0 {
            (128 + signal) as u8
        } else if outcome.is_err()
            || !credential_removed
            || !cleanup.remaining_pids.is_empty()
            || cleanup.inspection_failed
            || cleanup.signal_failed
        {
            1
        } else {
            0
        };
        let operator_cleanup_action = (!credential_removed).then_some(
            "Keep the trial directory private. With its profile and operator_origin, run azami --json operator forget and confirm removal.",
        );
        let result = json!({"exit": exit, "stages": self.stages, "build": self.identity, "failure": outcome.as_ref().err().map(ToString::to_string), "next_action": outcome.as_ref().err().map(TrialError::guidance),
            "processes": self.processes.children(), "cleanup": cleanup, "session": self.session, "session_removed": session_removed,
            "interrupt_count": SIGNAL_COUNT.load(Ordering::SeqCst), "operator_cleanup_confirmed": credential_removed, "operator_cleanup": operator_cleanup,
            "operator_origin": operator_origin, "operator_cleanup_action": operator_cleanup_action});
        write_private(
            &self.root.join("result.json"),
            &serde_json::to_vec_pretty(&result).map_err(io::Error::other)?,
        )?;
        println!(
            "cleanup: remaining_pids={:?}; exit={exit}",
            cleanup.remaining_pids
        );
        println!("result={}", self.root.join("result.json").display());
        if let Err(error) = outcome {
            eprintln!("next: {}", error.guidance());
        }
        if let Some(action) = operator_cleanup_action {
            eprintln!("operator_cleanup_unconfirmed: {action}");
        }
        if !session_removed
            || cleanup.inspection_failed
            || cleanup.signal_failed
            || !cleanup.remaining_pids.is_empty()
        {
            eprintln!(
                "cleanup_unconfirmed: do not kill recorded PIDs. Inspect current process parent/group and executable against this trial's private paths; use only the verified private Herdr session. See docs/development.md, Cleanup ownership and failures."
            );
        }
        Ok(exit)
    }
}

pub fn run() -> ExitCode {
    if let Err(error) = signals() {
        eprintln!("trial_signals_failed: {}", error.kind());
        return ExitCode::FAILURE;
    }
    // All runtime-created files (including credentials and provider logs) remain private.
    nix::sys::stat::umask(nix::sys::stat::Mode::from_bits_truncate(0o077));
    match Trial::new() {
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
        Ok(mut trial) => {
            let outcome = trial.build().and_then(|binary| trial.exercise(&binary));
            if let Err(error) = &outcome {
                eprintln!("{error}");
            }
            match trial.finish(&outcome) {
                Ok(code) => ExitCode::from(code),
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_binary_read_preserves_the_bytes_already_hashed() {
        struct InterruptOnce(bool);
        impl Read for InterruptOnce {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                if std::mem::replace(&mut self.0, true) {
                    Ok(0)
                } else {
                    Err(io::ErrorKind::Interrupted.into())
                }
            }
        }

        let contents = b"trial executable";
        let interrupted = (&contents[..7]).chain(InterruptOnce(false));
        assert_eq!(
            binary_digest(interrupted.chain(&contents[7..])).unwrap(),
            hex(&Sha256::digest(contents))
        );
    }

    #[test]
    fn runtime_environment_is_a_closed_allowlist() {
        let root = Path::new("/tmp/trial-test");
        let env = environment(root);
        assert_eq!(env.len(), 12);
        for key in [
            "AZAMI_TOKEN",
            "HERDR_SESSION",
            "SSH_AUTH_SOCK",
            "BASH_ENV",
            "ENV",
            "CODEX_HOME",
            "RUSTC_WRAPPER",
            "CARGO_HOME",
        ] {
            assert!(!env.contains_key(OsStr::new(key)));
        }
        for key in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "XDG_RUNTIME_DIR",
            "TMPDIR",
        ] {
            assert!(Path::new(&env[OsStr::new(key)]).starts_with(root));
        }
    }
    #[test]
    fn cargo_build_does_not_read_checkout_ancestor_configuration() {
        let source = tempfile::tempdir().unwrap();
        fs::create_dir(source.path().join(".cargo")).unwrap();
        fs::write(source.path().join(".cargo/config.toml"), "invalid TOML [").unwrap();
        let repo = source.path().join("checkout");
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(
            repo.join("Cargo.toml"),
            "[package]\nname = \"azami\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        fs::write(
            repo.join("Cargo.lock"),
            "version = 4\n[[package]]\nname = \"azami\"\nversion = \"0.0.0\"\n",
        )
        .unwrap();
        fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
        let private = tempfile::tempdir().unwrap();
        let root = private.path().to_path_buf();
        fs::create_dir(root.join("work")).unwrap();
        let mut trial = Trial {
            env: environment(&root),
            root,
            repo,
            processes: Processes::default(),
            stages: vec![],
            identity: json!({}),
            herdr: PathBuf::new(),
            session: "fixture".into(),
            provider_socket: None,
            operator_enrollment: None,
        };
        let cargo = PathBuf::from(std::env::var_os("CARGO").unwrap());
        let bin = cargo.parent().unwrap();
        let mut isolated = trial.build_command(&cargo, bin);
        let good = trial
            .processes
            .spawn(&mut isolated, "isolated-build", None, false, false)
            .unwrap();
        let good_code = trial.processes.wait(good, Duration::from_secs(30)).unwrap();
        let mut control = trial.build_command(&cargo, bin);
        control.current_dir(&trial.repo);
        let bad = trial
            .processes
            .spawn(&mut control, "ancestor-control", None, false, false)
            .unwrap();
        let bad_code = trial.processes.wait(bad, Duration::from_secs(30)).unwrap();
        assert!(trial.processes.cleanup().remaining_pids.is_empty());
        assert_eq!(good_code, 0);
        assert_ne!(bad_code, 0);
    }

    fn finish_trial_after_operator_forget(forget_exit: i32) -> Value {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("work")).unwrap();
        let origin = "https://localhost:34567";
        let cli = root.path().join("azami");
        super::executable_fixture::write_executable(
            &cli,
            format!(
                "#!/bin/sh\n[ \"$*\" = '--json operator forget' ] && [ \"$AZAMI_SERVER_URL\" = '{origin}' ] || exit 2\nexit {forget_exit}\n",
            ),
            0o700,
        );
        let mut trial = Trial {
            root: root.path().to_owned(),
            repo: root.path().to_owned(),
            env: environment(root.path()),
            processes: Processes::default(),
            stages: vec![],
            identity: json!({}),
            herdr: PathBuf::new(),
            session: "trial-cleanup".into(),
            provider_socket: None,
            operator_enrollment: Some((cli, origin.into())),
        };
        let mut child = trial.command("/bin/sh");
        child.args(["-c", "exit 0"]);
        let child = trial
            .processes
            .spawn(&mut child, "fixture", None, false, false)
            .unwrap();
        // The first cleanup still owns this exited child and must reap it.
        assert_eq!(
            trial.processes.wait(child, Duration::from_secs(5)).unwrap(),
            0
        );
        let exit = trial.finish(&Ok(())).unwrap();
        assert!(trial.processes.code(child).is_err());
        let result: Value =
            serde_json::from_slice(&fs::read(root.path().join("result.json")).unwrap()).unwrap();
        assert_eq!(result["exit"], exit);
        assert_eq!(result["operator_origin"], origin);
        assert_eq!(result["stages"][0]["name"], "operator_forget");
        assert_eq!(result["stages"][0]["exit"], forget_exit);
        assert_eq!(result["cleanup"]["remaining_pids"], json!([]));
        result
    }

    #[test]
    fn successful_operator_forget_after_reaping_child_preserves_trial_success() {
        let result = finish_trial_after_operator_forget(0);
        assert_eq!(result["operator_cleanup"], "cleared");
        assert_eq!(result["cleanup"]["signal_failed"], false);
        assert_eq!(result["exit"], 0);
    }

    #[test]
    fn unconfirmed_operator_forget_fails_an_otherwise_successful_trial() {
        let result = finish_trial_after_operator_forget(78);
        assert_eq!(result["operator_cleanup"], "unconfirmed");
        assert!(result["operator_cleanup_action"].is_string());
        assert_eq!(result["exit"], 1);
    }

    #[test]
    fn retained_files_are_private_and_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("result.json");
        write_private(&path, b"{}\n").unwrap();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert!(write_private(&path, b"replacement").is_err());
    }
}

/// Explicit real-service checks: omitted from the normal workspace test run.
#[cfg(test)]
mod late_stop_tests {
    use super::*;
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;

    #[test]
    #[ignore = "internal fixture for late_stop_services; requires its private binary input"]
    fn late_stop_fixture() {
        let Some(binary) = std::env::var_os("AZAMI_TRIAL_TEST_BINARY") else {
            return;
        };
        signals().unwrap();
        nix::sys::stat::umask(nix::sys::stat::Mode::from_bits_truncate(0o077));
        let mut trial = Trial::new().unwrap();
        let outcome = trial.exercise(Path::new(&binary)).and_then(|()| {
            // Printed only after all three services and the enrolled Node's pane
            // have been observed. No elapsed-time assumption triggers a signal.
            println!("trial_test_ready");
            let deadline = Instant::now() + Duration::from_secs(30);
            while INTERRUPTED.load(Ordering::SeqCst) == 0 {
                if Instant::now() >= deadline {
                    return Err(TrialError::Stage("test_signal_not_received"));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(TrialError::Interrupted)
        });
        let exit = trial.finish(&outcome).unwrap_or(1);
        std::process::exit(i32::from(exit));
    }

    fn wait_marker(processes: &mut Processes, index: usize, marker: &str) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if INTERRUPTED.load(Ordering::SeqCst) != 0 {
                return Err(TrialError::Interrupted);
            }
            if String::from_utf8_lossy(&processes.output(index)).contains(marker) {
                return Ok(());
            }
            if processes.code(index)?.is_some() || Instant::now() >= deadline {
                return Err(TrialError::Stage("late_stop_checkpoint"));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    #[ignore = "builds Azami once and starts private server/Worker/Herdr sessions"]
    fn late_stop_services() {
        signals().unwrap();
        let mut controller = Trial::new_at(crate::workspace_root().to_path_buf()).unwrap();
        let outcome = (|| -> Result<()> {
            let binary = controller.build()?;
            for (name, signal, twice, expected) in [
                ("ctrl_c", Signal::SIGINT, false, 130),
                ("sigterm", Signal::SIGTERM, false, 143),
                ("double_ctrl_c", Signal::SIGINT, true, 130),
            ] {
                let mut cmd = controller.command(std::env::current_exe()?);
                cmd.current_dir(&controller.repo)
                    .env("PATH", std::env::var_os("PATH").unwrap_or_default())
                    .env("AZAMI_TRIAL_TEST_BINARY", &binary)
                    .args([
                        "--ignored",
                        "--exact",
                        "trial::local::late_stop_tests::late_stop_fixture",
                        "--nocapture",
                    ]);
                let index = controller
                    .processes
                    .spawn(&mut cmd, name, None, true, false)?;
                let pid = controller.processes.children()[index].1;
                wait_marker(&mut controller.processes, index, "trial_test_ready")?;
                kill(Pid::from_raw(pid as i32), signal).map_err(io::Error::other)?;
                if twice {
                    wait_marker(&mut controller.processes, index, "trial_cleanup_started")?;
                    kill(Pid::from_raw(pid as i32), signal).map_err(io::Error::other)?;
                }
                let exit = controller.processes.wait(index, Duration::from_secs(15))?;
                let output = controller.processes.output(index);
                let text = String::from_utf8_lossy(&output);
                let root = text
                    .lines()
                    .find_map(|line| line.strip_prefix("trial_root="))
                    .ok_or(TrialError::Stage("test_result_path"))?;
                let root = Path::new(root);
                let result: Value = serde_json::from_slice(&fs::read(root.join("result.json"))?)
                    .map_err(|_| TrialError::Stage("test_result"))?;
                if exit != expected
                    || result["exit"] != expected
                    || result["cleanup"]["remaining_pids"] != json!([])
                    || result["cleanup"]["inspection_failed"] != false
                    || result["cleanup"]["signal_failed"] != false
                    || result["session_removed"] != true
                    || result["interrupt_count"] != if twice { 2 } else { 1 }
                    || root
                        .join("config/herdr/sessions")
                        .join(result["session"].as_str().unwrap_or(""))
                        .exists()
                {
                    return Err(TrialError::Stage("late_stop_assertion"));
                }
                println!(
                    "{name}: ready=all_services; exit={exit}; remaining_pids=[]; session_removed=true; result={}",
                    root.join("result.json").display()
                );
            }
            Ok(())
        })();
        // Stop only pinned groups if a checkpoint/assertion fails; report other observations.
        let exit = controller.finish(&outcome).unwrap();
        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(exit, 0);
    }
}

#[cfg(all(test, unix))]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
