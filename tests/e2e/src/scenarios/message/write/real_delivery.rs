//! Exercise real turn and compaction boundaries with the sender's public receipts.

use std::{io, time::Duration};

use tokio::time::{Instant, sleep_until};

use crate::{
    Member, Result, World,
    team::{TaskReceipt, task_delivery_status, wait_for_task_receipt},
    trace::Signal,
};

use super::{
    Destination, Envelope, Message, Seat, await_message_input, input_once, list, message_payload,
    send,
};
use crate::scenarios::message::{check_team, only_message, rows, seat_team};
use crate::team::TeamCheck;

#[derive(Clone, Copy)]
pub enum Event {
    Busy,
    Compact,
}

/// Run within the existing Message write scene, with terminal-specific proof of compaction.
pub async fn run(
    world: &World,
    event: Event,
    await_compaction: impl AsyncFnOnce() -> Result<()>,
) -> Result<()> {
    let providers = crate::providers::available(world.agents())?;
    let [lead, member] = providers.as_slice() else {
        return Err(io::Error::other("Runner did not assign the Message seats").into());
    };
    let mut lead = lead.start(world, "lead").await?;
    let mut recipient = member.start(world, "reviewer").await?;
    let mut witness = member.start(world, "author").await?;
    let seats = seat_team(world, &mut lead, &mut recipient, &mut witness).await?;
    let source = Seat {
        team: &seats.team,
        member: &seats.lead_id,
    };
    let envelopes = ["T2 first Message.", "T2 second Message."].map(|body| Envelope {
        team: source.team,
        sender: source.member,
        recipient: &seats.reviewer_id,
        body,
    });
    let destination = Destination::Member(&seats.reviewer_id);
    let compact = matches!(event, Event::Compact);
    let busy = "Continue working on this long test turn.";
    let (prompt, marker) = match (event, recipient.provider()) {
        (Event::Busy, _) => (busy, busy),
        (Event::Compact, Some("codex")) => ("/compact", crate::providers::CODEX_COMPACT_PROMPT),
        (Event::Compact, _) => ("/compact", "summary of the conversation"),
    };
    let active = Signal::begin(if compact {
        "real compaction"
    } else {
        "real busy turn"
    });
    let hold = recipient.hold_model_response(prompt, marker).await?;
    active.seen("recipient model request is held");
    let mut work = Vec::new();
    let issued: Result<_> = async {
        let first = send(&mut lead, &envelopes[0], destination).await?;
        let second = if compact {
            work.push(
                issue(
                    &mut lead,
                    source.team,
                    &seats.reviewer_id,
                    "T2 Task during compaction.",
                )
                .await?,
            );
            None
        } else {
            Some(send(&mut lead, &envelopes[1], destination).await?)
        };
        let observed_at = Instant::now() + super::RECONCILIATION_OBSERVATION;
        let mut waiting = observe(&mut lead, source.team, &first, second.as_ref()).await?;
        // Keep the real request active beyond the previous false-unknown boundary.
        sleep_until(observed_at).await;
        waiting |= observe(&mut lead, source.team, &first, second.as_ref()).await?;
        show(&mut lead, source.team, "held").await?;
        for (id, _) in &work {
            let row = task_delivery_status(&mut lead, source.team, id).await?;
            println!("T2 Task while held {row}");
        }
        Ok((first, second, waiting))
    }
    .await;
    hold.release.notify_one();
    let (first, second, waiting) = issued?;
    let second = if let Some(second) = second {
        recipient.await_turn_after(busy).await?;
        second
    } else {
        await_compaction().await?;
        let second = send(&mut lead, &envelopes[1], destination).await?;
        work.push(
            issue(
                &mut lead,
                source.team,
                &seats.reviewer_id,
                "T2 Task after compaction.",
            )
            .await?,
        );
        second
    };
    for envelope in &envelopes {
        await_message_input(&recipient, envelope.body).await?;
    }
    list::started(&mut lead, source.team, &[&first.id, &second.id]).await?;
    let after = show(&mut lead, source.team, "released").await?;
    assert!(after.contains("Started reading"), "{after}");
    for (id, body) in &work {
        recipient.await_task_input(id, body).await?;
        wait_for_task_receipt(
            &mut lead,
            source.team,
            id,
            &mut (Instant::now() + Duration::from_secs(8)),
            TaskReceipt::STARTED,
        )
        .await?;
    }
    check_team(
        &source,
        &mut lead,
        (&seats.reviewer_id, &mut recipient),
        (&seats.author_id, &mut witness),
        TeamCheck::new(source.team),
    )
    .await?;
    for envelope in &envelopes {
        input_once(envelope.body, &recipient, &[&lead, &witness])?;
        assert!(
            !lead.check_input_count(envelope.body)?,
            "unexpected notice about {}",
            envelope.body
        );
    }
    for (id, body) in &work {
        assert!(crate::providers::has_task_input(&recipient, id, body)?);
        assert!(!crate::providers::has_task_input(&witness, id, body)?);
    }
    let inputs = recipient.inputs()?;
    assert!(
        inputs
            .iter()
            .filter_map(
                |input| message_payload(crate::providers::input_body(&recipient, input))
                    .map(|(body, _)| body)
            )
            .filter(|body| envelopes.iter().any(|envelope| envelope.body == *body))
            .eq(envelopes.iter().map(|envelope| envelope.body)),
        "Messages were not applied in send order",
    );
    Signal::begin("T2 delivery").seen("each Message once, in send order; no unknown outcome");
    if recipient.provider() == Some("codex") && compact && !waiting {
        return Err(io::Error::other(
            "No held Codex Message showed waiting before its started receipt",
        )
        .into());
    }
    if waiting {
        Signal::begin("T2 delivery status").seen("waiting then started");
    }
    Ok(())
}

