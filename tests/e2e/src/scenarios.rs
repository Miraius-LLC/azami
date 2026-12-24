use std::io;

use crate::{Member, Result};

pub async fn seating_and_messages(a: &mut Member, b: &mut Member) -> Result<()> {
    eprintln!("A inventory: {}", a.invoke(&["pane", "list"], None).await?);
    eprintln!("B inventory: {}", b.invoke(&["pane", "list"], None).await?);
    let team = starts_team(a, "example").await?;
    println!("PASS starts_team");
    let reviewer = adds(a, b, &team).await?;
    println!("PASS adds");
    let incoming = "Message for the new Member.";
    let outgoing = "Reply from the new Member.";
    let first = a.sends_to(&reviewer, incoming).await?;
    b.conversation_shows_once(incoming).await?;
    reads(b, &first, incoming).await?;
    let second = b.sends_to("lead", outgoing).await?;
    a.conversation_shows_once(outgoing).await?;
    reads(a, &second, outgoing).await?;
    assert!(b.check_input_count(incoming)?);
    assert!(a.check_input_count(outgoing)?);
    println!("PASS bidirectional conversation delivery and read");
    a.invoke(&["member", "delete", &reviewer, "--team", &team], None)
        .await?;
    let report = b.invoke(&["member", "show"], None).await?;
    assert!(!report.to_string().contains(&reviewer), "{report}");
    println!("PASS member delete");
    Ok(())
}

async fn starts_team(a: &mut Member, name: &str) -> Result<String> {
    let response = a.invoke(&["team", "create", name], None).await?;
    let id = response["result"]["team_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("Missing Team ID: {response}")))?;
    let seat = a.invoke(&["member", "show", "--team", id], None).await?;
    assert!(seat.to_string().contains("lead"), "{seat}");
    Ok(id.to_owned())
}

async fn adds(a: &mut Member, b: &mut Member, team: &str) -> Result<String> {
    let response = a
        .invoke(
            &["member", "add", "--team", team, "--new-role", "reviewer"],
            None,
        )
        .await?;
    let id = response["result"]["added"][0]["member_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("Missing new Member ID: {response}")))?;
    for member in [a, b] {
        let listed = member
            .invoke(&["member", "list", "--team", team], None)
            .await?;
        assert!(listed.to_string().contains(id), "{listed}");
    }
    Ok(id.into())
}

async fn reads(member: &mut Member, id: &str, body: &str) -> Result<()> {
    let report = member.invoke(&["message", "read", id], None).await?;
    assert_eq!(report["result"]["messages"][0]["body"], body, "{report}");
    Ok(())
}
