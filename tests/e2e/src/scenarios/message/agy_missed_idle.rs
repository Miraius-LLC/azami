//! An Antigravity window whose last status callback never reached Azami.

use std::{io, path::Path, time::Duration};

use serde_json::{Value, json};

use crate::{
    Member, Result, World,
    providers::{Provider, agy as fixture},
    team,
    world::formation::starts_team,
};

use super::{
    agy_task_busy::{TASK_PREFIX, await_activity},
    input_once, seat_at,
};

const MESSAGE_PREFIX: &str = "Azami Message ";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Case {
    /// The turn ended, but its idle callback was lost.
    Lost,
    /// The shared server still runs a turn.
    ActiveTurn,
    /// The window last showed a tool approval.
    Approval,
    /// A new turn reports while Azami asks the server.
    NewTurn,
}

pub async fn run(binary: &Path, peer: &Path, coordinator: &Provider, case: Case) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let outcome = async {
        world.start_worker().await?;
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-missed-idle-lead").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let tested = team::check_teams(async {
            let team = starts_team(&mut lead, "agy-missed-idle").await?;
            let member = seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
            let recipient = format!("id={member}");
            let busy = if case == Case::Approval {
                "approval-shown"
            } else {
                "turn-busy"
            };
            receiver.provider_event(busy).await?;
            await_activity(&world, &mut lead, &team, &member, "working").await?;

            let summary = "Start this Task although the last callback was lost.";
            let created = lead
                .invoke(
                    &[
                        "task",
                        "create",
                        &recipient,
                        "--summary",
                        summary,
                        "--team",
                        &team,
                    ],
                    None,
                )
                .await?;
            let task = created["result"]["task_id"]
                .as_str()
                .ok_or_else(|| io::Error::other(format!("missing Task ID: {created}")))?;
            let message = "Read this Message although the last callback was lost.";
            lead.sends_to(&recipient, message).await?;
            assert!(notices(&receiver)?.is_empty(), "the window is still busy");

            let root = world.root();
            if case == Case::ActiveTurn {
                std::fs::write(root.join(fixture::ACTIVE_TURNS), "1")?;
            }
            let gate = root.join(fixture::HOLD_SERVER_STATUS);
            if case == Case::NewTurn {
                std::fs::write(&gate, [])?;
            }
            let queried = fixture::server_status_queries(&world)?;
            age_busy_status(&root.join("runtime"))?;
            if case != Case::Lost {
                if case == Case::Approval {
                    // The poll sees the window several times within this wait.
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    assert_eq!(fixture::server_status_queries(&world)?, queried);
                } else {
                    while fixture::server_status_queries(&world)? == queried {
                        if tokio::time::Instant::now() >= world.deadline.at() {
                            return Err(io::Error::other("the server was never asked").into());
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    if case == Case::NewTurn {
                        receiver.provider_event("turn-busy").await?;
                        std::fs::remove_file(&gate)?;
                    }
                    tokio::time::sleep(Duration::from_secs(4)).await;
                }
                assert!(
                    notices(&receiver)?.is_empty(),
                    "a window that is not known to be idle got a notice"
                );
                receiver.provider_event("turn-idle").await?;
            }

            let mut taken: Vec<String> = Vec::new();
            while taken.len() < 2 {
                let next = notices(&receiver)?
                    .into_iter()
                    .find(|notice| !taken.contains(notice));
                let Some(notice) = next else {
                    if tokio::time::Instant::now() >= world.deadline.at() {
                        return Err(io::Error::other(format!(
                            "only {} of 2 notices arrived",
                            taken.len()
                        ))
                        .into());
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                fixture::invoke_notice_hook(&world, &session, &notice, true).await?;
                receiver.provider_event("turn-idle").await?;
                taken.push(notice);
            }
            receiver
                .await_input(
                    || crate::providers::has_task_input(&receiver, task, summary),
                    summary,
                )
                .await?;
            super::await_message_input(&receiver, message).await?;
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert_eq!(notices(&receiver)?.len(), 2, "each item arrives once");
            input_once(message, &receiver, &[&lead])?;
            Ok(())
        })
        .await;
        tested.and(receiver.stop().await).and(lead.stop().await)
    }
    .await;
    outcome.and(world.finish().await)
}

fn notices(receiver: &Member) -> Result<Vec<String>> {
    Ok(receiver
        .inputs()?
        .into_iter()
        .filter(|input| input.starts_with(TASK_PREFIX) || input.starts_with(MESSAGE_PREFIX))
        .collect())
}

/// Make the one busy status look two minutes old instead of waiting for it.
fn age_busy_status(runtime: &Path) -> Result<()> {
    let mut directories = vec![runtime.to_owned()];
    let mut aged = 0;
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let path = entry?.path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            let in_scope = directory.extension().is_some_and(|scope| scope == "agy");
            if !in_scope || path.extension().is_none_or(|kind| kind != "json") {
                continue;
            }
            let mut status: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
            if status["idle"] == json!(true) {
                continue;
            }
            let observed = status["observed_at"]["secs"]
                .as_u64()
                .ok_or_else(|| io::Error::other(format!("no observation time: {status}")))?;
            status["observed_at"]["secs"] = json!(observed.saturating_sub(120));
            // Copy first so the replacement keeps the private mode.
            let replacement = path.with_extension("aged");
            std::fs::copy(&path, &replacement)?;
            std::fs::write(&replacement, status.to_string())?;
            std::fs::rename(&replacement, &path)?;
            aged += 1;
        }
    }
    assert_eq!(aged, 1, "expected one busy window status");
    Ok(())
}
