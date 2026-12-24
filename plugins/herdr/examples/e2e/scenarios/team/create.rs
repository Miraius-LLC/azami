//! Form and reform Teams in panes created by a real, isolated terminal host.

use std::{
    io,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use azami_e2e::{
    Member, Result, World,
    counts::{MEMBER_WINDOWS, REBUILD_ROUNDS, TEAM_WINDOWS},
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    world::formation::starts_team,
};
use serde_json::Value;

use crate::real::Session;

const MEMBER_ROLES: [&str; MEMBER_WINDOWS] = ["first", "second"];

const OLD_MESSAGE: &str = "Message recorded before the Herdr panes were replaced.";

pub(super) async fn run(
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
                main.verify_name_conflict(&team).await?;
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

struct TeamPanes {
    lead: Window,
    members: [Window; MEMBER_WINDOWS],
}

struct FormedTeam {
    id: String,
    members: [String; MEMBER_WINDOWS],
}

impl TeamPanes {
    async fn capture(&mut self, world: &World, host: &Session, team: &FormedTeam) {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let limit = tokio::time::Instant::now() + Duration::from_secs(2);
        let azami_panes = self.lead.member.invoke(&["pane", "list"], None);
        let team_selector = ["member", "list", &team.id];
        let worker_seats = self.members[1].member.invoke(&team_selector, None);
        let worker_status = async {
            let output = world
                .cli()?
                .args(["--json", "node", "show"])
                .output()
                .await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((
                output.status,
                String::from_utf8_lossy(&output.stdout).into_owned(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            ))
        };
        let (herdr, panes, seats, node) = tokio::join!(
            tokio::time::timeout_at(limit, host.invoke(&["pane", "list"])),
            tokio::time::timeout_at(limit, azami_panes),
            tokio::time::timeout_at(limit, worker_seats),
            tokio::time::timeout_at(limit, worker_status),
        );
        eprintln!("Herdr panes at {timestamp}: {herdr:?}");
        eprintln!("Azami pane inventory at {timestamp}: {panes:?}");
        eprintln!("Worker seat observations at {timestamp}: {seats:?}");
        eprintln!("Worker status at {timestamp}: {node:?}");
    }

    fn labels(&self) -> [&str; TEAM_WINDOWS] {
        [
            &self.lead.label,
            &self.members[0].label,
            &self.members[1].label,
        ]
    }

    async fn await_windows(&mut self) -> Result<()> {
        let labels = [
            self.lead.label.as_str(),
            self.members[0].label.as_str(),
            self.members[1].label.as_str(),
        ];
        self.lead.member.await_target_labels(&labels).await
    }

    async fn start(
        world: &World,
        host: &Session,
        prefix: &str,
        first: &Provider,
        second: &Provider,
    ) -> Result<Self> {
        let lead = host.workspace_pane(world.root()).await?;
        let first_member = split(host, &lead).await?;
        let second_member = split(host, &first_member).await?;
        let lead = Window::start(world, host, first, &format!("{prefix}-a"), &lead).await?;
        let first_member =
            Window::start(world, host, second, &format!("{prefix}-b"), &first_member).await?;
        let second_member =
            Window::start(world, host, first, &format!("{prefix}-c"), &second_member).await?;
        Ok(Self {
            lead,
            members: [first_member, second_member],
        })
    }

    async fn form(&mut self, name: &str) -> Result<FormedTeam> {
        let team = starts_team(&mut self.lead.member, name).await?;
        let mut members = [String::new(), String::new()];
        for ((window, role), member_id) in self.members.iter().zip(MEMBER_ROLES).zip(&mut members) {
            let selection = format!("{role}@{}", window.label);
            let added = self
                .lead
                .member
                .invoke(
                    &["member", "add", "--team", &team, "--new-role", &selection],
                    None,
                )
                .await?;
            *member_id = added["result"]["added"][0]["member_id"]
                .as_str()
                .ok_or_else(|| {
                    io::Error::other(format!("member add omitted the new Member ID: {added}"))
                })?
                .to_owned();
        }
        Ok(FormedTeam { id: team, members })
    }

    async fn check(
        &mut self,
        team: &FormedTeam,
        other: &Self,
        other_team: Option<&FormedTeam>,
        previous: &[&str],
        foreign_inputs: &[&str],
    ) -> Result<()> {
        let [first, second] = &mut self.members;
        let other_windows = [
            &other.lead.member,
            &other.members[0].member,
            &other.members[1].member,
        ];
        let other_teams: Vec<_> = other_team
            .into_iter()
            .map(|team| team.id.as_str())
            .collect();
        let mut check = TeamCheck::new(&team.id);
        check.other_windows = &other_windows;
        check.other_teams = &other_teams;
        check.previous_teams = previous;
        check.foreign_inputs = foreign_inputs;
        assert_team_alive(
            check,
            [
                Seat::new("lead", "lead", &mut self.lead.member),
                Seat::new(&team.members[0], MEMBER_ROLES[0], &mut first.member),
                Seat::new(&team.members[1], MEMBER_ROLES[1], &mut second.member),
            ],
        )
        .await
    }

    async fn verify_name_conflict(&mut self, team: &FormedTeam) -> Result<()> {
        let summary = format!("Keep {} open during the conflicting Team create", team.id);
        let recipient = format!("id={}", team.members[0]);
        let task = self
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
        self.members[0]
            .member
            .conversation_shows_once(&summary)
            .await?;
        expect_rejection(
            &mut self.lead.member,
            &["team", "create", "reform"],
            "team_create_window_seated",
        )
        .await?;
        let listed = self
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
        self.members[0]
            .member
            .invoke(
                &["task", "write", id, "--team", &team.id, "--kind", "result"],
                Some(&result),
            )
            .await?;
        self.lead.member.conversation_shows_once(&result).await?;
        self.lead
            .member
            .invoke(&["task", "close", id, "--team", &team.id], None)
            .await?;
        Ok(())
    }

    async fn dissolve(&mut self, team: &str) -> Result<()> {
        self.lead
            .member
            .invoke(&["team", "close", team], None)
            .await?;
        Ok(())
    }

    async fn close(self, host: &Session) -> Result<()> {
        for window in self.members.into_iter().chain([self.lead]) {
            host.invoke(&["pane", "close", &window.pane]).await?;
            window.member.stop().await?;
        }
        Ok(())
    }
}

struct Window {
    pane: String,
    label: String,
    member: Member,
}

impl Window {
    async fn start(
        world: &World,
        host: &Session,
        provider: &Provider,
        name: &str,
        pane: &str,
    ) -> Result<Self> {
        host.invoke(&["pane", "rename", pane, name]).await?;
        let member = host.start_member(world, provider, name, pane).await?;
        let agent = provider.terminal_agent();
        let session = member
            .session_id()
            .ok_or_else(|| io::Error::other("missing fixture conversation"))?;
        host.invoke(&[
            "pane",
            "report-agent-session",
            pane,
            "--source",
            &format!("herdr:{agent}"),
            "--agent",
            agent,
            "--agent-session-id",
            session,
        ])
        .await?;
        Ok(Self {
            pane: pane.into(),
            label: name.into(),
            member,
        })
    }
}

async fn split(host: &Session, pane: &str) -> Result<String> {
    let response = host
        .invoke(&["pane", "split", pane, "--direction", "right", "--no-focus"])
        .await?;
    let new_pane = &response["result"]["pane"];
    pane_id(new_pane)
        .or_else(|_| pane_id(&response["result"]))
        .map(str::to_owned)
        .map_err(Into::into)
}

fn pane_id(pane: &Value) -> io::Result<&str> {
    pane["pane_id"]
        .as_str()
        .ok_or_else(|| io::Error::other("Herdr response omitted a pane ID"))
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
