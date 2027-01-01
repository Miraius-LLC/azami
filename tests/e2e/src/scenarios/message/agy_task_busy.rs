//! Recover an Antigravity Task whose startup notice expired before any hook took its body,
//! while keeping a taken-and-lost response unconfirmed so work never starts twice.

use std::{io, path::Path, time::Duration};

use serde_json::{Value, json};
use tokio::time::Instant;

use crate::{
    Member, Result, World,
    providers::{Provider, agy as fixture},
    scenarios::task::create,
    team,
    world::formation::starts_team,
};

use super::{
    agy_missing_trace::await_notice, agy_work_notice, await_message_input, input_once, list,
    seat_at,
};

pub(super) const TASK_PREFIX: &str = "Azami Task (delivery ";

pub async fn run(
    binary: &Path,
    peer: &Path,
    coordinator: &Provider,
    hook_takes_and_loses_body: bool,
) -> Result<()> {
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
        let mut lead = coordinator.start(&world, "agy-task-busy-lead").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let mut neighbor = coordinator.start(&world, "agy-task-busy-neighbor").await?;
        let tested = team::check_teams(async {
            let team = starts_team(&mut lead, "agy-task-busy").await?;
            let member = seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
            let neighbor_member = super::assign_role(
                &world,
                &mut lead,
                &mut neighbor,
                &team,
                "author",
                &["--new-role"],
            )
            .await?;
            let recipient = format!("id={member}");
            let neighbor_recipient = format!("id={neighbor_member}");

            // Start an earlier Message turn in the Antigravity window, then record
            // a Task while observed busy (deferred with observation_unavailable).
            let work_starter = "Begin multi-step work before the Task arrives.";
            let starter_id = lead.sends_to(&recipient, work_starter).await?;
            let starter_notice = await_notice(&receiver, &starter_id).await?;
            fixture::invoke_notice_hook(&world, &session, &starter_notice, true).await?;
            await_message_input(&receiver, work_starter).await?;
            receiver.provider_event("turn-busy").await?;
            await_activity(&world, &mut lead, &team, &member, "working").await?;

            let summary = if hook_takes_and_loses_body {
                "Do not redeliver a Task after its hook already took the body."
            } else {
                "Redeliver an unclaimed Task once after Antigravity finishes working."
            };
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
                .ok_or_else(|| io::Error::other("missing deferred Task ID"))?
                .to_owned();

            // Simulate a brief status gap during ongoing work so the Task reaches
            // session_bound + input_admitted + startup_notice launch while busy.
            receiver.provider_event("turn-idle").await?;
            let first_task_notice = agy_work_notice(&receiver, TASK_PREFIX, ").").await?;
            receiver.provider_event("turn-busy").await?;

            if hook_takes_and_loses_body {
                let taken =
                    fixture::invoke_notice_hook(&world, &session, &first_task_notice, false)
                        .await?;
                assert!(
                    taken["response"]["injectSteps"]
                        .as_array()
                        .is_some_and(|steps| !steps.is_empty()),
                    "expected the first hook invocation to take the Task body: {taken}"
                );
                // Only the Server's 30-second maintenance tick settles an input
                // that expired without evidence. Allow the 4-second lease, one
                // full tick, and time to read the result.
                await_task_recovery_state(
                    &mut lead,
                    &team,
                    &task,
                    "uncertain",
                    world.deadline.within(Duration::from_secs(4 + 30 + 2)),
                )
                .await?;
                receiver.provider_event("turn-idle").await?;
                tokio::time::sleep(Duration::from_secs(3)).await;
                let row = team::task_delivery_status(&mut lead, &team, &task).await?;
                assert_eq!(row["delivery_receipts"], json!([]), "{row}");
                assert_eq!(row["delivery_recovery"][0]["state"], "uncertain", "{row}");
                assert!(!crate::providers::has_task_input(
                    &receiver, &task, summary
                )?);
                assert_eq!(count_task_startup_attempts(&world)?, 1);
                return Ok(());
            }

            // 1. While Window 1's admitted Task is waiting up to its lease deadline,
            // another window's Message and Task must deliver immediately without blocking.
            let neighbor_start = Instant::now();
            let neighbor_msg = "Deliver to another window while Antigravity waits for its lease.";
            let neighbor_msg_id = lead.sends_to(&neighbor_recipient, neighbor_msg).await?;
            await_message_input(&neighbor, neighbor_msg).await?;
            list::delivered_batch(&mut lead, &team, &[&neighbor_msg_id]).await?;
            let neighbor_task_body = "Deliver a Task to another window without waiting 30s.";
            let neighbor_task =
                create::issue(&mut lead, &neighbor_recipient, neighbor_task_body).await?;
            team::await_task_delivery(
                &mut lead,
                &neighbor,
                &team,
                &neighbor_task,
                neighbor_task_body,
            )
            .await?;
            assert!(
                neighbor_start.elapsed() < Duration::from_secs(3),
                "other window delivery blocked behind Antigravity lease wait: {:?}",
                neighbor_start.elapsed()
            );

            // Wait until the unclaimed Task transitions to waiting (not_sent) rather
            // than uncertain (input_abandoned).
            await_task_not_sent_waiting(
                &mut lead,
                &team,
                &task,
                world.deadline.within(Duration::from_secs(12)),
            )
            .await?;

            // 2. The queued bare reference notice enters the conversation late after
            // its body was reclaimed. The hook returns null (no body), and reading
            // `azami task list --json` without reporting does not prevent one clean
            // automatic redelivery with a new reference when idle.
            let late =
                fixture::invoke_notice_hook(&world, &session, &first_task_notice, false).await?;
            assert!(
                late["response"].is_null(),
                "reclaimed Task notice must not return a body to a late hook: {late}"
            );
            let inspected = fixture::daemon_cli_command(
                &world,
                &session,
                &["task", "list", "--json", "--team", &team],
                None,
            )
            .await?;
            assert_eq!(
                inspected["status"], 0,
                "daemon task list failed: {inspected}"
            );
            let inspected_json: Value = serde_json::from_str(
                inspected["stdout"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("missing task list stdout"))?,
            )?;
            let entries = inspected_json["result"]["contexts"][0]["result"]["entries"]
                .as_array()
                .ok_or_else(|| io::Error::other("missing task list entries"))?;
            assert!(
                entries.iter().any(|entry| entry["task_id"] == task
                    && entry["summary"] == summary
                    && entry["delivery_receipts"] == json!([])),
                "task list did not show the unstarted Task: {inspected_json}"
            );

            let idle_at = Instant::now();
            receiver.provider_event("turn-idle").await?;
            let redelivered_notice =
                await_distinct_task_notice(&receiver, &first_task_notice, world.deadline.at())
                    .await?;
            assert_ne!(redelivered_notice, first_task_notice);
            let redelivered =
                fixture::invoke_notice_hook(&world, &session, &redelivered_notice, true).await?;
            assert!(
                redelivered["response"]["injectSteps"]
                    .as_array()
                    .is_some_and(|steps| !steps.is_empty()),
                "redelivered Task notice did not return its body: {redelivered}"
            );
            receiver
                .await_input(
                    || crate::providers::has_task_input(&receiver, &task, summary),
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
            assert!(
                idle_at.elapsed() < Duration::from_secs(4),
                "idle after not_sent waited for a slow timer instead of waking promptly: {:?}",
                idle_at.elapsed()
            );
            let finished = fixture::daemon_cli_command(
                &world,
                &session,
                &["task", "write", &task, "--team", &team, "-k", "result"],
                Some("Completed redelivered Task once."),
            )
            .await?;
            assert_eq!(finished["status"], 0, "{finished}");
            receiver.provider_event("turn-idle").await?;

            // 2b. If Antigravity reads `task list --json` on a late bare notice and
            // already writes a Report before ending that turn, recovery stops and
            // does NOT redeliver a duplicate turn.
            receiver.provider_event("turn-busy").await?;
            await_activity(&world, &mut lead, &team, &member, "working").await?;
            let manual_summary = "Stop automatic redelivery once reported from task list.";
            let manual_created = lead
                .invoke(
                    &[
                        "task",
                        "create",
                        &recipient,
                        "--summary",
                        manual_summary,
                        "--team",
                        &team,
                    ],
                    None,
                )
                .await?;
            let manual_task = manual_created["result"]["task_id"]
                .as_str()
                .ok_or_else(|| io::Error::other("missing manual Task ID"))?
                .to_owned();
            let before_manual = count_task_startup_attempts(&world)?;
            receiver.provider_event("turn-idle").await?;
            let manual_notice = await_nth_task_notice(&receiver, 3, world.deadline.at()).await?;
            receiver.provider_event("turn-busy").await?;
            await_task_not_sent_waiting(
                &mut lead,
                &team,
                &manual_task,
                world.deadline.within(Duration::from_secs(12)),
            )
            .await?;
            let manual_late =
                fixture::invoke_notice_hook(&world, &session, &manual_notice, false).await?;
            assert!(manual_late["response"].is_null());
            let manual_progress = fixture::daemon_cli_command(
                &world,
                &session,
                &[
                    "task",
                    "write",
                    &manual_task,
                    "--team",
                    &team,
                    "-k",
                    "progress",
                ],
                Some("Started from task list before redelivery."),
            )
            .await?;
            assert_eq!(manual_progress["status"], 0, "{manual_progress}");
            receiver.provider_event("turn-idle").await?;
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert_eq!(
                count_task_startup_attempts(&world)? - before_manual,
                1,
                "reported open Task must not launch a second startup notice"
            );
            assert!(!crate::providers::has_task_input(
                &receiver,
                &manual_task,
                manual_summary
            )?);
            let manual_done = fixture::daemon_cli_command(
                &world,
                &session,
                &[
                    "task",
                    "write",
                    &manual_task,
                    "--team",
                    &team,
                    "-k",
                    "result",
                ],
                Some("Completed from task list before redelivery."),
            )
            .await?;
            assert_eq!(manual_done["status"], 0, "{manual_done}");

            // 3. No status callback follows a Message notice. The window still
            // reads as idle while that notice refuses the next Task. The expired
            // notice must end by itself and deliver the Task once.
            let stale_msg = "Expire without any status callback.";
            let stale_id = lead.sends_to(&recipient, stale_msg).await?;
            let _stale_notice = await_notice(&receiver, &stale_id).await?;

            let before_entry_task = count_task_startup_attempts(&world)?;
            let entry_summary = "Deliver this Task once although a status callback was missed.";
            let entry_created = lead
                .invoke(
                    &[
                        "task",
                        "create",
                        &recipient,
                        "--summary",
                        entry_summary,
                        "--team",
                        &team,
                    ],
                    None,
                )
                .await?;
            let entry_task = entry_created["result"]["task_id"]
                .as_str()
                .ok_or_else(|| io::Error::other("missing entry-refused Task ID"))?
                .to_owned();
            await_task_recovery_state(
                &mut lead,
                &team,
                &entry_task,
                "waiting",
                world.deadline.within(Duration::from_secs(8)),
            )
            .await?;
            assert_eq!(count_task_startup_attempts(&world)?, before_entry_task);

            list::unknown(&mut lead, &team, &stale_id, world.deadline.at()).await?;
            lead.await_input(|| lead.check_input_count(stale_msg), stale_msg)
                .await?;
            // No provider event here: the window never reports another status.
            let entry_notice = await_nth_task_notice(&receiver, 4, world.deadline.at()).await?;
            fixture::invoke_notice_hook(&world, &session, &entry_notice, true).await?;
            receiver
                .await_input(
                    || crate::providers::has_task_input(&receiver, &entry_task, entry_summary),
                    entry_summary,
                )
                .await?;
            team::wait_for_task_receipt(
                &mut lead,
                &team,
                &entry_task,
                &mut world.deadline.within(Duration::from_secs(8)),
                team::TaskReceipt::STARTED,
            )
            .await?;
            assert_eq!(
                count_task_startup_attempts(&world)? - before_entry_task,
                1,
                "entry-refused Task must launch exactly one startup notice once idle"
            );
            input_once(neighbor_msg, &neighbor, &[&lead, &receiver])?;
            Ok(())
        })
        .await;
        tested
            .and(neighbor.stop().await)
            .and(receiver.stop().await)
            .and(lead.stop().await)
    }
    .await;
    outcome.and(world.finish().await)
}

