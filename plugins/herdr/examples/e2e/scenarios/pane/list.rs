//! A missing first observation does not require a new CLI invocation.

use std::{fs, future::Future, io, path::Path};

use azami_e2e::{
    Result, World,
    providers::Provider,
    trace::Signal,
    world::formation::{SeatedTeam, starts_team},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::UnixListener,
    time::timeout_at,
};

use crate::real::Session;

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    provider: &Provider,
) -> Result<()> {
    if provider.terminal_agent() == "claude" {
        proves_itself_from_its_terminal(binary, peer, herdr, provider).await?;
    }
    let world = World::start(binary, peer).await?;
    let (mut world, host) = Session::attach(herdr, world).await?;
    let result = lists_after_first_observation(&mut world, &host, provider).await;
    result.and(Session::finish(host, world).await)
}

/// A window that was published at its terminal proves its own conversation there, whatever
/// the host lists in its pane. It never acts as another conversation.
async fn proves_itself_from_its_terminal(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    provider: &Provider,
) -> Result<()> {
    let mut world = World::start(binary, peer).await?;
    let host = Session::start(herdr, &world).await?;
    let socket = world.root().join("herdr-later.sock");
    host.enable_worker_at(&world, &socket)?;
    world.start_worker().await?;
    let mut owner = provider.start(&world, "seat-owner").await?;
    let team = starts_team(&mut owner, "claimed").await?;
    let pane = host.workspace_pane(world.root()).await?;
    let mut caller = host
        .start_member(&world, provider, "claiming", &pane)
        .await?;
    owner.await_targets(2).await?;
    std::os::unix::fs::symlink(host.socket(), &socket)?;
    let target = owner.await_adapter_seating_target(&pane).await?;
    assert!(target.starts_with("tty:"), "{target} is not a terminal");
    owner.await_seating_target(&target).await?;
    let selection = format!("reviewer@{target}");
    let args = ["member", "add", "--team", &team, "--new-role", &selection];
    owner.invoke(&args, None).await?;

    let owned = owner.invoke(&["member", "show"], None).await?;
    let own = caller.invoke(&["member", "show"], None).await?;
    let unrelated = json!([{
        "source": pane,
        "source_session": "fixture-other-session",
        "target": pane,
        "session": "fixture-other-session",
    }]);
    let shown = first_lookup(
        &world,
        &pane,
        unrelated,
        false,
        caller.invoke(&["member", "show"], None),
    )
    .await?;
    assert_eq!(seat_ids(&shown), seat_ids(&own), "{shown}");
    assert_ne!(seat_ids(&shown), seat_ids(&owned), "{shown}");

    let other = owner
        .session_id()
        .ok_or_else(|| io::Error::other("the seat owner has no conversation"))?
        .to_owned();
    let unknown = "00000000-0000-4000-8000-000000000000";
    for (session, args) in [
        (other.as_str(), &["member", "show"][..]),
        (&other, &["message", "write", "reviewer"]),
        (unknown, &["member", "show"]),
    ] {
        let request = json!({
            "args": args,
            "stdin": "Written under another conversation.",
            "env": {"CLAUDE_CODE_SESSION_ID": session},
        });
        let claimed = caller.invoke_inside(request).await?;
        assert_eq!(claimed["status"], 15, "{args:?} as {session}: {claimed}");
        assert!(
            claimed["stderr"]
                .as_str()
                .is_some_and(|error| error.contains("member_caller_session_mismatch")),
            "{claimed}"
        );
    }
    let after = owner.invoke(&["member", "show"], None).await?;
    assert_eq!(seat_ids(&after), seat_ids(&owned), "{after}");
    assert!(!caller.has_input_line("Written under another conversation.")?);
    host.stop().await?;
    world.finish().await
}

fn seat_ids(shown: &Value) -> Vec<&str> {
    let contexts = shown["result"]["contexts"].as_array();
    let seats: Vec<_> = contexts
        .into_iter()
        .flatten()
        .filter_map(|context| context["actor"]["member_id"].as_str())
        .collect();
    assert!(!seats.is_empty(), "no seat is shown: {shown}");
    seats
}

