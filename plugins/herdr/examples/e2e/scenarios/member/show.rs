//! Resume a saved conversation in the original Herdr pane and in a new pane.

use std::{io, path::Path};

use azami_e2e::{
    Result, World, counts::RESTART_ROUNDS, providers::Provider, scenarios::verify_reopened_member,
    world::departure::wait_for_departure,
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
