//! Keep working Teams through an Azami Server restart or a Herdr restart.

use std::{collections::BTreeMap, io, path::Path, time::Duration};

use azami_e2e::{
    Result, World,
    counts::RESTART_ROUNDS,
    providers::{FOREGROUND_HELPERS, Provider},
    team::Conversation,
    world::AgentMode,
};
use serde_json::Value;
use tokio::time::{Instant, timeout_at};

use crate::{
    formation::{FormedTeam, TeamPanes},
    real::Session,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Restart {
    Server,
    HerdrManual,
    HerdrAutomatic,
    HerdrForegroundHelpers,
}

pub(super) async fn with_foreground_helpers(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    if AgentMode::selected()? != AgentMode::Substitute {
        return Err(io::Error::other("foreground rebind requires substitute agents").into());
    }
    let claude = providers
        .iter()
        .copied()
        .find(|provider| provider.terminal_agent() == "claude");
    let codex = providers
        .iter()
        .copied()
        .find(|provider| provider.terminal_agent() == "codex");
    let (Some(claude), Some(codex)) = (claude, codex) else {
        return Err(
            io::Error::other("foreground rebind requires Claude and Codex substitutes").into(),
        );
    };
    restart(
        binary,
        peer,
        herdr,
        &[claude, codex],
        Restart::HerdrForegroundHelpers,
    )
    .await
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
                Restart::HerdrManual | Restart::HerdrForegroundHelpers => {
                    host.disable_agent_resume_on_restore()?
                }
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
                let restarted_at = Instant::now();
                if mode != Restart::Server {
                    host = host.restart().await?;
                    if mode == Restart::HerdrForegroundHelpers {
                        host = host.with_foreground_helpers();
                    }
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
                } else if mode == Restart::HerdrForegroundHelpers {
                    let result =
                        check_with_foreground_helpers(&host, &mut main, &team, restarted_at).await;
                    if let Err(error) = result {
                        host.stop().await?;
                        world.finish().await?;
                        return Err(error);
                    }
                } else {
                    main.await_windows().await?;
                    neighbor.await_windows().await?;
                }
                main.check(&team, &neighbor, Some(&other), &[], &[]).await?;
                if mode == Restart::HerdrForegroundHelpers {
                    break;
                }
            }
            neighbor.check(&other, &main, Some(&team), &[], &[]).await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}

async fn check_with_foreground_helpers(
    host: &Session,
    main: &mut TeamPanes,
    team: &FormedTeam,
    restarted_at: Instant,
) -> Result<()> {
    let mut interval = tokio::time::interval(Duration::from_millis(100));
    let labels = main.labels().map(str::to_owned);
    let mut view = "unavailable";
    let mut helpers = BTreeMap::new();
    let result = timeout_at(restarted_at + Duration::from_secs(30), async {
        loop {
            interval.tick().await;
            let observed = foreground_helpers(host, &main.lead.pane).await?;
            if helpers.is_empty() && observed.len() == FOREGROUND_HELPERS.len() {
                helpers = observed.clone();
            }
            if !helpers.is_empty() && observed != helpers {
                return Err(
                    io::Error::other("the foreground helpers changed during restoration").into(),
                );
            }
            let output = main
                .lead
                .member
                .cli_response(&["pane", "list"], None)
                .await?;
            if output["status"] != 0 {
                continue;
            }
            let body: Value = serde_json::from_str(output["stdout"].as_str().unwrap_or_default())?;
            let contexts = body["result"]["contexts"].as_array();
            view = if contexts.is_some() { "Member" } else { "Node" };
            if !helpers.is_empty()
                && contexts.into_iter().flatten().any(|context| {
                    context["actor"]["team_id"] == team.id
                        && context["actor"]["member_id"] == "lead"
                        && labels.iter().all(|label| {
                            context["result"]["targets"]
                                .as_array()
                                .is_some_and(|targets| {
                                    targets.iter().any(|target| target["label"] == *label)
                                })
                        })
                })
            {
                return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(restarted_at.elapsed());
            }
        }
    })
    .await;
    match result {
        Ok(Ok(elapsed)) => {
            println!("Foreground rebind: Member inventory after {} ms, with {} persistent helpers", elapsed.as_millis(), helpers.len());
            if elapsed <= Duration::from_secs(8) {
                Ok(())
            } else {
                Err(io::Error::other("foreground rebind exceeded 8 seconds").into())
            }
        }
        Ok(Err(error)) => Err(error),
        Err(_) => Err(io::Error::other(format!(
            "foreground rebind: no Member inventory by 30 seconds (last view: {view}, persistent helpers: {})",
            helpers.len()
        )).into()),
    }
}

async fn foreground_helpers(host: &Session, pane: &str) -> Result<BTreeMap<String, u64>> {
    let info = host
        .invoke(&["pane", "process-info", "--pane", pane])
        .await?;
    Ok(info["result"]["process_info"]["foreground_processes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|process| {
            let name = process["name"].as_str()?.rsplit('/').next()?;
            FOREGROUND_HELPERS
                .contains(&name)
                .then_some((name.to_owned(), process["pid"].as_u64()?))
        })
        .collect())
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
