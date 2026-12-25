//! Formation entry operations bound to the window that opened the Picker.

use azami_cli::Failure;
use azami_client::ClientError;
use tokio::time::Instant;

use crate::MemberConnectionBinding;

#[cfg(feature = "bundled-herdr")]
use crate::formation_entry::{EntryPreparation, actor, deadline, incompatible, prepare_entry};
#[cfg(feature = "bundled-herdr")]
use azami_cli::{Language, MemberArgs};
#[cfg(feature = "bundled-herdr")]
use azami_client::{
    Client,
    formation_entry::{
        Intent, PrepareFormationEntryRequest,
        execute_formation_entry_response::Result as WireResult,
    },
};

#[cfg(all(
    any(feature = "bundled-herdr", test),
    any(target_os = "macos", target_os = "linux")
))]
pub(super) async fn verify_picker_binding(
    host: &dyn azami_plugin::WorkerHost,
    origin: &MemberConnectionBinding,
    deadline: Instant,
) -> Result<(), Failure> {
    tokio::time::timeout_at(
        deadline,
        azami_worker::check_local_member_binding(host, &origin.pane, &origin.session),
    )
    .await
    .map_err(|_| Failure::MemberPreparationTimedOut {
        deadline: deadline.into_std(),
    })?
    .map_err(|reason| Failure::MemberConnection(ClientError::MemberBinding(reason)))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn picker_distinguishes_missing_from_changed_member_observations() {
    use azami_client::MemberBindingFailure;
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission,
        SubmissionOutcome, TargetId,
    };

    struct Host(Option<&'static str>);

    impl azami_plugin::WorkerHost for Host {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            unreachable!("only the point-in-time binding is checked")
        }

        fn member_binding_at<'a>(
            &'a self,
            _: &'a TargetId,
            _: Option<&'a SessionId>,
        ) -> HostFuture<'a, Result<Option<SessionId>, HostUnavailable>> {
            Box::pin(std::future::ready(Ok(self
                .0
                .map(|id| SessionId(id.into())))))
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            unreachable!("verification never delivers input")
        }
    }

    let binding = MemberConnectionBinding {
        origin: "http://127.0.0.1:7420".into(),
        pane: TargetId("pane".into()),
        session: SessionId("original".into()),
        owned_generation: String::new(),
    };
    let deadline = Instant::now() + std::time::Duration::from_secs(1);
    for (observed, expected) in [
        (None, MemberBindingFailure::ObservationMissing),
        (Some("replacement"), MemberBindingFailure::BindingChanged),
    ] {
        let failure = verify_picker_binding(&Host(observed), &binding, deadline).await;
        assert!(
            matches!(
                failure,
                Err(Failure::MemberConnection(ClientError::MemberBinding(reason))) if reason == expected
            ),
            "{failure:?}"
        );
    }
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "macos", target_os = "linux")
))]
pub(super) async fn picker_statuses(
    client: Client,
    host: &dyn azami_plugin::WorkerHost,
    origin: &MemberConnectionBinding,
    deadline: Instant,
) -> Result<Vec<(MemberArgs, azami_client::ReadRunStatusResponse)>, Failure> {
    let intent = Intent::TeamShow;
    // The Picker already verified the opening binding in its local snapshot.
    let prepared = client
        .prepare_formation_entry_until_with_candidates(
            PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                pane_id: origin.pane.0.clone(),
                session_id: origin.session.0.clone(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            },
            deadline,
            |_| {},
        )
        .await
        .map_err(Failure::MemberConnection)?
        .ok_or_else(incompatible)?;
    verify_picker_binding(host, origin, deadline).await?;

    let actors = prepared.scope.actors.clone();
    let result = prepared
        .execute(azami_client::ReadRunStatusRequest::default().into())
        .await
        .map_err(Failure::MemberConnection)?;
    let WireResult::Statuses(statuses) = result else {
        return Err(incompatible());
    };
    if statuses.contexts.len() != actors.len() {
        return Err(incompatible());
    }
    actors
        .into_iter()
        .zip(statuses.contexts)
        .map(|(actor, status)| {
            if actor.team_id != status.run_id {
                return Err(incompatible());
            }
            Ok((
                MemberArgs {
                    run: actor.team_id,
                    as_member: actor.member_id,
                },
                status,
            ))
        })
        .collect()
}
#[cfg(all(unix, feature = "bundled-herdr"))]
pub(super) async fn close_from_picker(
    selector: &MemberArgs,
    origin: &MemberConnectionBinding,
    command_id: &str,
    confirmed_seating_revision: Option<u64>,
    language: Language,
    lookup: bool,
) -> Result<azami_client::EndRunResponse, Failure> {
    let mut binding = Some(origin.clone());
    let deadline = deadline().await?;
    let proof = prepare_entry(
        selector,
        Intent::TeamClose,
        Some(command_id),
        lookup,
        &mut binding,
        deadline,
        EntryPreparation::with_pane(origin.pane.clone()),
    )
    .await?
    .ok_or_else(incompatible)?;
    let selected = actor(&proof)?;
    if selected.run != selector.run || selected.as_member != selector.as_member {
        return Err(incompatible());
    }
    let command = azami_client::EndRunRequest {
        run_id: selected.run.clone(),
        command_id: command_id.into(),
        closure_notice_language: Some(language.tag().into()),
        confirmed_seating_revision,
        ..Default::default()
    };
    let result = proof
        .execute(command.into())
        .await
        .map_err(|failure| azami_cli::team_close_failure(failure, &selected.run, command_id))?;
    match result {
        WireResult::ClosedTeam(result) if result.run_id == selected.run => Ok(*result),
        _ => Err(Failure::MemberConnection(ClientError::OutcomeUnknown)),
    }
}