pub(super) fn count_task_startup_attempts(world: &World) -> io::Result<usize> {
    let attempts = match std::fs::read_to_string(world.root().join(fixture::STARTUP_ATTEMPTS)) {
        Ok(attempts) => attempts,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    Ok(attempts
        .lines()
        .filter_map(|line| serde_json::from_str::<String>(line).ok())
        .filter(|input| input.starts_with(TASK_PREFIX))
        .count())
}

pub(super) async fn await_distinct_task_notice(
    receiver: &Member,
    previous: &str,
    deadline: Instant,
) -> Result<String> {
    tokio::time::timeout_at(deadline, async {
        loop {
            if let Some(found) = receiver
                .inputs()?
                .into_iter()
                .find(|input| input.starts_with(TASK_PREFIX) && input != previous)
            {
                return Ok(found);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| io::Error::other("timed out waiting for redelivered Task notice"))?
}

async fn await_nth_task_notice(receiver: &Member, nth: usize, deadline: Instant) -> Result<String> {
    tokio::time::timeout_at(deadline, async {
        loop {
            let notices: Vec<_> = receiver
                .inputs()?
                .into_iter()
                .filter(|input| input.starts_with(TASK_PREFIX))
                .collect();
            if let Some(found) = notices.get(nth - 1) {
                return Ok(found.clone());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("timed out waiting for Task notice #{nth}")))?
}

async fn await_task_not_sent_waiting(
    lead: &mut Member,
    team: &str,
    task: &str,
    deadline: Instant,
) -> Result<Value> {
    tokio::time::timeout_at(deadline, async {
        loop {
            let row = team::task_delivery_status(lead, team, task).await?;
            let state = row["delivery_recovery"][0]["state"].as_str();
            let proof = row["delivery_recovery"][0]["proof_kind"].as_str();
            if state == Some("uncertain") {
                return Err(io::Error::other(format!(
                    "unclaimed Antigravity Task became uncertain (input_abandoned) instead of waiting (not_sent): {row}"
                ))
                .into());
            }
            if state == Some("waiting") && proof == Some("confirmed_non_submission") {
                return Ok(row);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("timed out waiting for Task {task} not_sent recovery")))?
}

pub(super) async fn await_task_recovery_state(
    lead: &mut Member,
    team: &str,
    task: &str,
    expected: &str,
    deadline: Instant,
) -> Result<Value> {
    tokio::time::timeout_at(deadline, async {
        loop {
            let row = team::task_delivery_status(lead, team, task).await?;
            if row["delivery_recovery"][0]["state"].as_str() == Some(expected) {
                return Ok(row);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "timed out waiting for Task {task} recovery state {expected}"
        ))
    })?
}

pub(super) async fn await_activity(
    world: &World,
    coordinator: &mut Member,
    team: &str,
    member: &str,
    expected: &str,
) -> Result<()> {
    let mut polls = tokio::time::interval(Duration::from_millis(50));
    tokio::time::timeout_at(world.deadline.within(Duration::from_secs(8)), async {
        loop {
            polls.tick().await;
            let shown = coordinator.invoke(&["team", "show", team], None).await?;
            let contexts = shown["result"]["contexts"].as_array().into_iter().flatten();
            let shown = contexts
                .filter(|context| context["actor"]["team_id"] == team)
                .flat_map(|context| {
                    context["result"]["member_overview"]["members"]
                        .as_array()
                        .into_iter()
                        .flatten()
                })
                .any(|row| {
                    row["member_id"] == member && row["observation"]["activity"] == expected
                });
            if shown {
                return Ok(());
            }
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("the receiver was not observed {expected}")))?
}
