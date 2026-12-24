use std::{env, process::ExitCode};

const SCENARIOS: &[&str] = &["team/create"];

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
    if selection
        .as_deref()
        .is_some_and(|value| value != SCENARIOS[0])
        || args.next().is_some()
    {
        eprintln!("Unknown ordinary-terminal scenario.");
        return ExitCode::FAILURE;
    }
    run(binary.as_deref().map(std::path::Path::new))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run(binary: Option<&std::path::Path>) -> ExitCode {
    use azami_e2e::{
        providers::PROVIDERS,
        scenarios::team::create::seating_and_messages,
        world::{AgentMode, World},
    };
    if matches!(AgentMode::selected(), Ok(AgentMode::Real)) {
        println!("SKIP team/create: no real agent launcher is registered for this scenario yet.");
        return ExitCode::from(77);
    }
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> { error.into() })
        .and_then(|runtime| {
            runtime.block_on(async {
                let runner = env::current_exe()?;
                let default_binary = runner.with_file_name("azami");
                let binary = binary.unwrap_or(&default_binary);
                for (index, provider_a) in PROVIDERS.iter().enumerate() {
                    for provider_b in &PROVIDERS[index + 1..] {
                        println!(
                            "Running ordinary terminals: {} and {}",
                            provider_a.name, provider_b.name
                        );
                        let mut world =
                            World::start(binary, &runner.with_file_name("azami-e2e-peer")).await?;
                        let mut a = provider_a.start(&world, "a").await?;
                        let mut b = provider_b.start(&world, "b").await?;
                        world.start_worker().await?;
                        a.await_targets(2).await?;
                        seating_and_messages(&mut a, &mut b).await?;
                        a.stop().await?;
                        b.stop().await?;
                        world.finish().await?;
                    }
                }
                Ok(())
            })
        });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("team/create: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn run(_: Option<&std::path::Path>) -> ExitCode {
    println!("SKIP team/create: the harness requires Unix controlling terminals.");
    ExitCode::from(77)
}
