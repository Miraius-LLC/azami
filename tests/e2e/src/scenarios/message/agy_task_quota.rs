//! An idle Antigravity window whose model quota is at zero says so and still
//! receives work like any other idle window.

use std::{io, path::Path};

use crate::{
    Result, World,
    providers::{Provider, agy as fixture},
    team,
    world::formation::starts_team,
};

use super::{
    agy_missing_trace::await_notice,
    agy_task_busy::{TASK_PREFIX, await_activity},
    agy_work_notice, await_message_input, list, seat_at,
};

pub async fn run(binary: &Path, peer: &Path, coordinator: &Provider) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let outcome = async {
        world.start_worker().await?;
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-quota-lead").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let tested = team::check_teams(async {
            let team = starts_team(&mut lead, "agy-quota").await?;
            let member = seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
            let recipient = format!("id={member}");
            receiver.provider_event("quota-idle:3600").await?;
            await_activity(&world, &mut lead, &team, &member, "quota_exhausted").await?;

            let body = "Deliver a Message while the model quota is at zero.";
            let message = lead.sends_to(&recipient, body).await?;
            let notice = await_notice(&receiver, &message).await?;
            fixture::invoke_notice_hook(&world, &session, &notice, true).await?;
            await_message_input(&receiver, body).await?;
            list::started(&mut lead, &team, &[&message]).await?;

            // A working turn stays working. Its waiting Task wakes when the
            // window becomes ready with its quota at zero.
            receiver.provider_event("quota-busy:3600").await?;
            await_activity(&world, &mut lead, &team, &member, "working").await?;
            let summary = "Deliver a waiting Task while the model quota is at zero.";
            let created = lead
                .invoke(
                    &[
                        "task",
                        "create",
                        &recipient,
                        "--summary",
                        summary,
                        "--team",
                        &team,
                    ],
                    None,
                )
                .await?;
            assert_eq!(
                created["result"]["delivery"]["status"], "deferred",
                "{created}"
            );
            let task = created["result"]["task_id"]
                .as_str()
                .ok_or_else(|| io::Error::other("missing Task ID"))?
                .to_owned();
            let row = team::task_delivery_status(&mut lead, &team, &task).await?;
            let recovery = &row["delivery_recovery"][0];
            assert_eq!(recovery["reason_code"], "agent_working", "{row}");
            assert!(recovery.get("next_commands").is_none(), "{row}");
            receiver.provider_event("quota-idle:3600").await?;
            let notice = agy_work_notice(&receiver, TASK_PREFIX, ").").await?;
            fixture::invoke_notice_hook(&world, &session, &notice, true).await?;
            team::await_task_delivery(&mut lead, &receiver, &team, &task, summary).await?;

            receiver.provider_event("quota-idle:4").await?;
            await_activity(&world, &mut lead, &team, &member, "quota_exhausted").await?;
            // No status callback follows the reset.
            await_activity(&world, &mut lead, &team, &member, "idle").await
        })
        .await;
        tested.and(receiver.stop().await).and(lead.stop().await)
    }
    .await;
    outcome.and(world.finish().await)
}
