//! Exercise overlapping events while deliveries sit unpicked in the shared Codex store.

use std::{io, path::Path, time::Duration};

use azami_e2e::{
    Member, Result, World,
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    trace::Signal,
    world::formation::starts_team,
};
use serde_json::Value;
use tokio::time::timeout_at;

use crate::{
    formation::{Window, split},
    real::Session,
};

const DELIVERY_PREFIX: &str = "[azami-delivery:v3 ";
const LEAD_LABEL: &str = "store-lead";
const REVIEWER_LABEL: &str = "store-reviewer";
const WITNESS_LABEL: &str = "store-witness";
const NEIGHBOR_LABEL: &str = "store-neighbor";

pub(crate) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    let [lead_provider, member_provider] = providers else {
        return Err(io::Error::other("expected a coordinator and a Member provider").into());
    };
    if member_provider.terminal_agent() != "codex" {
        println!("UNREACHED ordinary Codex shared-store delivery requires a Codex Member");
        return Ok(());
    }

    let mut world = World::start(binary, peer).await?;
    let host = Session::start(herdr, &world).await?;
    let outcome = exercise(&mut world, &host, lead_provider, member_provider).await;
    outcome
        .and(host.stop().await.map_err(Into::into))
        .and(world.finish().await)
}

async fn exercise(
    world: &mut World,
    host: &Session,
    lead_provider: &Provider,
    codex_provider: &Provider,
) -> Result<()> {
    host.enable_worker(world)?;
    world.start_worker().await?;

    let lead_pane = host.workspace_pane(world.root()).await?;
    let reviewer_pane = split(host, &lead_pane).await?;
    let witness_pane = split(host, &reviewer_pane).await?;
    let neighbor_pane = split(host, &witness_pane).await?;

    let mut lead = Window::start(world, host, lead_provider, LEAD_LABEL, &lead_pane).await?;
    host.invoke(&["pane", "rename", &reviewer_pane, REVIEWER_LABEL])
        .await?;
    let (mut reviewer, gate) = host
        .start_ordinary_codex_with_held_pickup(
            world,
            codex_provider,
            REVIEWER_LABEL,
            &reviewer_pane,
            DELIVERY_PREFIX,
        )
        .await?;
    let mut witness =
        Window::start(world, host, lead_provider, WITNESS_LABEL, &witness_pane).await?;
    let mut neighbor =
        Window::start(world, host, lead_provider, NEIGHBOR_LABEL, &neighbor_pane).await?;

    let labels = [LEAD_LABEL, REVIEWER_LABEL, WITNESS_LABEL, NEIGHBOR_LABEL];
    lead.member.await_target_labels(&labels).await?;

    let team = starts_team(&mut lead.member, "ordinary-codex-store").await?;
    let neighbor_team = starts_team(&mut neighbor.member, "ordinary-codex-neighbor").await?;
    let reviewer_target = lead
        .member
        .await_adapter_seating_target(&reviewer_pane)
        .await?;
    let witness_target = lead
        .member
        .await_adapter_seating_target(&witness_pane)
        .await?;
    let added = lead
        .member
        .invoke(
            &[
                "member",
                "add",
                "--team",
                &team,
                "--new-role",
                &format!("reviewer@{reviewer_target}"),
                "--new-role",
                &format!("witness@{witness_target}"),
            ],
            None,
        )
        .await?;
    let reviewer_id = member_id_at(&added, 0)?;
    let witness_id = member_id_at(&added, 1)?;

    // Send the first Message; `codex app-server --stdio` writes to the shared store
    // and returns success while the window has not picked it up yet.
    let first_body = "Store hold A: survive Worker replacement before window pickup.";
    let second_body = "Store hold B: queue behind the unpicked first Message.";
    let witness_body = "Witness delivery while ordinary Codex store pickup is pending.";
    let first_id = send_team_message(&mut lead.member, &team, &reviewer_id, first_body).await?;
    let queued_first = gate.wait_for_queue().await?;
    assert!(
        queued_first.lines().any(|line| line == first_body),
        "unexpected first queued payload: {queued_first:?}"
    );
    await_codex_queued(world, &mut lead.member, &team, &first_id).await?;
    assert_no_input_anywhere(
        first_body,
        &[&reviewer, &lead.member, &witness.member, &neighbor.member],
    )?;
    Signal::begin("first Message written to shared Codex store before window pickup")
        .seen("Worker observed codex_queued while window transcript stayed empty");

    // Overlap 1: replace the Worker while the first Message sits unpicked in the store.
    world.restart_worker(world.cli()?).await?;
    lead.member.await_target_labels(&labels).await?;
    assert_no_input_anywhere(
        first_body,
        &[&reviewer, &lead.member, &witness.member, &neighbor.member],
    )?;

    // Overlap 2: send a second Message while the first is still unpicked, and verify
    // another Member remains unblocked.
    let second_id = send_team_message(&mut lead.member, &team, &reviewer_id, second_body).await?;
    let witness_id_msg =
        send_team_message(&mut lead.member, &team, &witness_id, witness_body).await?;
    let queued_second = gate.wait_for_queue().await?;
    assert!(
        queued_second.lines().any(|line| line == second_body),
        "replacement Worker did not queue the second Message cleanly: {queued_second:?}"
    );
    await_codex_queued(world, &mut lead.member, &team, &second_id).await?;
    witness.member.conversation_shows_once(witness_body).await?;
    await_messages_started(world, &mut lead.member, &team, &[&witness_id_msg]).await?;
    for body in [first_body, second_body] {
        assert_no_input_anywhere(
            body,
            &[&reviewer, &lead.member, &witness.member, &neighbor.member],
        )?;
    }

    let released_messages = gate.release().await?;
    assert_eq!(released_messages, vec![queued_first, queued_second]);
    reviewer.conversation_shows_once(first_body).await?;
    reviewer.conversation_shows_once(second_body).await?;
    await_messages_started(world, &mut lead.member, &team, &[&first_id, &second_id]).await?;
    assert_input_order(&reviewer, first_body, second_body)?;
    for body in [first_body, second_body] {
        assert_no_input_anywhere(body, &[&lead.member, &witness.member, &neighbor.member])?;
    }
    assert_no_input_anywhere(witness_body, &[&reviewer, &lead.member, &neighbor.member])?;
    Signal::begin("pending shared-store Messages after Worker replacement and second send")
        .seen("both Messages entered once in FIFO order with started receipts");

    // Overlap 3: cancel a Task while it is written to the shared store and not yet picked up.
    gate.begin_held_turn().await?;
    let task_summary = "Store hold C: pending work before shared-store pickup.";
    let created = lead
        .member
        .invoke(
            &[
                "task",
                "create",
                &format!("id={reviewer_id}"),
                "--team",
                &team,
                "--summary",
                task_summary,
            ],
            None,
        )
        .await?;
    let task_id = created["result"]["task_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("missing Task ID: {created}")))?
        .to_owned();
    let queued_task = gate.wait_for_queue().await?;
    assert!(
        queued_task.lines().any(|line| line == task_summary),
        "unexpected queued Task frame: {queued_task:?}"
    );
    assert_no_input_anywhere(
        task_summary,
        &[&reviewer, &lead.member, &witness.member, &neighbor.member],
    )?;
    let before_pickup = task_row(&mut lead.member, &team, &task_id).await?;
    assert_eq!(
        before_pickup["delivery_receipts"],
        serde_json::json!([]),
        "Task had a Receipt before the window picked it up: {before_pickup}"
    );

    let refused = lead
        .member
        .invoke_failure(&["task", "cancel", &task_id, "--team", &team], None)
        .await?;
    assert_eq!(refused["code"], "delivery_input_unresolved", "{refused}");
    assert_eq!(
        refused["unresolved_delivery_id"],
        task_id.replacen("task:", "delivery:", 1),
        "{refused}"
    );
    let still_open = task_row(&mut lead.member, &team, &task_id).await?;
    assert_eq!(still_open["status"], "open", "{still_open}");
    assert_eq!(
        still_open["delivery_receipts"],
        serde_json::json!([]),
        "{still_open}"
    );
    assert_no_input_anywhere(
        task_summary,
        &[&reviewer, &lead.member, &witness.member, &neighbor.member],
    )?;

    let released_work = gate.release().await?;
    assert_eq!(released_work, vec![queued_task]);
    reviewer.conversation_shows_once(task_summary).await?;
    await_task_turn_started(world, &mut lead.member, &team, &task_id).await?;

    let canceled = lead
        .member
        .invoke(&["task", "cancel", &task_id, "--team", &team], None)
        .await?;
    assert_eq!(canceled["result"]["task_id"], task_id, "{canceled}");
    await_task_canceled_and_started(world, &mut lead.member, &team, &task_id).await?;
    let short_task_id = task_id
        .strip_prefix("task:assign-")
        .and_then(|id| id.get(..8))
        .unwrap_or(&task_id);
    assert_eq!(
        reviewer
            .inputs()?
            .iter()
            .filter(|input| {
                input.contains(short_task_id) && input.to_ascii_lowercase().contains("cancel")
            })
            .count(),
        1
    );
    assert_no_input_anywhere(
        task_summary,
        &[&lead.member, &witness.member, &neighbor.member],
    )?;
    Signal::begin("Task cancellation fenced while unpicked in the shared Codex store")
        .seen("delivery_input_unresolved fenced cancel until pickup, then settled canceled");

    let other_windows = [&neighbor.member];
    let other_teams = [neighbor_team.as_str()];
    assert_team_alive(
        TeamCheck {
            other_windows: &other_windows,
            other_teams: &other_teams,
            ..TeamCheck::new(&team)
        },
        [
            Seat::new("lead", "lead", &mut lead.member),
            Seat::new(&reviewer_id, "reviewer", &mut reviewer),
            Seat::new(&witness_id, "witness", &mut witness.member),
        ],
    )
    .await
}

fn member_id_at(added: &Value, index: usize) -> Result<String> {
    added["result"]["added"][index]["member_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| {
            io::Error::other(format!("member add omitted index {index}: {added}")).into()
        })
}

