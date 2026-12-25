//! Edit the Team's seats using the Picker's visible keyboard controls.

use super::*;

const TEAM: &str = "picker-cycle";

pub(crate) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    let lead = providers
        .first()
        .ok_or_else(|| io::Error::other("missing Picker provider"))?;
    let member = providers.get(1).unwrap_or(lead);
    let mut world = World::start(binary, peer).await?;
    init_repository(&world).await?;
    let host = Session::start(herdr, world.root(), world.deadline).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut windows = TeamPanes::start(&world, &host, "seat-cycle", lead, member).await?;
    let result = exercise(&world, &host, &mut windows).await;
    result
        .and(host.stop().await.map_err(Into::into))
        .and(world.finish().await)
}

async fn exercise(world: &World, host: &Session, windows: &mut TeamPanes) -> Result<()> {
    let lead = &mut windows.lead;
    let [first, second] = &mut windows.members;
    let picker = open_picker(world, host, &lead.pane).await?;
    visible(host, &picker, "--match", "Actions").await?;
    create(host, &picker, &first.label, TEAM).await?;
    let (team, lead_id, _) = identity(&mut lead.member).await?;
    let (_, first_id, _) = identity(&mut first.member).await?;

    let task = lead
        .member
        .invoke(
            &[
                "task",
                "create",
                &first_id,
                "--summary",
                "Keep the occupied seat",
            ],
            None,
        )
        .await?;
    let task = task["result"]["task_id"]
        .as_str()
        .ok_or_else(|| io::Error::other("task create omitted the ID"))?;
    let picker = open_picker(world, host, &lead.pane).await?;
    select_candidate(host, &picker, &first.label).await?;
    keys(host, &picker, &["space"]).await?;
    visible(host, &picker, "--match", "unfinished Tasks").await?;
    assert_eq!(identity(&mut first.member).await?.1, first_id);
    keys(host, &picker, &["q"]).await?;
    azami_e2e::team::await_task_delivery(
        &mut lead.member,
        &first.member,
        &team,
        task,
        "Keep the occupied seat",
    )
    .await?;
    lead.member.invoke(&["task", "cancel", task], None).await?;

    let picker = open_picker(world, host, &lead.pane).await?;
    select_candidate(host, &picker, &first.label).await?;
    keys(host, &picker, &["space"]).await?;
    visible(host, &picker, "--match", "→ Remove").await?;
    select_candidate(host, &picker, &second.label).await?;
    keys(host, &picker, &["space", "enter"]).await?;
    visible(host, &picker, "--match", "→ Member").await?;
    assert_eq!(identity(&mut first.member).await?.1, first_id);
    keys(host, &picker, &["tab", "enter"]).await?;
    visible(host, &picker, "--match", "Review seat changes").await?;
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "Seat changes applied.").await?;
    let (_, second_id, member_role) = identity(&mut second.member).await?;
    let roster = lead.member.invoke(&["team", "show", &team], None).await?;
    let members = roster["result"]["contexts"][0]["result"]["member_overview"]["members"]
        .as_array()
        .ok_or_else(|| io::Error::other(format!("team show omitted members: {roster}")))?;
    assert_eq!(members.len(), 2, "{roster}");
    assert!(members.iter().all(|member| member["member_id"] != first_id));
    keys(host, &picker, &["q"]).await?;

    let picker = open_picker(world, host, &lead.pane).await?;
    select_candidate(host, &picker, &second.label).await?;
    keys(host, &picker, &["space", "space"]).await?;
    visible(host, &picker, "--match", "→ Coordinator").await?;
    keys(host, &picker, &["tab", "enter", "enter"]).await?;
    visible(host, &picker, "--match", "Seat changes applied.").await?;
    assert_eq!(
        identity(&mut lead.member).await?,
        (team.clone(), lead_id, member_role.clone())
    );
    assert_eq!(
        identity(&mut second.member).await?,
        (team.clone(), second_id, "lead".into())
    );
    let notice = Signal::begin("Both exchanged Members receive their new Role once");
    let mut notice_counts = Vec::new();
    let mut matching_roles = 0;
    for (new_role, window) in [
        (member_role.as_str(), &mut lead.member),
        ("lead", &mut second.member),
    ] {
        let history = window
            .invoke(&["message", "read", "--history", "--team", &team], None)
            .await?;
        let role_notices = history["result"]["messages"]
            .as_array()
            .ok_or_else(|| io::Error::other("message history omitted messages"))?
            .iter()
            .filter_map(|message| message["body"].as_str())
            .filter(|body| body.contains("Your role changed to "))
            .collect::<Vec<_>>();
        println!(
            "Picker coordinator exchange notices for new Role {new_role}: {}",
            role_notices.len()
        );
        if let [body] = role_notices.as_slice()
            && body.contains(&format!("Your role changed to {new_role} in Team {TEAM}."))
        {
            window.conversation_shows_once(body).await?;
            matching_roles += 1;
        }
        notice_counts.push(role_notices.len());
    }
    keys(host, &picker, &["q"]).await?;

    let picker = open_picker(world, host, &second.pane).await?;
    visible(host, &picker, "--match", "Team picker-cycle").await?;
    keys(host, &picker, &["d", "tab"]).await?;
    visible(host, &picker, "--match", "❯[Confirm]").await?;
    keys(host, &picker, &["right"]).await?;
    visible(host, &picker, "--match", "❯[Disband Team]").await?;
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "Review Team closure").await?;
    keys(host, &picker, &["c"]).await?;
    visible(host, &picker, "--match", "Team closed").await?;
    keys(host, &picker, &["q"]).await?;
    keys(host, &picker, &["q"]).await?;

    let picker = open_picker(world, host, &lead.pane).await?;
    create(host, &picker, &first.label, "picker-cycle-again").await?;
    let (new_team, lead_id, lead_role) = identity(&mut lead.member).await?;
    let (_, member_id, member_role) = identity(&mut first.member).await?;
    assert_team_alive(
        TeamCheck::new(&new_team),
        [
            Seat::new(&lead_id, &lead_role, &mut lead.member),
            Seat::new(&member_id, &member_role, &mut first.member),
        ],
    )
    .await?;
    if notice_counts != [1, 1] || matching_roles != 2 {
        notice.missing();
        return Err(io::Error::other(format!(
            "Expected one Role exchange notice per Member, observed {notice_counts:?} and {matching_roles} with the expected Role"
        ))
        .into());
    }
    notice.seen("Both Members received a Role exchange notice");
    Ok(())
}

