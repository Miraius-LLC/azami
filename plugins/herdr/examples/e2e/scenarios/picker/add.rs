//! Add a working window through the visible Herdr Picker.

use std::{io, path::Path};

use azami_e2e::{
    Member, Result, World,
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    trace::Signal,
    world::formation::starts_team,
};

use crate::{formation::TeamPanes, real::Session};

const TEAM: &str = "picker-add";
const ROLE: &str = "second";

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = World::start(binary, peer).await?;
            let mut git = tokio::process::Command::new("git");
            git.args(["init", "--quiet", "--template="])
                .current_dir(world.root())
                .kill_on_drop(true);
            let repository = tokio::time::timeout_at(world.deadline, git.output()).await??;
            if !repository.status.success() {
                return Err(io::Error::other(format!(
                    "initialize the Picker's shared repository: {}",
                    String::from_utf8_lossy(&repository.stderr)
                ))
                .into());
            }
            let host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut windows = TeamPanes::start(&world, &host, "picker", first, second).await?;
            windows.await_windows().await?;
            let team = starts_team(&mut windows.lead.member, TEAM).await?;
            let first = format!("first@{}", windows.members[0].pane);
            let added = windows
                .lead
                .member
                .invoke(
                    &["member", "add", "--new-role", &first, "--team", &team],
                    None,
                )
                .await?;
            let first_id = added["result"]["added"][0]["member_id"]
                .as_str()
                .ok_or_else(|| io::Error::other(format!("member add omitted the ID: {added}")))?;

            let source = &windows.lead.pane;
            let pane = open_picker(&world, &host, source).await?;

            visible(&host, &pane, "--match", TEAM).await?;
            println!("Picker screen: Team and candidates");
            let screen = host
                .output(&["pane", "read", &pane, "--source", "visible"])
                .await?;
            if !String::from_utf8_lossy(&screen.stdout).contains("picker-c") {
                press(&host, &pane, "l").await?;
            }
            visible(&host, &pane, "--match", "picker-c").await?;
            // The fixture contains the coordinator, one seated Member, and one
            // unseated pane. Navigate by the visible label on the focused row.
            for (before, after) in [("picker-a", "picker-b"), ("picker-b", "picker-c")] {
                let screen = host
                    .output(&["pane", "read", &pane, "--source", "visible"])
                    .await?;
                if String::from_utf8_lossy(&screen.stdout)
                    .lines()
                    .any(|row| row.contains('❯') && row.contains(before))
                {
                    press(&host, &pane, "down").await?;
                    visible(&host, &pane, "--regex", &format!("❯[^\\n]*{after}")).await?;
                }
            }
            visible(&host, &pane, "--regex", "❯[^\\n]*picker-c").await?;
            let candidate = &windows.members[1].pane;
            capture_candidate(
                &host,
                &pane,
                candidate,
                &mut windows.lead.member,
                "before naming",
            )
            .await;
            press(&host, &pane, "n").await?;
            if let Err(error) = visible(&host, &pane, "--match", "New Role").await {
                capture_candidate(
                    &host,
                    &pane,
                    candidate,
                    &mut windows.lead.member,
                    "role editor timeout",
                )
                .await;
                return Err(error);
            }
            println!("Picker screen: New Role");
            println!("Picker input: Role name ({ROLE})");
            host.invoke(&["pane", "send-text", &pane, ROLE]).await?;
            press(&host, &pane, "enter").await?;
            press(&host, &pane, "enter").await?;
            visible(&host, &pane, "--match", "Review seats to add").await?;
            println!("Picker screen: Review seats to add");
            press(&host, &pane, "c").await?;
            visible(&host, &pane, "--match", "Seats added.").await?;
            println!("Picker screen: Seats added");
            let shown = windows.members[1]
                .member
                .invoke(&["member", "show", "--team", &team], None)
                .await?;
            let second_id = shown["result"]["contexts"][0]["actor"]["member_id"]
                .as_str()
                .ok_or_else(|| {
                    io::Error::other(format!("Picker target did not become seated: {shown}"))
                })?;
            let history = windows
                .lead
                .member
                .invoke(&["message", "read", "--history", "--team", &team], None)
                .await?;
            let notice = history["result"]["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|message| message["body"].as_str())
                .find(|body| {
                    body.starts_with("Seats added to Team ")
                        && body.lines().any(|row| row.contains(" — second / "))
                })
                .ok_or_else(|| {
                    io::Error::other("The coordinator has no notice for the new Role")
                })?;
            windows.lead.member.conversation_shows_once(notice).await?;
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

async fn press(host: &Session, pane: &str, key: &str) -> Result<()> {
    println!("Picker input: {key}");
    host.invoke(&["pane", "send-keys", pane, key]).await?;
    Ok(())
}

async fn capture_candidate(
    host: &Session,
    picker: &str,
    candidate: &str,
    coordinator: &mut Member,
    stage: &str,
) {
    let signal = Signal::begin(format!("Picker observation: {stage}"));
    let screen = ["pane", "read", picker, "--source", "visible"];
    let pane = ["pane", "get", candidate];
    let (screen, inventory, pane) = tokio::join!(
        host.output(&screen),
        coordinator.invoke(&["pane", "list"], None),
        host.invoke(&pane),
    );
    signal.seen(candidate);
    println!("Picker observation ({stage}), candidate {candidate}");
    match screen {
        Ok(output) => println!(
            "Picker screen:\n{}",
            String::from_utf8_lossy(&output.stdout)
        ),
        Err(error) => println!("Picker screen error: {error}"),
    }
    match inventory {
        Ok(output) => println!("Azami pane list: {output}"),
        Err(error) => println!("Azami pane list error: {error}"),
    }
    match pane {
        Ok(output) => println!("Herdr pane get: {output}"),
        Err(error) => println!("Herdr pane get error: {error}"),
    }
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
