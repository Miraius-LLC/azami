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
];

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let binary = args.next();
    let selection = args.next();
    if selection.as_deref().is_some_and(|value| value == "--list") {
        for scenario in SCENARIOS {
            println!("{scenario}");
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
        scenarios::{task, team::create::seating_and_messages},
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
                let mode = AgentMode::selected()?;
                let available = providers::available(mode)?;
                if available.len() < 2 {
                    println!("SKIP {selection}: requires two registered {mode:?} agents.");
                    return Ok(ExitCode::from(77));
                }
                for (index, provider_a) in available.iter().enumerate() {
                    for provider_b in &available[index + 1..] {
                        println!(
                            "Running ordinary terminals ({mode:?}): {} and {}",
                            provider_a.name, provider_b.name
                        );
                        let peer = runner.with_file_name("azami-e2e-peer");
                        let mut world = match mode {
                            AgentMode::Substitute => World::start(binary, &peer).await?,
                            AgentMode::Real => World::start_real(binary, &peer).await?,
                        };
                        let mut a = provider_a.start(&world, "a").await?;
                        let mut b = provider_b.start(&world, "b").await?;
                        world.start_worker().await?;
                        a.await_targets(2).await?;
                        if selection == "team/create" {
                            seating_and_messages(&mut a, &mut b).await?;
                        } else {
                            task::run(selection, &world, provider_a, &mut a, &mut b).await?;
                        }
                        a.stop().await?;
                        b.stop().await?;
                        world.finish().await?;
                    }
                }
                Ok(ExitCode::SUCCESS)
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

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn run(_: Option<&std::path::Path>, selection: &str) -> ExitCode {
    println!("SKIP {selection}: the scenario runner has no Windows launch path yet.");
    ExitCode::from(77)
}
