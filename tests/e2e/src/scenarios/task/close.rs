use std::{io, time::Duration};

use tokio::time::{sleep, timeout_at};

use crate::{
    Member, Result, World,
    providers::Provider,
    world::{failed_cli_output, successful_cli_output},
};

use super::{create, list, seat, write};

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let task = create::issue(lead, &team.recipient(), "Task close request marker").await?;
    let result = "Task close result marker";
    let report = write::report(reviewer, &task, "result", result).await?;
    lead.await_input_line(result).await?;
    let args = ["task", "close", &task, "--command-id", "close-after-result"];
    let response = lead.cli_response(&args, None).await?;
    let closed = if response["status"] == 0 {
        successful_cli_output(&args, &response)?
    } else {
        let refusal = failed_cli_output(&args, &response)?;
        if refusal["code"] != "delivery_input_lease_active" {
            return Err(io::Error::other(format!("Task close was refused: {refusal}")).into());
        }
        let seconds = refusal["retry_after_seconds"]
            .as_u64()
            .filter(|seconds| *seconds > 0)
            .ok_or_else(|| {
                io::Error::other(format!("Task close omitted the grace period: {refusal}"))
            })?;
        println!("Task close was reserved for {seconds}s after the Result");
        // The public refusal gives the time to repeat this exact command.
        timeout_at(world.deadline.at(), sleep(Duration::from_secs(seconds))).await?;
        lead.invoke(&args, None).await?
    };
    team.check(lead, reviewer).await?;
    assert_eq!(closed["result"]["task_id"], task, "{closed}");
    let all = list::get(lead, true).await?;
    assert_eq!(list::entry(&all, &task)?["status"], "closed", "{all}");
    let history = lead
        .invoke(&["task", "read", &task, "--history"], None)
        .await?;
    assert_eq!(
        history["result"]["reports"][0]["report_id"], report,
        "{history}"
    );
    Ok(())
}
