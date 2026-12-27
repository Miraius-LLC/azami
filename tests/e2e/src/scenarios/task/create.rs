use crate::{Member, Result, World, providers::Provider};

use super::{list, seat, string};

pub(in crate::scenarios) async fn issue(
    lead: &mut Member,
    recipient: &str,
    summary: &str,
) -> Result<String> {
    let created = lead
        .invoke(&["task", "create", recipient, "--summary", summary], None)
        .await?;
    Ok(string(&created["result"]["task_id"])?.to_owned())
}

pub async fn run(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    let mut team = seat(world, provider, lead, reviewer).await?;
    let target = team.recipient();
    let summary = "Task create delivery marker";
    let args = [
        "task",
        "create",
        &target,
        "--summary",
        summary,
        "--command-id",
        "task-create-case",
    ];
    let created = lead.invoke(&args, None).await?;
    let id = string(&created["result"]["task_id"])?;
    crate::team::await_task_delivery(lead, reviewer, &team.id, id, summary).await?;
    let replay = lead.invoke(&args, None).await?;
    team.check(lead, reviewer).await?;
    assert_eq!(replay["result"]["task_id"], id, "{replay}");
    let lookup = lead
        .invoke(
            &["task", "create", "--command-id", "task-create-case"],
            None,
        )
        .await?;
    assert_eq!(lookup["result"]["task_id"], id, "{lookup}");
    let listed = list::get(reviewer, false).await?;
    let row = list::entry(&listed, id)?;
    assert_eq!(row["assignee_member_id"], team.reviewer, "{row}");
    // The original payload still appears only once after replaying the write.
    assert!(crate::providers::has_task_input(reviewer, id, summary)?);
    assert!(!crate::providers::has_task_input(lead, id, summary)?);
    Ok(())
}