/// Keep the seated conversation usable after its dedicated App Server spawns a child.
pub async fn child_thread(
    world: &World,
    focus_parent: impl AsyncFnOnce() -> Result<()>,
) -> Result<()> {
    use crate::providers::{CHILD_WORK, CODEX_CHILD_PROMPT, WAIT_CHILD, WAIT_CHILD_PROMPT};
    use serde_json::Value;

    let providers = crate::providers::available(world.agents())?;
    let [lead, member] = providers.as_slice() else {
        return Err(io::Error::other("The child-thread scene needs two real agents").into());
    };
    let mut lead = lead.start(world, "child-coordinator").await?;
    let mut recipient = member.start(world, "child-root").await?;
    if recipient.provider() != Some("codex") {
        return Err(io::Error::other("Select Codex as the second agent").into());
    }
    let mut witness = member.start(world, "child-witness").await?;
    let seats = seat_team(world, &mut lead, &mut recipient, &mut witness).await?;
    let hold = recipient
        .hold_model_response(CODEX_CHILD_PROMPT, CHILD_WORK)
        .await?;
    recipient.await_turn_after(CODEX_CHILD_PROMPT).await?;

    let root = recipient
        .real_inputs()?
        .into_iter()
        .find(|input| input.text == CODEX_CHILD_PROMPT)
        .ok_or_else(|| {
            io::Error::other("The parent Codex conversation did not receive the prompt")
        })?
        .conversation;
    let busy = child_round_trip(
        &seats,
        (&mut lead, &mut recipient, &witness),
        &root,
        (
            "Message to the Codex parent while its child works.",
            "Task for the parent while its child works.",
            "Result while the Codex child works.",
        ),
    )
    .await;
    hold.release.notify_one();
    busy?;
    println!("One started Message and one Result while the real Codex child was working");
    let wait = recipient
        .hold_model_response(WAIT_CHILD_PROMPT, WAIT_CHILD_PROMPT)
        .await?;
    wait.release.notify_one();
    recipient.await_turn_after(WAIT_CHILD_PROMPT).await?;
    let rollout = std::fs::read_to_string(&root)?;
    let completed_children = crate::real::completed_lines(&rollout)
        .collect::<io::Result<Vec<_>>>()?
        .iter()
        .map(|entry| &entry["payload"])
        .filter(|item| item["type"] == "function_call_output" && item["call_id"] == WAIT_CHILD)
        .filter_map(|item| serde_json::from_str::<Value>(item["output"].as_str()?).ok())
        .filter_map(|reply| reply["status"].as_object().cloned())
        .flat_map(|status| status.into_values())
        .filter(|status| status.get("completed").is_some())
        .count();
    assert_eq!(completed_children, 1, "one actual Codex child must finish");

    child_round_trip(
        &seats,
        (&mut lead, &mut recipient, &witness),
        &root,
        (
            "Message to the Codex parent after its child finished.",
            "Task for the parent after its child finished.",
            "Result after the Codex child finished.",
        ),
    )
    .await?;
    println!("One started Message and one Result after the real Codex child completed");
    let side = recipient
        .hold_model_response(
            "/side Fixture side-chat prompt.",
            "Fixture side-chat prompt.",
        )
        .await?;
    side.release.notify_one();
    focus_parent().await?;
    child_round_trip(
        &seats,
        (&mut lead, &mut recipient, &witness),
        &root,
        (
            "Message to the Codex parent with a side chat open.",
            "Task for the parent with a side chat open.",
            "Result with a side chat open.",
        ),
    )
    .await?;
    println!("One started Message and one Result while the Codex side chat remained open");
    check_team(
        &Seat {
            team: &seats.team,
            member: &seats.lead_id,
        },
        &mut lead,
        (&seats.reviewer_id, &mut recipient),
        (&seats.author_id, &mut witness),
        TeamCheck::new(&seats.team),
    )
    .await
}

