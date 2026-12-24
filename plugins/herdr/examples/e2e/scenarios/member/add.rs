//! Seat the intended panes when four windows share a display name.

use std::{io, path::Path};

use azami_e2e::{
    Result, World,
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    world::formation::starts_team,
};

use crate::{
    formation::{TeamPanes, Window, split},
    real::Session,
};

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    let same_name = same_name(binary, peer, herdr, providers).await;
    if let Err(error) = &same_name {
        eprintln!("Same-name pane selection: {error}");
    }
    let picker = picker(binary, peer, herdr, providers).await;
    if let Err(error) = &picker {
        eprintln!("Picker pane selection: {error}");
    }
    same_name.and(picker)
}

async fn same_name(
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
                ("first", second),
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
                .await?;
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

async fn picker(binary: &Path, peer: &Path, herdr: &Path, providers: &[&Provider]) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = World::start(binary, peer).await?;
            let repository = world
                .command(Path::new("/usr/bin/git"))?
                .args(["init", "--quiet"])
                .output()
                .await?;
            if !repository.status.success() {
                return Err(io::Error::other(format!(
                    "Picker fixture could not create its repository: {}",
                    String::from_utf8_lossy(&repository.stderr)
                ))
                .into());
            }
            let host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut windows = TeamPanes::start(&world, &host, "picker", first, second).await?;
            windows.await_windows().await?;
            let team = starts_team(&mut windows.lead.member, "picker-add").await?;
            let added = windows
                .lead
                .member
                .invoke(
                    &[
                        "member",
                        "add",
                        "--new-role",
                        "first@picker-b",
                        "--team",
                        &team,
                    ],
                    None,
                )
                .await?;
            let first_id = added["result"]["added"][0]["member_id"]
                .as_str()
                .ok_or_else(|| io::Error::other(format!("member add omitted the ID: {added}")))?;

            let source = &windows.lead.pane;
            let pane = open_picker(&world, &host, source).await?;

            visible(&host, &pane, "--match", "picker-add").await?;
            review_second_seat(&host, &pane).await?;

            // Keep the pending review open across the Worker replacement.
            world.stop_worker().await?;
            host.invoke(&["pane", "close", &windows.members[1].pane])
                .await?;
            let replacement_pane = split(&host, source).await?;
            world.start_worker().await?;
            let replacement = Window::start(
                &world,
                &host,
                first,
                "picker-c-replacement",
                &replacement_pane,
            )
            .await?;
            host.invoke(&["pane", "rename", &replacement_pane, "picker-c"])
                .await?;
            windows
                .lead
                .member
                .await_target_labels(&["picker-c"])
                .await?;
            windows.members[1] = replacement;

            host.invoke(&["pane", "send-keys", &pane, "c"]).await?;
            visible(
                &host,
                &pane,
                "--match",
                "A selected window or the seating plan changed.",
            )
            .await?;
            println!("Picker refused the stale seat review after Worker replacement");
            let status = windows
                .lead
                .member
                .invoke(&["team", "show", &team], None)
                .await?;
            assert_eq!(
                status["result"]["contexts"][0]["result"]["seated_roles"], 2,
                "{status}"
            );

            host.invoke(&["pane", "send-keys", &pane, "r"]).await?;
            visible(&host, &pane, "--match", "picker-add").await?;
            review_second_seat(&host, &pane).await?;
            host.invoke(&["pane", "send-keys", &pane, "c"]).await?;
            visible(&host, &pane, "--match", "Seats added.").await?;
            let shown = windows.members[1]
                .member
                .invoke(&["member", "show", "--team", &team], None)
                .await?;
            let second_id = shown["result"]["contexts"][0]["actor"]["member_id"]
                .as_str()
                .ok_or_else(|| {
                    io::Error::other(format!("Picker target did not become seated: {shown}"))
                })?;
            let [a, b] = &mut windows.members;
            assert_team_alive(
                TeamCheck::new(&team),
                [
                    Seat::new("lead", "lead", &mut windows.lead.member),
                    Seat::new(first_id, "first", &mut a.member),
                    Seat::new(second_id, "second", &mut b.member),
                ],
            )
            .await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}

async fn review_second_seat(host: &Session, pane: &str) -> Result<()> {
    visible(host, pane, "--match", "picker-c").await?;
    let screen = host
        .output(&["pane", "read", pane, "--source", "visible"])
        .await?;
    let screen = String::from_utf8_lossy(&screen.stdout);
    let rows: Vec<_> = screen
        .lines()
        .filter(|row| {
            row.split_whitespace()
                .any(|word| word.starts_with('#') || word.starts_with("❯#"))
        })
        .collect();
    let current = rows.iter().position(|row| row.contains('❯'));
    let target = rows.iter().position(|row| row.contains("picker-c"));
    let (Some(current), Some(target)) = (current, target) else {
        return Err(io::Error::other(format!("Picker selection is missing: {screen}")).into());
    };
    if current != target {
        let direction = if current < target { "down" } else { "up" };
        let mut keys = vec!["pane", "send-keys", pane];
        keys.extend(std::iter::repeat_n(direction, current.abs_diff(target)));
        host.invoke(&keys).await?;
    }
    visible(host, pane, "--regex", "❯[^\\n]*picker-c").await?;
    host.invoke(&["pane", "send-keys", pane, "n"]).await?;
    visible(host, pane, "--match", "New Role").await?;
    host.invoke(&["pane", "send-text", pane, "second"]).await?;
    host.invoke(&["pane", "send-keys", pane, "enter", "enter"])
        .await?;
    visible(host, pane, "--match", "Review seats to add").await?;
    Ok(())
}

async fn visible(host: &Session, pane: &str, matcher: &str, expected: &str) -> Result<()> {
    if let Err(error) = host
        .invoke(&[
            "pane",
            "wait-output",
            pane,
            "--source",
            "visible",
            matcher,
            expected,
            "--timeout",
            "8000",
        ])
        .await
    {
        let screen = host
            .output(&["pane", "read", pane, "--source", "visible"])
            .await?;
        return Err(io::Error::other(format!(
            "{error}\n{}",
            String::from_utf8_lossy(&screen.stdout)
        ))
        .into());
    }
    Ok(())
}

async fn open_picker(world: &World, host: &Session, source: &str) -> Result<String> {
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/popup");
    host.invoke(&["plugin", "link", manifest, "--enabled"])
        .await?;
    let command = world.cli()?;
    let mut args = vec![
        "plugin".into(),
        "pane".into(),
        "open".into(),
        "--plugin".into(),
        "azami".into(),
        "--entrypoint".into(),
        "picker".into(),
        "--placement".into(),
        "zoomed".into(),
        "--target-pane".into(),
        source.into(),
        "--env".into(),
        "AZAMI_LANG=en".into(),
    ];
    for (name, value) in command.as_std().get_envs() {
        if let Some(value) = value {
            args.push("--env".into());
            args.push(format!(
                "{}={}",
                name.to_string_lossy(),
                value.to_string_lossy()
            ));
        }
    }
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let opened = host.invoke(&args).await?;
    opened["result"]["plugin_pane"]["pane"]["pane_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| {
            io::Error::other(format!("Herdr Picker omitted its pane ID: {opened}")).into()
        })
}
