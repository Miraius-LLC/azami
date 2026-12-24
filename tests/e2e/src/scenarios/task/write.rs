use crate::{Member, Result, World, providers::Provider};

use super::{create, list, seat, string};

pub(in crate::scenarios) async fn report(
    reviewer: &mut Member,
    task: &str,
    kind: &str,
    body: &str,
) -> Result<String> {
    let written = reviewer
        .invoke(&["task", "write", task, "-k", kind], Some(body))
        .await?;
    Ok(string(&written["result"]["report_id"])?.to_owned())
}

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let summary = "Task write request marker";
    let task = create::issue(lead, &team.recipient(), summary).await?;
    crate::team::await_task_delivery(lead, reviewer, &team.id, &task, summary).await?;

    let progress = "Task write progress marker";
    let args = [
        "task",
        "write",
        &task,
        "-k",
        "progress",
        "-c",
        "task-write-case",
    ];
    let written = reviewer.invoke(&args, Some(progress)).await?;
    let report_id = string(&written["result"]["report_id"])?;
    lead.await_input_line(progress).await?;
    let replayed = reviewer.invoke(&args, Some(progress)).await?;

    let result = "Task write result marker";
    report(reviewer, &task, "result", result).await?;
    team.check(lead, reviewer).await?;
    assert_eq!(replayed["result"]["report_id"], report_id, "{replayed}");
    assert!(lead.has_input_line(progress)?);
    let listed = list::get(lead, false).await?;
    assert_eq!(list::entry(&listed, &task)?["status"], "result_submitted");
    Ok(())
}
