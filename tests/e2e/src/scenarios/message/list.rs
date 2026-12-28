use std::{io, time::Duration};

use tokio::time::Instant;

use super::{Envelope, only_message, rows};
use crate::{
    Member, Result,
    team::{TeamCheck, wait_for_message_receipts},
    world::departure::{not_delivered, wait_for_conversation_departure},
};

pub const EVENTS: [&str; 3] = [
    "replies-before-receipts",
    "refused-destination",
    "absent-conversation",
];

async fn sent(member: &mut Member, team: &str, undelivered: bool) -> Result<serde_json::Value> {
    let mut args = vec!["message", "list", "--team", team];
    if undelivered {
        args.push("--undelivered");
    }
    member.invoke(&args, None).await
}

pub(super) async fn delivered_batch(sender: &mut Member, team: &str, ids: &[&str]) -> Result<()> {
    let mut deadline = Instant::now() + Duration::from_secs(8);
    wait_for_message_receipts(sender, team, ids, &mut deadline, false, |_| Ok(())).await
}

pub(super) async fn started(sender: &mut Member, team: &str, ids: &[&str]) -> Result<()> {
    let mut deadline = Instant::now() + Duration::from_secs(8);
    wait_for_message_receipts(sender, team, ids, &mut deadline, true, |_| Ok(())).await
}

pub(super) async fn held(
    sender: &mut Member,
    recipient: &Member,
    team: &str,
    id: &str,
    body: &str,
) -> Result<()> {
    // Claude's socket handoff precedes reading, while Codex must confirm that a steer was applied.
    let expected = crate::providers::held_message_stage(recipient)?;
    let row = sent_message(sender, team, id).await?;
    if row["delivery_stage"] != expected || sender.check_input_count(body)? {
        return Err(io::Error::other(format!(
            "Expected held Message {id} to show {expected} without a notice: {row}"
        ))
        .into());
    }
    Ok(())
}

pub(super) async fn awaiting_pickup(sender: &mut Member, team: &str, id: &str) -> Result<()> {
    let output = sent(sender, team, true).await?;
    let row = only_message(rows(&output, "/messages")?, id)?;
    assert!(
        matches!(
            row["delivery_stage"].as_str(),
            Some("waiting" | "awaiting_confirmation")
        ),
        "{row}"
    );
    Ok(())
}

