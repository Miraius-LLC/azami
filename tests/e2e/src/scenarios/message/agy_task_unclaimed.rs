//! An Antigravity Task notice whose body no hook took.

use std::{io, path::Path, time::Duration};

use serde_json::json;

use crate::{
    Result, World,
    providers::{Provider, agy as fixture},
    scenarios::task::create,
    team,
    world::formation::starts_team,
};

use super::{
    agy_task_busy::{
        TASK_PREFIX, await_distinct_task_notice, await_task_recovery_state,
        count_task_startup_attempts,
    },
    agy_work_notice, seat_at,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Case {
    /// Every notice runs as a turn of its own, without the Azami hook.
    HookAbsent,
    /// The same conversation opens in a new window before the deadline.
    WindowResumed,
    /// The first notice's sender is still starting when its deadline passes.
    SlowSender,
}

pub async fn run(binary: &Path, peer: &Path, coordinator: &Provider, case: Case) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let outcome = async {
        let config = world.root().join("config/azami");
        std::fs::create_dir_all(&config)?;
        std::fs::write(
            config.join("config.toml"),
            "version = 1\n[delivery]\ndeadline_ms = 4000\n",
        )?;
        world.start_worker().await?;
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-unclaimed-lead").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut window = Some(fixture::start_daemon_owner(&world, &session).await?);
        let tested = team::check_teams(async {
            let receiver = window.as_mut().ok_or("missing window")?;
            let team = starts_team(&mut lead, "agy-task-unclaimed").await?;
            let member = seat_at(&world, &mut lead, receiver, &team, "reviewer").await?;
            let summary = "Review this once.";
            if case == Case::SlowSender {
                std::fs::write(world.root().join(fixture::SLOW_NOTICE), [])?;
                std::fs::write(world.root().join(fixture::LINGERING_SENDER), [])?;
            }
            let task = create::issue(&mut lead, &format!("id={member}"), summary).await?;
            if case == Case::SlowSender {
                let first_sent = tokio::time::Instant::now();
                await_task_recovery_state(
                    &mut lead,
                    &team,
                    &task,
                    "waiting",
                    world.deadline.within(Duration::from_secs(8)),
                )
                .await?;
                receiver.provider_event("turn-idle").await?;
                let notice = await_distinct_task_notice(receiver, "", world.deadline.at()).await?;
                assert_eq!(
                    count_task_startup_attempts(&world)?,
                    2,
                    "the first sender must miss its deadline"
                );
                fixture::invoke_notice_hook(&world, &session, &notice, true).await?;
                receiver
                    .await_input(
                        || crate::providers::has_task_input(receiver, &task, summary),
                        summary,
                    )
                    .await?;
                // Wait past the moment the first sender would have delivered.
                tokio::time::sleep_until(
                    first_sent + fixture::SLOW_NOTICE_DELAY + Duration::from_secs(1),
                )
                .await;
                let notices: Vec<_> = receiver
                    .inputs()?
                    .into_iter()
                    .filter(|input| input.starts_with(TASK_PREFIX))
                    .collect();
                assert_eq!(notices, [notice], "an expired notice arrived late");
                // The second sender's body was taken, so its deadline must not end it.
                let finished = world.root().join(fixture::SENDER_FINISHED);
                while !finished.exists() {
                    assert!(
                        tokio::time::Instant::now() < first_sent + Duration::from_secs(25),
                        "the sender was stopped after its body was taken"
                    );
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                return Ok(());
            }
            let first = agy_work_notice(receiver, TASK_PREFIX, ").").await?;

            if case == Case::HookAbsent {
                let history = world
                    .root()
                    .join("home/.gemini/antigravity-cli/brain")
                    .join(&session)
                    .join(".system_generated/logs/transcript.jsonl");
                std::fs::create_dir_all(history.parent().ok_or("missing history directory")?)?;
                let mut rows = String::new();
                let mut handled = 0;
                let settled = loop {
                    let notices: Vec<_> = receiver
                        .inputs()?
                        .into_iter()
                        .filter(|input| input.starts_with(TASK_PREFIX))
                        .collect();
                    assert!(notices.len() <= 3, "a fourth bare notice: {notices:?}");
                    for notice in &notices[handled..] {
                        handled += 1;
                        receiver.provider_event("turn-busy").await?;
                        rows += &format!(
                            "{}\n{}\n",
                            json!({"type":"USER_INPUT","content":notice}),
                            json!({"type":"PLANNER_RESPONSE","content":"Turn finished."}),
                        );
                        std::fs::write(&history, &rows)?;
                        if handled == 2 {
                            // The next Worker must not start counting again.
                            world.stop_worker_for_restart().await?;
                            world.start_worker().await?;
                        }
                        receiver.provider_event("turn-idle").await?;
                    }
                    let row = team::task_delivery_status(&mut lead, &team, &task).await?;
                    if row["delivery_recovery"][0]["state"] == "uncertain" {
                        break row;
                    }
                    if tokio::time::Instant::now() >= world.deadline.at() {
                        return Err(io::Error::other(format!(
                            "{handled} notices and no visible stop: {row}"
                        ))
                        .into());
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                };
                assert_eq!(handled, 3, "{settled}");
                let shown = lead.invoke(&["team", "show", &team], None).await?;
                let contexts = shown["result"]["contexts"].as_array();
                assert!(
                    contexts.into_iter().flatten().any(|context| {
                        context["result"]["delivery_recovery"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|row| row["task_id"] == task && row["state"] == "uncertain")
                    }),
                    "team show must report the stopped delivery: {shown}"
                );
                receiver.provider_event("turn-idle").await?;
                tokio::time::sleep(Duration::from_secs(3)).await;
                assert_eq!(count_task_startup_attempts(&world)?, 3);
                return Ok(());
            }

            window.take().ok_or("missing window")?.stop().await?;
            let socket = fixture::endpoint(world.root()).ok_or("missing fixture socket")?;
            for extension in ["tcp", "hk"] {
                match std::fs::remove_file(socket.with_extension(extension)) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        return Err(error.into());
                    }
                    _ => {}
                }
            }
            let resumed = world
                .member_in_terminal(
                    "agy-resumed",
                    &world.root().join("bin/agy"),
                    &["--server", "--resume", &session],
                    &[("AZAMI_E2E_AGY_DAEMON_OWNER", "1")],
                    None,
                )
                .await?;
            let receiver = window.insert(resumed.with_identity("agy", session.clone()));
            await_task_recovery_state(
                &mut lead,
                &team,
                &task,
                "waiting",
                world.deadline.within(Duration::from_secs(8)),
            )
            .await?;
            // The seat stays with the closed window until the coordinator moves it.
            let target = super::ready_seating_target(&world, receiver).await?;
            lead.invoke(&["member", "move", &member, &target, "--team", &team], None)
                .await?;
            let second = await_distinct_task_notice(receiver, &first, world.deadline.at()).await?;
            fixture::invoke_notice_hook(&world, &session, &second, true).await?;
            receiver
                .await_input(
                    || crate::providers::has_task_input(receiver, &task, summary),
                    summary,
                )
                .await?;
            team::wait_for_task_receipt(
                &mut lead,
                &team,
                &task,
                &mut world.deadline.within(Duration::from_secs(8)),
                team::TaskReceipt::STARTED,
            )
            .await?;
            Ok(())
        })
        .await;
        let stopped = match window {
            Some(window) => window.stop().await,
            None => Ok(()),
        };
        tested.and(stopped).and(lead.stop().await)
    }
    .await;
    outcome.and(world.finish().await)
}
