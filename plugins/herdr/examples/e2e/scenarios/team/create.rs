//! Form and reform Teams in panes created by a real, isolated terminal host.

use std::{io, path::Path};

use azami_e2e::{Member, Result, World, counts::REBUILD_ROUNDS, providers::Provider};

use crate::{
    formation::{FormedTeam, TeamPanes},
    real::Session,
};

const OLD_MESSAGE: &str = "Message recorded before the Herdr panes were replaced.";

pub(super) async fn run(
    binary: &Path,
    peer: &Path,
    herdr: &Path,
    providers: &[&Provider],
) -> Result<()> {
    for (index, first) in providers.iter().enumerate() {
        for second in &providers[index + 1..] {
            let mut world = match azami_e2e::world::AgentMode::selected()? {
                azami_e2e::world::AgentMode::Substitute => World::start(binary, peer).await?,
                azami_e2e::world::AgentMode::Real => World::start_real(binary, peer).await?,
            };
            let host = Session::start(herdr, world.root(), world.deadline).await?;
            host.enable_worker(&world)?;
            world.start_worker().await?;
            let mut main = TeamPanes::start(&world, &host, "main", first, second).await?;
            let mut neighbor = TeamPanes::start(&world, &host, "neighbor", second, first).await?;
            main.await_windows().await?;
            neighbor.await_windows().await?;

            let other_team = neighbor.form("neighbor").await?;
            println!("Formed the neighboring Team");
            let mut closed_teams = Vec::new();
            for round in 1..=REBUILD_ROUNDS {
                let team = main.form("reform").await?;
                let previous: Vec<_> = closed_teams.iter().map(String::as_str).collect();
                if round == 1 {
                    neighbor
                        .check(&other_team, &main, Some(&team), &[], &[])
                        .await?;
                }
                if let Err(error) = main
                    .check(&team, &neighbor, Some(&other_team), &previous, &[])
                    .await
                {
                    neighbor.capture(&world, &host, &other_team).await;
                    return Err(error);
                }
                verify_name_conflict(&mut main, &team).await?;
                if let Err(error) = main
                    .check(&team, &neighbor, Some(&other_team), &previous, &[])
                    .await
                {
                    neighbor.capture(&world, &host, &other_team).await;
                    return Err(error);
                }
                if round == REBUILD_ROUNDS {
                    let recipient = format!("id={}", team.members[0]);
                    main.lead.member.sends_to(&recipient, OLD_MESSAGE).await?;
                    main.members[0]
                        .member
                        .conversation_shows_once(OLD_MESSAGE)
                        .await?;
                }
                main.dissolve(&team.id).await?;
                if round == 1 {
                    neighbor.check(&other_team, &main, None, &[], &[]).await?;
                }
                if closed_teams.contains(&team.id) {
                    return Err(io::Error::other("reforming reused a closed Team").into());
                }
                closed_teams.push(team.id);
                println!("Formed and dissolved the original Team in the same panes, round {round}");
            }

            let previous_terminal = host.invoke(&["pane", "get", &main.lead.pane]).await?;
            main.close(&host).await?;
            let mut replacement =
                TeamPanes::start(&world, &host, "replacement", first, second).await?;
            println!("Recreated the original Team's panes");
            let started = tokio::time::Instant::now();
            let published = neighbor.members[0]
                .member
                .await_target_labels(&replacement.labels())
                .await;
            let elapsed = started.elapsed().as_millis();
            if let Err(error) = published {
                neighbor.capture(&world, &host, &other_team).await;
                return Err(io::Error::other(format!(
                    "Waiting for the replacement labels failed after {} ms: {error}",
                    elapsed
                ))
                .into());
            }
            println!(
                "The Worker published the replacement pane labels after {} ms",
                elapsed
            );
            let current_terminal = host
                .invoke(&["pane", "get", &replacement.lead.pane])
                .await?;
            if previous_terminal["result"]["pane"]["terminal_id"]
                == current_terminal["result"]["pane"]["terminal_id"]
            {
                return Err(io::Error::other("recreated pane reused the closed terminal").into());
            }
            let latest = replacement.form("reform").await?;
            if closed_teams.contains(&latest.id) {
                return Err(io::Error::other("recreating panes reused a closed Team").into());
            }
            let checked = replacement
                .check(&latest, &neighbor, Some(&other_team), &[], &[OLD_MESSAGE])
                .await;
            if let Err(error) = checked {
                neighbor.capture(&world, &host, &other_team).await;
                return Err(io::Error::other(format!("replacement Team: {error}")).into());
            }
            for previous in &closed_teams {
                expect_rejection(
                    &mut replacement.lead.member,
                    &["team", "show", previous],
                    "team_not_found",
                )
                .await?;
            }
            neighbor
                .check(
                    &other_team,
                    &replacement,
                    Some(&latest),
                    &[],
                    &[OLD_MESSAGE],
                )
                .await?;

            replacement.dissolve(&latest.id).await?;
            neighbor.dissolve(&other_team.id).await?;
            replacement.close(&host).await?;
            neighbor.close(&host).await?;
            host.stop().await?;
            world.finish().await?;
        }
    }
    Ok(())
}

async fn verify_name_conflict(windows: &mut TeamPanes, team: &FormedTeam) -> Result<()> {
    let summary = format!("Keep {} open during the conflicting Team create", team.id);
    let recipient = format!("id={}", team.members[0]);
    let task = windows
        .lead
        .member
        .invoke(
            &[
                "task",
                "create",
                &recipient,
                "--team",
                &team.id,
                "--summary",
                &summary,
            ],
            None,
        )
        .await?;
    let id = task["result"]["task_id"]
        .as_str()
        .ok_or_else(|| io::Error::other("task create omitted the Task ID"))?;
    windows.members[0]
        .member
        .await_task_input(id, &summary)
        .await?;
    expect_rejection(
        &mut windows.lead.member,
        &["team", "create", "reform"],
        "team_create_window_seated",
    )
    .await?;
    let listed = windows
        .lead
        .member
        .invoke(&["task", "list", "--team", &team.id], None)
        .await?;
    let still_open = listed["result"]["contexts"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|context| {
            context["result"]["entries"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .any(|task| task["task_id"] == id);
    if !still_open {
        return Err(io::Error::other("the conflicting Team create lost an open Task").into());
    }
    let result = format!(
        "Completed the Task that was open during the rejected request: {}",
        team.id
    );
    windows.members[0]
        .member
        .invoke(
            &["task", "write", id, "--team", &team.id, "--kind", "result"],
            Some(&result),
        )
        .await?;
    windows.lead.member.conversation_shows_once(&result).await?;
    windows
        .lead
        .member
        .invoke(&["task", "close", id, "--team", &team.id], None)
        .await?;
    Ok(())
}

async fn expect_rejection(member: &mut Member, args: &[&str], code: &str) -> Result<()> {
    match member.invoke(args, None).await {
        Err(error) if error.to_string().contains(code) => Ok(()),
        Err(error) => Err(error),
        Ok(output) => {
            Err(io::Error::other(format!("expected {code} from {args:?}, got {output}")).into())
        }
    }
}
