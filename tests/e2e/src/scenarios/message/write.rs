use super::{Envelope, input_once, list, read, required_string, window_has_no_input};
use crate::counts::{CONCURRENT_MESSAGES, OVERLAPPING_REPLIES, SEQUENTIAL_MESSAGES};
use crate::{
    Member, Result,
    providers::{HeldTurn, release_receipt},
};

pub const EVENTS: [&str; 6] = [
    "active-turn",
    "sequential",
    "concurrent",
    "independent-receipts",
    "held-turn",
    "distinct-teams",
];

pub struct Seat<'a> {
    pub team: &'a str,
    pub member: &'a str,
}

#[derive(Clone, Copy)]
pub enum Destination<'a> {
    Coordinator,
    Member(&'a str),
}

struct Message {
    id: String,
    command: String,
}

async fn send(
    sender: &mut Member,
    envelope: &Envelope<'_>,
    destination: Destination<'_>,
) -> Result<Message> {
    let selector;
    let mut args = vec!["message", "write", "--team", envelope.team];
    match destination {
        Destination::Coordinator => args.push("coordinator"),
        Destination::Member(member) => {
            selector = format!("id={member}");
            args.extend(["member", &selector]);
        }
    }
    let response = sender.invoke(&args, Some(envelope.body)).await?;
    recorded(&response, envelope)
}

fn recorded(response: &serde_json::Value, envelope: &Envelope<'_>) -> Result<Message> {
    let result = &response["result"];
    envelope.check(result);
    Ok(Message {
        id: required_string(result, "/message_id")?,
        command: required_string(result, "/command_id")?,
    })
}

pub(super) async fn burst(
    sender: &mut Member,
    recipient: &mut Member,
    other: &Member,
    source: &Seat<'_>,
    recipient_id: &str,
    parallel: bool,
) -> Result<()> {
    let (scene, count) = if parallel {
        ("C3", CONCURRENT_MESSAGES)
    } else {
        ("C2", SEQUENTIAL_MESSAGES)
    };
    let bodies: Vec<_> = (1..=count)
        .map(|index| format!("{scene}: delivery probe {index:02}."))
        .collect();
    let envelopes: Vec<_> = bodies
        .iter()
        .map(|body| Envelope {
            team: source.team,
            sender: source.member,
            recipient: recipient_id,
            body,
        })
        .collect();
    let selector = format!("id={recipient_id}");
    let args = [
        "message",
        "write",
        "member",
        &selector,
        "--team",
        source.team,
    ];
    let outputs = if parallel {
        sender.invoke_parallel(&args, &bodies).await?
    } else {
        let mut outputs = Vec::with_capacity(count);
        for body in &bodies {
            outputs.push(sender.invoke(&args, Some(body)).await?);
        }
        outputs
    };
    let messages = outputs
        .iter()
        .zip(&envelopes)
        .map(|(output, envelope)| recorded(output, envelope))
        .collect::<Result<Vec<_>>>()?;
    let unique: std::collections::BTreeSet<_> =
        messages.iter().map(|message| &message.id).collect();
    assert_eq!(unique.len(), count, "{scene} reused a Message ID");
    for (message, envelope) in messages.iter().zip(&envelopes) {
        recipient.conversation_shows_once(envelope.body).await?;
        read::received_once(recipient, envelope, &message.id).await?;
        look_up_recorded(sender, envelope, message).await?;
    }
    let expected: Vec<_> = envelopes
        .iter()
        .zip(&messages)
        .map(|(envelope, message)| (envelope, message.id.as_str()))
        .collect();
    list::delivered_batch(sender, source.team, &expected).await?;
    for envelope in &envelopes {
        input_once(envelope.body, recipient, &[sender, other])?;
    }
    println!("PASS {scene} {count} Messages with distinct receipts and one input each");
    Ok(())
}

