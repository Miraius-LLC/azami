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

pub(crate) fn reserve_native_root(root: &Path, origin: &str) -> io::Result<tempfile::TempDir> {
    // Reserve this World's exact socket root before the fixture can launch a child.
    let mut digest = sha2::Sha256::new();
    use sha2::Digest as _;
    let receipt = root.join("runtime/azami-hooks/receipt.sock");
    let credentials = root.join("data/azami/credentials");
    let origin = format!("{origin}/");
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
    use std::os::unix::fs::PermissionsExt as _;
    tempfile::Builder::new()
        .prefix(&format!("azami-cn-{uid}-{suffix}"))
        .rand_bytes(0)
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
}

async fn start_codex(
    world: &World,
    name: &str,
    session: Option<&str>,
    retained: Option<&crate::world::Terminal>,
) -> Result<TerminalConversation> {
    let directory = world.root().join(name);
    let runtime = if session.is_some() {
        tempfile::Builder::new()
            .prefix("reopen-")
            .tempdir_in(&directory)?
            .keep()
    } else {
        fs::create_dir(&directory)?;
        directory.clone()
    };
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
    let policy = sandbox(&runtime, world.root(), model.address, service, None)?;
    let control = Control::new(&runtime.join("tool.sock"), &world.peer, world.binary())?;
    let (mut command, terminal) = match retained {
        Some(terminal) => world.terminal_on_profile(world.binary(), &policy, terminal)?,
        None => world.terminal_with_profile(world.binary(), &policy)?,
    };
    codex::configure(&mut command, &profile, &directory, model.address)?;
    let native = world.codex_root()?.canonicalize()?;
    let tmp = native.parent().expect("Codex root has a parent");
    let uid = rustix::process::geteuid().as_raw();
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
    let seed = session.is_none() && std::env::var_os("AZAMI_E2E_SEED_CODEX_RESUME").is_some();
    let seeded = if seed {
        Some(seed_session(world, &policy, &directory, &command).await?)
    } else {
        None
    };
    if let Some(session) = session.or(seeded.as_deref()) {
        command.args(["--", "resume", session]);
    }
    let command = match retained {
        Some(terminal) => world.retained_launch(terminal, command, &runtime)?,
        None => command,
    };
    let mut window = TerminalConversation::start(Launch {
        command,
        terminal,
        ready: "Ask Codex to do anything",
        directory: &runtime,
        profile,
        inputs: codex::inputs,
        model,
        control,
        deadline: world.deadline.at(),
        submit: None,
        turn_finished: codex::turn_finished,
    })
    .await?;
    let owner = fs::read_to_string(runtime.join("terminal-agent.pid"))
        .ok()
        .and_then(|value| value.parse().ok())
        .or_else(|| window.pid())
        .ok_or_else(|| io::Error::other("managed Codex exited"))?;
    let deadline = world
        .deadline
        .at()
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
    window.conversation.set_session_identity(control_session_id);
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
        if matches!(terminal, Some(crate::world::LaunchTerminal::External(_)))
            || !environment.is_empty()
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "real Codex needs an ordinary terminal",
            )
            .into());
        }
        let retained = match terminal.as_ref() {
            Some(crate::world::LaunchTerminal::Reuse(terminal)) => Some(terminal.as_ref()),
            _ => None,
        };
        let window = start_codex(world, name, session, retained).await?;
        crate::Member::real_conversation(super::PROVIDER.id, window, world)
    })
}
fn control_session_id(profile: &Path, marker: &str) -> Result<uuid::Uuid> {
    let inputs = codex::inputs(profile)?;
    let input = inputs
        .iter()
        .find(|input| input.text.lines().any(|line| line == marker))
        .ok_or_else(|| io::Error::other("no conversation recorded the fixture prompt"))?;
    let stem = input
        .conversation
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let suffix = stem
        .get(stem.len().saturating_sub(36)..)
        .unwrap_or_default();
    Ok(uuid::Uuid::parse_str(suffix)?)
}

async fn seed_session(
    world: &World,
    policy: &Path,
    directory: &Path,
    launch: &tokio::process::Command,
) -> Result<String> {
    let mut command = world.command_in_sandbox(&world.root().join("bin/codex"), policy)?;
    command
        .envs(
            launch
                .as_std()
                .get_envs()
                .filter_map(|(key, value)| value.map(|value| (key, value))),
        )
        .current_dir(directory)
        .kill_on_drop(true)
        .args([
            "exec",
            "--skip-git-repo-check",
            "--json",
            "Prepare an isolated conversation.",
        ]);
    let output = tokio::time::timeout_at(world.deadline.at(), command.output()).await??;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "Codex could not seed a resumable conversation: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    let stdout = String::from_utf8(output.stdout)?;
    for line in stdout.lines() {
        let event: serde_json::Value = serde_json::from_str(line)?;
        if event["type"] == "thread.started"
            && let Some(id) = event["thread_id"].as_str()
        {
            return Ok(uuid::Uuid::parse_str(id)?.to_string());
        }
    }
    Err(io::Error::other("Codex seed produced no thread ID").into())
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
    codex::trust_fixture_hook(trust, directory, profile, world.deadline.at()).await?;
    Ok(())
}

pub(super) async fn prepare_host(
    world: &World,
    directory: &Path,
    direct: bool,
    setup: &crate::providers::HostProfileSetup<'_>,
) -> Result<crate::real::HostConversation> {
    prepare_host_with_profile(world, directory, direct, setup, directory.join("profile"), false).await
}

