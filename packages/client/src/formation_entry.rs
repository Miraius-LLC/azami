//! Two-step Formation command entry over the enrolled Worker's connection.

use azami_protocol::{
    FORMATION_ENTRY_CAPABILITY, FORMATION_PREPARATION_HEADER, FORMATION_REPORT_READER_HEADER,
    azami::v1::{
        OpenPreparedReportReader, execute_formation_entry_request::Command,
        execute_formation_entry_response::Result as WireResult,
    },
};

use super::*;
pub use azami_protocol::formation_entry::{Intent, Targets};

pub use azami_protocol::azami::v1::{
    ExecuteFormationEntryRequest, ExecuteFormationEntryResponse, FormationEntryActor,
    PrepareFormationEntryRequest, PrepareFormationEntryResponse, execute_formation_entry_request,
    execute_formation_entry_response,
};

/// A pending command on the issuing server's connection.
pub struct PreparedFormationEntry {
    owner: Client,
    client: WorkerServiceClient<OriginTransport>,
    bearer: HeaderValue,
    proof: HeaderValue,
    response_failed: Arc<AtomicBool>,
    pub scope: PrepareFormationEntryResponse,
    deadline: Instant,
}

/// Reusable only for report pages in this wait's prepared scope.
pub struct PreparedReportReader {
    owner: Client,
    client: WorkerServiceClient<OriginTransport>,
    bearer: HeaderValue,
    reader: HeaderValue,
}

impl Client {
    /// Request a preparation. `None` requires confirmed shared-entry capability absence.
    ///
    /// # Errors
    /// Returns transport, configuration, authentication or compatibility errors.
    pub async fn prepare_formation_entry(
        self,
        request: PrepareFormationEntryRequest,
    ) -> Result<Option<PreparedFormationEntry>, ClientError> {
        let deadline = deadline_after(self.unary_budget)?;
        let (transport, config, bearer) = self.prepare()?;
        let client = WorkerServiceClient::new(transport.clone(), config.clone());
        let options = call_options(&bearer, deadline)?;
        let reply = timeout_at(
            deadline,
            client.prepare_formation_entry_with_options(request, options),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?;
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) if error.code == ErrorCode::Unimplemented => {
                let legacy = HandshakeServiceClient::new(transport, config);
                let (_, peer) = self
                    .negotiate(
                        &legacy,
                        &bearer,
                        deadline,
                        Some(MEMBER_CREDENTIAL_CAPABILITY),
                        None,
                        &[],
                    )
                    .await?;
                if !peer
                    .peer
                    .capabilities
                    .iter()
                    .any(|capability| capability == FORMATION_ENTRY_CAPABILITY)
                {
                    return Ok(None);
                }
                return Err(ClientError::ProtocolIncompatible);
            }
            Err(error) if error.message.as_deref() == Some("formation_outcome_unknown") => {
                return Err(ClientError::OutcomeUnknown);
            }
            Err(error) => return Err(self.classify_run_rpc_error(error)),
        };
        let (headers, scope, _) = reply.into_owned_parts();
        let proof = protected_header(&headers, FORMATION_PREPARATION_HEADER)?;
        if scope.version != 1
            || !scope
                .capabilities
                .iter()
                .any(|capability| capability == FORMATION_ENTRY_CAPABILITY)
            || scope
                .actors
                .iter()
                .any(|actor| actor.team_id.is_empty() || actor.member_id.is_empty())
        {
            return Err(ClientError::ProtocolIncompatible);
        }
        let response_failed = Arc::new(AtomicBool::new(false));
        let transport =
            transport.observe_body(BodyObservation::Error(Arc::clone(&response_failed)));
        let client = WorkerServiceClient::new(transport, config);
        Ok(Some(PreparedFormationEntry {
            owner: self,
            client,
            bearer,
            proof,
            response_failed,
            scope,
            deadline,
        }))
    }
}

