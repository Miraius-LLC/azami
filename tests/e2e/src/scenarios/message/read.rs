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
        world::AgentMode,
    };

    let available = providers::available(world.agents())?;
    let [sending, receiving, ..] = available.as_slice() else {
        return Err(std::io::Error::other("Message read needs two providers").into());
    };
    let mut lead = sending.start(world, "lead").await?;
    let (mut reviewer, turn) = if world.agents() == AgentMode::Substitute && receiving.holds_turn()
    {
        let (reviewer, turn) = receiving
            .start_with_held_turn(world, "reviewer", HELD_PREFIX)
            .await?;
        (reviewer, Some(turn))
    } else {
        (receiving.start(world, "reviewer").await?, None)
    };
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
    let waiting = if let Some(turn) = turn {
        Some(
            read_during_held_turn(&mut lead, &mut reviewer, &team, &reviewer_id, turn.as_ref())
                .await?,
        )
    } else {
        None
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
    .await?;
    if let Some(output) = waiting {
        let signal = crate::trace::Signal::begin("waiting inbox hint");
        let line = output["stderr"].as_str().unwrap_or_default().lines().last();
        if line
            != Some("You have 2 unread Messages. Use azami message read --history to read them.")
        {
            signal
                .product_failed("two readable Messages were queued but the final hint was missing");
            return Err(
                std::io::Error::other(format!("Expected the two-Message hint: {output}")).into(),
            );
        }
        signal.seen("the final line points to the readable inbox");
    }
    Ok(())
}

const HELD_PREFIX: &str = "Waiting inbox:";

async fn read_during_held_turn(
    lead: &mut Member,
    reviewer: &mut Member,
    team: &str,
    reviewer_id: &str,
    turn: &dyn crate::providers::HeldTurn,
) -> Result<serde_json::Value> {
    let show = ["member", "show"];
    let empty = reviewer.invoke_text(&show).await?;
    assert_eq!(empty["stderr"], "", "{empty}");
    let target = format!("id={reviewer_id}");
    let bodies = [
        "Waiting inbox: Pause the deployment.",
        "Waiting inbox: Use the revised checklist.",
    ];
    for body in bodies {
        lead.invoke(
            &["message", "write", "member", &target, "--team", team],
            Some(body),
        )
        .await?;
        let queued = turn.wait_for_queue().await?;
        assert!(queued.lines().any(|line| line == body), "{queued}");
        super::window_has_no_input(reviewer, body)?;
    }

    let output = reviewer.invoke_text(&show).await?;
    let json = reviewer.cli_response(&show, None).await?;
    crate::world::successful_cli_output(&show, &json)?;
    assert_eq!(json["stderr"], "", "{json}");
    let latest = reviewer.invoke(&["message", "read"], None).await?;
    let [row] = rows(&latest, "/result/messages")? else {
        return Err(std::io::Error::other(format!("Expected one latest Message: {latest}")).into());
    };
    assert_eq!(row["body"], bodies[1], "{latest}");
    let history = reviewer
        .invoke_text(&["message", "read", "--history"])
        .await?;
    let stdout = history["stdout"].as_str().unwrap_or_default();
    for body in bodies {
        assert!(stdout.lines().any(|line| line == body), "{history}");
        super::window_has_no_input(reviewer, body)?;
    }
    eprintln!(
        "WAITING_INBOX: zero and JSON silent, latest returned one, history returned both before pickup"
    );

    turn.release().await?;
    for body in bodies {
        super::await_message_input(reviewer, body).await?;
        let input = reviewer
            .inputs()?
            .into_iter()
            .find(|input| {
                super::message_payload(crate::providers::input_body(reviewer, input))
                    .is_some_and(|(actual, _)| actual == body)
            })
            .ok_or_else(|| std::io::Error::other("Missing released Message"))?;
        let (_, reference) = super::message_payload(crate::providers::input_body(reviewer, &input))
            .ok_or_else(|| std::io::Error::other("Missing delivery reference"))?;
        assert!(
            stdout
                .lines()
                .any(|line| line.split_whitespace().next() == Some(reference)),
            "{history}"
        );
    }
    Ok(output)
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
