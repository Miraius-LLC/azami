use std::{env, io, path::Path};

use serde_json::Value;

use crate::{
    Member, Result, World,
    providers::Provider,
    team::Conversation,
    world::{departure::ready_target, formation::SeatedTeam},
};

#[derive(Clone, Copy)]
enum Order<'a> {
    ServerOnly,
    ServerFirst,
    WorkerFirst,
    Replace(&'a Path),
}

const PREVIOUS_BINARY: &str = "AZAMI_E2E_PREVIOUS_AZAMI";
const RESTARTS: [&str; 3] = ["server-only", "server-first", "worker-first"];
const REPLACEMENT: &[&str] = &["replace-builds"];

pub fn events() -> &'static [&'static str] {
    if env::var_os(PREVIOUS_BINARY).is_some() {
        REPLACEMENT
    } else {
        &RESTARTS
    }
}

impl Order<'_> {
    async fn stop(self, world: &mut World) -> Result<()> {
        if !matches!(self, Self::ServerOnly) {
            world.stop_worker_for_restart().await?;
        }
        world.stop_server_for_restart().await
    }

    async fn resume(self, world: &mut World) -> Result<()> {
        match self {
            Self::ServerOnly => world.restart_server().await,
            Self::ServerFirst | Self::Replace(_) => {
                if let Self::Replace(next) = self {
                    world.replace_staged_binary(next)?;
                }
                world.restart_server().await?;
                world.restart_worker(world.cli()?).await
            }
            Self::WorkerFirst => {
                world.spawn_worker(world.cli()?)?;
                world.restart_server().await
            }
        }
    }
}

pub async fn run(binary: &Path, peer: &Path, providers: &[&Provider]) -> Result<()> {
    let recipient = providers
        .iter()
        .copied()
        .find(|provider| provider.holds_turn())
        .ok_or_else(|| io::Error::other("No substitute can hold a turn"))?;
    let sender = providers
        .iter()
        .copied()
        .find(|provider| !std::ptr::eq(*provider, recipient))
        .ok_or_else(|| io::Error::other("No second substitute is available"))?;
    let previous = env::var_os(PREVIOUS_BINARY);
    let [server_only, server_first, worker_first] = RESTARTS;
    let ordinary = [
        (server_only, binary, Order::ServerOnly),
        (server_first, binary, Order::ServerFirst),
        (worker_first, binary, Order::WorkerFirst),
    ];
    let replacement;
    let cases = if let Some(previous) = &previous {
        replacement = [(REPLACEMENT[0], Path::new(previous), Order::Replace(binary))];
        replacement.as_slice()
    } else {
        ordinary.as_slice()
    };
    let mut failed = Vec::new();
    for &(label, start_binary, order) in cases {
        println!("EVENT BEGIN {label}");
        match run_world(start_binary, peer, sender, recipient, order).await {
            Ok(()) => println!("EVENT PASS {label}"),
            Err(error) => {
                eprintln!("FAIL {label}: {error}");
                failed.push(label);
            }
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(format!("failed restart cases: {}", failed.join(", "))).into())
    }
}

async fn run_world(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    recipient: &Provider,
    order: Order<'_>,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let result = exercise(&mut world, sender, recipient, order).await;
    let cleanup = world.finish().await;
    result.and(cleanup)
}

const HELD_PREFIX: &str = "Read your assigned Task ";
const PENDING_MESSAGE: &str = "Read your assigned Task once the Server returns.";
const PENDING_TASK: &str = "Read your assigned Task after planned maintenance.";
const OUTAGE_MESSAGE: &str = "Send this note after the Server returns.";
const OUTAGE_TASK: &str = "Start this work after the Server returns.";

