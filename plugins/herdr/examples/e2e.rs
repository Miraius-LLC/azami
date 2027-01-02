#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/real.rs"]
mod real;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/formation.rs"]
mod formation;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/member/add.rs"]
mod member_add;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/member/delete.rs"]
mod member_delete;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/member/move.rs"]
mod member_move;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/member/show.rs"]
mod member_show;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/pane/list.rs"]
mod pane_list;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/picker/add.rs"]
mod picker_add;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/picker/list.rs"]
mod picker_list;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/message/mod.rs"]
mod message;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/server/restart.rs"]
mod server_restart;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/task/create.rs"]
mod task_create;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/task/mod.rs"]
mod task;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/team/create.rs"]
mod team_create;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/worker/restart.rs"]
mod worker_restart;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/worker/start.rs"]
mod worker_start;

const TEAM_CREATE: &str = "team/create";
const MEMBER_ADD: &str = "member/add";
const MEMBER_DELETE: &str = "member/delete";
const MEMBER_MOVE: &str = "member/move";
const MEMBER_MOVE_ROLE: &str = "member/move-role";
const MEMBER_SHOW: &str = "member/show";
const PANE_LIST: &str = "pane/list";
const MEMBER_RESUME: &str = "member/resume-elsewhere";
const MEMBER_RESUME_STOPPED: &str = "member/resume-while-worker-stopped";
const MEMBER_RESUME_BESIDE: &str = "member/resume-before-worker-restart";
const MEMBER_RESUME_SERVER: &str = "member/resume-after-server-restart";
const MEMBER_RESUME_MACHINE: &str = "member/resume-after-machine-restart";
const MEMBER_NESTED: &str = "member/reject-nested-agent";
const COORDINATOR_RESUME: &str = "member/resume-coordinator";
const AGENT_REPLACE: &str = "member/replace-agent";
const PICKER_ADD: &str = "picker/add";
const PICKER_ADD_ORDINARY_AGY: &str = "picker/add-ordinary-agy";
const PICKER_ADD_EMBEDDED_AGY: &str = "picker/add-embedded-agy";
const PICKER_CREATE: &str = "picker/create";
const PICKER_LIST: &str = "picker/list";
const PICKER_SEATS: &str = "picker/seats";
const SERVER_RESTART: &str = "server/restart";
const SERVER_AUTO_RESUME: &str = "server/restart-auto-resume";
const SERVER_FOREGROUND_REBIND: &str = "server/restart-foreground-rebind";
const TASK_CREATE: &str = "task/create";
const WORKER_RESTART: &str = "worker/restart";
const WORKER_START: &str = "worker/start";
const CODEX_CHILD_MESSAGE: &str = "message/codex-child-thread";
const ORDINARY_CODEX_STORE_MESSAGE: &str = "message/write-ordinary-codex-store";
const MESSAGE_ACTIONS: [&str; 3] = ["message/write", "message/read", "message/list"];
const TASK_ACTIONS: [&str; 7] = [
    "task/cancel",
    "task/close",
    TASK_CREATE,
    "task/list",
    "task/read",
    "task/wait",
    "task/write",
];

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> azami_e2e::Result<()> {
    use azami_e2e::{providers::available, world::AgentMode};
    use std::{io, path::Path};
    let mut args = std::env::args_os().skip(1);
    let binary = args
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected the Azami binary"))?;
    let selected = args.next();
    match (
        selected.as_deref().and_then(|value| value.to_str()),
        args.next(),
    ) {
        (Some("--list"), None) => {
            list_scenarios();
            Ok(())
        }
        (Some(scenario), None)
            if matches!(
                scenario,
                TEAM_CREATE
                    | MEMBER_ADD
                    | MEMBER_DELETE
                    | MEMBER_MOVE
                    | MEMBER_MOVE_ROLE
                    | MEMBER_SHOW
                    | PANE_LIST
                    | MEMBER_RESUME
                    | MEMBER_RESUME_STOPPED
                    | MEMBER_RESUME_BESIDE
                    | MEMBER_RESUME_SERVER
                    | MEMBER_RESUME_MACHINE
                    | MEMBER_NESTED
                    | COORDINATOR_RESUME
                    | AGENT_REPLACE
                    | PICKER_ADD
                    | PICKER_ADD_ORDINARY_AGY
                    | PICKER_ADD_EMBEDDED_AGY
                    | PICKER_CREATE
                    | PICKER_LIST
                    | PICKER_SEATS
                    | SERVER_RESTART
                    | SERVER_AUTO_RESUME
                    | SERVER_FOREGROUND_REBIND
                    | WORKER_RESTART
                    | WORKER_START
                    | CODEX_CHILD_MESSAGE
                    | ORDINARY_CODEX_STORE_MESSAGE
            ) || MESSAGE_ACTIONS.contains(&scenario)
                || TASK_ACTIONS.contains(&scenario) =>
        {
            let herdr = std::env::var_os("AZAMI_E2E_HOST")
                .map(std::path::PathBuf::from)
                .ok_or_else(|| io::Error::other("runner did not resolve its host"))?;
            let mode = AgentMode::selected()?;
            let providers = available(mode)?;
            let executable = std::env::current_exe()?;
            let base = executable
                .parent()
                .and_then(Path::parent)
                .ok_or_else(|| io::Error::other("cannot locate the E2E peer beside the example"))?;
            let binary = Path::new(&binary);
            let peer = base.join("azami-e2e-peer");
            match scenario {
                MEMBER_ADD => {
                    member_add::run(binary, &peer, &herdr, &providers).await?;
                    picker_add::cold(
                        binary,
                        &peer,
                        &herdr,
                        &providers,
                        picker_add::ColdEntry::CliAdd,
                    )
                    .await
                }
                MEMBER_DELETE => member_delete::run(binary, &peer, &herdr, &providers).await,
                MEMBER_MOVE => member_move::run(binary, &peer, &herdr, &providers).await,
                MEMBER_SHOW => member_show::run(binary, &peer, &herdr, &providers).await,
                PANE_LIST => pane_list::run(binary, &peer, &herdr, providers[0]).await,
                MEMBER_RESUME => {
                    let reopen = member_show::Reopen::NewPane;
                    member_show::resume(binary, &peer, &herdr, &providers, reopen).await
                }
                MEMBER_RESUME_STOPPED => {
                    let reopen = member_show::Reopen::NewPaneWhileWorkerStopped;
                    member_show::resume(binary, &peer, &herdr, &providers, reopen).await
                }
                MEMBER_RESUME_SERVER => {
                    let reopen = member_show::Reopen::NewPaneAfterServerRestart;
                    member_show::resume(binary, &peer, &herdr, &providers, reopen).await
                }
                MEMBER_RESUME_BESIDE => {
                    let reopen = member_show::Reopen::BesideOpenPane;
                    member_show::resume(binary, &peer, &herdr, &providers, reopen).await
                }
                AGENT_REPLACE => {
                    member_show::replace_agents(binary, &peer, &herdr, providers[0], providers[1])
                        .await
                }
                MEMBER_RESUME_MACHINE => {
                    let [lead, member] = [providers[0], providers[1]];
                    for (restored, terminal_first) in
                        [(true, false), (false, false), (true, true), (false, true)]
                    {
                        member_show::resume_after_machine_restart(
                            binary,
                            &peer,
                            &herdr,
                            lead,
                            member,
                            restored,
                            terminal_first,
                        )
                        .await?;
                    }
                    Ok(())
                }
                MEMBER_NESTED => {
                    member_show::reject_nested_agent(binary, &peer, &herdr, &providers).await
                }
                COORDINATOR_RESUME => {
                    member_show::resume_coordinator(
                        binary,
                        &peer,
                        &herdr,
                        providers[0],
                        providers[1],
                    )
                    .await
                }
                PICKER_ADD_ORDINARY_AGY | PICKER_ADD_EMBEDDED_AGY => {
                    let coordinator = azami_e2e::scenarios::agy::coordinator(&providers)?;
                    picker_add::ordinary_agy(
                        binary,
                        &peer,
                        &herdr,
                        coordinator,
                        scenario == PICKER_ADD_EMBEDDED_AGY,
                    )
                    .await
                }
                PICKER_ADD => {
                    picker_add::run(binary, &peer, &herdr, &providers).await?;
                    if mode == AgentMode::Substitute {
                        picker_add::cold(
                            binary,
                            &peer,
                            &herdr,
                            &providers,
                            picker_add::ColdEntry::PickerAdd,
                        )
                        .await?;
                    }
                    Ok(())
                }
                PICKER_CREATE => {
                    picker_add::cold(
                        binary,
                        &peer,
                        &herdr,
                        &providers,
                        picker_add::ColdEntry::Create,
                    )
                    .await
                }
                PICKER_LIST => {
                    picker_list::run(binary, &peer, &herdr, [providers[0], providers[1]]).await
                }
                PICKER_SEATS | MEMBER_MOVE_ROLE => {
                    picker_add::seats(
                        binary,
                        &peer,
                        &herdr,
                        &providers,
                        scenario == MEMBER_MOVE_ROLE,
                    )
                    .await
                }
                SERVER_RESTART | SERVER_AUTO_RESUME => {
                    server_restart::run(
                        binary,
                        &peer,
                        &herdr,
                        &providers,
                        scenario == SERVER_AUTO_RESUME,
                    )
                    .await
                }
                SERVER_FOREGROUND_REBIND => {
                    server_restart::with_foreground_helpers(binary, &peer, &herdr, &providers).await
                }
                WORKER_RESTART => worker_restart::run(binary, &peer, &herdr, &providers).await,
                WORKER_START => {
                    worker_start::run(binary, &peer, &herdr, providers[0], providers[1]).await
                }
                TEAM_CREATE => team_create::run(binary, &peer, &herdr, &providers).await,
                TASK_CREATE if mode == AgentMode::Real => {
                    task_create::first_real_task(binary, &peer, &herdr, &providers).await
                }
                ORDINARY_CODEX_STORE_MESSAGE => {
                    message::ordinary_codex_store(binary, &peer, &herdr, &providers).await
                }
                _ if scenario == CODEX_CHILD_MESSAGE || MESSAGE_ACTIONS.contains(&scenario) => {
                    message::run(binary, &peer, &herdr, scenario).await
                }
                _ => {
                    task::run(binary, &peer, &herdr, scenario, &providers).await?;
                    if scenario == TASK_CREATE {
                        task_create::first_task(binary, &peer, &herdr, &providers).await?;
                    }
                    Ok(())
                }
            }
        }
        _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "unknown Herdr E2E scenario").into()),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    if std::env::args_os()
        .nth(2)
        .is_some_and(|arg| arg == "--list")
    {
        list_scenarios();
        return;
    }
    eprintln!("The scenario runner requires Unix controlling terminals.");
    std::process::exit(1);
}