pub(super) async fn unknown(
    sender: &mut Member,
    team: &str,
    id: &str,
    deadline: Instant,
) -> Result<()> {
    let mut polls = tokio::time::interval(Duration::from_millis(100));
    tokio::time::timeout_at(deadline, async {
        loop {
            polls.tick().await;
            let row = sent_message(sender, team, id).await?;
            match row["delivery_stage"].as_str() {
                Some("unknown") => return Ok(()),
                Some("awaiting_confirmation" | "waiting") => {}
                _ => {
                    return Err(io::Error::other(format!(
                        "Unexpected lost queue reply state: {row}"
                    ))
                    .into());
                }
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("The lost queue reply never appeared as unknown"))?
}

pub(super) async fn has_not_started(sender: &mut Member, team: &str, id: &str) -> Result<()> {
    assert_not_started(&sent_message(sender, team, id).await?);
    Ok(())
}

pub(super) fn assert_not_started(row: &serde_json::Value) {
    assert!(
        matches!(
            row["delivery_stage"].as_str(),
            Some("waiting" | "handed_off" | "awaiting_confirmation")
        ),
        "{row}"
    );
}

pub(super) async fn sent_message(
    sender: &mut Member,
    team: &str,
    id: &str,
) -> Result<serde_json::Value> {
    Ok(only_message(rows(&sent(sender, team, false).await?, "/messages")?, id)?.clone())
}

pub(super) async fn waiting(
    sender: &mut Member,
    envelope: &Envelope<'_>,
    id: &str,
) -> Result<serde_json::Value> {
    let response = sent(sender, envelope.team, true).await?;
    let row = only_message(rows(&response, "/messages")?, id)?;
    envelope.check(row);
    assert_eq!(row["preview"], envelope.body, "{row}");
    assert_eq!(row["delivery_stage"], "waiting", "{row}");
    Ok(row.clone())
}

pub(super) async fn absent(sender: &mut Member, team: &str, body: &str) -> Result<()> {
    let response = sent(sender, team, false).await?;
    assert!(
        rows(&response, "/messages")?
            .iter()
            .all(|row| row["preview"] != body),
        "{response}"
    );
    Ok(())
}

async fn scenario(
    world: &crate::World,
    lead: &mut Member,
    removed: &mut Member,
    disappearing: &mut Member,
    spare: &mut Member,
    source: &super::write::Seat<'_>,
    seats: &super::Seating,
) -> Result<()> {
    let removed_id = seats.reviewer_id.as_str();
    let disappearing_id = seats.author_id.as_str();
    let [replies, refused, absent] = EVENTS;
    println!("EVENT BEGIN {replies}");
    super::write::replies_before_receipts(lead, disappearing, removed, source, disappearing_id)
        .await?;
    super::check_team(
        source,
        lead,
        (removed_id, removed),
        (disappearing_id, disappearing),
        TeamCheck::new(source.team),
    )
    .await?;
    println!("EVENT PASS {replies}");

    println!("EVENT BEGIN {refused}");
    let id = super::write::received_once(
        lead,
        removed,
        &mut [disappearing],
        source,
        removed_id,
        super::write::Destination::Member(removed_id),
        "Keep this note in sent history.",
    )
    .await?;
    delivered_batch(lead, source.team, &[&id]).await?;
    let response = sent(lead, source.team, true).await?;
    assert!(
        rows(&response, "/messages")?
            .iter()
            .all(|row| row["message_id"] != id),
        "{response}"
    );
    lead.invoke(
        &["member", "delete", removed_id, "--team", source.team],
        None,
    )
    .await?;
    let rejected = "Do not send to the former seat.";
    super::write::rejects_unseated(
        lead,
        &[removed, disappearing, spare],
        source.team,
        removed_id,
        rejected,
    )
    .await?;
    let spare_id = super::assign_role(world, lead, spare, source.team, "reviewer", &[]).await?;
    super::check_team(
        source,
        lead,
        (&spare_id, spare),
        (disappearing_id, disappearing),
        TeamCheck {
            other_windows: &[removed],
            foreign_inputs: &[rejected],
            ..TeamCheck::new(source.team)
        },
    )
    .await?;
    println!("EVENT PASS {refused}");

    println!("EVENT BEGIN {absent}");
    let target = crate::world::departure::ready_target(world, disappearing).await?;
    disappearing.end_conversation().await?;
    let deadline = Instant::now() + Duration::from_secs(8);
    wait_for_conversation_departure(lead, deadline, &target).await?;
    let pending = "Keep this note pending for the absent conversation.";
    let message = super::write::waits_for_disappeared(
        lead,
        &[removed, disappearing, spare],
        source,
        disappearing_id,
        pending,
    )
    .await?;
    lead.invoke(
        &["member", "delete", disappearing_id, "--team", source.team],
        None,
    )
    .await?;
    let new_author = super::assign_role(world, lead, removed, source.team, "author", &[]).await?;
    let after_departure = TeamCheck {
        other_windows: &[disappearing],
        ..TeamCheck::new(source.team)
    };
    super::check_team(
        source,
        lead,
        (&spare_id, spare),
        (&new_author, removed),
        after_departure,
    )
    .await?;
    for window in [&*lead, &*spare, &*removed, &*disappearing] {
        super::window_has_no_input(window, pending)?;
    }
    not_delivered(lead, source.team, disappearing_id, &message).await?;
    println!("EVENT PASS {absent}");
    Ok(())
}

pub(super) async fn run(world: &mut crate::World) -> Result<()> {
    use crate::providers;

    let available = providers::available(world.agents())?;
    let [lead_provider, receiving_provider] = available.as_slice() else {
        return Err(io::Error::other("Runner did not assign the Message seats").into());
    };
    let mut lead = lead_provider.start(world, "lead").await?;
    let mut reviewer = receiving_provider.start(world, "reviewer").await?;
    let mut author = super::start_author_with_held_receipts(receiving_provider, world).await?;
    let mut spare = receiving_provider.start(world, "spare").await?;
    let seats = super::seat_team(world, &mut lead, &mut reviewer, &mut author).await?;
    let source = super::write::Seat {
        team: &seats.team,
        member: &seats.lead_id,
    };
    scenario(
        world,
        &mut lead,
        &mut reviewer,
        &mut author,
        &mut spare,
        &source,
        &seats,
    )
    .await
}
