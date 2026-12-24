use std::sync::Arc;

use azami_cli::{
    Failure, enrolled_create_id, enrolled_create_source, lookup_enrolled_create,
    read_enrolled_panes, submit_enrolled_create,
};
use azami_client::{
    Client, ClientError, ReadPickerViewResponse, SeatAdd, SeatTarget, StartRunResponse,
    WorkerCreateSource,
};

use super::Intent;
use crate::enrolled_worker_client;
use azami_config::ResolvedSettings;
use azami_plugin::{TargetId, WorkerHost};

#[derive(Clone)]
pub(super) struct Enrolled {
    client: Client,
    node: String,
    host: Arc<dyn WorkerHost>,
    budget: std::time::Duration,
    pane: String,
    session: String,
}

pub(super) struct Unconfirmed {
    pub(super) command: String,
    source: WorkerCreateSource,
}

pub(super) enum Outcome {
    Created {
        result: StartRunResponse,
        lookup: Unconfirmed,
    },
    Unknown(Unconfirmed),
}

impl Enrolled {
    pub(super) fn new(
        pane: String,
        session: &azami_plugin::SessionId,
        host: impl WorkerHost + 'static,
        settings: &ResolvedSettings<'_>,
    ) -> Result<Self, Failure> {
        let origin = settings
            .server_url
            .as_ref()
            .ok_or(Failure::MissingFormationServerOrigin)?;
        let budget = settings.non_replayable_unary_deadline_ms().get();
        let client = enrolled_worker_client(origin.value.as_str(), budget)?;
        Ok(Self {
            client,
            node: String::new(),
            host: Arc::new(host),
            budget: std::time::Duration::from_millis(budget),
            pane,
            session: session.0.clone(),
        })
    }

    pub(super) async fn inspect(mut self) -> Result<Self, Failure> {
        self.node = self
            .client
            .inspect_worker_enrollment()
            .await
            .map_err(Failure::MemberConnection)?
            .node_id;
        Ok(self)
    }

    pub(super) async fn statuses(
        &self,
        origin: &crate::MemberConnectionBinding,
        deadline: tokio::time::Instant,
    ) -> Result<Option<Vec<(azami_cli::MemberArgs, azami_client::ReadRunStatusResponse)>>, Failure>
    {
        crate::formation_entry::picker_statuses(self.client.clone(), &*self.host, origin, deadline)
            .await
    }

    pub(super) async fn panes(&self) -> Result<ReadPickerViewResponse, ClientError> {
        let source = enrolled_create_source((&self.pane, &self.session), &())
            .map_err(|_| ClientError::InvalidConfiguration)?;
        read_enrolled_panes(&self.client, &source).await
    }

    pub(super) fn pane(&self) -> &str {
        &self.pane
    }

    pub(super) fn node(&self) -> &str {
        &self.node
    }

    pub(super) fn member_binding(
        &self,
        settings: &ResolvedSettings<'_>,
    ) -> Option<crate::MemberConnectionBinding> {
        Some(crate::MemberConnectionBinding {
            owned_generation: String::new(),
            origin: settings.server_url.as_ref()?.value.to_string(),
            pane: TargetId(self.pane.clone()),
            session: azami_plugin::SessionId(self.session.clone()),
        })
    }

    pub(super) async fn member_client(
        &self,
        settings: &ResolvedSettings<'_>,
        actor: &azami_cli::MemberArgs,
        binding: &crate::MemberConnectionBinding,
    ) -> Result<Client, Failure> {
        let observed = self
            .member_binding(settings)
            .ok_or(Failure::MissingFormationServerOrigin)?;
        crate::verify_selected_binding(Some(binding), &observed)?;
        crate::formation_member_client(
            settings,
            &*self.host,
            &actor.run,
            &actor.as_member,
            &binding.pane,
            &binding.session,
        )
        .await
    }

    pub(super) async fn seats(
        &self,
    ) -> Result<Vec<azami_client::DiscoveredMemberSeat>, azami_worker::MemberCredentialExchangeError>
    {
        azami_worker::discover_member_seats(
            &*self.host,
            &self.client,
            &TargetId(self.pane.clone()),
            &azami_plugin::SessionId(self.session.clone()),
            self.budget,
        )
        .await
    }

    pub(super) fn is_source(&self, binding: &super::Binding) -> bool {
        self.node == binding.node && binding.pane == self.pane && binding.session == self.session
    }

    pub(super) async fn confirm(&self, intent: Intent) -> Result<Outcome, ClientError> {
        let source = enrolled_create_source(
            (&self.pane, &self.session),
            &(&intent.name, &intent.formation_toml, &intent.seats, true),
        )
        .map_err(|_| ClientError::InvalidConfiguration)?;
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
                    window_id: seat.binding.window_id,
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
            intent.formation_toml,
            seats,
            &intent.communication,
        )
        .await
        {
            Ok(result) => Ok(Outcome::Created {
                result,
                lookup: Unconfirmed { command, source },
            }),
            Err(
                ClientError::OutcomeUnknown
                | ClientError::DeadlineExceeded
                | ClientError::Unavailable
                | ClientError::ServerErrorUnknown,
            ) => Ok(Outcome::Unknown(Unconfirmed { command, source })),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn lookup(&self, pending: &Unconfirmed) -> Option<StartRunResponse> {
        lookup_enrolled_create(&self.client, &pending.source, &pending.command)
            .await
            .ok()
            .flatten()
    }
}

pub(super) fn refusal(error: ClientError) -> &'static str {
    match error.code() {
        "team_name_conflict" => "herdr-picker-create-name-conflict",
        "target_session_ineligible" | "seating_plan_stale" => "herdr-picker-create-changed",
        "run_actor_required"
        | "client_authentication_failed"
        | "client_member_credential_rejected" => "herdr-picker-create-denied",
        "client_protocol_incompatible" => "herdr-picker-incompatible",
        "client_unavailable" | "client_deadline_exceeded" => "herdr-picker-create-connection",
        "ledger_contains_secret" => "herdr-picker-secret",
        _ => "herdr-picker-create-refused",
    }
}