fn list_scenarios() {
    println!(
        "@host\therdr\therdr\tAZAMI_TEST_HERDR\tInstall Herdr from https://herdr.dev and put it on PATH.\t"
    );
    println!("{MEMBER_ADD}\t@substitute");
    println!("{MEMBER_DELETE}\t@substitute");
    println!("{MEMBER_MOVE}\t@substitute\t@distinct");
    println!("{MEMBER_MOVE_ROLE}\t@substitute");
    println!("{MEMBER_SHOW}\t@substitute");
    println!("{PANE_LIST}\t@substitute");
    println!("{MEMBER_RESUME}\t@substitute");
    println!("{MEMBER_RESUME_STOPPED}\t@substitute\t@fixture");
    println!("{MEMBER_RESUME_BESIDE}\t@substitute\t@fixture");
    println!("{MEMBER_RESUME_SERVER}\t@substitute");
    println!("{MEMBER_RESUME_MACHINE}\t@substitute");
    println!("{MEMBER_NESTED}\t@substitute");
    println!("{COORDINATOR_RESUME}\t@substitute");
    println!("{AGENT_REPLACE}\t@substitute");
    println!("{PICKER_ADD}");
    for scenario in [PICKER_ADD_ORDINARY_AGY, PICKER_ADD_EMBEDDED_AGY] {
        println!("{scenario}\t@substitute\t@fixture\t@fixture-recipient\t@distinct");
    }
    println!("{PICKER_CREATE}");
    println!("{PICKER_LIST}\t@substitute");
    println!("{PICKER_SEATS}\t@substitute");
    println!("{SERVER_RESTART}");
    println!("{SERVER_AUTO_RESUME}\t@substitute");
    println!("{SERVER_FOREGROUND_REBIND}\t@substitute\t@distinct");
    println!("{TEAM_CREATE}");
    println!("{WORKER_RESTART}");
    println!("{WORKER_START}");
    for scenario in TASK_ACTIONS {
        if scenario == TASK_CREATE {
            print!("{scenario}\t@members\t@real-events");
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            for event in task_create::REAL_EVENTS.into_iter().flatten() {
                print!("\t{event}");
            }
            println!();
        } else {
            println!("{scenario}\t@substitute\t@members");
        }
    }
    println!("{CODEX_CHILD_MESSAGE}\t@real");
    println!("{ORDINARY_CODEX_STORE_MESSAGE}\t@substitute");
    for scenario in MESSAGE_ACTIONS {
        print!("{scenario}");
        if matches!(scenario, "message/list" | "message/write") {
            print!("\t@controlled-events");
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if scenario == "message/write" {
            print!("\t{}", message::write::NATIVE_EVENT);
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        for event in match scenario {
            "message/write" => azami_e2e::scenarios::message::write::EVENTS.as_slice(),
            "message/list" => azami_e2e::scenarios::message::list::EVENTS.as_slice(),
            _ => &[],
        } {
            print!("\t{event}");
        }
        println!();
    }
}
