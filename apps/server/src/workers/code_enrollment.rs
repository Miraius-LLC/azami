//! Short-code enrollment RPCs and the deployment Operator recovery boundary.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Router,
    extract::{ConnectInfo, Path, State},
    routing::{delete, post},
};
use azami_protocol::azami::v1::{
    CancelCodeEnrollmentByOperatorRequest, CodeEnrollmentApprovalStatusRequest,
    CodeEnrollmentAttempt, CodeEnrollmentEffect, CodeEnrollmentPreview, CodeEnrollmentProofRequest,
    CodeEnrollmentRejection, CodeEnrollmentResponse, CodeEnrollmentService,
    CompleteCodeEnrollmentRequest, DecideCodeEnrollmentRequest, EnrollmentScope,
    PreviewCodeEnrollmentRequest, PreviewCodeEnrollmentResponse, StartCodeEnrollmentRequest,
    StartCodeEnrollmentResponse, StartedCodeEnrollment, code_enrollment_attempt,
    code_enrollment_proof_request, code_enrollment_rejection, decide_code_enrollment_request,
};
use azami_storage::{
    LedgerError, Storage,
    code_enrollment::{
        self as registry, Digest as CredentialDigest, Lookup, Proof, Reply, Request as Operation,
        Scope,
    },
};
use connectrpc::{
    ConnectError, Encodable, RequestContext, Response, ServiceRequest, ServiceResult,
};
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;

use super::{RequestOrigin, WorkerConnections, WorkerTransport, digest, registry_unavailable};

type Result<T> = std::result::Result<T, registry::Refusal>;

impl WorkerTransport {
    pub(crate) fn recovery_router(self: Arc<Self>) -> Router {
        Router::new()
            .route("/enrollment/recovery-reset", post(reset))
            .with_state(self)
    }

    pub(super) fn enrollment_management(self: Arc<Self>) -> Router {
        Router::new()
            .route("/enrollment/clients/{credential}", delete(revoke_client))
            .route(
                "/enrollment/client-self",
                axum::routing::get(identify_client),
            )
            .with_state(self)
    }

    fn code_context(&self, ctx: &RequestContext) -> Result<CodeContext> {
        let key = self
            .code_enrollment_key
            .ok_or(registry::Refusal::RegistryUnavailable)?;
        let origin = https_origin(ctx)?.to_owned();
        if self
            .enrollment_origin
            .as_deref()
            .is_some_and(|expected| expected != origin)
        {
            return Err(registry::Refusal::AuthorityRejected);
        }
        let source = ctx
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .ok_or(registry::Refusal::RegistryUnavailable)?
            .0
            .ip()
            .to_string();
        Ok(CodeContext {
            origin,
            source,
            key,
            legacy_client: self.hashes.client,
        })
    }

    async fn code_operation(
        &self,
        ctx: &RequestContext,
        request: Result<Operation<'_>>,
    ) -> std::result::Result<Result<Reply>, ConnectError> {
        match request.and_then(|operation| Ok((self.code_context(ctx)?, operation))) {
            Ok((context, operation)) => {
                let approver = if self.enrollment_origin.is_some() {
                    registry::Approver::EnrolledClient
                } else {
                    registry::Approver::Bootstrap
                };
                context.execute_as(&self.storage, operation, approver).await
            }
            Err(refusal) => Ok(Err(refusal)),
        }
    }

    async fn complete_code_operation(
        &self,
        context: CodeContext,
        req: CompleteCodeEnrollmentRequest,
    ) -> std::result::Result<Result<Reply>, ConnectError> {
        let admission = Arc::clone(&self.admission).lock_owned().await;
        let storage = Arc::clone(&self.storage);
        let connections = Arc::clone(&self.connections);
        // Once admitted, complete the write and retire the replaced credential
        // even if the RPC stops waiting for its response.
        tokio::spawn(async move {
            let _admission = admission;
            let operation = match complete(&req) {
                Ok(operation) => operation,
                Err(refusal) => return Ok(Err(refusal)),
            };
            let reply = context.execute(&storage, operation).await?;
            retire_replaced_worker(&connections, &reply).await;
            Ok::<_, ConnectError>(reply)
        })
        .await
        .map_err(|_| ConnectError::internal("Enrollment completion task ended"))?
    }