impl PreparedFormationEntry {
    /// Dispatch a single prepared command without legacy negotiation or automatic replay.
    ///
    /// # Errors
    /// Returns a typed failure or an unknown outcome after a possible write.
    pub async fn execute(self, command: Command) -> Result<WireResult, ClientError> {
        let (_, result) = self.send(command).await?;
        Ok(result)
    }

    /// Exchange a wait preparation for its scoped page reader.
    ///
    /// # Errors
    /// Returns a read or compatibility failure if the issuer cannot open the reader.
    pub async fn open_report_reader(self) -> Result<PreparedReportReader, ClientError> {
        let (headers, result) = self
            .send(Command::from(OpenPreparedReportReader::default()))
            .await?;
        if !matches!(result, WireResult::ReportReader(_)) {
            return Err(ClientError::ProtocolIncompatible);
        }
        let reader = protected_header(&headers, FORMATION_REPORT_READER_HEADER)?;
        Ok(PreparedReportReader {
            owner: self.owner,
            client: self.client,
            bearer: self.bearer,
            reader,
        })
    }

    async fn send(&self, command: Command) -> Result<(http::HeaderMap, WireResult), ClientError> {
        let write = matches!(command, Command::CreateTask(_) | Command::WriteTask(_));
        let options = call_options(&self.bearer, self.deadline)?
            .with_header(FORMATION_PREPARATION_HEADER, self.proof.clone());
        let response = timeout_at(
            self.deadline,
            self.client.execute_formation_entry_with_options(
                ExecuteFormationEntryRequest {
                    command: Some(command),
                    ..Default::default()
                },
                options,
            ),
        )
        .await
        .map_err(|_| {
            if write {
                ClientError::OutcomeUnknown
            } else {
                ClientError::DeadlineExceeded
            }
        })?
        .map_err(|error| {
            if error.message.as_deref() == Some("formation_outcome_unknown") {
                return ClientError::OutcomeUnknown;
            }
            if write
                && error.code == ErrorCode::Internal
                && self.response_failed.load(Ordering::Relaxed)
            {
                return ClientError::OutcomeUnknown;
            }
            let unsent = connect_failed_before_dispatch(&error);
            let failure = self.owner.classify_run_rpc_error(error);
            if write
                && !unsent
                && failure.retry_safe()
                && !matches!(failure, ClientError::DeadlineExceeded)
            {
                ClientError::OutcomeUnknown
            } else {
                failure
            }
        })?;
        let (headers, body, _) = response.into_owned_parts();
        let result = body.result.ok_or(if write {
            ClientError::OutcomeUnknown
        } else {
            ClientError::ProtocolIncompatible
        })?;
        Ok((headers, result))
    }
}

impl PreparedReportReader {
    /// Read one page using only the pinned report authority.
    ///
    /// # Errors
    /// Returns a typed read failure. The caller may renew for the original seat.
    pub async fn read(
        &self,
        request: ListAssignmentReportsRequest,
    ) -> Result<ListAssignmentReportsResponse, ClientError> {
        let deadline = deadline_after(self.owner.unary_budget)?;
        let options = call_options(&self.bearer, deadline)?
            .with_header(FORMATION_REPORT_READER_HEADER, self.reader.clone());
        let response = timeout_at(
            deadline,
            self.client.execute_formation_entry_with_options(
                ExecuteFormationEntryRequest {
                    command: Some(Command::from(request)),
                    ..Default::default()
                },
                options,
            ),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(|error| {
            if error.message.as_deref() == Some("formation_preparation_rejected") {
                ClientError::MemberCredentialRejected
            } else {
                self.owner.classify_run_rpc_error(error)
            }
        })?
        .into_owned();
        match response.result {
            Some(WireResult::TaskReports(page)) => Ok(*page),
            _ => Err(ClientError::ProtocolIncompatible),
        }
    }
}

fn protected_header(
    headers: &http::HeaderMap,
    name: &'static str,
) -> Result<HeaderValue, ClientError> {
    let mut value = headers
        .get(name)
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or(ClientError::ProtocolIncompatible)?;
    value.set_sensitive(true);
    Ok(value)
}
