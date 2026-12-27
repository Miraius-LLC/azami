use std::{io, path::Path};

use crate::{
    Result, World,
    providers::Provider,
    scenarios::task::{create::issue, write::report},
    team::{await_task_delivery, task_delivery_status},
    world::{AgentMode, departure::ready_target, formation::SeatedTeam},
};

pub async fn run(binary: &Path, peer: &Path, providers: &[&Provider]) -> Result<()> {
    let [coordinator, member] = providers else {
        return Err(io::Error::other("Runner did not assign the restore seats").into());
    };
    let mut world = match AgentMode::selected()? {
        AgentMode::Substitute => World::start(binary, peer).await?,
        AgentMode::Real => World::start_real(binary, peer).await?,
    };
    let outcome = exercise(&mut world, coordinator, member).await;
    let finish = world.finish().await;
    outcome.and(finish)
}

async fn exercise(world: &mut World, coordinator: &Provider, member: &Provider) -> Result<()> {
    const SUMMARY: &str = "Task recorded before the Ledger backup";
    const BODY: &str = "Result recorded before the Ledger backup.";
    world.start_worker().await?;
    let mut windows = [
        coordinator.start(world, "coordinator").await?,
        member.start(world, "reviewer").await?,
        member.start(world, "verifier").await?,
    ];
    let team = SeatedTeam::create(world, &mut windows, "restore-team").await?;
    let [lead, reviewer, _] = &mut windows;
    let task = issue(lead, &format!("id={}", team.reviewer_id), SUMMARY).await?;
    await_task_delivery(lead, reviewer, &team.id, &task, SUMMARY).await?;
    let report_id = report(reviewer, &task, "result", BODY).await?;
    lead.await_input_line(BODY).await?;
    let read = ["task", "read", &task, "--team", &team.id];
    let before = lead.invoke(&read, None).await?;
    let result = &before["result"]["reports"][0];
    assert_eq!(result["report_id"], report_id, "original Result identity");
    assert_eq!(result["task_id"], task, "original Task identity");
    assert_eq!(result["body"], BODY, "original Result text");

    // This is a planned backup after quiescence. No source process can deliver after it.
    world.stop_worker_for_restart().await?;
    world.stop_server().await?;
    world.restore_quiescent_ledger().await?;
    let [lead, reviewer, verifier] = &mut windows;
    tokio::try_join!(
        ready_target(world, lead),
        ready_target(world, reviewer),
        ready_target(world, verifier)
    )?;
    let after = lead.invoke(&read, None).await?;
    assert_eq!(
        after["result"], before["result"],
        "restored Task and Result differ from source"
    );
    let restored_task = task_delivery_status(lead, &team.id, &task).await?;
    assert_eq!(restored_task["summary"], SUMMARY, "restored Task summary");
    team.check_alive(&mut windows, &[], &[], &[], &[]).await
}