async fn send_team_message(
    sender: &mut Member,
    team: &str,
    recipient_id: &str,
    body: &str,
) -> Result<String> {
    let target = format!("id={recipient_id}");
    let response = sender
        .invoke(
            &["message", "write", "member", &target, "--team", team],
            Some(body),
        )
        .await?;
    response["result"]["message_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other(format!("missing Message ID: {response}")).into())
}

fn message_rows(output: &Value) -> Option<&Vec<Value>> {
    output["messages"]
        .as_array()
        .or_else(|| output["result"]["messages"].as_array())
        .or_else(|| output["result"]["contexts"][0]["result"]["messages"].as_array())
}

async fn await_codex_queued(
    world: &World,
    sender: &mut Member,
    team: &str,
    message_id: &str,
) -> Result<()> {
    timeout_at(world.deadline.within(Duration::from_secs(8)), async {
        loop {
            let listed = sender
                .invoke(&["message", "list", "--team", team], None)
                .await?;
            let row = message_rows(&listed)
                .into_iter()
                .flatten()
                .find(|row| row["message_id"] == message_id);
            if let Some(row) = row {
                if row["delivery_stage"] == "started" {
                    return Err(io::Error::other(format!(
                        "Message {message_id} started before window pickup: {row}"
                    ))
                    .into());
                }
                if row["reason"] == "codex_queued"
                    || row["delivery_stage"] == "awaiting_confirmation"
                {
                    return Result::Ok(());
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("Message {message_id} did not report codex_queued")))?
}

async fn await_messages_started(
    world: &World,
    sender: &mut Member,
    team: &str,
    ids: &[&str],
) -> Result<()> {
    timeout_at(world.deadline.within(Duration::from_secs(8)), async {
        loop {
            let listed = sender
                .invoke(&["message", "list", "--team", team], None)
                .await?;
            let rows = message_rows(&listed);
            if ids.iter().all(|expected| {
                rows.into_iter()
                    .flatten()
                    .any(|row| row["message_id"] == *expected && row["delivery_stage"] == "started")
            }) {
                return Result::Ok(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("Messages {ids:?} did not reach started")))?
}

async fn task_row(sender: &mut Member, team: &str, task_id: &str) -> Result<Value> {
    let report = sender
        .invoke(&["task", "list", "--all", "--team", team], None)
        .await?;
    report["result"]["contexts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|context| context["result"]["entries"].as_array())
        .flatten()
        .find(|row| row["task_id"] == task_id)
        .cloned()
        .ok_or_else(|| io::Error::other(format!("missing Task {task_id}: {report}")).into())
}

async fn await_task_turn_started(
    world: &World,
    sender: &mut Member,
    team: &str,
    task_id: &str,
) -> Result<()> {
    timeout_at(world.deadline.within(Duration::from_secs(8)), async {
        loop {
            let row = task_row(sender, team, task_id).await?;
            let started = row["delivery_receipts"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|receipt| receipt["stage_code"] == "turn_started");
            if started {
                return Result::Ok(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "Task {task_id} did not record turn_started after shared-store pickup"
        ))
    })?
}

async fn await_task_canceled_and_started(
    world: &World,
    sender: &mut Member,
    team: &str,
    task_id: &str,
) -> Result<()> {
    timeout_at(world.deadline.within(Duration::from_secs(8)), async {
        loop {
            let row = task_row(sender, team, task_id).await?;
            let started = row["delivery_receipts"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|receipt| receipt["stage_code"] == "turn_started");
            let notice_settled = row["cancellation_notices"]
                .as_array()
                .is_some_and(|notices| {
                    !notices.is_empty()
                        && notices
                            .iter()
                            .all(|notice| notice["state"] == "turn_started")
                });
            if row["status"] == "canceled" && started && notice_settled {
                return Result::Ok(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "canceled Task {task_id} did not settle its turn_started Receipt and cancellation notice"
        ))
    })?
}

fn assert_no_input_anywhere(body: &str, windows: &[&Member]) -> Result<()> {
    for window in windows {
        if window.check_input_count(body)? {
            return Err(io::Error::other(format!(
                "unexpected input {body:?} in a conversation before or outside pickup"
            ))
            .into());
        }
    }
    Ok(())
}

fn assert_input_order(member: &Member, first: &str, second: &str) -> Result<()> {
    let inputs = member.inputs()?;
    let position = |needle: &str| {
        inputs
            .iter()
            .position(|input| input.lines().any(|line| line == needle))
            .ok_or_else(|| io::Error::other(format!("missing {needle:?} in {inputs:?}")))
    };
    if position(first)? >= position(second)? {
        return Err(
            io::Error::other(format!("inputs entered out of FIFO order: {inputs:?}")).into(),
        );
    }
    Ok(())
}
