pub mod real_delivery;
pub mod reconnect;

use std::{io, time::Duration};

use tokio::time::{Instant, sleep_until};

use super::{
    Envelope, await_message_input, check_team, input_once, list, message_payload, read,
    required_string, window_has_no_input,
};
use crate::{
    Member, Result, World,
    counts::{CONCURRENT_MESSAGES, OVERLAPPING_REPLIES, SEQUENTIAL_MESSAGES},
    providers::{HeldTurn, release_receipt},
    team::TeamCheck,
    trace::Signal,
};

const RECONCILIATION_OBSERVATION: Duration = Duration::from_millis(3_200);
/// A Claude Code window that already received a burst gets one more input per interval.
const PACED_INPUT_INTERVAL: Duration = Duration::from_millis(2_400);

pub const EVENTS: [&str; 7] = [
    "active-turn",
    "sequential",
    "concurrent",
    "independent-receipts",
    "held-turn",
    "distinct-teams",
    "held-turn-lost-reply",
];

pub(super) async fn late_steer_receipt(world: &World) -> Result<()> {
    let providers = crate::providers::available(world.agents())?;
    let [sender, witness] = providers.as_slice() else {
        return Err(io::Error::other("Runner did not assign the Message seats").into());
    };
    let body = "Record this accepted steer before releasing its Receipt.";
    let mut lead = sender.start(world, "lead").await?;
    let (mut recipient, gate) =
        crate::providers::start_with_held_steer(world, "reviewer", body).await?;
    let mut witness = witness.start(world, "author").await?;
    let seats = super::seat_team(world, &mut lead, &mut recipient, &mut witness).await?;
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
    let accepted = gate.wait_for_queue().await?;
    assert_eq!(message_payload(&accepted).map(|(body, _)| body), Some(body));
    assert!(!crate::scenarios::message::has_message_input(
        &recipient, body
    )?);
    gate.finish_without_pickup()?;
    let mut polls = tokio::time::interval(Duration::from_millis(100));
    tokio::time::timeout_at(world.deadline.at(), async {
        loop {
            polls.tick().await;
            let row = list::sent_message(&mut lead, &seats.team, &message.id).await?;
            match row["delivery_stage"].as_str() {
                Some("handed_off") => return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(()),
                Some("waiting" | "awaiting_confirmation") => {}
                _ => {
                    return Err(io::Error::other(format!(
                        "Unexpected stage before Receipt: {row}"
                    ))
                    .into());
                }
            }
            assert!(!lead.check_input_count(body)?);
        }
    })
    .await??;
    input_once(body, &recipient, &[&lead, &witness])?;
    Signal::begin("original input in history").seen("handed_off before any Receipt");

    assert_eq!(gate.release().await?, vec![accepted]);
    list::started(&mut lead, &seats.team, &[&message.id]).await?;
    input_once(body, &recipient, &[&lead, &witness])?;
    assert!(!lead.check_input_count(body)?);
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
    .await?;
    Signal::begin("original AgentHook Receipt").seen("started with one input and no notice");
    Ok(())
}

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
    let ids: Vec<_> = messages.iter().map(|message| message.id.as_str()).collect();
    let distinct = ids.iter().collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        distinct.len(),
        count,
        "{scene} merged separate sends under one Message ID"
    );
    // Parallel sends have no order, so the first body checked may be the last to arrive.
    let paced = PACED_INPUT_INTERVAL * u32::try_from(count)?;
    let deadline = recipient.input_deadline(paced);
    for envelope in &envelopes {
        let receipt = recipient
            .await_input_before(
                || super::has_message_input(recipient, envelope.body),
                envelope.body,
                deadline,
            )
            .await;
        for window in [&*sender, other] {
            window_has_no_input(window, envelope.body)?;
        }
        receipt?;
    }
    list::delivered_batch(sender, source.team, &ids).await?;
    if !parallel {
        let inputs = recipient.inputs()?;
        let delivered = inputs.iter().filter_map(|input| {
            message_payload(crate::providers::input_body(recipient, input))
                .map(|(body, _)| body)
                .filter(|body| bodies.iter().any(|expected| expected == body))
        });
        assert!(
            delivered.eq(bodies.iter().map(String::as_str)),
            "C2 Messages entered the conversation out of order"
        );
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
    let other_windows: Vec<&Member> = other_windows
        .iter()
        .map(|member| &**member)
        .chain([&*sender])
        .collect();
    check_delivery(recipient, body, &other_windows).await?;
    for window in other_windows {
        if window.has_delivery_notice(crate::team::NoticeKind::Message, &message.id)? {
            return Err(
                std::io::Error::other("Message notice entered an unrelated conversation").into(),
            );
        }
    }
    let kind = crate::team::NoticeKind::Message;
    if recipient.has_notice_body(Some(kind), None, body)? == Some(true)
        && recipient.observed_notice_read(kind, &message.id)?.is_none()
    {
        return Err(std::io::Error::other("the recipient read a different Message notice").into());
    }
    Ok(message.id)
}

