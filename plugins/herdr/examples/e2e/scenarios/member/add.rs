//! Seat the intended panes when four windows share a display name.

use std::{io, path::Path};

use azami_e2e::{
    Result, World,
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    trace::Signal,
    world::formation::starts_team,
};

use crate::real::Session;

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = World::start(binary, peer).await?;
            let host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;

            let lead_pane = host.workspace_pane(world.root()).await?;
            let mut lead = host.start_member(&world, first, "lead", &lead_pane).await?;
            let mut panes = Vec::new();
            for (name, provider) in [
                ("first", first),
                ("second", second),
                ("neighbor-first", second),
                ("neighbor-second", first),
            ] {
                let pane = host.workspace_pane(world.root()).await?;
                host.invoke(&["pane", "rename", &pane, "same-window"])
                    .await?;
                let member = host.start_member(&world, provider, name, &pane).await?;
                panes.push((pane, member));
            }
            let team = starts_team(&mut lead, "same-label").await?;
            lead.await_targets(panes.len() + 1).await?;
            let inventory = lead.invoke(&["pane", "list"], None).await?;
            let targets = inventory["result"]["contexts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|context| context["actor"]["team_id"] == team)
                .flat_map(|context| {
                    context["result"]["targets"]
                        .as_array()
                        .into_iter()
                        .flatten()
                });
            let candidates: Vec<_> = targets
                .filter(|pane| pane["label"] == "same-window" && pane["eligible"] == true)
                .filter_map(|pane| pane["target_id"].as_str())
                .collect();
            if candidates.len() != panes.len()
                || panes
                    .iter()
                    .any(|(pane, _)| !candidates.contains(&pane.as_str()))
            {
                return Err(io::Error::other(format!(
                    "same-name panes were not published: {inventory}"
                ))
                .into());
            }
            let first_selection = format!("first@{}", panes[0].0);
            let second_selection = format!("second@{}", panes[1].0);
            let seating = Signal::begin("Herdr Member seating by public pane ID");
            let added = lead
                .invoke(
                    &[
                        "member",
                        "add",
                        "--team",
                        &team,
                        "--new-role",
                        &first_selection,
                        "--new-role",
                        &second_selection,
                    ],
                    None,
                )
                .await
                .inspect_err(|_| seating.missing())?;
            seating.seen("member add accepted both public pane IDs");
            let added_member = |role: &str| {
                added["result"]["added"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|row| row["role_id"] == role)
                    .and_then(|row| row["member_id"].as_str())
                    .ok_or_else(|| io::Error::other(format!("missing added Role {role}: {added}")))
            };
            let ([(_, a), (_, b)], unseated) = panes.split_at_mut(2) else {
                return Err(io::Error::other("expected two selected panes").into());
            };
            let other_windows: Vec<_> = unseated.iter().map(|(_, member)| member).collect();
            let mut check = TeamCheck::new(&team);
            check.other_windows = &other_windows;
            assert_team_alive(
                check,
                [
                    Seat::new("lead", "lead", &mut lead),
                    Seat::new(added_member("first")?, "first", a),
                    Seat::new(added_member("second")?, "second", b),
                ],
            )
            .await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}