async fn look_up_recorded(
    sender: &mut Member,
    envelope: &Envelope<'_>,
    message: &Message,
) -> Result<()> {
    let response = sender
        .invoke(
            &[
                "message",
                "write",
                "--team",
                envelope.team,
                "-c",
                &message.command,
            ],
            None,
        )
        .await?;
    let result = &response["result"];
    envelope.check(result);
    assert_eq!(result["message_id"], message.id, "{response}");
    assert_eq!(result["command_id"], message.command, "{response}");
    Ok(())
}

pub async fn received_once(
    sender: &mut Member,
    recipient: &mut Member,
    other_windows: &mut [&mut Member],
    source: &Seat<'_>,
    recipient_id: &str,
    destination: Destination<'_>,
    body: &str,
) -> Result<String> {
    let envelope = Envelope {
        team: source.team,
        sender: source.member,
        recipient: recipient_id,
        body,
    };
    let message = send(sender, &envelope, destination).await?;
    if let Err(error) = recipient.conversation_shows_once(body).await {
        // A wrong-window input must be diagnosed even when the intended peer never wakes.
        for window in other_windows
            .iter()
            .map(|member| &**member)
            .chain([&*sender])
        {
            window_has_no_input(window, body)?;
        }
        return Err(error);
    }
    read::received_once(recipient, &envelope, &message.id).await?;
    look_up_recorded(sender, &envelope, &message).await?;
    list::delivered(sender, &envelope, &message.id).await?;
    for window in &mut *other_windows {
        read::absent_from_inbox(window, source.team, &message.id).await?;
    }
    let other_windows: Vec<&Member> = other_windows
        .iter()
        .map(|member| &**member)
        .chain([&*sender])
        .collect();
    input_once(body, recipient, &other_windows)?;
    Ok(message.id)
}

/// A live conversation can have independent seats in two Teams.
pub async fn received_on_selected_team(
    sender: &mut Member,
    recipient: &mut Member,
    other_windows: &mut [&mut Member],
    source: &Seat<'_>,
    recipient_id: &str,
    other_team: &str,
    body: &str,
) -> Result<()> {
    let id = received_once(
        sender,
        recipient,
        other_windows,
        source,
        recipient_id,
        Destination::Member(recipient_id),
        body,
    )
    .await?;
    read::absent_from_inbox(recipient, other_team, &id).await
}

/// An unseated recipient cannot be selected by an exact former Member ID.
pub async fn rejects_unseated(
    sender: &mut Member,
    windows: &[&Member],
    team: &str,
    former_member: &str,
    body: &str,
) -> Result<()> {
    let selector = format!("id={former_member}");
    let failure = sender
        .invoke_failure(
            &["message", "write", "--team", team, "member", &selector],
            Some(body),
        )
        .await?;
    assert_eq!(
        failure["code"], "message_destination_unavailable",
        "{failure}"
    );
    list::absent(sender, team, body).await?;
    for window in windows.iter().copied().chain([&*sender]) {
        window_has_no_input(window, body)?;
    }
    Ok(())
}

/// A seated but absent conversation retains its Message in the sender's undelivered list.
pub async fn waits_for_disappeared(
    sender: &mut Member,
    windows: &[&Member],
    source: &Seat<'_>,
    absent_member: &str,
    body: &str,
) -> Result<()> {
    let envelope = Envelope {
        team: source.team,
        sender: source.member,
        recipient: absent_member,
        body,
    };
    let message = send(sender, &envelope, Destination::Member(absent_member)).await?;
    look_up_recorded(sender, &envelope, &message).await?;
    list::waiting(sender, &envelope, &message.id).await?;
    for window in windows.iter().copied().chain([&*sender]) {
        window_has_no_input(window, body)?;
    }
    Ok(())
}

