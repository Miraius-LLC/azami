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
    let (mut lead, lead_turn) = start_inbox_member(world, sending, "lead").await?;
    let (mut reviewer, reviewer_turn) = start_inbox_member(world, receiving, "reviewer").await?;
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
    let mut waiting = Vec::new();
    if let Some(turn) = reviewer_turn {
        waiting.push(
            read_during_held_turn(&mut lead, &mut reviewer, &team, &reviewer_id, turn.as_ref())
                .await?,
        );
    }
    if let Some(turn) = lead_turn {
        // Finish the Team creation notice before holding the two test Messages.
        let inbox = lead.invoke(&["message", "read", "--history"], None).await?;
        let [formation] = rows(&inbox, "/result/messages")? else {
            return Err(std::io::Error::other(format!(
                "Expected the initial Formation Message: {inbox}"
            ))
            .into());
        };
        assert_eq!(formation["source_mode"], "operator", "{inbox}");
        super::await_message_input(
            &lead,
            formation["body"]
                .as_str()
                .ok_or_else(|| std::io::Error::other("Missing Formation Message body"))?,
        )
        .await?;
        // A steer is reconciled from history after its active turn ends.
        turn.finish_active_turn().await?;
        // Transcript input can precede the Server's confirmation of the notice.
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            loop {
                let shown = lead.invoke_text(&["member", "show"], "en", None).await?;
                match shown["stderr"].as_str() {
                    Some("") => return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(()),
                    Some(
                        "Receipt is unconfirmed for 1 Message. Use azami message read --history to read it.\n",
                    ) => {}
                    _ => {
                        return Err(std::io::Error::other(format!(
                            "Unexpected Formation notice state: {shown}"
                        ))
                        .into());
                    }
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .map_err(|_| {
            std::io::Error::other(
                "Formation input was visible but its confirmation did not clear the hint",
            )
        })??;
        turn.begin_held_turn().await?;
        waiting.push(
            read_during_held_turn(&mut reviewer, &mut lead, &team, &lead_id, turn.as_ref()).await?,
        );
    }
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
    if world.agents() == crate::world::AgentMode::Substitute {
        let output = reviewer
            .invoke_text(&["member", "show"], "en", None)
            .await?;
        assert_eq!(
            output["stderr"], "",
            "A received Message must not count: {output}"
        );
        println!("INBOX_AFTER_INPUT quiet");
    }
    for (output, japanese, history) in waiting {
        let signal = crate::trace::Signal::begin("waiting inbox hint");
        let line = output["stderr"].as_str().unwrap_or_default().lines().last();
        let expected =
            "Receipt is unconfirmed for 2 Messages. Use azami message read --history to read them.";
        if line != Some(expected) {
            signal.product_failed(
                "readable Messages were queued but the final hint had the wrong count",
            );
            return Err(std::io::Error::other(format!("Expected {expected}: {output}")).into());
        }
        let ja = japanese["stderr"]
            .as_str()
            .unwrap_or_default()
            .lines()
            .last();
        assert_eq!(
            ja,
            Some(
                "受け取りを確認できていない便りが 2 通あります。本文は azami message read --history で読めます。"
            ),
            "{japanese}"
        );
        assert_eq!(
            history["stdout"].as_str().unwrap_or_default().lines()
                .filter(|line| *line == "If a Message with the same number enters the conversation later, it is the same Message.")
                .count(), 1, "{history}",
        );
        println!("INBOX_HINT_EN {}", line.unwrap_or_default());
        println!("INBOX_HINT_JA {}", ja.unwrap_or_default());
        println!(
            "INBOX_HISTORY_EN {}",
            history["stdout"]
                .as_str()
                .unwrap_or_default()
                .lines()
                .last()
                .unwrap_or_default()
        );
        signal.seen("the final line points to the readable inbox");
    }
    Ok(())
}

const HELD_PREFIX: &str = "Waiting inbox:";

async fn start_inbox_member(
    world: &crate::World,
    provider: &crate::providers::Provider,
    name: &str,
) -> Result<(Member, Option<Box<dyn crate::providers::HeldTurn>>)> {
    if world.agents() == crate::world::AgentMode::Substitute && provider.holds_turn() {
        let (member, turn) = provider
            .start_with_held_turn(world, name, HELD_PREFIX)
            .await?;
        Ok((member, Some(turn)))
    } else {
        Ok((provider.start(world, name).await?, None))
    }
}

async fn read_during_held_turn(
    lead: &mut Member,
    reviewer: &mut Member,
    team: &str,
    reviewer_id: &str,
    turn: &dyn crate::providers::HeldTurn,
) -> Result<(serde_json::Value, serde_json::Value, serde_json::Value)> {
    let show = ["member", "show"];
    let initial = reviewer.invoke_text(&show, "en", None).await?;
    assert_eq!(initial["stderr"], "", "{initial}");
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

    let output = reviewer.invoke_text(&show, "en", None).await?;
    let japanese = reviewer.invoke_text(&show, "ja", None).await?;
    let json = reviewer.cli_response(&show, None).await?;
    crate::world::successful_cli_output(&show, &json)?;
    assert_eq!(json["stderr"], "", "{json}");
    let latest = reviewer.invoke(&["message", "read"], None).await?;
    let [row] = rows(&latest, "/result/messages")? else {
        return Err(std::io::Error::other(format!("Expected one latest Message: {latest}")).into());
    };
    assert_eq!(row["body"], bodies[1], "{latest}");
    let history = reviewer
        .invoke_text(&["message", "read", "--history"], "en", None)
        .await?;
    let stdout = history["stdout"].as_str().unwrap_or_default();
    for body in bodies {
        assert!(stdout.lines().any(|line| line == body), "{history}");
        super::window_has_no_input(reviewer, body)?;
    }
    eprintln!(
        "WAITING_INBOX: initial count matched, JSON silent, latest returned one, history returned both before pickup"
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
    Ok((output, japanese, history))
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
