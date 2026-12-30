use std::{env, io, path::Path, time::Duration};

use serde_json::Value;
use tokio::{
    net::TcpStream,
    time::{Instant, timeout_at},
};

use crate::{
    Member, Result, World,
    providers::{Provider, input_body, task_input_matches},
    team::{
        Conversation, NoticeKind, TaskReceipt, wait_for_message_receipts, wait_for_task_receipt,
    },
    trace::Signal,
    world::{AgentMode, departure::ready_target, formation::SeatedTeam},
};

#[derive(Clone, Copy)]
enum Order<'a> {
    ServerOnly,
    ServerFirst,
    WorkerFirst,
    Replace(&'a Path),
}

const PREVIOUS_BINARY: &str = "AZAMI_E2E_PREVIOUS_AZAMI";
const RESTARTS: [&str; 3] = ["server-only", "server-first", "worker-first"];
const REPLACEMENT: &[&str] = &["replace-builds"];

pub fn events() -> &'static [&'static str] {
    if env::var_os(PREVIOUS_BINARY).is_some() {
        REPLACEMENT
    } else {
        &RESTARTS
    }
}

impl Order<'_> {
    async fn stop(self, world: &mut World) -> Result<()> {
        if !matches!(self, Self::ServerOnly) {
            world.stop_worker_for_restart().await?;
        }
        world.stop_server().await
    }

    async fn resume(self, world: &mut World) -> Result<()> {
        match self {
            Self::ServerOnly => world.start_server().await,
            Self::ServerFirst | Self::Replace(_) => {
                if let Self::Replace(next) = self {
                    world.replace_staged_binary(next)?;
                }
                world.start_server().await?;
                world.restart_worker(world.cli()?).await
            }
            Self::WorkerFirst => {
                world.spawn_worker(world.cli()?)?;
                world.start_server().await
            }
        }
    }
}

pub async fn run(binary: &Path, peer: &Path, providers: &[&Provider]) -> Result<()> {
    let [first, second] = providers else {
        return Err(io::Error::other("Runner did not assign the restart seats").into());
    };
    let (sender, recipient) = (*first, *second);
    let mode = AgentMode::selected()?;
    if mode == AgentMode::Real {
        println!(
            "SKIP input held across shutdown and writes during outage: the real launchers have no submission gate or offline caller control"
        );
    }
    let previous = env::var_os(PREVIOUS_BINARY);
    let [server_only, server_first, worker_first] = RESTARTS;
    let ordinary = [
        (server_only, binary, Order::ServerOnly),
        (server_first, binary, Order::ServerFirst),
        (worker_first, binary, Order::WorkerFirst),
    ];
    let replacement;
    let cases = if let Some(previous) = &previous {
        replacement = [(REPLACEMENT[0], Path::new(previous), Order::Replace(binary))];
        replacement.as_slice()
    } else {
        ordinary.as_slice()
    };
    let mut failed = Vec::new();
    for &(label, start_binary, order) in cases {
        println!("EVENT BEGIN {label}");
        match run_world(start_binary, peer, sender, recipient, order, mode).await {
            Ok(()) => println!("EVENT PASS {label}"),
            Err(error) => {
                eprintln!("FAIL {label}: {error}");
                failed.push(label);
            }
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(format!("failed restart cases: {}", failed.join(", "))).into())
    }
}

async fn run_world(
    binary: &Path,
    peer: &Path,
    sender: &Provider,
    recipient: &Provider,
    order: Order<'_>,
    mode: AgentMode,
) -> Result<()> {
    let mut world = match mode {
        AgentMode::Substitute => World::start(binary, peer).await?,
        AgentMode::Real => World::start_real(binary, peer).await?,
    };
    let result = match mode {
        AgentMode::Substitute => exercise(&mut world, sender, recipient, order).await,
        AgentMode::Real => keep_real_seats(&mut world, sender, recipient, order).await,
    };
    let cleanup = world.finish().await;
    result.and(cleanup)
}

