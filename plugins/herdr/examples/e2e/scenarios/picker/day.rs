//! Walk one Team through its day in a disposable Herdr session.

use super::*;
use azami_e2e::{team::await_task_delivery, world::departure::wait_for_departure};

fn record(stage: &str, outcome: Result<()>) {
    match outcome {
        Ok(()) => println!("DAY {stage} PASS"),
        Err(error) => println!("DAY {stage} RED: {error}"),
    }
}

async fn review(host: &Session, picker: &str, expected: &str) -> Result<()> {
    keys(host, picker, &["space", "tab", "enter"]).await?;
    if let Err(error) = visible(host, picker, "--match", expected).await {
        let frame = screen(host, picker).await?;
        println!("DAY quick keys RED: {error}\n{frame}");
        if frame.contains("❯[Confirm]") {
            keys(host, picker, &["enter"]).await?;
        } else {
            if !frame.contains("→ Member") {
                keys(host, picker, &["space"]).await?;
                visible(host, picker, "--match", "→ Member").await?;
            }
            keys(host, picker, &["tab", "enter"]).await?;
        }
        visible(host, picker, "--match", expected).await?;
        println!("DAY quick keys recovered using visible role and Confirm controls");
    } else {
        println!("DAY quick keys PASS: Space, Tab, Enter all took effect");
    }
    Ok(())
}