    fn enrollment_authority(&self, ctx: &RequestContext) -> Result<CredentialDigest> {
        if self.enrollment_origin.is_some() {
            self.enrolled_client_bearer(ctx.headers())
        } else {
            legacy_deployment_authority(self, ctx.headers())
        }
        .ok_or(registry::Refusal::AuthorityRejected)
    }
}

struct CodeContext {
    origin: String,
    source: String,
    key: CredentialDigest,
    legacy_client: Option<CredentialDigest>,
}

impl CodeContext {
    async fn execute(
        &self,
        storage: &Storage,
        operation: Operation<'_>,
    ) -> std::result::Result<Result<Reply>, ConnectError> {
        self.execute_as(storage, operation, registry::Approver::Bootstrap)
            .await
    }

    async fn execute_as(
        &self,
        storage: &Storage,
        operation: Operation<'_>,
        approver: registry::Approver,
    ) -> std::result::Result<Result<Reply>, ConnectError> {
        match storage
            .code_enrollment_as(
                registry::Registry {
                    origin: &self.origin,
                    source: &self.source,
                    code_key: &self.key,
                    legacy_client: self.legacy_client.as_ref(),
                },
                operation,
                approver,
            )
            .await
        {
            Ok(reply) => Ok(reply),
            Err(LedgerError::CommitUnknown) => Err(ConnectError::unavailable(
                "The enrollment operation outcome is unknown",
            )),
            Err(_) => Ok(Err(registry::Refusal::RegistryUnavailable)),
        }
    }
}

fn legacy_deployment_authority(
    transport: &WorkerTransport,
    headers: &axum::http::HeaderMap,
) -> Option<CredentialDigest> {
    if transport.enrollment_origin.is_some() {
        return None;
    }
    let actual = digest(crate::bearer_token(headers)?);
    transport
        .hashes
        .client
        .filter(|expected| bool::from(expected.ct_eq(&actual)))
}

