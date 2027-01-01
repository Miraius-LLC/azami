//! Form a Team from an opening window that has not received its first input.

use azami_e2e::{
    providers::HostedCodexStart,
    world::{AgentMode, formation::starts_team},
};

use super::{
    PICKER_WAIT_MS, Provider, Result, Seat, Session, TeamCheck, Window, World, assert_team_alive,
    init_repository, open_picker_in, screen,
    seats::{create_from_shell, identity, keys},
    select_candidate, split, visible,
};
use std::{fs, io, path::Path, time::Duration};

const LEAD: &str = "ready-lead";
const ORIGIN: &str = "cold-origin";
const PEER: &str = "cold-peer";
const STARTUP_ROLE: &str = "member-2";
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
        println!("UNREACHED Picker needs a ready coordinator and two first-input windows");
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
    let first_delivery = std::env::var_os("AZAMI_E2E_COLD_WINDOW_DELIVERY").is_some();
    let worker_startup =
        entry == Entry::Create && world.agents() == AgentMode::Real && !first_delivery;
    host.enable_worker(world)?;
    if !worker_startup {
        world.start_worker().await?;
    }
    let lead = host.workspace_pane(world.root()).await?;
    let origin = split(host, &lead).await?;
    let peer = split(host, &origin).await?;
    let mut early = if worker_startup {
        let window = Window::start(world, host, cold, PEER, &peer).await?;
        window.member.verify_unprompted()?;
        println!("Dedicated Codex window {peer} opened before the Worker started");
        world.start_worker().await?;
        Some(window.member)
    } else {
        None
    };
    let mut lead = Window::start(world, host, coordinator, LEAD, &lead).await?;
    lead.member.await_seating_target(&lead.label).await?;

    let existing = if entry == Entry::Create {
        None
    } else {
        Some(starts_team(&mut lead.member, TEAM).await?)
    };

    let mut members = Vec::new();
    for (label, pane) in [(PEER, peer), (ORIGIN, origin.clone())] {
        if label == PEER
            && let Some(member) = early.take()
        {
            members.push((label, pane, member));
            continue;
        }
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
                host.start_real_member_using(
                    world,
                    cold,
                    label,
                    &pane,
                    true,
                    std::env::var_os("AZAMI_E2E_COLD_WINDOW_MODAL").is_none(),
                )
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
        for (_, pane, _) in &members {
            if let Err(error) = lead.member.await_seating_target(pane).await {
                let panes = host.invoke(&["pane", "list"]).await;
                eprintln!("Cold seat {pane} did not become ready: {error}; Herdr panes: {panes:?}");
                return Err(error);
            }
        }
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
            visible(host, &picker, "--regex", r"❯[^\n]*ready-lead[^\n]*未選択").await?;
            keys(host, &picker, &["c"]).await?;
            visible(host, &picker, "--regex", r"ready-lead[^\n]*→ 司令塔").await?;
        }
        for (label, pane, _) in &members {
            select_unassigned(host, &picker, pane, label, cold.terminal_agent()).await?;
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
        if worker_startup {
            visible(
                host,
                &picker,
                "--match",
                &format!("{PEER} ({STARTUP_ROLE}) → メンバー"),
            )
            .await?;
        }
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
        let early = worker_startup && *label == PEER;
        let row = rows
            .iter()
            .find(|row| {
                if early {
                    row["role_id"] == STARTUP_ROLE
                } else {
                    row["seat"]["pane_id"] == *pane
                }
            })
            .ok_or_else(|| io::Error::other(format!("{label} was not seated: {roster}")))?;
        member.verify_unprompted()?;
        if early {
            println!("Coordinator roster lists {pane} as {STARTUP_ROLE}");
        } else {
            assert_eq!(
                row["observation"]["availability"], "unavailable",
                "{roster}"
            );
            let host_view = host.invoke(&["pane", "get", pane]).await?;
            assert!(
                host_view["result"]["pane"]["agent_session"]["value"].is_null(),
                "{label} started a conversation during confirmation"
            );
        }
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

    if world.agents() == AgentMode::Real && first_delivery {
        let task_target = format!("id={}", identities[0].0);
        let message_target = format!("id={}", identities[1].0);
        let task_body = "First cold-window Task. Reply with OK only.";
        let message_body = "First cold-window Message. Reply with OK only.\n最初の便りです。";
        let modal = std::env::var("AZAMI_E2E_COLD_WINDOW_MODAL").ok();
        if modal.is_none() {
            host.invoke(&["pane", "send-text", &members[1].1, "Existing draft: "])
                .await?;
        }
        let settings = |label: &str| {
            ["config.toml", "fixture.config.toml", "auth.json"]
                .map(|name| fs::read(world.root().join(label).join("profile").join(name)).ok())
        };
        let before = [settings(members[0].0), settings(members[1].0)];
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
        let (task_at, message_at) = if let Some(modal) = &modal {
            // Exercise the existing five-second heartbeat while both confirmations are open.
            tokio::time::sleep(Duration::from_millis(5_300)).await;
            for ((label, pane, member), before) in members.iter().zip(before) {
                let explain = host.invoke(&["agent", "explain", pane, "--json"]).await?;
                assert_eq!(explain["visible_idle"], false, "{explain}");
                assert!(
                    settings(label) == before,
                    "{modal} settings changed before the fixture answered"
                );
                member.verify_unprompted()?;
            }
            println!(
                "{modal}: both confirmations remained open for one heartbeat, with zero inputs or settings changes"
            );
            let task_at = answer_confirmation(host, &members[0].1, modal).await?;
            let message_at = answer_confirmation(host, &members[1].1, modal).await?;
            (task_at, message_at)
        } else {
            (task_at, message_at)
        };
        let sample = async |pane: &str,
                            member: &mut azami_e2e::Member,
                            body: &str,
                            sent: tokio::time::Instant| {
            let mut poll = tokio::time::interval(Duration::from_millis(20));
            let deadline = if modal.is_some() { 14 } else { 8 };
            let result = tokio::time::timeout(Duration::from_secs(deadline), async {
                loop {
                    let evidence = host.invoke(&["pane", "get", pane]).await?;
                    if let Some(session) =
                        evidence["result"]["pane"]["agent_session"]["value"].as_str()
                    {
                        member.use_codex_session(session)?;
                        return member.conversation_shows_once(body).await;
                    }
                    poll.tick().await;
                }
            })
            .await;
            if result.is_err() {
                let explanation = host.invoke(&["agent", "explain", pane, "--json"]).await?;
                eprintln!(
                    "{pane} at the delivery deadline: idle={:?}, rule={:?}, transcript_match={:?}\n{}",
                    explanation["visible_idle"],
                    explanation["matched_rule"],
                    member.check_input_count(body),
                    screen(host, pane).await?
                );
            }
            result.map_err(|_| {
                io::Error::other(format!("cold conversation did not receive {body:?}"))
            })??;
            println!(
                "Cold conversation received {body:?} once in {:.3}s",
                sent.elapsed().as_secs_f64()
            );
            Result::Ok(())
        };
        let (task_member, message_member) = members.split_at_mut(1);
        let (_, task_pane, task_member) = &mut task_member[0];
        let (_, message_pane, message_member) = &mut message_member[0];
        let (first_task, first_message) = tokio::join!(
            sample(task_pane, task_member, task_body, task_at),
            sample(message_pane, message_member, message_body, message_at),
        );
        first_task.and(first_message)?;
        let task_id = &task["result"]["task_id"];
        let message_id = &message["result"]["message_id"];
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            let mut poll = tokio::time::interval(std::time::Duration::from_millis(100));
            loop {
                let tasks = lead
                    .member
                    .invoke(&["task", "list", "--all", "--team", &team], None)
                    .await?;
                let messages = lead
                    .member
                    .invoke(&["message", "list", "--team", &team], None)
                    .await?;
                let task_started = tasks["result"]["contexts"][0]["result"]["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|row| {
                        row["task_id"] == *task_id
                            && row["delivery_receipts"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|receipt| receipt["stage_code"] == "turn_started")
                    });
                let rows = messages["messages"]
                    .as_array()
                    .or_else(|| messages["result"]["messages"].as_array())
                    .or_else(|| messages["result"]["contexts"][0]["result"]["messages"].as_array());
                let message_started = rows.into_iter().flatten().any(|row| {
                    row["message_id"] == *message_id && row["delivery_stage"] == "started"
                });
                if task_started && message_started {
                    return Result::Ok(());
                }
                poll.tick().await;
            }
        })
        .await
        .map_err(|_| io::Error::other("first input receipts did not reach the sender"))??;
        if std::env::var_os("AZAMI_E2E_COLD_WINDOW_SECOND").is_some() {
            let followup = "Second Message to the established conversation. Reply with OK only.";
            let sent = tokio::time::Instant::now();
            lead.member
                .invoke(
                    &[
                        "message",
                        "write",
                        "member",
                        &message_target,
                        "--team",
                        &team,
                    ],
                    Some(followup),
                )
                .await?;
            tokio::time::timeout(std::time::Duration::from_secs(16), async {
                let mut poll = tokio::time::interval(std::time::Duration::from_millis(100));
                loop {
                    if members[1].2.check_input_count(followup)? {
                        return Result::Ok(());
                    }
                    poll.tick().await;
                }
            })
            .await
            .map_err(|_| {
                io::Error::other("second Message did not reach the established conversation")
            })??;
            println!(
                "Second Message received once in {:.3}s",
                sent.elapsed().as_secs_f64()
            );
        }
        assert!(members[0].2.check_input_count(task_body)?);
        assert!(members[1].2.check_input_count(message_body)?);
        return Ok(());
    }

    if worker_startup {
        let (_, pane, member) = &members[0];
        let target = format!("id={}", identities[0].0);
        let body = "First Task after Worker startup. Reply with OK only.";
        let sent = tokio::time::Instant::now();
        lead.member
            .invoke(
                &[
                    "task",
                    "create",
                    &target,
                    "--team",
                    &team,
                    "--summary",
                    body,
                ],
                None,
            )
            .await?;
        if let Err(error) = member.await_input_line(body).await {
            let visible = screen(host, pane).await?;
            return Err(io::Error::other(format!("{error}\n{visible}")).into());
        }
        println!(
            "First Task reached {pane} in {:.3}s",
            sent.elapsed().as_secs_f64()
        );
    }

    for (label, pane, member) in &mut members {
        if worker_startup && *label == PEER {
            continue;
        }
        match world.agents() {
            AgentMode::Substitute => assert_eq!(
                member.provider_event("first-input").await?["accepted"],
                true
            ),
            AgentMode::Real => host.submit_prompt(pane, "Reply ready.").await?,
        }
    }
    tokio::time::timeout_at(world.deadline.at(), async {
        loop {
            let view = lead.member.invoke(&["team", "show", &team], None).await?;
            let current =
                view["result"]["contexts"][0]["result"]["member_overview"]["members"].as_array();
            if identities
                .iter()
                .zip(&members)
                .all(|((id, _), (label, pane, _))| {
                    current.into_iter().flatten().any(|row| {
                        row["member_id"] == *id
                            && (worker_startup && *label == PEER || row["seat"]["pane_id"] == *pane)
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
        for (label, pane, member) in &mut members {
            if worker_startup && *label == PEER {
                continue;
            }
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
        let team_show = ["team", "show", &team];
        let before = lead.member.invoke(&team_show, None).await?;
        let refused = lead
            .member
            .invoke_failure(
                &["member", "add", "--team", &team, "--new-role", &selection],
                None,
            )
            .await?;
        assert_eq!(refused["code"], "seat_identity_pending", "{refused}");
        let after = lead.member.invoke(&team_show, None).await?;
        let roster = |view: &serde_json::Value| {
            view["result"]["contexts"][0]["result"]["member_overview"]["members"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .map(|row| ["member_id", "role_id", "seat"].map(|key| row[key].clone()))
                        .collect::<Vec<_>>()
                })
                .ok_or_else(|| io::Error::other("Team status omitted its roster"))
        };
        assert_eq!(roster(&before)?, roster(&after)?);
    }
    println!("CHECK picker_pending_origin PASS");
    Ok(())
}

async fn answer_confirmation(
    host: &Session,
    pane: &str,
    modal: &str,
) -> Result<tokio::time::Instant> {
    match modal {
        "trust" => keys(host, pane, &["Enter"]).await?,
        "hooks" => keys(host, pane, &["Down", "Enter"]).await?,
        "update" => keys(host, pane, &["Escape"]).await?,
        "login" => {
            keys(host, pane, &["Down", "Down", "Enter"]).await?;
            visible(host, pane, "--match", "Use an OpenAI API key").await?;
            // The onboarding step suppresses repeated activation by the same key.
            keys(host, pane, &["1"]).await?;
            visible(host, pane, "--match", "Paste or type").await?;
            host.invoke(&["pane", "send-text", pane, "sk-local-fixture-only"])
                .await?;
            visible(host, pane, "--match", "sk-local-fixture").await?;
            keys(host, pane, &["Enter"]).await?;
        }
        _ => return Err(io::Error::other(format!("unknown confirmation {modal}")).into()),
    }
    Ok(tokio::time::Instant::now())
}

async fn select_unassigned(
    host: &Session,
    picker: &str,
    pane: &str,
    label: &str,
    agent: &str,
) -> Result<()> {
    tokio::time::timeout(Duration::from_millis(PICKER_WAIT_MS), async {
        host.await_reported_agent(pane, agent).await?;
        select_candidate(host, picker, label).await?;
        visible(
            host,
            picker,
            "--regex",
            &format!(r"❯[^\n]*{label}[^\n]*未選択"),
        )
        .await
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "Picker did not show {label} as an unassigned {agent}"
        ))
    })?
}
