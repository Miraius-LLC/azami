use std::{
    env,
    ffi::OsString,
    future::Future,
    io,
    path::{Path, PathBuf},
    pin::Pin,
    time::Duration,
};

use crate::peer::invalid;
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    time::{Instant, timeout_at},
};

use crate::{
    Member, Result, World,
    world::{AgentMode, LaunchTerminal, Terminal, TerminalLauncher},
};

pub use codex::HostedCodexStart;
pub(crate) use codex::QUEUED_REASON as CODEX_QUEUED_REASON;
pub(crate) use codex::confined::run as run_confined_provider;
pub(crate) use codex::ordinary::reserve_native_root as reserve_codex_root;
pub(crate) use codex::real::{
    CHILD_PROMPT as CODEX_CHILD_PROMPT, CHILD_WORK, COMPACT_PROMPT as CODEX_COMPACT_PROMPT,
    WAIT_CHILD, WAIT_CHILD_PROMPT,
};

type LaunchResult<'a> = Pin<Box<dyn Future<Output = Result<Member>> + 'a>>;
pub type MemberLauncher =
    dyn for<'a> Fn(&'a World, &'a Provider, &'a str, &'a [(&'a str, &'a str)]) -> LaunchResult<'a>;

type Launch = for<'a> fn(
    &'a World,
    &'a str,
    &'a [(&'a str, &'a str)],
    Option<LaunchTerminal<'a>>,
    Option<&'a str>,
) -> LaunchResult<'a>;
type HostLaunch<'a> = Pin<Box<dyn Future<Output = Result<crate::real::HostConversation>> + 'a>>;
pub type HostProfileSetup<'a> = dyn Fn(PathBuf) -> ActionResult<'a> + 'a;
type ActionResult<'a, T = ()> = Pin<Box<dyn Future<Output = Result<T>> + 'a>>;
type ResetConversation =
    for<'a> fn(&'a mut Member) -> Pin<Box<dyn Future<Output = Result<String>> + 'a>>;
type HeldLaunchResult<'a> = Pin<Box<dyn Future<Output = Result<(Member, Box<dyn HeldTurn>)>> + 'a>>;
type HeldLaunch = for<'a> fn(
    &'a World,
    &'a str,
    &'a str,
    QueueReply,
    Option<&'a TerminalLauncher<'a>>,
) -> HeldLaunchResult<'a>;

#[derive(Clone, Copy)]
enum QueueReply {
    Send,
    Controlled,
    Drop,
    HiddenDrop,
}

pub trait HeldTurn {
    fn wait_for_queue(&self) -> ActionResult<'_, String>;
    fn wait_for_queue_ack(&self) -> ActionResult<'_, String>;
    fn finish_without_pickup(&self) -> io::Result<()>;
    fn begin_held_turn(&self) -> ActionResult<'_>;
    fn release(&self) -> ActionResult<'_, Vec<String>>;
}

struct ReceiptGate {
    environment: fn(&str) -> (&str, &str),
    release: for<'a> fn(&'a mut Member, &'a str) -> ActionResult<'a>,
}

type PeerResult<'a> = Pin<Box<dyn Future<Output = io::Result<()>> + 'a>>;

pub struct Provider {
    id: &'static str,
    pub name: &'static str,
    pub(crate) first_task_route: Option<fn(&serde_json::Value, &str) -> bool>,
    substitute: &'static str,
    fixture_only: bool,
    tool_approval: bool,
    reads_notices: bool,
    hosted_substitute_resumes: bool,
    launch: Launch,
    real: Option<Launch>,
    real_executable_override: &'static str,
    install: &'static str,
    stage_real: Option<fn(&World, &Path) -> Result<()>>,
    host: for<'a> fn(&'a World, &'a Path, bool, &'a HostProfileSetup<'a>) -> HostLaunch<'a>,
    real_unprompted: Launch,
    reset_substitute: Option<ResetConversation>,
    reset_real: Option<ResetConversation>,
    reset_real_while_held: ResetConversation,
    /// Whether the seat stays with the previous conversation after a real reset.
    pub(crate) real_reset_keeps_seat: bool,
    pub queue_hold_prompt: Option<(&'static str, &'static str)>,
    peer: for<'a> fn(&'a [OsString]) -> Option<PeerResult<'a>>,
    held_launch: Option<HeldLaunch>,
    held_input_launch: Option<HeldLaunch>,
    receipt_gate: Option<ReceiptGate>,
    held_message_stage: Option<&'static str>,
    input_body: fn(&str) -> &str,
}

