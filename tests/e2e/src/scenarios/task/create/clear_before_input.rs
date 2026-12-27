use std::{io, time::Duration};

use tokio::time::{Instant, timeout_at};

use crate::{
    Result, World, providers,
    team::task_delivery_status,
    world::{
        AgentMode,
        departure::ready_target,
        rpc_fault::{Boundary, PERMIT},
    },
};

pub async fn run(world: &mut World) -> Result<()> {
    let providers = providers::available(world.agents())?;
    let [sender, provider] = providers.as_slice() else {
        return Err(io::Error::other("Select a sender and a recipient").into());
    };
    world.start_worker().await?;
    let mut lead = sender.start(world, "lead").await?;
    let mut recipient = provider.start(world, "reviewer").await?;
    if world.agents() == AgentMode::Substitute
        && !provider.supports_conversation_reset(world.agents())
    {
        return Err(
            io::Error::other("The selected provider has no conversation-reset signal").into(),
        );
    }
    let mut team = super::super::seat(world, provider, &mut lead, &mut recipient).await?;
    if world.agents() == AgentMode::Real {
        recipient
            .invoke(&["member", "show", "--team", &team.id], None)
            .await?;
        recipient.wait_for_cli_turn().await?;
    }
    let mut permit = world.rpc_relay()?.arm(PERMIT, Boundary::AfterCommit)?;
    let summary = "This Task must not enter either conversation during the reset.";
    let task = super::issue(&mut lead, &team.recipient(), summary).await?;
    let request = permit.arrived(world.deadline.at()).await?;
    let delivery = task.replacen("task:", "delivery:", 1);
    assert!(
        request
            .windows(delivery.len())
            .any(|field| field == delivery.as_bytes()),
        "a different Task received the held permit"
    );
    println!("Permit committed for {delivery}");
    let reset_deadline = (Instant::now() + Duration::from_secs(3)).min(world.deadline.at());
    timeout_at(
        reset_deadline,
        provider.reset_with_input_held(&mut recipient),
    )
    .await
    .map_err(|_| {
        if let Ok(screen) = std::fs::read(world.root().join("reviewer/terminal.log")) {
            let tail = &screen[screen.len().saturating_sub(2048)..];
            eprintln!(
                "Terminal before reset witness: {:?}",
                String::from_utf8_lossy(tail)
            );
        }
        io::Error::other(
            "The terminal did not publish the new conversation before the permit deadline",
        )
    })??;
    println!("The same terminal now has a new conversation");
    let mut deferral = world.rpc_relay()?.arm(
        "/azami.v1.WorkerService/ReportDeliveryDeferral",
        Boundary::AfterCommit,
    )?;
    permit.release(true)?;
    let request = deferral
        .arrived(
            world
                .deadline
                .at()
                .min(Instant::now() + Duration::from_secs(8)),
        )
        .await?;
    assert!(
        request
            .windows(delivery.len())
            .any(|field| field == delivery.as_bytes()),
        "a different trial was deferred"
    );
    let row = task_delivery_status(&mut lead, &team.id, &task).await?;
    deferral.release(true)?;
    println!("Original delivery outcome: {row}");
    let receipts = row["delivery_receipts"]
        .as_array()
        .expect("Task receipt array");
    assert!(
        receipts.is_empty(),
        "the original input had a start Receipt: {row}"
    );
    let recovery = row["delivery_recovery"]
        .as_array()
        .expect("Task recovery array");
    assert!(
        !recovery.is_empty()
            && recovery
                .iter()
                .all(|attempt| attempt["current_delivery_id"] == delivery),
        "the original trial is no longer the sole delivery to inspect: {row}"
    );
    if world.agents() == AgentMode::Substitute {
        // The substitute publishes the provider reset before the Worker publishes the new seat.
        ready_target(world, &mut recipient).await?;
    }
    team.check(&mut lead, &mut recipient).await?;
    assert!(
        !recipient.has_input_line(summary)?,
        "the guarded Task entered a conversation"
    );
    println!("Old and new conversation: 0 inputs for {delivery}");
    Ok(())
}
