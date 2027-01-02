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
    /// The seat moves to another conversation while the first notice is unclaimed.
    SeatMoved,
    /// The first notice's sender is still starting when its deadline passes.
    SlowSender,
}

pub async fn run(binary: &Path, peer: &Path, coordinator: &Provider, case: Case) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let outcome = async {
        let config = world.root().join("config/azami");
        std::fs::create_dir_all(&config)?;
        // Leave time to move the seat while the first notice is unclaimed. The
        // Server's five-second input lease caps any longer deadline.
        let deadline_ms = if case == Case::SeatMoved { 5000 } else { 4000 };
        std::fs::write(
            config.join("config.toml"),
            format!("version = 1\n[delivery]\ndeadline_ms = {deadline_ms}\n"),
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
                    if row["delivery_recovery"][0]["state"] == "blocked" {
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
                assert_eq!(
                    settled["delivery_recovery"][0]["reason_code"], "no_eligible_native_route",
                    "the coordinator must not be told to wait: {settled}"
                );
                const STOPPED: &str = "did not pick up the notice 3 times";
                lead.await_input(
                    || lead.has_matching_input(|input| input.contains(STOPPED)),
                    STOPPED,
                )
                .await?;
                let shown = lead.invoke(&["team", "show", &team], None).await?;
                let contexts = shown["result"]["contexts"].as_array();
                assert!(
                    contexts.into_iter().flatten().any(|context| {
                        context["result"]["delivery_recovery"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|row| row["task_id"] == task && row["state"] == "blocked")
                    }),
                    "team show must report the stopped delivery: {shown}"
                );
                receiver.provider_event("turn-idle").await?;
                tokio::time::sleep(Duration::from_secs(3)).await;
                assert_eq!(count_task_startup_attempts(&world)?, 3);

                // Creating the Task again starts it as soon as the hook works.
                let again = "Review this once, again.";
                let replacement = create::issue(&mut lead, &format!("id={member}"), again).await?;
                let notice = loop {
                    let found = receiver
                        .inputs()?
                        .into_iter()
                        .filter(|input| input.starts_with(TASK_PREFIX))
                        .nth(3);
                    if let Some(notice) = found {
                        break notice;
                    }
                    if tokio::time::Instant::now() >= world.deadline.at() {
                        return Err(io::Error::other("no notice for the new Task").into());
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                };
                fixture::invoke_notice_hook(&world, &session, &notice, true).await?;
                receiver
                    .await_input(
                        || crate::providers::has_task_input(receiver, &replacement, again),
                        again,
                    )
                    .await?;
                let told = lead
                    .inputs()?
                    .into_iter()
                    .filter(|input| input.contains(STOPPED))
                    .count();
                assert_eq!(told, 1, "the coordinator hears about the stop once");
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
            let session = if case == Case::SeatMoved {
                uuid::Uuid::new_v4().to_string()
            } else {
                session.clone()
            };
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
            if case == Case::SeatMoved {
                // Another conversation takes the seat only when the coordinator moves it.
                let target = super::ready_seating_target(&world, receiver).await?;
                lead.invoke(&["member", "move", &member, &target, "--team", &team], None)
                    .await?;
                let moved = team::task_delivery_status(&mut lead, &team, &task).await?;
                assert_eq!(
                    moved["delivery_recovery"][0]["state"], "confirming_input",
                    "the first notice must still be open when the seat moves: {moved}"
                );
            }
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
            if case == Case::WindowResumed {
                // The seat already followed its conversation, so this move changes nothing.
                let target = super::ready_seating_target(&world, receiver).await?;
                let args = ["member", "move", &member, &target, "--team", &team];
                let moved = lead.invoke(&args, None).await?;
                assert_eq!(moved["result"]["restored"]["target_id"], target, "{moved}");
                assert_eq!(moved["result"]["unsent_task_ids"], json!([]), "{moved}");
            }
            assert_eq!(count_task_startup_attempts(&world)?, 2);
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
