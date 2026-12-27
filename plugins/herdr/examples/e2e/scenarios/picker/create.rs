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
    let confirmed_at = tokio::time::Instant::now();
    keys(host, &picker, &["enter"]).await?;
    visible(host, &picker, "--match", "チームを作成しました").await?;
    println!(
        "Picker after confirmation:\n{}",
        screen(host, &picker).await?
    );
    keys(host, &picker, &["q"]).await?;
    let (team, coordinator_id, role) = identity(&mut lead.member).await?;
    assert_eq!(role, "lead");
    let roster = lead.member.invoke(&["team", "show", &team], None).await?;
    let rows = roster["result"]["contexts"][0]["result"]["member_overview"]["members"]
        .as_array()
        .ok_or_else(|| io::Error::other("Team status omitted its roster"))?;
    assert_eq!(rows.len(), 3, "{roster}");
    assert!(
        rows.iter()
            .any(|row| row["member_id"] == coordinator_id && row["seat"]["pane_id"] == lead.pane),
        "{roster}"
    );
    let mut identities = Vec::new();
    for (label, pane, member) in &members {
        let row = rows
            .iter()
            .find(|row| row["seat"]["pane_id"] == *pane)
            .ok_or_else(|| io::Error::other(format!("{label} was not seated: {roster}")))?;
        assert_eq!(
            row["observation"]["availability"], "unavailable",
            "{roster}"
        );
        member.verify_unprompted()?;
        let host_view = host.invoke(&["pane", "get", pane]).await?;
        assert!(
            host_view["result"]["pane"]["agent_session"]["value"].is_null(),
            "{label} started a conversation during confirmation"
        );
        let field = |key| {
            row[key]
                .as_str()
                .ok_or_else(|| io::Error::other("roster omitted Member identity"))
        };
        identities.push((field("member_id")?, field("role_id")?));
    }
    println!(
        "Three window seats recorded in {:.3}s; zero input in both working windows",
        confirmed_at.elapsed().as_secs_f64()
    );

    if world.agents() == AgentMode::Real
        && std::env::var_os("AZAMI_E2E_COLD_WINDOW_DELIVERY").is_some()
    {
        let task_target = format!("id={}", identities[0].0);
        let message_target = format!("id={}", identities[1].0);
        let task_body = "First cold-window Task. Reply with OK only.";
        let message_body = "First cold-window Message. Reply with OK only.";
        let task_at = tokio::time::Instant::now();
        let task = lead
            .member
            .invoke(
                &[
                    "task",
                    "create",
                    &task_target,
                    "--team",
                    &team,
                    "--summary",
                    task_body,
                ],
                None,
            )
            .await?;
        println!("Cold Task queued: {task}");
        let message_at = tokio::time::Instant::now();
        let message = lead
            .member
            .invoke(
                &[
                    "message",
                    "write",
                    "member",
                    &message_target,
                    "--team",
                    &team,
                ],
                Some(message_body),
            )
            .await?;
        println!("Cold Message queued: {message}");
        let sample = async |member: &azami_e2e::Member, body: &str, sent: tokio::time::Instant| {
            tokio::time::timeout(
                std::time::Duration::from_secs(8),
                member.conversation_shows_once(body),
            )
            .await
            .map_err(|_| {
                io::Error::other(format!("cold conversation did not receive {body:?}"))
            })??;
            println!(
                "Cold conversation received {body:?} once in {:.3}s",
                sent.elapsed().as_secs_f64()
            );
            Result::Ok(())
        };
        let (first_task, first_message) = tokio::join!(
            sample(&members[0].2, task_body, task_at),
            sample(&members[1].2, message_body, message_at),
        );
        return first_task.and(first_message);
    }

    for (_, pane, member) in &mut members {
        match world.agents() {
            AgentMode::Substitute => assert_eq!(
                member.provider_event("first-input").await?["accepted"],
                true
            ),
            AgentMode::Real => host.submit_prompt(pane, "Reply ready.").await?,
        }
    }
    tokio::time::timeout_at(world.deadline, async {
        loop {
            let view = lead.member.invoke(&["team", "show", &team], None).await?;
            let current =
                view["result"]["contexts"][0]["result"]["member_overview"]["members"].as_array();
            if identities
                .iter()
                .zip(&members)
                .all(|((id, _), (_, pane, _))| {
                    current.into_iter().flatten().any(|row| {
                        row["member_id"] == *id
                            && row["seat"]["pane_id"] == *pane
                            && row["observation"]["availability"] == "available"
                            && row["observation"]["continuity"] == "current"
                    })
                })
            {
                return Result::Ok(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await??;

    let mut seats = vec![Seat::new(&coordinator_id, &role, &mut lead.member)];
    for ((_, _, member), (id, role)) in members.iter_mut().zip(&identities) {
        seats.push(Seat::new(id, role, member));
    }
    assert_team_alive(TeamCheck::new(&team), seats).await?;
    println!("CHECK picker_pending_origin PASS");
    Ok(())
}