/// The receiver gets no fixture prompt before the first Task.
pub async fn first_task(
    world: &World,
    coordinator: &Provider,
    recipient: &Provider,
    worker_log: &std::path::Path,
) -> Result<()> {
    use tokio::time::{Duration, Instant, timeout_at};

    use crate::world::{
        departure::{ready_target, target_rows, wait_for_departure},
        formation::{SeatedTeam, starts_team},
    };

    let mut lead = coordinator.start(world, "lead").await?;
    let mut verifier = recipient.start(world, "verifier").await?;
    ready_target(world, &mut lead).await?;
    let verifier_target = ready_target(world, &mut verifier).await?;
    let team = starts_team(&mut lead, "first-task").await?;
    let explicit = std::env::var("AZAMI_E2E_FIRST_TASK_EXPLICIT_TEAM").ok();
    let existing = if explicit.as_deref() == Some("member") {
        let mut previous = recipient.start(world, "previous-reviewer").await?;
        let previous_target = ready_target(world, &mut previous).await?;
        let seated =
            SeatedTeam::add_members(&mut lead, team.clone(), &previous_target, &verifier_target)
                .await?;
        previous.close_terminal().await?;
        wait_for_departure(&mut lead, world.deadline.at(), &previous_target).await?;
        Some(seated)
    } else {
        None
    };
    let before = lead.invoke(&["pane", "list"], None).await?;
    let known = target_rows(&before)?;
    let mut reviewer = if explicit.is_some() {
        recipient
            .start_selected(
                world,
                "reviewer",
                &team,
                existing.as_ref().map(|seated| seated.reviewer_id.as_str()),
            )
            .await?
    } else {
        recipient.start_unprompted(world, "reviewer").await?
    };
    let mut last_inventory = before.clone();
    let deadline = world
        .deadline
        .at()
        .min(Instant::now() + Duration::from_secs(8));
    let target = timeout_at(deadline, async {
        loop {
            last_inventory = lead.invoke(&["pane", "list"], None).await?;
            for row in target_rows(&last_inventory)? {
                if known.iter().all(|old| old["target_id"] != row["target_id"]) {
                    println!("First Task recipient: {row}");
                    return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(
                        string(&row["target_id"])?.to_owned(),
                    );
                }
            }
        }
    })
    .await
    .map_err(|_| {
        std::io::Error::other(format!(
            "unprompted window not in public inventory: {last_inventory}"
        ))
    })??;
    assert!(
        reviewer.inputs()?.is_empty(),
        "the recipient received input before seating"
    );
    let seated = match existing {
        Some(seated) => {
            lead.invoke(
                &[
                    "member",
                    "move",
                    &seated.reviewer_id,
                    &target,
                    "--team",
                    &team,
                ],
                None,
            )
            .await?;
            seated
        }
        None => SeatedTeam::add_members(&mut lead, team, &target, &verifier_target).await?,
    };
    if explicit.as_deref() == Some("member")
        && std::env::var_os("AZAMI_E2E_CODEX_FRESH_MOVE").is_some()
    {
        return crate::scenarios::verify_fresh_codex_move(
            world,
            [lead, reviewer, verifier],
            seated,
        )
        .await;
    }
    if explicit.is_some() && std::env::var_os("AZAMI_E2E_PLACEMENT_PROOF_TRAFFIC").is_some() {
        let recipient = format!("id={}", seated.reviewer_id);
        for index in 0..100 {
            let body = format!("Placement proof delivery {index:03}.");
            lead.sends_to(&recipient, &body).await?;
            reviewer.conversation_shows_once(&body).await?;
        }
        reviewer.invoke(&["task", "list"], None).await?;
        println!("Placement proof traffic: 100 delivered once to {target}");
        reviewer.stop().await?;
        verifier.stop().await?;
        lead.stop().await?;
        return Ok(());
    }
    let without_listener = recipient.first_task_route.is_some()
        && std::env::var_os("AZAMI_E2E_FIRST_TASK_WITHOUT_LISTENER").is_some();
    let parked = without_listener
        .then(|| reviewer.pause_delivery())
        .transpose()?;
    let body = "First Task without a human prompt.";
    let began = Instant::now();
    let task = issue(&mut lead, &format!("id={}", seated.reviewer_id), body).await?;
    println!(
        "First Task advertised after {} ms: {task}",
        began.elapsed().as_millis()
    );
    let delivery = format!(
        "delivery:{}",
        task.strip_prefix("task:").ok_or("invalid first Task ID")?
    );
    if let Some(on_dedicated_route) = recipient.first_task_route {
        let deadline = world
            .deadline
            .at()
            .min(Instant::now() + Duration::from_secs(8));
        let observed = timeout_at(deadline, async {
            loop {
                let log = std::fs::read_to_string(worker_log)?;
                if log
                    .lines()
                    .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                    .any(|event| on_dedicated_route(&event, &delivery))
                {
                    return Ok::<_, std::io::Error>(());
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        if let Some(parked) = parked {
            parked.resume()?;
        }
        observed.map_err(|_| {
            std::io::Error::other(format!(
                "First Task {delivery} was not submitted through the dedicated listener"
            ))
        })??;
        println!("First Task {delivery} submitted through the dedicated listener");
    }
    let received =
        crate::team::await_task_start(&mut lead, &reviewer, &seated.id, &task, body, &delivery)
            .await;
    println!(
        "First Task transcript after {} ms: {received:?}",
        began.elapsed().as_millis()
    );
    if received.is_err() {
        let report = list::get(&mut lead, false).await?;
        let row = list::entry(&report, &task)?;
        println!("First Task sender state: {row}");
    }
    received?;
    println!("First Task {delivery} has its original turn_started receipt");
    let assignments = list::get(&mut reviewer, false).await?;
    let match_row = list::entry(&assignments, &task)?;
    assert_eq!(match_row["summary"], body, "{match_row}");
    assert_eq!(
        match_row["assignee_member_id"], seated.reviewer_id,
        "{match_row}"
    );
    if explicit.is_some() {
        let command_id = format!("start-{}", uuid::Uuid::new_v4().simple());
        let current = lead.invoke(&["pane", "list"], None).await?;
        let mut directory = recipient
            .start_selected(world, "directory", &format!("run:{command_id}"), None)
            .await?;
        lead.await_targets(target_rows(&current)?.len() + 1).await?;
        directory
            .invoke(
                &["team", "create", "directory", "--command-id", &command_id],
                None,
            )
            .await?;
        let mut refusals = Vec::new();
        for command in ["pane", "team", "member"] {
            let caller = if command == "team" {
                &mut directory
            } else {
                &mut reviewer
            };
            match caller.invoke(&[command, "list"], None).await {
                Ok(_) => println!("Selected launch {command} list passed"),
                Err(error) => refusals.push(format!("{command} list: {error}")),
            }
        }
        assert!(refusals.is_empty(), "{}", refusals.join("\n"));
        directory
            .invoke(&["team", "close", &format!("run:{command_id}")], None)
            .await?;
        directory.stop().await?;
        let body = "Result from an explicitly selected Team";
        let report = super::write::report(&mut reviewer, &task, "result", body).await?;
        let history = lead
            .invoke(&["task", "read", &task, "--history"], None)
            .await?;
        assert_eq!(history["result"]["reports"][0]["report_id"], report);
        println!("First Task {task} has its Result {report}");
    }
    let mut windows = [lead, reviewer, verifier];
    seated.check_alive(&mut windows, &[], &[], &[], &[]).await?;
    for window in windows {
        window.stop().await?;
    }
    Ok(())
}
