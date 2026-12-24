//! Launch real Codex on an ordinary terminal.

use std::{fs, io, path::Path};

use super::real as codex;

use crate::{
    Result, World,
    real::{Control, LocalModel, TerminalConversation, sandbox, terminal::Launch},
};

pub fn stage_codex(world: &World, executable: &Path) -> Result<()> {
    let mut executable = fs::File::open(executable)?;
    let mut staged = fs::File::create_new(world.root().join("bin/codex"))?;
    io::copy(&mut executable, &mut staged)?;
    staged.set_permissions(executable.metadata()?.permissions())?;
    Ok(())
}

pub async fn start_codex(world: &World, name: &str) -> Result<TerminalConversation> {
    let directory = world.root().join(name);
    fs::create_dir(&directory)?;
    let profile = directory.join("profile");
    let model = LocalModel::start(codex::router).await?;
    let service = format!(
        "127.0.0.1:{}",
        world
            .origin()
            .rsplit_once(':')
            .expect("local HTTPS origin")
            .1
    )
    .parse()?;
    let policy = sandbox(&directory, world.root(), model.address, service, None)?;
    let control = Control::new(&directory.join("tool.sock"), &world.peer, world.binary())?;
    let (mut command, terminal) = world.terminal_with_profile(world.binary(), &policy)?;
    codex::configure(&mut command, &profile, &directory, model.address)?;
    command.args(["--lang", "en", "agent", "create", "codex"]);
    TerminalConversation::start(Launch {
        command,
        terminal,
        ready: "Waiting | Enter to type",
        directory: &directory,
        profile,
        inputs: codex::inputs,
        model,
        control,
        deadline: world.deadline,
        submit: None,
        turn_finished: codex::turn_finished,
    })
    .await
}

pub(super) fn launch<'a>(
    world: &'a World,
    name: &'a str,
    environment: &'a [(&'a str, &'a str)],
    terminal: Option<crate::world::LaunchTerminal<'a>>,
    session: Option<&'a str>,
) -> crate::providers::LaunchResult<'a> {
    Box::pin(async move {
        if terminal.is_some() || session.is_some() || !environment.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "real Codex needs an ordinary, fresh terminal",
            )
            .into());
        }
        let window = start_codex(world, name).await?;
        crate::Member::real_conversation(super::PROVIDER.id, window, world.deadline)
    })
}
async fn install_hooks(
    world: &World,
    directory: &Path,
    profile: &Path,
    policy: &Path,
    command: &tokio::process::Command,
) -> Result<()> {
    let hooks = world
        .cli()?
        .env("CODEX_HOME", profile)
        .args(["hooks", "install", "--agent", "codex"])
        .output()
        .await?;
    if !hooks.status.success() {
        return Err(io::Error::other(format!(
            "Agent hooks could not be installed in the fixture: {}",
            String::from_utf8_lossy(&hooks.stderr)
        ))
        .into());
    }
    let mut trust = tokio::process::Command::new("/usr/bin/sandbox-exec");
    trust
        .env_clear()
        .envs(
            command
                .as_std()
                .get_envs()
                .filter_map(|(key, value)| value.map(|value| (key, value))),
        )
        .arg("-f")
        .arg(policy)
        .arg(world.root().join("bin/codex"))
        .current_dir(directory)
        .env("RUST_LOG", "error");
    codex::trust_fixture_hook(trust, directory, profile, world.deadline).await?;
    Ok(())
}

pub(super) async fn prepare_host(
    world: &World,
    directory: &Path,
    direct: bool,
) -> Result<crate::real::HostConversation> {
    let profile = directory.join("profile");
    let model = LocalModel::start(codex::router).await?;
    let policy = sandbox(
        directory,
        world.root(),
        model.address,
        world.api_address()?,
        None,
    )?;
    let control = Control::new(&directory.join("tool.sock"), &world.peer, world.binary())?;
    let runtime = world.root().join("bin/codex");
    let mut command = if direct {
        let mut command = world.command_in_sandbox(&runtime, &policy)?;
        // Never open a window on the account's shared App Server.
        command.arg("--no-daemon");
        command
    } else {
        let shim = directory.join("bin");
        fs::create_dir(&shim)?;
        fs::copy(&world.peer, shim.join("codex"))?;
        let staging = world.cli()?;
        let mut command = tokio::process::Command::new(world.binary());
        command.env_clear().envs(
            staging
                .as_std()
                .get_envs()
                .filter_map(|(name, val)| val.map(|val| (name, val))),
        );
        command
            .env(
                "PATH",
                std::env::join_paths([
                    shim,
                    world.root().join("bin"),
                    "/usr/bin".into(),
                    "/bin".into(),
                ])?,
            )
            .env("AZAMI_E2E_AGENT_POLICY", &policy)
            .env("AZAMI_E2E_REAL_PROVIDER", &runtime)
            .args(["--lang", "en", "agent", "create", "codex"]);
        command
    };
    codex::configure(&mut command, &profile, directory, model.address)?;
    // Herdr types into the composer. Keep that text separate from the Enter
    // which submits it in the disposable agent profile.
    use std::io::Write as _;
    writeln!(
        fs::OpenOptions::new()
            .append(true)
            .open(profile.join("config.toml"))?,
        "\n[tui]\ndisable_paste_burst = true"
    )?;
    install_hooks(world, directory, &profile, &policy, &command).await?;
    Ok(crate::real::HostConversation {
        command,
        profile,
        inputs: codex::inputs,
        model,
        control,
        finish_turn: codex::turn_finished,
        ready: &[
            "Codex conversation ready",
            "OpenAI Codex",
            "Ask Codex to do anything",
        ],
    })
}