pub(super) async fn independent_receipts(
    sender: &mut Member,
    recipient: &mut Member,
    other: &Member,
    source: &Seat<'_>,
    recipient_id: &str,
) -> Result<()> {
    let [held, released] =
        ["Held receipt: first C5 Message.", "Second C5 Message."].map(|body| Envelope {
            team: source.team,
            sender: source.member,
            recipient: recipient_id,
            body,
        });
    let destination = Destination::Member(recipient_id);
    let delayed = send(sender, &held, destination).await?;
    let immediate = send(sender, &released, destination).await?;
    for envelope in [&held, &released] {
        recipient.conversation_shows_once(envelope.body).await?;
    }
    list::started(sender, source.team, &[&immediate.id]).await?;
    list::has_not_started(sender, source.team, &delayed.id).await?;
    release_receipt(recipient, held.body).await?;
    list::started(sender, source.team, &[&delayed.id, &immediate.id]).await?;
    for (envelope, message) in [(&held, &delayed), (&released, &immediate)] {
        look_up_recorded(sender, envelope, message).await?;
        input_once(envelope.body, recipient, &[sender, other])?;
    }
    println!("PASS C5 a started Message did not confirm the other Message");
    Ok(())
}

pub(super) async fn replies_before_receipts(
    sender: &mut Member,
    recipient: &mut Member,
    other: &Member,
    source: &Seat<'_>,
    recipient_id: &str,
) -> Result<()> {
    let mut sent = Vec::new();
    for index in 1..=OVERLAPPING_REPLIES {
        let body = format!("Held receipt: C10 Message {index:02}.");
        let envelope = Envelope {
            team: source.team,
            sender: source.member,
            recipient: recipient_id,
            body: &body,
        };
        let message = send(sender, &envelope, Destination::Member(recipient_id)).await?;
        recipient.conversation_shows_once(&body).await?;
        read::received_once(recipient, &envelope, &message.id).await?;

        let reply_body = format!("C10 reply {index:02}.");
        let reply = Envelope {
            team: source.team,
            sender: recipient_id,
            recipient: source.member,
            body: &reply_body,
        };
        let response = send(recipient, &reply, Destination::Coordinator).await?;
        sender.conversation_shows_once(&reply_body).await?;
        read::received_once(sender, &reply, &response.id).await?;
        sent.push((body, message));
    }
    for (body, message) in &sent {
        list::has_not_started(sender, source.team, &message.id).await?;
        release_receipt(recipient, body).await?;
    }
    let ids: Vec<_> = sent
        .iter()
        .map(|(_, message)| message.id.as_str())
        .collect();
    list::started(sender, source.team, &ids).await?;
    for (body, message) in &sent {
        let envelope = Envelope {
            team: source.team,
            sender: source.member,
            recipient: recipient_id,
            body,
        };
        look_up_recorded(sender, &envelope, message).await?;
        input_once(body, recipient, &[sender, other])?;
    }
    println!("PASS C10 {OVERLAPPING_REPLIES} replies preceded the original started receipts");
    Ok(())
}

pub(super) async fn held_turn(
    turn: &HeldTurn,
    sender: &mut Member,
    recipient: &mut Member,
    other: &mut Member,
    source: &Seat<'_>,
    recipient_id: &str,
    other_id: &str,
) -> Result<()> {
    let envelope = Envelope {
        team: source.team,
        sender: source.member,
        recipient: recipient_id,
        body: "Held turn: deliver this D2 Message after compaction.",
    };
    let message = send(sender, &envelope, Destination::Coordinator).await?;
    turn.wait_for_queue().await?;
    list::awaiting_pickup(sender, source.team, &message.id).await?;
    window_has_no_input(recipient, envelope.body)?;

    received_once(
        sender,
        other,
        &mut [recipient],
        source,
        other_id,
        Destination::Member(other_id),
        "D2: another window can receive while the queue is held.",
    )
    .await?;
    window_has_no_input(recipient, envelope.body)?;
    turn.release().await?;

    recipient.conversation_shows_once(envelope.body).await?;
    read::received_once(recipient, &envelope, &message.id).await?;
    look_up_recorded(sender, &envelope, &message).await?;
    list::delivered(sender, &envelope, &message.id).await?;
    input_once(envelope.body, recipient, &[sender, other])?;
    println!("PASS D2 a held turn left other delivery free and released the original once");
    Ok(())
}
