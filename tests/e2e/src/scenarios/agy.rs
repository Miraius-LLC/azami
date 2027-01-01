//! Discover and seat Antigravity windows.

use std::{io, path::Path, time::Duration};

use serde_json::Value;
use tokio::time::Instant;

use crate::{
    Member, Result, World,
    providers::{Provider, agy as fixture},
    scenarios::message::{has_message_input, input_once, list},
    team::{NoticeKind, check_teams, wait_for_message_receipts},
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
        line.contains("no verified shared server connection") && line.contains("reopen agy")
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

    let started = reviewer.provider_event("first-local-turn-busy").await?;
    let conversation = started["conversation_id"]
        .as_str()
        .ok_or("missing first conversation ID")?;
    assert_ne!(started["conversation_id"], peer["conversation_id"]);
    lead.await_seating_target(target).await?;
    observe_busy_message(world, lead, team, id).await?;
    let idle_at = Instant::now();
    reviewer.provider_event("turn-idle").await?;
    receive_message(world, reviewer, conversation, id, waiting).await?;
    let body_elapsed = idle_at.elapsed();
    assert_eq!(seated_member(reviewer, team, target, role).await?, member);
    input_once(waiting, reviewer, &[&neighbor])?;
    confirm_started(lead, team, member, id).await?;
    println!(
        "agy first Message idle to body: {:.3} s, to started: {:.3} s",
        body_elapsed.as_secs_f64(),
        idle_at.elapsed().as_secs_f64()
    );

    let after = "Receive the next Message in the same verified Antigravity window.";
    reviewer.provider_event("turn-busy").await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let id = lead.sends_to(&address, after).await?;
    let neighbor_conversation = peer["conversation_id"]
        .as_str()
        .ok_or("missing neighbor conversation")?;
    let neighbor_entry = format!("neighbor@{neighbor_target}");
    let added = lead
        .invoke(
            &[
                "member",
                "add",
                "--team",
                team,
                "--new-role",
                &neighbor_entry,
            ],
            None,
        )
        .await?;
    let neighbor_member = added["result"]["added"][0]["member_id"]
        .as_str()
        .ok_or("missing neighbor seat")?;
    let separate = "Deliver this Message to the idle neighboring window.";
    let separate_id = lead
        .sends_to(&format!("id={neighbor_member}"), separate)
        .await?;
    receive_message(
        world,
        &neighbor,
        neighbor_conversation,
        &separate_id,
        separate,
    )
    .await?;
    input_once(separate, &neighbor, &[reviewer])?;
    confirm_started(lead, team, neighbor_member, &separate_id).await?;
    observe_busy_message(world, lead, team, &id).await?;
    let idle_at = Instant::now();
    reviewer.provider_event("turn-idle").await?;
    receive_message(world, reviewer, conversation, &id, after).await?;
    let body_elapsed = idle_at.elapsed();
    input_once(after, reviewer, &[&neighbor])?;
    confirm_started(lead, team, member, &id).await?;
    println!(
        "agy later Message idle to body: {:.3} s, to started: {:.3} s",
        body_elapsed.as_secs_f64(),
        idle_at.elapsed().as_secs_f64()
    );
    check_teams(async {
        assert_eq!(seated_member(reviewer, team, target, role).await?, member);
        assert_eq!(
            seated_member(&mut neighbor, team, neighbor_target, "neighbor").await?,
            neighbor_member
        );

        let owner_task = caller_task(lead, team, member).await?;
        let neighbor_task = caller_task(lead, team, neighbor_member).await?;
        let neighbor_body = "The second receiver's daemon tool recorded this Result.";
        let own = fixture::daemon_task_commands(
            world,
            false,
            (Some(neighbor_conversation), Some(neighbor_conversation)),
            team,
            (&neighbor_task, "result", neighbor_body),
        )
        .await?;
        assert_daemon_actor(&own, neighbor_member)?;
        assert_task_history_includes(lead, team, &neighbor_task, neighbor_body).await?;
        lead.invoke(&["task", "close", &neighbor_task, "--team", team], None)
            .await?;
        lead.invoke(&["member", "delete", "--team", team, neighbor_member], None)
            .await?;

        let denied_body = "A daemon with no matching seat must not record this Report.";
        let mut denied = Vec::new();
        for agent in fixture::nested_agents() {
            denied.push((
                agent,
                fixture::daemon_task_commands_through(
                    world,
                    false,
                    (Some(conversation), Some(conversation)),
                    team,
                    (&owner_task, "progress", denied_body),
                    Some(agent),
                )
                .await?,
            ));
        }
        denied.push((
            "unseated second window",
            fixture::daemon_task_commands(
                world,
                false,
                (Some(neighbor_conversation), None),
                team,
                (&owner_task, "progress", denied_body),
            )
            .await?,
        ));

        neighbor
            .provider_event(&format!("resume:{conversation}"))
            .await?;
        denied.push((
            "old selection after callback",
            fixture::daemon_task_commands(
                world,
                false,
                (Some(neighbor_conversation), None),
                team,
                (&owner_task, "progress", denied_body),
            )
            .await?,
        ));
        denied.push((
            "one conversation in two windows",
            fixture::daemon_task_commands(
                world,
                false,
                (Some(conversation), None),
                team,
                (&owner_task, "progress", denied_body),
            )
            .await?,
        ));
        neighbor
            .provider_event(&format!("resume:{neighbor_conversation}"))
            .await?;
        neighbor.stop().await?;
        denied.push((
            "receiver has closed",
            fixture::daemon_task_commands(
                world,
                false,
                (Some(neighbor_conversation), None),
                team,
                (&owner_task, "progress", denied_body),
            )
            .await?,
        ));
        denied.push((
            "no conversation hint",
            fixture::daemon_task_commands(
                world,
                false,
                (None, None),
                team,
                (&owner_task, "progress", denied_body),
            )
            .await?,
        ));
        let mut other_daemon = fixture::start_foreign_daemon(world).await?;
        let wrong_daemon = fixture::daemon_task_commands(
            world,
            true,
            (Some(conversation), None),
            team,
            (&owner_task, "progress", denied_body),
        )
        .await;
        other_daemon.kill().await?;
        denied.push((
            "same conversation but different daemon generation",
            wrong_daemon?,
        ));
        for (name, replies) in denied {
            for command in ["list", "write"] {
                assert_ne!(replies[command]["status"], 0, "{name} {command}: {replies}");
                let diagnostic: Value = serde_json::from_str(
                    replies[command]["stderr"]
                        .as_str()
                        .ok_or("missing daemon diagnostic")?,
                )?;
                if name != "unseated second window" {
                    assert_eq!(
                        diagnostic["diagnostic"]["reason"], "member_pane_context_missing",
                        "{name}: {diagnostic}"
                    );
                }
            }
        }

        let owner_body = "The remaining receiver's daemon tool recorded its Result.";
        let subagent = uuid::Uuid::new_v4().to_string();
        let single = fixture::daemon_task_commands(
            world,
            false,
            (Some(&subagent), Some(conversation)),
            team,
            (&owner_task, "result", owner_body),
        )
        .await?;
        assert_daemon_actor(&single, member)?;
        let history = assert_task_history_includes(lead, team, &owner_task, owner_body).await?;
        assert!(!history.contains(denied_body), "{history}");
        Ok(())
    })
    .await?;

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

async fn caller_task(lead: &mut Member, team: &str, assignee: &str) -> Result<String> {
    let assigned = lead
        .invoke(
            &[
                "task",
                "create",
                "--team",
                team,
                &format!("id={assignee}"),
                "--summary",
                "Check the reported caller.",
            ],
            None,
        )
        .await?;
    assigned["result"]["task_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "missing caller Task".into())
}

fn assert_daemon_actor(replies: &Value, member: &str) -> Result<()> {
    for command in ["list", "write"] {
        assert_eq!(replies[command]["status"], 0, "{command}: {replies}");
    }
    let listed: Value = serde_json::from_str(
        replies["list"]["stdout"]
            .as_str()
            .ok_or("missing Task list")?,
    )?;
    assert_eq!(
        listed["result"]["contexts"][0]["actor"]["member_id"], member,
        "{listed}"
    );
    let written: Value = serde_json::from_str(
        replies["write"]["stdout"]
            .as_str()
            .ok_or("missing Report")?,
    )?;
    assert!(written["result"]["report_id"].is_string(), "{written}");
    Ok(())
}

async fn assert_task_history_includes(
    lead: &mut Member,
    team: &str,
    task: &str,
    body: &str,
) -> Result<String> {
    let history = lead
        .invoke(&["task", "read", task, "--team", team, "--history"], None)
        .await?
        .to_string();
    assert!(history.contains(body), "{history}");
    Ok(history)
}

pub(crate) async fn observe_busy_message(
    world: &World,
    lead: &mut Member,
    team: &str,
    id: &str,
) -> Result<()> {
    let busy_until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < busy_until {
        let row = list::sent_message(lead, team, id).await?;
        assert_eq!(row["delivery_stage"], "waiting", "{row}");
        assert!(
            row["reason"].is_null() || row["reason"] == "awaiting_first_turn",
            "busy Antigravity was treated as a failed delivery: {row}"
        );
        assert_no_notice_for(world, id)?;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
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

pub(crate) async fn confirm_started(
    lead: &mut Member,
    team: &str,
    member: &str,
    id: &str,
) -> Result<()> {
    let mut deadline = Instant::now() + Duration::from_secs(8);
    wait_for_message_receipts(lead, team, &[id], &mut deadline, true, |row| {
        assert_eq!(row["recipient_team_id"], team, "{row}");
        assert_eq!(row["recipient_member_id"], member, "{row}");
        Ok(())
    })
    .await
}

pub(crate) fn assert_no_notice_for(world: &World, message: &str) -> Result<()> {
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
    let pid = closing.provider_pid()?;
    let process = format!(" ({pid})");
    let row = published_window(world, lead, |row| {
        row["label"]
            .as_str()
            .is_some_and(|label| label.ends_with(&process))
    })
    .await?;
    let target = row["target_id"]
        .as_str()
        .ok_or("missing closing agy target ID")?;
    let cache = world.root().join("runtime/azami-hooks/receipt.sock.agy");
    let prefix = format!("{pid}-");
    let callback = std::fs::read_dir(cache)?
        .filter_map(std::result::Result::ok)
        .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .ok_or("missing closing window's title callback record")?
        .path();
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
    assert!(!callback.try_exists()?, "closed window's callback remains");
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
        // A terminal opened by an Antigravity tool leaves that tool's variable
        // in every agent started there.
        let inherited = uuid::Uuid::new_v4().to_string();
        let environment = [(fixture::CONVERSATION_ENV, inherited.as_str())];
        let mut lead = coordinator
            .start_with(
                &world,
                "agy-seat-coordinator",
                match case {
                    SeatCase::Resumed => &environment,
                    SeatCase::Fresh | SeatCase::Embedded => &[],
                },
            )
            .await?;
        if !matches!(case, SeatCase::Embedded) {
            enable_auto_start(&world)?;
        }
        let mut reviewer = match case {
            SeatCase::Resumed => resume_ordinary(&world).await?,
            SeatCase::Fresh => start_first_ordinary(&mut world, "agy-seat-reviewer", None).await?,
            SeatCase::Embedded => start_ordinary(&world, "agy-seat-reviewer", None).await?,
        };
        let row = published_process(&world, &mut lead, &reviewer).await?;
        let target = row["target_id"].as_str().ok_or("missing agy target ID")?;
        let team = starts_team(&mut lead, "agy-seat").await?;
        let entry = format!("reviewer@{target}");
        let args = ["member", "add", "--team", &team, "--new-role", &entry];
        if matches!(case, SeatCase::Embedded) {
            assert_eq!(row["seating"]["status"], "shared_server_disconnected");
            let refusal = lead.invoke_failure(&args, None).await?;
            assert_eq!(refusal["code"], "target_session_ineligible");
            assert_embedded_guidance(refusal["message"].as_str().unwrap_or_default())?;
            seat_after_refusal(&world, &mut lead, &reviewer, &team, None).await?;
        } else if matches!(case, SeatCase::Fresh) {
            let neighbor = start_ordinary(&world, "agy-neighbor", None).await?;
            let neighbor_row = published_process(&world, &mut lead, &neighbor).await?;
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
            let body = "Deliver from an agent that inherited another conversation's variable.";
            seat_and_deliver(&mut lead, &mut reviewer, &[], &team, target, body).await?;
        }
        reviewer.stop().await?;
        lead.stop().await
    }
    .await;
    outcome.and(world.finish().await)
}

async fn published_process(
    world: &World,
    coordinator: &mut Member,
    window: &Member,
) -> Result<Value> {
    let process = format!(" ({})", window.provider_pid()?);
    published_window(world, coordinator, |row| {
        row["label"]
            .as_str()
            .is_some_and(|label| label.ends_with(&process))
    })
    .await
}

/// Check that refusing an embedded window leaves the Team able to seat an
/// ordinary one and deliver to it.
pub async fn seat_after_refusal<'a>(
    world: &World,
    lead: &mut Member,
    refused: &Member,
    team: &str,
    host: Option<(&str, &'a TerminalLauncher<'a>)>,
) -> Result<()> {
    assert_only_coordinator(lead, team).await?;
    assert_no_send(world)?;
    enable_auto_start(world)?;
    let (label, launcher) = host.unzip();
    let mut ordinary = start_ordinary(world, "agy-seat-ordinary", launcher).await?;
    ordinary.provider_event("first-local-turn").await?;
    let row = match label {
        // The host lists the pane before Azami publishes the window's own address.
        Some(label) => {
            published_window(world, lead, |row| {
                row["label"] == label && row["eligible"] == true
            })
            .await?
        }
        None => published_process(world, lead, &ordinary).await?,
    };
    let target = row["target_id"]
        .as_str()
        .ok_or("missing ordinary agy target ID")?;
    let body = "Deliver to an ordinary window after refusing an embedded one.";
    let checked = seat_and_deliver(lead, &mut ordinary, &[refused], team, target, body).await;
    checked.and(ordinary.stop().await)
}

/// Seat one window as the reviewer and deliver one Message to it alone.
async fn seat_and_deliver(
    lead: &mut Member,
    window: &mut Member,
    other_windows: &[&Member],
    team: &str,
    target: &str,
    body: &str,
) -> Result<()> {
    lead.await_seating_target(target).await?;
    let entry = format!("reviewer@{target}");
    let args = ["member", "add", "--team", team, "--new-role", &entry];
    let result = lead.invoke(&args, None).await?;
    check_teams(async {
        let member = seated_member(window, team, target, "reviewer").await?;
        assert_eq!(
            result["result"]["added"][0]["member_id"], member,
            "{result}"
        );
        lead.sends_to(&format!("id={member}"), body).await?;
        window
            .await_input(|| has_message_input(window, body), body)
            .await?;
        input_once(body, window, other_windows)
    })
    .await
}

pub async fn preserve_seats_across_daemon_hook(
    binary: &Path,
    peer: &Path,
    coordinator: &Provider,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let outcome = async {
        world.start_worker().await?;
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-hook-coordinator").await?;
        let first_session = uuid::Uuid::new_v4().to_string();
        let second_session = uuid::Uuid::new_v4().to_string();
        let mut first = fixture::start_daemon_owner(&world, &first_session).await?;
        enable_auto_start(&world)?;
        let mut second = fixture::start_ordinary(
            &world,
            "agy-hook-second",
            None,
            Some(&second_session),
            false,
        )
        .await?;
        let first_pid = first.provider_pid()?;
        let second_pid = second.provider_pid()?;
        assert_ne!(first_pid, second_pid);
        let first_row = published_window(&world, &mut lead, |row| {
            row["label"]
                .as_str()
                .unwrap_or_default()
                .ends_with(&format!(" ({first_pid})"))
        })
        .await?;
        let second_row = published_window(&world, &mut lead, |row| {
            row["label"]
                .as_str()
                .unwrap_or_default()
                .ends_with(&format!(" ({second_pid})"))
        })
        .await?;
        let first_target = first_row["target_id"]
            .as_str()
            .ok_or("missing first target")?;
        let second_target = second_row["target_id"]
            .as_str()
            .ok_or("missing second target")?;
        assert_ne!(first_target, second_target);
        let team = starts_team(&mut lead, "agy-hook-ancestry").await?;
        for (role, target) in [("reviewer", first_target), ("observer", second_target)] {
            lead.await_seating_target(target).await?;
            let entry = format!("{role}@{target}");
            lead.invoke(
                &["member", "add", "--team", &team, "--new-role", &entry],
                None,
            )
            .await?;
        }
        let first_member = seated_member(&mut first, &team, first_target, "reviewer").await?;
        let second_member = seated_member(&mut second, &team, second_target, "observer").await?;
        second.provider_event("lose-conversation-status").await?;
        let observation =
            crate::trace::Signal::begin("shared daemon emits the second window's hook");
        let hook = fixture::emit_daemon_hook(&world, &second_session).await?;
        assert_eq!(hook["owner_pid"], first_pid);
        assert_ne!(hook["daemon_pid"], first_pid);
        assert_ne!(hook["daemon_pid"], second_pid);
        assert_eq!(hook["conversation_id"], second_session);
        observation.seen("hook ran under a daemon owned by the first window");
        check_teams(async {
            assert_eq!(
                seated_member(&mut first, &team, first_target, "reviewer").await?,
                first_member
            );
            let shown = lead.invoke(&["team", "show", &team], None).await?;
            let team_state = &shown["result"]["contexts"][0]["result"];
            assert_eq!(team_state["ended"], false, "{shown}");
            assert_eq!(team_state["seated_roles"], 3, "{shown}");
            lead.await_team_targets(&team, |targets| {
                targets.iter().any(|row| {
                    row["target_id"] == second_target
                        && row["seating"]["status"] == "identity_pending"
                        && row["eligible"] == false
                        && row["seating"]["guidance"]
                            .as_str()
                            .is_some_and(|text| !text.is_empty())
                })
            })
            .await?;
            let message = lead
                .sends_to(
                    &format!("id={second_member}"),
                    "Wait for the window's own conversation evidence.",
                )
                .await?;
            let row = super::message::list::sent_message(&mut lead, &team, &message).await?;
            assert_eq!(row["delivery_stage"], "waiting");
            assert_no_send(&world)?;
            crate::trace::Signal::begin("unverified shared receiver remains waiting")
                .seen("first seat intact, second Message stored with zero startup senders");
            Ok(())
        })
        .await?;
        second.stop().await?;
        first.stop().await?;
        lead.stop().await
    }
    .await;
    outcome.and(world.finish().await)
}
