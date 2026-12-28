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
pub(crate) use super::formation::{assert_unseated, target_rows};
use crate::world::{AgentMode, PausedDelivery};

pub struct Neighbor {
    team: SeatedTeam,
    pub(crate) windows: [Member; 3],
}

impl Neighbor {
    pub fn seated(team: SeatedTeam, windows: [Member; 3]) -> Self {
        Self { team, windows }
    }

    pub(crate) async fn start(
        world: &World,
        sender: &Provider,
        receiver: &Provider,
    ) -> Result<Self> {
        let reviewer = sender.start(world, "neighbor-reviewer").await?;
        let (team, windows) =
            SeatedTeam::start_with_reviewer(world, receiver, receiver, reviewer, "neighboring")
                .await?;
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
        self.check(&team, &mut windows, previous).await?;
        for window in windows.into_iter().chain(self.windows) {
            window.stop().await?;
        }
        shutdown().await?;
        world.finish().await
    }

    pub(crate) async fn check(
        &mut self,
        team: &SeatedTeam,
        windows: &mut [Member; 3],
        previous: &[String],
    ) -> Result<()> {
        team.check_alive(windows, &self.windows, &[&self.team.id], previous, &[])
            .await?;
        self.team
            .check_alive(&mut self.windows, windows, &[&team.id], &[], &[])
            .await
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
        let mut world = match AgentMode::selected()? {
            AgentMode::Substitute => World::start(binary, peer).await?,
            AgentMode::Real => World::start_real(binary, peer).await?,
        };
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
        let waiting = Signal::begin("parked Message waiting");
        let deadline = world
            .deadline
            .at()
            .min(Instant::now() + Duration::from_secs(8));
        wait_for_parked_message(deadline, async || {
            message_receipt(&mut a, &team, &original, &pending).await
        })
        .await?;
        waiting.seen(&pending);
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
        member.await_seating_target(&label).await?;
        return Ok(label);
    }
    ready_target(world, member).await
}

pub(crate) async fn ready_target(world: &World, member: &mut Member) -> Result<String> {
    ready_window_field(world, member, "target_id").await
}

pub(crate) async fn ready_target_label(world: &World, member: &mut Member) -> Result<String> {
    ready_window_field(world, member, "label").await
}

async fn ready_window_field(world: &World, member: &mut Member, key: &str) -> Result<String> {
    let external = member.external_label().map(str::to_owned);
    let process_label = format!(" ({})", member.provider_pid()?);
    member
        .await_inventory(world.deadline.at(), None, |targets| {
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
                .map(|row| field(row, key))
        })
        .await?
}

/// Wait for the old target to leave the public window inventory.
pub async fn wait_for_departure(sender: &mut Member, deadline: Instant, id: &str) -> Result<()> {
    wait_for_inventory_change(sender, deadline, id, |_| false, "window").await
}

/// Wait for the old conversation to leave, including when its empty window stays open.
pub(crate) async fn wait_for_conversation_departure(
    sender: &mut Member,
    deadline: Instant,
    id: &str,
) -> Result<()> {
    wait_for_inventory_change(
        sender,
        deadline,
        id,
        |row| row["seating"]["status"] == "identity_pending",
        "conversation",
    )
    .await
}

async fn wait_for_inventory_change(
    sender: &mut Member,
    deadline: Instant,
    id: &str,
    departed: impl Fn(&Value) -> bool,
    subject: &str,
) -> Result<()> {
    timeout_at(deadline, async {
        loop {
            let view = sender.invoke(&["pane", "list"], None).await?;
            if target_rows(&view)?
                .iter()
                .all(|row| row["target_id"] != id || departed(row))
            {
                return Ok(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("departed {subject} {id} remained in the inventory")))?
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

async fn wait_for_parked_message(
    deadline: Instant,
    mut read: impl AsyncFnMut() -> Result<Value>,
) -> Result<()> {
    let mut last = Value::Null;
    timeout_at(deadline, async {
        loop {
            last = read().await?;
            // A reserved offer can look unknown until the Worker reports its
            // refusal. Keep the socket parked until the sender sees waiting.
            if last["delivery_stage"] != "unknown" || !last["reason"].is_null() {
                return assert_waiting(&last);
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("The parked Message did not settle: {last}")))?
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
    let outcome = Signal::begin("deleted seat's original Message outcome");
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
    let mut deadline = Instant::now() + Duration::from_secs(8);
    wait_for_message_receipts(member, team, &[id], &mut deadline, false, |row| {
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

#[cfg(test)]
mod parked_message_tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn parked_message_waits_for_an_in_flight_offer_to_settle() {
        let mut rows = [
            json!({"delivery_stage": "unknown", "reason": null}),
            json!({"delivery_stage": "waiting", "reason": "no input"}),
        ]
        .into_iter();
        wait_for_parked_message(Instant::now() + Duration::from_secs(1), async || {
            Ok(rows.next().expect("the observation order is fixed"))
        })
        .await
        .unwrap();
        assert!(rows.next().is_none());
    }

    #[tokio::test]
    async fn parked_message_does_not_accept_an_unconfirmed_input_or_handoff() {
        for row in [
            json!({"delivery_stage": "unknown", "reason": "input unconfirmed"}),
            json!({"delivery_stage": "handed_off", "reason": null}),
        ] {
            let mut observed = Some(row);
            assert!(
                wait_for_parked_message(Instant::now() + Duration::from_secs(1), async || {
                    Ok(observed
                        .take()
                        .expect("a conclusive mismatch stops the wait"))
                })
                .await
                .is_err()
            );
        }
    }
}
