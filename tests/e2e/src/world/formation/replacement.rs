use std::time::Duration;

use tokio::time::timeout_at;

use super::SeatedTeam;
use crate::{
    Member, Result, World,
    providers::{Provider, task_input_count},
    team::{TaskReceipt, task_delivery_status, wait_for_task_receipt},
    world::departure::{Neighbor, ready_target},
};

pub(crate) const COMMAND: &str = "assign-ab038fa5000000000000000000000001";
pub(crate) const DELIVERY: &str = "delivery:assign-ab038fa5000000000000000000000001";
pub(crate) const SUMMARY: &str = "Deliver this Task once through a service restart.";

pub(crate) struct PendingTask {
    pub team: SeatedTeam,
    pub windows: [Member; 3],
    pub id: String,
    neighbor: Neighbor,
}

impl PendingTask {
    pub async fn issue(
        world: &World,
        sender: &Provider,
        receiver: &Provider,
        reviewer: Member,
    ) -> Result<Self> {
        let (team, mut windows) =
            SeatedTeam::start_with_reviewer(world, sender, sender, reviewer, "restart-receipt")
                .await?;
        let neighbor = Neighbor::start(world, sender, receiver).await?;
        let target = format!("id={}", team.reviewer_id);
        let issue = [
            "task",
            "create",
            &target,
            "--team",
            &team.id,
            "--summary",
            SUMMARY,
            "--command-id",
            COMMAND,
        ];
        let row = windows[0].invoke(&issue, None).await?;
        let id = row["result"]["task_id"]
            .as_str()
            .expect("Task ID")
            .to_owned();
        assert_eq!(id.replacen("task:", "delivery:", 1), DELIVERY);
        Ok(Self {
            team,
            windows,
            id,
            neighbor,
        })
    }

    pub async fn receipt(
        &mut self,
        world: &World,
        stage: TaskReceipt<'_>,
        starts: usize,
    ) -> Result<()> {
        let mut deadline = world.deadline.within(Duration::from_secs(8));
        let row = timeout_at(
            deadline,
            wait_for_task_receipt(
                &mut self.windows[0],
                &self.team.id,
                &self.id,
                &mut deadline,
                stage,
            ),
        )
        .await
        .map_err(|_| std::io::Error::other(format!("start Receipt deadline for {}", self.id)))??;
        assert_start_receipts(&row, starts);
        Ok(())
    }

    pub async fn check(&mut self, world: &World) -> Result<()> {
        let [lead, reviewer, _] = &mut self.windows;
        ready_target(world, lead).await?;
        ready_target(world, reviewer).await?;
        self.receipt(world, TaskReceipt::STARTED, 1).await?;
        self.neighbor
            .check(&self.team, &mut self.windows, &[])
            .await?;
        let row = task_delivery_status(&mut self.windows[0], &self.team.id, &self.id).await?;
        assert_start_receipts(&row, 1);
        for (index, window) in self
            .windows
            .iter()
            .chain(&self.neighbor.windows)
            .enumerate()
        {
            assert_eq!(
                task_input_count(window, &self.id, SUMMARY)?,
                usize::from(index == 1),
                "original Task inputs in {}",
                window.pid
            );
        }
        Ok(())
    }
}

fn assert_start_receipts(row: &serde_json::Value, starts: usize) {
    let found = row["delivery_receipts"]
        .as_array()
        .expect("Task Receipts")
        .iter()
        .filter(|row| row["stage_code"] == "turn_started")
        .inspect(|row| assert_eq!(row["delivery_id"], DELIVERY))
        .count();
    assert_eq!(found, starts, "original Task start Receipts: {row}");
}
