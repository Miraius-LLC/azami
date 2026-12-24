use super::{only_message, rows};
use crate::{Member, Result};

pub(super) async fn in_selected_team(
    member: &mut Member,
    team: &str,
    other_team: &str,
    id: &str,
) -> Result<()> {
    let selected = member
        .invoke(&["message", "read", id, "--team", team], None)
        .await?;
    let row = only_message(rows(&selected, "/result/messages")?, id)?;
    assert_eq!(row["recipient_team_id"], team, "{selected}");
    let response = member
        .invoke(
            &["message", "read", "--history", "--team", other_team],
            None,
        )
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
    let history = recipient
        .invoke(
            &["message", "read", "--history", "--team", source.team],
            None,
        )
        .await?;
    let row = only_message(rows(&history, "/result/messages")?, &id)?;
    assert_eq!(row["body"], "Read the deployment schedule.", "{history}");
    assert_eq!(row["source_member_id"], source.member, "{history}");
    let refusal = bystander
        .invoke_failure(&["message", "read", &id, "--team", source.team], None)
        .await?;
    check_private_read_refused(&refusal)?;
    println!("PASS message/read history and unrelated Member refusal");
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
            Seat::new(&lead_id, "lead", &mut lead),
            Seat::new(&reviewer_id, "reviewer", &mut reviewer),
            Seat::new(&author_id, "author", &mut author),
        ],
    )
    .await
}

fn check_private_read_refused(refusal: &serde_json::Value) -> Result<()> {
    if refusal["code"] == "message_not_found" {
        return Ok(());
    }
    Err(std::io::Error::other(format!(
        "expected a refusal for the unrelated Member's Message read: {refusal}"
    ))
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unrelated_member_must_be_refused() {
        assert!(check_private_read_refused(&json!({"code": "message_not_found"})).is_ok());
        let leaked = json!({"result": {"messages": [{"body": "Private fixture Message."}]}});
        assert!(check_private_read_refused(&leaked).is_err());
    }
}