async fn lists_after_first_observation(
    world: &mut World,
    host: &Session,
    provider: &Provider,
) -> Result<()> {
    let pane = host.workspace_pane(world.root()).await?;
    let mut caller = host
        .start_member(world, provider, "first-pane", &pane)
        .await?;
    // A Worker that starts after Herdr found the agent publishes the Herdr address.
    host.detected_agent(&pane).await?;
    world.start_worker().await?;
    let expected = caller.await_adapter_seating_target(&pane).await?;
    assert_eq!(expected, pane, "another address was published first");

    let other = bare_shell(world, host).await?;
    for source in [&other, &pane] {
        let unrelated = json!([{
            "source": source,
            "source_session": "fixture-other-session",
            "target": source,
            "session": "fixture-other-session",
        }]);
        let refusal = first_lookup(
            world,
            &pane,
            unrelated,
            false,
            caller.invoke_failure(&["pane", "list"], None),
        )
        .await?;
        println!("pane/list conflict source={source} refusal={refusal}");
        let rejected_caller =
            refusal["code"] == "client_member_credential_rejected" && refusal["exit_code"] == 15;
        let rejected_actor = source == &pane
            && refusal["code"] == "team_actor_required"
            && refusal["exit_code"] == 6;
        assert!(rejected_caller || rejected_actor, "{refusal}");
        assert_eq!(refusal["retry_safe"], false);
    }

    let listed = first_lookup(
        world,
        &pane,
        json!([]),
        false,
        caller.invoke(&["pane", "list"], None),
    )
    .await?;
    if !listed
        .pointer("/result/targets")
        .and_then(Value::as_array)
        .is_some_and(|targets| {
            targets
                .iter()
                .any(|target| target["target_id"] == expected && target["eligible"] == true)
        })
    {
        return Err(io::Error::other("the same command did not return its ready pane").into());
    }
    let unavailable = first_lookup(
        world,
        &pane,
        json!([]),
        true,
        caller.invoke_failure(&["pane", "list"], None),
    )
    .await?;
    println!("pane/list permanently unavailable: {unavailable}");
    assert_eq!(unavailable["code"], "client_unavailable");
    assert_eq!(unavailable["exit_code"], 8);
    assert_eq!(
        unavailable["diagnostic"]["reason"],
        "member_observation_unavailable"
    );
    assert_eq!(
        unavailable["diagnostic"]["observation_stage"],
        "local_observation"
    );

    let reviewer = provider.start(world, "first-pane-reviewer").await?;
    let verifier = provider.start(world, "first-pane-verifier").await?;
    let mut windows = [caller, reviewer, verifier];
    let team = SeatedTeam::create(world, &mut windows, "first-pane-inventory").await?;
    team.check_alive(&mut windows, &[], &[], &[], &[]).await
}

async fn first_lookup<T>(
    world: &World,
    pane: &str,
    response: Value,
    keep_unpublished: bool,
    command: impl Future<Output = Result<T>>,
) -> Result<T> {
    let socket = world.root().join("runtime/azami-hooks/receipt.sock");
    let live = socket.with_file_name("receipt-live.sock");
    fs::rename(&socket, &live)?;
    let unpublished = UnixListener::bind(&socket)?;
    let mut lookups = 0;
    let observation = async {
        loop {
            let (mut stream, _) = unpublished.accept().await?;
            let mut request = Vec::new();
            stream.read_to_end(&mut request).await?;
            let request: Value = serde_json::from_slice(&request)?;
            if request["resolve_targets"]["sources"] != json!([pane]) {
                return Err(io::Error::other("expected a lookup for the calling pane").into());
            }
            if !keep_unpublished {
                // The next attempt can observe the original pane and conversation.
                fs::rename(&live, &socket)?;
            }
            stream.write_all(response.to_string().as_bytes()).await?;
            lookups += 1;
            if !keep_unpublished {
                Signal::begin("first pane-list lookup").seen(&response.to_string());
                return Ok::<(), Box<dyn std::error::Error + Send + Sync>>(());
            }
        }
    };
    let result = timeout_at(world.deadline.at(), async {
        tokio::pin!(command);
        tokio::select! {
            observed = observation => {
                observed?;
                command.await
            }
            result = &mut command => result,
        }
    })
    .await;
    if live.exists() {
        fs::rename(&live, &socket)?;
    }
    if keep_unpublished {
        assert!(lookups > 1, "expected retries for the unobserved pane");
        println!("pane/list unobserved lookups={lookups}");
    } else {
        assert_eq!(lookups, 1);
    }
    result?
}

async fn bare_shell(world: &World, host: &Session) -> Result<String> {
    let pane = host.workspace_pane(world.root()).await?;
    let proof = world.root().join("pane-list-shell");
    let mut shell = world.command(Path::new("/bin/sh"))?;
    shell.args([
        "-c",
        r#"/usr/bin/time -p "$1" --json pane list > "$2.out" 2> "$2.err"
           printf '%s\n' "$?" > "$2.exit"
           printf '%s\n' pane-list-shell-finished"#,
        "shell",
    ]);
    shell.arg(world.binary()).arg(&proof);
    shell
        .env("CODEX_THREAD_ID", "")
        .env("CLAUDE_CODE_SESSION_ID", "");
    host.launch(&pane, shell).await?;
    host.invoke(&[
        "pane",
        "wait-output",
        &pane,
        "--match",
        "pane-list-shell-finished",
        "--timeout",
        "15000",
    ])
    .await?;
    assert_eq!(
        fs::read_to_string(proof.with_extension("exit"))?.trim(),
        "15"
    );
    let stderr = fs::read_to_string(proof.with_extension("err"))?;
    println!("pane/list bare shell: {stderr}");
    Ok(pane)
}
