use std::io;

use crate::{
    Result, World, providers,
    scenarios::message::{Envelope, check_team, list, only_message, rows, seat_team},
    team::TeamCheck,
    world::AgentMode,
};

use super::{Destination, Seat, input_once, send};

pub use crate::world::rpc_fault::Boundary;

pub async fn run(world: &mut World, boundary: Boundary) -> Result<()> {
    let providers = providers::available(world.agents())?;
    let [sender, receiver] = providers.as_slice() else {
        return Err(io::Error::other("Select a sender and a queue-capable recipient").into());
    };
    let (prompt, marker) = receiver
        .queue_hold_prompt
        .ok_or_else(|| io::Error::other("Recipient has no queue observation signal"))?;
    world.start_worker().await?;
    let mut lead = sender.start(world, "lead").await?;
    let mut author = sender.start(world, "author").await?;
    let bodies = [
        "Reconnect A: carry this input once.",
        "Reconnect B: carry this input once.",
    ];
    let (mut recipient, pending) = if world.agents() == AgentMode::Substitute {
        let (member, gate) = receiver
            .start_with_held_input(world, "reviewer", "Reconnect")
            .await?;
        (member, Some(gate))
    } else {
        (receiver.start(world, "reviewer").await?, None)
    };
    let seats = seat_team(world, &mut lead, &mut recipient, &mut author).await?;
    let real_turn = if world.agents() == AgentMode::Real {
        Some(recipient.hold_model_response(prompt, marker).await?)
    } else {
        None
    };
    let source = Seat {
        team: &seats.team,
        member: &seats.lead_id,
    };
    let envelopes = bodies.map(|body| Envelope {
        team: source.team,
        sender: source.member,
        recipient: &seats.reviewer_id,
        body,
    });
    let destination = Destination::Member(&seats.reviewer_id);
    let mut report = world.rpc_relay()?.arm_queue_report(boundary)?;
    let first = send(&mut lead, &envelopes[0], destination).await?;
    let request = report
        .arrived(
            world
                .deadline
                .at()
                .min(tokio::time::Instant::now() + std::time::Duration::from_secs(10)),
        )
        .await?;
    assert!(
        request
            .windows(first.id.len())
            .any(|field| field == first.id.as_bytes()),
        "the held queue report belongs to a different Message"
    );
    println!("Queue accepted, report held at {boundary:?}: {}", first.id);
    let state = lead
        .invoke(&["message", "list", "--team", source.team], None)
        .await?;
    let first_row = only_message(rows(&state, "/messages")?, &first.id)?;
    assert_eq!(
        first_row["reason"] == "codex_queued",
        matches!(boundary, Boundary::AfterCommit),
        "{first_row}"
    );

    report.release(false)?;
    world.restart_worker(world.cli()?).await?;

    let second = send(&mut lead, &envelopes[1], destination).await?;
    tokio::time::timeout_at(
        world
            .deadline
            .at()
            .min(tokio::time::Instant::now() + std::time::Duration::from_secs(8)),
        async {
            let mut updates = tokio::time::interval(std::time::Duration::from_millis(50));
            loop {
                updates.tick().await;
                let state = lead
                    .invoke(&["message", "list", "--team", source.team], None)
                    .await?;
                let row = only_message(rows(&state, "/messages")?, &second.id)?;
                if row["reason"] == "codex_queued" {
                    break Ok::<_, Box<dyn std::error::Error + Send + Sync>>(());
                }
            }
        },
    )
    .await
    .map_err(|_| {
        io::Error::other("B never reached the provider queue after the Worker reconnected")
    })??;
    // Queue acceptance must let the next Message proceed without inventing a start Receipt.
    list::has_not_started(&mut lead, source.team, &second.id).await?;
    if let Some(gate) = pending {
        gate.release().await?;
    }
    if let Some(hold) = real_turn {
        hold.release.notify_one();
    }
    list::started(&mut lead, source.team, &[&first.id, &second.id]).await?;
    check_team(
        &source,
        &mut lead,
        (&seats.reviewer_id, &mut recipient),
        (&seats.author_id, &mut author),
        TeamCheck::new(source.team),
    )
    .await?;
    for body in bodies {
        input_once(body, &recipient, &[&lead, &author])?;
    }
    println!("After {boundary:?}: A=1 B=1; each original Message has its start Receipt");
    Ok(())
}
