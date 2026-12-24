//! Windows Worker and conversations against an isolated Unix Server.

use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};
use tokio::time::Instant;

use super::{Terminal, fixture_environment, private_root};
use crate::{Result, team::Conversation};

#[path = "../../world/formation.rs"]
pub mod formation;

/// Pass only the scene to an isolated interactive logon when called from SSH.
/// The dispatcher is staged by the operator in the isolated handoff directory.
pub async fn dispatch_scene(runner: &Path, binary: &Path, scene: &str) -> Result<Option<ExitCode>> {
    let Some(dispatch) = env::var_os("AZAMI_E2E_WINDOWS_DISPATCH") else {
        return Ok(None);
    };
    let handoff = PathBuf::from(env::var_os("AZAMI_E2E_WINDOWS_HANDOFF").ok_or_else(|| {
        io::Error::other("Windows scene dispatch requires an isolated Server handoff directory")
    })?)
    .canonicalize()?;
    let dispatch = PathBuf::from(dispatch);
    if !dispatch.is_absolute() || dispatch.canonicalize()?.parent() != Some(handoff.as_path()) {
        return Err(io::Error::other("Windows scene dispatcher must be inside its handoff").into());
    }
    // Windows PowerShell can classify a verbatim path as remote under RemoteSigned.
    let status = super::powershell()?
        .arg("-File")
        .arg(dispatch)
        .arg(runner)
        .arg(binary)
        .arg(scene)
        .status()
        .await?;
    Ok(Some(ExitCode::from(
        status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
    )))
}

pub struct World {
    pub root: PathBuf,
    pub binary: PathBuf,
    pub environment: Vec<(OsString, OsString)>,
    pub deadline: Instant,
    worker: Option<Terminal>,
}

impl World {
    pub async fn start(binary: &Path, peer: &Path) -> Result<Self> {
        let deadline = Instant::now() + Duration::from_secs(60);
        let handoff = PathBuf::from(env::var_os("AZAMI_E2E_WINDOWS_HANDOFF").ok_or_else(|| {
            io::Error::other("Windows World requires the isolated Server handoff directory")
        })?);
        let origin = fs::read_to_string(handoff.join("origin"))?;
        let origin = origin.trim();
        let port: u16 = origin
            .strip_prefix("https://localhost:")
            .ok_or_else(|| {
                io::Error::other("The Windows Worker requires a forwarded loopback Server")
            })?
            .parse()?;
        if port == 0 {
            return Err(
                io::Error::other("The Windows Worker requires a nonzero loopback port").into(),
            );
        }
        let root = private_root(deadline).await?.keep();
        println!("EVIDENCE {}", root.display());
        let bin = root.join("bin");
        fs::create_dir(&bin)?;
        let binary = copy(binary, &bin.join("azami.exe"))?;
        copy(peer, &bin.join("codex.exe"))?;
        let mut environment = fixture_environment(&root, &bin)?;
        environment.push((
            "SSL_CERT_FILE".into(),
            handoff.join("ca.pem").into_os_string(),
        ));
        environment.push(("RUST_LOG".into(), "info".into()));
        let world = Self {
            root,
            binary,
            environment,
            deadline,
            worker: None,
        };
        world.enroll(origin, &handoff).await?;
        Ok(world)
    }

    async fn enroll(&self, origin: &str, handoff: &Path) -> Result<()> {
        let directory = self.root.join("enrollment");
        fs::create_dir(&directory)?;
        let worker = self.root.join("unavailable-worker.exe");
        let mut requester = Terminal::spawn(
            &directory,
            &self.binary,
            &[
                "--lang",
                "en",
                "node",
                "add",
                origin,
                "--executable",
                worker
                    .to_str()
                    .ok_or_else(|| io::Error::other("Invalid fixture path"))?,
            ],
            &self.environment,
            self.deadline,
        )
        .await?;
        requester
            .until_output("Waiting for approval.", self.deadline)
            .await?;
        let output = fs::read_to_string(&requester.output)?;
        let fields = ["Approval code ", "Verification phrase "].map(|prefix| {
            output
                .lines()
                .find_map(|line| line.trim().strip_prefix(prefix))
                .map(str::trim)
                .ok_or_else(|| io::Error::other(format!("Missing enrollment field {prefix}")))
        });
        let [code, phrase] = fields;
        let pending = handoff.join("approval.pending");
        fs::write(&pending, serde_json::to_vec(&[code?, phrase?])?)?;
        fs::rename(pending, handoff.join("approval.json"))?;
        requester
            .until_output("Registration is ready", self.deadline)
            .await?;
        requester.stop(self.deadline).await?;
        println!("WORLD Windows Worker enrolled through the public CLI");
        Ok(())
    }

    pub async fn start_worker(&mut self) -> Result<()> {
        let directory = self.root.join("worker");
        fs::create_dir(&directory)?;
        let mut worker = Terminal::spawn(
            &directory,
            &self.binary,
            &["--lang", "en", "worker", "start"],
            &self.environment,
            self.deadline,
        )
        .await?;
        worker
            .until_output("Worker connected and running.", self.deadline)
            .await?;
        self.worker = Some(worker);
        println!("WORLD Windows Worker connected");
        Ok(())
    }

    pub(crate) fn join_node(&self) -> impl std::future::Future<Output = Result<Option<Self>>> {
        std::future::ready(Ok(None))
    }

