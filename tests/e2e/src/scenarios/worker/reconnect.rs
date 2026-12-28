//! Keep a Team working when the managed child's opening heartbeat loses its reply.

use std::{fs, io, path::Path, time::Duration};

use tokio::time::{Instant, timeout_at};

use crate::{
    Member, Result, World,
    providers::{Provider, task_input_count},
    scenarios::message::{await_message_input, has_message_input, input_once},
    team::{
        Conversation, TaskReceipt, task_delivery_status, wait_for_message_receipts,
        wait_for_task_receipt,
    },
    world::{
        AgentMode,
        departure::ready_target_label,
        formation::{SeatedTeam, starts_team},
        rpc_fault::{Boundary, Gate, HEARTBEAT, Relay, WORKER_HANDSHAKE},
    },
};

const SUMMARY: &str = "Complete the Task written while the managed Worker reconnects.";
const MESSAGE: &str = "Read the Message written while the managed Worker reconnects.";

pub async fn run(
    binary: &Path,
    peer: &Path,
    launcher: &Path,
    sender: &Provider,
    recipient: &Provider,
) -> Result<()> {
    let mut world = World::start_with_rpc_faults(binary, peer, AgentMode::Substitute).await?;
    println!("Managed Worker fixture: {}", world.root().display());
    let result = exercise(&mut world, launcher, sender, recipient).await;
    if result.is_err() {
        if let Ok(status) = world.managed_worker_status().await {
            eprintln!("Managed Worker diagnostic status: {status}");
        }
        for name in ["managed-worker.log", "server.log"] {
            if let Ok(log) = fs::read_to_string(world.root().join(name)) {
                eprintln!("Isolated {name}:");
                for line in log.lines().skip(log.lines().count().saturating_sub(20)) {
                    eprintln!("{line}");
                }
            }
        }
    }
    let stopped = world.stop_worker_for_restart().await;
    let cleanup = world.finish().await;
    result.and(stopped).and(cleanup)
}

fn heartbeat(relay: &Relay) -> Result<Gate> {
    relay.arm(HEARTBEAT, Boundary::BeforeWriter, None)
}

async fn generation(gate: &mut Gate, deadline: Instant) -> Result<String> {
    gate.observed_reference(deadline)
        .await?
        .filter(|generation| !generation.is_empty())
        .ok_or_else(|| io::Error::other("Worker heartbeat omitted its generation").into())
}

async fn exercise(
    world: &mut World,
    launcher: &Path,
    sender: &Provider,
    recipient: &Provider,
) -> Result<()> {
    let mut first = heartbeat(world.rpc_relay()?)?;
    world.spawn_managed_worker(launcher)?;
    let deadline = world.deadline.at();
    let original = tokio::select! {
        result = generation(&mut first, deadline) => result?,
        status = world.wait_for_managed_worker_exit() => {
            return Err(io::Error::other(format!("managed fixture exited before its first heartbeat: {}", status?)).into());
        }
    };
    first.release(true)?;
    // Keep another Worker online so the coordinator can use its ordinary seat
    // while the recipient's Worker has a subscription but cannot open input.
    let coordinator = world
        .join_node()
        .await?
        .ok_or_else(|| io::Error::other("missing coordinator Node"))?;
    println!("Coordinator fixture: {}", coordinator.root().display());
    let result = recover(world, &coordinator, sender, recipient, original).await;
    let cleanup = coordinator.finish().await;
    result.and(cleanup)
}

