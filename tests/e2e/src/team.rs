//! The shared working-Team check, using only public CLI and conversation evidence.

use std::{collections::BTreeSet, future::Future, io, time::Duration};

use serde_json::Value;
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::Member;
use crate::{Result, trace::Signal};

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) const DEFAULT_INPUT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum NoticeKind {
    Message,
    Task,
    Report,
}

/// The operations a scene needs from an agent's live conversation.
pub trait Conversation {
    fn invoke(&mut self, args: &[&str], stdin: Option<&str>)
    -> impl Future<Output = Result<Value>>;

    fn reads_delivery_notices(&self) -> bool {
        false
    }

    fn read_delivered(
        &mut self,
        args: &[&str],
        _kind: NoticeKind,
        _id: &str,
    ) -> impl Future<Output = Result<Value>> {
        async { self.invoke(args, None).await }
    }

    fn wait_for_cli_turn(&self) -> impl Future<Output = Result<()>> {
        async { Ok(()) }
    }

    fn invoke_after_turn(&mut self, args: &[&str]) -> impl Future<Output = Result<Value>> {
        self.invoke(args, None)
    }

    fn shows_once(&self, marker: &str) -> impl Future<Output = Result<()>>;

    fn has_input_line(&self, body: &str) -> Result<bool>;

    fn await_input_line(&self, body: &str) -> impl Future<Output = Result<()>> {
        self.shows_once(body)
    }

    fn await_task_input(&self, _task: &str, summary: &str) -> impl Future<Output = Result<()>> {
        self.await_input_line(summary)
    }

    fn has_task_input(&self, _task: &str, summary: &str) -> Result<bool> {
        self.has_input_line(summary)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Conversation for Member {
    async fn invoke(&mut self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        self.invoke(args, stdin).await
    }

    fn reads_delivery_notices(&self) -> bool {
        crate::providers::reads_notices(self)
    }

    async fn read_delivered(&mut self, args: &[&str], kind: NoticeKind, id: &str) -> Result<Value> {
        if let Some(read) = self.observed_notice_read(kind, id)? {
            return Ok(read);
        }
        self.invoke(args, None).await
    }

    async fn wait_for_cli_turn(&self) -> Result<()> {
        self.wait_for_cli_turn().await
    }

    async fn invoke_after_turn(&mut self, args: &[&str]) -> Result<Value> {
        let output = self.cli_response_after_turn(args, None).await?;
        self.classify_cli_result(args, output).await
    }

    async fn shows_once(&self, marker: &str) -> Result<()> {
        self.conversation_shows_once(marker).await
    }

    fn has_input_line(&self, body: &str) -> Result<bool> {
        self.has_input_line(body)
    }

    async fn await_input_line(&self, body: &str) -> Result<()> {
        self.await_input_line(body).await
    }

    async fn await_task_input(&self, task: &str, summary: &str) -> Result<()> {
        self.await_task_input(task, summary).await
    }

    fn has_task_input(&self, task: &str, summary: &str) -> Result<bool> {
        crate::providers::has_task_input(self, task, summary)
    }
}

/// The Team under test and the evidence provided by the scene around it.
pub struct TeamCheck<'a, C> {
    pub team: &'a str,
    pub other_windows: &'a [&'a C],
    pub other_teams: &'a [&'a str],
    pub previous_teams: &'a [&'a str],
    /// Markers sent to a different Team that none of these Members should receive.
    pub foreign_inputs: &'a [&'a str],
}

impl<'a, C> TeamCheck<'a, C> {
    pub fn new(team: &'a str) -> Self {
        Self {
            team,
            other_windows: &[],
            other_teams: &[],
            previous_teams: &[],
            foreign_inputs: &[],
        }
    }
}

pub struct Seat<'a, C> {
    id: &'a str,
    role: &'a str,
    conversation: &'a mut C,
}

impl<'a, C> Seat<'a, C> {
    pub fn new(id: &'a str, role: &'a str, conversation: &'a mut C) -> Self {
        Self {
            id,
            role,
            conversation,
        }
    }
}

tokio::task_local! { static GROUPED_TEAM_CHECK: (); }

