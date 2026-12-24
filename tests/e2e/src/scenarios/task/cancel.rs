use crate::{Member, Result, World, providers::Provider};

use super::{create, list, seat};

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let summary = "Task cancel request marker";
    let task = create::issue(lead, &team.recipient(), summary).await?;
    crate::team::await_task_delivery(lead, reviewer, &team.id, &task, summary).await?;
    let canceled = lead.invoke(&["task", "cancel", &task], None).await?;
    team.check(lead, reviewer).await?;
    assert_eq!(canceled["result"]["task_id"], task, "{canceled}");
    let all = list::get(lead, true).await?;
    assert_eq!(list::entry(&all, &task)?["status"], "canceled", "{all}");
    Ok(())
}
