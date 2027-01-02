//! Resume a saved conversation in the original Herdr pane and in a new pane.

use std::{io, path::Path};

use azami_e2e::{
    Result, World,
    counts::RESTART_ROUNDS,
    providers::Provider,
    scenarios::{agy, verify_reopened_member},
    team::{Seat, TeamCheck, assert_team_alive, await_task_delivery},
    trace::Signal,
    world::{
        AgentMode,
        departure::{ready_target, wait_for_departure},
        formation::starts_team,
    },
};
use tokio::time::timeout_at;

use crate::{
    formation::{TeamPanes, Window},
    real::Session,
};

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    if let Ok(role) = std::env::var("AZAMI_E2E_CLAUDE_RESUME") {
        let [coordinator, member] = providers else {
            return Err(io::Error::other("select the coordinator and a Member").into());
        };
        return match (AgentMode::selected()?, role.as_str()) {
            (AgentMode::Real, "member") if member.terminal_agent() == "claude" => {
                real_cross_window(binary, peer, herdr, coordinator, member).await
            }
            (AgentMode::Real, "coordinator") if coordinator.terminal_agent() == "claude" => {
                resume_coordinator(binary, peer, herdr, coordinator, member).await
            }
            _ => Err(io::Error::other("select real Claude for the requested Role").into()),
        };
    }
    if std::env::var_os("AZAMI_E2E_MANAGED_RESUME").is_some() {
        let [coordinator, member] = providers else {
            return Err(io::Error::other("select the coordinator and a Codex Member").into());
        };
        if AgentMode::selected()? != AgentMode::Real || member.terminal_agent() != "codex" {
            return Err(io::Error::other("managed resume requires a real Codex Member").into());
        }
        return real_cross_window(binary, peer, herdr, coordinator, member).await;
    }
    resume(binary, peer, herdr, providers, Reopen::SamePane).await
}

/// Where the conversation comes back, and whether the Worker sees its first pane close.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Reopen {
    SamePane,
    NewPane,
    NewPaneWhileWorkerStopped,
    /// The first pane stays open until a Worker that never saw it alone has started.
    BesideOpenPane,
    /// Only the saved records know the first pane, and the Worker has connected twice since.
    NewPaneAfterServerRestart,
}

