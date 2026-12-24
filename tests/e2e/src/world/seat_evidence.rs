//! Evidence from the fixture's own public CLI responses.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
};

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Seat {
    pub team: String,
    pub member: String,
    pub node: String,
    pub pane: String,
}

#[derive(Clone)]
pub(super) struct Proof {
    pub seat: Seat,
    pub window: u32,
    pub generation: u64,
}

#[derive(Default)]
pub(super) struct SeatHistory {
    pub generation: Cell<u64>,
    confirmed: RefCell<BTreeMap<String, Vec<Proof>>>,
}

impl SeatHistory {
    pub fn has_current_window(&self, key: &str, window: u32) -> bool {
        self.confirmed.borrow().get(key).is_some_and(|seats| {
            seats
                .iter()
                .any(|proof| proof.window == window && proof.generation == self.generation.get())
        })
    }

    pub fn restarted(&self) {
        self.generation.set(self.generation.get() + 1);
    }

    pub fn record(&self, key: String, seat: Seat, window: u32) -> bool {
        let mut known = self.confirmed.borrow_mut();
        let seats = known.entry(key).or_default();
        if seats.iter().any(|proof| {
            proof.seat == seat
                && proof.window == window
                && proof.generation == self.generation.get()
        }) {
            return false;
        }
        seats.retain(|proof| proof.seat.team != seat.team);
        seats.push(Proof {
            seat,
            window,
            generation: self.generation.get(),
        });
        true
    }

    pub fn for_command(&self, key: &str, args: &[&str]) -> Option<Proof> {
        let confirmed = self.confirmed.borrow();
        let seats = confirmed.get(key)?;
        let team = args
            .windows(2)
            .find(|pair| pair[0] == "--team" || pair[0] == "-t")
            .map(|pair| pair[1])
            .or(match args {
                ["team", "show" | "close", team, ..] => Some(*team),
                _ => None,
            });
        match (team, seats.as_slice()) {
            (Some(team), seats) => seats.iter().find(|proof| proof.seat.team == team).cloned(),
            (None, [proof]) => Some(proof.clone()),
            _ => None,
        }
    }

    pub fn reset(&self, old: &str, new: String) {
        let mut known = self.confirmed.borrow_mut();
        if let Some(mut seats) = known.remove(old) {
            for proof in &mut seats {
                proof.window = 0;
            }
            known.insert(new, seats);
        }
    }

    pub fn removed(&self, team: &str, member: Option<&str>) {
        for seats in self.confirmed.borrow_mut().values_mut() {
            seats.retain(|proof| {
                proof.seat.team != team || member.is_some_and(|id| proof.seat.member != id)
            });
        }
    }

    pub fn moved(&self, team: &str, member: &str) {
        for proof in self.confirmed.borrow_mut().values_mut().flatten() {
            if proof.seat.team == team && proof.seat.member == member {
                proof.window = 0;
            }
        }
    }
}

pub(super) fn observed_seats(output: &Value) -> impl Iterator<Item = Seat> + '_ {
    let direct = std::iter::once(output);
    let contexts = output["result"]["contexts"]
        .as_array()
        .into_iter()
        .flatten();
    direct.chain(contexts).filter_map(|context| {
        let actor = &context["actor"];
        let result = &context["result"];
        let team = actor["team_id"]
            .as_str()
            .or_else(|| result["team_id"].as_str())?;
        let member = actor["member_id"].as_str()?;
        if result["team_id"].as_str().is_some_and(|id| id != team) || result["ended"] == true {
            return None;
        }
        let placement = &result["member_overview"]["members"]
            .as_array()?
            .iter()
            .find(|row| row["member_id"] == member)?["seat"];
        Some(Seat {
            team: team.into(),
            member: member.into(),
            node: placement["node_id"].as_str()?.into(),
            pane: placement["pane_id"].as_str()?.into(),
        })
    })
}

pub(super) fn diagnostic(output: &Value) -> Option<String> {
    if output["status"] == 0 {
        return None;
    }
    let report: Value = serde_json::from_str(output["stderr"].as_str()?).ok()?;
    denial(&report).map(str::to_owned)
}

fn denial(report: &Value) -> Option<&str> {
    let relevant = |value: &str| {
        matches!(
            value,
            "member_observation_unavailable"
                | "team_actor_required"
                | "client_member_credential_rejected"
                | "foreground_mismatch"
        )
    };
    report["diagnostic"]["reason"]
        .as_str()
        .filter(|value| relevant(value))
        .or_else(|| report["code"].as_str().filter(|value| relevant(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn seat_evidence_requires_the_caller_in_the_observed_team() {
        let mut context = json!({
            "actor": {"member_id": "self", "team_id": "run:a"},
            "result": {"team_id": "run:a", "member_overview": {"members": [
                {"member_id": "other", "seat": {"node_id": "node", "pane_id": "pane"}}
            ]}}
        });
        assert_eq!(observed_seats(&context).count(), 0);
        context["result"]["member_overview"]["members"][0]["member_id"] = json!("self");
        let seat = observed_seats(&context).next().unwrap();
        let history = SeatHistory::default();
        history.record("conversation".into(), seat.clone(), 10);
        assert!(
            history
                .for_command("other-conversation", &["member", "show"])
                .is_none()
        );
        assert!(
            history
                .for_command("conversation", &["task", "read", "--team", "run:b"])
                .is_none()
        );
        let proof = history
            .for_command("conversation", &["member", "show"])
            .unwrap();
        assert_eq!(
            (proof.window, proof.generation),
            (10, history.generation.get())
        );
        history.restarted();
        assert_ne!(proof.generation, history.generation.get());
        history.reset("conversation", "cleared".into());
        assert_eq!(
            history
                .for_command("cleared", &["member", "show"])
                .unwrap()
                .window,
            0
        );
        assert!(
            history
                .for_command("conversation", &["member", "show"])
                .is_none()
        );
    }

    #[test]
    fn observation_refusals_are_read_from_structured_diagnostics() {
        for code in [
            "member_observation_unavailable",
            "team_actor_required",
            "client_member_credential_rejected",
            "foreground_mismatch",
        ] {
            assert_eq!(denial(&json!({"code":code})), Some(code));
        }
        assert_eq!(
            denial(&json!({"code":"other","diagnostic":{"reason":"foreground_mismatch"}})),
            Some("foreground_mismatch")
        );
        assert_eq!(
            denial(&json!({"code":"other","message":"team_actor_required"})),
            None
        );
    }
}