impl Provider {
    pub(crate) fn reads_notices(&self) -> bool {
        self.reads_notices
    }
}

impl Provider {
    /// Whether this agent can reset a conversation in the chosen fixture mode.
    pub fn supports_conversation_reset(&self, mode: AgentMode) -> bool {
        self.conversation_reset(mode).is_some()
    }

    /// Reset the conversation in the same running agent and window.
    /// Returns the new conversation ID after the provider has observed the change.
    pub async fn reset_conversation(&self, member: &mut Member) -> Result<String> {
        if member.provider() != Some(self.id) {
            return Err(io::Error::other("conversation belongs to a different provider").into());
        }
        let reset = self
            .conversation_reset(member.agent_mode())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::Unsupported,
                    "provider cannot reset in this mode",
                )
            })?;
        let session = reset(member).await?;
        member.record_conversation_reset(session.clone())?;
        Ok(session)
    }

    pub(crate) async fn reset_with_input_held(&self, member: &mut Member) -> Result<()> {
        if member.agent_mode() == AgentMode::Substitute {
            return self.reset_conversation(member).await.map(drop);
        }
        let session = (self.reset_real_while_held)(member).await?;
        member.record_conversation_reset(session)
    }

    fn conversation_reset(&self, mode: AgentMode) -> Option<ResetConversation> {
        match mode {
            AgentMode::Substitute => self.reset_substitute,
            AgentMode::Real => self.reset_real,
        }
    }

    pub(crate) fn holds_turn(&self) -> bool {
        self.held_launch.is_some()
    }

    pub(crate) async fn arm_tool_approval(
        &self,
        member: &mut Member,
    ) -> Result<Option<UnixListener>> {
        if !self.tool_approval {
            return Ok(None);
        }
        let status = member.provider_event("approval-pending").await?;
        let signal = status["approval_signal"].as_str().ok_or_else(invalid)?;
        if status["confirmation_pending"] != true || status["queued_inputs"] != 0 {
            return Err(io::Error::other("expected an unanswered approval before delivery").into());
        }
        Ok(Some(UnixListener::bind(signal)?))
    }

    pub fn defers_receipts(&self) -> bool {
        self.receipt_gate.is_some()
    }

    pub(crate) async fn start_with_held_turn(
        &self,
        world: &World,
        name: &str,
        prefix: &str,
    ) -> Result<(Member, Box<dyn HeldTurn>)> {
        self.start_held_turn(world, name, prefix, QueueReply::Send, None)
            .await
    }

    pub(crate) async fn start_with_turn_control(
        &self,
        world: &World,
        name: &str,
    ) -> Result<(Member, Box<dyn HeldTurn>)> {
        let launch = self
            .held_input_launch
            .or(self.held_launch)
            .ok_or_else(|| io::Error::other("provider cannot control a turn"))?;
        launch(world, name, "", QueueReply::Controlled, None).await
    }

    pub(crate) async fn start_with_lost_pickup(
        &self,
        world: &World,
        name: &str,
        prefix: &str,
    ) -> Result<(Member, Box<dyn HeldTurn>)> {
        self.start_held_turn(world, name, prefix, QueueReply::HiddenDrop, None)
            .await
    }

    /// Start the existing substitute turn gate in a host-owned terminal.
    pub async fn start_in_with_held_turn<'a>(
        &self,
        world: &'a World,
        name: &'a str,
        launcher: &'a TerminalLauncher<'a>,
        prefix: &'a str,
    ) -> Result<(Member, Box<dyn HeldTurn>)> {
        self.start_held_turn(world, name, prefix, QueueReply::Send, Some(launcher))
            .await
    }

    async fn start_held_turn<'a>(
        &self,
        world: &'a World,
        name: &'a str,
        prefix: &'a str,
        reply: QueueReply,
        launcher: Option<&'a TerminalLauncher<'a>>,
    ) -> Result<(Member, Box<dyn HeldTurn>)> {
        let launch = self
            .held_launch
            .filter(|_| world.agents() == AgentMode::Substitute)
            .ok_or_else(|| io::Error::other("provider cannot hold a turn"))?;
        launch(world, name, prefix, reply, launcher).await
    }

    pub(crate) fn holds_socket_input(&self, mode: AgentMode) -> bool {
        mode == AgentMode::Substitute && self.held_input_launch.is_some()
    }

    /// Keep matching input in the substitute receiver until the gate is released.
    pub async fn start_with_held_input(
        &self,
        world: &World,
        name: &str,
        prefix: &str,
    ) -> Result<(Member, Box<dyn HeldTurn>)> {
        let launch = self
            .held_input_launch
            .or(self.held_launch)
            .filter(|_| world.agents() == AgentMode::Substitute)
            .ok_or_else(|| io::Error::other("provider cannot hold input"))?;
        launch(world, name, prefix, QueueReply::Send, None).await
    }

    /// Start a substitute whose matching queue request is kept while its reply is lost.
    /// The returned gate signals after the queue insertion and the reply connection closes.
    pub async fn start_with_lost_queue_reply(
        &self,
        world: &World,
        name: &str,
        prefix: &str,
    ) -> Result<(Member, Box<dyn HeldTurn>)> {
        self.start_held_turn(world, name, prefix, QueueReply::Drop, None)
            .await
    }

    pub(crate) async fn start_with_held_receipts(
        &self,
        world: &World,
        name: &str,
        prefix: &str,
    ) -> Result<Member> {
        let gate = self
            .receipt_gate
            .as_ref()
            .ok_or_else(|| io::Error::other("provider cannot defer a Receipt"))?;
        self.start_with(world, name, &[(gate.environment)(prefix)])
            .await
    }

    pub async fn start_unprompted(&self, world: &World, name: &str) -> Result<Member> {
        match world.agents() {
            AgentMode::Real => (self.real_unprompted)(world, name, &[], None, None).await,
            AgentMode::Substitute => self.start(world, name).await,
        }
    }

    pub(crate) async fn start_selected(
        &self,
        world: &World,
        name: &str,
        team: &str,
        member: Option<&str>,
    ) -> Result<Member> {
        if self.id != "codex" || world.agents() != AgentMode::Substitute {
            return Err(
                io::Error::other("the explicit Team fixture requires substitute Codex").into(),
            );
        }
        codex::start_selected(world, name, team, member).await
    }

    pub async fn start(&self, world: &World, name: &str) -> Result<Member> {
        self.start_with(world, name, &[]).await
    }

    pub async fn start_with(
        &self,
        world: &World,
        name: &str,
        environment: &[(&str, &str)],
    ) -> Result<Member> {
        if let Some(launcher) = &world.member_launcher {
            return launcher(world, self, name, environment).await;
        }
        let launch = self
            .launcher(world.agents())
            .ok_or_else(|| io::Error::other(format!("{} has no real agent launcher", self.name)))?;
        launch(world, name, environment, None, None).await
    }

    pub(crate) async fn start_on(
        &self,
        world: &World,
        name: &str,
        terminal: Terminal,
    ) -> Result<Member> {
        let launch = self
            .launcher(world.agents())
            .ok_or_else(|| io::Error::other("no agent launcher"))?;
        launch(
            world,
            name,
            &[],
            Some(LaunchTerminal::Reuse(Box::new(terminal))),
            None,
        )
        .await
    }

    /// Reopen an existing session in a new or retained ordinary terminal.
    pub async fn resume(
        &self,
        world: &World,
        name: &str,
        terminal: Option<Terminal>,
        session: &str,
    ) -> Result<Member> {
        let launch = self
            .launcher(world.agents())
            .ok_or_else(|| io::Error::other(format!("{} cannot resume in this mode", self.name)))?;
        let terminal = terminal.map(|terminal| LaunchTerminal::Reuse(Box::new(terminal)));
        launch(world, name, &[], terminal, Some(session)).await
    }

    pub async fn start_in<'a>(
        &self,
        world: &'a World,
        name: &'a str,
        launcher: &'a TerminalLauncher<'a>,
    ) -> Result<Member> {
        self.start_in_with_session(world, name, launcher, &[], None)
            .await
    }

    pub async fn start_in_session<'a>(
        &self,
        world: &'a World,
        name: &'a str,
        launcher: &'a TerminalLauncher<'a>,
        session: &'a str,
    ) -> Result<Member> {
        self.start_in_with_session(world, name, launcher, &[], Some(session))
            .await
    }

    pub async fn start_in_with<'a>(
        &self,
        world: &'a World,
        name: &'a str,
        launcher: &'a TerminalLauncher<'a>,
        environment: &'a [(&'a str, &'a str)],
    ) -> Result<Member> {
        self.start_in_with_session(world, name, launcher, environment, None)
            .await
    }

    async fn start_in_with_session<'a>(
        &self,
        world: &'a World,
        name: &'a str,
        launcher: &'a TerminalLauncher<'a>,
        environment: &'a [(&'a str, &'a str)],
        session: Option<&'a str>,
    ) -> Result<Member> {
        let launch = self
            .launcher(world.agents())
            .ok_or_else(|| io::Error::other(format!("{} has no real agent launcher", self.name)))?;
        launch(
            world,
            name,
            environment,
            Some(LaunchTerminal::External(launcher)),
            session,
        )
        .await
    }

    /// Start a hosted substitute with the selected Codex conversation lifecycle.
    pub async fn start_in_with_codex_start<'a>(
        &'a self,
        world: &'a World,
        name: &'a str,
        launcher: &'a TerminalLauncher<'a>,
        start: HostedCodexStart,
    ) -> Result<Member> {
        self.start_in_with(world, name, launcher, start.environment())
            .await
    }

    /// Start an ordinary hosted Codex substitute whose shared-store pickup is held.
    pub async fn start_in_ordinary_codex_with_held_pickup<'a>(
        &'a self,
        world: &'a World,
        name: &'a str,
        launcher: &'a TerminalLauncher<'a>,
        prefix: &'a str,
    ) -> Result<(Member, Box<dyn HeldTurn>)> {
        if self.id != "codex" || world.agents() != AgentMode::Substitute {
            return Err(
                io::Error::other("the shared-store pickup gate requires substitute Codex").into(),
            );
        }
        codex::start_in_ordinary_with_held_pickup(world, name, launcher, prefix).await
    }

    pub fn terminal_agent(&self) -> &'static str {
        self.substitute
    }

    /// Whether the substitute opens an existing conversation in a host window.
    pub fn hosted_substitute_resumes(&self) -> bool {
        self.hosted_substitute_resumes
    }

    pub(crate) async fn reopen(
        &self,
        world: &World,
        name: &str,
        terminal: Terminal,
    ) -> Result<Member> {
        let launch = self
            .launcher(world.agents())
            .ok_or_else(|| io::Error::other(format!("{} cannot reopen in this mode", self.name)))?;
        launch(
            world,
            name,
            &[],
            Some(LaunchTerminal::Reuse(Box::new(terminal))),
            None,
        )
        .await
    }

    fn launcher(&self, mode: AgentMode) -> Option<Launch> {
        match mode {
            AgentMode::Substitute => Some(self.launch),
            AgentMode::Real => self.real,
        }
    }
}