async fn issue(lead: &mut Member, member: &str, summary: &str) -> Result<String> {
    let result = lead
        .invoke(
            &[
                "task",
                "create",
                &format!("id={member}"),
                "--summary",
                summary,
            ],
            None,
        )
        .await?;
    result["result"]["task_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other(format!("task create omitted its ID: {result}")).into())
}

async fn work(lead: &mut Member, task: &str) -> Result<serde_json::Value> {
    let listed = lead.invoke(&["task", "list", "--all"], None).await?;
    listed["result"]["contexts"][0]["result"]["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["task_id"] == task)
        .cloned()
        .ok_or_else(|| io::Error::other(format!("Task {task} absent: {listed}")).into())
}

pub(super) async fn run(
    world: &World,
    host: &Session,
    windows: &mut TeamPanes,
    provider: &Provider,
) -> Result<()> {
    const FIRST: &str = "Herdr day first Task for the added window";
    const SECOND: &str = "Herdr day second body";
    const WAITING: &str = "Herdr day Message sent while the window was closed";
    let lead = &mut windows.lead;
    let [original, added] = &mut windows.members;
    println!("DAY isolated root {}", world.root().display());
    let picker = open_picker(world, host, &lead.pane).await?;
    original.member.verify_unprompted()?;
    keys(host, &picker, &["n"]).await?;
    visible(host, &picker, "--match", "↵ apply").await?;
    host.invoke(&["pane", "send-text", &picker, "herdr-day"])
        .await?;
    visible(host, &picker, "--match", "› herdr-day▏").await?;
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "Team name herdr-day ·").await?;
    select_candidate(host, &picker, &original.label).await?;
    visible(
        host,
        &picker,
        "--regex",
        &format!("❯[^\\n]*{}[^\\n]*Unselected", original.label),
    )
    .await?;
    review(host, &picker, "Review initial seating").await?;
    original.member.verify_unprompted()?;
    println!(
        "DAY 1 review before commit:\n{}",
        screen(host, &picker).await?
    );
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "Team created").await?;
    println!("DAY 1 after commit:\n{}", screen(host, &picker).await?);
    keys(host, &picker, &["q"]).await?;
    let (team, lead_id, lead_role) = identity(&mut lead.member).await?;
    let (_, original_id, original_role) = identity(&mut original.member).await?;
    println!("DAY 1 Picker committed {team} with {lead_id} and {original_id}");

    added.member.verify_unprompted()?;
    let picker = open_picker(world, host, &lead.pane).await?;
    select_candidate(host, &picker, &added.label).await?;
    visible(
        host,
        &picker,
        "--regex",
        &format!("❯[^\\n]*{}[^\\n]*Unselected", added.label),
    )
    .await?;
    review(host, &picker, &copy("herdr-picker-add-review")?).await?;
    println!("DAY 2 Review:\n{}", screen(host, &picker).await?);
    added.member.verify_unprompted()?;
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "Seat changes applied.").await?;
    println!("DAY 2 after commit:\n{}", screen(host, &picker).await?);
    keys(host, &picker, &["q"]).await?;

    // Read the Member from the coordinator's roster to leave the added
    // conversation untouched until the first Task arrives.
    let roster = lead.member.invoke(&["team", "show", &team], None).await?;
    let members = roster["result"]["contexts"][0]["result"]["member_overview"]["members"]
        .as_array()
        .ok_or_else(|| io::Error::other("team roster omitted Members"))?;
    assert_eq!(members.len(), 3, "{roster}");
    let new_id = members
        .iter()
        .filter_map(|row| row["member_id"].as_str())
        .find(|id| *id != lead_id && *id != original_id)
        .ok_or_else(|| io::Error::other("Picker did not add the new Member"))?
        .to_owned();
    added.member.verify_unprompted()?;
    let task = issue(&mut lead.member, &new_id, FIRST).await?;
    record(
        "3 first Task and receipt",
        await_task_delivery(&mut lead.member, &added.member, &team, &task, FIRST).await,
    );
    let second = lead
        .member
        .sends_to(&format!("id={new_id}"), SECOND)
        .await?;
    record(
        "3 second Message input",
        added.member.conversation_shows_once(SECOND).await,
    );
    println!(
        "DAY 3 sender Message list {}",
        lead.member
            .invoke(&["message", "list", "--team", &team], None)
            .await?
    );
    let (_, added_id, added_role) = identity(&mut added.member).await?;
    assert_eq!(new_id, added_id);
    let before = work(&mut lead.member, &task).await?;
    println!("DAY 3 first Task {task} before caller input; second Message {second}; row {before}");

    let pane = host.workspace_pane(world.root()).await?;
    let mut fourth = Window::start(world, host, provider, "day-fourth", &pane).await?;
    lead.member.await_target_labels(&["day-fourth"]).await?;
    let change = lead
        .member
        .invoke(
            &[
                "member",
                "add",
                "--team",
                &team,
                "--new-role",
                "observer@day-fourth",
            ],
            None,
        )
        .await?;
    let (expanded_team, fourth_id, fourth_role) = identity(&mut fourth.member).await?;
    assert_eq!(expanded_team, team);
    assert_eq!(fourth_role, "observer");
    let after = work(&mut lead.member, &task).await?;
    println!("DAY 4 original Task unchanged: {}", before == after);
    println!("DAY 4 fourth Member {fourth_id}; add {change}; unchanged Task {after}");

    let new_task = issue(
        &mut lead.member,
        &fourth_id,
        "Herdr day Task on the added Role",
    )
    .await?;
    record(
        "4 Task and receipt",
        await_task_delivery(
            &mut lead.member,
            &fourth.member,
            &team,
            &new_task,
            "Herdr day Task on the added Role",
        )
        .await,
    );
    let fourth_report = fourth
        .member
        .invoke(
            &["task", "write", &new_task, "-k", "result"],
            Some("Result from the added Role."),
        )
        .await?;
    println!("DAY 4 result for new Task {new_task}: {fourth_report}");
    let japanese = super::open_picker_in(world, host, &lead.pane, "ja").await?;
    visible(host, &japanese, "--match", "席の選択").await?;
    keys(host, &japanese, &["q"]).await?;

    let origin = host.invoke(&["pane", "get", &added.pane]).await?;
    let session = origin["result"]["pane"]["agent_session"]["value"]
        .as_str()
        .ok_or_else(|| io::Error::other("Member has no conversation"))?
        .to_owned();
    let old_pane = added.pane.clone();
    let old_target = members
        .iter()
        .find(|row| row["member_id"] == new_id)
        .and_then(|row| row["seat"]["pane_id"].as_str())
        .ok_or_else(|| io::Error::other("added Member has no published seat"))?;
    let id = format!("id={added_id}");
    host.invoke(&["pane", "close", &old_pane]).await?;
    wait_for_departure(&mut lead.member, world.deadline.at(), old_target).await?;
    let pending = lead.member.sends_to(&id, WAITING).await?;
    let pane = host.workspace_pane(world.root()).await?;
    let label = "day-resumed";
    let mut resumed = host
        .resume_real_claude(world, provider, &added.label, &pane, &session)
        .await?;
    host.invoke(&["pane", "rename", &pane, label]).await?;
    lead.member.await_target_labels(&[label]).await?;
    assert_ne!(old_pane, pane);
    let resumed_pane = host.invoke(&["pane", "get", &pane]).await?;
    println!("DAY 5 original window {origin}; resumed window {resumed_pane}");
    record(
        "5 queued Message before typing",
        resumed.conversation_shows_once(WAITING).await,
    );
    println!(
        "DAY 5 sender Message list {}",
        lead.member
            .invoke(&["message", "list", "--team", &team], None)
            .await?
    );
    if let Err(error) = identity(&mut resumed).await {
        println!("DAY 5 automatic seat recovery RED: {error}; trying documented Member move");
        lead.member
            .invoke(&["member", "move", &added_id, label], None)
            .await?;
    }
    assert_eq!(
        identity(&mut resumed).await?,
        (team.clone(), added_id.clone(), added_role.clone())
    );
    let progress = resumed
        .invoke(
            &["task", "write", &task, "-k", "progress"],
            Some("Original Task continues after Herdr resume."),
        )
        .await?;
    println!(
        "DAY 5 {old_pane} -> {pane}, {session}, original Member {added_id}, pending Message {pending}; progress {progress}"
    );

    let liveness = assert_team_alive(
        TeamCheck::new(&team),
        [
            Seat::new(&lead_id, &lead_role, &mut lead.member),
            Seat::new(&original_id, &original_role, &mut original.member),
            Seat::new(&added_id, &added_role, &mut resumed),
            Seat::new(&fourth_id, &fourth_role, &mut fourth.member),
        ],
    )
    .await;
    record("6 common Team check", liveness);
    for (id, actor) in [(&task, &mut resumed), (&new_task, &mut fourth.member)] {
        if id == &task {
            let result = actor
                .invoke(
                    &["task", "write", id, "-k", "result"],
                    Some("Result from the resumed Member."),
                )
                .await?;
            println!("DAY 5 Result for {id}: {result}");
        }
        lead.member.invoke(&["task", "close", id], None).await?;
    }
    let picker = open_picker(world, host, &lead.pane).await?;
    keys(host, &picker, &["d", "tab"]).await?;
    visible(host, &picker, "--match", "❯[Confirm]").await?;
    keys(host, &picker, &["right", "enter"]).await?;
    visible(host, &picker, "--match", "Review Team closure").await?;
    println!("DAY 6 Review:\n{}", screen(host, &picker).await?);
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "Team closed").await?;
    keys(host, &picker, &["q"]).await?;
    let refused = resumed
        .invoke_failure(
            &["task", "write", &task, "-k", "progress", "--team", &team],
            Some("Closed Team must not accept a report."),
        )
        .await?;
    let hidden = resumed
        .invoke_failure(&["task", "list", "--team", &team], None)
        .await?;
    println!("DAY 6 Team {team} closed; Report refusal {refused}; list refusal {hidden}");
    Ok(())
}