pub(crate) async fn prepare_host_with_profile(
    world: &World,
    directory: &Path,
    direct: bool,
    setup: &crate::providers::HostProfileSetup<'_>,
    profile: std::path::PathBuf,
    shared: bool,
) -> Result<crate::real::HostConversation> {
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
        world.codex_root()?;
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
    let cold_delivery = direct && std::env::var_os("AZAMI_E2E_COLD_WINDOW_DELIVERY").is_some();
    let project = if shared { world.root().canonicalize()? } else { directory.to_path_buf() };
    if !shared || !profile.join("config.toml").exists() {
        codex::configure(&mut command, &profile, &project, model.address)?;
        if cold_delivery {
            fs::write(profile.join("fixture.config.toml"), "model = \"fixture\"\n")?;
        } else {
            // Keep the fixture's typed text separate from the Enter that submits it.
            writeln!(
                fs::OpenOptions::new().append(true).open(profile.join("config.toml"))?,
                "\n[tui]\ndisable_paste_burst = true"
            )?;
        }
        install_hooks(world, &project, &profile, &policy, &command, Some(setup)).await?;
    } else {
        codex::configure_launch(&mut command, &profile, &project);
        if !direct {
            // The dedicated App Server reads the profile before the TUI applies its overrides.
            let path = profile.join("config.toml");
            let config = fs::read_to_string(&path)?;
            let endpoint = config.lines().find(|line| line.starts_with("base_url = "))
                .ok_or_else(|| io::Error::other("the shared Codex fixture has no model endpoint"))?;
            let new_endpoint = format!(r#"base_url = "http://{}/v1""#, model.address);
            fs::write(path, config.replacen(endpoint, &new_endpoint, 1))?;
        }
    }
    if cold_delivery {
        command.args(["--profile", "fixture"]);
    }
    if shared {
        if !direct {
            command.arg("--");
        }
        command.args(["-c", &format!("model_providers.fixture.base_url=\"http://{}/v1\"", model.address)]);
    }
    let mut ready = &[
        "Codex conversation ready",
        "OpenAI Codex",
        "Ask Codex to do anything",
    ][..];
    if direct && let Ok(modal) = std::env::var("AZAMI_E2E_COLD_WINDOW_MODAL") {
        let path = profile.join("config.toml");
        let mut config = fs::read_to_string(&path)?;
        ready = match modal.as_str() {
            "trust" => {
                config = config.replace(
                    &format!("[projects.{}]\ntrust_level = \"trusted\"\n", serde_json::json!(directory)),
                    "",
                );
                &["Trust this folder?"]
            }
            "hooks" => {
                config.truncate(config.find("\n[hooks.state.").ok_or_else(|| io::Error::other("fixture has no trusted hooks"))?);
                &["Hooks need review"]
            }
            "update" => {
                config = config.replace("check_for_update_on_startup = false", "check_for_update_on_startup = true");
                fs::write(profile.join("version.json"), r#"{"latest_version":"0.181.0","last_checked_at":"2099-01-01T00:00:00Z"}"#)?;
                command.env("CODEX_MANAGED_BY_NPM", "1");
                &["Update available"]
            }
            "login" => {
                config = config.replace("model_provider = \"fixture\"", "model_provider = \"openai\"");
                fs::remove_file(profile.join("auth.json"))?;
                command.env_remove("OPENAI_API_KEY")
                    .env("OPENAI_BASE_URL", format!("http://{}/v1", model.address));
                &["Welcome to Codex"]
            }
            _ => return Err(io::Error::other(format!("unknown cold-window fixture {modal}")).into()),
        };
        fs::write(path, config)?;
    }
    Ok(crate::real::HostConversation {
        command,
        profile,
        inputs: codex::inputs,
        model,
        control,
        finish_turn: codex::turn_finished,
        input_timeout: if direct {
            // The embedded app server polls the shared queue every ten seconds.
            std::time::Duration::from_secs(12)
        } else {
            crate::team::DEFAULT_INPUT_TIMEOUT
        },
        ready,
    })
}

pub(in crate::providers) async fn reset_conversation(member: &mut crate::Member) -> Result<String> {
    use futures_util::{SinkExt as _, StreamExt as _};
    use serde_json::json;
    use tokio_tungstenite::{client_async, tungstenite::Message};

    let previous = member.control_session_id()?.to_string();
    let socket = tokio::net::UnixStream::connect(member.real_delivery_socket()?).await?;
    let (mut app, _) = client_async("ws://localhost", socket).await?;
    super::peer_request(&mut app, json!({
        "id": 1, "method": "initialize",
        "params": { "clientInfo": { "name": "azami-e2e", "version": "0.0.0" } }
    })).await?;
    app.send(Message::Text(json!({"method": "initialized"}).to_string().into())).await?;
    member.wait_for_cli_turn().await?;
    member.send_real_terminal_line("/new")?;
    while let Some(event) = app.next().await {
        let event = event?;
        let Ok(text) = event.to_text() else { continue; };
        let event: serde_json::Value = serde_json::from_str(text)?;
        if event["method"] == "thread/started"
            && let Some(session) = event["params"]["thread"]["id"].as_str()
            && session != previous
        {
            return Ok(session.to_owned());
        }
    }
    Err(io::Error::other("Codex closed the observation connection before thread/started").into())
}