macro_rules! register {
    ($($agent:ident),+ $(,)?) => {
        $(pub mod $agent;)+
        pub const PROVIDERS: &[Provider] = &[$($agent::PROVIDER),+];
    };
}

register! {
    agy,
    claude,
    codex,
}

/// Register the fixture's tool and capabilities for runner discovery.
pub fn list() {
    for provider in PROVIDERS {
        let mut flags = Vec::new();
        if provider.fixture_only {
            flags.push("fixture-only");
        }
        if provider.real.is_some() && cfg!(target_os = "macos") {
            flags.push("real");
        }
        if provider.holds_turn() {
            flags.push("hold-turn");
        }
        if provider.held_input_launch.is_some() {
            flags.push("hold-input");
        }
        if provider.defers_receipts() {
            flags.push("defer-receipt");
        }
        println!(
            "@agent\t{}\t{}\t{}\t{}\t{}",
            provider.id,
            provider.substitute,
            provider.real_executable_override,
            provider.install,
            flags.join(","),
        );
    }
}

/// Resolve the coordinator and member assigned by the runner.
pub fn available(mode: AgentMode) -> Result<Vec<&'static Provider>> {
    let team = std::env::var("AZAMI_E2E_TEAM")?;
    team.split(',')
        .map(|id| {
            PROVIDERS
                .iter()
                .find(|provider| provider.id == id && provider.launcher(mode).is_some())
                .ok_or_else(|| {
                    io::Error::other(format!("Runner selected an unsupported provider: {id}"))
                        .into()
                })
        })
        .collect()
}