/// Report one shared check after all Teams in the group have been verified.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn check_teams(check: impl Future<Output = Result<()>>) -> Result<()> {
    println!("CHECK team_alive BEGIN");
    GROUPED_TEAM_CHECK.scope((), check).await?;
    println!("CHECK team_alive PASS");
    Ok(())
}

/// Verify the Team from its coordinator and each seated Member.
/// Scenes supply the coordinator first. Each invocation writes fresh probe text.
pub async fn assert_team_alive<'a, C: Conversation + 'a>(
    team: TeamCheck<'_, C>,
    mut seats: impl AsMut<[Seat<'a, C>]>,
) -> Result<()> {
    let seats = seats.as_mut();
    if seats.len() < 2 {
        return Err(io::Error::other("the Team check needs a coordinator and a Member").into());
    }
    let standalone = GROUPED_TEAM_CHECK.try_with(|_| ()).is_err();
    if standalone {
        println!("CHECK team_alive BEGIN");
    }
    step("membership", membership(&team, seats).await)?;

    let probe = Uuid::new_v4().simple().to_string();
    let mut messages = Vec::new();
    for right in 1..seats.len() {
        let left = right - 1;
        let (before, after) = seats.split_at_mut(right);
        let (a, b) = (&mut before[left], &mut after[0]);
        let sent = send(team.team, a, b, &format!("{probe}-{left}-{right}")).await;
        messages.push((left, right, step("messages", sent)?));
        let sent = send(team.team, b, a, &format!("{probe}-{right}-{left}")).await;
        messages.push((right, left, step("messages", sent)?));
    }
    let (lead, members) = seats.split_at_mut(1);
    let (lead, reviewer) = (&mut lead[0], &mut members[0]);
    let work = step("tasks", task(team.team, lead, reviewer, &probe).await)?;
    step(
        "clear outcome",
        outcome(team.team, seats, &messages, &work).await,
    )?;
    step(
        "separation",
        separation(team, seats, &messages, &work).await,
    )?;
    if standalone {
        println!("CHECK team_alive PASS");
    }
    Ok(())
}

async fn membership<C: Conversation>(
    expected: &TeamCheck<'_, C>,
    seats: &mut [Seat<'_, C>],
) -> Result<()> {
    let team = expected.team;
    let directory = seats[0]
        .conversation
        .invoke(&["team", "list"], None)
        .await?;
    let listed = rows(&directory["result"]["teams"])?;
    check(
        listed.len() == expected.other_teams.len() + 1
            && directory["result"]["next_page_token"]
                .as_str()
                .is_none_or(str::is_empty),
        "the active Team directory has unexpected rows",
    )?;
    for id in std::iter::once(team).chain(expected.other_teams.iter().copied()) {
        one(listed, "team_id", id)?;
    }
    let status = seats[0]
        .conversation
        .invoke(&["team", "show", team], None)
        .await?;
    let result = scoped(&status, team)?;
    check(
        result["team_id"] == team
            && result["ended"] == false
            && result["seated_roles"] == seats.len()
            && result["vacant_role_ids"]
                .as_array()
                .is_none_or(Vec::is_empty),
        "expected an open Team with the supplied occupied roles",
    )?;
    let coordinator = seats[0]
        .conversation
        .invoke(&["member", "show", "coordinator", "--team", team], None)
        .await?;
    let named = &scoped_context(&coordinator, team)?["result"]["member_overview"]["members"];
    check(
        rows(named)?.len() == 1 && named[0]["member_id"] == seats[0].id,
        "the expected coordinator was not selected",
    )?;
    let rows = rows(&result["member_overview"]["members"])?;
    check(rows.len() == seats.len(), "unexpected Team membership")?;
    let mut placements = BTreeSet::new();
    for seat in seats {
        let row = one(rows, "member_id", seat.id)?;
        let placement = &row["seat"];
        let node = field(placement, "node_id")?;
        let pane = field(placement, "pane_id")?;
        check(
            placements.insert((node, pane)),
            "two Members share one seat",
        )?;
        check(
            row["role_id"] == seat.role,
            "unexpected recorded Member Role",
        )?;
        verify_seated_conversation(seat.conversation, team, seat.id, seat.role, node, pane).await?;
    }
    Ok(())
}

/// Use the conversation itself to prove that the expected seat is usable.
pub async fn verify_seated_conversation(
    conversation: &mut impl Conversation,
    team: &str,
    member: &str,
    role: &str,
    node: &str,
    pane: &str,
) -> Result<()> {
    let identity_visible = Signal::begin("Member identity in the seated conversation");
    let identity = conversation
        .invoke(&["member", "show", "--team", team], None)
        .await?;
    let context = scoped_context(&identity, team)?;
    let current = one(
        rows(&context["result"]["member_overview"]["members"])?,
        "member_id",
        member,
    )?;
    check(
        context["actor"]["member_id"] == member
            && current["role_id"] == role
            && current["seat"]["node_id"] == node
            && current["seat"]["pane_id"] == pane,
        "the expected Member and Role were not verified in their conversation",
    )?;
    identity_visible.seen("Member, Role and placement match the public Team status");
    Ok(())
}

struct Message {
    id: String,
    body: String,
}

async fn send(
    team: &str,
    from: &mut Seat<'_, impl Conversation>,
    to: &mut Seat<'_, impl Conversation>,
    marker: &str,
) -> Result<Message> {
    let target = format!("id={}", to.id);
    let output = from
        .conversation
        .invoke(
            &["message", "write", "member", &target, "--team", team],
            Some(marker),
        )
        .await?;
    let id = field(&output["result"], "message_id")?;
    to.conversation.await_input_line(marker).await?;
    let read = to
        .conversation
        .read_delivered(
            &["message", "read", id, "--team", team],
            NoticeKind::Message,
            id,
        )
        .await?;
    let received = one(rows(&read["result"]["messages"])?, "message_id", id)?;
    check(
        received["body"] == marker
            && received["source_team_id"] == team
            && received["recipient_team_id"] == team
            && received["source_member_id"] == from.id
            && received["recipient_member_id"] == to.id,
        "the recipient could not read the exact Message and its sender",
    )?;
    Ok(Message {
        id: id.into(),
        body: marker.into(),
    })
}

struct Work {
    id: String,
    command: String,
    summary: String,
    progress: String,
    result: String,
}

async fn task(
    team: &str,
    coordinator: &mut Seat<'_, impl Conversation>,
    assignee: &mut Seat<'_, impl Conversation>,
    marker: &str,
) -> Result<Work> {
    let target = format!("id={}", assignee.id);
    let command = format!("e2e-{marker}");
    let summary = format!("{marker}-assignment");
    let create = coordinator
        .conversation
        .invoke(
            &[
                "task",
                "create",
                &target,
                "--team",
                team,
                "--summary",
                &summary,
                "--command-id",
                &command,
            ],
            None,
        )
        .await?;
    let id = field(&create["result"], "task_id")?;
    await_task_delivery(
        coordinator.conversation,
        assignee.conversation,
        team,
        id,
        &summary,
    )
    .await?;
    if !assignee.conversation.reads_delivery_notices() {
        let read = assignee
            .conversation
            .invoke(&["task", "read", id, "--team", team], None)
            .await?;
        // Task read exposes Reports. Task list exposes the assignment itself.
        rows(&read["result"]["reports"])?;
    }
    let assigned = assignee
        .conversation
        .read_delivered(&["task", "list", "--team", team], NoticeKind::Task, id)
        .await?;
    let row = one(rows(&scoped(&assigned, team)?["entries"])?, "task_id", id)?;
    check(
        row["summary"] == summary && row["assignee_member_id"] == assignee.id,
        "the assignee could not read the expected assignment",
    )?;

    let progress = format!("{marker}-progress");
    let result = format!("{marker}-result");
    for (kind, body) in [("progress", &progress), ("result", &result)] {
        let write = assignee
            .conversation
            .invoke(
                &["task", "write", id, "--kind", kind, "--team", team],
                Some(body),
            )
            .await?;
        let report = field(&write["result"], "report_id")?;
        let input = coordinator.conversation.await_input_line(body).await;
        let history = coordinator
            .conversation
            .read_delivered(
                &["task", "read", id, "--history", "--team", team],
                NoticeKind::Report,
                report,
            )
            .await?;
        let received = one(rows(&history["result"]["reports"])?, "report_id", report)?;
        check(
            received["kind"] == kind
                && received["member_id"] == assignee.id
                && received["task_id"] == id
                && received["body"] == *body,
            "the coordinator could not read the exact Report",
        )?;
        if let Err(error) = input {
            Signal::begin("recorded Report in the coordinator conversation").product_failed(
                &format!("Report {report} is readable but absent from the conversation"),
            );
            return Err(error);
        }
    }

    coordinator
        .conversation
        .invoke(&["task", "close", id, "--team", team], None)
        .await?;
    let open = coordinator
        .conversation
        .invoke(&["task", "list", "--team", team], None)
        .await?;
    check(
        rows(&scoped(&open, team)?["entries"])?
            .iter()
            .all(|row| row["task_id"] != id),
        "closed Task still appears in the open list",
    )?;
    Ok(Work {
        id: id.into(),
        command,
        summary,
        progress,
        result,
    })
}

type Route = (usize, usize, Message);

/// Confirm the Task in the intended conversation and in the sender's public history.
pub async fn await_task_delivery(
    sender: &mut impl Conversation,
    recipient: &impl Conversation,
    team: &str,
    task: &str,
    summary: &str,
) -> Result<()> {
    await_task_receipt(
        sender,
        recipient,
        team,
        task,
        summary,
        TaskReceipt::RECEIVED,
    )
    .await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn await_task_start(
    sender: &mut impl Conversation,
    recipient: &impl Conversation,
    team: &str,
    task: &str,
    summary: &str,
    delivery: &str,
) -> Result<()> {
    await_task_receipt(
        sender,
        recipient,
        team,
        task,
        summary,
        TaskReceipt {
            original_delivery: Some(delivery),
            ..TaskReceipt::STARTED
        },
    )
    .await
}

#[derive(Clone, Copy)]
pub(crate) struct TaskReceipt<'a> {
    require_started: bool,
    original_delivery: Option<&'a str>,
}

impl TaskReceipt<'_> {
    pub(crate) const RECEIVED: Self = Self {
        require_started: false,
        original_delivery: None,
    };

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) const STARTED: Self = Self {
        require_started: true,
        original_delivery: None,
    };
}

