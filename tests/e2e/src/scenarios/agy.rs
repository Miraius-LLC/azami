//! Discover and seat Antigravity windows.

use std::{io, path::Path, time::Duration};

use serde_json::Value;
use tokio::time::Instant;

use crate::{
    Member, Result, World,
    providers::{Provider, agy as fixture},
    scenarios::message::{has_message_input, input_once, list},
    team::{NoticeKind, wait_for_message_receipts},
    world::{TerminalLauncher, formation::starts_team},
};

pub fn coordinator<'a>(providers: &[&'a Provider]) -> Result<&'a Provider> {
    match providers {
        [lead, member]
            if lead.terminal_agent() != fixture::PROVIDER.terminal_agent()
                && member.terminal_agent() == fixture::PROVIDER.terminal_agent() =>
        {
            Ok(lead)
        }
        _ => Err(io::Error::other(
            "Select a separate coordinator and an offline Antigravity Member",
        )
        .into()),
    }
}

pub async fn start_ordinary<'a>(
    world: &World,
    name: &str,
    launcher: Option<&'a TerminalLauncher<'a>>,
) -> Result<Member> {
    fixture::start_ordinary(world, name, launcher, None, false).await
}

pub async fn start_first_ordinary<'a>(
    world: &mut World,
    name: &str,
    launcher: Option<&'a TerminalLauncher<'a>>,
) -> Result<Member> {
    world.stop_shared_agent_server().await?;
    fixture::start_ordinary(world, name, launcher, None, true).await
}

pub async fn published_window(
    world: &World,
    coordinator: &mut Member,
    matches_window: impl Fn(&Value) -> bool,
) -> Result<Value> {
    coordinator
        .await_inventory(world.deadline.at(), None, |rows| {
            rows.iter()
                .find(|row| {
                    row["freshness"] == "current"
                        && matches_window(row)
                        && row["target_id"].as_str().is_some_and(|id| !id.is_empty())
                })
                .cloned()
        })
        .await
        .map_err(|error| io::Error::other(format!("agy missing from pane list: {error}")).into())
}

pub async fn seated_member(
    window: &mut Member,
    team: &str,
    target: &str,
    role: &str,
) -> Result<String> {
    let shown = window
        .invoke(&["member", "show", "--team", team], None)
        .await?;
    let contexts = shown["result"]["contexts"]
        .as_array()
        .ok_or("no Member context")?;
    let [context] = contexts.as_slice() else {
        return Err(io::Error::other(format!("expected one Member context: {shown}")).into());
    };
    let member = context["actor"]["member_id"]
        .as_str()
        .filter(|id| {
            context["actor"]["team_id"] == team
                && context["result"]["member_overview"]["members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|row| {
                        row["member_id"] == *id
                            && row["role_id"] == role
                            && row["seat"]["pane_id"] == target
                    })
        })
        .ok_or_else(|| io::Error::other(format!("agy has no current {role} seat: {shown}")))?;
    Ok(member.to_owned())
}

pub fn enable_auto_start(world: &World) -> Result<()> {
    Ok(fixture::enable_auto_start(world)?)
}

pub fn assert_no_send(world: &World) -> Result<()> {
    Ok(fixture::assert_no_send(world)?)
}

pub fn assert_embedded_guidance(text: &str) -> Result<()> {
    if text.lines().any(|line| {
        let line = line.to_ascii_lowercase();
        line.contains("embedded") && line.contains("shared") && line.contains("open")
    }) {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "expected one line explaining the embedded window and how to reopen it with the shared server: {text}"
    ))
    .into())
}

pub async fn assert_only_coordinator(lead: &mut Member, team: &str) -> Result<()> {
    let shown = lead.invoke(&["team", "show", team], None).await?;
    if shown["result"]["contexts"][0]["result"]["seated_roles"] != 1 {
        return Err(
            io::Error::other(format!("embedded window changed Team seating: {shown}")).into(),
        );
    }
    Ok(())
}

pub struct FreshSeat<'a> {
    pub team: &'a str,
    pub target: &'a str,
    pub role: &'a str,
    pub neighbor_target: &'a str,
}

