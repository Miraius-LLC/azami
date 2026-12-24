#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/real.rs"]
mod real;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/message/mod.rs"]
mod message;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/task/mod.rs"]
mod task;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/team/create.rs"]
mod team_create;

const TEAM_CREATE: &str = "team/create";
const MESSAGE_ACTIONS: [&str; 3] = ["message/write", "message/read", "message/list"];
const TASK_ACTIONS: [&str; 7] = [
    "task/cancel",
    "task/close",
    "task/create",
    "task/list",
    "task/read",
    "task/wait",
    "task/write",
];

fn list_scenarios() {
    println!("{TEAM_CREATE}");
    for scenario in TASK_ACTIONS {
        println!("{scenario}");
    }
    for scenario in MESSAGE_ACTIONS {
        print!("{scenario}");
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
            if scenario == TEAM_CREATE
                || MESSAGE_ACTIONS.contains(&scenario)
                || TASK_ACTIONS.contains(&scenario) =>
        {
            let Some(herdr) = real::executable() else {
                eprintln!(
                    "SKIP {scenario}: Herdr is not installed or AZAMI_TEST_HERDR does not identify an executable"
                );
                std::process::exit(77);
            };
            let mode = AgentMode::selected()?;
            if scenario != TEAM_CREATE && mode != AgentMode::Substitute {
                eprintln!("SKIP {scenario}: this host scenario uses substitute agents");
                std::process::exit(77);
            }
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
            if scenario == TEAM_CREATE {
                team_create::run(binary, &peer, &herdr, &providers).await
            } else if MESSAGE_ACTIONS.contains(&scenario) {
                message::run(binary, &peer, &herdr, scenario).await
            } else {
                task::run(binary, &peer, &herdr, scenario, &providers).await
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
