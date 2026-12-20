use azami_cli::{
    Failure, enrolled_create_id, enrolled_create_source, lookup_enrolled_create,
    read_enrolled_panes, submit_enrolled_create,
};
use azami_client::{
    Client, ClientError, ReadPickerViewResponse, SeatAdd, SeatTarget, StartRunResponse,
    WorkerCreateSource,
};

use super::Intent;
use crate::{MemberConfiguration, configured_member_binding, enrolled_worker_client};
use azami_plugin::{
    TargetId,
    picker::{PickerError, Team},
};

pub(super) struct Enrolled {
    client: Client,
    pane: String,
    session: String,
}

pub(super) struct Unconfirmed {
    pub(super) command: String,
    source: WorkerCreateSource,
    client: Client,
}

pub(super) enum Outcome {
    Created(Team),
    Unknown(Box<Unconfirmed>),
}

impl Enrolled {
    #[cfg(test)]
    pub(super) fn fixture(client: Client, pane: &str, session: &str) -> Self {
        Self {
            client,
            pane: pane.into(),
            session: session.into(),
        }
    }

    pub(super) async fn connect(pane: String) -> Result<Self, Failure> {
        let configuration = MemberConfiguration::for_pane(TargetId(pane))?;
        let settings = configuration.resolve()?;
        let (_, binding) = configured_member_binding(&configuration, &settings, &mut None).await?;
        let client = enrolled_worker_client(
            &binding.origin,
            settings.non_replayable_unary_deadline_ms().get(),
        )?;
        Ok(Self {
            client,
            pane: binding.pane.0,
            session: binding.session.0,
        })
    }

    pub(super) async fn panes(&self) -> Result<ReadPickerViewResponse, ClientError> {
        let source = enrolled_create_source((&self.pane, &self.session), &())
            .map_err(|_| ClientError::InvalidConfiguration)?;
        read_enrolled_panes(&self.client, &source).await
    }

    pub(super) fn is_source(&self, binding: &super::Binding) -> bool {
        binding.pane == self.pane && binding.session == self.session
    }

    pub(super) async fn confirm(&self, intent: Intent) -> Result<Outcome, ClientError> {
        let formation_toml = intent.formation;
        let mut source = enrolled_create_source(
            (&self.pane, &self.session),
            &(&intent.name, &formation_toml, &intent.seats, true),
        )
        .map_err(|_| ClientError::InvalidConfiguration)?;
        source.coordinator_guide = true;
        let command = enrolled_create_id();
        let seats = intent
            .seats
            .into_iter()
            .map(|seat| SeatAdd {
                role_id: seat.role,
                member_id: seat.member,
                target: SeatTarget {
                    node_id: seat.binding.node,
                    pane_id: seat.binding.pane,
                    session_id: seat.binding.session,
                    binding_revision: seat.binding.revision,
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .collect();
        match submit_enrolled_create(
            &self.client,
            source.clone(),
            &command,
            &intent.name,
            formation_toml,
            seats,
        )
        .await
        {
            Ok(result) => Ok(Outcome::Created(team(result))),
            Err(
                ClientError::OutcomeUnknown
                | ClientError::DeadlineExceeded
                | ClientError::Unavailable
                | ClientError::ServerErrorUnknown,
            ) => Ok(Outcome::Unknown(Box::new(Unconfirmed {
                command,
                source,
                client: self.client.clone(),
            }))),
            Err(error) => Err(error),
        }
    }
}

impl Unconfirmed {
    pub(super) async fn lookup(&self) -> Option<Team> {
        lookup_enrolled_create(&self.client, &self.source, &self.command)
            .await
            .ok()
            .flatten()
            .map(team)
    }
}

fn team(result: StartRunResponse) -> Team {
    Team {
        id: result.run_id,
        name: Some(result.team_name),
    }
}

pub(super) fn refusal(error: ClientError) -> PickerError {
    match error.code() {
        "team_name_conflict" => PickerError::TeamNameConflict,
        "target_session_ineligible" | "seating_plan_stale" => PickerError::SeatingChanged,
        "run_actor_required"
        | "client_authentication_failed"
        | "client_member_credential_rejected" => PickerError::CreateDenied,
        "client_protocol_incompatible" => PickerError::ProtocolIncompatible,
        "client_unavailable" | "client_deadline_exceeded" => PickerError::CreateConnectionFailed,
        "ledger_contains_secret" => PickerError::LedgerContainsSecret,
        _ => PickerError::CreateRefused,
    }
}
