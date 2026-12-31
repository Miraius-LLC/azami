use std::{io, time::Duration};

use tokio::time::timeout_at;

use crate::{
    Result, World,
    providers::{self, Provider},
    team::task_delivery_status,
    world::{
        AgentMode,
        departure::ready_target,
        rpc_fault::{Boundary, DEFERRAL, PERMIT},
    },
};

pub async fn run(world: &mut World, sender: &Provider, provider: &Provider) -> Result<()> {
    world.start_worker().await?;
    let mut lead = sender.start(world, "lead").await?;
    let mut recipient = provider.start(world, "reviewer").await?;
    let mut team = super::super::seat(world, provider, &mut lead, &mut recipient).await?;
    if world.agents() == AgentMode::Real {
        recipient
            .invoke(&["member", "show", "--team", &team.id], None)
            .await?;
        recipient.wait_for_cli_turn().await?;
    }
    let mut permit = world
        .rpc_relay()?
        .arm(PERMIT, Boundary::AfterCommit, None)?;
    let summary = "This Task must not enter either conversation during the reset.";
    let task = super::issue(&mut lead, &team.recipient(), summary).await?;
    let delivery = task.replacen("task:", "delivery:", 1);
    permit.arrived(world.deadline.at(), &delivery).await?;
    let reset_deadline = world.deadline.within(Duration::from_secs(3));
    timeout_at(
        reset_deadline,
        provider.reset_with_input_held(&mut recipient),
    )
    .await
    .map_err(|_| io::Error::other("The conversation did not reset before the permit deadline"))??;
    let mut deferral = world
        .rpc_relay()?
        .arm(DEFERRAL, Boundary::AfterCommit, None)?;
    permit.release(true)?;
    deferral
        .arrived(world.deadline.within(Duration::from_secs(8)), &delivery)
        .await?;
    let row = task_delivery_status(&mut lead, &team.id, &task).await?;
    deferral.release(true)?;
    assert_eq!(
        row["delivery_receipts"],
        serde_json::json!([]),
        "Receipt without input: {row}"
    );
    let attempts = row["delivery_recovery"]
        .as_array()
        .expect("Task recovery array");
    let [attempt] = attempts.as_slice() else {
        panic!("expected only the original Task delivery: {row}");
    };
    assert_eq!(attempt["current_delivery_id"], delivery);
    if world.agents() == AgentMode::Substitute {
        // The substitute publishes the provider reset before the Worker publishes the new seat.
        ready_target(world, &mut recipient).await?;
    }
    assert!(
        !crate::providers::reads_notices(&recipient)
            || !recipient.has_matching_input(crate::providers::agy::notice::is_task_notice)?,
        "the guarded Task launched a notice"
    );
    team.check(&mut lead, &mut recipient).await?;
    assert!(
        !providers::has_task_input(&recipient, &task, summary)?,
        "the guarded Task entered a conversation"
    );
    println!("Old and new conversation: 0 inputs for {delivery}");
    Ok(())
}
