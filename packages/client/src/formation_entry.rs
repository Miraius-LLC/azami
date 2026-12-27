//! Two-step Formation command entry over the enrolled Worker's connection.

use azami_protocol::{
    FORMATION_ENTRY_CAPABILITY, FORMATION_ISSUER_HEADER, FORMATION_PREPARATION_HEADER,
    FORMATION_REPORT_READER_HEADER, FORMATION_REPORT_READER_TTL_HEADER,
    azami::v1::{
        OpenPreparedReportReader, execute_formation_entry_request::Command,
        execute_formation_entry_response::Result as WireResult, prepare_team_message::Destination,
    },
    formation_entry::{OWNED_PLACEMENT_READ_VERSION, Route},
};

use super::*;
pub use azami_protocol::formation_entry::{
    Intent, LATEST_TASK_REPORT_CAPABILITY, Targets, WAIT_BATCH_CAPABILITY, WAIT_BATCH_SIZE,
    WAIT_HOLD_MS,
};

pub use azami_protocol::azami::v1::{
    ExecuteFormationEntryRequest, ExecuteFormationEntryResponse, FormationEntryActor,
    MessageRecipient, OpenTaskWait, OpenTaskWaitPosition, PrepareFormationEntryRequest,
    PrepareFormationEntryResponse, ReadOpenTaskWait, ReadWaitReportBatch, RebindMember,
    RecipientSelection, WaitReportBatch, WaitReportRejection, WaitReportVisit,
    WaitReportVisitResult, execute_formation_entry_request, execute_formation_entry_response,
    wait_report_visit_result,
};

tokio::task_local! {
    static INVOCATION_DEADLINE: Instant;
}

pub(super) fn placement_read(
    headers: &http::HeaderMap,
    mut scope: PrepareFormationEntryResponse,
) -> Result<Option<FormationEntryActor>, ClientError> {
    if scope.version != OWNED_PLACEMENT_READ_VERSION
        || headers.contains_key(FORMATION_PREPARATION_HEADER)
        || scope.actors.len() > 1
    {
        return Err(ClientError::ProtocolIncompatible);
    }
    Ok(scope.actors.pop())
}

/// Share one absolute deadline across a Formation invocation and its fallback paths.
pub async fn with_invocation_deadline<T>(
    deadline: Instant,
    invocation: impl std::future::Future<Output = T>,
) -> T {
    INVOCATION_DEADLINE.scope(deadline, invocation).await
}

/// Return the deadline selected at the invocation boundary, if any.
#[must_use]
pub fn invocation_deadline() -> Option<Instant> {
    INVOCATION_DEADLINE.try_with(|deadline| *deadline).ok()
}

/// Bound one phase by both its normal budget and the original invocation deadline.
///
/// # Errors
/// Returns a configuration error if the budget cannot be represented.
pub fn deadline_within_invocation(budget: Duration) -> Result<Instant, ClientError> {
    deadline_after(budget)
}

/// A pending command on the issuing server's connection.
pub struct PreparedFormationEntry {
    owner: Client,
    client: WorkerServiceClient<OriginTransport>,
    bearer: HeaderValue,
    proof: HeaderValue,
    issuer: Option<HeaderValue>,
    reconcile_only: bool,
    pub scope: PrepareFormationEntryResponse,
    deadline: Instant,
}

/// Initial wait outcome. Only continuing waits carry a reader.
pub enum ReportWaitStart {
    Match(Box<OpenTaskWait>),
    Reader(Box<PreparedReportReader>, Option<bool>),
}

/// Reusable only for report pages in this wait's prepared scope.
pub struct PreparedReportReader {
    owner: Client,
    client: WorkerServiceClient<OriginTransport>,
    bearer: HeaderValue,
    reader: HeaderValue,
    issuer: Option<HeaderValue>,
    placement_event_id: String,
    target_ids: Vec<String>,
    expires_at: Option<Instant>,
}

/// Verified selection details returned with a preparation refusal.
pub enum SelectionCandidates {
    Ids(Vec<String>),
    Recipients(RecipientSelection),
    Tasks(Vec<azami_protocol::azami::v1::TaskCloseCandidate>),
}

impl Client {
    /// Request a preparation from a matching Formation peer.
    ///
    /// # Errors
    /// Returns transport, configuration, authentication or compatibility errors.
    pub async fn prepare_formation_entry(
        self,
        request: PrepareFormationEntryRequest,
    ) -> Result<Option<PreparedFormationEntry>, ClientError> {
        let deadline = self.formation_entry_deadline()?;
        self.prepare_formation_entry_until_with_candidates(request, deadline, |_| {})
            .await
    }

    /// Capture the deadline shared by all phases of a Formation invocation.
    ///
    /// # Errors
    /// Returns a configuration error if the deadline cannot be represented.
    pub fn formation_entry_deadline(&self) -> Result<Instant, ClientError> {
        deadline_after(self.unary_budget)
    }