async fn exercise(
    world: &mut World,
    sender: &Provider,
    recipient: &Provider,
    order: Order<'_>,
) -> Result<()> {
    world.start_worker().await?;
    let (reviewer, gate) = recipient
        .start_with_held_turn(world, "reviewer", HELD_PREFIX)
        .await?;
    let mut windows = [
        sender.start(world, "coordinator").await?,
        reviewer,
        sender.start(world, "verifier").await?,
    ];
    let team = SeatedTeam::create(world, &mut windows, "restart-team").await?;
    let [lead, reviewer, verifier] = &mut windows;
    let target = format!("id={}", team.reviewer_id);
    let note = ["message", "write", "member", &target, "--team", &team.id];
    let assignment = |summary| {
        [
            "task",
            "create",
            &target,
            "--team",
            &team.id,
            "--summary",
            summary,
        ]
    };

    verifier.invoke(&note, Some(PENDING_MESSAGE)).await?;
    let pending_task = task_id(&lead.invoke(&assignment(PENDING_TASK), None).await?)?;
    gate.wait_for_queue().await?;
    assert!(
        !reviewer.has_input_line(PENDING_MESSAGE)?,
        "Pending Message entered before shutdown"
    );
    assert!(
        !reviewer.has_task_input(&pending_task, PENDING_TASK)?,
        "Pending Task entered before shutdown"
    );

    order.stop(world).await?;
    let outage_assignment = assignment(OUTAGE_TASK);
    let (message_failure, task_failure) = tokio::join!(
        verifier.invoke_failure(&note, Some(OUTAGE_MESSAGE)),
        lead.invoke_failure(&outage_assignment, None),
    );
    for (operation, failure) in [("Message", message_failure?), ("Task", task_failure?)] {
        assert_eq!(failure["code"], "client_deadline_exceeded", "{failure}");
        println!("REFUSED {operation} while Server was stopped: {failure}");
    }

    order.resume(world).await?;
    tokio::try_join!(
        ready_target(world, lead),
        ready_target(world, reviewer),
        ready_target(world, verifier),
    )?;
    gate.release().await?;

    let messages = verifier
        .invoke(&["message", "list", "--team", &team.id], None)
        .await?;
    let messages = messages
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("Message list has no message rows"))?;
    assert!(
        messages.iter().all(|row| row["preview"] != OUTAGE_MESSAGE),
        "Rejected Message appeared in sent history"
    );
    let tasks = lead
        .invoke(&["task", "list", "--team", &team.id, "--all"], None)
        .await?;
    let tasks = tasks
        .pointer("/result/contexts/0/result/entries")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("Task list has no task rows"))?;
    assert!(
        tasks.iter().all(|row| row["summary"] != OUTAGE_TASK),
        "Rejected Task appeared in the Ledger"
    );
    assert!(
        !reviewer.has_input_line(OUTAGE_MESSAGE)? && !reviewer.has_input_line(OUTAGE_TASK)?,
        "A rejected operation entered the conversation before resubmission"
    );

    verifier.invoke(&note, Some(OUTAGE_MESSAGE)).await?;
    let retried = task_id(&lead.invoke(&outage_assignment, None).await?)?;
    check_inputs(
        lead,
        reviewer,
        verifier,
        OUTAGE_MESSAGE,
        &retried,
        OUTAGE_TASK,
    )
    .await?;
    println!("PASS refused inputs stayed absent until manually submitted");
    let pending = check_inputs(
        lead,
        reviewer,
        verifier,
        PENDING_MESSAGE,
        &pending_task,
        PENDING_TASK,
    )
    .await;
    if pending.is_ok() {
        println!("PASS pre-shutdown inputs entered once after restart");
    }
    let alive = team.check_alive(&mut windows, &[], &[], &[], &[]).await;
    pending.and(alive)
}

fn task_id(response: &Value) -> Result<String> {
    response["result"]["task_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("Accepted Task has no ID").into())
}

async fn check_inputs(
    lead: &Member,
    reviewer: &Member,
    verifier: &Member,
    body: &str,
    task: &str,
    summary: &str,
) -> Result<()> {
    reviewer.await_input_line(body).await?;
    reviewer
        .await_input(|| reviewer.has_task_input(task, summary), summary)
        .await?;
    for other in [lead, verifier] {
        assert!(
            !other.has_input_line(body)? && !other.has_task_input(task, summary)?,
            "A restart input entered an unrelated conversation"
        );
    }
    Ok(())
}
