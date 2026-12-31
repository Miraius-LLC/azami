//! Release an expired reference only after a fresh idle observation.

use std::{io, path::Path};

use crate::{
    Member, Result, World,
    providers::{Provider, agy as fixture},
    team::NoticeKind,
    world::formation::starts_team,
};

use super::{finish_agy_hook_world, list, seat_at, start_agy_hook_worker};

#[derive(Clone, Copy)]
pub enum History {
    Unchanged,
    Missing,
    Replaced,
    ResumedElsewhere,
}

pub async fn run(binary: &Path, peer: &Path, coordinator: &Provider, case: History) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let launcher = std::env::var_os("AZAMI_E2E_MANAGED_LAUNCHER");
    let outcome = async {
        // Keep both expiry events within the scene budget using this
        // disposable Worker's documented delivery setting.
        let config = world.root().join("config/azami");
        std::fs::create_dir_all(&config)?;
        std::fs::write(
            config.join("config.toml"),
            "version = 1\n[delivery]\ndeadline_ms = 8000\n",
        )?;
        start_agy_hook_worker(&mut world, launcher.as_deref()).await?;
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-expired-notice-lead").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let team = starts_team(&mut lead, "agy-expired-notice").await?;
        let member = seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
        let history = world
            .root()
            .join("home/.gemini/antigravity-cli/brain")
            .join(&session)
            .join(".system_generated/logs/transcript.jsonl");
        std::fs::create_dir_all(
            history
                .parent()
                .ok_or_else(|| io::Error::other("missing history directory"))?,
        )?;
        let earlier = "{\"type\":\"PLANNER_RESPONSE\",\"content\":\"An earlier turn.\"}\n";
        if !matches!(case, History::Missing) {
            std::fs::write(&history, earlier.repeat(100_000))?;
        }
        let body = "Keep the first Message unconfirmed after it misses the original conversation.";
        let original = lead.sends_to(&format!("id={member}"), body).await?;
        let original_notice = await_notice(&receiver, &original).await?;
        if matches!(case, History::Replaced) {
            let replacement = history.with_extension("replacement");
            std::fs::write(&replacement, earlier)?;
            std::fs::rename(replacement, &history)?;
            let consumed =
                fixture::invoke_notice_hook(&world, &session, &original_notice, false).await?;
            assert!(consumed["response"]["injectSteps"].is_array());
        }
        crate::team::check_teams(async {
            // This idle callback precedes expiry and cannot release the original reference.
            receiver.provider_event("turn-idle").await?;
            list::unknown(&mut lead, &team, &original, world.deadline.at()).await?;
            if matches!(case, History::ResumedElsewhere) {
                let another = uuid::Uuid::new_v4();
                receiver
                    .provider_event(&format!("resume:{another}"))
                    .await?;
                fixture::enable_auto_start(&world)?;
                let mut resumed = fixture::start_ordinary(
                    &world,
                    "agy-resumed-receiver",
                    None,
                    Some(&session),
                    false,
                )
                .await?;
                let target = super::ready_seating_target(&world, &mut resumed).await?;
                lead.invoke(&["member", "move", &member, &target, "--team", &team], None)
                    .await?;
                let next_body = "Deliver one Message to the resumed window.";
                let next = lead.sends_to(&format!("id={member}"), next_body).await?;
                let next_notice = await_notice(&resumed, &next).await?;
                let late =
                    fixture::invoke_notice_hook(&world, &session, &original_notice, true).await?;
                assert!(late["response"].is_null(), "the expired hook got a body");
                fixture::invoke_notice_hook(&world, &session, &next_notice, true).await?;
                resumed.conversation_shows_once(next_body).await?;
                list::started(&mut lead, &team, &[&next]).await?;
                assert!(!receiver.check_input_count(next_body)?);
                assert!(!resumed.check_input_count(body)?);
                assert_eq!(
                    list::sent_message(&mut lead, &team, &original).await?["delivery_stage"],
                    "unknown"
                );
                return resumed.stop().await;
            }
            let next_body = "Deliver the next Message after a new idle callback.";
            let next = lead.sends_to(&format!("id={member}"), next_body).await?;
            list::awaiting_pickup(&mut lead, &team, &next).await?;
            assert!(!receiver.has_delivery_notice(NoticeKind::Message, &next)?);
            receiver.provider_event("turn-idle").await?;
            let next_notice = await_notice(&receiver, &next).await?;

            let late =
                fixture::invoke_notice_hook(&world, &session, &original_notice, true).await?;
            assert!(late["response"].is_null(), "the expired hook got a body");
            assert!(!receiver.check_input_count(body)?);
            assert_eq!(
                list::sent_message(&mut lead, &team, &original).await?["delivery_stage"],
                "unknown"
            );
            lead.await_input(|| lead.check_input_count(body), body)
                .await?;

            // The late first notice takes the turn's first invocation. The
            // next notice is visible but has no invocation of its own.
            let next_input = serde_json::json!({"type":"USER_INPUT","content":next_notice});
            let completed = serde_json::json!({"type":"PLANNER_RESPONSE","content":"Turn ended."});
            use std::io::Write as _;
            writeln!(
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&history)?,
                "{next_input}\n{completed}"
            )?;
            receiver.provider_event("turn-idle").await?;
            list::unknown(&mut lead, &team, &next, world.deadline.at()).await?;
            lead.await_input(|| lead.check_input_count(next_body), next_body)
                .await?;
            assert!(!receiver.check_input_count(next_body)?);

            let third_body = "Deliver this Message after the combined turn ends.";
            let third = lead.sends_to(&format!("id={member}"), third_body).await?;
            let third_notice = await_notice(&receiver, &third).await?;
            fixture::invoke_notice_hook(&world, &session, &third_notice, true).await?;
            receiver
                .await_input(|| receiver.check_input_count(third_body), third_body)
                .await?;
            list::started(&mut lead, &team, &[&third]).await?;
            for unconfirmed in [body, next_body] {
                assert!(lead.check_input_count(unconfirmed)?);
                assert!(!receiver.check_input_count(unconfirmed)?);
            }
            let attempts = std::fs::read_to_string(world.root().join(fixture::STARTUP_ATTEMPTS))?;
            for notice in [original_notice, next_notice, third_notice] {
                assert_eq!(
                    attempts
                        .lines()
                        .filter_map(|line| serde_json::from_str::<String>(line).ok())
                        .filter(|input| input == &notice)
                        .count(),
                    1
                );
            }
            Ok(())
        })
        .await?;
        receiver.stop().await?;
        lead.stop().await
    }
    .await;
    finish_agy_hook_world(world, launcher.is_some(), outcome).await
}

pub(super) async fn await_notice(receiver: &Member, message: &str) -> Result<String> {
    receiver
        .await_input(
            || receiver.has_delivery_notice(NoticeKind::Message, message),
            message,
        )
        .await?;
    receiver
        .inputs()?
        .into_iter()
        .find(|input| fixture::notice::names_item(input, NoticeKind::Message, message))
        .ok_or_else(|| io::Error::other("the original notice is missing").into())
}