async fn await_task_receipt(
    sender: &mut impl Conversation,
    recipient: &impl Conversation,
    team: &str,
    task: &str,
    summary: &str,
    expected: TaskReceipt<'_>,
) -> Result<()> {
    if let Err(error) = recipient.await_task_input(task, summary).await {
        let status = task_delivery_status(sender, team, task).await;
        eprintln!("Task input missing for {task}; sender state: {status:?}");
        if let Ok(row) = status
            && !task_has_receipt(&row, expected)?
        {
            Signal::begin("recorded Task in the assignee conversation")
                .product_failed(&format!("Task {task} has no input or receipt"));
        }
        return Err(error);
    }
    wait_for_task_receipt(
        sender,
        team,
        task,
        &mut (Instant::now() + Duration::from_secs(8)),
        expected,
    )
    .await?;
    check(
        recipient.has_task_input(task, summary)?,
        "the Task input was not present after its receipt",
    )
}

pub(crate) async fn wait_for_task_receipt(
    sender: &mut impl Conversation,
    team: &str,
    task: &str,
    deadline: &mut Instant,
    expected: TaskReceipt<'_>,
) -> Result<Value> {
    let receipt = Signal::begin("public Task receipt");
    let args = ["task", "list", "--all", "--team", team];
    while let Some(listed) = read_receipt_page(sender, &args, deadline).await? {
        let row = task_assignment(&listed, team, task)?;
        if task_has_receipt(row, expected)? {
            receipt.seen(&format!("sender sees the receipt for Task {task}"));
            return Ok(row.clone());
        }
        tokio::task::yield_now().await;
    }
    receipt.missing();
    Err(io::Error::other(format!("Task {task} has no confirmed receipt")).into())
}

