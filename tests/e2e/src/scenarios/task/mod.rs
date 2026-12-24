use std::io;

use serde_json::Value;

use crate::{
    Member, Result, World,
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
};
pub mod cancel;
pub mod close;
pub mod create;
pub mod list;
pub mod read;
pub mod wait;
pub mod write;

pub async fn run(
    selection: &str,
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<()> {
    match selection {
        "task/cancel" => cancel::run(world, provider, lead, reviewer).await,
        "task/close" => close::run(world, provider, lead, reviewer).await,
        "task/create" => create::run(world, provider, lead, reviewer).await,
        "task/list" => list::run(world, provider, lead, reviewer).await,
        "task/read" => read::run(world, provider, lead, reviewer).await,
        "task/wait" => wait::run(world, provider, lead, reviewer).await,
        "task/write" => write::run(world, provider, lead, reviewer).await,
        _ => Err(io::Error::other("unknown Task scenario").into()),
    }
}

struct Team {
    id: String,
    reviewer: String,
    observer: Member,
    observer_id: String,
}

impl Team {
    async fn check(&mut self, lead: &mut Member, reviewer: &mut Member) -> Result<()> {
        assert_team_alive(
            TeamCheck::new(&self.id),
            [
                Seat::new("lead", "lead", lead),
                Seat::new(&self.reviewer, "reviewer", reviewer),
                Seat::new(&self.observer_id, "verifier", &mut self.observer),
            ],
        )
        .await
    }

    fn recipient(&self) -> String {
        format!("id={}", self.reviewer)
    }
}

async fn seat(
    world: &World,
    provider: &Provider,
    lead: &mut Member,
    reviewer: &mut Member,
) -> Result<Team> {
    use crate::world::formation::SeatedTeam;

    let mut observer = provider.start(world, "observer").await?;
    let seated = SeatedTeam::seat(world, [lead, reviewer, &mut observer], "task-suite").await?;
    Ok(Team {
        id: seated.id,
        reviewer: seated.reviewer_id,
        observer,
        observer_id: seated.verifier_id,
    })
}

fn string(value: &Value) -> Result<&str> {
    value
        .as_str()
        .ok_or_else(|| io::Error::other(format!("Expected an ID, got {value}")).into())
}
