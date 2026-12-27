//! Form a Team from an opening window that has not received its first input.

use azami_e2e::{providers::HostedCodexStart, world::AgentMode};

use super::{
    Provider, Result, Seat, Session, TeamCheck, Window, World, assert_team_alive, init_repository,
    open_picker_in, screen,
    seats::{create_from_shell, identity, keys},
    select_candidate, split, visible,
};
use std::{io, path::Path};

const LEAD: &str = "ready-lead";
const ORIGIN: &str = "cold-origin";
const PEER: &str = "cold-peer";
const TEAM: &str = "first-conversations";

pub(crate) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    let mode = AgentMode::selected()?;
    if let [lead, member] = providers
        && !lead.hosted_substitute_resumes()
        && member.hosted_substitute_resumes()
    {
        let mut world = match mode {
            AgentMode::Substitute => World::start(binary, peer).await?,
            AgentMode::Real => World::start_real(binary, peer).await?,
        };
        init_repository(&world).await?;
        let host = Session::start(herdr, &world)
            .await?
            .with_codex_start(HostedCodexStart::FirstInput);
        let result = exercise(&mut world, &host, lead, member).await;
        result
            .and(host.stop().await.map_err(Into::into))
            .and(world.finish().await)?;
    } else if mode == AgentMode::Real {
        return Err(io::Error::other(
            "Picker needs a ready coordinator and two first-input windows",
        )
        .into());
    }

    if mode == AgentMode::Substitute {
        create_from_shell(binary, peer, herdr, providers).await?;
    }
    Ok(())
}

async fn exercise(
    world: &mut World,
    host: &Session,
    coordinator: &Provider,
    cold: &Provider,
) -> Result<()> {
    host.enable_worker(world)?;
    world.start_worker().await?;
    let lead = host.workspace_pane(world.root()).await?;
    let origin = split(host, &lead).await?;
    let peer = split(host, &origin).await?;
    let mut lead = Window::start(world, host, coordinator, LEAD, &lead).await?;
    lead.member.await_seating_target(&lead.pane).await?;

    let mut members = Vec::new();
    for (label, pane) in [(PEER, peer), (ORIGIN, origin.clone())] {
        host.invoke(&["pane", "rename", &pane, label]).await?;
        let member = match world.agents() {
            AgentMode::Substitute => {
                let member = host.start_member(world, cold, label, &pane).await?;
                let agent = cold.terminal_agent();
                host.invoke(&[
                    "pane",
                    "report-agent",
                    &pane,
                    "--source",
                    &format!("herdr:{agent}"),
                    "--agent",
                    agent,
                    "--state",
                    "idle",
                ])
                .await?;
                member
            }
            AgentMode::Real => {
                host.start_real_member(world, cold, label, &pane, true)
                    .await?
            }
        };
        let pane_state = host.invoke(&["pane", "get", &pane]).await?;
        assert!(
            pane_state["result"]["pane"]["agent_session"]["value"].is_null(),
            "{label} had a conversation before the fixture supplied the first input"
        );
        members.push((label, pane, member));
    }

    println!("CHECK picker_pending_origin BEGIN");
    let picker = open_picker_in(world, host, &origin, "ja").await?;
    select_candidate(host, &picker, LEAD).await?;
    keys(host, &picker, &["c"]).await?;
    visible(host, &picker, "--regex", r"ready-lead[^\n]*→ 司令塔").await?;
    for (label, _, _) in &members {
        select_candidate(host, &picker, label).await?;
        visible(
            host,
            &picker,
            "--regex",
            &format!(r"❯[^\n]*{label}[^\n]*会話待ち"),
        )
        .await?;
        visible(
            host,
            &picker,
            "--match",
            "この窓で最初の一言を送ると選べます。",
        )
        .await?;
    }
    println!(
        "Picker before first input:\n{}",
        screen(host, &picker).await?
    );

    for (label, pane, member) in &mut members {
        select_candidate(host, &picker, label).await?;
        match world.agents() {
            AgentMode::Substitute => {
                assert_eq!(
                    member.provider_event("first-input").await?["accepted"],
                    true
                );
            }
            AgentMode::Real => host.submit_prompt(pane, "Reply ready.").await?,
        }
        visible(
            host,
            &picker,
            "--regex",
            &format!(r"❯[^\n]*{label}[^\n]*未選択"),
        )
        .await?;
        keys(host, &picker, &["space"]).await?;
        visible(
            host,
            &picker,
            "--regex",
            &format!(r"❯[^\n]*{label}[^\n]*→ メンバー"),
        )
        .await?;
    }
    println!(
        "Picker with all three Roles selected:\n{}",
        screen(host, &picker).await?
    );

    keys(host, &picker, &["n"]).await?;
    visible(host, &picker, "--match", "↵ 適用").await?;
    host.invoke(&["pane", "send-text", &picker, TEAM]).await?;
    visible(host, &picker, "--match", &format!("› {TEAM}▏")).await?;
    keys(host, &picker, &["enter", "tab", "enter"]).await?;
    visible(host, &picker, "--match", "最初の着席を確認").await?;
    println!(
        "Picker reviewing the three seats:\n{}",
        screen(host, &picker).await?
    );
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "チームを作成しました").await?;
    keys(host, &picker, &["q"]).await?;
    let (team, coordinator_id, role) = identity(&mut lead.member).await?;
    assert_eq!(role, "lead");
    let mut seats = vec![Seat::new(&coordinator_id, &role, &mut lead.member)];
    let mut identities = Vec::new();
    for (_, _, member) in &mut members {
        let (member_team, id, member_role) = identity(member).await?;
        assert_eq!(member_team, team);
        identities.push((id, member_role));
    }
    for ((_, _, member), (id, role)) in members.iter_mut().zip(&identities) {
        seats.push(Seat::new(id, role, member));
    }
    assert_team_alive(TeamCheck::new(&team), seats).await?;
    println!("CHECK picker_pending_origin PASS");
    Ok(())
}
