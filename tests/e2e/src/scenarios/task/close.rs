use crate::{Member, Result, World, providers::Provider};

use super::{create, list, seat, write};

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let task = create::issue(lead, &team.recipient(), "Task close request marker").await?;
    let report = write::report(reviewer, &task, "result", "Task close result marker").await?;
    let closed = lead.invoke(&["task", "close", &task], None).await?;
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
