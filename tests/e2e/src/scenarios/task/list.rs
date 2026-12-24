use std::io;

use serde_json::Value;

use crate::{Member, Result, World, providers::Provider};

use super::{create, seat};

pub(in crate::scenarios) async fn get(member: &mut Member, all: bool) -> Result<Value> {
    let args = ["task", "list", "--all"];
    member.invoke(&args[..if all { 3 } else { 2 }], None).await
}

pub(in crate::scenarios) fn entry<'a>(report: &'a Value, id: &str) -> Result<&'a Value> {
    report["result"]["contexts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|context| context["result"]["entries"].as_array())
        .flatten()
        .find(|row| row["task_id"] == id)
        .ok_or_else(|| io::Error::other(format!("Missing Task {id}: {report}")).into())
}

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let pending = create::issue(lead, &team.recipient(), "Task list active marker").await?;
    let removed = create::issue(lead, &team.recipient(), "Task list canceled marker").await?;
    crate::team::await_task_delivery(
        lead,
        reviewer,
        &team.id,
        &removed,
        "Task list canceled marker",
    )
    .await?;
    lead.invoke(
        &[
            "task",
            "cancel",
            &removed,
            "--reason",
            "Canceled for listing",
        ],
        None,
    )
    .await?;
    team.check(lead, reviewer).await?;
    for reader in [lead, reviewer] {
        let open = get(reader, false).await?;
        assert_eq!(
            entry(&open, &pending)?["assignee_member_id"],
            team.reviewer,
            "{open}"
        );
        assert!(entry(&open, &removed).is_err(), "{open}");
        let all = get(reader, true).await?;
        assert_eq!(entry(&all, &pending)?["status"], "open", "{all}");
        assert_eq!(entry(&all, &removed)?["status"], "canceled", "{all}");
    }
    Ok(())
}