    /// Prepare within the caller's deadline and pass authorized selection guidance.
    ///
    /// # Errors
    /// Returns transport, authorization or a classified selection failure.
    pub async fn prepare_formation_entry_until_with_candidates(
        self,
        request: PrepareFormationEntryRequest,
        deadline: Instant,
        mut candidates: impl FnMut(SelectionCandidates) + Send,
    ) -> Result<Option<PreparedFormationEntry>, ClientError> {
        let (transport, config, bearer) = self.prepare()?;
        if request.message_write.as_option().is_some_and(|draft| {
            matches!(draft.destination, Some(Destination::OwnExactMemberId(_)))
        }) {
            let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
            retry_unavailable_with_backoff(deadline, true, async |deadline| {
                self.negotiate(
                    &handshake,
                    &bearer,
                    deadline,
                    Some(HandshakeCapability::ExactMessageRecipient),
                    None,
                    &[MEMBER_CREDENTIAL_CAPABILITY],
                )
                .await
            })
            .await?;
        }
        let client = WorkerServiceClient::new(transport.clone(), config.clone());
        let route = u8::try_from(request.route.to_i32())
            .ok()
            .and_then(Route::from_code);
        let prepares_wait = matches!(route, Some(Route::TaskWait | Route::TaskWaitOpen));
        let reply = self
            .retry_preparation(&bearer, deadline, async |options| {
                client
                    .prepare_formation_entry_with_options(request.clone(), options)
                    .await
            })
            .await
            .map_err(|error| {
                if prepares_wait {
                    wait_preparation_deadline_error(error, deadline)
                } else {
                    error
                }
            })?;
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) if error.code == ErrorCode::Unimplemented => {
                return Err(ClientError::ProtocolIncompatible);
            }
            Err(error) if error.message.as_deref() == Some("formation_outcome_unknown") => {
                return Err(ClientError::OutcomeUnknown);
            }
            Err(error) => {
                if matches!(
                    error.message.as_deref(),
                    Some(
                        "team_name_ambiguous"
                            | "member_selection_ambiguous"
                            | "task_selection_ambiguous"
                            | "message_destination_unavailable"
                    )
                ) {
                    use azami_protocol::azami::v1::{
                        ReadSelectionCandidates, TaskCloseCandidates, TeamNameCandidates,
                    };
                    use buffa::Message as _;
                    if let Some(found) = error.details.iter().find_map(|detail| {
                        use base64::Engine as _;
                        let value = detail.value.as_ref()?;
                        let raw = base64::engine::general_purpose::STANDARD_NO_PAD
                            .decode(value)
                            .or_else(|_| base64::engine::general_purpose::STANDARD.decode(value))
                            .ok()?;
                        match detail.type_url.rsplit('/').next()? {
                            "azami.v1.TeamNameCandidates" => {
                                TeamNameCandidates::decode_from_slice(&raw)
                                    .ok()
                                    .map(|found| SelectionCandidates::Ids(found.team_ids))
                            }
                            "azami.v1.RecipientSelection"
                                if error.message.as_deref()
                                    == Some("message_destination_unavailable") =>
                            {
                                RecipientSelection::decode_from_slice(&raw)
                                    .ok()
                                    .map(SelectionCandidates::Recipients)
                            }
                            "azami.v1.TaskCloseCandidates"
                                if error.message.as_deref() == Some("task_selection_ambiguous") =>
                            {
                                TaskCloseCandidates::decode_from_slice(&raw)
                                    .ok()
                                    .map(|found| SelectionCandidates::Tasks(found.tasks))
                            }
                            "azami.v1.ReadSelectionCandidates" => {
                                ReadSelectionCandidates::decode_from_slice(&raw)
                                    .ok()
                                    .map(|found| SelectionCandidates::Ids(found.ids))
                            }
                            _ => None,
                        }
                    }) {
                        candidates(found);
                    }
                }
                return Err(self.classify_formation_read_error(
                    error,
                    Some(MemberObservationStage::ServerPrepare),
                ));
            }
        };
        let (headers, scope, _) = reply.into_owned_parts();
        self.finish_formation_preparation(
            (transport, config, bearer),
            headers,
            scope,
            deadline,
            request.reconcile_only,
        )
        .map(Some)
    }

    /// Prepare an owned launch request over its enrolled Worker connection.
    /// # Errors
    /// Returns a transport or authorization failure. An owned request has
    /// no legacy credential or operation fallback.
    pub async fn prepare_owned_formation_entry(
        self,
        request: PrepareFormationEntryRequest,
    ) -> Result<PreparedFormationEntry, ClientError> {
        let deadline = self.formation_entry_deadline()?;
        let (transport, config, bearer) = self.prepare()?;
        let client = WorkerServiceClient::new(transport.clone(), config.clone());
        let options = outer_deadline_call_options(&bearer, deadline)?;
        let reply = timeout_at(
            deadline,
            client.prepare_formation_entry_with_options(request, options),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(|error| {
            self.classify_formation_read_error(error, Some(MemberObservationStage::ServerPrepare))
        })?;
        let (headers, scope, _) = reply.into_owned_parts();
        self.finish_formation_preparation(
            (transport, config, bearer),
            headers,
            scope,
            deadline,
            false,
        )
    }

    /// Read the scope of this owned launch without reserving an execution proof.
    ///
    /// # Errors
    /// Returns an error for an unavailable or ambiguous placement or a Server
    /// that does not understand this read.
    pub async fn read_owned_placement(
        &self,
        mut request: PrepareFormationEntryRequest,
    ) -> Result<FormationEntryActor, ClientError> {
        request.version = OWNED_PLACEMENT_READ_VERSION;
        let deadline = self.formation_entry_deadline()?;
        let (transport, config, bearer) = self.prepare()?;
        let client = WorkerServiceClient::new(transport, config);
        let options = outer_deadline_call_options(&bearer, deadline)?;
        let reply = timeout_at(
            deadline,
            client.prepare_formation_entry_with_options(request, options),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(|error| {
            self.classify_formation_read_error(error, Some(MemberObservationStage::ServerPrepare))
        })?;
        let (headers, scope, _) = reply.into_owned_parts();
        placement_read(&headers, scope)?.ok_or(ClientError::ProtocolIncompatible)
    }

    fn finish_formation_preparation(
        self,
        (transport, config, bearer): (OriginTransport, ClientConfig, HeaderValue),
        headers: http::HeaderMap,
        scope: PrepareFormationEntryResponse,
        deadline: Instant,
        reconcile_only: bool,
    ) -> Result<PreparedFormationEntry, ClientError> {
        let proof = protected_header(&headers, FORMATION_PREPARATION_HEADER)?;
        let issuer = formation_issuer(&headers).cloned();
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
        let client = WorkerServiceClient::new(transport, config);
        Ok(PreparedFormationEntry {
            owner: self,
            client,
            bearer,
            proof,
            issuer,
            reconcile_only,
            scope,
            deadline,
        })
    }

    async fn retry_preparation<T>(
        &self,
        bearer: &HeaderValue,
        deadline: Instant,
        mut call: impl AsyncFnMut(CallOptions) -> Result<T, ConnectError>,
    ) -> Result<Result<T, ConnectError>, ClientError> {
        let mut rpc_deadline = None;
        let result = retry_unavailable_with_backoff(deadline, true, async |deadline| {
            let options = outer_deadline_call_options(bearer, deadline)?;
            let reply = timeout_at(deadline, call(options))
                .await
                .map_err(|_| ClientError::DeadlineExceeded)?;
            match reply {
                Err(error) => match self.classify_formation_read_error(
                    error.clone(),
                    Some(MemberObservationStage::ServerPrepare),
                ) {
                    ClientError::DeadlineExceeded => {
                        rpc_deadline = Some(error);
                        Err(ClientError::DeadlineExceeded)
                    }
                    // Preparation cannot dispatch the caller's command.
                    failure @ (ClientError::Unavailable
                    | ClientError::LedgerReaderUnavailable
                    | ClientError::MemberBinding(
                        MemberBindingFailure::ObservationUnavailable(_),
                    )) => Err(failure),
                    _ => Ok(Err(error)),
                },
                reply => Ok(reply),
            }
        })
        .await;
        match (result, rpc_deadline) {
            // A more specific refusal from the retry loop still takes precedence.
            (Err(ClientError::DeadlineExceeded), Some(error)) => Ok(Err(error)),
            (result, _) => result,
        }
    }

    pub(super) fn classify_formation_read_error(
        &self,
        error: ConnectError,
        observation_stage: Option<MemberObservationStage>,
    ) -> ClientError {
        if error.code == ErrorCode::Unavailable
            && error.message.as_deref() == Some(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
        {
            ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(
                observation_stage,
            ))
        } else if transient_connect_failure(&error) || response_interrupted(&error) {
            ClientError::Unavailable
        } else if let Some(cursor) = super::RunRejection::exact(
            &error,
            ErrorCode::InvalidArgument,
            super::RunRejection::TEAM_DIRECTORY_CURSOR,
            2,
        ) {
            cursor
        } else {
            super::team_messages::shared_rejection(&error)
                .unwrap_or_else(|| self.classify_run_rpc_error(error))
        }
    }
}

impl PreparedFormationEntry {
    /// Dispatch a single prepared command without legacy negotiation or automatic replay.
    ///
    /// # Errors
    /// Returns a typed failure or an unknown outcome after a possible write.
    pub async fn execute(self, command: Command) -> Result<WireResult, ClientError> {
        let (_, result) = self.send(command, &mut None).await?;
        Ok(result)
    }

    /// Dispatch one owned operation with no transport replay.
    /// # Errors
    /// A missing reply after a possible Result dispatch is an unknown outcome.
    pub async fn execute_owned(self, command: Command) -> Result<WireResult, ClientError> {
        let write = match command {
            Command::WriteTask(_) => true,
            Command::ListTasks(_) => false,
            _ => return Err(ClientError::ProtocolIncompatible),
        };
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
        .map_err(|error| self.classify_execute_failure(error, write, write, false, None))?;
        let (_, body, _) = response.into_owned_parts();
        body.result.ok_or(if write {
            ClientError::OutcomeUnknown
        } else {
            ClientError::ProtocolIncompatible
        })
    }

    /// Execute a prepared closure or cancellation and retain unresolved input details.
    ///
    /// # Errors
    /// Returns the typed Task completion failure or an unknown write outcome.
    pub async fn execute_task_completion(
        self,
        command: Command,
    ) -> Result<WireResult, super::TaskCompletionError> {
        let mut delivery = None;
        match self.send(command, &mut delivery).await {
            Ok((_, result)) => Ok(result),
            Err(error) => match delivery {
                Some(rejection) => Err(rejection),
                None => Err(error.into()),
            },
        }
    }

    /// Open a reader and optionally return its first all-open snapshot.
    ///
    /// # Errors
    /// Returns typed authority, read or transport failures.
    pub async fn start_report_reader(
        self,
        expected_placement: Option<&str>,
        open_wait: Option<ReadOpenTaskWait>,
    ) -> Result<ReportWaitStart, ClientError> {
        let [actor] = self.scope.actors.as_slice() else {
            return Err(ClientError::ProtocolIncompatible);
        };
        if actor.placement_event_id.is_empty() {
            return Err(ClientError::ProtocolIncompatible);
        }
        if expected_placement.is_some_and(|expected| expected != actor.placement_event_id) {
            return Err(ClientError::MemberCredentialRejected);
        }
        let placement_event_id = actor.placement_event_id.clone();
        // Count from before the open RPC so transit time cannot extend the lifetime.
        let started = Instant::now();
        let read_open = open_wait.is_some();
        let command = open_wait.map_or_else(
            || Command::from(OpenPreparedReportReader::default()),
            Command::from,
        );
        let (headers, result) = self.send(command, &mut None).await?;
        let first = match result {
            WireResult::OpenWait(first) if read_open => {
                if first.report.as_option().is_some() {
                    return Ok(ReportWaitStart::Match(first));
                }
                Some(first.has_open_tasks)
            }
            WireResult::ReportReader(_) if !read_open => None,
            _ => return Err(ClientError::ProtocolIncompatible),
        };
        let reader = protected_header(&headers, FORMATION_REPORT_READER_HEADER)?;
        let expires_at = headers
            .get(FORMATION_REPORT_READER_TTL_HEADER)
            .map(|value| {
                value
                    .to_str()
                    .ok()
                    .and_then(|value| value.parse::<u64>().ok())
                    .filter(|ttl| *ttl > 0)
                    .and_then(|ttl| started.checked_add(Duration::from_millis(ttl)))
                    .ok_or(ClientError::ProtocolIncompatible)
            })
            .transpose()?;
        Ok(ReportWaitStart::Reader(
            Box::new(PreparedReportReader {
                owner: self.owner,
                client: self.client,
                bearer: self.bearer,
                reader,
                issuer: self.issuer,
                placement_event_id,
                target_ids: self.scope.target_ids,
                expires_at,
            }),
            first,
        ))
    }

    async fn send(
        &self,
        command: Command,
        unresolved: &mut Option<super::TaskCompletionError>,
    ) -> Result<(http::HeaderMap, WireResult), ClientError> {
        let report = matches!(command, Command::WriteTask(_));
        let creates_task = matches!(command, Command::CreateTask(_));
        let completion = matches!(
            command,
            Command::CloseTask(_) | Command::CancelTask(_) | Command::ApplySeating(_)
        );
        let message_submit = matches!(command, Command::SubmitMessage(_));
        let opens_wait_reader = matches!(
            command,
            Command::OpenReportReader(_) | Command::ReadOpenWait(_)
        );
        let write = message_submit
            || !self.reconcile_only
                && (report
                    || completion
                    || matches!(
                        &command,
                        Command::CreateTask(_)
                            | Command::RenameTeam(_)
                            | Command::CloseTeam(_)
                            | Command::RebindMember(_)
                    )
                    || matches!(&command, Command::RestartMember(request) if request.fresh));
        let reply = retry_unavailable(self.deadline, async |deadline| {
            let options = if opens_wait_reader {
                outer_deadline_call_options(&self.bearer, deadline)
            } else {
                call_options(&self.bearer, deadline)
            }?
            .with_header(FORMATION_PREPARATION_HEADER, self.proof.clone());
            let result = timeout_at(
                deadline,
                self.client.execute_formation_entry_with_options(
                    ExecuteFormationEntryRequest {
                        command: Some(command.clone()),
                        ..Default::default()
                    },
                    options,
                ),
            )
            .await;
            match result {
                Ok(Err(error)) if ledger_reader_unavailable(&error) => {
                    Err(ClientError::LedgerReaderUnavailable)
                }
                Ok(Err(error)) if transient_connect_failure(&error) => {
                    Err(ClientError::Unavailable)
                }
                Ok(result) => Ok(result),
                Err(_) if write => Err(ClientError::OutcomeUnknown),
                Err(_) => Err(ClientError::DeadlineExceeded),
            }
        })
        .await
        .map_err(|error| {
            if opens_wait_reader {
                wait_preparation_deadline_error(error, self.deadline)
            } else {
                error
            }
        })?;
        let response = reply.map_err(|error| {
            // An explicit observation refusal from Execute proves admission
            // stopped. A missing response still needs reconciliation.
            if write
                && error.code == ErrorCode::Unavailable
                && error.message.as_deref() == Some(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
            {
                return ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(
                    Some(MemberObservationStage::ServerExecute),
                ));
            }
            if let Some(failure) = rejected_proof(&error, self.issuer.as_ref()) {
                return failure;
            }
            if error.message.as_deref() == Some("formation_outcome_unknown") {
                return ClientError::OutcomeUnknown;
            }
            if response_interrupted(&error) {
                return if write {
                    ClientError::OutcomeUnknown
                } else {
                    ClientError::Unavailable
                };
            }
            let unsent = connect_failed_before_dispatch(&error);
            if completion {
                *unresolved = super::completion_failure_detail(&error);
            }
            let failure = if message_submit {
                super::team_messages::shared_rejection(&error)
                    .unwrap_or_else(|| self.owner.classify_rpc_error(error))
            } else if creates_task
                && let Some(rejection) = super::team_messages::shared_rejection(&error)
            {
                rejection
            } else if write {
                self.owner.classify_ledger_write_rpc_error(error, report)
            } else {
                self.owner.classify_formation_read_error(
                    error,
                    Some(MemberObservationStage::ServerExecute),
                )
            };
            // A typed Run rejection is a definite refusal, even if the
            // caller can repeat the command after the lease expires.
            if write
                && !unsent
                && !matches!(failure, ClientError::RunRejected(_))
                && (failure.retry_safe() || failure == ClientError::ServerErrorUnknown)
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
    fn classify_execute_failure(
        &self,
        error: ConnectError,
        write: bool,
        report: bool,
        message_submit: bool,
        unresolved: Option<&mut Option<super::TaskCompletionError>>,
    ) -> ClientError {
        // An explicit observation refusal from Execute proves admission
        // stopped. A missing response still needs reconciliation.
        if write
            && error.code == ErrorCode::Unavailable
            && error.message.as_deref() == Some(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
        {
            return ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(Some(
                MemberObservationStage::ServerExecute,
            )));
        }
        if let Some(failure) = rejected_proof(&error, self.issuer.as_ref()) {
            return failure;
        }
        if error.message.as_deref() == Some("formation_outcome_unknown") {
            return ClientError::OutcomeUnknown;
        }
        if response_interrupted(&error) {
            return if write {
                ClientError::OutcomeUnknown
            } else {
                ClientError::Unavailable
            };
        }
        let unsent = connect_failed_before_dispatch(&error);
        if let Some(unresolved) = unresolved {
            *unresolved = super::completion_failure_detail(&error);
        }
        let failure = if message_submit {
            super::team_messages::shared_rejection(&error)
                .unwrap_or_else(|| self.owner.classify_rpc_error(error))
        } else if write {
            self.owner.classify_ledger_write_rpc_error(error, report)
        } else {
            self.owner
                .classify_formation_read_error(error, Some(MemberObservationStage::ServerExecute))
        };
        // A typed Run rejection is a definite refusal, even if the
        // caller can repeat the command after the lease expires.
        if write
            && !unsent
            && !matches!(failure, ClientError::RunRejected(_))
            && (failure.retry_safe() || failure == ClientError::ServerErrorUnknown)
        {
            ClientError::OutcomeUnknown
        } else {
            failure
        }
    }
}

impl PreparedReportReader {
    /// Canonical Task IDs pinned during preparation.
    pub fn target_ids(&self) -> &[String] {
        &self.target_ids
    }

    /// The committed placement pinned to the lifetime of this reader.
    pub fn placement_event_id(&self) -> &str {
        &self.placement_event_id
    }

    /// Read one page using only the pinned report authority.
    ///
    /// # Errors
    /// Returns a typed read failure. The caller may renew for the original seat.
    pub async fn read(
        &self,
        request: ListAssignmentReportsRequest,
    ) -> Result<ListAssignmentReportsResponse, ClientError> {
        let deadline = deadline_after(self.owner.unary_budget)?;
        match self.read_command(Command::from(request), deadline).await? {
            WireResult::TaskReports(page) => Ok(*page),
            _ => Err(ClientError::ProtocolIncompatible),
        }
    }

    /// Read a wait command under the pinned Report authority.
    /// # Errors
    /// Returns request-wide transport, authority or protocol failures.
    pub async fn read_wait(
        &self,
        mut command: Command,
        deadline: Instant,
    ) -> Result<WireResult, ClientError> {
        let hold_ms = match &mut command {
            Command::ReadWaitBatch(request) => &mut request.hold_ms,
            Command::ReadOpenWait(request) => &mut request.hold_ms,
            Command::ReadTask(_) => {
                return self
                    .read_command(
                        command,
                        deadline.min(deadline_after(self.owner.unary_budget)?),
                    )
                    .await;
            }
            _ => return Err(ClientError::ProtocolIncompatible),
        };
        let hold = Duration::from_millis((*hold_ms).into());
        if hold + Duration::from_millis(100) > self.owner.unary_budget {
            *hold_ms = 0;
        }
        // The invocation deadline cancels the last read. Shortening its hold
        // would cause another snapshot just before the same deadline.
        self.read_command(
            command,
            deadline.min(deadline_after(self.owner.unary_budget)?),
        )
        .await
    }

    async fn read_command(
        &self,
        command: Command,
        deadline: Instant,
    ) -> Result<WireResult, ClientError> {
        let (deadline, timeout_error) = match self.expires_at {
            Some(expiry) if expiry < deadline => {
                (expiry, ClientError::FormationReportReaderExpired)
            }
            _ => (deadline, ClientError::DeadlineExceeded),
        };
        let options = call_options(&self.bearer, deadline)
            .map_err(|_| timeout_error)?
            .with_header(FORMATION_REPORT_READER_HEADER, self.reader.clone());
        timeout_at(
            deadline,
            self.client.execute_formation_entry_with_options(
                ExecuteFormationEntryRequest {
                    command: Some(command),
                    ..Default::default()
                },
                options,
            ),
        )
        .await
        .map_err(|_| timeout_error)?
        .map_err(|error| {
            if error.code == ErrorCode::Unimplemented {
                return ClientError::ProtocolIncompatible;
            }
            if error.code == ErrorCode::DeadlineExceeded && Instant::now() >= deadline {
                return timeout_error;
            }
            rejected_proof(&error, self.issuer.as_ref()).unwrap_or_else(|| {
                self.owner.classify_formation_read_error(
                    error,
                    Some(MemberObservationStage::ServerExecute),
                )
            })
        })?
        .into_owned()
        .result
        .ok_or(ClientError::ProtocolIncompatible)
    }
}

fn outer_deadline_call_options(
    bearer: &HeaderValue,
    deadline: Instant,
) -> Result<CallOptions, ClientError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(ClientError::DeadlineExceeded);
    }
    // Connect rounds its timer down to wire milliseconds. Use only the
    // caller's local timer so an early transport timeout cannot hide the
    // reason already recorded by the retry loop.
    let millis = remaining.as_millis().min(9_999_999_999);
    Ok(CallOptions::default()
        .with_header(AUTHORIZATION, bearer.clone())
        .with_header(connectrpc::codec::header::TIMEOUT_MS, millis.to_string()))
}

// The retry layer returns the local deadline error directly. RPC refusals
// remain inside its successful result until they are classified separately.
fn wait_preparation_deadline_error(error: ClientError, deadline: Instant) -> ClientError {
    match error {
        ClientError::DeadlineExceeded => {
            ClientError::WaitPreparationDeadlineExceeded(deadline.into_std())
        }
        other => other,
    }
}

fn formation_issuer(headers: &http::HeaderMap) -> Option<&HeaderValue> {
    headers.get(FORMATION_ISSUER_HEADER).filter(|value| {
        value.as_bytes().len() == 64 && value.as_bytes().iter().all(u8::is_ascii_hexdigit)
    })
}

fn rejected_proof(error: &ConnectError, original: Option<&HeaderValue>) -> Option<ClientError> {
    if error.code != ErrorCode::PermissionDenied
        || error.message.as_deref() != Some("formation_preparation_rejected")
    {
        return None;
    }
    Some(
        match original.zip(formation_issuer(error.response_headers())) {
            Some((original, current)) if original != current => ClientError::FormationIssuerChanged,
            _ => ClientError::MemberCredentialRejected,
        },
    )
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

/// Classify a per-Task refusal without exposing the existence of the Task.
pub fn wait_report_denied() -> ClientError {
    ClientError::RunRejected(
        RunRejection::from_rpc(&ConnectError::permission_denied(
            "Formation read is not authorized",
        ))
        .expect("known report refusal"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Bytes, http::StatusCode, routing::post};
    use azami_protocol::azami::v1::SubmitReportRequest;

    #[tokio::test]
    async fn unimplemented_shared_prepare_does_not_try_another_rpc() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let paths = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = Arc::clone(&paths);
        let router = Router::new().fallback(move |uri: http::Uri| {
            let observed = Arc::clone(&observed);
            async move {
                observed.lock().unwrap().push(uri.path().to_owned());
                (
                    StatusCode::NOT_IMPLEMENTED,
                    [("content-type", "application/json")],
                    r#"{"code":"unimplemented"}"#,
                )
            }
        });
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client =
            Client::new(&origin, 2_000, Credential::Worker("fixture-worker".into())).unwrap();
        let prepare = "/azami.v1.WorkerService/PrepareFormationEntry";
        for route in [Route::TaskWait, Route::TaskWaitOpen, Route::MessageSent] {
            let result = client
                .clone()
                .prepare_formation_entry(PrepareFormationEntryRequest {
                    route: i32::from(route as u8).into(),
                    ..Default::default()
                })
                .await;
            assert_eq!(
                std::mem::take(&mut *paths.lock().unwrap()),
                [prepare],
                "{route:?}"
            );
            assert!(matches!(result, Err(ClientError::ProtocolIncompatible)));
        }
        server.abort();
    }

    #[tokio::test]
    async fn invalid_prepare_scope_is_classified_by_its_rpc_status() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().route(
            "/azami.v1.WorkerService/PrepareFormationEntry",
            post(|| async {
                (
                    StatusCode::BAD_REQUEST,
                    [("content-type", "application/json")],
                    r#"{"code":"invalid_argument","message":"Invalid Formation command scope"}"#,
                )
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client =
            Client::new(&origin, 2_000, Credential::Worker("fixture-worker".into())).unwrap();
        let error = client
            .prepare_formation_entry(PrepareFormationEntryRequest {
                route: i32::from(Route::MessageSent as u8).into(),
                ..Default::default()
            })
            .await
            .err();
        assert!(
            matches!(error, Some(ClientError::RunRejected(ref rejection)) if rejection.code == "invalid_arguments")
        );
        server.abort();
    }

    #[tokio::test]
    async fn message_submit_keeps_the_write_dispatch_boundary() {
        use axum::{body::Body, response::Response};

        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        let make = |budget| {
            let owner =
                Client::new(&origin, budget, Credential::Worker("fixture-worker".into())).unwrap();
            let (transport, config, bearer) = owner.prepare().unwrap();
            PreparedFormationEntry {
                owner,
                client: WorkerServiceClient::new(transport, config),
                bearer,
                proof: HeaderValue::from_static("fixture-proof"),
                issuer: None,
                reconcile_only: false,
                scope: PrepareFormationEntryResponse::default(),
                deadline: Instant::now() + Duration::from_millis(budget),
            }
        };
        let submit = || Command::SubmitMessage(Box::default());
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&calls);
        let router = Router::new().route(
            "/azami.v1.WorkerService/ExecuteFormationEntry",
            post(move || async move {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    return Response::builder()
                        .status(StatusCode::SERVICE_UNAVAILABLE)
                        .header("content-type", "application/json")
                        .body(Body::from(
                            r#"{"code":"unavailable","message":"ledger_reader_unavailable"}"#,
                        ))
                        .unwrap();
                }
                Response::builder()
                    .header("content-type", "application/proto")
                    .body(Body::empty())
                    .unwrap()
            }),
        );
        let listener = socket.listen(16).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        assert!(matches!(
            make(2_000).execute(submit()).await,
            Err(ClientError::OutcomeUnknown)
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        server.abort();
    }

    #[tokio::test]
    async fn unary_transport_source_preserves_write_outcomes() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let owner =
            Client::new(&origin, 2_000, Credential::Worker("fixture-worker".into())).unwrap();
        let (transport, config, _) = owner.prepare().unwrap();
        let client = WorkerServiceClient::new(transport, config);
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(socket);
            loop {
                let mut line = String::new();
                assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            socket
                .get_mut()
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/proto\r\nContent-Length: 4\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            socket.get_mut().shutdown().await.unwrap();
        });
        let error = tokio::time::timeout(
            Duration::from_secs(2),
            client.execute_formation_entry(ExecuteFormationEntryRequest::default()),
        )
        .await
        .unwrap()
        .unwrap_err();
        server.await.unwrap();
        let errors = [
            #[cfg(target_os = "macos")]
            (
                "TLS + HTTP/2",
                crate::tls::http2_unary_response_reset().await,
            ),
            ("HTTP/1.1", error),
        ];

        for (transport, error) in errors {
            assert!(response_interrupted(&error), "{transport}: {error}");
            for (replay_safe, expected) in [
                (false, ClientError::OutcomeUnknown),
                (true, ClientError::Unavailable),
            ] {
                let mut possibly_committed = false;
                let failure = classify_formation_attempt_failure(
                    Some(error.clone()),
                    replay_safe,
                    Some(&mut possibly_committed),
                    &|_| ClientError::ServerErrorUnknown,
                );
                assert_eq!(failure, expected, "{transport}, replay_safe={replay_safe}");
                assert_eq!(failure.retry_safe(), replay_safe);
                assert!(possibly_committed);
            }
        }

        let not_listening = tokio::net::TcpSocket::new_v4().unwrap();
        not_listening.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let origin = format!("http://{}", not_listening.local_addr().unwrap());
        let owner =
            Client::new(&origin, 2_000, Credential::Worker("fixture-worker".into())).unwrap();
        let (transport, config, _) = owner.prepare().unwrap();
        let client = WorkerServiceClient::new(transport, config);
        let error = client
            .execute_formation_entry(ExecuteFormationEntryRequest::default())
            .await
            .unwrap_err();
        assert!(connect_failed_before_dispatch(&error));

        for (error, replay_safe, expected, retry_safe, committed) in [
            (Some(error), false, ClientError::Unavailable, true, false),
            (None, false, ClientError::OutcomeUnknown, false, true),
            (None, true, ClientError::DeadlineExceeded, true, true),
        ] {
            let mut possibly_committed = false;
            let failure = classify_formation_attempt_failure(
                error,
                replay_safe,
                Some(&mut possibly_committed),
                &|_| ClientError::Unavailable,
            );
            assert_eq!(failure, expected);
            assert_eq!(failure.retry_safe(), retry_safe);
            assert_eq!(possibly_committed, committed);
        }
    }

    #[test]
    fn only_the_authenticated_changed_issuer_can_reopen_a_rejected_preparation() {
        let original = HeaderValue::from_static(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        );
        let replacement = HeaderValue::from_static(
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        );
        let rejection = || ConnectError::permission_denied("formation_preparation_rejected");
        let with_marker = |mut error: ConnectError, issuer| {
            error
                .response_headers_mut()
                .insert(FORMATION_ISSUER_HEADER, issuer);
            error
        };
        assert_eq!(
            rejected_proof(
                &with_marker(rejection(), replacement.clone()),
                Some(&original)
            ),
            Some(ClientError::FormationIssuerChanged)
        );
        for error in [
            rejection(),
            with_marker(rejection(), original.clone()),
            with_marker(rejection(), HeaderValue::from_static("invalid")),
        ] {
            assert_eq!(
                rejected_proof(&error, Some(&original)),
                Some(ClientError::MemberCredentialRejected)
            );
        }
        assert_eq!(
            rejected_proof(&with_marker(rejection(), replacement.clone()), None),
            Some(ClientError::MemberCredentialRejected)
        );
        assert_eq!(
            rejected_proof(
                &with_marker(
                    ConnectError::permission_denied("opaque refusal"),
                    replacement
                ),
                Some(&original)
            ),
            None
        );
    }

    #[tokio::test(start_paused = true)]
    async fn successive_phases_cannot_extend_the_original_invocation_deadline() {
        let deadline = Instant::now() + Duration::from_secs(3);
        with_invocation_deadline(deadline, async {
            assert_eq!(deadline_after(Duration::from_secs(30)).unwrap(), deadline);
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert_eq!(deadline_after(Duration::from_secs(10)).unwrap(), deadline);
            tokio::time::sleep(Duration::from_secs(1)).await;
            let mut bearer = HeaderValue::from_static("Bearer fixture");
            bearer.set_sensitive(true);
            assert!(matches!(
                call_options(&bearer, deadline_after(Duration::from_secs(10)).unwrap()),
                Err(ClientError::DeadlineExceeded)
            ));
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn preparation_deadline_keeps_the_observation_refusal() {
        let worker = Client::new(
            "http://127.0.0.1:1",
            500,
            Credential::Worker("fixture-worker".into()),
        )
        .unwrap();
        let bearer = HeaderValue::from_static("Bearer fixture");
        let deadline = Instant::now() + Duration::from_millis(500);
        let mut calls = 0;
        let result = worker
            .retry_preparation(&bearer, deadline, async |options| {
                assert_eq!(options.headers()[AUTHORIZATION], bearer);
                assert_eq!(options.timeout(), None);
                if calls == 0 {
                    assert_eq!(
                        options.headers()[connectrpc::codec::header::TIMEOUT_MS],
                        "500"
                    );
                    calls += 1;
                    return Err(ConnectError::unavailable(
                        azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
                    ));
                }
                calls += 1;
                std::future::pending::<Result<(), ConnectError>>().await
            })
            .await;
        assert!(matches!(
            result,
            Err(ClientError::MemberBinding(
                MemberBindingFailure::ObservationUnavailable(Some(
                    MemberObservationStage::ServerPrepare
                ))
            ))
        ));
        assert_eq!(calls, 2);
        assert_eq!(Instant::now(), deadline);
    }

    #[tokio::test(start_paused = true)]
    async fn preparation_deadline_preserves_server_unavailability() {
        let worker = Client::new(
            "http://127.0.0.1:1",
            500,
            Credential::Worker("fixture-worker".into()),
        )
        .unwrap();
        let bearer = HeaderValue::from_static("Bearer fixture");
        let deadline = Instant::now() + Duration::from_millis(500);
        let result = worker
            .retry_preparation::<()>(&bearer, deadline, async |_| {
                Err(ConnectError::unavailable("server is unavailable"))
            })
            .await;
        assert!(matches!(result, Err(ClientError::Unavailable)));
        assert_eq!(Instant::now(), deadline);
    }

    #[test]
    fn formation_seat_reasons_distinguish_binding_and_authority() {
        let worker = Client::new(
            "http://127.0.0.1:1",
            500,
            Credential::Worker("fixture-worker".into()),
        )
        .unwrap();
        for (reason, expected) in [
            (
                "Member binding is no longer current",
                ClientError::MemberBinding(MemberBindingFailure::BindingChanged),
            ),
            (
                "formation_preparation_rejected",
                ClientError::MemberCredentialRejected,
            ),
        ] {
            assert_eq!(
                worker.classify_formation_read_error(
                    ConnectError::permission_denied(reason),
                    Some(MemberObservationStage::ServerPrepare)
                ),
                expected
            );
            assert_eq!(
                worker
                    .classify_ledger_write_rpc_error(ConnectError::permission_denied(reason), true),
                expected
            );
        }
        let denied = worker.classify_formation_read_error(
            ConnectError::permission_denied("Formation read is not authorized"),
            Some(MemberObservationStage::ServerExecute),
        );
        assert!(denied.explicitly_requires_team_actor());
        assert_eq!(denied.exit_code(), 6);
    }

    #[tokio::test]
    async fn preparation_recovers_unavailability_without_retrying_denied_authority() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let worker = |deadline| {
            Client::new(
                &origin,
                deadline,
                Credential::Worker(SecretString::from("fixture-worker")),
            )
            .unwrap()
        };
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let router = Router::new().route(
            "/azami.v1.WorkerService/PrepareFormationEntry",
            post({
                let calls = Arc::clone(&calls);
                move || async move {
                    let (status, reply) = match calls.fetch_add(1, Ordering::Relaxed) {
                        // Accept the request and leave the RPC unanswered on every OS.
                        0 => std::future::pending().await,
                        1 => (StatusCode::SERVICE_UNAVAILABLE, r#"{"code":"unavailable"}"#),
                        _ => (StatusCode::FORBIDDEN, r#"{"code":"permission_denied"}"#),
                    };
                    (
                        status,
                        [(http::header::CONTENT_TYPE, "application/json")],
                        reply,
                    )
                }
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        assert!(matches!(
            worker(500)
                .prepare_formation_entry(PrepareFormationEntryRequest::default())
                .await,
            Err(ClientError::DeadlineExceeded)
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(matches!(
            worker(2_000)
                .prepare_formation_entry(PrepareFormationEntryRequest::default())
                .await,
            Err(ClientError::RunRejected(_))
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 3);
        server.abort();
    }

    #[tokio::test]
    async fn reader_renewal_checks_placement_and_commit_unknown_remains_typed() {
        let executions = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let router = Router::new()
            .route(
                "/azami.v1.WorkerService/PrepareFormationEntry",
                post(|| async {
                    let response = PrepareFormationEntryResponse {
                        version: 1,
                        actors: vec![FormationEntryActor {
                            team_id: "run:fixture".into(),
                            member_id: "member".into(),
                            placement_event_id: "placement-after-return".into(),
                            ..Default::default()
                        }],
                        capabilities: vec![FORMATION_ENTRY_CAPABILITY.into()],
                        ..Default::default()
                    };
                    (
                        [
                            (http::header::CONTENT_TYPE.as_str(), "application/proto"),
                            (FORMATION_PREPARATION_HEADER, "fixture-proof"),
                        ],
                        connectrpc::codec::encode_proto(&response).unwrap(),
                    )
                }),
            )
            .route(
                "/azami.v1.WorkerService/ExecuteFormationEntry",
                post({
                    let executions = Arc::clone(&executions);
                    move |body: Bytes| {
                        let executions = Arc::clone(&executions);
                        async move {
                            use axum::response::IntoResponse;
                            executions.fetch_add(1, Ordering::Relaxed);
                            let request: ExecuteFormationEntryRequest =
                                connectrpc::codec::decode_proto(&body).unwrap();
                            if matches!(request.command, Some(Command::OpenReportReader(_))) {
                                return (
                                    [
                                        (http::header::CONTENT_TYPE.as_str(), "application/proto"),
                                        (FORMATION_REPORT_READER_HEADER, "fixture-reader"),
                                    ],
                                    connectrpc::codec::encode_proto(
                                        &ExecuteFormationEntryResponse {
                                            result: Some(WireResult::ReportReader(Box::default())),
                                            ..Default::default()
                                        },
                                    )
                                    .unwrap(),
                                )
                                    .into_response();
                            }
                            assert!(matches!(request.command, Some(Command::WriteTask(_))));
                            (
                                StatusCode::BAD_REQUEST,
                                [(http::header::CONTENT_TYPE, "application/json")],
                                r#"{"code":"failed_precondition","message":"formation_outcome_unknown"}"#,
                            )
                                .into_response()
                        }
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let prepare = async || {
            Client::new(
                &origin,
                2_000,
                Credential::Worker(SecretString::from("fixture-worker")),
            )
            .unwrap()
            .prepare_formation_entry(PrepareFormationEntryRequest::default())
            .await
            .unwrap()
            .unwrap()
        };

        assert!(matches!(
            prepare()
                .await
                .start_report_reader(Some("placement-before-return"), None)
                .await,
            Err(ClientError::MemberCredentialRejected)
        ));
        assert_eq!(executions.load(Ordering::Relaxed), 0);
        let ReportWaitStart::Reader(reader, None) = prepare()
            .await
            .start_report_reader(Some("placement-after-return"), None)
            .await
            .unwrap()
        else {
            panic!("explicit wait did not open a reader");
        };
        assert_eq!(reader.placement_event_id(), "placement-after-return");

        let attempted = prepare()
            .await
            .execute(Command::from(SubmitReportRequest::default()))
            .await;
        assert!(matches!(attempted, Err(ClientError::OutcomeUnknown)));
        assert_eq!(executions.load(Ordering::Relaxed), 2);
        server.abort();
    }
}
