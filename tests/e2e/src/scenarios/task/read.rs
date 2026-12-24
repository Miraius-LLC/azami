use crate::{Member, Result, World, providers::Provider};

use super::{create, seat, write};

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let task = create::issue(lead, &team.recipient(), "Task read request marker").await?;
    let progress = "Task read first progress";
    let result = "Task read final result";
    let first = write::report(reviewer, &task, "progress", progress).await?;
    let second = write::report(reviewer, &task, "result", result).await?;
    team.check(lead, reviewer).await?;
    let latest = reviewer.invoke(&["task", "read"], None).await?;
    assert_eq!(
        latest["result"]["reports"][0]["report_id"], second,
        "{latest}"
    );
    assert_eq!(latest["result"]["reports"][0]["body"], result, "{latest}");
    let history = lead
        .invoke(&["task", "read", &task, "--history"], None)
        .await?;
    let reports = &history["result"]["reports"];
    assert_eq!(reports.as_array().map(Vec::len), Some(2), "{history}");
    assert_eq!(reports[0]["report_id"], first, "{history}");
    assert_eq!(reports[0]["body"], progress, "{history}");
    assert_eq!(reports[1]["report_id"], second, "{history}");
    assert_eq!(reports[1]["body"], result, "{history}");
    Ok(())
}