async fn reset(
    State(transport): State<Arc<WorkerTransport>>,
    headers: axum::http::HeaderMap,
) -> std::result::Result<axum::http::StatusCode, ConnectError> {
    let authority = legacy_deployment_authority(&transport, &headers).ok_or_else(|| {
        ConnectError::permission_denied("Enrollment reset requires a fresh deployment Operator")
    })?;
    if !transport
        .storage
        .reset_enrollment_registry(&authority)
        .await
        .map_err(|_| registry_unavailable())?
    {
        return Err(ConnectError::failed_precondition(
            "Enrollment reset requires a fresh deployment Operator",
        ));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

async fn revoke_client(
    State(transport): State<Arc<WorkerTransport>>,
    Path(id): Path<String>,
    axum::Extension(origin): axum::Extension<RequestOrigin>,
    headers: axum::http::HeaderMap,
) -> std::result::Result<axum::http::StatusCode, ConnectError> {
    if transport.enrollment_origin.is_none() {
        let authority = legacy_deployment_authority(&transport, &headers).ok_or_else(|| {
            ConnectError::permission_denied("Enrollment revocation requires a deployment Operator")
        })?;
        let changed = transport
            .storage
            .revoke_enrolled_client(&origin.0, &id, &authority)
            .await
            .map_err(|_| registry_unavailable())?;
        return if changed {
            Ok(axum::http::StatusCode::NO_CONTENT)
        } else {
            Err(ConnectError::not_found("Client registration is not active"))
        };
    }
    let credential = self_credential(&transport, &origin, &headers)?;
    let changed = transport
        .storage
        .revoke_own_enrolled_client(&origin.0, &id, &credential)
        .await
        .map_err(|error| match error {
            LedgerError::CommitUnknown => {
                ConnectError::unavailable("Revocation outcome is unknown")
            }
            _ => registry_unavailable(),
        })?;
    if changed {
        Ok(axum::http::StatusCode::NO_CONTENT)
    } else {
        Err(ConnectError::permission_denied(
            "Client self-revocation requires its current credential",
        ))
    }
}

fn self_credential(
    transport: &WorkerTransport,
    origin: &RequestOrigin,
    headers: &axum::http::HeaderMap,
) -> std::result::Result<CredentialDigest, ConnectError> {
    if transport.enrollment_origin.as_deref() != Some(origin.0.as_str()) {
        return Err(ConnectError::permission_denied(
            "Client origin does not match the deployment",
        ));
    }
    transport
        .enrolled_client_bearer(headers)
        .ok_or_else(|| ConnectError::permission_denied("An enrolled Client credential is required"))
}

async fn identify_client(
    State(transport): State<Arc<WorkerTransport>>,
    axum::Extension(origin): axum::Extension<RequestOrigin>,
    headers: axum::http::HeaderMap,
) -> std::result::Result<axum::http::HeaderMap, ConnectError> {
    let credential = self_credential(&transport, &origin, &headers)?;
    let id = transport
        .storage
        .enrolled_client_id(&origin.0, &credential)
        .await
        .map_err(|_| registry_unavailable())?
        .ok_or_else(|| {
            ConnectError::permission_denied("An enrolled Client credential is required")
        })?;
    let mut response = axum::http::HeaderMap::new();
    response.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response.insert(
        "azami-client-id",
        id.parse().map_err(|_| registry_unavailable())?,
    );
    Ok(response)
}

fn https_origin(ctx: &RequestContext) -> Result<&str> {
    ctx.extensions()
        .get::<RequestOrigin>()
        .map(|origin| origin.0.as_str())
        .filter(|origin| origin.starts_with("https://"))
        .ok_or(registry::Refusal::InvalidRequest)
}

fn text(value: &str, max: usize) -> Result<&str> {
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        Err(registry::Refusal::InvalidRequest)
    } else {
        Ok(value)
    }
}

fn scope(value: Option<EnrollmentScope>) -> Result<Scope> {
    match value {
        Some(EnrollmentScope::Client) => Ok(Scope::Client),
        Some(EnrollmentScope::Worker) => Ok(Scope::Worker),
        _ => Err(registry::Refusal::InvalidRequest),
    }
}

fn start<'a>(
    req: &'a StartCodeEnrollmentRequest,
    ctx: &RequestContext,
) -> Result<registry::Start<'a>> {
    if req.candidates.len() > 2 {
        return Err(registry::Refusal::InvalidRequest);
    }
    let candidates = req
        .candidates
        .iter()
        .map(|candidate| {
            Ok((
                scope(candidate.scope.as_known())?,
                candidate
                    .bearer_digest
                    .as_slice()
                    .try_into()
                    .map_err(|_| registry::Refusal::InvalidRequest)?,
            ))
        })
        .collect::<Result<_>>()?;
    Ok(registry::Start {
        id: text(&req.start_id, 128)?,
        requester: req
            .requester_proof
            .as_slice()
            .try_into()
            .map_err(|_| registry::Refusal::InvalidRequest)?,
        candidates,
        label: req
            .device_label
            .as_deref()
            .map(|label| text(label, 256).map(str::to_owned))
            .transpose()?,
        replacement: req
            .replace_node_id
            .as_deref()
            .map(|node| text(node, 128).map(str::to_owned))
            .transpose()?,
        current_worker: if ctx
            .headers()
            .contains_key(axum::http::header::AUTHORIZATION)
        {
            Some(digest(
                crate::bearer_token(ctx.headers()).ok_or(registry::Refusal::AuthorityRejected)?,
            ))
        } else {
            None
        },
    })
}

fn proof(req: &CodeEnrollmentProofRequest) -> Result<Proof<'_>> {
    use code_enrollment_proof_request::Attempt;
    let lookup = match &req.attempt {
        Some(Attempt::AttemptId(value)) => Lookup::Attempt(text(value, 128)?),
        Some(Attempt::StartId(value)) => Lookup::Start(text(value, 128)?),
        None => return Err(registry::Refusal::InvalidRequest),
    };
    Ok(Proof {
        lookup,
        requester: req.requester_proof.as_slice().try_into().ok(),
    })
}

fn complete(req: &CompleteCodeEnrollmentRequest) -> Result<Operation<'_>> {
    if req.candidates.len() > 2 {
        return Err(registry::Refusal::InvalidRequest);
    }
    let proof = proof(
        req.proof
            .as_option()
            .ok_or(registry::Refusal::InvalidRequest)?,
    )?;
    let candidates = req
        .candidates
        .iter()
        .map(|candidate| {
            let bearer = std::str::from_utf8(&candidate.bearer)
                .map_err(|_| registry::Refusal::InvalidRequest)?;
            if bearer.len() < 32
                || bearer.len() > 1024
                || !bearer.bytes().all(|byte| byte.is_ascii_graphic())
            {
                return Err(registry::Refusal::InvalidRequest);
            }
            Ok((
                scope(candidate.scope.as_known())?,
                Sha256::digest(&candidate.bearer).into(),
            ))
        })
        .collect::<Result<_>>()?;
    Ok(Operation::Complete(proof, candidates))
}

