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
    #[arg(value_name = "ROLE=MEMBER", required_unless_present_any = ["moves", "here", "member"])]
    entries: Vec<ReseatSelection>,
    #[arg(long = "move", value_name = "ROLE=MEMBER", num_args = 1.., action = clap::ArgAction::Append)]
    moves: Vec<ReseatSelection>,
    /// Restore the named coordinator to this registered window.
    #[arg(long, value_name = "MEMBER", conflicts_with_all = ["entries", "moves", "operator"])]
    here: Option<String>,
    /// Move a seated Member to the specified pane.
    #[arg(long, requires = "pane", conflicts_with_all = ["entries", "moves", "here", "operator"])]
    member: Option<String>,
    /// Current destination pane ID on the Member's original Node.
    #[arg(long, requires = "member")]
    pane: Option<String>,
    /// Look up an earlier move without writing to the Ledger.
    #[arg(long, requires = "command_id")]
    reconcile: bool,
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
    pub fn moves_here(&self) -> bool {
        self.here.is_some()
    }

    pub(crate) fn moves_seat(&self) -> bool {
        self.member.is_some()
    }

    pub fn into_seat(self) -> Result<MoveSeat, Failure> {
        let team = self.context.actor.run;
        let member = self
            .member
            .filter(|id| !id.trim().is_empty())
            .ok_or(Failure::InvalidArguments)?;
        let pane = self
            .pane
            .filter(|id| !id.trim().is_empty())
            .ok_or(Failure::InvalidArguments)?;
        if self.reconcile && !team.strip_prefix("run:").is_some_and(|id| !id.is_empty()) {
            return Err(Failure::InvalidArguments);
        }
        Ok(MoveSeat {
            team,
            member,
            pane,
            command_id: self
                .context
                .command_id
                .unwrap_or_else(|| crate::formation::new_command_id("member-move")),
            reconcile: self.reconcile,
        })
    }

    pub fn into_here(self) -> Result<MoveHere, Failure> {
        let member = self.here.ok_or(Failure::InvalidArguments)?;
        let team = self.context.actor.run;
        if !team.strip_prefix("run:").is_some_and(|id| !id.is_empty()) {
            return Err(Failure::InvalidArguments);
        }
        Ok(MoveHere {
            team,
            member,
            command_id: self
                .context
                .command_id
                .unwrap_or_else(|| crate::formation::new_command_id("member-move")),
            reconcile: self.reconcile,
        })
    }

    pub(crate) fn command(self) -> Result<RunSubcommand, Failure> {
        if self.reconcile {
            return Err(Failure::InvalidArguments);
        }
        Ok(self
            .context
            .command(vec![], vec![], entries(self.entries, self.moves)?))
    }
}
