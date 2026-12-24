//! Seat changes exercised against the public CLI and receiver transcripts.

use std::{io, path::Path};

use serde_json::Value;
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

use crate::{
    Member, Result, World, providers::Provider, team::wait_for_message_receipts, trace::Signal,
};

pub(crate) const PENDING: &str = "Departure fixture: pending before the seat change.";
pub(crate) const BEFORE: &str = "Departure fixture: received before the seat change.";
const AFTER: &str = "Departure fixture: received after the seat change.";

use super::formation::SeatedTeam;
use crate::world::PausedDelivery;

pub struct Neighbor {
    team: SeatedTeam,
    windows: [Member; 3],
}

impl Neighbor {
    pub fn seated(team: SeatedTeam, windows: [Member; 3]) -> Self {
        Self { team, windows }
    }

    async fn start(world: &World, sender: &Provider, receiver: &Provider) -> Result<Self> {
        let mut windows = [
            receiver.start(world, "near-a").await?,
            sender.start(world, "near-b").await?,
            receiver.start(world, "near-c").await?,
        ];
        let team = SeatedTeam::create(world, &mut windows, "neighboring").await?;
        Ok(Self { team, windows })
    }

    pub(crate) async fn verify(
        self,
        world: World,
        windows: [Member; 3],
        team: SeatedTeam,
        previous: &[String],
    ) -> Result<()> {
        self.verify_before_shutdown(world, windows, team, previous, async || Ok(()))
            .await
    }

    pub(crate) async fn verify_before_shutdown(
        mut self,
        world: World,
        mut windows: [Member; 3],
        team: SeatedTeam,
        previous: &[String],
        shutdown: impl AsyncFnOnce() -> Result<()>,
    ) -> Result<()> {
        team.check_alive(&mut windows, &self.windows, &[&self.team.id], previous, &[])
            .await?;
        self.team
            .check_alive(&mut self.windows, &windows, &[&team.id], &[], &[])
            .await?;
        for window in windows.into_iter().chain(self.windows) {
            window.stop().await?;
        }
        shutdown().await?;
        world.finish().await
    }
}

pub struct Fixture {
    pub world: World,
    pub a: Member,
    pub b: Member,
    pub c: Member,
    pub verifier: String,
    pub neighbor: Neighbor,
    pub team: String,
    pub original: String,
    pub pane: String,
    pub before: String,
    pub pending: String,
    pub paused: PausedDelivery,
}

impl Fixture {
    pub(crate) async fn start(
        binary: &Path,
        peer: &Path,
        sender: &Provider,
        receiver: &Provider,
    ) -> Result<Self> {
        let mut world = World::start(binary, peer).await?;
        world.start_worker().await?;
        let neighbor = Neighbor::start(&world, sender, receiver).await?;
        let mut windows = [
            sender.start(&world, "a").await?,
            receiver.start(&world, "b").await?,
            receiver.start(&world, "c").await?,
        ];
        let seated = SeatedTeam::create(&world, &mut windows, "departing").await?;
        Self::from_seated(world, windows, seated, neighbor).await
    }

    pub async fn from_seated(
        world: World,
        windows: [Member; 3],
        seated: SeatedTeam,
        neighbor: Neighbor,
    ) -> Result<Self> {
        let [mut a, mut b, c] = windows;
        let SeatedTeam {
            id: team,
            reviewer_id: original,
            verifier_id: verifier,
        } = seated;
        let pane = own_pane(&mut b, &team, &original).await?;
        let before = send(&mut a, &team, &original, BEFORE).await?;
        b.conversation_shows_once(BEFORE).await?;
        recorded(&mut b, &team, &before, BEFORE).await?;

        let paused = b.pause_delivery()?;
        let pending = send(&mut a, &team, &original, PENDING).await?;
        // The original endpoint is parked before submission, so no input can reach it.
        waiting(&mut a, &team, &original, &pending).await?;
        assert!(!b.has_input_line(PENDING)?);

        Ok(Self {
            world,
            a,
            b,
            c,
            verifier,
            neighbor,
            team,
            original,
            pane,
            before,
            pending,
            paused,
        })
    }
}

pub(crate) async fn replace_member(
    member: &mut Member,
    team: &str,
    target: &str,
) -> Result<String> {
    let entry = format!("reviewer@{target}");
    let result = member
        .invoke(&["member", "add", "--team", team, &entry], None)
        .await?;
    field(&result["result"]["added"][0], "member_id")
}

pub(crate) async fn team_status(member: &mut Member, team: &str) -> Result<Value> {
    member.invoke(&["team", "show", team], None).await
}

pub(crate) fn has_member(response: &Value, id: &str) -> bool {
    member_rows(response).any(|row| row["member_id"] == id && !row["seat"].is_null())
}

pub(crate) fn member_rows(response: &Value) -> impl Iterator<Item = &Value> {
    response["result"]["contexts"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|context| {
            context["result"]["member_overview"]["members"]
                .as_array()
                .into_iter()
                .flatten()
        })
}

pub(crate) async fn assert_unseated(member: &mut Member) -> Result<()> {
    let unseated = Signal::begin("former window is unseated");
    let output = member.cli_response(&["member", "show"], None).await?;
    if output["status"] == 6 || output["status"] == 15 {
        let report: Value = serde_json::from_str(output["stderr"].as_str().unwrap_or(""))?;
        if report["diagnostic"]["reason"] == "member_pane_context_missing"
            || report["code"] == "team_actor_required"
        {
            unseated.seen("member show reported no seat");
            return Ok(());
        }
        unseated.missing();
        return Err(io::Error::other(format!(
            "could not verify that the terminal is unseated: {report}"
        ))
        .into());
    }
    assert_eq!(output["status"], 0, "{output}");
    let view: Value = serde_json::from_str(output["stdout"].as_str().unwrap_or(""))?;
    let result = &view["result"];
    let rows = result["seats"]
        .as_array()
        .or_else(|| result["contexts"].as_array())
        .ok_or_else(|| io::Error::other(format!("missing member show result: {view}")))?;
    assert!(rows.is_empty(), "{view}");
    unseated.seen("member show returned no seats");
    Ok(())
}

