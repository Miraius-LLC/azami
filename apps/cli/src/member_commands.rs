//! Normalize public membership batches into one internal seating operation.
use clap::Args;

use crate::{
    Failure, MemberArgs, RunSubcommand,
    formation::{MemberAddition, ReseatSelection},
};

#[derive(Args)]
pub struct MembershipContext {
    #[command(flatten)]
    actor: MemberArgs,
    /// Use the owning Operator rather than a verified local seat.
    #[arg(long)]
    operator: bool,
    /// Reuse this ID only for the same complete batch.
    #[arg(long)]
    command_id: Option<String>,
}

#[derive(Args)]
pub struct Add {
    #[command(flatten)]
    context: MembershipContext,
    #[arg(value_name = "ROLE@LABEL", required_unless_present_any = ["add", "new_role"])]
    entries: Vec<MemberAddition>,
    #[arg(long, value_name = "ROLE@LABEL", num_args = 1.., action = clap::ArgAction::Append)]
    add: Vec<MemberAddition>,
    /// Create a new Role and seat its first Member. Repeat for each ROLE@LABEL.
    #[arg(long, value_name = "ROLE@LABEL", conflicts_with_all = ["entries", "add"])]
    new_role: Vec<MemberAddition>,
}

#[derive(Args)]
pub struct Delete {
    #[command(flatten)]
    context: MembershipContext,
    #[arg(value_name = "MEMBER", required_unless_present = "member")]
    entries: Vec<String>,
    #[arg(long, value_name = "MEMBER", num_args = 1.., action = clap::ArgAction::Append)]
    member: Vec<String>,
}

#[derive(Args)]
pub struct Move {
    #[command(flatten)]
    context: MembershipContext,
    /// Member and optional destination pane, or Members to pair with repeated --role.
    #[arg(value_name = "MEMBER", required = true)]
    targets: Vec<String>,
    /// Destination Role. Repeat once per Member, in the same order.
    #[arg(long, value_name = "ROLE")]
    role: Vec<String>,
    /// Open and seat a fresh Claude conversation in an Azami-managed pane.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[arg(long, conflicts_with = "role")]
    fresh: bool,
}

pub struct MoveHere {
    pub team: String,
    pub member: String,
    pub command_id: String,
    pub reconcile: bool,
}

pub struct MoveSeat {
    pub team: String,
    pub member: String,
    pub pane: String,
    pub command_id: String,
    pub reconcile: bool,
}

fn entries<T: PartialEq>(positional: Vec<T>, named: Vec<T>) -> Result<Vec<T>, Failure> {
    if !positional.is_empty() && !named.is_empty() && positional != named {
        return Err(Failure::InvalidArguments);
    }
    Ok(if positional.is_empty() {
        named
    } else {
        positional
    })
}

impl MembershipContext {
    fn command(
        self,
        add: Vec<MemberAddition>,
        vacate: Vec<String>,
        reseat: Vec<ReseatSelection>,
    ) -> RunSubcommand {
        RunSubcommand::Seat {
            run: (!self.actor.run.is_empty()).then_some(self.actor.run),
            as_member: (!self.operator).then(String::new),
            operator: self.operator,
            seats: Vec::new(),
            add,
            vacate,
            reseat,
            command_id: self.command_id,
        }
    }
}

impl Add {
    pub(crate) fn command(self) -> Result<RunSubcommand, Failure> {
        let additions = if self.new_role.is_empty() {
            entries(self.entries, self.add)?
        } else {
            self.new_role
                .into_iter()
                .map(MemberAddition::new_role)
                .collect()
        };
        Ok(self.context.command(additions, vec![], vec![]))
    }
}
impl Delete {
    pub(crate) fn command(self) -> Result<RunSubcommand, Failure> {
        Ok(self
            .context
            .command(vec![], entries(self.entries, self.member)?, vec![]))
    }
}
impl Move {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub fn opens_fresh(&self) -> bool {
        self.fresh
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub fn into_restart(self) -> Result<crate::member_current::RestartArgs, Failure> {
        let [member] = self
            .targets
            .try_into()
            .map_err(|_| Failure::InvalidArguments)?;
        let team = self.context.actor.run;
        let team = (!team.is_empty()).then_some(team);
        let command_id = self.context.command_id;
        if command_id.is_some() && team.is_none() {
            return Err(Failure::InvalidArguments);
        }
        Ok(crate::member_current::RestartArgs {
            member,
            team,
            fresh: command_id.is_none(),
            command_id,
        })
    }

    pub fn moves_here(&self) -> bool {
        self.role.is_empty() && self.targets.len() == 1
    }

    pub(crate) fn moves_role(&self) -> bool {
        !self.role.is_empty()
    }

    pub(crate) fn validate(&self) -> Result<(), Failure> {
        let valid =
            |value: &String| !value.trim().is_empty() && !value.chars().any(char::is_control);
        if self
            .targets
            .iter()
            .chain(&self.role)
            .any(|value| !valid(value))
            || self
                .context
                .command_id
                .as_ref()
                .is_some_and(|id| !valid(id))
            || if self.moves_role() {
                self.role.len() != self.targets.len()
            } else {
                self.context.operator || self.targets.len() > 2
            }
        {
            return Err(Failure::InvalidArguments);
        }
        Ok(())
    }

    pub fn into_seat(self) -> Result<MoveSeat, Failure> {
        let command_id = self.command_id();
        let [member, pane] = self
            .targets
            .try_into()
            .map_err(|_| Failure::InvalidArguments)?;
        Ok(MoveSeat {
            team: self.context.actor.run,
            member,
            pane,
            reconcile: self.context.command_id.is_some(),
            command_id,
        })
    }

    pub fn into_here(self) -> Result<MoveHere, Failure> {
        let command_id = self.command_id();
        let [member] = self
            .targets
            .try_into()
            .map_err(|_| Failure::InvalidArguments)?;
        let team = self.context.actor.run;
        Ok(MoveHere {
            team,
            member,
            reconcile: self.context.command_id.is_some(),
            command_id,
        })
    }

    pub(crate) fn command(self) -> RunSubcommand {
        let roles = self
            .targets
            .into_iter()
            .zip(self.role)
            .map(|(member, role)| ReseatSelection::member_to_role(member, role))
            .collect();
        self.context.command(vec![], vec![], roles)
    }

    fn command_id(&self) -> String {
        self.context
            .command_id
            .clone()
            .unwrap_or_else(|| crate::formation::new_command_id("member-move"))
    }
}
