//! Keep working Teams through an Azami Server restart or a Herdr restart.

use std::{io, path::Path};

use azami_e2e::{
    Result, World, counts::RESTART_ROUNDS, providers::Provider, team::Conversation,
    world::AgentMode,
};

use crate::{
    formation::{FormedTeam, TeamPanes},
    real::Session,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Restart {
    Server,
    HerdrManual,
    HerdrAutomatic,
}

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
    automatic: bool,
) -> Result<()> {
    if automatic {
        return restart(binary, peer, herdr, providers, Restart::HerdrAutomatic).await;
    }
    let server = restart(binary, peer, herdr, providers, Restart::Server).await;
    if AgentMode::selected()? == AgentMode::Real {
        println!(
            "SKIP Herdr restart: restoring a conversation in a restarted host needs a substitute session"
        );
        return server;
    }
    let host = restart(binary, peer, herdr, providers, Restart::HerdrManual).await;
    match (server, host) {
        (Err(server), Err(host)) => {
            Err(io::Error::other(format!("Server restart: {server}; Herdr restart: {host}")).into())
        }
        (server, host) => server.and(host),
    }
}

async fn restart(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
    mode: Restart,
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = match AgentMode::selected()? {
                AgentMode::Substitute => World::start(binary, peer).await?,
                AgentMode::Real => World::start_real(binary, peer).await?,
            };
            let mut host = Session::start(herdr, &world).await?;
            match mode {
                Restart::HerdrManual => host.disable_agent_resume_on_restore()?,
                Restart::HerdrAutomatic => host.prepare_automatic_resume([first, second])?,
                Restart::Server => {}
            }
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut main = TeamPanes::start(&world, &host, "main", first, second).await?;
            let mut neighbor = TeamPanes::start(&world, &host, "neighbor", second, first).await?;
            main.await_windows().await?;
            neighbor.await_windows().await?;
            let team = main.form("main").await?;
            let other = neighbor.form("neighbor").await?;

            for round in 1..=RESTART_ROUNDS {
                let mut _screen = None;
                if mode != Restart::Server {
                    host = host.restart().await?;
                    if mode == Restart::HerdrAutomatic {
                        _screen = Some(host.attach_screen(&world)?);
                    }
                    let inventory = host.invoke(&["pane", "list"]).await?;
                    println!("Herdr restart {round}: {inventory}");
                    main = main
                        .resume(&world, &host, &inventory, [first, second], round)
                        .await?;
                    neighbor = neighbor
                        .resume(&world, &host, &inventory, [second, first], round)
                        .await?;
                } else {
                    if round == 1 {
                        write_around_restart(&mut world, &mut main, &team).await?;
                    } else {
                        world.restart_server().await?;
                    }
                    println!("Server restart {round}");
                }
                if mode == Restart::HerdrAutomatic {
                    main.await_restored_windows(&team).await?;
                    neighbor.await_restored_windows(&other).await?;
                } else {
                    main.await_windows().await?;
                    neighbor.await_windows().await?;
                }
                main.check(&team, &neighbor, Some(&other), &[], &[]).await?;
            }
            neighbor.check(&other, &main, Some(&team), &[], &[]).await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}

async fn write_around_restart(
    world: &mut World,
    panes: &mut TeamPanes,
    team: &FormedTeam,
) -> Result<()> {
    const MESSAGE: &str = "Message submitted around the Server restart.";
    const TASK: &str = "Task submitted around the Server restart.";
    let [recipient, sender] = &mut panes.members;
    let target = format!("id={}", team.members[0]);
    let message = ["message", "write", "member", &target, "--team", &team.id];
    let task = [
        "task",
        "create",
        &target,
        "--summary",
        TASK,
        "--team",
        &team.id,
    ];
    world.stop_server().await?;
    let read = ["task", "list", "--team", &team.id];
    let (message, task, listed, restart) = tokio::join!(
        sender.member.invoke(&message, Some(MESSAGE)),
        panes.lead.member.invoke(&task, None),
        recipient.member.invoke(&read, None),
        world.start_server(),
    );
    println!("Restart Message: {message:?}; restart Task: {task:?}; restart read: {listed:?}");
    restart?;
    message?;
    listed?;
    let task = task?;
    let task_id = task["result"]["task_id"]
        .as_str()
        .ok_or_else(|| io::Error::other("Restart Task had no ID"))?;
    recipient.member.await_input_line(MESSAGE).await?;
    recipient.member.await_task_input(task_id, TASK).await?;
    let messages = sender
        .member
        .invoke(&["message", "list", "--team", &team.id], None)
        .await?;
    assert_eq!(
        messages["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["preview"] == MESSAGE)
            .count(),
        1
    );
    let tasks = panes
        .lead
        .member
        .invoke(&["task", "list", "--team", &team.id, "--all"], None)
        .await?;
    assert_eq!(
        tasks
            .pointer("/result/contexts/0/result/entries")
            .and_then(serde_json::Value::as_array)
            .unwrap()
            .iter()
            .filter(|row| row["summary"] == TASK)
            .count(),
        1
    );
    assert!(recipient.member.has_input_line(MESSAGE)?);
    assert!(recipient.member.has_task_input(task_id, TASK)?);
    println!(
        "PASS all three restart operations succeeded; Message and Task were recorded and received once"
    );

    Ok(())
}