pub(super) async fn resume(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
    reopen: Reopen,
) -> Result<()> {
    let same_pane = reopen == Reopen::SamePane;
    let worker_stopped = reopen == Reopen::NewPaneWhileWorkerStopped;
    let beside = reopen == Reopen::BesideOpenPane;
    let server_restarted = reopen == Reopen::NewPaneAfterServerRestart;
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            if second.terminal_agent() == "agy" && (worker_stopped || beside) {
                resume_shared(binary, peer, herdr, first, second, beside).await?;
                continue;
            }
            let mut world = World::start(binary, peer).await?;
            let host = Session::start(herdr, &world).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut main = TeamPanes::start(&world, &host, "resume", first, second).await?;
            let mut neighbor = TeamPanes::start(&world, &host, "neighbor", second, first).await?;
            main.await_windows().await?;
            neighbor.await_windows().await?;
            let roles = ["reviewer", "verifier"];
            let team = main.form_as("resume", roles).await?;
            let other = neighbor.form("neighbor").await?;
            let recipient = format!("id={}", team.members[0]);
            let rounds = if same_pane { RESTART_ROUNDS } else { 1 };

            for round in 1..=rounds {
                let old = &mut main.members[0];
                let session = old
                    .member
                    .session_id()
                    .ok_or_else(|| io::Error::other("original Member has no conversation"))?
                    .to_owned();
                let old_label = old.label.clone();
                let pane = if same_pane {
                    host.invoke(&["pane", "send-keys", &old.pane, "ctrl+c"])
                        .await?;
                    await_shell(&host, &old.pane, &world).await?;
                    old.pane.clone()
                } else if beside {
                    host.workspace_pane(world.root()).await?
                } else {
                    if worker_stopped || server_restarted {
                        world.stop_worker().await?;
                    }
                    host.invoke(&["pane", "close", &old.pane]).await?;
                    if worker_stopped || server_restarted {
                        // The seat must survive another restart before anyone reopens it.
                        world.start_worker().await?;
                    }
                    if server_restarted {
                        // The Worker must have read its windows once before the Server goes away.
                        let lead = main.lead.label.clone();
                        main.lead.member.await_target_labels(&[&lead]).await?;
                        world.restart_server().await?;
                    }
                    wait_for_departure(&mut main.lead.member, world.deadline.at(), &old.pane)
                        .await?;
                    host.workspace_pane(world.root()).await?
                };

                let body = format!("Message {round} sent while the conversation is offline.");
                if worker_stopped || server_restarted {
                    // A command from a pane needs the Worker, so wait until it has returned.
                    let lead = main.lead.label.clone();
                    main.lead.member.await_target_labels(&[&lead]).await?;
                }
                let mut message_id = None;
                if !beside {
                    message_id = Some(main.lead.member.sends_to(&recipient, &body).await?);
                }
                if worker_stopped {
                    world.stop_worker().await?;
                }
                let label = format!("resumed-{round}");
                let reopened = host
                    .resume_member(&world, second, &label, &pane, &session)
                    .await?;
                if worker_stopped {
                    world.start_worker().await?;
                }
                host.invoke(&["pane", "rename", &pane, &label]).await?;
                main.lead.member.await_target_labels(&[&label]).await?;
                if beside {
                    world.stop_worker().await?;
                    world.start_worker().await?;
                    let lead = main.lead.label.clone();
                    main.lead
                        .member
                        .await_target_labels(&[&lead, &label])
                        .await?;
                    host.invoke(&["pane", "close", &old.pane]).await?;
                    wait_for_departure(&mut main.lead.member, world.deadline.at(), &old.pane)
                        .await?;
                }
                let message_id = match message_id {
                    Some(sent) => sent,
                    None => main.lead.member.sends_to(&recipient, &body).await?,
                };
                println!("Published resumed pane {pane} (previous label {old_label})");
                let previous = std::mem::replace(
                    old,
                    Window {
                        pane: pane.clone(),
                        label,
                        member: reopened,
                    },
                );
                verify_reopened_member(
                    &mut main.lead.member,
                    &mut old.member,
                    &team.id,
                    &team.members[0],
                    &pane,
                    (&message_id, &body),
                )
                .await?;
                if previous.member.has_input_line(&body)? {
                    return Err(io::Error::other("offline Message entered the closed input").into());
                }
                main.check_roles(&team, Some(&neighbor), Some(&other), &[], &[], roles)
                    .await?;
            }
            neighbor.check(&other, &main, Some(&team), &[], &[]).await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}