pub(crate) fn attempt(value: registry::Attempt) -> CodeEnrollmentAttempt {
    use code_enrollment_attempt::State;
    let state = match value.state {
        registry::State::Pending => State::Pending,
        registry::State::Approved => State::Approved,
        registry::State::Active => State::Active,
        registry::State::Denied => State::Denied,
        registry::State::Cancelled => State::Cancelled,
        registry::State::Expired => State::Expired,
    };
    CodeEnrollmentAttempt {
        attempt_id: value.id,
        origin: value.origin,
        state: state.into(),
        expires_at_unix_ms: value.expires_at_ms,
        effects: value
            .effects
            .into_iter()
            .map(|effect| CodeEnrollmentEffect {
                scope: match effect.scope {
                    Scope::Client => EnrollmentScope::Client,
                    Scope::Worker => EnrollmentScope::Worker,
                }
                .into(),
                credential_id: Some(effect.credential_id),
                node_id: effect.node_id,
                replaces_existing_node: effect.replaces_existing_node,
                ..Default::default()
            })
            .collect(),
        poll_after_ms: value.poll_after_ms,
        ..Default::default()
    }
}

fn rejection(refusal: registry::Refusal) -> CodeEnrollmentRejection {
    use code_enrollment_rejection::Code;
    use registry::Refusal::*;
    let (code, retry_after_ms) = match refusal {
        InvalidRequest => (Code::InvalidRequest, None),
        LookupRejected => (Code::LookupRejected, None),
        RequesterProofRejected => (Code::RequesterProofRejected, None),
        CandidateProofRejected => (Code::CandidateProofRejected, None),
        AuthorityRejected => (Code::AuthorityRejected, None),
        IntentConflict => (Code::IntentConflict, None),
        Capacity(after) => (Code::Capacity, Some(after)),
        SlowDown(after) => (Code::SlowDown, Some(after)),
        RetryAllocation => (Code::RetryAllocation, None),
        RegistryUnavailable => (Code::RegistryUnavailable, None),
    };
    CodeEnrollmentRejection {
        code: code.into(),
        retry_after_ms,
        ..Default::default()
    }
}

async fn retire_replaced_worker(connections: &WorkerConnections, reply: &Result<Reply>) {
    if let Ok(Reply::Completed {
        replaced_worker: Some(worker),
        ..
    }) = reply
    {
        let _observations = connections.create_observations.write().await;
        connections.revoke_credential(&worker.node_id, &worker.credential);
    }
}

async fn outcome(
    transport: &WorkerTransport,
    ctx: RequestContext,
    operation: Result<Operation<'_>>,
) -> ServiceResult<CodeEnrollmentResponse> {
    let reply = transport.code_operation(&ctx, operation).await?;
    // Resume can confirm a replacement whose Complete lost its commit acknowledgement.
    retire_replaced_worker(&transport.connections, &reply).await;
    enrollment_response(reply)
}

fn enrollment_response(reply: Result<Reply>) -> ServiceResult<CodeEnrollmentResponse> {
    let outcome = match reply {
        Ok(Reply::Attempt(view) | Reply::Completed { attempt: view, .. }) => attempt(view).into(),
        Err(error) => rejection(error).into(),
        _ => return Err(ConnectError::internal("Code enrollment reply mismatch")),
    };
    Ok(Response::new(CodeEnrollmentResponse {
        outcome,
        ..Default::default()
    }))
}

macro_rules! requester {
    ($method:ident, $operation:ident) => {
        async fn $method<'a>(
            &'a self,
            ctx: RequestContext,
            req: ServiceRequest<'_, CodeEnrollmentProofRequest>,
        ) -> ServiceResult<impl Encodable<CodeEnrollmentResponse> + Send + use<'a>> {
            let req = req.to_owned_message();
            outcome(self, ctx, proof(&req).map(Operation::$operation)).await
        }
    };
}

