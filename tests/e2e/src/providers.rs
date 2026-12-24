use std::{ffi::OsString, future::Future, io, path::Path, pin::Pin};

use crate::{
    Member, Result, World,
    world::{AgentMode, LaunchTerminal, Terminal, TerminalLauncher},
};

pub mod claude;
pub mod codex;

pub(crate) use claude::{defer_receipts, release_receipt};
pub(crate) use codex::HeldTurn;

type LaunchResult<'a> = Pin<Box<dyn Future<Output = Result<Member>> + 'a>>;
type Launch = for<'a> fn(
    &'a World,
    &'a str,
    &'a [(&'a str, &'a str)],
    Option<LaunchTerminal<'a>>,
) -> LaunchResult<'a>;
type PeerResult<'a> = Pin<Box<dyn Future<Output = io::Result<()>> + 'a>>;

pub struct Provider {
    id: &'static str,
    pub name: &'static str,
    substitute: &'static str,
    launch: Launch,
    real: Option<Launch>,
    peer: for<'a> fn(&'a [OsString]) -> Option<PeerResult<'a>>,
    task_prompt: Option<fn(&str) -> String>,
    holds_turn: bool,
    defers_receipts: bool,
}

impl Provider {
    pub(crate) fn holds_turn(&self) -> bool {
        self.holds_turn
    }

    pub(crate) fn defers_receipts(&self) -> bool {
        self.defers_receipts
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
        let launch = self
            .launcher(world.agents())
            .ok_or_else(|| io::Error::other(format!("{} has no real agent launcher", self.name)))?;
        launch(world, name, environment, None).await
    }

    pub async fn start_in<'a>(
        &self,
        world: &'a World,
        name: &'a str,
        launcher: &'a TerminalLauncher<'a>,
    ) -> Result<Member> {
        let launch = self
            .launcher(world.agents())
            .ok_or_else(|| io::Error::other(format!("{} has no real agent launcher", self.name)))?;
        launch(world, name, &[], Some(LaunchTerminal::External(launcher))).await
    }

    pub fn terminal_agent(&self) -> &'static str {
        self.substitute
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

pub const PROVIDERS: &[Provider] = &[claude::PROVIDER, codex::PROVIDER];

/// Select adapters by the names of the product's data files, without loading
/// an Azami library or parsing agent-specific configuration.
pub fn available(mode: AgentMode) -> Result<Vec<&'static Provider>> {
    let definitions =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/agent-runtime/definitions");
    let mut files = std::fs::read_dir(definitions)?.collect::<io::Result<Vec<_>>>()?;
    files.sort_by_key(std::fs::DirEntry::file_name);
    let mut available = Vec::new();
    for entry in files {
        let path = entry.path();
        if path.extension().is_none_or(|suffix| suffix != "toml") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|id| id.to_str()) else {
            continue;
        };
        match PROVIDERS
            .iter()
            .find(|provider| provider.id == id && provider.launcher(mode).is_some())
        {
            Some(provider) => available.push(provider),
            None => println!("SKIP {id}: no {mode:?} agent launcher is registered"),
        }
    }
    Ok(available)
}

pub(crate) fn stage_substitutes(root: &Path, peer: &Path) -> io::Result<()> {
    for provider in PROVIDERS {
        rustix::fs::link(peer, root.join("bin").join(provider.substitute))?;
    }
    Ok(())
}

pub(crate) async fn peer(args: &[OsString]) -> io::Result<()> {
    match PROVIDERS.iter().find_map(|provider| (provider.peer)(args)) {
        Some(run) => run.await,
        None => Err(io::ErrorKind::InvalidData.into()),
    }
}

pub(crate) fn has_task_input(member: &Member, task: &str, summary: &str) -> Result<bool> {
    let saw_summary = member.has_input_line(summary)?;
    let Some(prompt) = PROVIDERS
        .iter()
        .find(|provider| Some(provider.id) == member.provider())
        .and_then(|provider| provider.task_prompt)
    else {
        return Ok(saw_summary);
    };
    let saw_prompt = member.check_input_count(&prompt(task))?;
    if saw_summary && saw_prompt {
        return Err(io::Error::other("a conversation received two Task inputs").into());
    }
    Ok(saw_summary || saw_prompt)
}