/// Reopen an Antigravity conversation, whose window is published by its terminal and not its pane.
async fn resume_shared(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    first: &Provider,
    second: &Provider,
    beside: bool,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let source = host.workspace_pane(world.root()).await?;
    let mut lead = Window::start(&world, &host, first, "shared-lead", &source).await?;
    let team = starts_team(&mut lead.member, "shared").await?;
    let published = async |world: &World, lead: &mut Window, label: &str| -> Result<String> {
        let row = agy::published_window(world, &mut lead.member, |row| {
            row["label"] == label && row["eligible"] == true
        })
        .await?;
        Ok(row["target_id"]
            .as_str()
            .ok_or_else(|| io::Error::other("the window has no target ID"))?
            .to_owned())
    };

    let old_pane = host.workspace_pane(world.root()).await?;
    let original = host
        .start_member(&world, second, "shared", &old_pane)
        .await?;
    host.invoke(&["pane", "rename", &old_pane, "shared"])
        .await?;
    let old_target = published(&world, &mut lead, "shared").await?;
    let session = original
        .session_id()
        .ok_or_else(|| io::Error::other("original Member has no conversation"))?
        .to_owned();
    let selection = format!("reviewer@{old_target}");
    let added = lead
        .member
        .invoke(
            &["member", "add", "--team", &team, "--new-role", &selection],
            None,
        )
        .await?;
    let member = added["result"]["added"][0]["member_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("missing Member ID: {added}")))?
        .to_owned();

    if !beside {
        world.stop_worker().await?;
        host.invoke(&["pane", "close", &old_pane]).await?;
    }
    let pane = host.workspace_pane(world.root()).await?;
    let mut reopened = host
        .resume_member(&world, second, "shared-next", &pane, &session)
        .await?;
    host.invoke(&["pane", "rename", &pane, "shared-next"])
        .await?;
    if beside {
        world.stop_worker().await?;
    }
    world.start_worker().await?;
    if beside {
        lead.member.await_target_labels(&[&lead.label]).await?;
        host.invoke(&["pane", "close", &old_pane]).await?;
    }
    let target = published(&world, &mut lead, "shared-next").await?;
    println!("OBSERVED shared window after the Worker restart: {old_target} -> {target}");
    let body = "Message for the reopened shared conversation.";
    let recipient = format!("id={member}");
    let message = lead.member.sends_to(&recipient, body).await?;
    verify_reopened_member(
        &mut lead.member,
        &mut reopened,
        &team,
        &member,
        &target,
        (&message, body),
    )
    .await?;
    assert_team_alive(
        TeamCheck::new(&team),
        [
            Seat::new("lead", "lead", &mut lead.member),
            Seat::new(&member, "reviewer", &mut reopened),
        ],
    )
    .await?;
    host.stop().await?;
    world.finish().await
}

/// End Herdr, its windows and the Worker together, as a machine restart does, then resume
/// the Member in its restored pane, or in an ordinary terminal that Herdr never lists.
/// The seat starts at whichever address the Worker published first, and both orders are usual.
pub(super) async fn resume_after_machine_restart(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    coordinator: &Provider,
    member: &Provider,
    restored: bool,
    terminal_first: bool,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let host = Session::start(herdr, &world)
        .await?
        .with_late_session_report(terminal_first);
    host.enable_worker(&world)?;
    host.disable_agent_resume_on_restore()?;
    let pane = host.workspace_pane(world.root()).await?;
    let (mut lead, team, original) = if terminal_first {
        world.start_worker().await?;
        let mut lead = coordinator.start(&world, "machine-lead").await?;
        let team = starts_team(&mut lead, "machine").await?;
        let original = host.start_member(&world, member, "inside", &pane).await?;
        // Herdr does not know this conversation yet, so its window has no label.
        agy::published_window(&world, &mut lead, |row| {
            row["label"].is_null()
                && row["is_self"] != true
                && row["eligible"] == true
                && row["target_id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("tty:"))
        })
        .await?;
        let session = original
            .session_id()
            .ok_or_else(|| io::Error::other("original Member has no conversation"))?;
        host.report_substitute_session(&pane, member, session)
            .await?;
        (lead, team, original)
    } else {
        // A Worker that starts after Herdr found the agent publishes the Herdr address.
        let original = host.start_member(&world, member, "inside", &pane).await?;
        host.detected_agent(&pane).await?;
        world.start_worker().await?;
        let mut lead = coordinator.start(&world, "machine-lead").await?;
        let team = starts_team(&mut lead, "machine").await?;
        (lead, team, original)
    };
    host.invoke(&["pane", "rename", &pane, "inside"]).await?;
    let seat = lead.await_adapter_seating_target(&pane).await?;
    assert_eq!(
        seat.starts_with("tty:"),
        terminal_first,
        "{seat} was published first"
    );
    lead.await_seating_target(&seat).await?;
    let session = original
        .session_id()
        .ok_or_else(|| io::Error::other("original Member has no conversation"))?
        .to_owned();
    let selection = format!("reviewer@{seat}");
    let args = ["member", "add", "--team", &team, "--new-role", &selection];
    let added = lead.invoke(&args, None).await?;
    let member_id = added["result"]["added"][0]["member_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("missing Member ID: {added}")))?
        .to_owned();
    let recipient = format!("id={member_id}");
    let body = "Message before every window ended.";
    lead.sends_to(&recipient, body).await?;
    original.conversation_shows_once(body).await?;

    world.stop_worker().await?;
    let (host, mut reopened) = if restored {
        let host = host.restart_after(world.start_worker()).await?;
        await_shell(&host, &pane, &world).await?;
        host.invoke(&["pane", "rename", &pane, "restored"]).await?;
        let reopened = host
            .resume_member(&world, member, "restored", &pane, &session)
            .await?;
        (Some(host), reopened)
    } else {
        host.stop().await?;
        let reopened = member.resume(&world, "outside", None, &session).await?;
        world.start_worker().await?;
        (None, reopened)
    };
    // Either source can publish a restored window first, and its address then stays.
    let target = ready_target(&world, &mut reopened).await?;
    assert!(
        restored || target.starts_with("tty:"),
        "{target} is not a terminal"
    );
    println!("OBSERVED after every window ended: {seat} -> {target}");
    let body = "Message after every window ended.";
    let message = lead.sends_to(&recipient, body).await?;
    verify_reopened_member(
        &mut lead,
        &mut reopened,
        &team,
        &member_id,
        &target,
        (&message, body),
    )
    .await?;
    assert_team_alive(
        TeamCheck::new(&team),
        [
            Seat::new("lead", "lead", &mut lead),
            Seat::new(&member_id, "reviewer", &mut reopened),
        ],
    )
    .await?;
    if let Some(host) = host {
        host.stop().await?;
    }
    world.finish().await
}

/// Open a managed Codex in a terminal that carries the pane of a seated window.
pub(super) async fn reject_nested_agent(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    let [first, second] = providers else {
        return Err(io::Error::other("select the coordinator and a Codex Member").into());
    };
    let mut world = World::start(binary, peer).await?;
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut main = TeamPanes::start(&world, &host, "outer", first, second).await?;
    main.await_windows().await?;
    let roles = ["reviewer", "verifier"];
    let team = main.form_as("outer", roles).await?;

    let terminal = host.workspace_pane(world.root()).await?;
    let mut inner = host
        .start_member_inside(&world, second, "inner", &terminal, &main.members[0].pane)
        .await?;
    let refusal = inner.invoke_failure(&["member", "show"], None).await?;
    assert_eq!(
        refusal["diagnostic"]["reason"], "member_caller_session_mismatch",
        "{refusal}"
    );
    main.check_roles(&team, None, None, &[], &[], roles).await?;

    if first.terminal_agent() == "claude" {
        // A stopped Codex still holds its seat while a Claude Code is open in its pane.
        let pane = main.members[0].pane.clone();
        host.invoke(&["pane", "send-keys", &pane, "ctrl+z"]).await?;
        await_shell(&host, &pane, &world).await?;
        let mut beside = host.start_member(&world, first, "beside", &pane).await?;
        let refusal = beside.invoke_failure(&["member", "show"], None).await?;
        println!("Claude Code in front of a stopped Codex: {refusal}");
        host.invoke(&["pane", "send-keys", &pane, "ctrl+z"]).await?;
        await_shell(&host, &pane, &world).await?;
        host.invoke(&["pane", "run", &pane, "bg"]).await?;
        let refusal = beside.invoke_failure(&["member", "show"], None).await?;
        println!("Claude Code behind a stopped Codex: {refusal}");
        host.invoke(&["pane", "run", &pane, "kill %2; fg %1"])
            .await?;
        main.check_roles(&team, None, None, &[], &[], roles).await?;
    }
    host.stop().await?;
    world.finish().await
}

/// End agents and open new conversations in their panes, for a Member and then
/// for the coordinator.
pub(super) async fn replace_agents(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    first: &Provider,
    second: &Provider,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut main = TeamPanes::start(&world, &host, "main", first, second).await?;
    main.await_windows().await?;
    let roles = ["reviewer", "verifier"];
    let team = main.form_as("replaced", roles).await?;
    let member = format!("id={}", team.members[0]);

    // The same kind, another kind, and one exchange that no Worker observed.
    for (round, (provider, unobserved)) in [(second, false), (first, false), (first, true)]
        .into_iter()
        .enumerate()
    {
        let waiting = Signal::begin(format!("Member agent replacement {round}"));
        let label = format!("next-member-{round}");
        let old = &mut main.members[0];
        if unobserved {
            world.stop_worker().await?;
        }
        host.invoke(&["pane", "send-keys", &old.pane, "ctrl+c"])
            .await?;
        await_shell(&host, &old.pane, &world).await?;
        let next = Window::start(&world, &host, provider, &label, &old.pane).await?;
        let ended = std::mem::replace(old, next);
        if unobserved {
            world.start_worker().await?;
        }
        main.await_windows().await?;
        let body = format!("Message {round} for the Member's new agent.");
        main.lead.member.sends_to(&member, &body).await?;
        if let Err(error) = main.members[0].member.conversation_shows_once(&body).await {
            waiting.missing();
            return Err(error);
        }
        if ended.member.has_input_line(&body)? {
            return Err(io::Error::other("the ended agent received later input").into());
        }
        waiting.seen("the new agent received the Member's Message");
        main.check_roles(&team, None, None, &[], &[], roles).await?;

        if first.terminal_agent() == "claude"
            && second.terminal_agent() == "codex"
            && !unobserved
            && round == 1
        {
            // Behind the shell, the Claude Code that took the seat cannot prove its window
            // and must not act as either agent. Herdr decides the reason: it can still list
            // the ended Codex, or no agent at all.
            let Window { pane, member, .. } = &mut main.members[0];
            host.invoke(&["pane", "send-keys", pane, "ctrl+z"]).await?;
            await_shell(&host, pane, &world).await?;
            host.invoke(&["pane", "run", pane, "bg"]).await?;
            let refusal = member.invoke_failure(&["member", "show"], None).await?;
            assert!(
                matches!(
                    refusal["diagnostic"]["reason"].as_str(),
                    Some("member_caller_session_mismatch" | "member_observation_unavailable")
                ),
                "{refusal}"
            );
            host.invoke(&["pane", "run", pane, "fg"]).await?;
            main.await_windows().await?;
            main.check_roles(&team, None, None, &[], &[], roles).await?;
        }
    }

    host.invoke(&["pane", "send-keys", &main.lead.pane, "ctrl+c"])
        .await?;
    await_shell(&host, &main.lead.pane, &world).await?;
    let pane = main.lead.pane.clone();
    main.lead = Window::start(&world, &host, first, "next-lead", &pane).await?;
    main.await_windows().await?;
    let body = "Message for the coordinator's new agent.";
    main.members[0].member.sends_to("id=lead", body).await?;
    main.lead.member.conversation_shows_once(body).await?;
    main.check_roles(&team, None, None, &[], &[], roles).await?;
    host.stop().await?;
    world.finish().await
}

pub(crate) async fn await_shell(host: &Session, pane: &str, world: &World) -> Result<()> {
    timeout_at(world.deadline.at(), async {
        loop {
            let process = host
                .invoke(&["pane", "process-info", "--pane", pane])
                .await?;
            let info = &process["result"]["process_info"];
            if info["shell_pid"].as_u64().is_some()
                && info["shell_pid"] == info["foreground_process_group_id"]
            {
                return Ok(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("Herdr pane {pane} did not return to its shell")))?
}

async fn real_cross_window(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    coordinator: &Provider,
    provider: &Provider,
) -> Result<()> {
    let mut world = World::start_real(binary, peer).await?;
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut windows = TeamPanes::start_with_first_input(
        &world,
        &host,
        "continuation",
        coordinator,
        provider,
        true,
    )
    .await?;
    windows.await_windows().await?;
    let roles = ["reviewer", "verifier"];
    let team = windows.form_as("continuation", roles).await?;
    let [old, _] = &mut windows.members;
    let claude = provider.terminal_agent() == "claude";

    let marker = "Save this conversation for the continuation check.";
    host.submit_prompt(&old.pane, marker).await?;
    old.member.await_turn_after(marker).await?;
    let evidence = host.invoke(&["pane", "get", &old.pane]).await?;
    let session = evidence["result"]["pane"]["agent_session"]["value"]
        .as_str()
        .ok_or_else(|| {
            io::Error::other(format!(
                "original Member has no saved conversation: {evidence}"
            ))
        })?;
    let old_pane = old.pane.clone();
    let same_pane = std::env::var_os("AZAMI_E2E_RETAIN_TERMINAL").is_some();
    let new_pane = if same_pane {
        old_pane.clone()
    } else {
        host.workspace_pane(world.root()).await?
    };

    let target = format!("id={}", team.members[0]);
    let message_body = "Message sent before the conversation was resumed.";
    let task_body = "Task created before the conversation was resumed. Reply with OK.";
    let continued: Result<()> = async {
        host.submit_prompt(&old_pane, "/exit").await?;
        await_shell(&host, &old_pane, &world).await?;
        let message = windows.lead.member.sends_to(&target, message_body).await?;
        let created = windows
            .lead
            .member
            .invoke(&["task", "create", &target, "--summary", task_body], None)
            .await?;
        let task = created["result"]["task_id"]
            .as_str()
            .ok_or_else(|| io::Error::other(format!("Task creation omitted its ID: {created}")))?;

        host.invoke(&["pane", "rename", &new_pane, "resumed"])
            .await?;
        let mut resumed = if claude {
            host.resume_real_claude(&world, provider, &old.label, &new_pane, session)
                .await?
        } else {
            let mut resumed = host
                .resume_real_codex(&world, provider, "resumed", &new_pane, session)
                .await?
                .with_identity("codex", session.to_owned());
            resumed.use_codex_session(session)?;
            resumed
        };
        windows
            .lead
            .member
            .await_target_labels(&["resumed"])
            .await?;
        if !claude {
            let visible = host
                .output(&[
                    "pane", "read", &new_pane, "--source", "recent", "--lines", "200",
                ])
                .await?;
            if !visible.status.success()
                || !String::from_utf8_lossy(&visible.stdout).contains(marker)
            {
                return Err(
                    io::Error::other("the resumed Codex did not show the original turn").into(),
                );
            }
        }
        if let Err(error) = resumed.conversation_shows_once(message_body).await {
            let roster = windows
                .lead
                .member
                .invoke(&["team", "show", &team.id], None)
                .await;
            println!("Coordinator roster after resume without input: {roster:?}");
            return Err(error);
        }
        let evidence = host.invoke(&["pane", "get", &new_pane]).await?;
        let observed = &evidence["result"]["pane"]["agent_session"]["value"];
        if claude && (observed != session || !resumed.has_input_line(marker)?) {
            return Err(
                io::Error::other(format!("Claude did not reopen {session}: {observed}")).into(),
            );
        }
        println!("Resumed pane {new_pane}; Herdr session observation: {observed}");
        println!("Original Message {message} reached the resumed Member");
        await_task_delivery(
            &mut windows.lead.member,
            &resumed,
            &team.id,
            task,
            task_body,
        )
        .await?;
        resumed.await_turn_after(task_body).await?;
        let authority = resumed
            .invoke(&["member", "show", "--team", &team.id], None)
            .await?;
        let actor = &authority["result"]["contexts"][0]["actor"];
        if actor["member_id"] != team.members[0] || actor["team_id"] != team.id {
            return Err(io::Error::other(format!(
                "resumed Member did not inherit the Member: {authority}"
            ))
            .into());
        }
        println!(
            "Resumed Member {} kept Member {}",
            new_pane, team.members[0]
        );

        if !same_pane {
            let mut stale =
                Window::start(&world, &host, provider, "previous-window", &old_pane).await?;
            let refused = stale
                .member
                .invoke_failure(
                    &["task", "write", task, "-k", "progress"],
                    Some("Old window must not report."),
                )
                .await?;
            if refused["code"] != "member_selection_no_match" {
                return Err(io::Error::other(format!(
                    "expected the old seat to be refused: {refused}"
                ))
                .into());
            }
            println!("Old window refused a Report for {task}: {refused}");
        }

        resumed
            .invoke(
                &["task", "write", task, "-k", "progress"],
                Some("Resumed Member can report."),
            )
            .await?;
        println!("Original Task {task} reached the resumed Member and allowed a Report");
        *old = Window {
            pane: new_pane.clone(),
            label: "resumed".into(),
            member: resumed,
        };
        Ok(())
    }
    .await;
    if let Err(error) = &continued {
        eprintln!("Cross-window continuation failed: {error}");
        record_screen(&host, &old_pane).await;
        record_screen(&host, &new_pane).await;
    }

    let checked = match continued {
        Ok(()) => {
            windows
                .check_roles(&team, None, None, &[], &[], roles)
                .await
        }
        Err(error) => Err(error),
    };
    let stopped = host.stop().await;
    let finished = world.finish().await;
    checked?;
    stopped?;
    finished
}

pub(super) async fn resume_coordinator(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    coordinator: &Provider,
    provider: &Provider,
) -> Result<()> {
    let real = AgentMode::selected()? == AgentMode::Real;
    let mut world = if real {
        World::start_real(binary, peer).await?
    } else {
        World::start(binary, peer).await?
    };
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut windows = TeamPanes::start(&world, &host, "recovery", coordinator, provider).await?;
    windows.await_windows().await?;
    let team = windows.form("coordinator-recovery").await?;
    let old_pane = windows.lead.pane.clone();
    let original = windows
        .lead
        .member
        .invoke(&["member", "show", "--team", &team.id], None)
        .await?;
    println!("Original coordinator proof: {original}");
    let session = if real {
        let evidence = host.invoke(&["pane", "get", &old_pane]).await?;
        evidence["result"]["pane"]["agent_session"]["value"]
            .as_str()
            .map(str::to_owned)
    } else {
        windows.lead.member.session_id().map(str::to_owned)
    }
    .ok_or_else(|| io::Error::other("original coordinator has no saved conversation"))?;
    let old_target = original["result"]["contexts"][0]["result"]["member_overview"]["members"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["member_id"] == "lead"))
        .and_then(|row| row["seat"]["pane_id"].as_str())
        .ok_or_else(|| io::Error::other("original coordinator has no published seat"))?;
    let gate_missing = !real && std::env::var_os("AZAMI_E2E_GATE_MISSING_REPORT").is_some();
    let new_pane = host.workspace_pane(world.root()).await?;
    let outcome: Result<()> = async {
        let worker = &mut windows.members[0].member;
        let target = format!("id={}", team.members[0]);
        let summary = "Task to report to the closed Herdr coordinator.";
        let task = windows
            .lead
            .member
            .invoke(&["task", "create", &target, "--summary", summary], None)
            .await?;
        let task = task["result"]["task_id"]
            .as_str()
            .ok_or_else(|| io::Error::other("Task creation omitted its ID"))?;
        await_task_delivery(&mut windows.lead.member, worker, &team.id, task, summary).await?;

        if real {
            host.submit_prompt(&old_pane, "/exit").await?;
            await_shell(&host, &old_pane, &world).await?;
        }
        host.invoke(&["pane", "close", &old_pane]).await?;
        wait_for_departure(worker, world.deadline.at(), old_target).await?;
        let departed = std::time::Instant::now();
        let body = "Result recorded while the Herdr coordinator was closed.";
        let report = worker
            .invoke(&["task", "write", task, "-k", "result"], Some(body))
            .await?;
        let recorded = std::time::Instant::now();
        println!("Closed coordinator Result recorded after {} ms: {report}", departed.elapsed().as_millis());
        if gate_missing {
            worker.conversation_shows_once(body).await?;
            println!("Sender received the missing-window notice after {} ms; successor not yet launched", recorded.elapsed().as_millis());
            if let Some(delay) = std::env::var_os("AZAMI_E2E_GATE_RECOVERY_MS") {
                let wait = std::time::Duration::from_millis(delay.to_string_lossy().parse()?);
                let mut reads = 0;
                while reads < 3 || recorded.elapsed() < wait {
                    wait_for_departure(worker, world.deadline.at(), old_target).await?;
                    reads += 1;
                }
            }
        }

        host.invoke(&["pane", "rename", &new_pane, "recovered"])
            .await?;
        let mut lead = if real {
            host.resume_real_claude(&world, coordinator, &windows.lead.label, &new_pane, &session)
                .await?
        } else {
            host.resume_member(&world, coordinator, "recovered", &new_pane, &session).await?
        };
        let ready = std::time::Instant::now();
        if let Err(error) = lead.conversation_shows_once(body).await {
            let seat = ["member", "show", "--team", &team.id];
            let panes = ["pane", "list"];
            let process = ["pane", "process-info", "--pane", &new_pane];
            match timeout_at(world.deadline.at(), async {
                tokio::join!(
                    lead.cli_response(&seat, None),
                    worker.cli_response(&panes, None),
                    host.invoke(&process),
                )
            })
            .await
            {
                Ok((seat, panes, process)) => eprintln!(
                    "Coordinator recovery evidence: old={old_pane} new={new_pane} seat={seat:?} worker_panes={panes:?} process={process:?}"
                ),
                Err(_) => eprintln!(
                    "Coordinator recovery evidence: old={old_pane} new={new_pane} scene deadline expired"
                ),
            }
            return Err(error);
        }
        println!("Original Result received {} ms after successor CLI readiness, {} ms after report commit", ready.elapsed().as_millis(), recorded.elapsed().as_millis());
        let shown = lead
            .invoke(&["member", "show", "--team", &team.id], None)
            .await?;
        let actor = &shown["result"]["contexts"][0]["actor"];
        let current = host.invoke(&["pane", "get", &new_pane]).await?;
        if actor["member_id"] != "lead"
            || actor["team_id"] != team.id
            || current["result"]["pane"]["agent_session"]["value"] != session
        {
            return Err(io::Error::other(format!(
                "the new pane did not recover the coordinator: {shown}; {current}"
            ))
            .into());
        }
        println!("Original coordinator and Result recovered in {new_pane}: {shown}");
        windows.lead = Window {
            pane: new_pane.clone(),
            label: "recovered".into(),
            member: lead,
        };
        windows.check_alone(&team).await
    }
    .await;
    if let Err(error) = &outcome {
        eprintln!("Coordinator recovery failed: {error}");
        record_screen(&host, &old_pane).await;
        record_screen(&host, &new_pane).await;
    }
    let stopped = host.stop().await;
    let finished = world.finish().await;
    outcome?;
    stopped?;
    finished
}

async fn record_screen(host: &Session, pane: &str) {
    if let Ok(output) = host
        .output(&["pane", "read", pane, "--source", "visible"])
        .await
    {
        eprintln!(
            "Screen {pane}:\n{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}
