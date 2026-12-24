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
    check_private_read_refused(&refusal)?;
    println!("PASS message/read by ID, latest, history and unrelated Member refusal");
    Ok(())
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
