//! Herdr pane setup and the shared Team check for host-specific scenes.

use std::{
    io,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use azami_e2e::{
    Member, Result, World,
    counts::{MEMBER_WINDOWS, TEAM_WINDOWS},
    providers::Provider,
    team::{Seat, TeamCheck, assert_team_alive},
    trace::Signal,
    world::{AgentMode, formation::starts_team},
};
use serde_json::Value;

use crate::real::Session;

const MEMBER_ROLES: [&str; MEMBER_WINDOWS] = ["first", "second"];

pub(super) struct TeamPanes {
    pub(super) lead: Window,
    pub(super) members: [Window; MEMBER_WINDOWS],
}

pub(super) struct FormedTeam {
    pub(super) id: String,
    pub(super) members: [String; MEMBER_WINDOWS],
}

impl TeamPanes {
    pub(super) async fn capture(&mut self, world: &World, host: &Session, team: &FormedTeam) {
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
                String::from_utf8_lossy_owned(output.stdout),
                String::from_utf8_lossy_owned(output.stderr),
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

    pub(super) fn labels(&self) -> [&str; TEAM_WINDOWS] {
        [
            &self.lead.label,
            &self.members[0].label,
            &self.members[1].label,
        ]
    }

    pub(super) async fn await_windows(&mut self) -> Result<()> {
        let labels = [
            self.lead.label.as_str(),
            self.members[0].label.as_str(),
            self.members[1].label.as_str(),
        ];
        self.lead.member.await_target_labels(&labels).await
    }

    pub(super) async fn await_restored_windows(&mut self, team: &FormedTeam) -> Result<()> {
        self.await_restored(team, true).await
    }

    /// Wait until every window has its own seat again. Listing a window does not show that.
    pub(super) async fn await_seats(&mut self, team: &FormedTeam) -> Result<()> {
        self.await_restored(team, false).await
    }

    async fn await_restored(&mut self, team: &FormedTeam, allow_unseated: bool) -> Result<()> {
        use tokio::time::{Instant, timeout_at};

        let signal = Signal::begin("restored Herdr windows");
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut interval = tokio::time::interval(Duration::from_millis(25));
        let mut waiting = self.labels().map(str::to_owned).to_vec();
        let result = timeout_at(deadline, async {
            loop {
                let mut pending = Vec::new();
                for (index, window) in std::iter::once(&mut self.lead)
                    .chain(&mut self.members)
                    .enumerate()
                {
                    let (member, role) = index.checked_sub(1).map_or(("lead", "lead"), |i| {
                        (team.members[i].as_str(), MEMBER_ROLES[i])
                    });
                    if !window
                        .restored(&team.id, member, role, allow_unseated && index != 0)
                        .await?
                    {
                        pending.push(window.label.clone());
                    }
                }
                waiting = pending;
                if waiting.is_empty() {
                    return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(());
                }
                interval.tick().await;
            }
        })
        .await;
        match result {
            Ok(Ok(())) => {
                signal.seen("the seats or windows are usable");
                Ok(())
            }
            Ok(Err(error)) => Err(error),
            Err(_) => {
                signal.missing();
                Err(io::Error::other(format!(
                    "restored Herdr window deadline; waiting for {waiting:?}"
                ))
                .into())
            }
        }
    }

    pub(super) async fn start(
        world: &World,
        host: &Session,
        prefix: &str,
        first: &Provider,
        second: &Provider,
    ) -> Result<Self> {
        Self::start_with_first_input(world, host, prefix, first, second, false).await
    }

    pub(super) async fn start_with_first_input(
        world: &World,
        host: &Session,
        prefix: &str,
        first: &Provider,
        second: &Provider,
        direct_first: bool,
    ) -> Result<Self> {
        let lead = host.workspace_pane(world.root()).await?;
        let first_member = split(host, &lead).await?;
        let second_member = split(host, &first_member).await?;
        let lead = Window::start(world, host, first, &format!("{prefix}-a"), &lead).await?;
        let first_member = Window::start_mode(
            world,
            host,
            second,
            &format!("{prefix}-b"),
            &first_member,
            direct_first,
        )
        .await?;
        let second_member =
            Window::start(world, host, second, &format!("{prefix}-c"), &second_member).await?;
        Ok(Self {
            lead,
            members: [first_member, second_member],
        })
    }

    pub(super) async fn form(&mut self, name: &str) -> Result<FormedTeam> {
        self.form_as(name, MEMBER_ROLES).await
    }

    pub(super) async fn form_as(
        &mut self,
        name: &str,
        roles: [&str; MEMBER_WINDOWS],
    ) -> Result<FormedTeam> {
        let team = starts_team(&mut self.lead.member, name).await?;
        let mut members = [String::new(), String::new()];
        for ((window, role), member_id) in self.members.iter().zip(roles).zip(&mut members) {
            if self.lead.member.agent_mode() == AgentMode::Substitute {
                self.lead
                    .member
                    .await_adapter_seating_target(&window.pane)
                    .await?;
            }
            let selection = format!("{role}@{}", window.label);
            let seating = Signal::begin(format!("Herdr Member seating in {name}: {selection}"));
            let added = self
                .lead
                .member
                .invoke(
                    &["member", "add", "--team", &team, "--new-role", &selection],
                    None,
                )
                .await
                .inspect_err(|_| seating.missing())?;
            *member_id = added["result"]["added"][0]["member_id"]
                .as_str()
                .ok_or_else(|| {
                    io::Error::other(format!("member add omitted the new Member ID: {added}"))
                })?
                .to_owned();
            seating.seen("member add returned the new Member ID");
        }
        Ok(FormedTeam { id: team, members })
    }

    pub(super) fn into_members(self) -> [Member; TEAM_WINDOWS] {
        let [first, second] = self.members;
        [self.lead.member, first.member, second.member]
    }

    pub(super) async fn check(
        &mut self,
        team: &FormedTeam,
        other: &Self,
        other_team: Option<&FormedTeam>,
        previous: &[&str],
        foreign_inputs: &[&str],
    ) -> Result<()> {
        self.check_roles(
            team,
            Some(other),
            other_team,
            previous,
            foreign_inputs,
            MEMBER_ROLES,
        )
        .await
    }

    pub(super) async fn check_roles(
        &mut self,
        team: &FormedTeam,
        other: Option<&Self>,
        other_team: Option<&FormedTeam>,
        previous: &[&str],
        foreign_inputs: &[&str],
        roles: [&str; MEMBER_WINDOWS],
    ) -> Result<()> {
        let [first, second] = &mut self.members;
        let other_windows = other.map(|other| {
            [
                &other.lead.member,
                &other.members[0].member,
                &other.members[1].member,
            ]
        });
        let other_teams: Vec<_> = other_team
            .into_iter()
            .map(|team| team.id.as_str())
            .collect();
        let mut check = TeamCheck::new(&team.id);
        check.other_windows = other_windows
            .as_ref()
            .map_or(&[], |windows| windows.as_slice());
        check.other_teams = &other_teams;
        check.previous_teams = previous;
        check.foreign_inputs = foreign_inputs;
        assert_team_alive(
            check,
            [
                Seat::new("lead", "lead", &mut self.lead.member),
                Seat::new(&team.members[0], roles[0], &mut first.member),
                Seat::new(&team.members[1], roles[1], &mut second.member),
            ],
        )
        .await
    }

    pub(super) async fn check_alone(&mut self, team: &FormedTeam) -> Result<()> {
        self.check_roles(team, None, None, &[], &[], MEMBER_ROLES)
            .await
    }

    pub(super) async fn dissolve(&mut self, team: &str) -> Result<()> {
        self.lead
            .member
            .invoke(&["team", "close", team], None)
            .await?;
        Ok(())
    }

    pub(super) async fn close(self, host: &Session) -> Result<()> {
        for window in self.members.into_iter().chain([self.lead]) {
            host.invoke(&["pane", "close", &window.pane]).await?;
            window.member.stop().await?;
        }
        Ok(())
    }

    pub(super) async fn resume(
        self,
        world: &World,
        host: &Session,
        snapshot: &Value,
        [lead_provider, member_provider]: [&Provider; 2],
        round: usize,
    ) -> Result<Self> {
        let [first, second] = self.members;
        Ok(Self {
            lead: self
                .lead
                .resume(world, host, snapshot, lead_provider, round)
                .await?,
            members: [
                first
                    .resume(world, host, snapshot, member_provider, round)
                    .await?,
                second
                    .resume(world, host, snapshot, member_provider, round)
                    .await?,
            ],
        })
    }
}

pub(super) struct Window {
    pub(super) pane: String,
    pub(super) label: String,
    pub(super) member: Member,
}

impl Window {
    async fn restored(
        &mut self,
        team: &str,
        member: &str,
        role: &str,
        allow_unseated: bool,
    ) -> Result<bool> {
        let show = self
            .member
            .cli_response(&["member", "show", "--team", team], None)
            .await?;
        if show["status"] == 0 {
            let body: Value = serde_json::from_str(show["stdout"].as_str().unwrap_or_default())?;
            return Ok(body["result"]["contexts"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|context| {
                    context["actor"]["team_id"] == team
                        && context["actor"]["member_id"] == member
                        && context["result"]["member_overview"]["members"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|row| {
                                row["member_id"] == member
                                    && row["role_id"] == role
                                    && row["seat"]["pane_id"].is_string()
                            })
                }));
        }
        if !allow_unseated {
            return Ok(false);
        }
        let panes = self.member.cli_response(&["pane", "list"], None).await?;
        if panes["status"] != 0 {
            return Ok(false);
        }
        let body: Value = serde_json::from_str(panes["stdout"].as_str().unwrap_or_default())?;
        Ok(body["result"]["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|target| {
                target["target_id"] == self.pane
                    && target["label"] == self.label
                    && (target["seating"]["status"] == "ready" || target["is_self"] == true)
            }))
    }

    pub(super) async fn start(
        world: &World,
        host: &Session,
        provider: &Provider,
        name: &str,
        pane: &str,
    ) -> Result<Self> {
        Self::start_mode(world, host, provider, name, pane, false).await
    }

    async fn start_mode(
        world: &World,
        host: &Session,
        provider: &Provider,
        name: &str,
        pane: &str,
        direct: bool,
    ) -> Result<Self> {
        host.invoke(&["pane", "rename", pane, name]).await?;
        let member = if world.agents() == azami_e2e::world::AgentMode::Real {
            let shared_codex = direct && provider.terminal_agent() == "codex";
            host.start_real_member_using(world, provider, name, pane, direct, shared_codex)
                .await?
        } else {
            host.start_member(world, provider, name, pane).await?
        };
        Ok(Self {
            pane: pane.into(),
            label: name.into(),
            member,
        })
    }

    async fn resume(
        self,
        world: &World,
        host: &Session,
        snapshot: &Value,
        provider: &Provider,
        round: usize,
    ) -> Result<Self> {
        let restored = Signal::begin(format!("Herdr restored pane process: {}", self.label));
        let pane = snapshot["result"]["panes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|pane| pane["label"] == self.label)
            .and_then(|pane| pane["pane_id"].as_str())
            .ok_or_else(|| {
                io::Error::other(format!("Herdr did not restore pane {}", self.label))
            })?;
        let session = self
            .member
            .session_id()
            .ok_or_else(|| io::Error::other("fixture pane had no conversation to resume"))?;
        let process = host
            .restored_process(pane, session)
            .await
            .inspect_err(|_| restored.missing())?;
        if process["result"]["process_info"]["pane_id"] != pane
            || process["result"]["process_info"]["shell_pid"]
                .as_u64()
                .is_none()
        {
            restored.missing();
            return Err(io::Error::other(format!(
                "Herdr did not report a shell for {pane}: {process}"
            ))
            .into());
        }
        restored.seen("Herdr process-info returned the restored pane and its shell");
        let member = host
            .resume_member(
                world,
                provider,
                &format!("{}-{round}", self.label),
                pane,
                session,
            )
            .await?;
        Ok(Self {
            pane: pane.to_owned(),
            label: self.label,
            member,
        })
    }
}

pub(super) async fn split(host: &Session, pane: &str) -> Result<String> {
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