pub(crate) async fn stage_substitutes(root: &Path, peer: &Path) -> io::Result<Option<agy::Server>> {
    let team = env::var("AZAMI_E2E_TEAM").unwrap_or_default();
    let mut server = None;
    for provider in PROVIDERS {
        if provider.fixture_only && !team.split(',').any(|id| id == provider.id) {
            continue;
        }
        rustix::fs::link(peer, root.join("bin").join(provider.substitute))?;
        if provider.fixture_only {
            server = Some(agy::Server::start(root).await?);
        }
    }
    Ok(server)
}

pub(crate) async fn peer(args: &[OsString]) -> io::Result<()> {
    match PROVIDERS.iter().find_map(|provider| (provider.peer)(args)) {
        Some(run) => run.await,
        None => Err(io::ErrorKind::InvalidData.into()),
    }
}

pub(crate) fn reads_notices(member: &Member) -> bool {
    PROVIDERS
        .iter()
        .any(|provider| Some(provider.id) == member.provider() && provider.reads_notices)
}

pub(crate) fn has_task_input(member: &Member, task: &str, summary: &str) -> Result<bool> {
    crate::team::one_input(task_input_count(member, task, summary)?)
}

pub(crate) fn task_input_count(member: &Member, task: &str, summary: &str) -> Result<usize> {
    let read = member
        .has_notice_body(Some(crate::team::NoticeKind::Task), Some(task), summary)?
        .unwrap_or(false);
    let inline = member
        .inputs()?
        .iter()
        .filter(|input| task_input_matches(member, input, task, summary))
        .count();
    Ok(inline + usize::from(read))
}

