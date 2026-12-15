//! Two-step Formation command entry over the enrolled Worker's connection.

use azami_protocol::{
    FORMATION_ENTRY_CAPABILITY, FORMATION_PREPARATION_HEADER, FORMATION_REPORT_READER_HEADER,
    azami::v1::{
        OpenPreparedReportReader, execute_formation_entry_request::Command,
        execute_formation_entry_response::Result as WireResult,
    },
};

use super::*;
pub use azami_protocol::formation_entry::{
    Intent, Targets, WAIT_BATCH_CAPABILITY, WAIT_BATCH_SIZE,
};

pub use azami_protocol::azami::v1::{
    ExecuteFormationEntryRequest, ExecuteFormationEntryResponse, FormationEntryActor,
    PrepareFormationEntryRequest, PrepareFormationEntryResponse, ReadWaitReportBatch,
    WaitReportBatch, WaitReportRejection, WaitReportVisit, WaitReportVisitResult,
    execute_formation_entry_request, execute_formation_entry_response, wait_report_visit_result,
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
    placement_event_id: String,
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
        let reply = retry_unavailable(deadline, async |deadline| {
            let options = call_options(&bearer, deadline)?;
            let reply = timeout_at(
                deadline,
                client.prepare_formation_entry_with_options(request.clone(), options),
            )
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?;
            match reply {
                Err(error) if transient_connect_failure(&error) => Err(ClientError::Unavailable),
                reply => Ok(reply),
            }
        })
        .await?;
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
    pub async fn open_report_reader(
        self,
        expected_placement: Option<&str>,
    ) -> Result<PreparedReportReader, ClientError> {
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
            placement_event_id,
        })
    }

    async fn send(&self, command: Command) -> Result<(http::HeaderMap, WireResult), ClientError> {
        let report = matches!(command, Command::WriteTask(_));
        let write = report || matches!(command, Command::CreateTask(_));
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
                return if report {
                    ClientError::Unavailable
                } else {
                    ClientError::OutcomeUnknown
                };
            }
            let unsent = connect_failed_before_dispatch(&error);
            let failure = if write {
                self.owner.classify_ledger_write_rpc_error(error, report)
            } else {
                self.owner.classify_run_rpc_error(error)
            };
            if write
                && !unsent
                && failure.retry_safe()
                && !matches!(failure, ClientError::DeadlineExceeded)
            {
                if report {
                    ClientError::Unavailable
                } else {
                    ClientError::OutcomeUnknown
                }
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
        match self.read_command(Command::from(request)).await? {
            WireResult::TaskReports(page) => Ok(*page),
            _ => Err(ClientError::ProtocolIncompatible),
        }
    }

    /// Read one bounded batch under the already pinned report authority.
    ///
    /// # Errors
    /// Returns request-wide transport, authority or protocol errors.
    pub async fn read_batch(
        &self,
        request: azami_protocol::azami::v1::ReadWaitReportBatch,
    ) -> Result<azami_protocol::azami::v1::WaitReportBatch, ClientError> {
        match self.read_command(Command::from(request)).await? {
            WireResult::WaitBatch(batch) => Ok(*batch),
            _ => Err(ClientError::ProtocolIncompatible),
        }
    }

    async fn read_command(&self, command: Command) -> Result<WireResult, ClientError> {
        let deadline = deadline_after(self.owner.unary_budget)?;
        let options = call_options(&self.bearer, deadline)?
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
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(|error| {
            if error.message.as_deref() == Some("formation_preparation_rejected") {
                ClientError::MemberCredentialRejected
            } else {
                self.owner.classify_run_rpc_error(error)
            }
        })?
        .into_owned()
        .result
        .ok_or(ClientError::ProtocolIncompatible)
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
    async fn preparation_waits_for_a_refused_connection_but_not_a_server_refusal() {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        let worker = |deadline| {
            Client::new(
                &origin,
                deadline,
                Credential::Worker(SecretString::from("fixture-worker")),
            )
            .unwrap()
        };
        assert!(matches!(
            worker(150)
                .prepare_formation_entry(PrepareFormationEntryRequest::default())
                .await,
            Err(ClientError::DeadlineExceeded)
        ));

        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let router = Router::new().route(
            "/azami.v1.WorkerService/PrepareFormationEntry",
            post({
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.fetch_add(1, Ordering::Relaxed);
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        [(http::header::CONTENT_TYPE, "application/json")],
                        r#"{"code":"unavailable","message":"fixture refusal"}"#,
                    )
                }
            }),
        );
        let listener = socket.listen(16).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        assert!(matches!(
            worker(2_000)
                .prepare_formation_entry(PrepareFormationEntryRequest::default())
                .await,
            Err(ClientError::Unavailable)
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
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
                .open_report_reader(Some("placement-before-return"))
                .await,
            Err(ClientError::MemberCredentialRejected)
        ));
        assert_eq!(executions.load(Ordering::Relaxed), 0);
        let reader = prepare()
            .await
            .open_report_reader(Some("placement-after-return"))
            .await
            .unwrap();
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