async fn check_delivery(recipient: &Member, body: &str, other_windows: &[&Member]) -> Result<()> {
    let receipt = await_message_input(recipient, body).await;
    // Check other windows even if the intended recipient never woke.
    for window in other_windows {
        window_has_no_input(window, body)?;
    }
    receipt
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
    read::in_selected_team(recipient, source.team, other_team, &id).await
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
) -> Result<String> {
    let envelope = Envelope {
        team: source.team,
        sender: source.member,
        recipient: absent_member,
        body,
    };
    let message = send(sender, &envelope, Destination::Member(absent_member)).await?;
    list::waiting(sender, &envelope, &message.id).await?;
    for window in windows.iter().copied().chain([&*sender]) {
        window_has_no_input(window, body)?;
    }
    Ok(message.id)
}

/// Observe approval separately from delivery acceptance or a provider's input route.
pub(super) async fn leaves_tool_approval_unanswered(
    world: &crate::World,
    sender: &mut Member,
    reviewer: &mut Member,
    seats: &super::Seating,
    approval: tokio::net::UnixListener,
) -> Result<()> {
    let envelope = Envelope {
        team: &seats.team,
        sender: &seats.lead_id,
        recipient: &seats.reviewer_id,
        body: "Review this Message without answering the pending approval.",
    };
    send(sender, &envelope, Destination::Member(&seats.reviewer_id)).await?;
    let deadline = world.deadline.within(std::time::Duration::from_secs(8));
    if deadline <= tokio::time::Instant::now() {
        return Err(
            std::io::Error::other("the scene ran out of time to observe tool approval").into(),
        );
    }
    assert_approval_unanswered(&approval, deadline).await?;
    let status = reviewer.provider_event("approval-status").await?;
    if status["confirmation_pending"] != true {
        return Err(
            std::io::Error::other("Message delivery answered a pending tool approval").into(),
        );
    }
    Ok(())
}

pub(crate) async fn assert_approval_unanswered(
    signal: &tokio::net::UnixListener,
    deadline: tokio::time::Instant,
) -> Result<()> {
    match tokio::time::timeout_at(deadline, signal.accept()).await {
        Ok(result) => {
            result?;
            Err(std::io::Error::other("Message delivery answered a pending tool approval").into())
        }
        Err(_) => Ok(()),
    }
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
        await_message_input(recipient, envelope.body).await?;
    }
    list::started(sender, source.team, &[&immediate.id]).await?;
    list::has_not_started(sender, source.team, &delayed.id).await?;
    release_receipt(recipient, held.body).await?;
    list::started(sender, source.team, &[&delayed.id]).await?;
    for envelope in [&held, &released] {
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
        await_message_input(recipient, &body).await?;

        let reply_body = format!("C10 reply {index:02}.");
        let reply = Envelope {
            team: source.team,
            sender: recipient_id,
            recipient: source.member,
            body: &reply_body,
        };
        send(recipient, &reply, Destination::Coordinator).await?;
        await_message_input(sender, &reply_body).await?;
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
    for (body, _) in &sent {
        input_once(body, recipient, &[sender, other])?;
    }
    println!("PASS C10 {OVERLAPPING_REPLIES} replies preceded the original started receipts");
    Ok(())
}

pub(super) async fn held_turn(
    turn: &dyn HeldTurn,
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
        body: "D2: deliver this Message after the active turn resumes.",
    };
    let message = send(sender, &envelope, Destination::Coordinator).await?;
    turn.wait_for_queue().await?;
    let after_reconciliation = Instant::now() + RECONCILIATION_OBSERVATION;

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
    // The earlier regression marked the accepted input unknown around three seconds later.
    sleep_until(after_reconciliation).await;
    list::held(sender, recipient, source.team, &message.id, envelope.body).await?;
    window_has_no_input(recipient, envelope.body)?;
    turn.release().await?;

    list::started(sender, source.team, &[&message.id]).await?;
    check_delivery(recipient, envelope.body, &[sender, other]).await?;
    assert!(
        !sender.check_input_count(envelope.body)?,
        "the sender received a delivery notice for the held Message"
    );
    println!("PASS D2 a held turn left other delivery free and released the original once");
    Ok(())
}

