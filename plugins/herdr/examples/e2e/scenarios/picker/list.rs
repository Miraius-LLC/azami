//! Compare the Team directory in the Picker and CLI from the same seat.

use std::{collections::BTreeSet, io, path::Path};

use azami_e2e::{
    Result, World,
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    world::formation::starts_team,
};

use crate::{
    formation::{Window, split},
    picker_add,
    real::Session,
};

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    [coordinator, neighbor]: [&Provider; 2],
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    picker_add::init_repository(&world).await?;
    let host = Session::start(herdr, &world).await?;
    host.enable_worker(&world)?;
    std::fs::write(
        world.root().join("config/azami/worker.toml"),
        "[worker]\ndisplay_name = 'Primary workstation'\n",
    )?;
    world.start_worker().await?;
    let other = world
        .join_node()
        .await?
        .ok_or_else(|| io::Error::other("requires two Nodes"))?;
    let pane = host.workspace_pane(world.root()).await?;
    let member_pane = split(&host, &pane).await?;
    let mut local = Window::start(&world, &host, coordinator, "directory-lead", &pane).await?;
    let mut teammate =
        Window::start(&world, &host, neighbor, "directory-member", &member_pane).await?;
    let mut remote = neighbor.start(&other, "remote-lead").await?;
    let local_name = "picker-local";
    let remote_name = "picker-remote";
    let local_team = starts_team(&mut local.member, local_name).await?;
    let remote_team = starts_team(&mut remote, remote_name).await?;

    let checked = async {
        let target = local.member.await_adapter_seating_target(&member_pane).await?;
        let target = format!("reviewer@{target}");
        let added = local.member.invoke(&["member", "add", "--new-role", &target], None).await?;
        let member = added["result"]["added"][0]["member_id"]
            .as_str()
            .ok_or_else(|| io::Error::other("member add omitted the ID"))?;
        let directory = local.member.invoke(&["team", "list"], None).await?;
        let teams = directory["result"]["teams"]
            .as_array()
            .ok_or_else(|| io::Error::other(format!("missing Team directory: {directory}")))?;
        let names = teams
            .iter()
            .filter_map(|row| row["team_name"].as_str())
            .collect::<BTreeSet<_>>();
        let nodes = teams
            .iter()
            .filter_map(|row| row["coordinator_node_id"].as_str())
            .collect::<BTreeSet<_>>();
        if names != BTreeSet::from([local_name, remote_name])
            || nodes.len() != 2
            || directory["actor"]["mode"] != "member"
        {
            return Err(io::Error::other(format!(
                "seated CLI did not read the two fixture Nodes' Teams: {directory}"
            ))
            .into());
        }

        let (picker, screen) = open_teams(&world, &host, &pane).await?;
        if !names.iter().all(|name| screen.contains(name))
            || !screen.lines().any(|line| {
                line.contains("Active Teams") && line.contains(&format!("{} teams", names.len()))
            })
        {
            return Err(io::Error::other(format!(
                "Picker directory differs from seated CLI {directory}:\n{screen}"
            ))
            .into());
        }

        assert!(screen.lines().any(|line| line.contains('❯') && line.contains(local_name)), "{screen}");
        for name in ["Primary workstation", "Unnamed machine"] {
            let heading = format!("│ {name} ");
            assert_eq!(screen.lines().filter(|line| line.trim_start().starts_with(&heading)).count(), 1, "{screen}");
        }
        host.invoke(&["pane", "send-keys", &picker, "down"]).await?;
        picker_add::visible(&host, &picker, "--regex", r"❯[^\n]*picker-remote").await?;
        host.invoke(&["pane", "send-keys", &picker, "r"]).await?;
        picker_add::visible(&host, &picker, "--regex", r"❯[^\n]*picker-remote").await?;
        host.invoke(&["pane", "send-keys", &picker, "up"]).await?;
        picker_add::visible(&host, &picker, "--regex", r"❯[^\n]*picker-local").await?;
        let agent = coordinator.terminal_agent();
        let session = local.member.session_id().ok_or_else(|| io::Error::other("fixture omitted the conversation"))?;
        host.invoke(&[
            "pane", "report-agent", &pane, "--source", &format!("herdr:{agent}"),
            "--agent", agent, "--state", "idle", "--agent-session-id", session,
        ]).await?;
        // The rename publishes the updated inventory, including the idle state.
        host.invoke(&["pane", "rename", &pane, "directory-idle"]).await?;
        local.member.await_target_labels(&["directory-idle"]).await?;
        let view = local.member.invoke(&["team", "show", &local_team], None).await?;
        let current = view["result"]["contexts"][0]["result"]["member_overview"]["members"]
            .as_array().into_iter().flatten().find(|row| row["role_id"] == "lead")
            .ok_or_else(|| io::Error::other("Team status omitted the coordinator Role"))?;
        let coordinator_id = current["member_id"]
            .as_str()
            .ok_or_else(|| io::Error::other("Team status omitted the coordinator"))?;
        let observation = &current["observation"];
        let activity = match observation["activity"].as_str() {
            Some(activity @ ("idle" | "working" | "blocked" | "done" | "unknown"))
                if observation["availability"] == "available"
                    && observation["continuity"] == "current" => activity,
            _ => return Err(io::Error::other(format!("CLI has no current coordinator observation: {view}")).into()),
        };
        host.invoke(&["pane", "send-keys", &picker, "enter"]).await?;
        let (key, japanese_status) = match activity {
            "idle" => ("herdr-picker-activity-idle", "空き"),
            "working" => ("herdr-picker-activity-working", "作業中"),
            "blocked" => ("herdr-picker-blocked-badge", "人の確認待ち"),
            "done" => ("herdr-picker-activity-done", "応答完了"),
            _ => ("herdr-picker-activity-unknown", "不明"),
        };
        let status = picker_add::copy(key)?;
        picker_add::visible(&host, &picker, "--regex", &format!(r"lead[^\n]*\b{status}\b")).await?;

        let denied = local.member.invoke_failure(&["team", "show", &remote_team], None).await?;
        if !matches!(denied["code"].as_str(), Some("member_selection_no_match" | "team_not_found" | "team_actor_required")) {
            return Err(io::Error::other(format!("CLI did not report a status access limit: {denied}")).into());
        }
        host.invoke(&["pane", "send-keys", &picker, "down", "enter"]).await?;
        picker_add::visible(&host, &picker, "--match", "This window cannot read the selected Team's status.").await?;
        println!("Seated directory: 2 Teams on 2 Nodes, local coordinator state {activity}, remote status denied in CLI and Picker.");
        host.invoke(&["pane", "send-keys", &picker, "q"]).await?;

        let picker = picker_add::open_picker_in(&world, &host, &pane, "ja").await?;
        picker_add::visible(&host, &picker, "--match", "席の選択").await?;
        host.invoke(&["pane", "send-keys", &picker, "right"]).await?;
        let screen = picker_add::completed_screen(
            &host, &picker, "--regex", r"稼働中のチーム[^\n]*2件",
        ).await?;
        assert!(screen.lines().any(|line| line.contains("稼働中のチーム") && line.contains("2件")), "{screen}");
        assert!(screen.lines().any(|line| line.contains('❯') && line.contains(local_name)), "{screen}");
        host.invoke(&["pane", "send-keys", &picker, "enter"]).await?;
        picker_add::visible(&host, &picker, "--regex", &format!(r"lead[^\n]*{japanese_status}")).await?;
        println!("Japanese coordinator activity: {japanese_status}.");
        host.invoke(&["pane", "send-keys", &picker, "q"]).await?;

        let vacant = host.workspace_pane(world.root()).await?;
        let mut unseated = Window::start(&world, &host, coordinator, "unseated-directory", &vacant).await?;
        unseated.member.await_target_labels(&["unseated-directory"]).await?;
        let enrolled = unseated.member.invoke(&["team", "list"], None).await?;
        let enrolled_rows = enrolled["result"]["teams"].as_array();
        if enrolled["actor"]["mode"] != "enrolled_node"
            || !matches!(enrolled_rows.map(Vec::as_slice), Some([row]) if row["team_id"] == local_team)
        {
            return Err(io::Error::other(format!("unseated CLI did not read only the local Team: {enrolled}")).into());
        }
        let (picker, screen) = open_teams(&world, &host, &vacant).await?;
        if !screen.contains(local_name) || screen.contains(remote_name)
            || !screen.lines().any(|line| line.contains("Active Teams") && line.contains("1 teams"))
        {
            return Err(io::Error::other(format!("Picker directory differs from unseated CLI {enrolled}:\n{screen}")).into());
        }
        host.invoke(&["pane", "send-keys", &picker, "enter"]).await?;
        picker_add::visible(&host, &picker, "--match", "State unavailable").await?;
        println!("Unseated directory: local Team only, activity unavailable from enrolled Node read.");
        host.invoke(&["pane", "send-keys", &picker, "q"]).await?;
        let denied = teammate.member.invoke_failure(&["team", "list"], None).await?;
        if denied["code"] != "team_actor_required" {
            return Err(io::Error::other(format!("Member's CLI directory refusal changed: {denied}")).into());
        }
        let picker = picker_add::open_picker_in(&world, &host, &member_pane, "ja").await?;
        picker_add::visible(&host, &picker, "--match", "席の選択").await?;
        host.invoke(&["pane", "send-keys", &picker, "right"]).await?;
        let screen = picker_add::completed_screen(
            &host, &picker, "--regex", r"稼働中のチーム[^\n]*1件",
        ).await?;
        if !screen.contains(local_name) || screen.contains(remote_name)
            || !screen.lines().any(|line| line.trim_start().starts_with("│ 自分のチーム "))
            || !screen.lines().any(|line| line.contains("稼働中のチーム") && line.contains("1件"))
        {
            return Err(io::Error::other(format!("Member's Picker must show only their Team under its own heading:\n{screen}")).into());
        }
        println!("Japanese Member Team tab:\n{screen}");
        host.invoke(&["pane", "send-keys", &picker, "enter"]).await?;
        picker_add::visible(&host, &picker, "--regex", r"picker-local[^\n]*2席").await?;
        println!("Member directory: own Team only and its details, CLI directory refused.");
        host.invoke(&["pane", "send-keys", &picker, "right"]).await?;
        picker_add::visible(&host, &picker, "--match", "ログイン時に起動する Worker").await?;
        let screen = picker_add::completed_screen(
            &host, &picker, "--regex", r"状態: (未設定|確認できません)",
        ).await?;
        assert!(
            (screen.contains("状態: 未設定") || screen.contains("状態: 確認できません"))
                && !screen.contains("止まっています")
                && !screen.contains("azami node add"),
            "{screen}",
        );
        println!("Japanese Settings tab with a foreground Worker:\n{screen}");
        host.invoke(&["pane", "send-keys", &picker, "q"]).await?;
        assert_team_alive(
            TeamCheck { other_teams: &[&remote_team], ..TeamCheck::new(&local_team) },
            [
                Seat::new(coordinator_id, "lead", &mut local.member),
                Seat::new(member, "reviewer", &mut teammate.member),
            ],
        ).await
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

async fn open_teams(world: &World, host: &Session, source: &str) -> Result<(String, String)> {
    let picker = picker_add::open_picker(world, host, source).await?;
    picker_add::visible(host, &picker, "--match", "Picker").await?;
    // Enter through Settings while the opening seat read may still be in flight.
    host.invoke(&["pane", "send-keys", &picker, "left", "left"])
        .await?;
    let screen =
        picker_add::completed_screen(host, &picker, "--regex", r"Active Teams[^\n]*\d+ teams")
            .await?;
    Ok((picker, screen))
}