pub(crate) fn task_input_matches(member: &Member, input: &str, task: &str, summary: &str) -> bool {
    let body = input_body(member, input);
    task_payload_matches(body, task, summary)
        || (reads_notices(member)
            && body
                .rsplit_once("\n\n[azami-delivery:v3 ")
                .and_then(|(_, frame)| frame.strip_suffix(']'))
                .is_some_and(|reference| {
                    reference.len() == 8
                        && reference.bytes().all(|byte| byte.is_ascii_hexdigit())
                        && task_payload_matches(body, reference, summary)
                }))
}

fn task_payload_matches(body: &str, task: &str, summary: &str) -> bool {
    let short = task
        .strip_prefix("task:assign-")
        .filter(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .and_then(|id| id.get(..8));
    let mut lines = body.lines();
    let header = lines.next().unwrap_or_default();
    header == crate::codex_task_prompt(task)
        || (header
            .strip_prefix("Task ")
            .and_then(|header| header.split_whitespace().next())
            .is_some_and(|id| id == task || short == Some(id))
            && lines.any(|line| line == summary))
}

pub(crate) fn input_body<'a>(member: &Member, input: &'a str) -> &'a str {
    PROVIDERS
        .iter()
        .find(|provider| Some(provider.id) == member.provider())
        .map_or(input, |provider| (provider.input_body)(input))
}

