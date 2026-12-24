//! Launch real Codex on an ordinary terminal.

use std::{
    fs,
    io::{self, Write as _},
    path::Path,
};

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
    let root = world.root();
    let mut digest = sha2::Sha256::new();
    use sha2::Digest as _;
    let receipt = root.join("runtime/azami-hooks/receipt.sock");
    let credentials = root.join("data/azami/credentials");
    let origin = format!("{}/", world.origin());
    for part in [
        receipt.as_os_str(),
        credentials.as_os_str(),
        origin.as_ref(),
    ] {
        let bytes = part.as_encoded_bytes();
        digest.update(bytes.len().to_le_bytes());
        digest.update(bytes);
    }
    let suffix = digest.finalize()[..10]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let uid = rustix::process::geteuid().as_raw();
    let tmp = Path::new("/tmp").canonicalize()?;
    let native = tmp.join(format!("azami-cn-{uid}-{suffix}"));
    writeln!(
        fs::OpenOptions::new().append(true).open(&policy)?,
        "(allow file-write* (subpath {}) (subpath {}))",
        serde_json::json!(&native),
        serde_json::json!(tmp.join(format!("codex-daemon-{uid}"))),
    )?;
    writeln!(
        fs::OpenOptions::new()
            .append(true)
            .open(profile.join("config.toml"))?,
        "\n[tui]\ndisable_paste_burst = true",
    )?;
    install_hooks(world, &directory, &profile, &policy, &command, None).await?;
    command.args(["--lang", "en", "agent", "create", "codex"]);
    let mut window = TerminalConversation::start(Launch {
        command,
        terminal,
        ready: "Ask Codex to do anything",
        directory: &directory,
        profile,
        inputs: codex::inputs,
        model,
        control,
        deadline: world.deadline,
        submit: None,
        turn_finished: codex::turn_finished,
    })
    .await?;
    let owner = window
        .pid()
        .ok_or_else(|| io::Error::other("managed Codex exited"))?;
    let deadline = world
        .deadline
        .min(tokio::time::Instant::now() + std::time::Duration::from_secs(8));
    let (pid, delivery_socket) = tokio::time::timeout_at(deadline, async {
        loop {
            for candidate in fs::read_dir(&native).into_iter().flatten().flatten() {
                let Ok(record) = fs::read(candidate.path().join("launch.json")) else {
                    continue;
                };
                let Ok(launch) = serde_json::from_slice::<serde_json::Value>(&record) else {
                    continue;
                };
                if let (Some(guardian), Some(server)) =
                    (launch["guardian"].as_u64(), launch["server"].as_u64())
                {
                    let parent = tokio::process::Command::new("/bin/ps")
                        .args(["-p", &guardian.to_string(), "-o", "ppid="])
                        .output()
                        .await?;
                    if parent.status.success()
                        && String::from_utf8_lossy(&parent.stdout).trim() == owner.to_string()
                    {
                        let pid = u32::try_from(server).map_err(io::Error::other)?;
                        return Ok::<_, io::Error>((pid, candidate.path().join("app.sock")));
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .map_err(|_| io::Error::other("managed Codex did not publish its App Server"))??;
    window.provider_pid = Some(pid);
    window.delivery_socket = Some(delivery_socket);
    Ok(window)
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
        crate::Member::real_conversation(super::PROVIDER.id, window, world)
    })
}
async fn install_hooks(
    world: &World,
    directory: &Path,
    profile: &Path,
    policy: &Path,
    command: &tokio::process::Command,
    setup: Option<&crate::providers::HostProfileSetup<'_>>,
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
    if let Some(setup) = setup {
        setup(profile.to_path_buf()).await?;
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
    setup: &crate::providers::HostProfileSetup<'_>,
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
    install_hooks(world, directory, &profile, &policy, &command, Some(setup)).await?;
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
