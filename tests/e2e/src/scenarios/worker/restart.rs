use std::{io, path::Path};

use crate::{
    Result, World,
    counts::RESTART_ROUNDS,
    providers::Provider,
    team::Conversation,
    world::{AgentMode, departure::send, formation::SeatedTeam},
};

pub async fn run(binary: &Path, peer: &Path, sender: &Provider, receiver: &Provider) -> Result<()> {
    let mut world = match AgentMode::selected()? {
        AgentMode::Substitute => World::start(binary, peer).await?,
        AgentMode::Real => World::start_real(binary, peer).await?,
    };
    let result = interrupted_worker(&mut world, sender, receiver).await;
    let cleanup = world.finish().await;
    result.and(cleanup)
}

async fn interrupted_worker(
    world: &mut World,
    sender: &Provider,
    receiver: &Provider,
) -> Result<()> {
    world.start_worker().await?;
    let mut windows = [
        sender.start(world, "coordinator").await?,
        receiver.start(world, "reviewer").await?,
        receiver.start(world, "verifier").await?,
    ];
    let team = SeatedTeam::create(world, &mut windows, "worker-restart").await?;
    if world.agents() == AgentMode::Real {
        println!("SKIP sends while stopped: the real agent needs the Worker for its CLI context");
        for (window, id) in windows
            .iter_mut()
            .zip(["lead", &team.reviewer_id, &team.verifier_id])
        {
            let identity = window
                .invoke(&["member", "show", "--team", &team.id], None)
                .await?;
            assert_eq!(identity["result"]["contexts"][0]["actor"]["member_id"], id);
        }
        for round in 1..=RESTART_ROUNDS {
            world.stop_worker_for_restart().await?;
            world.start_worker().await?;
            println!("Planned Worker restart {round}");
            team.check_alive(&mut windows, &[], &[], &[], &[]).await?;
        }
        return Ok(());
    }
    let mut failures = Vec::new();
    for round in 1..=RESTART_ROUNDS {
        let [lead, reviewer, verifier] = &mut windows;
        // World stops the process before returning. This case covers an
        // abrupt interruption; it does not claim a graceful shutdown.
        world.stop_worker().await?;
        let body = format!("Message while the Worker is stopped {round}.");
        let summary = format!("Task while the Worker is stopped {round}.");
        let target = format!("id={}", team.reviewer_id);
        let assignment = [
            "task",
            "create",
            &target,
            "--team",
            &team.id,
            "--summary",
            &summary,
        ];
        let (message, task) = tokio::join!(
            send(verifier, &team.id, &team.reviewer_id, &body),
            lead.invoke(&assignment, None),
        );

        world.start_worker().await?;
        let message_delivery = async {
            message?;
            reviewer.await_input_line(&body).await?;
            if lead.has_input_line(&body)? || verifier.has_input_line(&body)? {
                return Err(io::Error::other("Message entered another conversation").into());
            }
            Result::Ok(())
        };
        let task_delivery = async {
            let task = task?;
            let id = task["result"]["task_id"]
                .as_str()
                .ok_or_else(|| io::Error::other("accepted Task has no ID"))?;
            reviewer
                .await_input(|| reviewer.has_task_input(id, &summary), &summary)
                .await?;
            if lead.has_task_input(id, &summary)? || verifier.has_task_input(id, &summary)? {
                return Err(io::Error::other("Task entered another conversation").into());
            }
            Result::Ok(())
        };
        for (label, result) in [
            ("Message", message_delivery.await),
            ("Task", task_delivery.await),
        ] {
            if let Err(error) = result {
                failures.push(format!("round {round} {label}: {error}"));
            }
        }
    }

    let health = team.check_alive(&mut windows, &[], &[], &[], &[]).await;
    if failures.is_empty() {
        health
    } else {
        if let Err(error) = health {
            failures.push(format!("working Team after restart: {error}"));
        }
        Err(io::Error::other(failures.join(" | ")).into())
    }
}

/// Submit the start Receipt for an already received Task after the Worker returns.
pub async fn late_start_receipt(
    world: &mut World,
    sender: &Provider,
    recipient: &Provider,
    candidate: Option<&Path>,
) -> Result<()> {
    use crate::{
        providers::release_receipt,
        team::TaskReceipt,
        world::formation::replacement::{PendingTask, SUMMARY},
    };
    world.start_worker().await?;
    let reviewer = recipient
        .start_with_held_receipts(world, "reviewer", "Task ")
        .await?;
    let mut task = PendingTask::issue(world, sender, recipient, reviewer).await?;
    task.windows[1].await_task_input(&task.id, SUMMARY).await?;
    task.receipt(world, TaskReceipt::RECEIVED, 0).await?;
    world.stop_worker_for_restart().await?;
    if let Some(candidate) = candidate {
        world.replace_staged_binary(candidate)?;
    }
    world.start_worker().await?;
    release_receipt(&mut task.windows[1], SUMMARY).await?;
    task.check(world).await
}
