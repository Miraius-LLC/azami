use std::{io, time::Duration};
use tokio::time::{interval, timeout_at};

use crate::{
    Result, World,
    providers::{self, Provider},
    scenarios::message::{Envelope, list},
    world::{AgentMode, formation::SeatedTeam},
};

use super::{Destination, input_once, send};

pub use crate::world::rpc_fault::Boundary;

pub async fn run(
    world: &mut World,
    sender: &Provider,
    receiver: &Provider,
    boundary: Boundary,
) -> Result<()> {
    let (prompt, marker) = receiver
        .queue_hold_prompt
        .ok_or_else(|| io::Error::other("Recipient has no queue observation signal"))?;
    world.start_worker().await?;
    let bodies = [
        "Reconnect A: carry this input once.",
        "Reconnect B: carry this input once.",
    ];
    let (recipient, pending) = if world.agents() == AgentMode::Substitute {
        let (member, gate) = receiver
            .start_with_held_input(world, "reviewer", "Reconnect")
            .await?;
        (member, Some(gate))
    } else {
        (receiver.start(world, "reviewer").await?, None)
    };
    let (team, mut windows) =
        SeatedTeam::start_with_reviewer(world, sender, sender, recipient, "queue-reconnect")
            .await?;
    let [lead, recipient, _] = &mut windows;
    let real_turn = if world.agents() == AgentMode::Real {
        Some(recipient.hold_model_response(prompt, marker).await?)
    } else {
        None
    };
    let envelopes = bodies.map(|body| Envelope {
        team: &team.id,
        sender: "lead",
        recipient: &team.reviewer_id,
        body,
    });
    let destination = Destination::Member(&team.reviewer_id);
    let mut report = world
        .rpc_relay()?
        .arm(crate::world::rpc_fault::OUTCOME, boundary, None)?;
    let first = send(lead, &envelopes[0], destination).await?;
    report
        .arrived(
            world.deadline.within(Duration::from_secs(10)),
            &format!("delivery:{}", first.id),
        )
        .await?;
    println!("Queue accepted, report held at {boundary:?}: {}", first.id);
    let first_row = list::sent_message(lead, &team.id, &first.id).await?;
    assert_eq!(
        first_row["reason"] == providers::CODEX_QUEUED_REASON,
        matches!(boundary, Boundary::AfterCommit),
        "{first_row}"
    );

    report.release(false)?;
    world.restart_worker(world.cli()?).await?;

    let second = send(lead, &envelopes[1], destination).await?;
    timeout_at(world.deadline.within(Duration::from_secs(8)), async {
        let mut updates = interval(Duration::from_millis(50));
        loop {
            updates.tick().await;
            let row = list::sent_message(lead, &team.id, &second.id).await?;
            if row["reason"] == providers::CODEX_QUEUED_REASON {
                assert_ne!(row["delivery_stage"], "started", "{row}");
                break Ok::<_, Box<dyn std::error::Error + Send + Sync>>(());
            }
        }
    })
    .await
    .map_err(|_| {
        io::Error::other("B never reached the provider queue after the Worker reconnected")
    })??;
    if let Some(gate) = pending {
        gate.release().await?;
    }
    if let Some(hold) = real_turn {
        hold.release.notify_one();
    }
    list::started(lead, &team.id, &[&first.id, &second.id]).await?;
    team.check_alive(&mut windows, &[], &[], &[], &[]).await?;
    let [lead, recipient, author] = &windows;
    for body in bodies {
        input_once(body, recipient, &[lead, author])?;
    }
    println!("After {boundary:?}: A=1 B=1; each original Message has its start Receipt");
    Ok(())
}
