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
#[path = "e2e/scenarios/server/restart.rs"]
mod server_restart;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/task/create.rs"]
mod task_create;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/team/create.rs"]
mod team_create;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/worker/restart.rs"]
mod worker_restart;

const TEAM_CREATE: &str = "team/create";
const MEMBER_ADD: &str = "member/add";
const MEMBER_DELETE: &str = "member/delete";
const SERVER_RESTART: &str = "server/restart";
const TASK_CREATE: &str = "task/create";
const WORKER_RESTART: &str = "worker/restart";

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
        (
            Some(
                scenario @ (TEAM_CREATE | MEMBER_ADD | MEMBER_DELETE | SERVER_RESTART | TASK_CREATE
                | WORKER_RESTART),
            ),
            None,
        ) => {
            let Some(herdr) = real::executable() else {
                eprintln!(
                    "SKIP {scenario}: Herdr is not installed or AZAMI_TEST_HERDR does not identify an executable"
                );
                std::process::exit(77);
            };
            let mode = AgentMode::selected()?;
            let providers = available(mode)?;
            if providers.len() < 2 {
                eprintln!("SKIP {scenario}: need two registered {mode:?} agent launchers");
                std::process::exit(77);
            }
            let executable = std::env::current_exe()?;
            let base = executable
                .parent()
                .and_then(Path::parent)
                .ok_or_else(|| io::Error::other("cannot locate the E2E peer beside the example"))?;
            let binary = Path::new(&binary);
            let peer = base.join("azami-e2e-peer");
            match scenario {
                MEMBER_ADD => member_add::run(binary, &peer, &herdr, &providers).await,
                MEMBER_DELETE => member_delete::run(binary, &peer, &herdr, &providers).await,
                SERVER_RESTART => server_restart::run(binary, &peer, &herdr, &providers).await,
                TASK_CREATE => task_create::first_task(binary, &peer, &herdr, &providers).await,
                WORKER_RESTART => worker_restart::run(binary, &peer, &herdr, &providers).await,
                _ => team_create::run(binary, &peer, &herdr, &providers).await,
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
    eprintln!("SKIP Herdr scenarios: the harness requires Unix controlling terminals.");
    std::process::exit(77);
}

fn list_scenarios() {
    println!("{MEMBER_ADD}");
    println!("{MEMBER_DELETE}");
    println!("{SERVER_RESTART}");
    println!("{TASK_CREATE}");
    println!("{TEAM_CREATE}");
    println!("{WORKER_RESTART}");
}