pub(crate) fn held_message_stage(member: &Member) -> Result<&'static str> {
    PROVIDERS
        .iter()
        .find(|provider| Some(provider.id) == member.provider())
        .and_then(|provider| provider.held_message_stage)
        .ok_or_else(|| io::Error::other("provider cannot report a held Message stage").into())
}

pub(crate) async fn release_receipt(member: &mut Member, marker: &str) -> Result<()> {
    let gate = PROVIDERS
        .iter()
        .find(|provider| Some(provider.id) == member.provider())
        .and_then(|provider| provider.receipt_gate.as_ref())
        .ok_or_else(|| io::Error::other("provider cannot release a Receipt"))?;
    (gate.release)(member, marker).await
}

pub(crate) use codex::start_with_held_steer;

impl Provider {
    fn real_executable(&self) -> Result<std::path::PathBuf> {
        std::env::var_os(self.real_executable_override)
            .map(std::path::PathBuf::from)
            .ok_or_else(|| io::Error::other(format!("Runner did not resolve {}", self.name)).into())
    }
}

pub(crate) fn stage_real(world: &World) -> Result<()> {
    let team = available(AgentMode::Real)?;
    for provider in PROVIDERS
        .iter()
        .filter(|provider| team.iter().any(|selected| provider.id == selected.id))
    {
        if let Some(stage) = provider.stage_real {
            stage(world, &provider.real_executable()?)?;
        }
    }
    Ok(())
}

impl QueueReply {
    fn signal(self) -> &'static str {
        match self {
            Self::Send | Self::Controlled => "queued",
            Self::Drop | Self::HiddenDrop => "queued-reply-dropped",
        }
    }
}

struct InputGate {
    queued: UnixListener,
    queued_path: PathBuf,
    release_path: PathBuf,
    deadline: Instant,
    reply: QueueReply,
}

impl InputGate {
    fn new(world: &World, member: &str, reply: QueueReply) -> Result<Self> {
        let queued_path = world.root().join(format!("{member}-queue.sock"));
        Ok(Self {
            queued: UnixListener::bind(&queued_path)?,
            queued_path,
            release_path: world.root().join(member).join("turn.sock"),
            deadline: world.deadline.at(),
            reply,
        })
    }

    fn environment<'a>(&'a self, prefix: &'a str) -> Result<Vec<(&'a str, &'a str)>> {
        let queued_path = self.queued_path.to_str().ok_or_else(invalid)?;
        let mut environment = vec![
            ("AZAMI_E2E_HOLD_TURN_INPUT", prefix),
            ("AZAMI_E2E_QUEUED_SIGNAL", queued_path),
        ];
        if matches!(self.reply, QueueReply::Drop) {
            environment.push(("AZAMI_E2E_DROP_QUEUE_REPLY", "1"));
        }
        match self.reply {
            QueueReply::Controlled => environment.push(("AZAMI_E2E_CONTROL_TURN", "1")),
            QueueReply::HiddenDrop => environment.push(("AZAMI_E2E_HIDDEN_PICKUP", "reply-lost")),
            _ => {}
        }
        Ok(environment)
    }

    async fn wait_for_queue_signal(&self, reply: QueueReply) -> Result<String> {
        let [input] = timeout_at(
            self.deadline.min(Instant::now() + Duration::from_secs(8)),
            async {
                let (socket, _) = self.queued.accept().await?;
                read_turn_signal(socket, reply.signal()).await
            },
        )
        .await
        .map_err(|_| io::Error::other("the provider did not acknowledge the held input"))??
        .try_into()
        .map_err(|_| io::Error::other("expected one held input per queue acknowledgment"))?;
        Ok(input)
    }

    async fn control_turn(&self, command: &[u8], expected: &str) -> Result<Vec<String>> {
        timeout_at(self.deadline, async {
            let mut socket = UnixStream::connect(&self.release_path).await?;
            socket.write_all(command).await?;
            read_turn_signal(socket, expected).await
        })
        .await?
        .map_err(Into::into)
    }
}