async fn create(host: &Session, picker: &str, member: &str, name: &str) -> Result<()> {
    keys(host, picker, &["n"]).await?;
    host.invoke(&["pane", "send-text", picker, name]).await?;
    keys(host, picker, &["enter"]).await?;
    select_candidate(host, picker, member).await?;
    visible(
        host,
        picker,
        "--regex",
        &format!("❯[^\\n]*{member}[^\\n]*Ready"),
    )
    .await?;
    keys(host, picker, &["space", "tab", "enter"]).await?;
    visible(host, picker, "--match", "Review initial seating").await?;
    keys(host, picker, &["enter"]).await?;
    visible(host, picker, "--match", "Team created").await?;
    keys(host, picker, &["q"]).await
}

async fn keys(host: &Session, picker: &str, keys: &[&str]) -> Result<()> {
    let mut args = vec!["pane", "send-keys", picker];
    args.extend_from_slice(keys);
    host.invoke(&args).await?;
    Ok(())
}

async fn identity(member: &mut Member) -> Result<(String, String, String)> {
    let shown = member.invoke(&["member", "show"], None).await?;
    let context = &shown["result"]["contexts"][0];
    let actor = &context["actor"];
    let field = |key: &str| {
        actor[key]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other(format!("member show omitted {key}: {shown}")))
    };
    let member = field("member_id")?;
    let role = context["result"]["member_overview"]["members"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["member_id"] == member)
        .and_then(|row| row["role_id"].as_str())
        .ok_or_else(|| io::Error::other("member show omitted the current Role"))?;
    Ok((field("team_id")?, member, role.into()))
}