async fn read_receipt_page(
    sender: &mut impl Conversation,
    args: &[&str],
    deadline: &mut Instant,
) -> Result<Option<Value>> {
    let start = Instant::now();
    if start >= *deadline {
        return Ok(None);
    }
    sender.wait_for_cli_turn().await?;
    // The previous turn has its own deadline. Charge only the receipt read
    // and keep the remaining budget across pages and senders.
    *deadline += start.elapsed();
    match timeout_at(*deadline, sender.invoke_after_turn(args)).await {
        Ok(result) => result.map(Some),
        Err(_) => Ok(None),
    }
}

pub(crate) async fn task_delivery_status(
    sender: &mut impl Conversation,
    team: &str,
    task: &str,
) -> Result<Value> {
    let listed = sender
        .invoke(&["task", "list", "--all", "--team", team], None)
        .await?;
    Ok(task_assignment(&listed, team, task)?.clone())
}

fn task_assignment<'a>(listed: &'a Value, team: &str, task: &str) -> Result<&'a Value> {
    // The public inbox also has recovery and cancellation rows for a Task.
    const ASSIGNMENT_ISSUED: u64 = 1;
    let mut assignments = rows(&scoped(listed, team)?["entries"])?
        .iter()
        .filter(|row| row["task_id"] == task && row["kind"] == ASSIGNMENT_ISSUED);
    let row = assignments
        .next()
        .ok_or_else(|| io::Error::other(format!("no assignment row for Task {task}")))?;
    check(
        assignments.next().is_none(),
        "duplicate assignment rows in the Task list",
    )?;
    Ok(row)
}