impl HeldTurn for InputGate {
    fn wait_for_queue(&self) -> ActionResult<'_, String> {
        Box::pin(self.wait_for_queue_signal(self.reply))
    }

    fn wait_for_queue_ack(&self) -> ActionResult<'_, String> {
        Box::pin(self.wait_for_queue_signal(QueueReply::Send))
    }

    fn finish_without_pickup(&self) -> io::Result<()> {
        std::fs::write(self.release_path.with_file_name("compaction-finished"), [])
    }

    fn begin_held_turn(&self) -> ActionResult<'_> {
        Box::pin(async { self.control_turn(b"begin\n", "begun").await.map(drop) })
    }

    fn release(&self) -> ActionResult<'_, Vec<String>> {
        Box::pin(self.control_turn(b"release\n", "released"))
    }
}

async fn write_turn_signal(mut socket: UnixStream, state: &str, inputs: &[&str]) -> io::Result<()> {
    let mut frame = serde_json::to_vec(&(state, inputs))?;
    frame.push(b'\n');
    socket.write_all(&frame).await
}

async fn read_turn_signal(socket: UnixStream, expected: &str) -> io::Result<Vec<String>> {
    let mut received = String::new();
    BufReader::new(socket).read_line(&mut received).await?;
    let (state, inputs): (String, Vec<String>) = serde_json::from_str(&received)?;
    if state != expected {
        return Err(io::Error::other(format!(
            "Expected held input signal {expected:?}"
        )));
    }
    Ok(inputs)
}

fn holds_input(body: &str) -> bool {
    env::var("AZAMI_E2E_HOLD_TURN_INPUT").is_ok_and(|prefix| {
        !prefix.is_empty() && body.lines().any(|line| line.starts_with(&prefix))
    })
}

impl Provider {
    pub async fn prepare_host<'a>(
        &self,
        world: &'a World,
        directory: &'a Path,
        direct: bool,
        setup: &'a HostProfileSetup<'a>,
    ) -> Result<crate::real::HostConversation> {
        (self.host)(world, directory, direct, setup).await
    }

    pub async fn prepare_resumed_claude_host(
        &self,
        world: &World,
        directory: &Path,
        session: &str,
        setup: &HostProfileSetup<'_>,
    ) -> Result<crate::real::HostConversation> {
        if self.id != "claude-code" {
            return Err(io::Error::other("a resumed Claude profile requires Claude Code").into());
        }
        claude::ordinary::prepare_host(world, directory, Some(session), setup).await
    }

    pub async fn prepare_shared_codex_host<'a>(
        &self,
        world: &'a World,
        directory: &'a Path,
        direct: bool,
        setup: &'a HostProfileSetup<'a>,
    ) -> Result<crate::real::HostConversation> {
        if self.id != "codex" {
            return Err(io::Error::other("the shared Codex profile requires Codex").into());
        }
        codex::ordinary::prepare_host_with_profile(
            world,
            directory,
            direct,
            setup,
            world.root().join("home/.codex"),
            true,
        )
        .await
    }

    pub fn external_conversation(
        &self,
        window: crate::real::RealConversation<'static>,
        pid: u32,
        label: String,
        world: &World,
    ) -> Member {
        Member::external_real(self.id, window, pid, label, world)
    }
}

#[test]
fn a_reading_instruction_is_task_input_without_the_summary() {
    let task = "task:assign-ab038fa5000000000000000000000001";
    let body = crate::codex_task_prompt(task);
    assert!(task_payload_matches(
        &body,
        task,
        "Summary absent from the input."
    ));
    assert!(!task_payload_matches(
        &body,
        "task:other",
        "Summary absent from the input."
    ));
}