pub(crate) async fn own_pane(member: &mut Member, team: &str, id: &str) -> Result<String> {
    let response = team_status(member, team).await?;
    let row = member_rows(&response)
        .find(|row| row["member_id"] == id)
        .ok_or_else(|| io::Error::other(format!("missing seat {id}: {response}")))?;
    assert_eq!(row["role_id"], "reviewer", "{row}");
    field(&row["seat"], "pane_id")
}

pub(crate) async fn ready_seating_target(world: &World, member: &mut Member) -> Result<String> {
    if let Some(label) = member.external_label().map(str::to_owned) {
        member.await_target_labels(&[&label]).await?;
        return Ok(label);
    }
    ready_target(world, member).await
}

pub(crate) async fn ready_target(world: &World, member: &mut Member) -> Result<String> {
    let external = member.external_label().map(str::to_owned);
    let process_label = format!(" ({})", member.provider_pid()?);
    member
        .await_inventory(
            world.deadline,
            |report| report["code"] == "team_actor_required",
            |targets| {
                targets
                    .iter()
                    .find(|row| {
                        if let Some(label) = &external {
                            return row["label"].as_str() == Some(label.as_str());
                        }
                        row["is_self"] == true
                            || row["label"]
                                .as_str()
                                .is_some_and(|label| label.ends_with(&process_label))
                    })
                    .map(|row| field(row, "target_id"))
            },
        )
        .await?
}

pub(crate) async fn wait_for_departure(
    sender: &mut Member,
    deadline: Instant,
    id: &str,
) -> Result<()> {
    timeout_at(deadline, async {
        loop {
            let view = sender.invoke(&["pane", "list"], None).await?;
            if target_rows(&view)?.iter().all(|row| row["target_id"] != id) {
                return Ok(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("departed target {id} remained in the inventory")))?
}

pub(crate) fn target_rows(response: &Value) -> Result<&[Value]> {
    let result = &response["result"];
    result["targets"]
        .as_array()
        .or_else(|| result["contexts"][0]["result"]["targets"].as_array())
        .map(Vec::as_slice)
        .ok_or_else(|| io::Error::other(format!("missing target inventory: {response}")).into())
}

pub(crate) async fn send(
    member: &mut Member,
    team: &str,
    recipient: &str,
    body: &str,
) -> Result<String> {
    let target = format!("id={recipient}");
    let result = member
        .invoke(
            &["message", "write", "member", &target, "--team", team],
            Some(body),
        )
        .await?;
    field(&result["result"], "message_id")
}

pub(crate) async fn message_receipt(
    member: &mut Member,
    team: &str,
    recipient: &str,
    id: &str,
) -> Result<Value> {
    let report = member
        .invoke(&["message", "list", "--team", team], None)
        .await?;
    let row = report["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["message_id"] == id)
        .ok_or_else(|| io::Error::other(format!("sent Message {id} is missing: {report}")))?;
    assert_eq!(row["recipient_team_id"], team, "{row}");
    assert_eq!(row["recipient_member_id"], recipient, "{row}");
    Ok(row.clone())
}

pub(crate) async fn waiting(
    member: &mut Member,
    team: &str,
    recipient: &str,
    id: &str,
) -> Result<()> {
    let row = message_receipt(member, team, recipient, id).await?;
    assert_waiting(&row)
}

pub(crate) fn assert_waiting(row: &Value) -> Result<()> {
    if row["delivery_stage"] == "waiting" {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Message could not enter the parked endpoint, but the sender sees: {row}"
        ))
        .into())
    }
}

pub(crate) async fn not_delivered(
    member: &mut Member,
    team: &str,
    recipient: &str,
    id: &str,
) -> Result<()> {
    let outcome = crate::trace::Signal::begin("deleted seat's original Message outcome");
    let row = message_receipt(member, team, recipient, id)
        .await
        .inspect_err(|_| outcome.missing())?;
    if row["delivery_stage"] == "not_delivered" {
        outcome.seen("not delivered");
        return Ok(());
    }
    let reason = format!("expected not_delivered for the original Message and recipient: {row}");
    outcome.product_failed(&reason);
    Err(io::Error::other(reason).into())
}

pub(crate) async fn confirm_delivery(
    member: &mut Member,
    team: &str,
    recipient: &str,
    id: &str,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(8);
    wait_for_message_receipts(member, team, &[id], deadline, false, |row| {
        assert_eq!(row["recipient_team_id"], team, "{row}");
        assert_eq!(row["recipient_member_id"], recipient, "{row}");
        Ok(())
    })
    .await
}

pub(crate) async fn deliver_new(
    a: &mut Member,
    b: &Member,
    team: &str,
    recipient: &str,
) -> Result<()> {
    send(a, team, recipient, AFTER).await?;
    b.conversation_shows_once(AFTER).await
}

pub(crate) async fn recorded(member: &mut Member, team: &str, id: &str, body: &str) -> Result<()> {
    let report = member
        .invoke(&["message", "read", id, "--team", team], None)
        .await?;
    assert_eq!(report["result"]["messages"][0]["body"], body, "{report}");
    Ok(())
}

fn field(value: &Value, key: &str) -> Result<String> {
    value[key]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other(format!("missing {key}: {value}")).into())
}