impl CodeEnrollmentService for WorkerTransport {
    async fn start<'a>(
        &'a self,
        ctx: RequestContext,
        req: ServiceRequest<'_, StartCodeEnrollmentRequest>,
    ) -> ServiceResult<impl Encodable<StartCodeEnrollmentResponse> + Send + use<'a>> {
        let req = req.to_owned_message();
        let operation = start(&req, &ctx).map(Operation::Start);
        let reply = self.code_operation(&ctx, operation).await?;
        let outcome = match reply {
            Ok(Reply::Started(started)) => StartedCodeEnrollment {
                attempt: attempt(started.attempt).into(),
                code: started.code,
                verification_phrase: started.phrase,
                ..Default::default()
            }
            .into(),
            Err(error) => rejection(error).into(),
            _ => return Err(ConnectError::internal("Code enrollment reply mismatch")),
        };
        Ok(Response::new(StartCodeEnrollmentResponse {
            outcome,
            ..Default::default()
        }))
    }

    requester!(poll, Poll);
    requester!(resume, Resume);
    requester!(cancel, Cancel);

    async fn preview<'a>(
        &'a self,
        ctx: RequestContext,
        req: ServiceRequest<'_, PreviewCodeEnrollmentRequest>,
    ) -> ServiceResult<impl Encodable<PreviewCodeEnrollmentResponse> + Send + use<'a>> {
        let req = req.to_owned_message();
        let operation = self.enrollment_authority(&ctx).and_then(|authority| {
            Ok(Operation::Preview {
                authority,
                code: text(&req.code, 64)?,
            })
        });
        let reply = self.code_operation(&ctx, operation).await?;
        let outcome = match reply {
            Ok(Reply::Preview(preview)) => CodeEnrollmentPreview {
                approval_handle: preview.handle,
                attempt: attempt(preview.attempt).into(),
                device_label: preview.label,
                ..Default::default()
            }
            .into(),
            Err(error) => rejection(error).into(),
            _ => return Err(ConnectError::internal("Code enrollment reply mismatch")),
        };
        Ok(Response::new(PreviewCodeEnrollmentResponse {
            outcome,
            ..Default::default()
        }))
    }

    async fn decide<'a>(
        &'a self,
        ctx: RequestContext,
        req: ServiceRequest<'_, DecideCodeEnrollmentRequest>,
    ) -> ServiceResult<impl Encodable<CodeEnrollmentResponse> + Send + use<'a>> {
        let req = req.to_owned_message();
        let operation = self.enrollment_authority(&ctx).and_then(|authority| {
            use decide_code_enrollment_request::Decision;
            let decision = match req.decision.as_known() {
                Some(Decision::Approve) => registry::Decision::Approve(text(
                    req.verification_phrase.as_deref().unwrap_or_default(),
                    64,
                )?),
                Some(Decision::Deny) if req.verification_phrase.is_none() => {
                    registry::Decision::Deny
                }
                _ => return Err(registry::Refusal::InvalidRequest),
            };
            Ok(Operation::Decide {
                authority,
                handle: text(&req.approval_handle, 256)?,
                decision,
            })
        });
        outcome(self, ctx, operation).await
    }

    async fn approval_status<'a>(
        &'a self,
        ctx: RequestContext,
        req: ServiceRequest<'_, CodeEnrollmentApprovalStatusRequest>,
    ) -> ServiceResult<impl Encodable<CodeEnrollmentResponse> + Send + use<'a>> {
        let req = req.to_owned_message();
        let operation = self.enrollment_authority(&ctx).and_then(|authority| {
            Ok(Operation::ApprovalStatus {
                authority,
                handle: text(&req.approval_handle, 256)?,
            })
        });
        outcome(self, ctx, operation).await
    }

    async fn complete<'a>(
        &'a self,
        ctx: RequestContext,
        req: ServiceRequest<'_, CompleteCodeEnrollmentRequest>,
    ) -> ServiceResult<impl Encodable<CodeEnrollmentResponse> + Send + use<'a>> {
        let req = req.to_owned_message();
        let context = match self.code_context(&ctx) {
            Ok(context) => context,
            Err(refusal) => return enrollment_response(Err(refusal)),
        };
        enrollment_response(self.complete_code_operation(context, req).await?)
    }

    async fn cancel_by_operator<'a>(
        &'a self,
        ctx: RequestContext,
        req: ServiceRequest<'_, CancelCodeEnrollmentByOperatorRequest>,
    ) -> ServiceResult<impl Encodable<CodeEnrollmentResponse> + Send + use<'a>> {
        let req = req.to_owned_message();
        let operation = self.enrollment_authority(&ctx).and_then(|authority| {
            Ok(Operation::CancelByOperator {
                authority,
                id: text(&req.attempt_id, 128)?,
            })
        });
        outcome(self, ctx, operation).await
    }
}

#[cfg(test)]
mod tests;
