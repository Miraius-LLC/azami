//! Form a Team from an opening window that has not received its first input.

use azami_e2e::{
    providers::HostedCodexStart,
    world::{AgentMode, formation::starts_team},
};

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    Create,
    PickerAdd,
    CliAdd,
}

pub(crate) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
    entry: Entry,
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
        let result = exercise(&mut world, &host, lead, member, entry).await;
        result
            .and(host.stop().await.map_err(Into::into))
            .and(world.finish().await)?;
    } else if mode == AgentMode::Real {
        return Err(io::Error::other(
            "Picker needs a ready coordinator and two first-input windows",
        )
        .into());
    }

    if mode == AgentMode::Substitute && entry == Entry::Create {
        create_from_shell(binary, peer, herdr, providers).await?;
    }
    Ok(())
}

async fn exercise(
    world: &mut World,
    host: &Session,
    coordinator: &Provider,
    cold: &Provider,
    entry: Entry,
) -> Result<()> {
    host.enable_worker(world)?;
    world.start_worker().await?;
    let lead = host.workspace_pane(world.root()).await?;
    let origin = split(host, &lead).await?;
    let peer = split(host, &origin).await?;
    let mut lead = Window::start(world, host, coordinator, LEAD, &lead).await?;
    lead.member.await_seating_target(&lead.pane).await?;

    let existing = if entry == Entry::Create {
        None
    } else {
        Some(starts_team(&mut lead.member, TEAM).await?)
    };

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
                host.start_real_member_using(world, cold, label, &pane, true, true)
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
    let confirmed_at;
    if entry == Entry::CliAdd {
        lead.member.await_target_labels(&[PEER, ORIGIN]).await?;
        let peer = format!("{PEER}@{}", members[0].1);
        let origin = format!("{ORIGIN}@{}", members[1].1);
        confirmed_at = tokio::time::Instant::now();
        lead.member
            .invoke(
                &[
                    "member",
                    "add",
                    "--team",
                    existing.as_deref().unwrap(),
                    "--new-role",
                    &peer,
                    "--new-role",
                    &origin,
                ],
                None,
            )
            .await?;
    } else {
        let source = if entry == Entry::Create {
            &origin
        } else {
            &lead.pane
        };
        let picker = open_picker_in(world, host, source, "ja").await?;
        if entry == Entry::Create {
            select_candidate(host, &picker, LEAD).await?;
            keys(host, &picker, &["c"]).await?;
            visible(host, &picker, "--regex", r"ready-lead[^\n]*→ 司令塔").await?;
        }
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

        if entry == Entry::Create {
            keys(host, &picker, &["n"]).await?;
            visible(host, &picker, "--match", "↵ 適用").await?;
            host.invoke(&["pane", "send-text", &picker, TEAM]).await?;
            visible(host, &picker, "--match", &format!("› {TEAM}▏")).await?;
            keys(host, &picker, &["enter"]).await?;
        }
        keys(host, &picker, &["tab", "enter"]).await?;
        let (reviewed, finished) = if entry == Entry::Create {
            ("最初の着席を確認", "チームを作成しました")
        } else {
            ("席の変更を確認", "席を変更しました。")
        };
        visible(host, &picker, "--match", reviewed).await?;
        println!(
            "Picker reviewing the three seats:\n{}",
            screen(host, &picker).await?
        );
        confirmed_at = tokio::time::Instant::now();
        keys(host, &picker, &["enter"]).await?;
        visible(host, &picker, "--match", finished).await?;
        println!(
            "Picker after confirmation:\n{}",
            screen(host, &picker).await?
        );
        keys(host, &picker, &["q"]).await?;
    }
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

    if world.agents() == AgentMode::Real {
        for (_, pane, member) in &mut members {
            let evidence = host.invoke(&["pane", "get", pane]).await?;
            let session = evidence["result"]["pane"]["agent_session"]["value"]
                .as_str()
                .ok_or_else(|| io::Error::other("missing Codex session after attachment"))?;
            member.use_codex_session(session)?;
        }
    }

    let mut seats = vec![Seat::new(&coordinator_id, &role, &mut lead.member)];
    for ((_, _, member), (id, role)) in members.iter_mut().zip(&identities) {
        seats.push(Seat::new(id, role, member));
    }
    assert_team_alive(TeamCheck::new(&team), seats).await?;
    if entry == Entry::CliAdd {
        let shell = split(host, &lead.pane).await?;
        host.invoke(&["pane", "rename", &shell, "empty-shell"])
            .await?;
        lead.member.await_target_labels(&["empty-shell"]).await?;
        let selection = format!("shell@{shell}");
        let added = lead
            .member
            .invoke(
                &["member", "add", "--team", &team, "--new-role", &selection],
                None,
            )
            .await?;
        let assignee = added["result"]["added"][0]["member_id"]
            .as_str()
            .ok_or_else(|| io::Error::other(format!("no shell seat: {added}")))?;
        let task = lead
            .member
            .invoke(
                &[
                    "task",
                    "create",
                    assignee,
                    "--team",
                    &team,
                    "--summary",
                    "Wait for the shell to start a conversation",
                ],
                None,
            )
            .await?;
        let report = lead
            .member
            .invoke(&["task", "list", "--team", &team], None)
            .await?;
        let row = report["result"]["contexts"][0]["result"]["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["task_id"] == task["result"]["task_id"])
            .ok_or_else(|| {
                io::Error::other(format!(
                    "assigned Task missing from sender's list: {report}"
                ))
            })?;
        assert_eq!(row["delivery_recovery"][0]["state"], "waiting", "{row}");
        assert_eq!(row["delivery_receipts"], serde_json::json!([]), "{row}");
        println!("The shell seat's Task is waiting in the sender's list: {row}");
    }
    println!("CHECK picker_pending_origin PASS");
    Ok(())
}
