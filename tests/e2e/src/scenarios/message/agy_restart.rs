//! Reconcile the original provider history after the Worker is replaced.

use std::{io, path::Path};

use serde_json::{Value, json};

use crate::{
    Result, World,
    providers::{Provider, agy as fixture},
    team::NoticeKind,
    world::formation::starts_team,
};

use super::{list, seat_at};

pub async fn run(binary: &Path, peer: &Path, coordinator: &Provider) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let result = async {
        world.start_worker().await?;
        world.stop_shared_agent_server().await?;
        let mut sender = coordinator.start(&world, "agy-restart-sender").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let tested = crate::team::check_teams(async {
            let team = starts_team(&mut sender, "agy-hook-restart").await?;
            let member = seat_at(&world, &mut sender, &mut receiver, &team, "reviewer").await?;
            let body = "Keep the original Message across Worker replacement.";
            let message = sender.sends_to(&format!("id={member}"), body).await?;
            receiver
                .await_input(
                    || receiver.has_delivery_notice(NoticeKind::Message, &message),
                    "the original startup notice",
                )
                .await?;
            let notice = receiver
                .inputs()?
                .into_iter()
                .find(|input| fixture::notice::names_item(input, NoticeKind::Message, &message))
                .ok_or_else(|| io::Error::other("the original startup notice is missing"))?;
            let response = fixture::invoke_notice_hook(&world, &session, &notice, false).await?;
            list::has_not_started(&mut sender, &team, &message).await?;
            // The provider holds the response while the original Worker exits.
            // Only that original response is written into the conversation.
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
            world.start_worker().await?;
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
            Ok(())
        })
        .await;
        let closed = receiver.stop().await.and(sender.stop().await);
        tested.and(closed)
    }
    .await;
    result.and(world.finish().await)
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
