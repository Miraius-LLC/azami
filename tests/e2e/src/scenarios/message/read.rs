use super::{Envelope, only_message, rows};
use crate::{Member, Result};

pub(super) async fn received_once(
    recipient: &mut Member,
    envelope: &Envelope<'_>,
    id: &str,
) -> Result<()> {
    let response = recipient
        .invoke(&["message", "read", id, "--team", envelope.team], None)
        .await?;
    let row = only_message(rows(&response, "/result/messages")?, id)?;
    envelope.check(row);
    assert_eq!(row["body"], envelope.body, "{row}");
    Ok(())
}

pub(super) async fn absent_from_inbox(member: &mut Member, team: &str, id: &str) -> Result<()> {
    let response = member
        .invoke(&["message", "read", "--history", "--team", team], None)
        .await?;
    assert!(
        rows(&response, "/result/messages")?
            .iter()
            .all(|row| row["message_id"] != id),
        "{response}"
    );
    Ok(())
}

pub(super) async fn scenario(
    sender: &mut Member,
    recipient: &mut Member,
    bystander: &mut Member,
    source: &super::write::Seat<'_>,
    recipient_id: &str,
) -> Result<()> {
    let id = super::write::received_once(
        sender,
        recipient,
        &mut [bystander],
        source,
        recipient_id,
        super::write::Destination::Member(recipient_id),
        "Read the deployment schedule.",
    )
    .await?;
    let latest = recipient
        .invoke(&["message", "read", "--team", source.team], None)
        .await?;
    let latest = rows(&latest, "/result/messages")?;
    assert_eq!(latest.len(), 1, "{latest:?}");
    assert_eq!(latest[0]["message_id"], id, "{latest:?}");
    let history = recipient
        .invoke(
            &["message", "read", "--history", "--team", source.team],
            None,
        )
        .await?;
    assert_eq!(
        only_message(rows(&history, "/result/messages")?, &id)?["body"],
        "Read the deployment schedule.",
        "{history}"
    );
    let refusal = bystander
        .invoke_failure(&["message", "read", &id, "--team", source.team], None)
        .await?;
    assert_eq!(refusal["code"], "message_not_found", "{refusal}");
    println!("PASS message/read by ID, latest, history and unrelated Member refusal");
    Ok(())
}

pub(super) async fn run(world: &mut crate::World) -> Result<()> {
    use crate::{
        providers,
        team::{Seat, TeamCheck, assert_team_alive},
    };

    let available = providers::available(world.agents())?;
    let [sending, receiving, ..] = available.as_slice() else {
        return Err(std::io::Error::other("Message read needs two providers").into());
    };
    let mut lead = sending.start(world, "lead").await?;
    let mut reviewer = receiving.start(world, "reviewer").await?;
    let mut author = receiving.start(world, "author").await?;
    let super::Seating {
        team,
        lead_id,
        reviewer_id,
        author_id,
    } = super::seat_team(world, &mut lead, &mut reviewer, &mut author).await?;
    let source = super::write::Seat {
        team: &team,
        member: &lead_id,
    };
    scenario(&mut lead, &mut reviewer, &mut author, &source, &reviewer_id).await?;
    assert_team_alive(
        TeamCheck::new(&team),
        [
            Seat::new(&lead_id, &mut lead),
            Seat::new(&reviewer_id, &mut reviewer),
            Seat::new(&author_id, &mut author),
        ],
    )
    .await
}
