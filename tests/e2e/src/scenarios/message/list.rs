use std::{io, time::Duration};

use tokio::time::{Instant, timeout_at};

use super::{Envelope, only_message, rows};
use crate::{
    Member, Result,
    team::{Seat, TeamCheck, assert_team_alive},
};

async fn sent(member: &mut Member, team: &str, undelivered: bool) -> Result<serde_json::Value> {
    let mut args = vec!["message", "list", "--team", team];
    if undelivered {
        args.push("--undelivered");
    }
    member.invoke(&args, None).await
}

pub(super) async fn delivered(
    sender: &mut Member,
    envelope: &Envelope<'_>,
    id: &str,
) -> Result<()> {
    delivered_batch(sender, envelope.team, &[(envelope, id)]).await
}

pub(super) async fn delivered_batch(
    sender: &mut Member,
    team: &str,
    expected: &[(&Envelope<'_>, &str)],
) -> Result<()> {
    // The input notification can precede publication of the delivery result.
    timeout_at(Instant::now() + Duration::from_secs(8), async {
        loop {
            let response = sent(sender, team, false).await?;
            let sent = rows(&response, "/messages")?;
            let mut complete = true;
            for (envelope, id) in expected {
                let row = only_message(sent, id)?;
                envelope.check(row);
                assert_eq!(row["preview"], envelope.body, "{row}");
                assert_eq!(
                    sent.iter()
                        .filter(|entry| entry["preview"] == envelope.body
                            && entry["recipient_member_id"] == envelope.recipient)
                        .count(),
                    1,
                    "{response}"
                );
                match row["delivery_stage"].as_str() {
                    Some("handed_off" | "started") => {}
                    Some("waiting" | "awaiting_confirmation") => complete = false,
                    _ => {
                        return Err(io::Error::other(format!(
                            "Unexpected sent Message state: {row}"
                        ))
                        .into());
                    }
                }
            }
            if complete {
                return Ok(());
            }
        }
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "Messages {:?} stayed pending in the sender's list",
            expected.iter().map(|(_, id)| *id).collect::<Vec<_>>()
        ))
    })?
}

pub(super) async fn started(sender: &mut Member, team: &str, ids: &[&str]) -> Result<()> {
    timeout_at(Instant::now() + Duration::from_secs(8), async {
        loop {
            let output = sent(sender, team, false).await?;
            let rows = rows(&output, "/messages")?;
            let stages = ids
                .iter()
                .map(|id| only_message(rows, id).map(|row| row["delivery_stage"].as_str()))
                .collect::<Result<Vec<_>>>()?;
            if stages.iter().all(|stage| *stage == Some("started")) {
                return Ok(());
            }
            if stages.iter().any(|stage| {
                !matches!(
                    stage,
                    Some("started" | "waiting" | "handed_off" | "awaiting_confirmation")
                )
            }) {
                return Err(
                    io::Error::other(format!("Unexpected delivery stages: {stages:?}")).into(),
                );
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("A released Message receipt did not confirm turn start"))?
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

pub(super) async fn has_not_started(sender: &mut Member, team: &str, id: &str) -> Result<()> {
    let output = sent(sender, team, false).await?;
    let row = only_message(rows(&output, "/messages")?, id)?;
    assert!(
        matches!(
            row["delivery_stage"].as_str(),
            Some("waiting" | "handed_off" | "awaiting_confirmation")
        ),
        "{row}"
    );
    Ok(())
}

pub(super) async fn waiting(sender: &mut Member, envelope: &Envelope<'_>, id: &str) -> Result<()> {
    let response = sent(sender, envelope.team, true).await?;
    let row = only_message(rows(&response, "/messages")?, id)?;
    envelope.check(row);
    assert_eq!(row["preview"], envelope.body, "{row}");
    assert_eq!(row["delivery_stage"], "waiting", "{row}");
    Ok(())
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
    super::write::replies_before_receipts(lead, disappearing, removed, source, disappearing_id)
        .await?;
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
    println!("PASS message/list refused destination and no sent row");
    let spare_id = super::assign_role(world, lead, spare, source.team, "reviewer", &[]).await?;
    let target = crate::world::departure::ready_target(world, disappearing).await?;
    disappearing.end_conversation().await?;
    timeout_at(Instant::now() + Duration::from_secs(8), async {
        loop {
            let inventory = lead.invoke(&["pane", "list"], None).await?;
            if super::inventory_targets(&inventory)?
                .iter()
                .all(|row| row["target_id"] != target)
            {
                return Result::Ok(());
            }
        }
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "Departed target {target} remained in the inventory"
        ))
    })??;
    let pending = "Keep this note pending for the absent conversation.";
    super::write::waits_for_disappeared(
        lead,
        &[removed, disappearing, spare],
        source,
        disappearing_id,
        pending,
    )
    .await?;
    println!("PASS message/list absent conversation remains waiting");
    lead.invoke(
        &["member", "delete", disappearing_id, "--team", source.team],
        None,
    )
    .await?;
    let new_author = super::assign_role(world, lead, removed, source.team, "author", &[]).await?;
    let after_departure = TeamCheck {
        other_windows: &[disappearing],
        foreign_inputs: &[rejected],
        ..TeamCheck::new(source.team)
    };
    let team_health = assert_team_alive(
        after_departure,
        [
            Seat::new(source.member, lead),
            Seat::new(&spare_id, spare),
            Seat::new(&new_author, removed),
        ],
    )
    .await;
    for window in [lead, spare, removed, disappearing] {
        super::window_has_no_input(window, pending)?;
    }
    team_health
}

pub(super) async fn run(world: &mut crate::World) -> Result<()> {
    use crate::providers;

    let available = providers::available(world.agents())?;
    let receiving_provider = super::receipt_provider(&available)?;
    let lead_provider = available
        .iter()
        .find(|provider| !std::ptr::eq(**provider, receiving_provider))
        .ok_or_else(|| io::Error::other("Message list needs two providers"))?;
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