async fn keep_real_seats(
    world: &mut World,
    sender: &Provider,
    recipient: &Provider,
    order: Order<'_>,
) -> Result<()> {
    world.start_worker().await?;
    let reviewer = recipient.start(world, "reviewer").await?;
    let (team, mut windows) =
        SeatedTeam::start_with_reviewer(world, sender, recipient, reviewer, "restart-team").await?;
    let mut neighbor = crate::world::departure::Neighbor::start(world, sender, recipient).await?;

    order.stop(world).await?;
    assert_server_refuses_connections(world).await?;
    order.resume(world).await?;
    let [lead, reviewer, verifier] = &mut windows;
    tokio::try_join!(
        ready_target(world, lead),
        ready_target(world, reviewer),
        ready_target(world, verifier),
    )?;

    let alive = crate::team::check_teams(neighbor.check(&team, &mut windows, &[])).await;
    for window in windows.into_iter().chain(neighbor.windows) {
        window.stop().await?;
    }
    alive
}

const HELD_PREFIX: &str = "Read your assigned Task ";
const PENDING_TASK: &str = "Read your assigned Task after planned maintenance.";
// The resubmitted inputs still match the gate prefix and must pass after release.
const OUTAGE_MESSAGE: &str = "Read your assigned Task after the Server returns.";
const OUTAGE_TASK: &str = "Read your assigned Task after the outage request was refused.";

async fn exercise(
    world: &mut World,
    sender: &Provider,
    recipient: &Provider,
    order: Order<'_>,
) -> Result<()> {
    world.start_worker().await?;
    let (reviewer, gate) = recipient
        .start_with_held_input(world, "reviewer", HELD_PREFIX)
        .await?;
    let mut windows = [
        sender.start(world, "coordinator").await?,
        reviewer,
        recipient.start(world, "verifier").await?,
    ];
    let team = SeatedTeam::create(world, &mut windows, "restart-team").await?;
    let [lead, reviewer, verifier] = &mut windows;
    let target = format!("id={}", team.reviewer_id);
    let note = ["message", "write", "member", &target, "--team", &team.id];
    let assignment = |summary| {
        [
            "task",
            "create",
            &target,
            "--team",
            &team.id,
            "--summary",
            summary,
        ]
    };

    let pending_message = format!(
        "{HELD_PREFIX}once the Server returns. {}",
        uuid::Uuid::new_v4()
    );
    let written = verifier.invoke(&note, Some(&pending_message)).await?;
    let pending_message_id = written["result"]["message_id"]
        .as_str()
        .ok_or_else(|| io::Error::other("Accepted Message has no ID"))?;
    let pending_task = task_id(&lead.invoke(&assignment(PENDING_TASK), None).await?)?;
    let queue = Signal::begin("pre-shutdown Message and Task accepted by the hold gate");
    let deadline = world
        .deadline
        .at()
        .min(Instant::now() + Duration::from_secs(8));
    timeout_at(deadline, async {
        let first = gate.wait_for_queue().await?;
        record_held_input(
            reviewer,
            &first,
            pending_message_id,
            &pending_message,
            &pending_task,
        );
        let second = gate.wait_for_queue().await?;
        record_held_input(
            reviewer,
            &second,
            pending_message_id,
            &pending_message,
            &pending_task,
        );
        expect_held_inputs(
            reviewer,
            &[first, second],
            pending_message_id,
            &pending_message,
            &pending_task,
        )
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "hold gate did not acknowledge both inputs for Task {pending_task}"
        ))
    })
    .and_then(|result| result.map_err(io::Error::other))
    .inspect_err(|_| queue.missing())?;
    queue.seen(&format!(
        "Message {pending_message_id} and Task {pending_task} queued"
    ));
    assert!(
        !reviewer.has_input_line(&pending_message)?,
        "Pending Message entered before shutdown"
    );
    assert!(
        !reviewer.has_task_input(&pending_task, PENDING_TASK)?,
        "Pending Task entered before shutdown"
    );

    order.stop(world).await?;
    assert_server_refuses_connections(world).await?;
    let outage_assignment = assignment(OUTAGE_TASK);
    let (message_failure, task_failure) = tokio::join!(
        outage_failure(verifier, &note, Some(OUTAGE_MESSAGE), "Message"),
        outage_failure(lead, &outage_assignment, None, "Task"),
    );
    message_failure?;
    task_failure?;

    order.resume(world).await?;
    tokio::try_join!(
        ready_target(world, lead),
        ready_target(world, reviewer),
        ready_target(world, verifier),
    )?;
    let delivery_deadline = world
        .deadline
        .at()
        .min(Instant::now() + Duration::from_secs(8));
    let pending = timeout_at(delivery_deadline, async {
        let release = Signal::begin("hold gate released the pre-shutdown Message and Task");
        let released = gate.release().await.inspect_err(|_| release.missing())?;
        expect_held_inputs(reviewer, &released, pending_message_id, &pending_message, &pending_task)
            .inspect_err(|_| release.missing())?;
        release.seen(&format!(
            "Message {pending_message_id} and Task {pending_task} released"
        ));
        check_inputs(lead, reviewer, verifier, &pending_message, &pending_task, PENDING_TASK).await?;
        let message_ids = [pending_message_id];
        let (mut message_deadline, mut task_deadline) = (delivery_deadline, delivery_deadline);
        tokio::try_join!(
            wait_for_message_receipts(verifier, &team.id, &message_ids, &mut message_deadline, true, |_| Ok(())),
            wait_for_task_receipt(lead, &team.id, &pending_task, &mut task_deadline, TaskReceipt::STARTED),
        )?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    }).await.map_err(|_| io::Error::other(format!(
        "Message {pending_message_id} and Task {pending_task} did not both enter and start before the delivery deadline"
    )))?;

    let messages = verifier
        .invoke(&["message", "list", "--team", &team.id], None)
        .await?;
    let messages = messages
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("Message list has no message rows"))?;
    assert!(
        messages.iter().all(|row| row["preview"] != OUTAGE_MESSAGE),
        "Rejected Message appeared in sent history"
    );
    let tasks = lead
        .invoke(&["task", "list", "--team", &team.id, "--all"], None)
        .await?;
    let tasks = tasks
        .pointer("/result/contexts/0/result/entries")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("Task list has no task rows"))?;
    assert!(
        tasks.iter().all(|row| row["summary"] != OUTAGE_TASK),
        "Rejected Task appeared in the Ledger"
    );
    assert!(
        !reviewer.has_input_line(OUTAGE_MESSAGE)? && !reviewer.has_input_line(OUTAGE_TASK)?,
        "A rejected operation entered the conversation before resubmission"
    );

    verifier.invoke(&note, Some(OUTAGE_MESSAGE)).await?;
    let retried = task_id(&lead.invoke(&outage_assignment, None).await?)?;
    check_inputs(
        lead,
        reviewer,
        verifier,
        OUTAGE_MESSAGE,
        &retried,
        OUTAGE_TASK,
    )
    .await?;
    println!("PASS refused inputs stayed absent until manually submitted");
    if pending.is_ok() {
        let received = reviewer
            .read_delivered(
                &["message", "read", pending_message_id, "--team", &team.id],
                NoticeKind::Message,
                pending_message_id,
            )
            .await?;
        assert!(
            received["result"]["messages"]
                .as_array()
                .is_some_and(|rows| {
                    rows.iter().any(|row| {
                        row["message_id"] == pending_message_id && row["body"] == pending_message
                    })
                }),
            "Received Message did not match its recorded ID and body"
        );
        println!("PASS pre-shutdown inputs entered once and started after restart");
    }
    let alive = team.check_alive(&mut windows, &[], &[], &[], &[]).await;
    pending.and(alive)
}