    pub(crate) const fn reopen_unavailable_reason(&self) -> Option<&'static str> {
        Some("the Windows substitute cannot reopen its owning terminal")
    }

    pub async fn finish(mut self) -> Result<()> {
        if let Some(worker) = self.worker.take() {
            worker.stop(self.deadline).await?;
        }
        Ok(())
    }
}

fn copy(source: &Path, to: &Path) -> Result<PathBuf> {
    fs::copy(source, to)?;
    Ok(to.to_path_buf())
}

pub struct Member {
    pub terminal: Terminal,
    pub root: PathBuf,
    pub session: String,
    pub deadline: Instant,
}

impl Member {
    pub async fn cli_response(&mut self, args: &[&str], body: Option<&str>) -> Result<Value> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let request = self.root.join(format!("{id}.request.json"));
        let response = self.root.join(format!("{id}.response.json"));
        fs::write(
            request,
            serde_json::to_vec(&json!({"args": args, "body": body}))?,
        )?;
        self.terminal
            .send(&format!("e2e-cli:{id}"), self.deadline)
            .await?;
        self.terminal
            .until_output(&format!("E2E_CLI_RESULT_{id}"), self.deadline)
            .await?;
        let value: Value = serde_json::from_slice(&fs::read(response)?)?;
        println!("CLI {args:?} EXIT={}", value["status"]);
        Ok(value)
    }

    pub async fn invoke(&mut self, args: &[&str], body: Option<&str>) -> Result<Value> {
        let response = self.cli_response(args, body).await?;
        if response["status"] != 0 {
            return Err(io::Error::other(format!("{args:?}: {}", response["stderr"])).into());
        }
        Ok(serde_json::from_str(
            response["stdout"].as_str().unwrap_or_default(),
        )?)
    }

    pub(crate) async fn expect_failure(&mut self, args: &[&str], code: &str) -> Result<Value> {
        let output = self.cli_response(args, None).await?;
        let report: Value = serde_json::from_str(output["stderr"].as_str().unwrap_or_default())?;
        if report["code"] != code
            || output["status"] != report["exit_code"]
            || output["status"] == 0
        {
            return Err(
                io::Error::other(format!("{args:?} did not fail with {code}: {output}")).into(),
            );
        }
        Ok(report)
    }

    fn count(&self, matches: impl Fn(&str) -> usize) -> Result<bool> {
        let transcript = self.root.join("conversation.jsonl");
        let raw = match fs::read_to_string(transcript) {
            Ok(raw) => raw,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let mut count = 0;
        for line in raw
            .split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
        {
            let input: String = serde_json::from_str(line)?;
            count += matches(&input);
        }
        crate::team::one_input(count)
    }

    pub async fn conversation_shows_once(&self, body: &str) -> Result<()> {
        self.wait_for_input(
            || self.count(|input| usize::from(input.contains(body))),
            body,
        )
        .await
    }

    pub async fn await_input_line(&self, body: &str) -> Result<()> {
        self.wait_for_input(|| self.has_input_line(body), body)
            .await
    }

    pub async fn await_task_input(&self, task: &str, summary: &str) -> Result<()> {
        self.wait_for_input(|| self.has_task_input(task, summary), summary)
            .await
    }

    async fn wait_for_input(
        &self,
        matched: impl FnMut() -> Result<bool>,
        body: &str,
    ) -> Result<()> {
        let deadline = self.deadline.min(Instant::now() + Duration::from_secs(8));
        self.terminal
            .until_evidence(deadline, matched)
            .await
            .map_err(|error| {
                io::Error::other(format!(
                    "input {body:?} did not reach the conversation: {error}"
                ))
                .into()
            })
    }

    pub(crate) async fn sends_to(&mut self, recipient: &str, body: &str) -> Result<String> {
        let output = self
            .invoke(&["message", "write", "member", recipient], Some(body))
            .await?;
        output["result"]["message_id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other("Missing Message ID").into())
    }

    pub fn session_id(&self) -> Option<&str> {
        Some(&self.session)
    }

    pub async fn end_agent(self) -> Result<Terminal> {
        Err(io::Error::other(
            "The Windows substitute does not yet support reopening its owning terminal",
        )
        .into())
    }

    pub async fn stop(self) -> Result<()> {
        self.terminal.stop(self.deadline).await.map_err(Into::into)
    }
}

impl Conversation for Member {
    async fn invoke(&mut self, args: &[&str], body: Option<&str>) -> Result<Value> {
        self.invoke(args, body).await
    }
    async fn shows_once(&self, body: &str) -> Result<()> {
        self.await_input_line(body).await
    }
    fn has_input_line(&self, body: &str) -> Result<bool> {
        self.count(|input| input.lines().filter(|line| *line == body).count())
    }
    async fn await_input_line(&self, body: &str) -> Result<()> {
        self.await_input_line(body).await
    }
    async fn await_task_input(&self, task: &str, summary: &str) -> Result<()> {
        self.await_task_input(task, summary).await
    }
    fn has_task_input(&self, task: &str, summary: &str) -> Result<bool> {
        crate::providers::has_task_input(self, task, summary)
    }
}

pub(super) async fn ready_target(_: &World, member: &mut Member) -> Result<String> {
    let view = member.invoke(&["pane", "list"], None).await?;
    formation::target_rows(&view)?
        .iter()
        .find(|row| row["is_self"] == true)
        .and_then(|row| row["target_id"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other(format!("No verified Windows target: {view}")).into())
}
