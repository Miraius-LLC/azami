//! Resume a saved conversation in the original Herdr pane and in a new pane.

use std::{io, path::Path};

use azami_e2e::{
    Result, World,
    counts::RESTART_ROUNDS,
    providers::Provider,
    scenarios::verify_reopened_member,
    team::await_task_delivery,
    world::{AgentMode, departure::wait_for_departure},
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
    if AgentMode::selected()? == AgentMode::Real {
        let codex = providers
            .iter()
            .find(|provider| provider.terminal_agent() == "codex")
            .ok_or_else(|| io::Error::other("the cross-window scene requires Codex"))?;
        return real_cross_window(binary, peer, herdr, providers[0], codex).await;
    }
    let same = resume(binary, peer, herdr, providers, true).await;
    if let Err(error) = &same {
        eprintln!("K2a same pane: {error}");
    }
    let other = resume(binary, peer, herdr, providers, false).await;
    if let Err(error) = &other {
        eprintln!("K2d other pane: {error}");
    }
    same.and(other)
}

async fn resume(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
    same_pane: bool,
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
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
                } else {
                    host.invoke(&["pane", "close", &old.pane]).await?;
                    wait_for_departure(&mut main.lead.member, world.deadline.at(), &old.pane)
                        .await?;
                    host.workspace_pane(world.root()).await?
                };

                let body = format!("Message {round} sent while the conversation is offline.");
                let message_id = main.lead.member.sends_to(&recipient, &body).await?;
                let label = format!("resumed-{round}");
                let reopened = host
                    .resume_member(&world, second, &label, &pane, &session)
                    .await?;
                host.invoke(&["pane", "rename", &pane, &label]).await?;
                main.lead.member.await_target_labels(&[&label]).await?;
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
    codex: &Provider,
) -> Result<()> {
    let mut world = World::start_real(binary, peer).await?;
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut windows =
        TeamPanes::start_with_first_input(&world, &host, "continuation", coordinator, codex, true)
            .await?;
    windows.await_windows().await?;
    let roles = ["reviewer", "verifier"];
    let team = windows.form_as("continuation", roles).await?;
    let [old, fresh] = &mut windows.members;
    let probe = std::env::var_os("AZAMI_E2E_RESUME_PROBE");
    let explicit = std::env::var_os("AZAMI_E2E_EXPLICIT_RESUME_MOVE").is_some();

    let marker = "Save this conversation for the continuation check.";
    host.submit_prompt(&old.pane, marker).await?;
    old.member.await_turn_after(marker).await?;
    let evidence = host.invoke(&["pane", "get", &old.pane]).await?;
    let session = evidence["result"]["pane"]["agent_session"]["value"]
        .as_str()
        .ok_or_else(|| {
            io::Error::other(format!(
                "original Codex has no saved conversation: {evidence}"
            ))
        })?;
    let old_pane = old.pane.clone();
    let fresh_pane = fresh.pane.clone();
    let new_pane = host.workspace_pane(world.root()).await?;

    let target = format!("id={}", team.members[0]);
    let message_body = "Message sent before the conversation was resumed.";
    let task_body = "Task created before the conversation was resumed. Reply with OK.";
    let continued: Result<()> = async {
        exit_codex(&host, &world, &old_pane, "Normal exit").await?;
        if explicit {
            host.invoke(&["pane", "close", &old_pane]).await?;
            wait_for_departure(&mut windows.lead.member, world.deadline.at(), &old_pane).await?;
        }
        let pending = if probe.is_none() || explicit {
            let message = windows.lead.member.sends_to(&target, message_body).await?;
            let created = windows
                .lead
                .member
                .invoke(&["task", "create", &target, "--summary", task_body], None)
                .await?;
            let task = created["result"]["task_id"].as_str().ok_or_else(|| {
                io::Error::other(format!("Task creation omitted its ID: {created}"))
            })?;

            Some((message, task.to_owned()))
        } else {
            None
        };

        host.invoke(&["pane", "rename", &new_pane, "resumed"])
            .await?;
        let mut resumed = host
            .resume_real_codex(&world, codex, "resumed", &new_pane, session)
            .await?
            .with_identity("codex", session.to_owned());
        resumed.use_codex_session(session)?;
        windows
            .lead
            .member
            .await_target_labels(&["resumed"])
            .await?;
        let visible = host
            .output(&["pane", "read", &new_pane, "--source", "visible"])
            .await?;
        if !visible.status.success() || !String::from_utf8_lossy(&visible.stdout).contains(marker) {
            return Err(
                io::Error::other("the resumed Codex did not show the original turn").into(),
            );
        }
        let evidence = host.invoke(&["pane", "get", &new_pane]).await?;
        let observed = &evidence["result"]["pane"]["agent_session"]["value"];
        println!(
            "Original Codex turn visible in {new_pane}; Herdr session observation: {observed}"
        );
        if let Some(probe) = &probe {
            let processes = process_info(&host, &new_pane).await?;
            let output = tokio::process::Command::new("ruby")
                .arg(probe)
                .arg(processes.to_string())
                .arg(session)
                .arg(if explicit { "true" } else { "false" })
                .arg(world.root())
                .kill_on_drop(true)
                .output()
                .await?;
            println!("Resume probe: {}", String::from_utf8_lossy(&output.stdout));
            if !output.status.success() {
                let error = String::from_utf8_lossy(&output.stderr);
                return Err(io::Error::other(error.into_owned()).into());
            }
            if !explicit {
                await_shell(&host, &new_pane, &world).await?;
                let after = process_info(&host, &new_pane).await?;
                println!("Forced exit before={processes} after={after}");
                return Ok(());
            }
            host.submit_prompt(&new_pane, "Publish the resumed conversation.")
                .await?;
            resumed
                .await_turn_after("Publish the resumed conversation.")
                .await?;
            let inventory = windows.lead.member.invoke(&["pane", "list"], None).await?;
            let targets = &inventory["result"]["targets"];
            let destination = targets
                .as_array()
                .into_iter()
                .flatten()
                .find(|row| row["label"] == "resumed")
                .and_then(|row| row["target_id"].as_str())
                .unwrap_or(&new_pane);
            let args = [
                "member",
                "move",
                &team.members[0],
                destination,
                "--team",
                &team.id,
            ];
            let moved = windows.lead.member.invoke(&args, None).await?;
            println!("Explicit move: {moved}");
        }
        let (message, task) =
            pending.ok_or_else(|| io::Error::other("no pending work for resume"))?;
        let task = task.as_str();
        if let Err(error) = resumed.conversation_shows_once(message_body).await {
            let roster = windows
                .lead
                .member
                .invoke(&["team", "show", &team.id], None)
                .await;
            println!("Coordinator roster after resume without input: {roster:?}");
            return Err(error);
        }
        println!("Original Message {message} reached the resumed Codex");
        let authority = resumed
            .invoke(&["member", "show", "--team", &team.id], None)
            .await?;
        let actor = &authority["result"]["contexts"][0]["actor"];
        if actor["member_id"] != team.members[0] || actor["team_id"] != team.id {
            return Err(io::Error::other(format!(
                "resumed Codex did not inherit the Member: {authority}"
            ))
            .into());
        }
        println!("Resumed Codex {} kept Member {}", new_pane, team.members[0]);

        if !explicit {
            let mut stale =
                Window::start(&world, &host, codex, "previous-window", &old_pane).await?;
            let refused = stale
                .member
                .invoke_failure(
                    &["task", "write", task, "-k", "progress"],
                    Some("Old window must not report."),
                )
                .await?;
            println!("Old window refused a Report for {task}: {refused}");
        }

        await_task_delivery(
            &mut windows.lead.member,
            &resumed,
            &team.id,
            task,
            task_body,
        )
        .await?;
        resumed
            .invoke(
                &["task", "write", task, "-k", "progress"],
                Some("Resumed Member can report."),
            )
            .await?;
        println!("Original Task {task} reached the resumed Codex and allowed a Report");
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

    let fresh_result: Result<String> = async {
        if std::env::var_os("AZAMI_E2E_MANAGED_RESUME").is_some() || probe.is_some() {
            return Ok(team.members[1].clone());
        }
        exit_codex(&host, &world, &fresh_pane, "Fresh terminal").await?;
        let args = [
            "member",
            "move",
            &team.members[1],
            "--fresh",
            "--team",
            &team.id,
        ];
        let moved = windows.lead.member.invoke(&args, None).await?;
        println!("Fresh transfer response: {moved}");
        let replacement = moved["result"]["successor_member_id"]
            .as_str()
            .filter(|id| !id.is_empty() && *id != team.members[1])
            .ok_or_else(|| {
                io::Error::other(format!("fresh move did not seat a new Member: {moved}"))
            })?;
        Ok(replacement.to_owned())
    }
    .await;
    if let Err(error) = &fresh_result {
        eprintln!("Fresh transfer failed: {error}");
        record_screen(&host, &fresh_pane).await;
    }

    let checked = match continued.and(fresh_result) {
        Ok(replacement) if probe.is_none() || explicit => {
            let team = crate::formation::FormedTeam {
                members: [team.members[0].clone(), replacement],
                ..team
            };
            windows
                .check_roles(&team, None, None, &[], &[], roles)
                .await
        }
        outcome => outcome.map(drop),
    };
    let stopped = host.stop().await;
    let finished = world.finish().await;
    checked?;
    stopped?;
    finished
}

async fn process_info(host: &Session, pane: &str) -> io::Result<serde_json::Value> {
    host.invoke(&["pane", "process-info", "--pane", pane]).await
}

async fn exit_codex(host: &Session, world: &World, pane: &str, label: &str) -> Result<()> {
    let before = process_info(host, pane).await?;
    host.submit_prompt(pane, "/exit").await?;
    await_shell(host, pane, world).await?;
    let after = process_info(host, pane).await?;
    println!("{label} before={before} after={after}");
    Ok(())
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
