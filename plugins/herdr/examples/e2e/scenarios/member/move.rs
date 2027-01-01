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
    // The Worker keeps the address it saw first: the host pane or the terminal.
    let target = windows
        .lead
        .member
        .await_adapter_seating_target(&pane)
        .await?;

    let source = windows.members[0].pane.clone();
    let checked = replace_live_agent(
        &world,
        windows.into_members(),
        team,
        replacement.member,
        target.clone(),
        target,
    );
    let checked = tokio::try_join!(checked, async {
        crate::member_show::await_shell(&host, &source, &world).await?;
        host.invoke(&["pane", "close", &source]).await?;
        Ok(())
    });
    let stopped = host.stop().await;
    let finished = world.finish().await;
    checked?;
    stopped?;
    finished
}
