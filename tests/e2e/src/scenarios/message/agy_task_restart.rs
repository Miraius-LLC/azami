//! Recover a fenced Task's start from a later provider invocation.

use std::{io, path::Path, time::Duration};

use serde_json::{Value, json};

use crate::{
    Result, World,
    providers::{Provider, agy as fixture},
    scenarios::task::create,
    team,
    world::{
        AgentMode,
        formation::starts_team,
        rpc_fault::{Boundary, PERMIT, RECEIPT, SUBSCRIPTION},
    },
};

pub async fn run(
    binary: &Path,
    peer: &Path,
    coordinator: &Provider,
    reference_only: bool,
    reconnect: bool,
) -> Result<()> {
    let mut world = World::start_with_rpc_faults(binary, peer, AgentMode::Substitute).await?;
    let launcher = std::env::var_os("AZAMI_E2E_MANAGED_LAUNCHER");
    let outcome = async {
        let subscription = reconnect
            .then(|| {
                world
                    .rpc_relay()?
                    .arm(SUBSCRIPTION, Boundary::Streaming, None)
            })
            .transpose()?;
        super::start_agy_hook_worker(&mut world, launcher.as_deref()).await?;
        let subscription = if let Some(mut gate) = subscription {
            let generation = gate
                .observed_reference(world.deadline.at())
                .await?
                .ok_or_else(|| io::Error::other("no original subscription generation"))?;
            Some((gate, generation))
        } else {
            None
        };
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-task-restart-sender").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let tested = team::check_teams(async {
            let team = starts_team(&mut lead, "agy-task-hook-restart").await?;
            let member =
                super::seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
            let mut permit = world
                .rpc_relay()?
                .arm(PERMIT, Boundary::AfterCommit, None)?;
            let body = "Keep the original Task across Worker replacement.";
            // JSON escapes the newlines, putting the response over the hook's limit.
            let summary = if reference_only {
                format!("{body}\n{}End of the full Task.", "\n".repeat(65_400))
            } else {
                body.to_owned()
            };
            let task = create::issue(&mut lead, &format!("id={member}"), &summary).await?;
            let delivery = task.replacen("task:", "delivery:", 1);
            permit.arrived(world.deadline.at(), &delivery).await?;
            permit.release(true)?;
            let prefix = "Azami Task (delivery ";
            let notice = super::agy_work_notice(&receiver, prefix, ").").await?;

            let mut receipt = world
                .rpc_relay()?
                .arm(RECEIPT, Boundary::BeforeWriter, None)?;
            let response = fixture::invoke_notice_hook(&world, &session, &notice, true).await?;
            if reference_only {
                let guide = response["response"]["injectSteps"][1]["userMessage"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("missing Task read guidance"))?;
                let arguments =
                    json!({"kind":"Task","id":task,"args":["task","list","--json"]}).to_string();
                assert!(guide.lines().any(|line| line == arguments));
                assert!(!guide.contains(body));
            } else {
                receiver
                    .await_input(
                        || crate::providers::has_task_input(&receiver, &task, body),
                        body,
                    )
                    .await?;
            }
            let reference = notice
                .strip_prefix(prefix)
                .unwrap()
                .strip_suffix(").")
                .unwrap();
            receipt.arrived(world.deadline.at(), reference).await?;
            let ordinary =
                fixture::invoke_later_notice_hook(&world, &session, &notice, false).await?;
            assert!(ordinary["response"].is_null());
            let pending = team::task_delivery_status(&mut lead, &team, &task).await?;
            assert_eq!(
                pending["delivery_receipts"],
                json!([]),
                "the original observer owns the turn"
            );
            // Drop the first start Receipt after the provider has recorded the body.
            if let Some((gate, generation)) = subscription {
                let mut current =
                    world
                        .rpc_relay()?
                        .arm(SUBSCRIPTION, Boundary::Streaming, None)?;
                gate.release(false)?;
                let replacement = current
                    .observed_reference(world.deadline.at())
                    .await?
                    .ok_or_else(|| io::Error::other("no replacement subscription generation"))?;
                assert_ne!(generation, replacement);
                current.release(true)?;
                world.wait_for_worker().await?;
                println!("Subscription renewed in the running Worker");
            } else {
                replace_delivery_worker(&mut world, launcher.is_some()).await?;
            }
            let _receipt = reconnect.then_some(receipt);
            let path = world
                .root()
                .join("home/.gemini/antigravity-cli/brain")
                .join(&session)
                .join(".system_generated/logs/transcript.jsonl");
            let history = std::fs::read_to_string(&path)?;
            let no_body = history.lines().take(2).collect::<Vec<_>>().join("\n") + "\n";
            std::fs::write(&path, no_body)?;
            let empty = fixture::invoke_later_notice_hook(&world, &session, &notice, false).await?;
            assert!(empty["response"].is_null());
            let pending = team::task_delivery_status(&mut lead, &team, &task).await?;
            assert_eq!(pending["delivery_receipts"], json!([]));
            // Start depends on the recorded input, even without the optional identity.
            let history = history.lines().take(3).collect::<Vec<_>>().join("\n") + "\n";
            std::fs::write(&path, &history)?;

            let mut foreign = fixture::start_foreign_daemon(&world).await?;
            let foreign_result =
                fixture::invoke_later_notice_hook(&world, &session, &notice, true).await;
            foreign.kill().await?;
            assert!(foreign_result?["response"].is_null());
            let wrong_conversation = uuid::Uuid::new_v4().to_string();
            fixture::invoke_later_notice_hook(&world, &wrong_conversation, &notice, false).await?;
            let old = if reference == "00000000" {
                "00000001"
            } else {
                "00000000"
            };
            let old_notice = format!("{prefix}{old}).");
            fixture::invoke_later_notice_hook(&world, &session, &old_notice, false).await?;
            let pending = team::task_delivery_status(&mut lead, &team, &task).await?;
            assert_eq!(
                pending["delivery_receipts"],
                json!([]),
                "the hook did not match"
            );
            let confirmed =
                fixture::invoke_later_notice_hook(&world, &session, &notice, false).await?;
            assert!(confirmed["response"].is_null());
            team::wait_for_task_receipt(
                &mut lead,
                &team,
                &task,
                &mut world.deadline.within(Duration::from_secs(8)),
                team::TaskReceipt::STARTED,
            )
            .await?;
            let repeated =
                fixture::invoke_later_notice_hook(&world, &session, &notice, false).await?;
            assert!(repeated["response"].is_null());
            if launcher.is_none() && !reconnect {
                replace_delivery_worker(&mut world, false).await?;
                let repeated =
                    fixture::invoke_later_notice_hook(&world, &session, &notice, false).await?;
                assert!(repeated["response"].is_null());
            }
            let row = team::task_delivery_status(&mut lead, &team, &task).await?;
            let receipts = row["delivery_receipts"].as_array().unwrap();
            assert_eq!(
                receipts
                    .iter()
                    .filter(|receipt| {
                        receipt["delivery_id"] == delivery
                            && receipt["stage_code"] == "turn_started"
                    })
                    .count(),
                1
            );
            assert_eq!(std::fs::read_to_string(&path)?, history);
            let attempts = std::fs::read_to_string(world.root().join(fixture::STARTUP_ATTEMPTS))?;
            assert_eq!(
                attempts
                    .lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .filter(|input| input.as_str().is_some_and(|text| text.starts_with(prefix)))
                    .count(),
                1
            );
            Ok(())
        })
        .await;
        tested.and(receiver.stop().await).and(lead.stop().await)
    }
    .await;
    super::finish_agy_hook_world(world, launcher.is_some(), outcome).await
}

pub(super) async fn replace_delivery_worker(world: &mut World, managed: bool) -> Result<()> {
    if !managed {
        world.stop_worker().await?;
        return world.start_worker().await;
    }
    let status = world.managed_worker_status().await?;
    let previous = status["delivery_pid"]
        .as_i64()
        .and_then(|pid| i32::try_from(pid).ok())
        .and_then(rustix::process::Pid::from_raw)
        .ok_or_else(|| io::Error::other("missing managed fixture delivery process"))?;
    rustix::process::kill_process(previous, rustix::process::Signal::KILL)?;
    tokio::time::timeout_at(world.deadline.within(Duration::from_secs(8)), async {
        loop {
            let status = world.managed_worker_status().await?;
            if status["delivery_ready"] == true
                && status["delivery_pid"]
                    .as_i64()
                    .is_some_and(|pid| pid != i64::from(previous.as_raw_nonzero().get()))
            {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await?
}
