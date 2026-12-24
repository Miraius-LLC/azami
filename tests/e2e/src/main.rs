#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> azami_e2e::world::Result<()> {
    use azami_e2e::{providers::PROVIDERS, scenarios::seating_and_messages, world::World};
    use std::{env, path::PathBuf};
    let runner = env::current_exe()?;
    let binary = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| runner.with_file_name("azami"));
    for (index, provider_a) in PROVIDERS.iter().enumerate() {
        for provider_b in &PROVIDERS[index + 1..] {
            println!(
                "Running ordinary terminals: {} and {}",
                provider_a.name, provider_b.name
            );
            let mut world = World::start(&binary, &runner.with_file_name("azami-e2e-peer")).await?;
            let mut a = (provider_a.start)(&world, "a").await?;
            let mut b = (provider_b.start)(&world, "b").await?;
            world.start_worker().await?;
            a.await_targets(2).await?;
            seating_and_messages(&mut a, &mut b).await?;
            a.stop().await?;
            b.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    eprintln!("SKIP ordinary terminals: the harness requires Unix controlling terminals.");
}
