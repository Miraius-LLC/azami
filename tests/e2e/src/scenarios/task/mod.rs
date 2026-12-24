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
    additional: Vec<(String, String, Member)>,
}

impl Team {
    async fn check(&mut self, lead: &mut Member, reviewer: &mut Member) -> Result<()> {
        let mut seats = vec![
            Seat::new("lead", "lead", lead),
            Seat::new(&self.reviewer, "reviewer", reviewer),
            Seat::new(&self.observer_id, "verifier", &mut self.observer),
        ];
        seats.extend(
            self.additional
                .iter_mut()
                .map(|(id, role, window)| Seat::new(id, role, window)),
        );
        assert_team_alive(TeamCheck::new(&self.id), seats).await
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
    let members = match std::env::var("AZAMI_E2E_MEMBERS") {
        Ok(value) => value.parse::<usize>()?,
        Err(std::env::VarError::NotPresent) => crate::counts::MEMBER_WINDOWS,
        Err(error) => return Err(error.into()),
    };
    let mut windows = Vec::new();
    for index in crate::counts::MEMBER_WINDOWS..members {
        windows.push(provider.start(world, &format!("extra-{index}")).await?);
    }
    let (seated, additional) = SeatedTeam::seat_with_members(
        world,
        [lead, reviewer, &mut observer],
        &mut windows,
        "task-suite",
    )
    .await?;
    let additional = additional
        .into_iter()
        .zip(windows)
        .map(|((id, role), window)| (id, role, window))
        .collect();
    Ok(Team {
        id: seated.id,
        reviewer: seated.reviewer_id,
        observer,
        observer_id: seated.verifier_id,
        additional,
    })
}

fn string(value: &Value) -> Result<&str> {
    value
        .as_str()
        .ok_or_else(|| io::Error::other(format!("Expected an ID, got {value}")).into())
}