async fn child_round_trip(
    seats: &crate::scenarios::message::Seating,
    (lead, recipient, witness): (&mut Member, &mut Member, &Member),
    root: &std::path::Path,
    (message_body, summary, result_body): (&'static str, &'static str, &'static str),
) -> Result<()> {
    let envelope = Envelope {
        team: &seats.team,
        sender: &seats.lead_id,
        recipient: &seats.reviewer_id,
        body: message_body,
    };
    let message = send(lead, &envelope, Destination::Member(envelope.recipient)).await?;
    await_message_input(recipient, envelope.body).await?;
    input_once(envelope.body, recipient, &[lead, witness])?;
    assert!(recipient.real_inputs()?.iter().any(|input| {
        input.conversation == root
            && message_payload(crate::providers::input_body(recipient, &input.text))
                .is_some_and(|(body, _)| body == envelope.body)
    }));
    list::started(lead, &seats.team, &[&message.id]).await?;

    let (task, summary) = issue(lead, &seats.team, &seats.reviewer_id, summary).await?;
    crate::team::await_task_delivery(lead, recipient, &seats.team, &task, summary).await?;
    recipient
        .invoke(&["member", "show", "--team", &seats.team], None)
        .await?;
    let body = result_body;
    let report = crate::scenarios::task::write::report(recipient, &task, "result", body).await?;
    let history = lead
        .invoke(
            &["task", "read", &task, "--team", &seats.team, "--history"],
            None,
        )
        .await?;
    let reports = super::super::rows(&history, "/result/reports")?;
    assert_eq!(
        reports.iter().filter(|row| row["kind"] == "result").count(),
        1
    );
    assert!(
        reports
            .iter()
            .any(|row| row["report_id"] == report && row["body"] == body)
    );

    Ok(())
}

async fn issue(
    sender: &mut Member,
    team: &str,
    member: &str,
    body: &'static str,
) -> Result<(String, &'static str)> {
    let output = sender
        .invoke(
            &[
                "task",
                "create",
                &format!("id={member}"),
                "--summary",
                body,
                "--team",
                team,
            ],
            None,
        )
        .await?;
    Ok((super::required_string(&output["result"], "/task_id")?, body))
}

async fn observe(
    sender: &mut Member,
    team: &str,
    first: &Message,
    second: Option<&Message>,
) -> Result<bool> {
    let output = sender
        .invoke(&["message", "list", "--team", team], None)
        .await?;
    let mut waiting = false;
    for message in [Some(first), second].into_iter().flatten() {
        let row = only_message(rows(&output, "/messages")?, &message.id)?;
        let stage = row["delivery_stage"].as_str();
        Signal::begin("T2 sender Message status").seen(&row.to_string());
        if !matches!(
            stage,
            Some("waiting" | "awaiting_confirmation" | "handed_off" | "started")
        ) {
            return Err(io::Error::other(format!("Unexpected delivery status {row}")).into());
        }
        waiting |= stage == Some("waiting") || row["reason"] == "codex_queued";
    }
    Ok(waiting)
}

async fn show(sender: &mut Member, team: &str, phase: &str) -> Result<String> {
    let output = sender
        .invoke_text(&["message", "list", "--team", team], "en", None)
        .await?;
    let text = output["stdout"].as_str().unwrap_or_default();
    Signal::begin(format!("T2 sender Message list {phase}")).seen(text);
    Ok(text.to_owned())
}

/// A sender must see that the recipient is still busy before the original input arrives.
pub async fn long_steer(
    world: &World,
    event: &str,
    end_turn: impl AsyncFnOnce() -> Result<()>,
) -> Result<()> {
    let providers = crate::providers::available(world.agents())?;
    let [sender, receiver] = providers.as_slice() else {
        return Err(io::Error::other("Runner did not assign the Message seats").into());
    };
    let mut lead = sender.start(world, "lead").await?;
    let mut recipient = receiver.start(world, "reviewer").await?;
    let mut witness = receiver.start(world, "author").await?;
    let seats = seat_team(world, &mut lead, &mut recipient, &mut witness).await?;
    let prompt = "Keep this local model response open for the busy Message test.";
    let body = "Read this Message in the original turn.";
    let hold = recipient.hold_model_response(prompt, prompt).await?;
    if event != "long-steer" {
        let message = send(
            &mut lead,
            &Envelope {
                team: &seats.team,
                sender: &seats.lead_id,
                recipient: &seats.reviewer_id,
                body,
            },
            Destination::Member(&seats.reviewer_id),
        )
        .await?;
        let deadline = world
            .deadline
            .at()
            .min(Instant::now() + Duration::from_secs(45));
        let mut polls = tokio::time::interval(Duration::from_millis(100));
        tokio::time::timeout_at(deadline, async {
            loop {
                polls.tick().await;
                let row = list::sent_message(&mut lead, &seats.team, &message.id).await?;
                if row["delivery_stage"] == "awaiting_confirmation" {
                    return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(());
                }
            }
        })
        .await??;
        let stopped = Instant::now();
        end_turn().await?;
        list::unknown(&mut lead, &seats.team, &message.id, deadline).await?;
        while !lead.check_input_count(body)? {
            tokio::time::timeout_at(deadline, polls.tick()).await?;
        }
        hold.release.notify_one();
        assert!(!crate::scenarios::message::has_message_input(
            &recipient, body
        )?);
        assert!(lead.check_input_count(body)?);
        println!(
            "STEER_END {event} notice_ms={} count=1",
            stopped.elapsed().as_millis()
        );
        return Ok(());
    }
    let release = Instant::now() + Duration::from_secs(60);
    let waiting: Result<_> = async {
        let message = send(
            &mut lead,
            &Envelope {
                team: &seats.team,
                sender: &seats.lead_id,
                recipient: &seats.reviewer_id,
                body,
            },
            Destination::Member(&seats.reviewer_id),
        )
        .await?;
        sleep_until(release).await;
        let row = list::sent_message(&mut lead, &seats.team, &message.id).await?;
        Signal::begin("sender status before the original turn resumes").seen(&row.to_string());
        let notice = lead.check_input_count(body)?;
        if row["delivery_stage"] == "unknown" || notice {
            return Err(io::Error::other(format!(
                "sender reported unknown while the original turn was still active: {row}"
            ))
            .into());
        }
        assert_eq!(row["delivery_stage"], "awaiting_confirmation", "{row}");
        assert!(!crate::scenarios::message::has_message_input(
            &recipient, body
        )?);
        Ok(message)
    }
    .await;
    hold.release.notify_one();
    let message = waiting?;
    await_message_input(&recipient, body).await?;
    list::started(&mut lead, &seats.team, &[&message.id]).await?;
    input_once(body, &recipient, &[&lead, &witness])?;
    assert!(!lead.check_input_count(body)?);
    let source = Seat {
        team: &seats.team,
        member: &seats.lead_id,
    };
    check_team(
        &source,
        &mut lead,
        (&seats.reviewer_id, &mut recipient),
        (&seats.author_id, &mut witness),
        TeamCheck::new(&seats.team),
    )
    .await
}
