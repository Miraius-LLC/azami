use crate::{Member, Result, World, providers::Provider};

use super::{list, seat, string};

pub(in crate::scenarios) async fn issue(
    lead: &mut Member,
    recipient: &str,
    summary: &str,
) -> Result<String> {
    let created = lead
        .invoke(&["task", "create", recipient, "--summary", summary], None)
        .await?;
    Ok(string(&created["result"]["task_id"])?.to_owned())
}

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let target = team.recipient();
    let summary = "Task create delivery marker";
    let args = [
        "task",
        "create",
        &target,
        "--summary",
        summary,
        "--command-id",
        "task-create-case",
    ];
    let created = lead.invoke(&args, None).await?;
    let id = string(&created["result"]["task_id"])?;
    reviewer.await_input_line(summary).await?;
    let replay = lead.invoke(&args, None).await?;
    team.check(lead, reviewer).await?;
    assert_eq!(replay["result"]["task_id"], id, "{replay}");
    let lookup = lead
        .invoke(
            &["task", "create", "--command-id", "task-create-case"],
            None,
        )
        .await?;
    assert_eq!(lookup["result"]["task_id"], id, "{lookup}");
    let listed = list::get(reviewer, false).await?;
    let row = list::entry(&listed, id)?;
    assert_eq!(row["assignee_member_id"], team.reviewer, "{row}");
    // The original payload still appears only once after replaying the write.
    assert!(reviewer.has_input_line(summary)?);
    assert!(!lead.has_input_line(summary)?);
    Ok(())
}
