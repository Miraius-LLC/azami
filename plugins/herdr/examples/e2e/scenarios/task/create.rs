//! Deliver a first Task to a newly opened pane before any human input.

use std::{io, path::Path};

use azami_e2e::{Result, World, providers::Provider};

use crate::{formation::TeamPanes, real::Session};

pub(super) async fn first_task(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = World::start(binary, peer).await?;
            let host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut main = TeamPanes::start(&world, &host, "new", first, second).await?;
            main.await_windows().await?;
            let team = main.form("first-task").await?;

            // The coordinator creates the Team and assigns the Task. No command
            // or prompt is sent from the new Member through the fixture.
            let recipient = format!("id={}", team.members[0]);
            let body = "First Task for the new pane.";
            let received = main
                .lead
                .member
                .invoke(
                    &[
                        "task",
                        "create",
                        &recipient,
                        "--summary",
                        body,
                        "--team",
                        &team.id,
                    ],
                    None,
                )
                .await?;
            let task = received["result"]["task_id"].as_str().ok_or_else(|| {
                io::Error::other(format!("task create omitted the ID: {received}"))
            })?;
            if let Err(error) = main.members[0].member.await_input_line(body).await {
                eprintln!("First Task {task} has no input: {error}");
                main.capture(&world, &host, &team).await;
                return Err(error);
            }

            let mut neighbor = TeamPanes::start(&world, &host, "neighbor", second, first).await?;
            neighbor.await_windows().await?;
            let other = neighbor.form("neighbor").await?;
            main.check(&team, &neighbor, Some(&other), &[], &[]).await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}
