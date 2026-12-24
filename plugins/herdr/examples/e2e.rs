#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/real.rs"]
mod real;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "e2e/scenarios/team/create.rs"]
mod team_create;

const TEAM_CREATE: &str = "team/create";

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
            println!("{TEAM_CREATE}");
            Ok(())
        }
        (Some(TEAM_CREATE), None) => {
            let Some(herdr) = real::executable() else {
                eprintln!(
                    "SKIP team/create: Herdr is not installed or AZAMI_TEST_HERDR does not identify an executable"
                );
                std::process::exit(77);
            };
            let mode = AgentMode::selected()?;
            let providers = available(mode)?;
            if providers.len() < 2 {
                eprintln!("SKIP team/create: need two registered {mode:?} agent launchers");
                std::process::exit(77);
            }
            let executable = std::env::current_exe()?;
            let base = executable
                .parent()
                .and_then(Path::parent)
                .ok_or_else(|| io::Error::other("cannot locate the E2E peer beside the example"))?;
            team_create::run(
                Path::new(&binary),
                &base.join("azami-e2e-peer"),
                &herdr,
                &providers,
            )
            .await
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
        println!("{TEAM_CREATE}");
        return;
    }
    eprintln!("SKIP Herdr scenarios: the harness requires Unix controlling terminals.");
    std::process::exit(77);
}