pub(super) async fn run(world: &mut crate::World) -> Result<()> {
    use crate::{
        providers,
        team::{Seat as TeamSeat, TeamCheck, assert_team_alive},
        world::formation::starts_team,
    };

    let available = providers::available(world.agents())?;
    let [lead_provider, receiving_provider] = available.as_slice() else {
        return Err(std::io::Error::other("Runner did not assign the Message seats").into());
    };
    let (mut lead, turn) = lead_provider.start_with_turn_control(world, "lead").await?;
    let mut reviewer = receiving_provider.start(world, "reviewer").await?;
    let receipt_provider = if receiving_provider.defers_receipts() {
        receiving_provider
    } else {
        lead_provider
    };
    let mut author = super::start_author_with_held_receipts(receipt_provider, world).await?;
    let lost_reply_body = "Compaction: Deliver this Message after the queue reply is lost.";
    let (mut spare, lost_reply) = if lead_provider.holds_turn() {
        let (member, gate) = lead_provider
            .start_with_lost_pickup(world, "spare", "Compaction:")
            .await?;
        (member, Some(gate))
    } else {
        (lead_provider.start(world, "spare").await?, None)
    };
    let super::Seating {
        team,
        lead_id,
        reviewer_id,
        author_id,
    } = super::seat_team(world, &mut lead, &mut reviewer, &mut author).await?;
    let lead_seat = Seat {
        team: &team,
        member: &lead_id,
    };
    let review_seat = Seat {
        team: &team,
        member: &reviewer_id,
    };
    let [
        active,
        sequential,
        concurrent,
        receipts,
        held,
        distinct,
        lost,
    ] = EVENTS;
    println!("EVENT BEGIN {active}");
    turn.begin_held_turn().await?;
    let lookup = Envelope {
        team: &team,
        sender: &reviewer_id,
        recipient: &lead_id,
        body: "The launch checklist is ready while the coordinator is working.",
    };
    let recorded = send(&mut reviewer, &lookup, Destination::Coordinator).await?;
    look_up_recorded(&mut reviewer, &lookup, &recorded).await?;
    turn.wait_for_queue().await?;
    sleep_until(Instant::now() + RECONCILIATION_OBSERVATION).await;
    window_has_no_input(&lead, lookup.body)?;
    list::held(&mut reviewer, &lead, &team, &recorded.id, lookup.body).await?;
    turn.release().await?;
    list::started(&mut reviewer, &team, &[&recorded.id]).await?;
    check_delivery(&lead, lookup.body, &[&reviewer, &author, &spare]).await?;
    assert!(!reviewer.check_input_count(lookup.body)?);
    super::check_team(
        &lead_seat,
        &mut lead,
        (&reviewer_id, &mut reviewer),
        (&author_id, &mut author),
        TeamCheck::new(&team),
    )
    .await?;
    println!("EVENT PASS {active}");
    for (event, parallel) in [(sequential, false), (concurrent, true)] {
        println!("EVENT BEGIN {event}");
        burst(
            &mut reviewer,
            &mut lead,
            &author,
            &review_seat,
            &lead_id,
            parallel,
        )
        .await?;
        super::check_team(
            &lead_seat,
            &mut lead,
            (&reviewer_id, &mut reviewer),
            (&author_id, &mut author),
            TeamCheck::new(&team),
        )
        .await?;
        println!("EVENT PASS {event}");
    }

    println!("EVENT BEGIN {receipts}");
    independent_receipts(&mut lead, &mut author, &reviewer, &lead_seat, &author_id).await?;

    super::check_team(
        &lead_seat,
        &mut lead,
        (&reviewer_id, &mut reviewer),
        (&author_id, &mut author),
        TeamCheck::new(&team),
    )
    .await?;
    println!("EVENT PASS {receipts}");

    println!("EVENT BEGIN {held}");
    turn.begin_held_turn().await?;
    held_turn(
        turn.as_ref(),
        &mut reviewer,
        &mut lead,
        &mut author,
        &review_seat,
        &lead_id,
        &author_id,
    )
    .await?;
    super::check_team(
        &lead_seat,
        &mut lead,
        (&reviewer_id, &mut reviewer),
        (&author_id, &mut author),
        TeamCheck::new(&team),
    )
    .await?;
    println!("EVENT PASS {held}");

    println!("EVENT BEGIN {distinct}");
    let second_lead = &mut spare;
    let second = starts_team(second_lead, "second-team").await?;
    let second_lead_id = super::current_seat(second_lead, &second).await?;
    let other_reviewer =
        super::seat_at(world, second_lead, &mut reviewer, &second, "reviewer").await?;
    let other_author = super::seat_at(world, second_lead, &mut author, &second, "author").await?;
    let second_seat = Seat {
        team: &second,
        member: &second_lead_id,
    };
    let first_body = "These review notes belong to the first Team.";
    let second_body = "These review notes belong to the second Team.";
    received_on_selected_team(
        &mut lead,
        &mut reviewer,
        &mut [&mut author, second_lead],
        &lead_seat,
        &reviewer_id,
        &second,
        first_body,
    )
    .await?;
    received_on_selected_team(
        second_lead,
        &mut reviewer,
        &mut [&mut author, &mut lead],
        &second_seat,
        &other_reviewer,
        &team,
        second_body,
    )
    .await?;

    let other_windows = [&lead];
    let other_teams = [team.as_str()];
    let neighbor = || TeamCheck {
        other_windows: &other_windows,
        other_teams: &other_teams,
        ..TeamCheck::new(&second)
    };
    assert_team_alive(
        neighbor(),
        [
            TeamSeat::new(&second_lead_id, "lead", second_lead),
            TeamSeat::new(&other_reviewer, "reviewer", &mut reviewer),
            TeamSeat::new(&other_author, "author", &mut author),
        ],
    )
    .await?;
    println!("EVENT PASS {distinct}");

    let Some(lost_reply) = lost_reply else {
        return Ok(());
    };
    println!("EVENT BEGIN {lost}");
    let accepted = Envelope {
        team: &second,
        sender: &other_reviewer,
        recipient: &second_lead_id,
        body: "Compaction: Deliver this Message after its queue acknowledgment.",
    };
    lost_reply.begin_held_turn().await?;
    let queued = send(&mut reviewer, &accepted, Destination::Coordinator).await?;
    let acknowledged = lost_reply.wait_for_queue_ack().await?;
    assert_eq!(
        message_payload(&acknowledged).map(|(body, _)| body),
        Some(accepted.body)
    );
    let after_reconciliation = Instant::now() + RECONCILIATION_OBSERVATION;
    list::awaiting_pickup(&mut reviewer, &second, &queued.id).await?;
    received_once(
        &mut reviewer,
        &mut author,
        &mut [&mut *second_lead],
        &Seat {
            team: &second,
            member: &other_reviewer,
        },
        &other_author,
        Destination::Member(&other_author),
        "Another window can receive while the acknowledged queue is hidden.",
    )
    .await?;
    sleep_until(after_reconciliation).await;
    let waiting = list::waiting(&mut reviewer, &accepted, &queued.id).await?;
    // A real Codex compaction acknowledges queued input before applying it in a later turn.
    assert_eq!(
        waiting["reason"],
        providers::CODEX_QUEUED_REASON,
        "{waiting}"
    );
    window_has_no_input(second_lead, accepted.body)?;
    assert!(!reviewer.check_input_count(accepted.body)?);
    lost_reply.release().await?;
    list::started(&mut reviewer, &second, &[&queued.id]).await?;
    check_delivery(second_lead, accepted.body, &[&lead, &reviewer, &author]).await?;
    assert!(!reviewer.check_input_count(accepted.body)?);
    println!("PASS D2 an acknowledged queue stayed waiting and released the original once");

    lost_reply.begin_held_turn().await?;
    let message = send(
        &mut reviewer,
        &Envelope {
            team: &second,
            sender: &other_reviewer,
            recipient: &second_lead_id,
            body: lost_reply_body,
        },
        Destination::Coordinator,
    )
    .await?;
    lost_reply.wait_for_queue().await?;
    let queued_at = Instant::now();
    sleep_until(queued_at + RECONCILIATION_OBSERVATION).await;
    list::awaiting_pickup(&mut reviewer, &second, &message.id).await?;
    lost_reply.finish_without_pickup()?;
    list::unknown(&mut reviewer, &second, &message.id, world.deadline.at()).await?;
    println!(
        "Lost queue reply was reported unknown after {:?}",
        queued_at.elapsed()
    );
    window_has_no_input(second_lead, lost_reply_body)?;
    lost_reply.release().await?;
    check_delivery(second_lead, lost_reply_body, &[&lead, &reviewer, &author]).await?;
    assert_team_alive(
        neighbor(),
        [
            TeamSeat::new(&second_lead_id, "lead", second_lead),
            TeamSeat::new(&other_reviewer, "reviewer", &mut reviewer),
            TeamSeat::new(&other_author, "author", &mut author),
        ],
    )
    .await?;
    println!("EVENT PASS {lost}");
    Ok(())
}
