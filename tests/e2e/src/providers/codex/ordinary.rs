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