async fn assert_server_refuses_connections(world: &World) -> Result<()> {
    let port: u16 = world
        .origin()
        .strip_prefix("https://localhost:")
        .ok_or_else(|| io::Error::other("Server fixture has no loopback origin"))?
        .parse()?;
    let result = timeout_at(world.deadline.at(), TcpStream::connect(("127.0.0.1", port))).await?;
    match result {
        Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
            println!("STOPPED Server exited and its API refused a connection");
            Ok(())
        }
        Err(error) => Err(error.into()),
        Ok(_) => {
            Err(io::Error::other("Server API still accepted connections after shutdown").into())
        }
    }
}

async fn outage_failure(
    member: &mut Member,
    args: &[&str],
    input: Option<&str>,
    operation: &str,
) -> Result<()> {
    let started = Instant::now();
    let failure = member.invoke_failure(args, input).await?;
    let seconds = started.elapsed().as_secs_f64();
    assert_eq!(failure["code"], "client_unavailable", "{failure}");
    assert!(
        failure["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("Cannot reach the Azami server")),
        "{failure}"
    );
    assert!(
        failure["next_commands"]
            .as_array()
            .is_some_and(|commands| !commands.is_empty()),
        "{failure}"
    );
    println!("REFUSED {operation} after {seconds:.3} s while Server was stopped: {failure}");
    Ok(())
}

fn task_id(response: &Value) -> Result<String> {
    response["result"]["task_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("Accepted Task has no ID").into())
}

async fn check_inputs(
    lead: &Member,
    reviewer: &Member,
    verifier: &Member,
    body: &str,
    task: &str,
    summary: &str,
) -> Result<()> {
    reviewer.await_input_line(body).await?;
    reviewer.await_task_input(task, summary).await?;
    for other in [lead, verifier] {
        assert!(
            !other.has_input_line(body)? && !other.has_task_input(task, summary)?,
            "A restart input entered an unrelated conversation"
        );
    }
    Ok(())
}

fn is_pending_message(member: &Member, input: &str, message_id: &str, message: &str) -> bool {
    (crate::providers::reads_notices(member)
        && crate::providers::agy::notice::names_item(input, NoticeKind::Message, message_id))
        || input_body(member, input)
            .lines()
            .any(|line| line == message)
}

fn record_held_input(member: &Member, input: &str, message_id: &str, message: &str, task: &str) {
    let signal = Signal::begin("pre-shutdown input at the hold gate");
    if is_pending_message(member, input, message_id, message) {
        signal.seen(&format!("Message {message_id} accepted"));
    } else if is_pending_task(member, input, task) {
        signal.seen(&format!("Task {task} accepted"));
    } else {
        signal.missing();
    }
}

fn is_pending_task(member: &Member, input: &str, task: &str) -> bool {
    (crate::providers::reads_notices(member)
        && crate::providers::agy::notice::names_item(input, NoticeKind::Task, task))
        || task_input_matches(member, input, task, PENDING_TASK)
}

fn expect_held_inputs(
    member: &Member,
    inputs: &[String],
    message_id: &str,
    message: &str,
    task: &str,
) -> Result<()> {
    let messages = inputs
        .iter()
        .filter(|input| is_pending_message(member, input, message_id, message))
        .count();
    let tasks = inputs
        .iter()
        .filter(|input| is_pending_task(member, input, task))
        .count();
    if inputs.len() != 2 || messages != 1 || tasks != 1 {
        return Err(io::Error::other(format!("hold gate reported {messages} matching Messages and {tasks} matching inputs for Task {task}")).into());
    }
    Ok(())
}

/// Keep one original Task and a Result whose write starts while the Server is down.
pub async fn pending_receipt(
    world: &mut World,
    sender: &Provider,
    recipient: &Provider,
    candidate: Option<&Path>,
) -> Result<()> {
    use crate::world::{
        formation::replacement::{DELIVERY, PendingTask},
        rpc_fault::{Boundary, PREPARE, RECEIPT},
    };
    const BODY: &str = "Keep the Result written during the Server outage.";
    const REPORT: &str = "replacement-result";
    world.start_worker().await?;
    let relay = world.rpc_relay()?;
    let mut held = relay.arm(RECEIPT, Boundary::BeforeWriter, Some(DELIVERY))?;
    let reviewer = recipient.start(world, "reviewer").await?;
    let mut task = PendingTask::issue(world, sender, recipient, reviewer).await?;
    held.arrived(world.deadline.at(), DELIVERY).await?;
    let mut prepare = world
        .rpc_relay()?
        .arm(PREPARE, Boundary::BeforeWriter, Some(REPORT))?;
    world.stop_server().await?;
    held.release(false)?;
    if let Some(candidate) = candidate {
        world.replace_staged_binary(candidate)?;
    }
    let report = [
        "task",
        "write",
        &task.id,
        "--kind",
        "result",
        "--team",
        &task.team.id,
        "--command-id",
        REPORT,
    ];
    let write = task.windows[1].invoke(&report, Some(BODY));
    let restart = async {
        prepare.arrived(world.deadline.at(), REPORT).await?;
        prepare.release(false)?;
        world.start_server().await
    };
    tokio::try_join!(write, restart)?;
    task.check(world).await?;
    let history = task.windows[0]
        .invoke(
            &[
                "task",
                "read",
                &task.id,
                "--team",
                &task.team.id,
                "--history",
            ],
            None,
        )
        .await?;
    let mut matching = history["result"]["reports"]
        .as_array()
        .expect("Task Reports")
        .iter()
        .filter(|row| row["body"] == BODY);
    let row = matching
        .next()
        .expect("the Result written during the outage");
    assert!(
        matching.next().is_none(),
        "the Result body must be stored once"
    );
    assert_eq!(row["report_id"], format!("report:{REPORT}"));
    Ok(())
}
