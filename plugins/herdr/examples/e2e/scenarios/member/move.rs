//! Run the CLI agent-replacement scenario in both directions through Herdr.

use std::path::Path;

use azami_e2e::{
    Result, World, providers::Provider, scenarios::replace_live_agent, world::formation::SeatedTeam,
};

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
    if std::env::var_os("AZAMI_E2E_CODEX_FRESH_MOVE").is_some() {
        let [coordinator, codex] = providers else {
            return Err(std::io::Error::other("select a coordinator and Codex").into());
        };
        let mut world = World::start(binary, peer).await?;
        let host = Session::start(herdr, &world)
            .await?
            .with_codex_start(azami_e2e::providers::HostedCodexStart::New);
        host.enable_worker(&world)?;
        world.start_worker().await?;
        let mut windows = TeamPanes::start(&world, &host, "fresh", coordinator, codex).await?;
        windows.await_windows().await?;
        let formed = windows
            .form_as("fresh-codex", ["reviewer", "verifier"])
            .await?;
        let [reviewer_id, verifier_id] = formed.members;
        let team = SeatedTeam {
            id: formed.id,
            reviewer_id,
            verifier_id,
        };
        let checked =
            azami_e2e::scenarios::verify_fresh_codex_move(&world, windows.into_members(), team)
                .await;
        let stopped = host.stop().await;
        let finished = world.finish().await;
        checked?;
        stopped?;
        return finished;
    }
    let mut outcome = Ok(());
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            for (old, new) in [(*first, *second), (*second, *first)] {
                let checked = replace(binary, peer, herdr, first, old, new).await;
                if let Err(error) = &checked {
                    eprintln!("Agent replacement {} -> {}: {error}", old.name, new.name);
                }
                outcome = outcome.and(checked);
            }
        }
    }
    outcome
}

async fn replace(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    coordinator: &Provider,
    old: &Provider,
    new: &Provider,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut windows = TeamPanes::start(&world, &host, "move", coordinator, old).await?;
    windows.await_windows().await?;
    let formed = windows
        .form_as("replacement", ["reviewer", "verifier"])
        .await?;
    let [reviewer_id, verifier_id] = formed.members;
    let team = SeatedTeam {
        id: formed.id,
        reviewer_id,
        verifier_id,
    };
    let pane = host.workspace_pane(world.root()).await?;
    let replacement = Window::start(&world, &host, new, "replacement", &pane).await?;
    windows
        .lead
        .member
        .await_target_labels(&[&replacement.label])
        .await?;

    let checked = replace_live_agent(
        &world,
        windows.into_members(),
        team,
        replacement.member,
        replacement.label,
        pane,
    )
    .await;
    let stopped = host.stop().await;
    let finished = world.finish().await;
    checked?;
    stopped?;
    finished
}
