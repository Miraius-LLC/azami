//! Keep an untaken Antigravity Task deliverable when the Worker's connection
//! changes, or the Worker itself is replaced, before its notice expires.

use std::{io, path::Path, time::Duration};

use serde_json::json;

use crate::{
    Result, World,
    providers::{Provider, agy as fixture},
    scenarios::task::create,
    team,
    world::{
        AgentMode,
        formation::starts_team,
        rpc_fault::{Boundary, SUBSCRIPTION},
    },
};

use super::{
    agy_task_busy::{
        TASK_PREFIX, await_distinct_task_notice, await_task_recovery_state,
        count_task_startup_attempts,
    },
    agy_work_notice, seat_at,
};

/// What ends the connection that admitted the Task.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Interruption {
    Server,
    Subscription,
    /// The Worker stops in order, as `azami worker restart` asks it to.
    WorkerStop,
    /// The Worker process is killed.
    Worker,
}

pub async fn run(
    binary: &Path,
    peer: &Path,
    coordinator: &Provider,
    interruption: Interruption,
) -> Result<()> {
    let reconnect = interruption == Interruption::Subscription;
    let mut world = if reconnect {
        World::start_with_rpc_faults(binary, peer, AgentMode::Substitute).await?
    } else {
        World::start(binary, peer).await?
    };
    let outcome = async {
        let config = world.root().join("config/azami");
        std::fs::create_dir_all(&config)?;
        // The Server's five-second input lease caps any longer deadline.
        std::fs::write(
            config.join("config.toml"),
            "version = 1\n[delivery]\ndeadline_ms = 5000\n",
        )?;
        let subscription = reconnect
            .then(|| {
                world
                    .rpc_relay()?
                    .arm(SUBSCRIPTION, Boundary::Streaming, None)
            })
            .transpose()?;
        world.start_worker().await?;
        let subscription = if let Some(mut gate) = subscription {
            let generation = gate
                .observed_reference(world.deadline.at())
                .await?
                .ok_or_else(|| io::Error::other("no original subscription generation"))?;
            Some((gate, generation))
        } else {
            None
        };
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-interrupted-lead").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let tested = team::check_teams(async {
            let team = starts_team(&mut lead, "agy-task-interrupted").await?;
            let member = seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
            let summary = "Deliver this Task once although its first connection ended.";
            let task = create::issue(&mut lead, &format!("id={member}"), summary).await?;
            let notice = agy_work_notice(&receiver, TASK_PREFIX, ").").await?;
            receiver.provider_event("turn-busy").await?;

            match interruption {
                Interruption::Server => world.restart_server().await?,
                Interruption::WorkerStop => {
                    world.stop_worker_for_restart().await?;
                    world.start_worker().await?;
                }
                Interruption::Worker => {
                    world.stop_worker().await?;
                    world.start_worker().await?;
                }
                Interruption::Subscription => {
                    let (gate, generation) =
                        subscription.ok_or_else(|| io::Error::other("no armed subscription"))?;
                    let mut current =
                        world
                            .rpc_relay()?
                            .arm(SUBSCRIPTION, Boundary::Streaming, None)?;
                    gate.release(false)?;
                    let replacement = current
                        .observed_reference(world.deadline.at())
                        .await?
                        .ok_or_else(|| io::Error::other("no replacement generation"))?;
                    assert_ne!(generation, replacement);
                    current.release(true)?;
                    world.wait_for_worker().await?;
                }
            }

            if interruption == Interruption::Worker {
                // The process that held the body is gone, so nobody can prove
                // that no hook took it. Do not risk starting the work twice.
                // Allow the 8-second lease and one 30-second maintenance tick.
                await_task_recovery_state(
                    &mut lead,
                    &team,
                    &task,
                    "uncertain",
                    world.deadline.within(Duration::from_secs(8 + 30 + 2)),
                )
                .await?;
                let shown = lead.invoke(&["team", "show", &team], None).await?;
                let contexts = shown["result"]["contexts"].as_array();
                assert!(
                    contexts.into_iter().flatten().any(|context| {
                        context["result"]["delivery_recovery"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|row| row["task_id"] == task && row["state"] == "uncertain")
                    }),
                    "team show must report the unconfirmed delivery: {shown}"
                );
                receiver.provider_event("turn-idle").await?;
                tokio::time::sleep(Duration::from_secs(3)).await;
                assert_eq!(count_task_startup_attempts(&world)?, 1);
                return Ok(());
            }

            await_task_recovery_state(
                &mut lead,
                &team,
                &task,
                "waiting",
                world.deadline.within(Duration::from_secs(8 + 4)),
            )
            .await?;
            receiver.provider_event("turn-idle").await?;
            let redelivered =
                await_distinct_task_notice(&receiver, &notice, world.deadline.at()).await?;
            fixture::invoke_notice_hook(&world, &session, &redelivered, true).await?;
            receiver
                .await_input(
                    || crate::providers::has_task_input(&receiver, &task, summary),
                    summary,
                )
                .await?;
            team::wait_for_task_receipt(
                &mut lead,
                &team,
                &task,
                &mut world.deadline.within(Duration::from_secs(8)),
                team::TaskReceipt::STARTED,
            )
            .await?;
            let late = fixture::invoke_notice_hook(&world, &session, &notice, false).await?;
            assert_eq!(late["response"], json!(null), "{late}");
            assert_eq!(count_task_startup_attempts(&world)?, 2);
            Ok(())
        })
        .await;
        tested.and(receiver.stop().await).and(lead.stop().await)
    }
    .await;
    outcome.and(world.finish().await)
}
