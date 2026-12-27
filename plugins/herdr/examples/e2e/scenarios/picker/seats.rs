//! Edit the Team's seats using the Picker's visible keyboard controls.

use super::*;
use std::time::Duration;
use tokio::time::Instant;

const TEAM: &str = "picker-cycle";

pub(crate) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
    cli: bool,
) -> Result<()> {
    let lead = providers
        .first()
        .ok_or_else(|| io::Error::other("missing Picker provider"))?;
    let member = providers.get(1).unwrap_or(lead);
    use azami_e2e::{providers::HostedCodexStart, world::AgentMode};

    let mut world = match AgentMode::selected()? {
        AgentMode::Substitute => World::start(binary, peer).await?,
        AgentMode::Real => World::start_real(binary, peer).await?,
    };
    init_repository(&world).await?;
    let mut host = Session::start(herdr, &world).await?;
    if !cli {
        host = host.with_codex_start(HostedCodexStart::New);
    }
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut windows = TeamPanes::start(&world, &host, "seat-cycle", lead, member).await?;
    let result = if cli {
        exercise_cli(&world, &host, &mut windows).await
    } else {
        exercise(&world, &host, &mut windows).await
    };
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
    visible(host, &picker, "--match", "space role").await?;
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
    let cancellation = "Release the occupied seat";
    lead.member
        .invoke(&["task", "cancel", task, "--reason", cancellation], None)
        .await?;
    let notice = Signal::begin("Cancellation notice received before changing seats");
    first.member.await_input_line(cancellation).await?;
    tokio::time::timeout_at(
        world.deadline.min(Instant::now() + Duration::from_secs(8)),
        async {
            loop {
                let roster = lead.member.invoke(&["team", "show", &team], None).await?;
                let notices = roster["result"]["contexts"][0]["result"]["cancellation_notices"]
                    .as_array()
                    .ok_or_else(|| io::Error::other("team show omitted cancellation notices"))?;
                if notices.iter().any(|entry| {
                    entry["task_id"] == task
                        && matches!(entry["state"].as_str(), Some("received" | "turn_started"))
                }) {
                    return Result::Ok(());
                }
                tokio::task::yield_now().await;
            }
        },
    )
    .await??;
    notice.seen("The old conversation contains the notice and the Ledger has its Receipt");

    let picker = open_picker(world, host, &lead.pane).await?;
    select_candidate(host, &picker, &first.label).await?;
    visible(host, &picker, "--match", "space role").await?;
    keys(host, &picker, &["space"]).await?;
    visible(host, &picker, "--match", "→ Unselected").await?;
    select_candidate(host, &picker, &second.label).await?;
    keys(host, &picker, &["space", "enter"]).await?;
    visible(host, &picker, "--match", "→ Member").await?;
    println!("Picker seat draft:\n{}", screen(host, &picker).await?);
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
    visible(host, &picker, "--match", "space role").await?;
    keys(host, &picker, &["space"]).await?;
    visible(host, &picker, "--match", "→ Unselected").await?;
    keys(host, &picker, &["space"]).await?;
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
    for (new_role, guide, window) in [
        (member_role.as_str(), "member", &mut lead.member),
        ("lead", "coordinator", &mut second.member),
    ] {
        let role_notices = role_notices(window, &team).await?;
        println!(
            "Picker coordinator exchange notices for new Role {new_role}: {}",
            role_notices.len()
        );
        if let [body] = role_notices.as_slice() {
            verify_notice(window, body, TEAM, new_role, guide).await?;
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
    println!("Picker disband action:\n{}", screen(host, &picker).await?);
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "Review Team closure").await?;
    keys(host, &picker, &["enter"]).await?;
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

async fn exercise_cli(world: &World, host: &Session, windows: &mut TeamPanes) -> Result<()> {
    use azami_e2e::world::departure::wait_for_departure;

    const NAME: &str = "cli-role-exchange";
    let lead = &mut windows.lead;
    let [first, next] = &mut windows.members;
    let picker = open_picker(world, host, &lead.pane).await?;
    create(host, &picker, &first.label, NAME).await?;
    let (team, lead_id, lead_role) = identity(&mut lead.member).await?;
    let (_, member_id, member_role) = identity(&mut first.member).await?;
    let welcome = first
        .member
        .invoke(&["message", "read", "--history", "--team", &team], None)
        .await?;
    let body = welcome["result"]["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["body"].as_str())
        .find(|body| body.contains("You joined Team"))
        .ok_or_else(|| io::Error::other("The original Member welcome was not registered"))?;
    first.member.conversation_shows_once(body).await?;
    lead.member
        .invoke(
            &[
                "member",
                "move",
                &lead_id,
                &member_id,
                "--role",
                &member_role,
                "--role",
                &lead_role,
            ],
            None,
        )
        .await?;
    assert_eq!(
        identity(&mut lead.member).await?,
        (team.clone(), lead_id.clone(), member_role.clone())
    );
    assert_eq!(
        identity(&mut first.member).await?,
        (team.clone(), member_id.clone(), lead_role.clone())
    );
    let mut old_notice = String::new();
    for (role, guide, window) in [
        (&member_role, "member", &mut lead.member),
        (&lead_role, "coordinator", &mut first.member),
    ] {
        let notices = role_notices(window, &team).await?;
        let [body] = notices.as_slice() else {
            return Err(io::Error::other(format!(
                "CLI Role {role} received {} notices",
                notices.len()
            ))
            .into());
        };
        verify_notice(window, body, NAME, role, guide).await?;
        if guide == "member" {
            old_notice = body.clone();
        }
    }
    host.invoke(&["pane", "close", &lead.pane]).await?;
    wait_for_departure(&mut first.member, world.deadline, &lead.pane).await?;
    let target = first
        .member
        .await_adapter_seating_target(&next.pane)
        .await?;
    first
        .member
        .invoke(&["member", "move", &lead_id, &target], None)
        .await?;
    assert_eq!(
        identity(&mut next.member).await?,
        (team.clone(), lead_id.clone(), member_role.clone())
    );
    assert_eq!(
        role_notices(&mut next.member, &team).await?,
        [old_notice.clone()]
    );
    assert!(!next.member.has_input_line(&old_notice)?);
    assert_eq!(role_notices(&mut first.member, &team).await?.len(), 1);
    println!("CLI Role exchange delivered once to both Members; window-only move wrote no notice");
    assert_team_alive(
        TeamCheck::new(&team),
        [
            Seat::new(&member_id, &lead_role, &mut first.member),
            Seat::new(&lead_id, &member_role, &mut next.member),
        ],
    )
    .await
}

async fn role_notices(window: &mut Member, team: &str) -> Result<Vec<String>> {
    let history = window
        .invoke(&["message", "read", "--history", "--team", team], None)
        .await?;
    Ok(history["result"]["messages"]
        .as_array()
        .ok_or_else(|| io::Error::other("message history omitted messages"))?
        .iter()
        .filter_map(|message| message["body"].as_str())
        .filter(|body| body.contains("Your role changed to "))
        .map(str::to_owned)
        .collect())
}

async fn verify_notice(
    window: &Member,
    body: &str,
    team: &str,
    role: &str,
    guide: &str,
) -> Result<()> {
    let expected =
        format!("Your role changed to {role} in Team {team}. Use azami skills read {guide}.");
    if !body.contains(&expected) {
        return Err(io::Error::other(format!("Role notice did not contain {expected:?}")).into());
    }
    window.conversation_shows_once(body).await
}

async fn create(host: &Session, picker: &str, member: &str, name: &str) -> Result<()> {
    keys(host, picker, &["n"]).await?;
    visible(host, picker, "--match", "↵ apply").await?;
    host.invoke(&["pane", "send-text", picker, name]).await?;
    visible(host, picker, "--match", &format!("› {name}▏")).await?;
    keys(host, picker, &["enter"]).await?;
    visible(host, picker, "--match", &format!("Team name {name} ·")).await?;
    select_candidate(host, picker, member).await?;
    visible(
        host,
        picker,
        "--regex",
        &format!("❯[^\\n]*{member}[^\\n]*Unselected"),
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

pub(crate) async fn create_from_shell(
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
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let shell = host.workspace_pane(world.root()).await?;
    host.invoke(&["pane", "rename", &shell, "formation-shell"])
        .await?;
    let ready = split(&host, &shell).await?;
    let late = split(&host, &ready).await?;
    let earlier = split(&host, &late).await?;
    host.invoke(&["pane", "rename", &late, "formation-late"])
        .await?;
    let mut coordinator =
        Window::start(&world, &host, lead, "formation-coordinator", &ready).await?;
    coordinator
        .member
        .await_adapter_seating_target(&ready)
        .await?;
    let mut earlier = Window::start(&world, &host, member, "formation-member", &earlier).await?;
    earlier
        .member
        .await_adapter_seating_target(&earlier.pane)
        .await?;

    let result = async {
        let picker = open_picker(&world, &host, &shell).await?;
        visible(
            &host,
            &picker,
            "--regex",
            r"formation-coordinator[^\n]*Unselected",
        )
        .await?;
        select_candidate(&host, &picker, "formation-shell").await?;
        visible(
            &host,
            &picker,
            "--match",
            "No agent is running in this window.",
        )
        .await?;
        select_candidate(&host, &picker, "formation-coordinator").await?;
        keys(&host, &picker, &["c"]).await?;
        visible(
            &host,
            &picker,
            "--regex",
            r"formation-coordinator[^\n]*→ Coordinator",
        )
        .await?;
        select_candidate(&host, &picker, "formation-late").await?;
        visible(
            &host,
            &picker,
            "--regex",
            r"❯[^\n]*formation-late[^\n]*No agent",
        )
        .await?;

        // Publish the agent only after Picker has displayed the window as a shell.
        let mut late = Window::start(&world, &host, member, "formation-late", &late).await?;
        late.member.await_adapter_seating_target(&late.pane).await?;
        visible(
            &host,
            &picker,
            "--regex",
            r"❯[^\n]*formation-late[^\n]*Unselected",
        )
        .await?;
        let frame = screen(&host, &picker).await?;
        assert!(
            frame
                .lines()
                .any(|line| line.contains("formation-shell") && line.contains("No agent")),
            "{frame}"
        );
        assert!(
            frame.lines().any(
                |line| line.contains("formation-coordinator") && line.contains("→ Coordinator")
            ),
            "{frame}"
        );

        for window in [&earlier, &late] {
            select_candidate(&host, &picker, &window.label).await?;
            keys(&host, &picker, &["space"]).await?;
            visible(
                &host,
                &picker,
                "--regex",
                &format!(r"❯[^\n]*{}[^\n]*→ Member", window.label),
            )
            .await?;
        }

        keys(&host, &picker, &["n"]).await?;
        visible(&host, &picker, "--match", "↵ apply").await?;
        host.invoke(&["pane", "send-text", &picker, "created-from-shell"])
            .await?;
        visible(&host, &picker, "--match", "› created-from-shell▏").await?;
        keys(&host, &picker, &["enter", "tab", "enter"]).await?;
        visible(&host, &picker, "--match", "Review initial seating").await?;
        keys(&host, &picker, &["enter"]).await?;
        visible(&host, &picker, "--match", "Team created").await?;
        let (team, coordinator_id, role) = identity(&mut coordinator.member).await?;
        assert_eq!(role, "lead");
        let history = coordinator
            .member
            .invoke(&["message", "read", "--history", "--team", &team], None)
            .await?;
        let notice = history["result"]["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["body"].as_str())
            .find(|body| body.contains("created-from-shell"))
            .ok_or_else(|| {
                io::Error::other("formation notice missing for the selected coordinator")
            })?;
        coordinator.member.conversation_shows_once(notice).await?;

        keys(&host, &picker, &["q"]).await?;
        let picker = open_picker(&world, &host, &shell).await?;
        visible(&host, &picker, "--match", "Picker").await?;
        keys(&host, &picker, &["left", "left"]).await?;
        visible(&host, &picker, "--match", "Active Teams").await?;
        visible(&host, &picker, "--match", "created-from-shell").await?;

        let (_, earlier_id, earlier_role) = identity(&mut earlier.member).await?;
        let (_, late_id, late_role) = identity(&mut late.member).await?;
        assert_team_alive(
            TeamCheck::new(&team),
            [
                Seat::new(&coordinator_id, &role, &mut coordinator.member),
                Seat::new(&earlier_id, &earlier_role, &mut earlier.member),
                Seat::new(&late_id, &late_role, &mut late.member),
            ],
        )
        .await?;

        coordinator
            .member
            .invoke(&["team", "close", &team], None)
            .await?;
        assert!(screen(&host, &picker).await?.contains("created-from-shell"));
        let _origin = Window::start(&world, &host, lead, "formation-shell", &shell).await?;

        // Teams was opened as a shell. Keep this tab open and wait for the
        // same popup to load the first page under the new conversation.
        visible(
            &host,
            &picker,
            "--match",
            "No active Teams in this directory.",
        )
        .await?;
        assert!(!screen(&host, &picker).await?.contains("created-from-shell"));
        keys(&host, &picker, &["left"]).await?;
        visible(
            &host,
            &picker,
            "--regex",
            r"formation-shell[^\n]*→ Coordinator",
        )
        .await
    }
    .await;
    result
        .and(host.stop().await.map_err(Into::into))
        .and(world.finish().await)
}