fn task_has_receipt(row: &Value, expected: TaskReceipt<'_>) -> Result<bool> {
    Ok(rows(&row["delivery_receipts"])?.iter().any(|receipt| {
        let stage = receipt["stage_code"].as_str();
        expected
            .original_delivery
            .is_none_or(|delivery| receipt["delivery_id"] == delivery)
            && match stage {
                Some("turn_started") => true,
                Some("received") => !expected.require_started,
                _ => false,
            }
    }))
}

pub(crate) async fn wait_for_message_receipts(
    sender: &mut impl Conversation,
    team: &str,
    ids: &[&str],
    deadline: &mut Instant,
    require_started: bool,
    verify: impl Fn(&Value) -> Result<()>,
) -> Result<()> {
    let receipt = Signal::begin("public Message receipt");
    let args = ["message", "list", "--team", team];
    while let Some(sent) = read_receipt_page(sender, &args, deadline).await? {
        let listed = rows(&sent["messages"])?;
        let mut complete = true;
        for id in ids {
            let row = one(listed, "message_id", id)?;
            verify(row)?;
            match field(row, "delivery_stage")? {
                "started" => {}
                "handed_off" if !require_started => {}
                "waiting" | "awaiting_confirmation" | "handed_off" => complete = false,
                // An active direct claim is exposed as unknown without a
                // reason. An unresolved outcome has its own reason.
                "unknown" if row.get("reason").is_some_and(Value::is_null) => complete = false,
                stage => {
                    return Err(
                        io::Error::other(format!("sender sees delivery {stage}: {row}")).into(),
                    );
                }
            }
        }
        if complete {
            receipt.seen("sender sees delivery confirmation");
            return Ok(());
        }
        tokio::task::yield_now().await;
    }
    receipt.missing();
    Err(io::Error::other(format!(
        "Messages {ids:?} did not reach the expected receipt stage"
    ))
    .into())
}

