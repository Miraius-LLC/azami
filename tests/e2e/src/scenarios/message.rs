pub mod list;
pub mod read;
pub mod write;

use std::io;

use serde_json::Value;

use crate::{
    Member, Result,
    team::{Seat, TeamCheck, assert_team_alive},
};

fn rows<'a>(value: &'a Value, pointer: &str) -> Result<&'a [Value]> {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            io::Error::other(format!("Missing Message rows at {pointer}: {value}")).into()
        })
}

fn only_message<'a>(rows: &'a [Value], id: &str) -> Result<&'a Value> {
    let mut matching = rows.iter().filter(|row| row["message_id"] == id);
    match (matching.next(), matching.next()) {
        (Some(row), None) => Ok(row),
        _ => Err(io::Error::other(format!("Expected exactly one row for {id}: {rows:?}")).into()),
    }
}

struct Envelope<'a> {
    team: &'a str,
    sender: &'a str,
    recipient: &'a str,
    body: &'a str,
}

impl Envelope<'_> {
    fn check(&self, row: &Value) {
        assert_eq!(row["source_team_id"], self.team, "{row}");
        assert_eq!(row["source_member_id"], self.sender, "{row}");
        assert_eq!(row["recipient_team_id"], self.team, "{row}");
        assert_eq!(row["recipient_member_id"], self.recipient, "{row}");
    }
}

fn input_once(body: &str, recipient: &Member, other_windows: &[&Member]) -> Result<()> {
    let copies = recipient.check_input_count(body);
    for window in other_windows {
        window_has_no_input(window, body)?;
    }
    assert!(
        copies?,
        "Message did not reach its destination conversation: {body}"
    );
    Ok(())
}

fn window_has_no_input(member: &Member, body: &str) -> Result<()> {
    if member.has_input_line(body)? {
        return Err(
            io::Error::other(format!("Message reached an unrelated conversation: {body}")).into(),
        );
    }
    Ok(())
}

