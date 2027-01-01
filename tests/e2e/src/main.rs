use std::{env, process::ExitCode};

const SCENARIOS: &[&str] = &[
    "team/create",
    "task/cancel",
    "task/close",
    "task/create",
    "task/list",
    "task/read",
    "task/wait",
    "task/write",
    "task/write-while-closed",
    "member/add",
    "member/add-ordinary-agy",
    "member/add-resumed-agy",
    "member/add-embedded-agy",
    "member/agy-hook-ancestry",
    "member/delete",
    "member/move",
    "member/show",
    "member/resume-elsewhere",
    "member/replace-agent",
    "member/reject-nested-agent",
    "member/resume-before-closing",
    "member/resume-while-worker-stopped",
    "member/resume-before-worker-restart",
    "member/resume-beside-shell",
    "member/reject-other-conversation",
    "pane/list",
    "message/list",
    "message/read",
    "message/write",
    "message/write-agy-hook-loss",
    "message/write-agy-notifies-sender",
    "message/write-agy-hook-absent-review",
    "message/write-agy-hook",
    "message/write-agy-busy-notice",
    "message/write-agy-daemon-replaced",
    "message/write-agy-hook-restart",
    "message/write-agy-hook-no-trace",
    "message/write-agy-hook-no-transcript",
    "message/write-agy-hook-replaced-transcript",
    "message/write-agy-hook-resumed-elsewhere",
    "task/create-agy-hook",
    "task/create-agy-busy",
    "task/create-agy-busy-hook-loss",
    "task/create-agy-quota",
    "task/create-agy-server-restart",
    "task/create-agy-reconnect",
    "task/create-agy-worker-stopped",
    "task/create-agy-worker-replaced",
    "task/create-agy-hook-absent",
    "task/create-agy-slow-sender",
    "task/create-agy-missed-idle",
    "task/create-agy-active-turn",
    "task/create-agy-approval-shown",
    "task/create-agy-new-turn",
    "task/create-agy-window-resumed",
    "task/create-agy-seat-moved",
    "task/create-agy-hook-restart",
    "task/create-agy-hook-reconnect",
    "task/create-agy-reference-restart",
    "task/write-agy-hook",
    "task/write-agy-reference",
    "task/write-agy-reference-restart",
    "message/write-steer-receipt",
    "message/write-reconnect-before-commit",
    "message/write-reconnect-after-commit",
    "task/create-conversation-changed",
    "server/restart-receipt",
    "worker/restart-late-start-receipt",
    "worker/reconnect-admission",
    "team/close",
    "worker/start",
    "worker/restart",
    "server/restart",
    "server/restore",
];

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let binary = args.next();
    let selection = args.next();
    if selection.as_deref().is_some_and(|value| value == "--list") {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        azami_e2e::providers::list();
        for scenario in SCENARIOS {
            print!("{scenario}");
            #[cfg(windows)]
            if *scenario != "team/create" {
                print!("\t@skip=Windows needs a verified seat before this scene is connected");
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            if matches!(
                *scenario,
                "team/create"
                    | "task/create"
                    | "message/write"
                    | "task/create-conversation-changed"
                    | "worker/restart"
                    | "server/restart"
                    | "member/reject-nested-agent"
                    | "member/resume-elsewhere"
                    | "member/resume-before-closing"
                    | "member/resume-while-worker-stopped"
                    | "member/resume-before-worker-restart"
                    | "member/resume-beside-shell"
                    | "member/reject-other-conversation"
            ) {
                print!("\t@fixture");
            }
            if matches!(
                *scenario,
                "member/add-ordinary-agy"
                    | "member/add-resumed-agy"
                    | "member/add-embedded-agy"
                    | "member/agy-hook-ancestry"
                    | "message/write-agy-hook-loss"
                    | "message/write-agy-notifies-sender"
                    | "message/write-agy-hook-absent-review"
                    | "message/write-agy-hook"
                    | "message/write-agy-busy-notice"
                    | "message/write-agy-daemon-replaced"
                    | "message/write-agy-hook-restart"
                    | "message/write-agy-hook-no-trace"
                    | "message/write-agy-hook-no-transcript"
                    | "message/write-agy-hook-replaced-transcript"
                    | "message/write-agy-hook-resumed-elsewhere"
                    | "task/create-agy-hook"
                    | "task/create-agy-busy"
                    | "task/create-agy-busy-hook-loss"
                    | "task/create-agy-quota"
                    | "task/create-agy-server-restart"
                    | "task/create-agy-reconnect"
                    | "task/create-agy-worker-stopped"
                    | "task/create-agy-worker-replaced"
                    | "task/create-agy-hook-absent"
                    | "task/create-agy-slow-sender"
                    | "task/create-agy-missed-idle"
                    | "task/create-agy-active-turn"
                    | "task/create-agy-approval-shown"
                    | "task/create-agy-new-turn"
                    | "task/create-agy-window-resumed"
                    | "task/create-agy-seat-moved"
                    | "task/create-agy-hook-restart"
                    | "task/create-agy-hook-reconnect"
                    | "task/create-agy-reference-restart"
                    | "task/write-agy-hook"
                    | "task/write-agy-reference"
                    | "task/write-agy-reference-restart"
            ) {
                print!("\t@fixture\t@fixture-recipient\t@substitute");
            }
            if scenario.starts_with("task/")
                && !matches!(
                    *scenario,
                    "task/create-conversation-changed"
                        | "task/create-agy-hook"
                        | "task/create-agy-busy"
                        | "task/create-agy-busy-hook-loss"
                        | "task/create-agy-quota"
                        | "task/create-agy-server-restart"
                        | "task/create-agy-reconnect"
                        | "task/create-agy-worker-stopped"
                        | "task/create-agy-worker-replaced"
                        | "task/create-agy-hook-absent"
                        | "task/create-agy-slow-sender"
                        | "task/create-agy-missed-idle"
                        | "task/create-agy-active-turn"
                        | "task/create-agy-approval-shown"
                        | "task/create-agy-new-turn"
                        | "task/create-agy-window-resumed"
                        | "task/create-agy-seat-moved"
                        | "task/write-agy-hook"
                        | "task/write-agy-reference"
                        | "task/write-agy-reference-restart"
                )
            {
                print!("\t@members");
            }
            if matches!(
                *scenario,
                "member/move"
                    | "member/show"
                    | "member/resume-elsewhere"
                    | "member/replace-agent"
                    | "member/reject-nested-agent"
                    | "member/resume-before-closing"
                    | "member/resume-while-worker-stopped"
                    | "member/resume-before-worker-restart"
                    | "member/resume-beside-shell"
                    | "member/reject-other-conversation"
                    | "worker/start"
                    | "worker/restart-late-start-receipt"
                    | "worker/reconnect-admission"
                    | "message/write-steer-receipt"
            ) {
                print!("\t@substitute");
            }
            if *scenario == "task/write-while-closed" {
                print!("\t@real");
            }
            if matches!(
                *scenario,
                "member/move"
                    | "member/add-ordinary-agy"
                    | "member/add-resumed-agy"
                    | "member/add-embedded-agy"
                    | "member/agy-hook-ancestry"
                    | "message/write-agy-hook-loss"
                    | "message/write-agy-notifies-sender"
                    | "message/write-agy-hook-absent-review"
                    | "message/write-agy-hook"
                    | "message/write-agy-busy-notice"
                    | "message/write-agy-daemon-replaced"
                    | "message/write-agy-hook-restart"
                    | "message/write-agy-hook-no-trace"
                    | "message/write-agy-hook-no-transcript"
                    | "message/write-agy-hook-replaced-transcript"
                    | "message/write-agy-hook-resumed-elsewhere"
                    | "task/create-agy-hook"
                    | "task/create-agy-busy"
                    | "task/create-agy-busy-hook-loss"
                    | "task/create-agy-quota"
                    | "task/create-agy-server-restart"
                    | "task/create-agy-reconnect"
                    | "task/create-agy-worker-stopped"
                    | "task/create-agy-worker-replaced"
                    | "task/create-agy-hook-absent"
                    | "task/create-agy-slow-sender"
                    | "task/create-agy-missed-idle"
                    | "task/create-agy-active-turn"
                    | "task/create-agy-approval-shown"
                    | "task/create-agy-new-turn"
                    | "task/create-agy-window-resumed"
                    | "task/create-agy-seat-moved"
                    | "task/create-agy-hook-restart"
                    | "task/create-agy-hook-reconnect"
                    | "task/create-agy-reference-restart"
                    | "task/write-agy-hook"
                    | "task/write-agy-reference"
                    | "task/write-agy-reference-restart"
            ) {
                print!("\t@distinct");
            }
            if matches!(*scenario, "message/list" | "message/write") {
                print!("\t@controlled-events");
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            for event in match *scenario {
                "message/write" => azami_e2e::scenarios::message::write::EVENTS.as_slice(),
                "message/list" => azami_e2e::scenarios::message::list::EVENTS.as_slice(),
                "server/restart" => azami_e2e::scenarios::server::restart::events(),
                _ => &[],
            } {
                print!("\t{event}");
            }
            println!();
        }
        return ExitCode::SUCCESS;
    }
    let selection = selection
        .as_deref()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or(SCENARIOS[0]);
    if !SCENARIOS.contains(&selection) || args.next().is_some() {
        eprintln!("Unknown ordinary-terminal scenario.");
        return ExitCode::FAILURE;
    }
    run(binary.as_deref().map(std::path::Path::new), selection)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run(binary: Option<&std::path::Path>, selection: &str) -> ExitCode {
    use azami_e2e::{
        providers,
        scenarios::{departures, message, pane, server, task, team::create::exercises, worker},
        world::{AgentMode, World},
    };
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> { error.into() })
        .and_then(|runtime| {
            runtime.block_on(async {
                let runner = env::current_exe()?;
                let default_binary = runner.with_file_name("azami");
                let binary = binary.unwrap_or(&default_binary);
                let peer = runner.with_file_name("azami-e2e-peer");
                let mode = AgentMode::selected()?;
                let available = providers::available(mode)?;
                if selection == "member/agy-hook-ancestry" {
                    use azami_e2e::scenarios::agy;
                    agy::preserve_seats_across_daemon_hook(binary, &peer, agy::coordinator(&available)?).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if selection == "message/write-agy-busy-notice" {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_busy_notice::run(binary, &peer, coordinator).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if selection == "message/write-agy-daemon-replaced" {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_notice_daemon_replaced(binary, &peer, coordinator).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if matches!(selection, "message/write-agy-hook" | "message/write-agy-hook-loss" | "message/write-agy-notifies-sender" | "message/write-agy-hook-absent-review") {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    let case = match selection {
                        "message/write-agy-hook-loss" => message::AgyHookCase::Dropped,
                        "message/write-agy-notifies-sender" => message::AgyHookCase::NotifyAgySender,
                        "message/write-agy-hook-absent-review" => message::AgyHookCase::Missing,
                        _ => message::AgyHookCase::Recorded,
                    };
                    message::agy_hook_response(binary, &peer, coordinator, case).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if matches!(selection, "message/write-agy-hook-no-trace" | "message/write-agy-hook-no-transcript" | "message/write-agy-hook-replaced-transcript" | "message/write-agy-hook-resumed-elsewhere") {
                    use message::agy_missing_trace::History;
                    let history = match selection {
                        "message/write-agy-hook-no-transcript" => History::Missing,
                        "message/write-agy-hook-replaced-transcript" => History::Replaced,
                        "message/write-agy-hook-resumed-elsewhere" => History::ResumedElsewhere,
                        _ => History::Unchanged,
                    };
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_missing_trace::run(binary, &peer, coordinator, history).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if selection == "message/write-agy-hook-restart" {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_restart::run(binary, &peer, coordinator).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if let Some(case) = match selection {
                    "task/create-agy-missed-idle" => Some(message::agy_missed_idle::Case::Lost),
                    "task/create-agy-active-turn" => Some(message::agy_missed_idle::Case::ActiveTurn),
                    "task/create-agy-approval-shown" => Some(message::agy_missed_idle::Case::Approval),
                    "task/create-agy-new-turn" => Some(message::agy_missed_idle::Case::NewTurn),
                    _ => None,
                } {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_missed_idle::run(binary, &peer, coordinator, case).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if let Some(case) = match selection {
                    "task/create-agy-hook-absent" => Some(message::agy_task_unclaimed::Case::HookAbsent),
                    "task/create-agy-slow-sender" => Some(message::agy_task_unclaimed::Case::SlowSender),
                    "task/create-agy-window-resumed" => Some(message::agy_task_unclaimed::Case::WindowResumed),
                    "task/create-agy-seat-moved" => Some(message::agy_task_unclaimed::Case::SeatMoved),
                    _ => None,
                } {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_task_unclaimed::run(binary, &peer, coordinator, case).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if let Some(interruption) = match selection {
                    "task/create-agy-server-restart" => Some(message::agy_task_interrupted::Interruption::Server),
                    "task/create-agy-reconnect" => Some(message::agy_task_interrupted::Interruption::Subscription),
                    "task/create-agy-worker-stopped" => Some(message::agy_task_interrupted::Interruption::WorkerStop),
                    "task/create-agy-worker-replaced" => Some(message::agy_task_interrupted::Interruption::Worker),
                    _ => None,
                } {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_task_interrupted::run(binary, &peer, coordinator, interruption).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if matches!(selection, "task/create-agy-busy" | "task/create-agy-busy-hook-loss") {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_task_busy::run(
                        binary,
                        &peer,
                        coordinator,
                        selection == "task/create-agy-busy-hook-loss",
                    )
                    .await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if selection == "task/create-agy-quota" {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_task_quota::run(binary, &peer, coordinator).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if matches!(selection, "task/create-agy-hook-restart" | "task/create-agy-reference-restart" | "task/create-agy-hook-reconnect") {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&available)?;
                    message::agy_task_restart::run(
                        binary, &peer, coordinator, selection == "task/create-agy-reference-restart", selection == "task/create-agy-hook-reconnect",
                    ).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if matches!(selection, "task/create-agy-hook" | "task/write-agy-hook" | "task/write-agy-reference" | "task/write-agy-reference-restart") {
                    let peer_provider = azami_e2e::scenarios::agy::coordinator(&available)?;
                    if selection == "task/create-agy-hook" {
                        message::agy_work_response(binary, &peer, peer_provider, message::AgyWorkCase::FirstTurnTask).await?;
                    }
                    let case = match selection {
                        "task/create-agy-hook" => message::AgyWorkCase::Task,
                        "task/write-agy-reference" => message::AgyWorkCase::LargeReport,
                        "task/write-agy-reference-restart" => message::AgyWorkCase::LargeReportRestart,
                        _ => message::AgyWorkCase::Report,
                    };
                    message::agy_work_response(binary, &peer, peer_provider, case).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if matches!(selection, "member/add-ordinary-agy" | "member/add-resumed-agy" | "member/add-embedded-agy") {
                    use azami_e2e::scenarios::agy;
                    let coordinator = agy::coordinator(&available)?;
                    let case = match selection {
                        "member/add-embedded-agy" => agy::SeatCase::Embedded,
                        "member/add-resumed-agy" => agy::SeatCase::Resumed,
                        _ => agy::SeatCase::Fresh,
                    };
                    agy::seat_via_cli(binary, &peer, coordinator, case).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if selection == "worker/reconnect-admission" {
                    if mode != AgentMode::Substitute {
                        println!("SKIP {selection}: this scene uses substitute providers");
                        return Ok(ExitCode::from(77));
                    }
                    let Some(launcher) = env::var_os("AZAMI_E2E_MANAGED_LAUNCHER") else {
                        println!("SKIP {selection}: set AZAMI_E2E_MANAGED_LAUNCHER to the matching worker_receipts test executable");
                        return Ok(ExitCode::from(77));
                    };
                    let [sender, recipient] = available.as_slice() else {
                        return Err(std::io::Error::other("Select a sender and a recipient").into());
                    };
                    worker::reconnect::run(binary, &peer, std::path::Path::new(&launcher), sender, recipient).await?;
                    return Ok(ExitCode::SUCCESS);
                }
                if selection == "member/reject-nested-agent"
                    && available.get(1).is_some_and(|member| member.name != "Codex")
                {
                    println!("SKIP {selection}: only a Codex window checks the agents inside it");
                    return Ok(ExitCode::from(77));
                }
                if matches!(
                    selection,
                    "message/write-reconnect-before-commit"
                        | "message/write-reconnect-after-commit"
                        | "task/create-conversation-changed"
                        | "server/restart-receipt"
                        | "worker/restart-late-start-receipt"
                ) {
                    use message::write::reconnect::Boundary;
                    let [sender, recipient] = available.as_slice() else {
                        return Err(std::io::Error::other("Select a sender and a recipient").into());
                    };
                    let worker = selection == "worker/restart-late-start-receipt";
                    let replacement = worker || selection == "server/restart-receipt";
                    let supported = match selection {
                        "worker/restart-late-start-receipt" => {
                            mode == AgentMode::Substitute && recipient.defers_receipts()
                        }
                        "server/restart-receipt" => recipient.defers_receipts(),
                        "task/create-conversation-changed" => {
                            mode == AgentMode::Real || recipient.supports_conversation_reset(mode)
                        }
                        _ => recipient.queue_hold_prompt.is_some(),
                    };
                    if !supported {
                        println!(
                            "SKIP {selection}: the recipient cannot signal the required boundary"
                        );
                        return Ok(ExitCode::from(77));
                    }
                    let previous = if replacement {
                        env::var_os("AZAMI_E2E_PREVIOUS_AZAMI")
                    } else {
                        None
                    };
                    let original = previous.as_deref().map_or(binary, std::path::Path::new);
                    let candidate = previous.as_ref().map(|_| binary);
                    let mut world = if worker {
                        World::start(original, &peer).await?
                    } else {
                        World::start_with_rpc_faults(original, &peer, mode).await?
                    };
                    let outcome = match selection {
                        "message/write-reconnect-before-commit" => {
                            message::write::reconnect::run(
                                &mut world,
                                sender,
                                recipient,
                                Boundary::BeforeWriter,
                            )
                            .await
                        }
                        "message/write-reconnect-after-commit" => {
                            message::write::reconnect::run(
                                &mut world,
                                sender,
                                recipient,
                                Boundary::AfterCommit,
                            )
                            .await
                        }
                        "task/create-conversation-changed" => {
                            task::create::clear_before_input::run(&mut world, sender, recipient)
                                .await
                        }
                        "server/restart-receipt" => {
                            server::restart::pending_receipt(
                                &mut world, sender, recipient, candidate,
                            )
                            .await
                        }
                        _ => {
                            worker::restart::late_start_receipt(
                                &mut world, sender, recipient, candidate,
                            )
                            .await
                        }
                    };
                    let cleanup = world.finish().await;
                    outcome.and(cleanup)?;
                    return Ok(ExitCode::SUCCESS);
                }
                if selection == "task/write-while-closed" {
                    let mut world = match mode {
                        AgentMode::Substitute => World::start(binary, &peer).await?,
                        AgentMode::Real => World::start_real(binary, &peer).await?,
                    };
                    let worker_log = world.root().join("closed-coordinator-worker.log");
                    world.start_worker_recording(&worker_log).await?;
                    let outcome = if env::var_os("AZAMI_E2E_RESUME_WITH_WORKER_STOPPED").is_some() {
                        task::write::resume_with_worker_stopped(
                            &mut world,
                            available[0],
                            available[1],
                        )
                        .await
                    } else {
                        task::write::while_coordinator_closed(
                            &world,
                            available[0],
                            available[1],
                            &worker_log,
                        )
                        .await
                    };
                    if let Ok(stderr) = std::fs::read(&worker_log) {
                        for line in String::from_utf8_lossy(&stderr).lines() {
                            if let Ok(record) = serde_json::from_str::<serde_json::Value>(line)
                                && record["event"] == "build_identity"
                                && record["role"] == "worker"
                            {
                                eprintln!("{line}");
                            }
                        }
                    }
                    let cleanup = world.finish().await;
                    outcome.and(cleanup)?;
                    return Ok(ExitCode::SUCCESS);
                }
                if matches!(
                    selection,
                    "worker/start" | "worker/restart" | "server/restart" | "server/restore"
                ) {
                    if selection == "worker/start" {
                        let mut world = World::start(binary, &peer).await?;
                        let outcome =
                            worker::start::after_window(&mut world, available[0], available[1])
                                .await;
                        let finish = world.finish().await;
                        outcome.and(finish)?;
                    } else if selection == "server/restart" {
                        server::restart::run(binary, &peer, &available).await?;
                    } else if selection == "server/restore" {
                        server::restore::run(binary, &peer, &available).await?;
                    } else {
                        worker::restart::run(binary, &peer, available[0], available[1]).await?;
                    }
                    return Ok(ExitCode::SUCCESS);
                }
                if selection.starts_with("message/") {
                    let mut world = match mode {
                        AgentMode::Substitute => World::start(binary, &peer).await?,
                        AgentMode::Real => World::start_real(binary, &peer).await?,
                    };
                    message::run(selection, &mut world).await?;
                    world.finish().await?;
                    return Ok(ExitCode::SUCCESS);
                }
                let mut failed = false;
                let mut moves = Ok(());
                if selection == "task/create"
                    && let [coordinator, recipient] = available.as_slice()
                {
                    println!("RUN first Task: {} to {}", coordinator.name, recipient.name);
                    let mut world = match mode {
                        AgentMode::Substitute => World::start(binary, &peer).await?,
                        AgentMode::Real => World::start_real(binary, &peer).await?,
                    };
                    let worker_log = world.root().join("first-task-worker.log");
                    world.start_worker_recording(&worker_log).await?;
                    if let Err(error) =
                        task::create::first_task(&world, coordinator, recipient, &worker_log).await
                    {
                        failed = true;
                        eprintln!("FAIL first Task ({}): {error}", recipient.name);
                    }
                    world.finish().await?;
                }
                for (index, provider_a) in available.iter().enumerate() {
                    for provider_b in &available[index + 1..] {
                        println!(
                            "Running ordinary terminals ({mode:?}): {} and {}",
                            provider_a.name, provider_b.name
                        );
                        if selection == "pane/list" {
                            pane::list::run(binary, &peer, provider_a, provider_b).await?;
                            continue;
                        }
                        if selection.starts_with("member/") || selection == "team/close" {
                            let result =
                                departures(selection, binary, &peer, provider_a, provider_b).await;
                            if selection == "member/move" {
                                moves = moves.and(result);
                            } else {
                                result?;
                            }
                            continue;
                        }
                        let mut world = match mode {
                            AgentMode::Substitute => World::start(binary, &peer).await?,
                            AgentMode::Real => World::start_real(binary, &peer).await?,
                        };
                        world.start_worker().await?;
                        if selection == "team/create" {
                            exercises(&world, provider_a, provider_b).await?;
                        } else {
                            let mut a = provider_a.start(&world, "a").await?;
                            let mut b = provider_b.start(&world, "b").await?;
                            task::run(selection, &world, provider_b, &mut a, &mut b).await?;
                            a.stop().await?;
                            b.stop().await?;
                        }
                        world.finish().await?;
                    }
                }
                moves?;
                Ok(if failed {
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                })
            })
        });
    match result {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{selection}: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn run(_: Option<&std::path::Path>, selection: &str) -> ExitCode {
    eprintln!("{selection}: the scenario runner requires Unix controlling terminals.");
    ExitCode::FAILURE
}

#[cfg(windows)]
fn run(binary: Option<&std::path::Path>, selection: &str) -> ExitCode {
    if selection != "team/create" {
        println!("SKIP {selection}: establish Windows seating with team/create first.");
        return ExitCode::from(77);
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("TOOL {error}");
            return ExitCode::FAILURE;
        }
    };
    let result: azami_e2e::Result<ExitCode> = runtime.block_on(async {
        use azami_e2e::{World, providers::SUBSTITUTE, windows_team_create};
        let runner = env::current_exe()?;
        let default_binary = runner.with_file_name("azami.exe");
        let binary = binary.unwrap_or(&default_binary);
        if let Some(status) =
            azami_e2e::platform::windows::world::dispatch_scene(&runner, binary, selection).await?
        {
            return Ok(status);
        }
        let peer = runner.with_file_name("azami-e2e-peer.exe");
        let mut world = World::start(binary, &peer).await?;
        let scene = async {
            world.start_worker().await?;
            windows_team_create::exercises(&world, &SUBSTITUTE, &SUBSTITUTE).await
        }
        .await;
        let finish = world.finish().await;
        scene.and(finish).map(|()| ExitCode::SUCCESS)
    });
    match result {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{selection}: {error}");
            ExitCode::FAILURE
        }
    }
}
