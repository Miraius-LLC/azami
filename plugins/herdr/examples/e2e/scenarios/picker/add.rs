//! Add a working window through the visible Herdr Picker.

use std::{io, path::Path};

use azami_e2e::{
    Member, Result, World,
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    trace::Signal,
    world::formation::starts_team,
};

use crate::{
    formation::{TeamPanes, Window, split},
    real::Session,
};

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
            run_one(binary, peer, herdr, first, second).await?;
        }
    }
    Ok(())
}

async fn run_one(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    first: &Provider,
    second: &Provider,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let mut git = tokio::process::Command::new("git");
    git.args(["init", "--quiet", "--template="])
        .current_dir(world.root())
        .kill_on_drop(true);
    let initialized = tokio::time::timeout_at(world.deadline, git.output()).await??;
    if !initialized.status.success() {
        return Err(io::Error::other(format!(
            "initialize the Picker's shared repository: {}",
            String::from_utf8_lossy(&initialized.stderr)
        ))
        .into());
    }
    let host = Session::start(herdr, world.root(), world.deadline).await?;
    host.enable_worker(&world)?;
    world.start_worker().await?;
    let mut windows = TeamPanes::start(&world, &host, "picker", first, second).await?;
    windows.await_windows().await?;
    let team = starts_team(&mut windows.lead.member, TEAM).await?;
    let first_selection = format!("first@{}", windows.members[0].pane);
    let added = windows
        .lead
        .member
        .invoke(
            &[
                "member",
                "add",
                "--new-role",
                &first_selection,
                "--team",
                &team,
            ],
            None,
        )
        .await?;
    let first_id = added["result"]["added"][0]["member_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("member add omitted the ID: {added}")))?;

    let source = windows.lead.pane.clone();
    let pane = open_picker(&world, &host, &source).await?;

    let checked = async {
        visible(&host, &pane, "--match", TEAM).await?;
        review_second_seat(
            &host,
            &pane,
            &windows.members[1].pane,
            &mut windows.lead.member,
        )
        .await?;

        // Keep the pending review open across the Worker replacement.
        world.stop_worker().await?;
        host.invoke(&["pane", "close", &windows.members[1].pane])
            .await?;
        let replacement_pane = split(&host, &source).await?;
        world.start_worker().await?;
        let replacement = Window::start(
            &world,
            &host,
            second,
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
        visible(&host, &pane, "--match", TEAM).await?;
        review_second_seat(
            &host,
            &pane,
            &windows.members[1].pane,
            &mut windows.lead.member,
        )
        .await?;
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
            .ok_or_else(|| io::Error::other("The coordinator has no notice for the new Role"))?;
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
        Ok(())
    }
    .await;
    let outside = async {
        let parent = world
            .root()
            .parent()
            .ok_or_else(|| io::Error::other("fixture has no parent"))?;
        let directory = tempfile::Builder::new()
            .prefix("aze-outside-")
            .tempdir_in(parent)?;
        let label = "picker-outside-repo";
        let outside = host.workspace_pane(directory.path()).await?;
        host.invoke(&["pane", "rename", &outside, label]).await?;
        let launch = |mut command: tokio::process::Command| -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<()>> + '_>,
            > {
                command.current_dir(directory.path());
                Box::pin(host.launch(&outside, command))
            };
        let member = second.start_in(&world, label, &launch).await?;
        host.report_conversation(second, &outside, &member).await?;
        host.invoke(&["pane", "send-keys", &pane, "l"]).await?;
        if let Err(error) = host
            .invoke(&[
                "pane",
                "wait-output",
                &pane,
                "--source",
                "visible",
                "--match",
                label,
                "--timeout",
                "2000",
            ])
            .await
        {
            eprintln!("Picker did not show the repository-free candidate: {error}");
        }
        capture_candidate(
            &host,
            &pane,
            &outside,
            &mut windows.lead.member,
            "outside repository, observation only",
        )
        .await;
        Result::Ok(())
    }
    .await;
    if let Err(error) = outside {
        eprintln!("Picker outside-repository observation unavailable: {error}");
    }
    checked
        .and(host.stop().await.map_err(Into::into))
        .and(world.finish().await)
}

async fn review_second_seat(
    host: &Session,
    pane: &str,
    candidate: &str,
    coordinator: &mut Member,
) -> Result<()> {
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
    if let Err(error) = visible(host, pane, "--match", "New Role").await {
        capture_candidate(host, pane, candidate, coordinator, "role editor").await;
        return Err(error);
    }
    host.invoke(&["pane", "send-text", pane, ROLE]).await?;
    host.invoke(&["pane", "send-keys", pane, "enter", "enter"])
        .await?;
    visible(host, pane, "--match", "Review seats to add").await?;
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
    let signal = Signal::begin(format!("Herdr Picker visibility: {expected}"));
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
        signal.missing();
        let screen = host
            .output(&["pane", "read", pane, "--source", "visible"])
            .await?;
        return Err(io::Error::other(format!(
            "{error}\n{}",
            String::from_utf8_lossy(&screen.stdout)
        ))
        .into());
    }
    signal.seen("matched visible output");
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