/// Exercise the seat before and after the first local turn through either entry point.
pub async fn first_turn_delivery(
    world: &World,
    lead: &mut Member,
    reviewer: &mut Member,
    mut neighbor: Member,
    seat: FreshSeat<'_>,
) -> Result<()> {
    let FreshSeat {
        team,
        target,
        role,
        neighbor_target,
    } = seat;
    assert_ne!(target, neighbor_target);
    let before = reviewer.provider_event("window-status").await?;
    assert!(before["conversation_id"].is_null(), "{before}");
    assert_eq!(before["attached"], true, "{before}");
    let status = lead
        .invoke(&["member", "show", "--team", team, role], None)
        .await?;
    let member = status["result"]["contexts"][0]["result"]["member_overview"]["members"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["role_id"] == role && row["seat"]["pane_id"] == target)
        .and_then(|row| row["member_id"].as_str())
        .ok_or_else(|| io::Error::other(format!("missing the selected window seat: {status}")))?;
    let address = format!("id={member}");
    let waiting = "Wait until the selected Antigravity window starts a conversation.";
    let receipt = lead
        .invoke(&["message", "write", "member", &address], Some(waiting))
        .await?;
    assert_eq!(receipt["result"]["delivery_stage"], "waiting", "{receipt}");
    assert_eq!(
        receipt["result"]["notice_state"], "awaiting_first_turn",
        "{receipt}"
    );
    let id = receipt["result"]["message_id"]
        .as_str()
        .ok_or("missing waiting Message ID")?;
    assert_no_send(world)?;

    let before = neighbor.provider_event("window-status").await?;
    assert!(before["conversation_id"].is_null(), "{before}");
    let peer = neighbor.provider_event("first-local-turn").await?;
    lead.await_seating_target(neighbor_target).await?;
    assert_no_send(world)?;
    let still_waiting = reviewer.provider_event("window-status").await?;
    assert!(
        still_waiting["conversation_id"].is_null(),
        "{still_waiting}"
    );
    assert!(!has_message_input(reviewer, waiting)?);

    let started = reviewer.provider_event("first-local-turn").await?;
    let conversation = started["conversation_id"]
        .as_str()
        .ok_or("missing first conversation ID")?;
    assert_ne!(started["conversation_id"], peer["conversation_id"]);
    receive_message(world, reviewer, conversation, id, waiting).await?;
    assert_eq!(seated_member(reviewer, team, target, role).await?, member);
    input_once(waiting, reviewer, &[&neighbor])?;
    confirm_started(lead, team, member, id).await?;
    reviewer.provider_event("turn-idle").await?;

    let after = "Receive the next Message in the same verified Antigravity window.";
    let id = lead.sends_to(&address, after).await?;
    receive_message(world, reviewer, conversation, &id, after).await?;
    input_once(after, reviewer, &[&neighbor])?;
    confirm_started(lead, team, member, &id).await?;
    neighbor.stop().await?;

    let other = peer["conversation_id"]
        .as_str()
        .ok_or("missing neighbor conversation")?;
    let resumed = reviewer.provider_event(&format!("resume:{other}")).await?;
    assert_eq!(resumed["conversation_id"], other, "{resumed}");
    reviewer
        .invoke_failure(&["member", "show", "--team", team], None)
        .await?;
    let old_seat = "Keep this Message assigned to the original conversation.";
    let id = lead.sends_to(&address, old_seat).await?;
    assert_eq!(
        list::sent_message(lead, team, &id).await?["delivery_stage"],
        "waiting"
    );
    assert!(!has_message_input(reviewer, old_seat)?);
    assert_no_notice_for(world, &id)
}

async fn receive_message(
    world: &World,
    receiver: &Member,
    conversation: &str,
    message: &str,
    body: &str,
) -> Result<()> {
    receiver
        .await_input(
            || receiver.has_delivery_notice(NoticeKind::Message, message),
            message,
        )
        .await?;
    let notice = receiver
        .inputs()?
        .into_iter()
        .find(|input| fixture::notice::names_item(input, NoticeKind::Message, message))
        .ok_or("missing notice in the selected window")?;
    fixture::invoke_notice_hook(world, conversation, &notice, true).await?;
    receiver
        .await_input(|| has_message_input(receiver, body), body)
        .await
}

async fn confirm_started(lead: &mut Member, team: &str, member: &str, id: &str) -> Result<()> {
    let mut deadline = Instant::now() + Duration::from_secs(8);
    wait_for_message_receipts(lead, team, &[id], &mut deadline, true, |row| {
        assert_eq!(row["recipient_team_id"], team, "{row}");
        assert_eq!(row["recipient_member_id"], member, "{row}");
        Ok(())
    })
    .await
}

