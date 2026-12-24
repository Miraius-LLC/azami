use crate::{Member, Result, World, providers::Provider};

use super::{create, seat, write};

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let task = create::issue(lead, &team.recipient(), "Task wait request marker").await?;
    let progress = "Task wait progress marker";
    let result = "Task wait Result marker";
    let first = write::report(reviewer, &task, "progress", progress).await?;
    let noticed = lead
        .invoke(
            &["task", "wait", &task, "-p", "--after=0", "--timeout", "5"],
            None,
        )
        .await?;
    assert_eq!(noticed["result"]["report_id"], first, "{noticed}");
    assert_eq!(noticed["result"]["body"], progress, "{noticed}");

    let args = ["task", "wait", &task, "--after=0", "--timeout", "5"];
    let (waited, second) = tokio::try_join!(
        lead.invoke(&args, None),
        write::report(reviewer, &task, "result", result),
    )?;
    team.check(lead, reviewer).await?;
    assert_eq!(waited["result"]["report_id"], second, "{waited}");
    assert_eq!(waited["result"]["body"], result, "{waited}");
    Ok(())
}
