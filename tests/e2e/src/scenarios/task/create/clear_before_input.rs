use std::{io, time::Duration};

use serde_json::Value;
use tokio::time::timeout_at;

use crate::{
    Member, Result, World,
    providers::{self, Provider},
    team::task_delivery_status,
    world::{
        AgentMode,
        departure::{ready_target, wait_for_departure},
        rpc_fault::{Boundary, DEFERRAL, PERMIT},
    },
};

pub async fn run(world: &mut World, sender: &Provider, provider: &Provider) -> Result<()> {
    world.start_worker().await?;
    let mut lead = sender.start(world, "lead").await?;
    let keeps_seat = world.agents() == AgentMode::Real && provider.real_reset_keeps_seat;
    let terminal = if keeps_seat {
        Some(world.retained_terminal("reviewer").await?)
    } else {
        None
    };
    let mut recipient = match &terminal {
        Some(terminal) => {
            provider
                .start_on(world, "reviewer", terminal.duplicate()?)
                .await?
        }
        None => provider.start(world, "reviewer").await?,
    };
    let mut team = super::super::seat(world, provider, &mut lead, &mut recipient).await?;
    if world.agents() == AgentMode::Real {
        recipient
            .invoke(&["member", "show", "--team", &team.id], None)
            .await?;
        recipient.wait_for_cli_turn().await?;
    }
    let seated = match &terminal {
        Some(_) => Some((
            recipient.control_session_id()?.to_string(),
            recorded_seat(&mut lead, &team).await?,
        )),
        None => None,
    };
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
    if let (Some(terminal), Some((conversation, seat))) = (terminal, seated) {
        refused_outside_the_seat(world, &mut recipient, &team.id).await?;
        let reset = recipient
            .session_id()
            .ok_or_else(|| io::Error::other("the new conversation has no ID"))?;
        let inputs = recipient.real_inputs()?;
        for id in [conversation.as_str(), reset] {
            assert!(
                inputs
                    .iter()
                    .any(|input| input.conversation.to_string_lossy().contains(id)),
                "the inputs omit conversation {id}"
            );
        }
        assert!(
            !providers::has_task_input(&recipient, &task, summary)?,
            "the guarded Task entered a conversation"
        );
        assert_eq!(
            recorded_seat(&mut lead, &team).await?,
            seat,
            "the seat left the previous conversation"
        );
        println!("Old and new conversation: 0 inputs for {delivery}");

        // The seat works again once its own conversation is open.
        let target = seat["pane_id"]
            .as_str()
            .ok_or_else(|| io::Error::other("the recorded seat has no window"))?;
        terminal.request_agent_exit()?;
        recipient.await_terminal_exit().await?;
        wait_for_departure(&mut lead, world.deadline.at(), target).await?;
        // Dropping the retained terminal would end the agent that runs in it.
        let mut recipient = provider
            .resume(
                world,
                "reviewer",
                Some(terminal.duplicate()?),
                &conversation,
            )
            .await?;
        ready_target(world, &mut recipient).await?;
        let checked = team.check(&mut lead, &mut recipient).await;
        drop(terminal);
        return checked;
    }
    team.check(&mut lead, &mut recipient).await?;
    assert!(
        !providers::has_task_input(&recipient, &task, summary)?,
        "the guarded Task entered a conversation"
    );
    println!("Old and new conversation: 0 inputs for {delivery}");
    Ok(())
}

/// The seat that the Team status shows for the recipient.
async fn recorded_seat(lead: &mut Member, team: &super::super::Team) -> Result<Value> {
    let status = lead.invoke(&["team", "show", &team.id], None).await?;
    let rows = &status["result"]["contexts"][0]["result"]["member_overview"]["members"];
    let seat = rows
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["member_id"] == team.reviewer))
        .map(|row| &row["seat"])
        .ok_or_else(|| io::Error::other("Team status omitted the recipient"))?;
    Ok(serde_json::json!({ "node_id": seat["node_id"], "pane_id": seat["pane_id"] }))
}

/// Wait until the new conversation is told that it has no seat.
async fn refused_outside_the_seat(world: &World, recipient: &mut Member, team: &str) -> Result<()> {
    let args = ["member", "show", "--team", team];
    timeout_at(world.deadline.within(Duration::from_secs(8)), async {
        loop {
            let output = recipient.cli_response(&args, None).await?;
            let report: Value = output["stderr"]
                .as_str()
                .and_then(|text| serde_json::from_str(text).ok())
                .ok_or_else(|| {
                    io::Error::other(format!("the new conversation used the seat: {output}"))
                })?;
            match report["code"].as_str() {
                Some("member_selection_no_match") => return Ok(()),
                // The Worker has not verified the new conversation yet.
                _ if report["diagnostic"]["reason"] == "member_observation_unavailable" => {}
                _ => {
                    return Err(io::Error::other(format!("unexpected refusal: {report}")).into());
                }
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("the new conversation was not refused by the deadline"))?
}