/// Common seating prerequisite for the selected Message scene.
pub async fn run(action: &str, world: &mut crate::World) -> Result<()> {
    use crate::providers::{self, HeldTurn};
    use crate::world::formation::starts_team;

    let available = providers::available(world.agents())?;
    let lead_provider = available
        .iter()
        .find(|provider| provider.holds_turn())
        .ok_or_else(|| io::Error::other("no fixture can hold a turn"))?;
    let receiving_provider = available
        .iter()
        .find(|provider| provider.defers_receipts())
        .ok_or_else(|| io::Error::other("no fixture can defer a Receipt"))?;

    let held_turn = (action == "message/write")
        .then(|| HeldTurn::new(world, "lead"))
        .transpose()?;
    let mut lead = match &held_turn {
        Some(turn) => {
            lead_provider
                .start_with(world, "lead", &turn.environment("Held turn:")?)
                .await?
        }
        None => lead_provider.start(world, "lead").await?,
    };
    let mut reviewer = receiving_provider.start(world, "reviewer").await?;
    let mut author = receiving_provider
        .start_with(
            world,
            "author",
            &[providers::defer_receipts("Held receipt:")],
        )
        .await?;
    let mut spare = if action != "message/read" {
        Some(receiving_provider.start(world, "spare").await?)
    } else {
        None
    };
    world.start_worker().await?;
    lead.await_targets(crate::counts::TEAM_WINDOWS + usize::from(spare.is_some()))
        .await?;

    let team = starts_team(&mut lead, "first-team").await?;
    let lead_id = current_seat(&mut lead, &team).await?;
    let reviewer_id = seat_at(&mut lead, &mut reviewer, &team, "reviewer").await?;
    let author_id = seat_at(&mut lead, &mut author, &team, "author").await?;
    let lead_seat = write::Seat {
        team: &team,
        member: &lead_id,
    };
    let review_seat = write::Seat {
        team: &team,
        member: &reviewer_id,
    };

    match action {
        "message/write" => {
            let [active, sequential, concurrent, receipts, held, distinct] = write::EVENTS;
            println!("EVENT BEGIN {active}");
            write::received_once(
                &mut reviewer,
                &mut lead,
                &mut [&mut author],
                &review_seat,
                &lead_id,
                write::Destination::Coordinator,
                "The launch checklist is ready while the coordinator is working.",
            )
            .await?;
            check_team(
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
                write::burst(
                    &mut reviewer,
                    &mut lead,
                    &author,
                    &review_seat,
                    &lead_id,
                    parallel,
                )
                .await?;
                check_team(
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
            write::independent_receipts(&mut lead, &mut author, &reviewer, &lead_seat, &author_id)
                .await?;
            check_team(
                &lead_seat,
                &mut lead,
                (&reviewer_id, &mut reviewer),
                (&author_id, &mut author),
                TeamCheck::new(&team),
            )
            .await?;
            println!("EVENT PASS {receipts}");

            println!("EVENT BEGIN {held}");
            let turn = held_turn
                .as_ref()
                .ok_or_else(|| io::Error::other("Missing held turn"))?;
            write::held_turn(
                turn,
                &mut reviewer,
                &mut lead,
                &mut author,
                &review_seat,
                &lead_id,
                &author_id,
            )
            .await?;
            check_team(
                &lead_seat,
                &mut lead,
                (&reviewer_id, &mut reviewer),
                (&author_id, &mut author),
                TeamCheck::new(&team),
            )
            .await?;
            println!("EVENT PASS {held}");

            println!("EVENT BEGIN {distinct}");
            let second_lead = spare
                .as_mut()
                .ok_or_else(|| io::Error::other("Missing second coordinator"))?;
            let second = starts_team(second_lead, "second-team").await?;
            let second_lead_id = current_seat(second_lead, &second).await?;
            let other_reviewer = seat_at(second_lead, &mut reviewer, &second, "reviewer").await?;
            let other_author = seat_at(second_lead, &mut author, &second, "author").await?;
            let second_seat = write::Seat {
                team: &second,
                member: &second_lead_id,
            };
            let first_body = "These review notes belong to the first Team.";
            let second_body = "These review notes belong to the second Team.";
            write::received_on_selected_team(
                &mut lead,
                &mut reviewer,
                &mut [&mut author],
                &lead_seat,
                &reviewer_id,
                &second,
                first_body,
            )
            .await?;
            write::received_on_selected_team(
                second_lead,
                &mut reviewer,
                &mut [&mut author],
                &second_seat,
                &other_reviewer,
                &team,
                second_body,
            )
            .await?;
            input_once(first_body, &reviewer, &[&lead, &author, second_lead])?;
            input_once(second_body, &reviewer, &[&lead, &author, second_lead])?;

            let neighbor = TeamCheck {
                other_windows: &[&lead],
                other_teams: &[&team],
                ..TeamCheck::new(&second)
            };
            assert_team_alive(
                neighbor,
                [
                    Seat::new(&second_lead_id, "lead", second_lead),
                    Seat::new(&other_reviewer, "reviewer", &mut reviewer),
                    Seat::new(&other_author, "author", &mut author),
                ],
            )
            .await?;
            println!("EVENT PASS {distinct}");
        }
        "message/read" => {
            read::scenario(
                &mut lead,
                &mut reviewer,
                &mut author,
                &lead_seat,
                &reviewer_id,
            )
            .await?;
            assert_team_alive(
                TeamCheck {
                    check_private_read: true,
                    ..TeamCheck::new(&team)
                },
                [
                    Seat::new(&lead_id, "lead", &mut lead),
                    Seat::new(&reviewer_id, "reviewer", &mut reviewer),
                    Seat::new(&author_id, "author", &mut author),
                ],
            )
            .await?;
        }
        "message/list" => {
            let spare = spare
                .as_mut()
                .ok_or_else(|| io::Error::other("Missing spare terminal"))?;
            list::scenario(
                &mut lead,
                &mut reviewer,
                &mut author,
                spare,
                &lead_seat,
                &reviewer_id,
                &author_id,
            )
            .await?;
        }
        _ => return Err(io::Error::other(format!("Unknown Message scene: {action}")).into()),
    }
    Ok(())
}

async fn check_team(
    source: &write::Seat<'_>,
    lead: &mut Member,
    (reviewer_id, reviewer): (&str, &mut Member),
    (author_id, author): (&str, &mut Member),
    check: TeamCheck<'_, Member>,
) -> Result<()> {
    assert_team_alive(
        check,
        [
            Seat::new(source.member, "lead", lead),
            Seat::new(reviewer_id, "reviewer", reviewer),
            Seat::new(author_id, "author", author),
        ],
    )
    .await
}

async fn current_seat(member: &mut Member, team: &str) -> Result<String> {
    let response = member
        .invoke(&["member", "show", "--team", team], None)
        .await?;
    let contexts = rows(&response, "/result/contexts")?;
    match contexts {
        [context] if context["actor"]["team_id"] == team => {
            required_string(context, "/actor/member_id")
        }
        _ => Err(io::Error::other(format!("Expected one seat in {team}: {response}")).into()),
    }
}

fn required_string(value: &Value, pointer: &str) -> Result<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other(format!("Missing value at {pointer}: {value}")).into())
}

async fn seat_at(lead: &mut Member, member: &mut Member, team: &str, role: &str) -> Result<String> {
    assign_role(lead, member, team, role, &["--new-role"]).await
}

async fn assign_role(
    lead: &mut Member,
    member: &mut Member,
    team: &str,
    role: &str,
    options: &[&str],
) -> Result<String> {
    let target = own_target(member).await?;
    let role_at_target = format!("{role}@{target}");
    let mut args = vec!["member", "add", "--team", team];
    args.extend_from_slice(options);
    args.push(&role_at_target);
    let response = lead.invoke(&args, None).await?;
    let assigned = required_string(&response, "/result/added/0/member_id")?;
    assert_eq!(current_seat(member, team).await?, assigned);
    Ok(assigned)
}

async fn own_target(member: &mut Member) -> Result<String> {
    let inventory = member.invoke(&["pane", "list"], None).await?;
    let targets = inventory_targets(&inventory)?;
    let pid_suffix = format!(" ({})", member.pid);
    let own = targets
        .iter()
        .find(|target| target["is_self"] == true)
        .or_else(|| {
            targets.iter().find(|target| {
                target["label"]
                    .as_str()
                    .is_some_and(|label| label.ends_with(&pid_suffix))
            })
        })
        .ok_or_else(|| {
            io::Error::other(format!(
                "Current terminal is missing from the inventory: {inventory}"
            ))
        })?;
    required_string(own, "/target_id")
}

fn inventory_targets(inventory: &Value) -> Result<&[Value]> {
    if inventory.pointer("/result/targets").is_some() {
        return rows(inventory, "/result/targets");
    }
    let [context] = rows(inventory, "/result/contexts")? else {
        return Err(io::Error::other("Expected one scoped terminal inventory").into());
    };
    rows(context, "/result/targets")
}
