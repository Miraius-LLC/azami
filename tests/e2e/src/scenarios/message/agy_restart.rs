//! Reconcile the original provider history after the Worker is replaced.

use std::{io, path::Path};

use serde_json::{Value, json};

use crate::{
    Member, Result, World,
    providers::{Provider, agy as fixture},
    team::NoticeKind,
    world::formation::starts_team,
};

use super::{agy_missing_trace::await_notice, list, seat_at};

pub async fn run(binary: &Path, peer: &Path, coordinator: &Provider) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let result = async {
        let first_log = world.root().join("original-worker.log");
        world.start_worker_recording(&first_log).await?;
        world.stop_shared_agent_server().await?;
        let mut sender = coordinator.start(&world, "agy-restart-sender").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let tested = crate::team::check_teams(async {
            let team = starts_team(&mut sender, "agy-hook-restart").await?;
            let member = seat_at(&world, &mut sender, &mut receiver, &team, "reviewer").await?;
            let body = "Keep the original Message across Worker replacement.";
            let recipient = format!("id={member}");
            receiver.provider_event("turn-busy").await?;
            let message = sender.sends_to(&recipient, body).await?;
            await_waiting_attempt(&first_log, &world, &receiver, &message).await?;
            list::awaiting_pickup(&mut sender, &team, &message).await?;
            assert!(!receiver.has_delivery_notice(NoticeKind::Message, &message)?);
            receiver.provider_event("turn-idle").await?;
            let notice = await_notice(&receiver, &message).await?;
            let response = fixture::invoke_notice_hook(&world, &session, &notice, false).await?;
            list::has_not_started(&mut sender, &team, &message).await?;
            // The provider holds the response while the original Worker exits.
            // Only that original response is written into the conversation.
            receiver.provider_event("turn-busy").await?;
            world.stop_worker().await?;
            let contents = history(&notice, &response, body)?;
            let path = world
                .root()
                .join("home/.gemini/antigravity-cli/brain")
                .join(&session)
                .join(".system_generated/logs/transcript.jsonl");
            std::fs::create_dir_all(
                path.parent()
                    .ok_or_else(|| io::Error::other("missing transcript directory"))?,
            )?;
            std::fs::write(&path, &contents)?;
            let replacement_log = world.root().join("replacement-worker.log");
            world.start_worker_recording(&replacement_log).await?;
            list::started(&mut sender, &team, &[&message]).await?;
            assert_eq!(std::fs::read_to_string(&path)?, contents);
            let attempts = std::fs::read_to_string(world.root().join(fixture::STARTUP_ATTEMPTS))?;
            assert_eq!(
                attempts
                    .lines()
                    .filter_map(|line| serde_json::from_str::<String>(line).ok())
                    .filter(|input| input == &notice)
                    .count(),
                1,
                "the original reference was submitted again"
            );
            assert_eq!(
                receiver
                    .inputs()?
                    .iter()
                    .filter(|input| {
                        fixture::notice::names_item(input, NoticeKind::Message, &message)
                    })
                    .count(),
                1
            );
            let next_body = "Deliver the next Message after the replacement observes idle.";
            let next = sender.sends_to(&recipient, next_body).await?;
            await_waiting_attempt(&replacement_log, &world, &receiver, &next).await?;
            list::awaiting_pickup(&mut sender, &team, &next).await?;
            assert!(!receiver.has_delivery_notice(NoticeKind::Message, &next)?);
            receiver.provider_event("turn-idle").await?;
            let next_notice = await_notice(&receiver, &next).await?;
            fixture::invoke_notice_hook(&world, &session, &next_notice, true).await?;
            receiver
                .await_input(|| receiver.check_input_count(next_body), next_body)
                .await?;
            list::started(&mut sender, &team, &[&next]).await?;
            let attempts = std::fs::read_to_string(world.root().join(fixture::STARTUP_ATTEMPTS))?;
            assert_eq!(
                attempts
                    .lines()
                    .filter_map(|line| serde_json::from_str::<String>(line).ok())
                    .filter(|input| input == &next_notice)
                    .count(),
                1
            );
            Ok(())
        })
        .await;
        let closed = receiver.stop().await.and(sender.stop().await);
        tested.and(closed)
    }
    .await;
    result.and(world.finish().await)
}

async fn await_waiting_attempt(
    path: &Path,
    world: &World,
    receiver: &Member,
    message: &str,
) -> Result<()> {
    let delivery = format!("delivery:{message}");
    let mut polls = tokio::time::interval(std::time::Duration::from_millis(25));
    let attempt: Result<Value> = tokio::time::timeout_at(world.deadline.at(), async {
        loop {
            polls.tick().await;
            assert!(
                !receiver.has_delivery_notice(NoticeKind::Message, message)?,
                "the busy conversation received a notice"
            );
            if let Ok(log) = std::fs::read_to_string(path)
                && let Some(row) = log
                    .lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .find(|row| {
                        row["delivery_id"] == delivery && row["event"] == "direct_delivery_attempt"
                    })
            {
                return Ok(row);
            }
        }
    })
    .await?;
    let row = attempt?;
    assert_eq!(row["outcome"], "not_handed_off", "{row}");
    Ok(())
}

pub(super) fn history(notice: &str, response: &Value, body: &str) -> Result<String> {
    let steps = response["response"]["injectSteps"]
        .as_array()
        .ok_or_else(|| io::Error::other("the original hook response is missing"))?;
    let mut rows = vec![json!({"type":"USER_INPUT", "content":notice})];
    for step in steps {
        if let Some(marker) = step["systemMessage"]["systemMessage"].as_str() {
            rows.push(json!({"type":"SYSTEM_MESSAGE", "content":marker}));
        } else if let Some(text) = step["userMessage"].as_str() {
            rows.push(json!({"type":"USER_INPUT", "content":text}));
        }
    }
    assert_eq!(
        rows.iter()
            .filter(|row| row["type"] == "USER_INPUT"
                && row["content"]
                    .as_str()
                    .is_some_and(|text| text.lines().any(|line| line == body)))
            .count(),
        1
    );
    let mut text = rows
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    text.push('\n');
    Ok(text)
}