fn assert_no_notice_for(world: &World, message: &str) -> Result<()> {
    let attempts = match std::fs::read_to_string(world.root().join(fixture::STARTUP_ATTEMPTS)) {
        Ok(attempts) => attempts,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for line in attempts.lines() {
        let notice: String = serde_json::from_str(line)?;
        assert!(
            !fixture::notice::names_item(&notice, NoticeKind::Message, message),
            "sender invoked for waiting Message {message}"
        );
    }
    Ok(())
}

async fn closed_before_first_turn(world: &World, lead: &mut Member, team: &str) -> Result<()> {
    let closing = start_ordinary(world, "agy-closing", None).await?;
    let process = format!(" ({})", closing.provider_pid()?);
    let row = published_window(world, lead, |row| {
        row["label"]
            .as_str()
            .is_some_and(|label| label.ends_with(&process))
    })
    .await?;
    let target = row["target_id"]
        .as_str()
        .ok_or("missing closing agy target ID")?;
    lead.await_seating_target(target).await?;
    let selection = format!("closing@{target}");
    let added = lead
        .invoke(
            &["member", "add", "--team", team, "--new-role", &selection],
            None,
        )
        .await?;
    let member = added["result"]["added"][0]["member_id"]
        .as_str()
        .ok_or("missing closing Member ID")?;
    let body = "Keep this Message with the closed window's seat.";
    let message = lead.sends_to(&format!("id={member}"), body).await?;
    assert_no_notice_for(world, &message)?;
    closing.stop().await?;
    let mut replacement = start_ordinary(world, "agy-replacement", None).await?;
    replacement.provider_event("first-local-turn").await?;
    let process = format!(" ({})", replacement.provider_pid()?);
    let row = published_window(world, lead, |row| {
        row["label"]
            .as_str()
            .is_some_and(|label| label.ends_with(&process))
    })
    .await?;
    let successor = row["target_id"]
        .as_str()
        .ok_or("missing replacement agy target ID")?;
    assert_ne!(successor, target);
    lead.await_seating_target(successor).await?;
    lead.await_team_targets(team, |rows| {
        rows.iter()
            .all(|row| row["target_id"] != target || row["eligible"] == false)
    })
    .await?;
    replacement
        .invoke_failure(&["member", "show", "--team", team], None)
        .await?;
    assert!(!has_message_input(&replacement, body)?);
    assert_no_notice_for(world, &message)?;
    replacement.stop().await
}

#[derive(Clone, Copy)]
pub enum SeatCase {
    Fresh,
    Resumed,
    Embedded,
}

async fn resume_ordinary(world: &World) -> Result<Member> {
    let mut original = start_ordinary(world, "agy-seat-original", None).await?;
    let original_pid = original.provider_pid()?;
    let started = original.provider_event("first-local-turn").await?;
    let conversation = started["conversation_id"]
        .as_str()
        .ok_or("the first local turn did not select a conversation")?;
    original.stop().await?;
    let mut resumed =
        fixture::start_ordinary(world, "agy-seat-reviewer", None, Some(conversation), false)
            .await?;
    assert_ne!(original_pid, resumed.provider_pid()?);
    let selection = resumed.provider_event("window-status").await?;
    assert_eq!(selection["conversation_id"], conversation, "{selection}");
    assert_eq!(selection["attached"], true, "{selection}");
    Ok(resumed)
}

pub async fn seat_via_cli(
    binary: &Path,
    peer: &Path,
    coordinator: &Provider,
    case: SeatCase,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let outcome = async {
        world.start_worker().await?;
        let mut lead = coordinator.start(&world, "agy-seat-coordinator").await?;
        if !matches!(case, SeatCase::Embedded) {
            enable_auto_start(&world)?;
        }
        let mut reviewer = match case {
            SeatCase::Resumed => resume_ordinary(&world).await?,
            SeatCase::Fresh => start_first_ordinary(&mut world, "agy-seat-reviewer", None).await?,
            SeatCase::Embedded => start_ordinary(&world, "agy-seat-reviewer", None).await?,
        };
        let process = format!(" ({})", reviewer.provider_pid()?);
        let row = published_window(&world, &mut lead, |row| {
            row["label"]
                .as_str()
                .is_some_and(|label| label.ends_with(&process))
        })
        .await?;
        let target = row["target_id"].as_str().ok_or("missing agy target ID")?;
        let team = starts_team(&mut lead, "agy-seat").await?;
        let entry = format!("reviewer@{target}");
        let args = ["member", "add", "--team", &team, "--new-role", &entry];
        if matches!(case, SeatCase::Embedded) {
            assert_ne!(row["seating"]["status"], "ready", "{row}");
            let refusal = lead.invoke_failure(&args, None).await?;
            assert_only_coordinator(&mut lead, &team).await?;
            assert_embedded_guidance(refusal["message"].as_str().unwrap_or_default())?;
        } else if matches!(case, SeatCase::Fresh) {
            let neighbor = start_ordinary(&world, "agy-neighbor", None).await?;
            let process = format!(" ({})", neighbor.provider_pid()?);
            let neighbor_row = published_window(&world, &mut lead, |row| {
                row["label"]
                    .as_str()
                    .is_some_and(|label| label.ends_with(&process))
            })
            .await?;
            let neighbor_target = neighbor_row["target_id"]
                .as_str()
                .ok_or("missing neighboring agy target ID")?;
            lead.await_seating_target(target).await?;
            lead.invoke(&args, None).await?;
            first_turn_delivery(
                &world,
                &mut lead,
                &mut reviewer,
                neighbor,
                FreshSeat {
                    team: &team,
                    target,
                    role: "reviewer",
                    neighbor_target,
                },
            )
            .await?;
            closed_before_first_turn(&world, &mut lead, &team).await?;
        } else {
            lead.await_seating_target(target).await?;
            let result = lead.invoke(&args, None).await?;
            let member = seated_member(&mut reviewer, &team, target, "reviewer").await?;
            assert_eq!(
                result["result"]["added"][0]["member_id"], member,
                "{result}"
            );
        }
        reviewer.stop().await?;
        lead.stop().await
    }
    .await;
    let no_send = match case {
        SeatCase::Embedded => assert_no_send(&world),
        SeatCase::Fresh | SeatCase::Resumed => Ok(()),
    };
    no_send.and(outcome).and(world.finish().await)
}
