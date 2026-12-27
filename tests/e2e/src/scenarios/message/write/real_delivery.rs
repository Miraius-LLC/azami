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
