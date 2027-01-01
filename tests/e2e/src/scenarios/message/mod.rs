pub mod agy_busy_notice;
pub mod agy_missed_idle;
pub mod agy_missing_trace;
pub mod agy_restart;
pub mod agy_task_busy;
pub mod agy_task_interrupted;
pub mod agy_task_quota;
pub mod agy_task_restart;
pub mod agy_task_unclaimed;
pub mod list;
pub mod read;
pub mod write;

use std::io;

use serde_json::Value;

use crate::team::{Seat, TeamCheck, assert_team_alive};
use crate::{
    Member, Result, World,
    providers::{self, Provider},
    world::{departure::ready_seating_target, formation::starts_team},
};

fn rows<'a>(value: &'a Value, pointer: &str) -> Result<&'a [Value]> {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            io::Error::other(format!("Missing Message rows at {pointer}: {value}")).into()
        })
}

fn only_message<'a>(rows: &'a [Value], id: &str) -> Result<&'a Value> {
    let mut matching = rows.iter().filter(|row| row["message_id"] == id);
    match (matching.next(), matching.next()) {
        (Some(row), None) => Ok(row),
        _ => Err(io::Error::other(format!("Expected exactly one row for {id}: {rows:?}")).into()),
    }
}

struct Envelope<'a> {
    team: &'a str,
    sender: &'a str,
    recipient: &'a str,
    body: &'a str,
}

impl Envelope<'_> {
    fn check(&self, row: &Value) {
        assert_eq!(row["source_team_id"], self.team, "{row}");
        assert_eq!(row["source_member_id"], self.sender, "{row}");
        assert_eq!(row["recipient_team_id"], self.team, "{row}");
        assert_eq!(row["recipient_member_id"], self.recipient, "{row}");
    }
}

fn message_payload(input: &str) -> Option<(&str, &str)> {
    let (text, reference) = input.rsplit_once("\n\n[azami-delivery:v3 ")?;
    let reference = reference.strip_suffix(']')?;
    if reference.len() != 8 || !reference.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let body = text
        .strip_prefix("azami message write ")
        .map_or(Some(text), |reply| {
            reply.split_once("\n\n").map(|(_, body)| body)
        })?;
    let body = body
        .strip_prefix("[再送 / Resent delivery ")
        .map_or(Some(body), |header| {
            header.split_once("]\n\n").map(|(_, body)| body)
        })?;
    Some((body, reference))
}

pub(crate) fn has_message_input(member: &Member, body: &str) -> Result<bool> {
    let inline = member
        .has_matching_input(|input| {
            message_payload(providers::input_body(member, input))
                .is_some_and(|(actual, _reference)| actual == body)
        })
        .map_err(|error| io::Error::other(format!("Message input {body:?}: {error}")))?;
    let read = member
        .has_notice_body(Some(crate::team::NoticeKind::Message), None, body)?
        .unwrap_or(false);
    crate::team::one_input(usize::from(inline) + usize::from(read))
}

pub(crate) async fn await_message_input(member: &Member, body: &str) -> Result<()> {
    member
        .await_input(|| has_message_input(member, body), body)
        .await
}

pub(crate) fn input_once(body: &str, recipient: &Member, other_windows: &[&Member]) -> Result<()> {
    let copies = has_message_input(recipient, body);
    for window in other_windows {
        window_has_no_input(window, body)?;
    }
    assert!(
        copies?,
        "Message did not reach its destination conversation: {body}"
    );
    Ok(())
}

fn window_has_no_input(member: &Member, body: &str) -> Result<()> {
    if has_message_input(member, body)? {
        return Err(
            io::Error::other(format!("Message reached an unrelated conversation: {body}")).into(),
        );
    }
    Ok(())
}

pub async fn run(action: &str, world: &mut World) -> Result<()> {
    // A hosted agent needs the Worker's active terminal endpoint at launch.
    world.start_worker().await?;
    let controlled = std::env::var_os("AZAMI_E2E_CONTROLLED").is_some_and(|value| value == "1");
    match action {
        "message/write-steer-receipt" => write::late_steer_receipt(world).await,
        "message/write" if controlled => write::run(world).await,
        "message/list" if controlled => list::run(world).await,
        "message/read" => read::run(world).await,
        "message/write" => {
            let team = providers::available(world.agents())?;
            if let [sender, recipient] = team.as_slice()
                && recipient.reads_notices()
            {
                reopen_after_shared_server_loss(world, sender, recipient).await?;
            }
            basic(action, world).await
        }
        "message/list" => basic(action, world).await,
        _ => Err(io::Error::other(format!("Unknown Message scene: {action}")).into()),
    }
}