async fn recover(
    world: &World,
    coordinator: &World,
    sender: &Provider,
    recipient: &Provider,
    original: String,
) -> Result<()> {
    let mut windows = [
        sender.start(coordinator, "coordinator").await?,
        recipient.start(world, "reviewer").await?,
        sender.start(coordinator, "verifier").await?,
    ];
    let [lead, reviewer, verifier] = &mut windows;
    // The CLI resolves a remote window by its unique label.
    let reviewer_label = ready_target_label(world, reviewer).await?;
    let verifier_label = ready_target_label(coordinator, verifier).await?;
    let id = starts_team(lead, "managed-reconnect").await?;
    let team = SeatedTeam::add_members(lead, id, &reviewer_label, &verifier_label).await?;
    let initial = world.managed_worker_status().await?;
    let pid = initial["delivery_pid"].as_u64().ok_or_else(|| {
        io::Error::other(format!(
            "managed Worker has no original delivery child: {initial}"
        ))
    })?;
    assert_eq!(initial["delivery_ready"], true);
    let relay = world.rpc_relay()?;
    let prior_receipts = relay.started_receipts();
    let mut disconnect = heartbeat(relay)?;
    assert_eq!(
        generation(&mut disconnect, world.deadline.at()).await?,
        original
    );
    let mut opening = heartbeat(relay)?;
    disconnect.release(false)?;
    let mut previous = generation(&mut opening, world.deadline.at()).await?;
    assert_ne!(previous, original);

    for (cut, path, boundary) in [
        (1, HEARTBEAT, Boundary::BeforeWriter),
        (2, WORKER_HANDSHAKE, Boundary::AfterCommit),
    ] {
        let opening_status = world.managed_worker_status().await?;
        assert_eq!(
            opening_status["admission"]["state"], "awaiting_confirmation",
            "heartbeat did not reach the opening boundary: {opening_status}"
        );
        println!("Cut opening heartbeat {cut} for {previous}");
        let mut next = relay.arm(path, boundary, None)?;
        opening.release(false)?;
        let deadline = world.deadline.within(Duration::from_secs(8));
        match next.observed_reference(deadline).await {
            Ok(reference) if path == HEARTBEAT => {
                let current =
                    reference.ok_or_else(|| io::Error::other("missing heartbeat generation"))?;
                assert_ne!(current, previous);
                previous = current;
            }
            Ok(_) => {}
            Err(error) => {
                let (task, message) = write_pending(&team, lead, verifier).await?;
                let status = world.managed_worker_status().await?;
                let task_entered = reviewer.has_task_input(&task, SUMMARY)?;
                let message_entered = has_message_input(reviewer, MESSAGE)?;
                return Err(io::Error::other(format!(
                    "Delivery did not resume after cutting opening heartbeat {cut}; original child {pid}, current delivery_pid={}, delivery_ready={}, Task {task} entered={task_entered}, Message {message} entered={message_entered}: {error}",
                    status["delivery_pid"], status["delivery_ready"],
                )).into());
            }
        }
        assert_eq!(world.managed_worker_status().await?["delivery_pid"], pid);
        opening = next;
    }
    // The server moved past the failed generations, but the relay still holds
    // the handshake reply. The recipient has no delivery subscription yet.
    let (task, message) = write_pending(&team, lead, verifier).await?;
    assert!(!reviewer.has_task_input(&task, SUMMARY)? && !has_message_input(reviewer, MESSAGE)?);
    let mut recovery = heartbeat(relay)?;
    opening.release(true)?;
    assert_ne!(
        generation(&mut recovery, world.deadline.at()).await?,
        previous
    );
    assert_eq!(world.managed_worker_status().await?["delivery_pid"], pid);
    recovery.release(true)?;

    let deadline = world
        .deadline
        .at()
        .min(Instant::now() + Duration::from_secs(12));
    timeout_at(deadline, async {
        await_message_input(reviewer, MESSAGE).await?;
        reviewer
            .await_input(|| reviewer.has_task_input(&task, SUMMARY), SUMMARY)
            .await
    })
    .await??;
    let (mut task_deadline, mut message_deadline) = (deadline, deadline);
    let message_ids = [message.as_str()];
    tokio::try_join!(
        wait_for_task_receipt(
            lead,
            &team.id,
            &task,
            &mut task_deadline,
            TaskReceipt::STARTED
        ),
        wait_for_message_receipts(
            verifier,
            &team.id,
            &message_ids,
            &mut message_deadline,
            true,
            |row| {
                assert_eq!(row["recipient_member_id"], team.reviewer_id);
                Ok(())
            }
        ),
    )?;
    let receipt_events = timeout_at(deadline, async {
        loop {
            let events: Vec<_> = relay
                .started_receipts()
                .into_iter()
                .filter(|(id, _)| !prior_receipts.contains_key(id))
                .collect();
            if events.len() >= 2 {
                break events;
            }
            relay.receipt_recorded().await;
        }
    })
    .await?;
    assert_eq!(
        receipt_events.len(),
        2,
        "expected the two original deliveries"
    );
    assert!(receipt_events.iter().all(|(_, events)| events.len() == 1));
    // The hook submits the Message's short reference. Its acknowledgement
    // identifies the full delivery that the server marked as started.
    let message_receipt = format!("direct-started:delivery:{message}");
    assert!(
        receipt_events
            .iter()
            .any(|(_, events)| events.contains(message_receipt.as_bytes()))
    );
    let task_status = task_delivery_status(lead, &team.id, &task).await?;
    let starts: Vec<_> = task_status["delivery_receipts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|receipt| receipt["stage_code"] == "turn_started")
        .collect();
    let [start] = starts.as_slice() else {
        return Err(
            io::Error::other(format!("expected one Task start receipt: {task_status}")).into(),
        );
    };
    let task_receipt = start["event_id"]
        .as_str()
        .ok_or_else(|| io::Error::other("Task start receipt omitted its event ID"))?;
    assert_ne!(task_receipt, message_receipt);
    assert!(
        receipt_events
            .iter()
            .any(|(_, events)| events.contains(task_receipt.as_bytes())),
        "the relay did not observe the Task start event reported by the CLI"
    );
    team.check_alive(&mut windows, &[], &[], &[], &[]).await?;
    let [lead, reviewer, verifier] = &windows;
    assert_eq!(task_input_count(reviewer, &task, SUMMARY)?, 1);
    input_once(MESSAGE, reviewer, &[lead, verifier])?;
    for other in [lead, verifier] {
        assert!(!other.has_task_input(&task, SUMMARY)?);
    }
    let final_receipts = relay.started_receipts();
    for (delivery, events) in receipt_events {
        assert_eq!(final_receipts.get(&delivery), Some(&events));
    }
    assert_eq!(world.managed_worker_status().await?["delivery_pid"], pid);
    println!(
        "Delivery child {pid} retained; original Task {task} and Message {message} each entered the reviewer once and received one start Receipt"
    );
    for window in windows {
        window.stop().await?;
    }
    Ok(())
}

async fn write_pending(
    team: &SeatedTeam,
    lead: &mut Member,
    verifier: &mut Member,
) -> Result<(String, String)> {
    let target = format!("id={}", team.reviewer_id);
    let task = lead
        .invoke(
            &[
                "task",
                "create",
                &target,
                "--team",
                &team.id,
                "--summary",
                SUMMARY,
            ],
            None,
        )
        .await?;
    let message = verifier
        .invoke(
            &["message", "write", "member", &target, "--team", &team.id],
            Some(MESSAGE),
        )
        .await?;
    Ok((
        task["result"]["task_id"]
            .as_str()
            .ok_or_else(|| io::Error::other("Task write omitted its ID"))?
            .into(),
        message["result"]["message_id"]
            .as_str()
            .ok_or_else(|| io::Error::other("Message write omitted its ID"))?
            .into(),
    ))
}
