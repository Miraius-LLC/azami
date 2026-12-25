//! Compare the Team directory in the Picker and CLI from the same seat.

use std::{collections::BTreeSet, io, path::Path};

use azami_e2e::{Result, World, providers::Provider, world::formation::starts_team};

use crate::{formation::Window, picker_add, real::Session};

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    [coordinator, neighbor]: [&Provider; 2],
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    picker_add::init_repository(&world).await?;
    let host = Session::start(herdr, world.root(), world.deadline).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let other = world
        .join_node()
        .await?
        .ok_or_else(|| io::Error::other("requires two Nodes"))?;
    let pane = host.workspace_pane(world.root()).await?;
    let mut local = Window::start(&world, &host, coordinator, "directory-lead", &pane).await?;
    let mut remote = neighbor.start(&other, "remote-lead").await?;
    let local_name = "picker-local";
    let remote_name = "picker-remote";
    starts_team(&mut local.member, local_name).await?;
    starts_team(&mut remote, remote_name).await?;

    let checked = async {
        let directory = local.member.invoke(&["team", "list"], None).await?;
        let teams = directory["result"]["teams"]
            .as_array()
            .ok_or_else(|| io::Error::other(format!("missing Team directory: {directory}")))?;
        let names = teams
            .iter()
            .filter_map(|row| row["team_name"].as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            names,
            BTreeSet::from([local_name, remote_name]),
            "{directory}"
        );
        assert_eq!(directory["actor"]["mode"], "member", "{directory}");
        assert_ne!(
            teams[0]["coordinator_node_id"], teams[1]["coordinator_node_id"],
            "{directory}"
        );

        let picker = picker_add::open_picker(&world, &host, &pane).await?;
        picker_add::visible(&host, &picker, "--match", "Picker").await?;
        host.invoke(&["pane", "send-keys", &picker, "tab"]).await?;
        picker_add::visible(&host, &picker, "--regex", r"Active Teams[^\n]*\d+ teams").await?;
        let output = host
            .output(&["pane", "read", &picker, "--source", "visible"])
            .await?;
        let screen = String::from_utf8_lossy(&output.stdout);
        assert!(
            names.iter().all(|name| screen.contains(name))
                && screen.lines().any(|line| line.contains("Active Teams")
                    && line.contains(&format!("{} teams", names.len()))),
            "Picker directory differs from seated CLI {directory}:\n{screen}"
        );
        Ok(())
    }
    .await;
    let host_stopped = host.stop().await.map_err(Into::into);
    let other_stopped = other.finish().await;
    let world_stopped = world.finish().await;
    checked
        .and(host_stopped)
        .and(other_stopped)
        .and(world_stopped)
}