async fn outcome(
    team: &str,
    seats: &mut [Seat<'_, impl Conversation>],
    messages: &[Route],
    task: &Work,
) -> Result<()> {
    // The conversation signal can precede publication of the provider's
    // receipt. Observe the public status within one deadline for all sends.
    let mut deadline = Instant::now() + Duration::from_secs(8);
    for (from, to, message) in messages {
        let recipient = seats[*to].id;
        wait_for_message_receipts(
            seats[*from].conversation,
            team,
            &[&message.id],
            &mut deadline,
            false,
            |row| {
                check(
                    row["recipient_team_id"] == team
                        && row["recipient_member_id"] == recipient
                        && row["preview"] == message.body,
                    "the sender could not see the expected Message and its recipient",
                )
            },
        )
        .await?;
    }
    let row = task_delivery_status(seats[0].conversation, team, &task.id).await?;
    check(
        row["command_id"] == task.command
            && row["status"] == "closed"
            && task_has_receipt(&row, TaskReceipt::RECEIVED)?,
        "sender cannot see the closed Task and its confirmed delivery",
    )?;
    Ok(())
}

async fn separation<C: Conversation>(
    team: TeamCheck<'_, C>,
    seats: &mut [Seat<'_, C>],
    messages: &[Route],
    task: &Work,
) -> Result<()> {
    for (_, to, message) in messages {
        confined(seats, team.other_windows, *to, |window| {
            window.has_input_line(&message.body)
        })?;
    }
    confined(seats, team.other_windows, 1, |window| {
        window.has_task_input(&task.id, &task.summary)
    })?;
    for marker in [&task.progress, &task.result] {
        confined(seats, team.other_windows, 0, |window| {
            window.has_input_line(marker)
        })?;
    }
    for marker in team.foreign_inputs {
        for seat in &*seats {
            check(
                !seat.conversation.has_input_line(marker)?,
                "a foreign body entered this Team",
            )?;
        }
    }
    for previous in team.previous_teams {
        verify_closed_team(seats[0].conversation, previous).await?;
    }
    Ok(())
}

pub(crate) async fn verify_closed_team(
    conversation: &mut impl Conversation,
    team: &str,
) -> Result<()> {
    let history = conversation.invoke(&["team", "show", team], None).await?;
    let status = scoped(&history, team)?;
    check(
        status["team_id"] == team && status["ended"] == true,
        "the closed Team's record could not be read",
    )
}

fn confined<C: Conversation>(
    seats: &[Seat<'_, C>],
    other_windows: &[&C],
    recipient: usize,
    contains: impl Fn(&C) -> Result<bool>,
) -> Result<()> {
    for (index, seat) in seats.iter().enumerate() {
        check(
            contains(seat.conversation)? == (index == recipient),
            "an input entered the wrong conversation or disappeared",
        )?;
    }
    for window in other_windows {
        check(!contains(window)?, "an input escaped to a different Team")?;
    }
    Ok(())
}

fn field<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value[field]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| io::Error::other(format!("missing {field} in CLI output")).into())
}

fn rows(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| io::Error::other("missing rows in CLI output").into())
}

fn scoped<'a>(output: &'a Value, team: &str) -> Result<&'a Value> {
    Ok(&scoped_context(output, team)?["result"])
}

fn scoped_context<'a>(output: &'a Value, team: &str) -> Result<&'a Value> {
    let contexts = rows(&output["result"]["contexts"])?;
    let mut matches = contexts
        .iter()
        .filter(|row| row["actor"]["team_id"] == team);
    let context = matches
        .next()
        .ok_or_else(|| io::Error::other("selected Team is missing from the CLI response"))?;
    check(
        matches.next().is_none(),
        "selected Team appears twice in the CLI response",
    )?;
    Ok(context)
}

fn one<'a>(rows: &'a [Value], field: &str, key: &str) -> Result<&'a Value> {
    let mut matches = rows.iter().filter(|row| row[field] == key);
    let row = matches
        .next()
        .ok_or_else(|| io::Error::other(format!("no row for {field}={key}")))?;
    check(matches.next().is_none(), "duplicate row in CLI output")?;
    Ok(row)
}

fn check(condition: bool, detail: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Signal::begin("working Team contract").product_failed(detail);
        Err(io::Error::other(detail).into())
    }
}

fn step<T>(stage: &str, result: Result<T>) -> Result<T> {
    result.map_err(|error| io::Error::other(format!("Team liveness / {stage}: {error}")).into())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn wait_for_conversation_input(
    deadline: Instant,
    observed: impl Fn() -> Result<bool>,
    mut changed: impl AsyncFnMut() -> Result<()>,
    missing: impl FnOnce() -> io::Error,
) -> Result<()> {
    let started = Instant::now();
    let signal = Signal::begin("complete conversation input");
    let result = timeout_at(deadline, async {
        while !observed()? {
            changed().await?;
        }
        Ok(())
    })
    .await
    .map_err(|_| missing().into())
    .and_then(|received| received);
    if result.is_ok() {
        signal.seen(&format!(
            "matching input recorded after {:.3} s",
            started.elapsed().as_secs_f64()
        ));
    } else {
        signal.missing();
    }
    result
}

#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
pub(crate) fn one_input(count: usize) -> Result<bool> {
    match count {
        0 => Ok(false),
        1 => Ok(true),
        count => Err(io::Error::other(format!("conversation received {count} copies")).into()),
    }
}

#[cfg(test)]
mod tests;