async fn reopen_after_shared_server_loss(
    world: &mut World,
    sender: &Provider,
    recipient: &Provider,
) -> Result<()> {
    use crate::{providers::agy::STARTUP_ATTEMPTS, team::NoticeKind, trace::Signal};

    let mut lead = sender.start(world, "shared-server-lead").await?;
    let mut reviewer = recipient.start(world, "shared-server-reviewer").await?;
    let session = reviewer
        .session_id()
        .ok_or_else(|| io::Error::other("No conversation to resume"))?
        .to_owned();
    let pane = ready_seating_target(world, &mut reviewer).await?;
    let team = starts_team(&mut lead, "shared-server-reopen").await?;
    let original = seat_at(world, &mut lead, &mut reviewer, &team, "reviewer").await?;
    world.stop_shared_agent_server().await?;
    let visible = Signal::begin("disconnected agent remains visible and requires reopening");
    lead.await_team_targets(&team, |targets| {
        targets.iter().any(|row| {
            row["target_id"] == pane
                && row["seating"]["status"] == "shared_server_disconnected"
                && row["eligible"] == false
                && row["seating"]["guidance"]
                    .as_str()
                    .is_some_and(|text| text.contains("Reopen"))
        })
    })
    .await
    .inspect_err(|_| visible.missing())?;
    visible.seen("pane list reports the disconnected shared server");

    let body = "Keep this Message waiting across loss of the shared agent server.";
    let message = lead.sends_to(&format!("id={original}"), body).await?;
    let row = list::sent_message(&mut lead, &team, &message).await?;
    assert_eq!(row["delivery_stage"], "waiting");
    assert!(!has_message_input(&reviewer, body)?);
    let attempts = world.root().join(STARTUP_ATTEMPTS);
    let startup_count = || -> Result<usize> {
        let recorded = match std::fs::read_to_string(&attempts) {
            Ok(recorded) => recorded,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(error) => return Err(error.into()),
        };
        let mut count = 0;
        for line in recorded.lines() {
            let notice: String = serde_json::from_str(line)?;
            if providers::agy::notice::names_item(&notice, NoticeKind::Message, &message) {
                count += 1;
            }
        }
        Ok(count)
    };
    assert_eq!(startup_count()?, 0);
    Signal::begin("Message waiting while the shared server is down")
        .seen("recorded with zero notice sender launches");

    let terminal = reviewer.end_agent().await?;
    world.start_shared_agent_server().await?;
    let mut reopened = recipient
        .resume(world, "shared-server-reopened", Some(terminal), &session)
        .await?;
    let published = ready_seating_target(world, &mut reopened).await?;
    assert_eq!(published, pane);
    assert_eq!(
        crate::world::departure::own_pane(&mut reopened, &team, &original).await?,
        pane
    );
    Signal::begin("shared receiver reopened").seen("same pane and Member seat");
    let notice = Signal::begin("one startup notice for the original waiting Message");
    reopened
        .await_input(
            || reopened.has_delivery_notice(NoticeKind::Message, &message),
            &message,
        )
        .await
        .inspect_err(|_| notice.missing())?;
    assert_eq!(startup_count()?, 1);
    notice.seen("original reference reached the reopened conversation");
    let input = await_message_input(&reopened, body).await;
    assert_eq!(startup_count()?, 1);
    assert!(reopened.has_delivery_notice(NoticeKind::Message, &message)?);
    input?;
    crate::world::departure::confirm_delivery(&mut lead, &team, &original, &message).await?;
    input_once(body, &reopened, &[&lead])?;
    assert_eq!(startup_count()?, 1);
    Signal::begin("original waiting Message delivered")
        .seen("one notice sender launch and one delivered body");
    lead.invoke(&["team", "close", &team], None).await?;
    reopened.stop().await?;
    lead.stop().await
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum AgyHookCase {
    Recorded,
    Dropped,
    NotifyAgySender,
    Missing,
}

/// Exercise the provider response and the original notice's Receipt.
pub async fn agy_hook_response(
    binary: &std::path::Path,
    peer: &std::path::Path,
    coordinator: &Provider,
    case: AgyHookCase,
) -> Result<()> {
    use crate::{providers::agy as fixture, team::NoticeKind};

    let mut world = World::start(binary, peer).await?;
    let launcher = std::env::var_os("AZAMI_E2E_MANAGED_LAUNCHER");
    let outcome = async {
        start_agy_hook_worker(&mut world, launcher.as_deref()).await?;
        world.stop_shared_agent_server().await?;
        let session = uuid::Uuid::new_v4().to_string();
        let sender_session = (case == AgyHookCase::NotifyAgySender)
            .then(|| uuid::Uuid::new_v4().to_string());
        let (mut lead, mut receiver) = if let Some(sender_session) = &sender_session {
            (
                fixture::start_daemon_owner(&world, sender_session).await?,
                fixture::PROVIDER.resume(&world, "agy-hook-loss-receiver", None, &session).await?,
            )
        } else {
            (
                coordinator.start(&world, "agy-hook-loss-lead").await?,
                fixture::start_daemon_owner(&world, &session).await?,
            )
        };
        let team = starts_team(&mut lead, "agy-hook-loss").await?;
        let member = seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
        if let Some(sender_session) = &sender_session {
            settle_formation_notices(&world, &mut lead, &team, sender_session).await?;
        }
        let body = "Keep the original Message when its hook response is lost.";
        let message = lead.sends_to(&format!("id={member}"), body).await?;
        let command = message.strip_prefix("message:").ok_or("missing Message ID")?;
        let looked_up = lead
            .invoke(&["message", "write", "--command-id", command, "--team", &team], None)
            .await?;
        assert_eq!(looked_up["result"]["message_id"], message);
        receiver
            .await_input(
                || receiver.has_delivery_notice(NoticeKind::Message, &message),
                &message,
            )
            .await?;
        let inputs = receiver.inputs()?;
        let notice = inputs
            .iter()
            .find(|input| fixture::notice::names_item(input, NoticeKind::Message, &message))
            .ok_or("missing original notice")?;
        crate::team::check_teams(async {
            if case == AgyHookCase::Missing {
                let history = world.root().join("home/.gemini/antigravity-cli/brain")
                    .join(&session).join(".system_generated/logs/transcript.jsonl");
                std::fs::create_dir_all(history.parent().ok_or("missing history directory")?)?;
                std::fs::write(&history, format!("{}\n{}\n",
                    serde_json::json!({"type": "USER_INPUT", "content": notice}),
                    serde_json::json!({"type": "PLANNER_RESPONSE", "content": "Turn finished."}),
                ))?;
                receiver.provider_event("turn-idle").await?;
                list::unknown(&mut lead, &team, &message, world.deadline.at()).await?;
                lead.await_input(|| lead.check_input_count(body), body).await?;
                let next = lead.sends_to(&format!("id={member}"), "The next Message after the lost hook.").await?;
                receiver.await_input(
                    || receiver.has_delivery_notice(NoticeKind::Message, &next),
                    "new Message notice after the unconfirmed one",
                ).await?;
                assert!(!has_message_input(&receiver, body)?);
                assert_eq!(receiver.inputs()?.iter().filter(|input| fixture::notice::names_item(input, NoticeKind::Message, &message)).count(), 1);
                return Ok(());
            }
            let record = case == AgyHookCase::Recorded;
            let foreign = uuid::Uuid::new_v4().to_string();
            for (conversation, input) in [
                (foreign.as_str(), notice.as_str()),
                (session.as_str(), "A different invocation"),
            ] {
                let rejected =
                    fixture::invoke_notice_hook(&world, conversation, input, false).await?;
                assert!(
                    rejected["response"].is_null(),
                    "an unrelated invocation could obtain the pending Message"
                );
            }
            let first = fixture::invoke_notice_hook(&world, &session, notice, record).await?;
            assert_eq!(
                first["response"]["injectSteps"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|step| step["userMessage"].as_str())
                    .filter(|text| text.lines().any(|line| line == body))
                    .count(),
                1,
                "the original notice did not return its Message body"
            );
            let repeat = fixture::invoke_notice_hook(&world, &session, notice, false).await?;
            assert!(
                repeat["response"]["injectSteps"]
                    .as_array()
                    .is_none_or(Vec::is_empty),
                "the replay returned an injection after an uncertain first response"
            );
            if record {
                receiver
                    .await_input(|| has_message_input(&receiver, body), body)
                    .await?;
                list::started(&mut lead, &team, &[&message]).await?;
            } else {
                list::unknown(&mut lead, &team, &message, world.deadline.at()).await?;
                if let Some(sender_session) = &sender_session {
                    let notices = [
                        message_delivery_notice(&format!("start-unconfirmed:delivery:{message}")),
                        message_delivery_notice(&format!("non-delivery:delivery:{message}")),
                    ];
                    let matching = |input: &str| notices.iter().any(|notice| notice == input);
                    lead.await_input(|| lead.has_matching_input(matching), "start-unconfirmed notification").await?;
                    let notice = lead.inputs()?.into_iter().find(|input| matching(input))
                        .ok_or("missing start-unconfirmed notification")?;
                    fixture::invoke_notice_hook(&world, sender_session, &notice, true).await?;
                    let replay = fixture::invoke_notice_hook(&world, sender_session, &notice, false).await?;
                    assert!(replay["response"].is_null());
                }
                lead.await_input(|| lead.check_input_count(body), body)
                    .await?;
                assert!(!has_message_input(&receiver, body)?);
            }
            assert_eq!(
                receiver
                    .inputs()?
                    .iter()
                    .filter(|input| fixture::notice::names_item(
                        input,
                        NoticeKind::Message,
                        &message
                    ))
                    .count(),
                1
            );
            Ok(())
        })
        .await?;
        receiver.stop().await?;
        lead.stop().await
    }
    .await;
    finish_agy_hook_world(world, launcher.is_some(), outcome).await
}

async fn start_agy_hook_worker(
    world: &mut World,
    launcher: Option<&std::ffi::OsStr>,
) -> Result<()> {
    if let Some(launcher) = launcher {
        world.spawn_managed_worker(std::path::Path::new(launcher))?;
        world.wait_for_worker().await?;
        println!("Antigravity hook E2E is using the managed Worker");
        Ok(())
    } else {
        world.start_worker().await
    }
}

async fn finish_agy_hook_world(mut world: World, managed: bool, outcome: Result<()>) -> Result<()> {
    let outcome = if managed {
        let stopped = world.stop_worker_for_restart().await;
        outcome.and(stopped)
    } else {
        outcome
    };
    outcome.and(world.finish().await)
}

#[derive(Clone, Copy)]
pub enum AgyWorkCase {
    Task,
    FirstTurnTask,
    Report,
    LargeReport,
    LargeReportRestart,
}

pub async fn agy_work_response(
    binary: &std::path::Path,
    peer: &std::path::Path,
    other: &Provider,
    case: AgyWorkCase,
) -> Result<()> {
    use crate::{providers::agy as fixture, team};

    let mut world = World::start(binary, peer).await?;
    let launcher = std::env::var_os("AZAMI_E2E_MANAGED_LAUNCHER");
    let first_turn = matches!(case, AgyWorkCase::FirstTurnTask);
    let is_task = first_turn || matches!(case, AgyWorkCase::Task);
    let outcome = async {
        start_agy_hook_worker(&mut world, launcher.as_deref()).await?;
        world.stop_shared_agent_server().await?;
        let mut session = uuid::Uuid::new_v4().to_string();
        let agy = if first_turn {
            crate::scenarios::agy::enable_auto_start(&world)?;
            crate::scenarios::agy::start_first_ordinary(&mut world, "agy-first-task", None).await?
        } else {
            fixture::start_daemon_owner(&world, &session).await?
        };
        let other = other.start(&world, "agy-work-other").await?;
        let (mut lead, mut reviewer) = match case {
            AgyWorkCase::Task | AgyWorkCase::FirstTurnTask => (other, agy),
            AgyWorkCase::Report | AgyWorkCase::LargeReport | AgyWorkCase::LargeReportRestart => (agy, other),
        };
        let team = starts_team(&mut lead, "agy-work-hook").await?;
        let member = if first_turn {
            let label = format!("Antigravity CLI ({})", reviewer.provider_pid()?);
            let target = crate::scenarios::agy::published_window(&world, &mut lead, |row| {
                row["label"] == label && row["eligible"] == true
            })
            .await?;
            let entry = format!("reviewer@{}", required_string(&target, "/target_id")?);
            let response = lead
                .invoke(&["member", "add", "--team", &team, "--new-role", &entry], None)
                .await?;
            let member = required_string(&response, "/result/added/0/member_id")?;
            let status = reviewer.provider_event("first-local-turn-busy").await?;
            session = required_string(&status, "/conversation_id")?;
            let target_id = required_string(&target, "/target_id")?;
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            assert_eq!(
                crate::scenarios::agy::seated_member(&mut reviewer, &team, &target_id, "reviewer").await?,
                member
            );
            member
        } else {
            seat_at(&world, &mut lead, &mut reviewer, &team, "reviewer").await?
        };
        if !is_task {
            settle_formation_notices(&world, &mut lead, &team, &session).await?;
        }
        let summary = "Read the original Task through its provider hook.";
        let recipient = format!("id={member}");
        let command = "agy-custom-work-id";
        let args = [
            "task",
            "create",
            recipient.as_str(),
            "--summary",
            summary,
            "--command-id",
            command,
        ];
        if is_task {
            let mut invalid = args;
            invalid[6] = "custom\nextra-input";
            lead.expect_failure(&invalid, "invalid_arguments").await?;
            if !first_turn {
                reviewer.provider_event("turn-busy").await?;
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
        let created = lead.invoke(&args, None).await?;
        let task = required_string(&created, "/result/task_id")?;
        assert_eq!(task, format!("task:{command}"));
        let companion_body = "Receive this Message after the same busy turn.";
        let companion = if matches!(case, AgyWorkCase::Task) {
            Some(lead.sends_to(&recipient, companion_body).await?)
        } else {
            None
        };
        if is_task {
            assert_eq!(created["result"]["delivery"]["status"], "deferred", "{created}");
            crate::scenarios::agy::assert_no_send(&world)?;
            let busy_until = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
            while tokio::time::Instant::now() < busy_until {
                let row = team::task_delivery_status(&mut lead, &team, &task).await?;
                assert!(row["delivery_deferral"]["non_submission"].is_null(), "{row}");
                assert!(row["delivery_recovery"].as_array().is_some_and(|items|
                    items.iter().all(|item| item["reason_code"] == "observation_unavailable")), "{row}");
                if let Some(id) = &companion {
                    let row = list::sent_message(&mut lead, &team, id).await?;
                    assert_eq!(row["delivery_stage"], "waiting", "{row}");
                    assert!(row["reason"].is_null(), "{row}");
                }
                crate::scenarios::agy::assert_no_send(&world)?;
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }
        team::check_teams(async {
            match case {
                AgyWorkCase::Task | AgyWorkCase::FirstTurnTask => {
                    let idle_at = tokio::time::Instant::now();
                    reviewer.provider_event("turn-idle").await?;
                    let mut task_body_elapsed = None;
                    let mut pending_message = companion.as_deref();
                    while task_body_elapsed.is_none() || pending_message.is_some() {
                        let is_next = |input: &str| {
                            (task_body_elapsed.is_none() && fixture::notice::is_task_notice(input))
                                || pending_message.is_some_and(|id| {
                                    fixture::notice::names_item(input, team::NoticeKind::Message, id)
                                })
                        };
                        reviewer
                            .await_input(|| reviewer.has_matching_input(is_next), "next Task or Message notice")
                            .await?;
                        let notice = reviewer.inputs()?.into_iter().find(|input| is_next(input))
                            .ok_or("missing next notice")?;
                        let response = fixture::invoke_notice_hook(&world, &session, &notice, true).await?;
                        if fixture::notice::is_task_notice(&notice) {
                            assert_eq!(response["response"]["injectSteps"][2]["systemMessage"]["systemMessage"],
                                format!("Azami delivery identity: {}", serde_json::json!({"kind":"Task","id":task})));
                            reviewer.await_input(
                                || crate::providers::has_task_input(&reviewer, &task, summary),
                                summary,
                            ).await?;
                            task_body_elapsed = Some(idle_at.elapsed());
                        } else {
                            reviewer.await_input(|| has_message_input(&reviewer, companion_body), companion_body).await?;
                            pending_message = None;
                        }
                        if task_body_elapsed.is_none() || pending_message.is_some() {
                            reviewer.provider_event("turn-idle").await?;
                        }
                    }
                    let body_elapsed = task_body_elapsed.ok_or("missing Task body")?;
                    team::wait_for_task_receipt(
                        &mut lead,
                        &team,
                        &task,
                        &mut (tokio::time::Instant::now() + team::DEFAULT_INPUT_TIMEOUT),
                        team::TaskReceipt::STARTED,
                    )
                    .await?;
                    if let Some(id) = &companion {
                        crate::scenarios::agy::confirm_started(&mut lead, &team, &member, id).await?;
                        assert!(has_message_input(&reviewer, companion_body)?);
                        assert!(crate::providers::has_task_input(&reviewer, &task, summary)?);
                    }
                    println!(
                        "agy {} Task idle to body: {:.3} s, to observed started: {:.3} s",
                        if first_turn { "first" } else { "later" },
                        body_elapsed.as_secs_f64(),
                        idle_at.elapsed().as_secs_f64()
                    );
                }
                AgyWorkCase::Report | AgyWorkCase::LargeReport | AgyWorkCase::LargeReportRestart => {
                    team::await_task_delivery(&mut lead, &reviewer, &team, &task, summary).await?;
                    let command = "agy-hook-original-report";
                    let marker = "Read the original Report through its provider hook.";
                    let restart = matches!(case, AgyWorkCase::LargeReportRestart);
                    let oversized = restart || matches!(case, AgyWorkCase::LargeReport);
                    // The JSON-encoded size exceeds the hook limit while the
                    // Report itself stays within the Ledger's body limit.
                    let body = if oversized {
                        format!("{marker}\n{}End of Report.", "\n".repeat(65_400))
                    } else {
                        marker.into()
                    };
                    if !oversized {
                        lead.provider_event("turn-busy").await?;
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    }
                    reviewer
                        .invoke(
                            &["task", "write", &task, "-k", "progress", "-c", command],
                            Some(&body),
                        )
                        .await?;
                    let idle_at = if !oversized {
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                        assert!(!report_started(&world, command)?);
                        assert!(!lead.has_input_line(marker)?);
                        assert!(!lead.inputs()?.iter().any(|line| line.starts_with("Azami Report (delivery ")));
                        let at = tokio::time::Instant::now();
                        lead.provider_event("turn-idle").await?;
                        Some(at)
                    } else {
                        None
                    };
                    let notice = agy_work_notice(&lead, "Azami Report (delivery ", ").").await?;
                    let response =
                        fixture::invoke_notice_hook(&world, &session, &notice, !restart).await?;
                    if oversized {
                        let guidance = response["response"]["injectSteps"][1]["userMessage"]
                            .as_str().ok_or("missing reference-only Report guidance")?;
                        let expected = serde_json::json!({"kind":"Report","id":task,"args":["task","read","--",task]}).to_string();
                        assert!(guidance.lines().any(|line| line == expected));
                        assert!(!guidance.contains(marker));
                        assert!(!lead.has_input_line(marker)?);
                        if restart {
                            assert!(!report_started(&world, command)?);
                            agy_task_restart::replace_delivery_worker(&mut world, launcher.is_some()).await?;
                            let history = world.root().join("home/.gemini/antigravity-cli/brain")
                                .join(&session).join(".system_generated/logs/transcript.jsonl");
                            std::fs::create_dir_all(history.parent().ok_or("missing transcript directory")?)?;
                            let recorded = agy_restart::history(&notice, &response, &expected)?;
                            std::fs::write(&history, &recorded)?;
                            let recovered = fixture::invoke_later_notice_hook(&world, &session, &notice, false).await?;
                            assert!(recovered["response"].is_null());
                            await_report_start(&world, command).await?;
                            assert_eq!(std::fs::read_to_string(&history)?, recorded);
                            let sends = std::fs::read_to_string(world.root().join(fixture::STARTUP_ATTEMPTS))?;
                            assert_eq!(sends.lines().filter_map(|line| serde_json::from_str::<String>(line).ok())
                                .filter(|input| input == &notice).count(), 1);
                        }
                        let read = lead.invoke(&["task", "read", "--", &task], None).await?;
                        assert!(read["result"]["reports"].as_array().is_some_and(|reports| {
                            reports
                                .iter()
                                .any(|report| report["body"].as_str() == Some(body.as_str()))
                        }));
                    } else {
                        assert_eq!(response["response"]["injectSteps"][2]["systemMessage"]["systemMessage"],
                            format!("Azami delivery identity: {}", serde_json::json!({"kind":"Report","id":task})));
                        assert_eq!(
                            response["response"]["injectSteps"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|step| step["userMessage"].as_str())
                                .filter(|text| text.lines().any(|line| line == marker))
                                .count(),
                            1,
                            "the original notice did not return its Report body"
                        );
                        lead.await_input(|| lead.check_input_count(marker), marker)
                            .await?;
                    }
                    let body_elapsed = idle_at.map(|at| (at, at.elapsed()));
                    await_report_start(&world, command).await?;
                    if let Some((idle_at, body_elapsed)) = body_elapsed {
                        println!(
                            "agy Report idle to body: {:.3} s, to started: {:.3} s",
                            body_elapsed.as_secs_f64(),
                            idle_at.elapsed().as_secs_f64()
                        );
                    }
                    if oversized {
                        lead.provider_event("turn-idle").await?;
                        let next = reviewer
                            .sends_to("id=lead", "Message after the reference-only turn.")
                            .await?;
                        lead.await_input(
                            || lead.has_delivery_notice(team::NoticeKind::Message, &next),
                            "notice following the large Report",
                        )
                        .await?;
                    }
                }
            }
            Ok(())
        })
        .await?;
        lead.stop().await?;
        reviewer.stop().await
    }
    .await;
    finish_agy_hook_world(world, launcher.is_some(), outcome).await
}

async fn await_report_start(world: &World, command: &str) -> Result<()> {
    let mut sampling = tokio::time::interval(std::time::Duration::from_millis(25));
    tokio::time::timeout(crate::team::DEFAULT_INPUT_TIMEOUT, async {
        loop {
            sampling.tick().await;
            if report_started(world, command)? {
                return Ok(());
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("The original Report has no start Receipt"))?
}

fn report_started(world: &World, command: &str) -> io::Result<bool> {
    let delivery = format!("delivery:report:{command}");
    let log = world.root().join("server.log");
    Ok(std::fs::read_to_string(log)?.lines().any(|line| {
        serde_json::from_str::<Value>(line).is_ok_and(|row| {
            row["fields"]["event"] == "direct_delivery_started"
                && row["fields"]["delivery_id"] == delivery
        })
    }))
}

async fn agy_work_notice(member: &Member, prefix: &str, suffix: &str) -> Result<String> {
    let matches = |input: &str| {
        input
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
            .is_some_and(|reference| {
                reference.len() == 8 && reference.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    };
    member
        .await_input(|| member.has_matching_input(matches), prefix)
        .await?;
    member
        .inputs()?
        .into_iter()
        .find(|input| matches(input))
        .ok_or_else(|| io::Error::other("missing original work notice").into())
}

fn message_delivery_notice(delivery: &str) -> String {
    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(delivery.as_bytes());
    let reference = u32::from_be_bytes(digest[..4].try_into().expect("four reference bytes"));
    format!("Azami Message (delivery {reference:08x}).")
}

async fn settle_formation_notices(
    world: &World,
    coordinator: &mut Member,
    team: &str,
    session: &str,
) -> Result<()> {
    let inbox = coordinator
        .invoke(&["message", "read", "--history", "--team", team], None)
        .await?;
    for message in rows(&inbox, "/result/messages")?.iter().rev() {
        let id = required_string(message, "/message_id")?;
        if !id.starts_with("message:formation-notice:") {
            continue;
        }
        let notice = message_delivery_notice(&format!("delivery:{id}"));
        coordinator
            .await_input(
                || coordinator.has_matching_input(|input| input == notice),
                "Formation notice",
            )
            .await?;
        crate::providers::agy::invoke_notice_hook(world, session, &notice, true).await?;
        let body = required_string(message, "/body")?;
        await_message_input(coordinator, &body).await?;
        coordinator.provider_event("turn-idle").await?;
    }
    Ok(())
}

async fn basic(action: &str, world: &mut World) -> Result<()> {
    let team = providers::available(world.agents())?;
    let [sender, recipient] = team.as_slice() else {
        return Err(io::Error::other("Runner did not assign the Message seats").into());
    };
    let mut lead = sender.start(world, "lead").await?;
    let mut reviewer = recipient.start(world, "reviewer").await?;
    let mut author = recipient.start(world, "author").await?;
    let seats = seat_team(world, &mut lead, &mut reviewer, &mut author).await?;
    let source = write::Seat {
        team: &seats.team,
        member: &seats.lead_id,
    };
    let id = write::received_once(
        &mut lead,
        &mut reviewer,
        &mut [&mut author],
        &source,
        &seats.reviewer_id,
        write::Destination::Member(&seats.reviewer_id),
        "Review the next delivery.",
    )
    .await?;
    if action == "message/list" {
        list::delivered_batch(&mut lead, &seats.team, &[&id]).await?;
    }
    check_team(
        &source,
        &mut lead,
        (&seats.reviewer_id, &mut reviewer),
        (&seats.author_id, &mut author),
        TeamCheck::new(&seats.team),
    )
    .await?;
    if action == "message/write"
        && let Some(approval) = recipient.arm_tool_approval(&mut reviewer).await?
    {
        write::leaves_tool_approval_unanswered(world, &mut lead, &mut reviewer, &seats, approval)
            .await?;
    }
    Ok(())
}

async fn start_author_with_held_receipts(provider: &Provider, world: &World) -> Result<Member> {
    provider
        .start_with_held_receipts(world, "author", "Held receipt:")
        .await
}

struct Seating {
    team: String,
    lead_id: String,
    reviewer_id: String,
    author_id: String,
}

async fn seat_team(
    world: &World,
    lead: &mut Member,
    reviewer: &mut Member,
    author: &mut Member,
) -> Result<Seating> {
    let team = starts_team(lead, "first-team").await?;
    let lead_id = current_seat(lead, &team).await?;
    let reviewer_id = seat_at(world, lead, reviewer, &team, "reviewer").await?;
    let author_id = seat_at(world, lead, author, &team, "author").await?;
    Ok(Seating {
        team,
        lead_id,
        reviewer_id,
        author_id,
    })
}

async fn check_team(
    source: &write::Seat<'_>,
    lead: &mut Member,
    (reviewer_id, reviewer): (&str, &mut Member),
    (author_id, author): (&str, &mut Member),
    check: TeamCheck<'_, Member>,
) -> Result<()> {
    assert_team_alive(
        check,
        [
            Seat::new(source.member, "lead", lead),
            Seat::new(reviewer_id, "reviewer", reviewer),
            Seat::new(author_id, "author", author),
        ],
    )
    .await
}

async fn current_seat(member: &mut Member, team: &str) -> Result<String> {
    let response = member
        .invoke(&["member", "show", "--team", team], None)
        .await?;
    let contexts = rows(&response, "/result/contexts")?;
    match contexts {
        [context] if context["actor"]["team_id"] == team => {
            required_string(context, "/actor/member_id")
        }
        _ => Err(io::Error::other(format!("Expected one seat in {team}: {response}")).into()),
    }
}

fn required_string(value: &Value, pointer: &str) -> Result<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other(format!("Missing value at {pointer}: {value}")).into())
}

/// A daemon replacement during attach may see a notice but never receives its body.
pub async fn agy_notice_daemon_replaced(
    binary: &std::path::Path,
    peer: &std::path::Path,
    coordinator: &Provider,
) -> Result<()> {
    use crate::{providers::agy as fixture, team::NoticeKind};

    let mut world = World::start(binary, peer).await?;
    let outcome = crate::team::check_teams(async {
        let worker_log = world.root().join("daemon-race-worker.log");
        world.start_worker_recording(&worker_log).await?;
        world.stop_shared_agent_server().await?;
        let mut lead = coordinator.start(&world, "agy-daemon-race-lead").await?;
        let session = uuid::Uuid::new_v4().to_string();
        let mut receiver = fixture::start_daemon_owner(&world, &session).await?;
        let team = starts_team(&mut lead, "agy-daemon-race").await?;
        let member = seat_at(&world, &mut lead, &mut receiver, &team, "reviewer").await?;
        let recipient = format!("id={member}");
        let history = world
            .root()
            .join("home/.gemini/antigravity-cli/brain")
            .join(&session)
            .join(".system_generated/logs/transcript.jsonl");
        std::fs::create_dir_all(history.parent().ok_or("missing history directory")?)?;
        std::fs::write(&history, b"")?;
        let mut foreign = fixture::replace_next_notice_daemon(&world).await?;
        let uncertain_body = "The isolated daemon replacement marker.";
        let message = lead.sends_to(&recipient, uncertain_body).await?;
        let recorded = tokio::time::timeout_at(world.deadline.at(), async {
            let trace = world.root().join(fixture::FOREIGN_NOTICE);
            loop {
                if let Ok(trace) = std::fs::read_to_string(&trace)
                    && let Ok(receipt) = serde_json::from_str::<Value>(&trace)
                {
                    break receipt;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await?;
        let notice = recorded["notice"]
            .as_str()
            .ok_or("missing foreign notice")?;
        assert!(fixture::notice::names_item(
            notice,
            NoticeKind::Message,
            &message
        ));
        assert!(!notice.contains(uncertain_body));
        assert_eq!(
            recorded["hook"]["daemon_pid"].as_u64(),
            foreign.id().map(u64::from)
        );
        assert!(recorded["hook"]["response"].is_null());
        assert!(!receiver.has_delivery_notice(NoticeKind::Message, &message)?);
        list::unknown(&mut lead, &team, &message, world.deadline.at()).await?;
        lead.await_input(|| lead.check_input_count(uncertain_body), uncertain_body)
            .await?;

        // The correct conversation has readable history but never saw the notice.
        std::fs::write(
            &history,
            b"{\"type\":\"USER_INPUT\",\"content\":\"A normal local turn.\"}\n",
        )?;
        receiver.provider_event("turn-busy").await?;
        let next_body = "The next notice must reach the verified daemon.";
        let next = lead.sends_to(&recipient, next_body).await?;
        let delivery = format!("delivery:{next}");
        tokio::time::timeout_at(world.deadline.at(), async {
            loop {
                if std::fs::read_to_string(&worker_log).is_ok_and(|log| {
                    log.lines()
                        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                        .any(|row| {
                            row["delivery_id"] == delivery
                                && row["event"] == "direct_delivery_attempt"
                                && row["outcome"] == "not_handed_off"
                        })
                }) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await?;
        assert!(!receiver.has_delivery_notice(NoticeKind::Message, &next)?);
        receiver.provider_event("turn-idle").await?;
        receiver
            .await_input(
                || receiver.has_delivery_notice(NoticeKind::Message, &next),
                "next Message notice",
            )
            .await?;
        let next_notice = receiver
            .inputs()?
            .into_iter()
            .find(|input| fixture::notice::names_item(input, NoticeKind::Message, &next))
            .ok_or("missing next notice")?;
        let late_hook = fixture::invoke_notice_hook(&world, &session, notice, false).await?;
        assert!(late_hook["response"].is_null());
        let hook = fixture::invoke_notice_hook(&world, &session, &next_notice, true).await?;
        assert!(
            hook["response"]["injectSteps"]
                .as_array()
                .is_some_and(|steps| steps.iter().any(|step| {
                    step["userMessage"]
                        .as_str()
                        .is_some_and(|body| body.lines().any(|line| line == next_body))
                }))
        );
        list::started(&mut lead, &team, &[&next]).await?;
        assert!(lead.check_input_count(uncertain_body)?);
        assert!(!has_message_input(&receiver, uncertain_body)?);
        assert!(has_message_input(&receiver, next_body)?);
        assert_eq!(
            list::sent_message(&mut lead, &team, &message).await?["delivery_stage"],
            "unknown"
        );
        assert_eq!(
            receiver
                .inputs()?
                .iter()
                .filter(|input| fixture::notice::names_item(input, NoticeKind::Message, &next))
                .count(),
            1
        );
        foreign.kill().await?;
        receiver.stop().await?;
        lead.stop().await
    })
    .await;
    outcome.and(world.finish().await)
}

async fn seat_at(
    world: &World,
    lead: &mut Member,
    member: &mut Member,
    team: &str,
    role: &str,
) -> Result<String> {
    assign_role(world, lead, member, team, role, &["--new-role"]).await
}

async fn assign_role(
    world: &World,
    lead: &mut Member,
    member: &mut Member,
    team: &str,
    role: &str,
    options: &[&str],
) -> Result<String> {
    let target = ready_seating_target(world, member).await?;
    let role_at_target = format!("{role}@{target}");
    let mut args = vec!["member", "add", "--team", team];
    args.extend_from_slice(options);
    args.push(&role_at_target);
    let response = lead.invoke(&args, None).await?;
    required_string(&response, "/result/added/0/member_id")
}

#[cfg(test)]
mod tests {
    use super::message_payload;

    #[test]
    fn matches_the_whole_framed_payload() {
        let body = "Read these notes.\nThey have two lines.";
        let input = format!(
            "azami message write member id='lead'\n\n{body}\n\n[azami-delivery:v3 3a827fab]"
        );
        assert_eq!(message_payload(&input), Some((body, "3a827fab")));
        assert_ne!(
            message_payload(&input).map(|(actual, _)| actual),
            Some("Read these notes.")
        );
        let notice = format!(
            "The delivery could not be confirmed.\n\n{body}\n\n[azami-delivery:v3 db9a39c5]"
        );
        assert_ne!(
            message_payload(&notice).map(|(actual, _)| actual),
            Some(body)
        );
        assert_eq!(message_payload(body), None);
    }

    #[test]
    fn counts_repeated_payloads_even_when_the_delivery_reference_changes() {
        let body = "Read these notes.";
        let original = format!("{body}\n\n[azami-delivery:v3 3a827fab]");
        let resend =
            format!("[再送 / Resent delivery probe]\n\n{body}\n\n[azami-delivery:v3 db9a39c5]");
        let inputs = [&original, &resend];
        assert_eq!(
            inputs
                .into_iter()
                .filter(|input| {
                    message_payload(input).is_some_and(|(actual, _)| actual == body)
                })
                .count(),
            2
        );
    }
}
