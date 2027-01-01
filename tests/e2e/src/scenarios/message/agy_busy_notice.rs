//! Hold Messages while an Antigravity notice turn runs tools, then deliver each once.

use std::{io, path::Path, time::Duration};

use serde_json::Value;
use tokio::time::Instant;

use crate::{
    Result, World,
    providers::{Provider, agy as fixture},
    scenarios::{agy::assert_no_notice_for, task::create},
    team,
    world::formation::starts_team,
};

use super::{
    agy_missing_trace::await_notice, agy_work_notice, await_message_input, has_message_input,
    input_once, list, rows, seat_at,
};

pub async fn run(binary: &Path, peer: &Path, coordinator: &Provider) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let outcome = async {
        let config = world.root().join("config/azami");
        std::fs::create_dir_all(&config)?;
        std::fs::write(
            config.join("config.toml"),
            "version = 1\n[delivery]\ndeadline_ms = 4000\n",
        )?;
        let worker_log = world.root().join("agy-busy-notice-worker.log");
        world.start_worker_recording(&worker_log).await?;
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-busy-notice-lead").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let tested = team::check_teams(async {
            let team = starts_team(&mut lead, "agy-busy-notice").await?;
            let member = seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
            let recipient = format!("id={member}");

            let summary = "Run multiple tools before finishing the assigned Task.";
            let task = create::issue(&mut lead, &recipient, summary).await?;
            let task_notice = agy_work_notice(&receiver, "Azami Task (delivery ", ").").await?;
            fixture::invoke_notice_hook(&world, &session, &task_notice, true).await?;
            team::wait_for_task_receipt(
                &mut lead,
                &team,
                &task,
                &mut world.deadline.within(Duration::from_secs(8)),
                team::TaskReceipt::STARTED,
            )
            .await?;

            // While the Task turn is running tools, send two Messages. Reading the
            // first via CLI and replying must neither complete delivery nor report
            // native route unavailability to the sender.
            let first_body = "First Message while Antigravity is running tools.";
            let first = lead.sends_to(&recipient, first_body).await?;

            let read = fixture::daemon_cli_command(
                &world,
                &session,
                &["message", "read", "--team", &team],
                None,
            )
            .await?;
            assert_eq!(read["status"], 0, "daemon message read failed: {read}");
            let read_output: Value = serde_json::from_str(
                read["stdout"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("missing message read stdout"))?,
            )?;
            assert!(
                rows(&read_output, "/result/messages")?
                    .iter()
                    .any(|row| row["message_id"] == first && row["body"] == first_body),
                "daemon message read did not return the waiting Message: {read_output}"
            );
            assert!(!has_message_input(&receiver, first_body)?);

            let reply_body = "Still running tools on the assigned Task.";
            let replied = fixture::daemon_cli_command(
                &world,
                &session,
                &["message", "write", "member", "id=lead", "--team", &team],
                Some(reply_body),
            )
            .await?;
            assert_eq!(
                replied["status"], 0,
                "daemon message write failed: {replied}"
            );
            await_message_input(&lead, reply_body).await?;

            let second_body = "Second Message while Antigravity is still running tools.";
            let second = lead.sends_to(&recipient, second_body).await?;

            let busy_until = Instant::now() + Duration::from_millis(2500);
            while Instant::now() < busy_until {
                let first_row = list::sent_message(&mut lead, &team, &first).await?;
                let second_row = list::sent_message(&mut lead, &team, &second).await?;
                let first_failed = first_row["delivery_stage"] != "waiting"
                    || !first_row["reason"].is_null()
                    || lead.check_input_count(first_body)?;
                let second_failed = second_row["delivery_stage"] != "waiting"
                    || !second_row["reason"].is_null()
                    || lead.check_input_count(second_body)?;
                if first_failed && second_failed {
                    let sender_inputs = lead.inputs()?;
                    return Err(io::Error::other(format!(
                        "busy Antigravity Messages failed delivery: first={first_row}, second={second_row}, sender_inputs={sender_inputs:?}"
                    ))
                    .into());
                }
                assert_no_notice_for(&world, &first)?;
                assert_no_notice_for(&world, &second)?;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            for (id, body) in [(&first, first_body), (&second, second_body)] {
                let row = list::sent_message(&mut lead, &team, id).await?;
                assert_eq!(row["delivery_stage"], "waiting", "{row}");
                assert!(
                    row["reason"].is_null() && !lead.check_input_count(body)?,
                    "busy Antigravity Message {id} failed delivery: row={row}, sender_inputs={:?}",
                    lead.inputs()?
                );
                assert_no_notice_for(&world, id)?;
                assert!(!has_message_input(&receiver, body)?);
            }

            let finished_task = fixture::daemon_cli_command(
                &world,
                &session,
                &["task", "write", &task, "--team", &team, "-k", "result"],
                Some("Completed multi-tool Task."),
            )
            .await?;
            assert_eq!(
                finished_task["status"], 0,
                "daemon task write failed: {finished_task}"
            );
            receiver.provider_event("turn-idle").await?;

            let first_notice = await_notice(&receiver, &first).await?;
            assert_no_notice_for(&world, &second)?;
            list::has_not_started(&mut lead, &team, &second).await?;
            fixture::invoke_notice_hook(&world, &session, &first_notice, true).await?;
            await_message_input(&receiver, first_body).await?;
            list::started(&mut lead, &team, &[&first]).await?;
            assert_no_notice_for(&world, &second)?;

            receiver.provider_event("turn-idle").await?;
            let second_notice = await_notice(&receiver, &second).await?;
            fixture::invoke_notice_hook(&world, &session, &second_notice, true).await?;
            await_message_input(&receiver, second_body).await?;
            list::started(&mut lead, &team, &[&first, &second]).await?;
            receiver.provider_event("turn-idle").await?;

            // Exercise recovery when no idle observation diff reaches the Server:
            // an expired unstarted notice leaves the published pane state "idle",
            // so two busy refusals park the next Message in AwaitingAvailableAgent
            // and a later idle callback emits no PaneUpdated diff. Heartbeat retry
            // must still deliver the waiting Message once.
            let unconfirmed_body = "Expire without starting a turn.";
            let unconfirmed = lead.sends_to(&recipient, unconfirmed_body).await?;
            let unconfirmed_notice = await_notice(&receiver, &unconfirmed).await?;
            list::unknown(&mut lead, &team, &unconfirmed, world.deadline.at()).await?;
            lead.await_input(
                || lead.check_input_count(unconfirmed_body),
                unconfirmed_body,
            )
            .await?;

            let third_body =
                "Deliver once even when no idle observation diff reaches the Server.";
            let third = lead.sends_to(&recipient, third_body).await?;
            let third_delivery = format!("delivery:{third}");
            await_worker_refusals(&worker_log, &third_delivery, 2, world.deadline.at()).await?;
            let third_row = list::sent_message(&mut lead, &team, &third).await?;
            assert_eq!(third_row["delivery_stage"], "waiting", "{third_row}");
            assert!(
                third_row["reason"].is_null() && !lead.check_input_count(third_body)?,
                "parked Antigravity Message reported failure: {third_row}"
            );
            assert_no_notice_for(&world, &third)?;

            receiver.provider_event("turn-idle").await?;
            let third_notice = await_notice(&receiver, &third).await?;
            fixture::invoke_notice_hook(&world, &session, &third_notice, true).await?;
            await_message_input(&receiver, third_body).await?;
            list::started(&mut lead, &team, &[&third]).await?;
            receiver.provider_event("turn-idle").await?;

            // Allow extra heartbeats after completion to verify no duplicate launch.
            tokio::time::sleep(Duration::from_millis(1200)).await;
            for body in [first_body, second_body, third_body] {
                input_once(body, &receiver, &[&lead])?;
                assert!(!lead.check_input_count(body)?);
            }
            let attempts = std::fs::read_to_string(world.root().join(fixture::STARTUP_ATTEMPTS))?;
            for notice in [
                &task_notice,
                &first_notice,
                &second_notice,
                &unconfirmed_notice,
                &third_notice,
            ] {
                assert_eq!(
                    attempts
                        .lines()
                        .filter_map(|line| serde_json::from_str::<String>(line).ok())
                        .filter(|input| input == notice)
                        .count(),
                    1,
                    "expected exactly one startup notice launch for {notice}: {attempts}"
                );
            }
            Ok(())
        })
        .await;
        tested.and(receiver.stop().await).and(lead.stop().await)
    }
    .await;
    outcome.and(world.finish().await)
}

async fn await_worker_refusals(
    worker_log: &Path,
    delivery: &str,
    expected: usize,
    deadline: Instant,
) -> Result<()> {
    tokio::time::timeout_at(deadline, async {
        loop {
            let count = std::fs::read_to_string(worker_log)
                .ok()
                .map_or(0, |contents| {
                    contents
                        .lines()
                        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                        .filter(|row| {
                            row["delivery_id"] == delivery
                                && row["event"] == "direct_delivery_attempt"
                                && row["outcome"] == "not_handed_off"
                        })
                        .count()
                });
            if count >= expected {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "timed out waiting for {expected} busy refusals of {delivery}"
        ))
    })?
}
