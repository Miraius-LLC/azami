use std::time::{Duration, Instant};

use azami_config::ServerCredentialLifetimes;
use azami_server::worker_access::{
    EnrollmentScope, PairingOutcome, WorkerManagement, WorkerPrincipal,
};

#[test]
fn only_the_operator_can_manage_workers() {
    assert!(WorkerManagement::authorize(WorkerPrincipal::Operator).is_some());
    assert!(WorkerManagement::authorize(WorkerPrincipal::CoordinatorMember).is_none());
    assert!(WorkerManagement::authorize(WorkerPrincipal::Member).is_none());
    assert!(WorkerManagement::authorize(WorkerPrincipal::Worker).is_none());
}

#[tokio::test]
async fn a_pairing_link_is_bound_to_its_origin_and_scope_and_consumed_once() {
    let now = Instant::now();
    let lifetimes = ServerCredentialLifetimes::resolve(None, Some(10)).unwrap();
    let management = WorkerManagement::authorize(WorkerPrincipal::Operator).unwrap();
    let mut link = management.pairing_link("https://example.com", "node-1", now, lifetimes);

    let register = async |_: &str| Ok::<(), &str>(());
    assert_eq!(
        link.redeem(
            "https://example.org",
            EnrollmentScope::Worker,
            now,
            register
        )
        .await,
        Ok(PairingOutcome::OriginMismatch)
    );
    assert_eq!(
        link.redeem(
            "https://example.com",
            EnrollmentScope::Client,
            now,
            register
        )
        .await,
        Ok(PairingOutcome::ScopeMismatch)
    );
    assert_eq!(
        link.redeem(
            "https://example.com",
            EnrollmentScope::Worker,
            now,
            async |_| Err("registration failed")
        )
        .await,
        Err("registration failed")
    );
    let mut registrations = 0;
    assert_eq!(
        link.redeem(
            "https://example.com",
            EnrollmentScope::Worker,
            now,
            async |node| {
                assert_eq!(node, "node-1");
                registrations += 1;
                Ok::<(), &str>(())
            }
        )
        .await,
        Ok(PairingOutcome::Enrolled("node-1"))
    );
    assert_eq!(
        link.redeem(
            "https://example.com",
            EnrollmentScope::Worker,
            now,
            async |_| {
                registrations += 1;
                Ok::<(), &str>(())
            }
        )
        .await,
        Ok(PairingOutcome::RequestNewLink)
    );
    assert_eq!(registrations, 1);

    let mut expired = management.pairing_link("https://example.com", "node-1", now, lifetimes);
    assert_eq!(
        expired
            .redeem(
                "https://example.com",
                EnrollmentScope::Worker,
                now + Duration::from_millis(10),
                register,
            )
            .await,
        Ok(PairingOutcome::RequestNewLink)
    );
    let mut revoked = management.pairing_link("https://example.com", "node-1", now, lifetimes);
    management.revoke_pairing_link(&mut revoked);
    assert_eq!(
        revoked
            .redeem(
                "https://example.com",
                EnrollmentScope::Worker,
                now,
                register
            )
            .await,
        Ok(PairingOutcome::RequestNewLink)
    );
}

#[test]
fn member_authorization_expires_and_recovery_preserves_the_member() {
    use azami_server::observations::{
        ObservationProjection, ObservationReport, PaneObservation, SessionObservation,
    };
    use azami_server::worker_access::{MemberBinding, MemberCredentials, PendingMemberCredential};

    use azami_server::formation::{
        FormationDefinition, MemberId, RoleId, Run, RunId, RunStart, SeatBinding, SeatingChange,
    };

    let member = MemberId("member-1".into());
    let mut run = Run::start(
        RunId("run-1".into()),
        RunStart {
            definition: FormationDefinition::from_toml(
                "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n",
            )
            .unwrap(),
            definition_digest: "fixture-digest".into(),
            azami_version: "0.0.1".into(),
            policy_version: "1".into(),
        },
    )
    .unwrap();
    assert!(MemberBinding::from_run(&run, &member).is_none());
    run.apply_seating_plan(&[SeatingChange::Add {
        role: RoleId("coordinator".into()),
        member: member.clone(),
        binding: SeatBinding {
            node_id: "node-1".into(),
            pane_id: "pane-1".into(),
            session_id: "session-1".into(),
        },
    }])
    .unwrap();
    let binding = MemberBinding::from_run(&run, &member).unwrap();
    let pane = |session_id: &str| PaneObservation {
        pane_id: binding.pane_id.clone(),
        label: None,
        session: Some(SessionObservation {
            session_id: session_id.into(),
            agent_runtime_id: None,
            activity: None,
        }),
    };
    let mut projection = ObservationProjection::new("node-1", "generation");
    projection.report(
        "node-1",
        "generation",
        1,
        ObservationReport::Snapshot(vec![pane("session-1")]),
    );
    assert!(PendingMemberCredential::prepare("node-2", &binding, &projection).is_none());

    let now = Instant::now();
    let lifetimes = ServerCredentialLifetimes::resolve(Some(10), None).unwrap();
    let issue = |projection: &ObservationProjection, now: Instant| {
        PendingMemberCredential::prepare("node-1", &binding, projection)
            .unwrap()
            .confirm("node-1", &binding, &binding, projection, now, lifetimes)
            .unwrap()
    };
    let authorization = issue(&projection, now);
    assert!(authorization.authenticate(&binding, &projection, now));
    let mut credentials = MemberCredentials::default();
    let token = credentials
        .issue(authorization, &binding, &projection, now)
        .unwrap()
        .unwrap();
    assert!(credentials.authenticate(&token, &binding, &projection, now));
    assert!(!credentials.authenticate(
        &secrecy::SecretString::from("unrecognized"),
        &binding,
        &projection,
        now
    ));

    let expiry = now + Duration::from_millis(10);
    assert!(!credentials.authenticate(&token, &binding, &projection, expiry));
    let refreshed = issue(&projection, expiry);
    let new_token = credentials
        .issue(refreshed, &binding, &projection, expiry)
        .unwrap()
        .unwrap();
    assert!(credentials.authenticate(&new_token, &binding, &projection, expiry));
    assert!(!credentials.authenticate(&token, &binding, &projection, expiry));
    let wrong_member = MemberBinding {
        member_id: "member-2".into(),
        ..binding.clone()
    };
    assert!(!credentials.authenticate(&new_token, &wrong_member, &projection, expiry));
    let late_authorization = issue(&projection, expiry);

    let pending = PendingMemberCredential::prepare("node-1", &binding, &projection).unwrap();
    projection.report(
        "node-1",
        "generation",
        2,
        ObservationReport::PaneUpdated(pane("session-2")),
    );
    assert!(!credentials.authenticate(&new_token, &binding, &projection, expiry));
    assert!(
        credentials
            .issue(late_authorization, &binding, &projection, expiry)
            .unwrap()
            .is_none()
    );
    assert!(
        pending
            .confirm("node-1", &binding, &binding, &projection, expiry, lifetimes)
            .is_none()
    );
    assert!(PendingMemberCredential::prepare("node-1", &binding, &projection).is_none());
}

#[test]
fn repository_reads_follow_active_seating_and_server_exclusions() {
    use azami_server::worker_access::{ActiveRepositorySeat, authorize_repository_read};
    use std::collections::HashSet;

    let seat = ActiveRepositorySeat {
        run_id: "run-1",
        repository_id: "repo-1",
        node_id: "node-1",
    };
    let excluded = HashSet::new();
    assert!(authorize_repository_read(
        "node-1",
        "run-1",
        "repo-1",
        Some(&seat),
        &excluded
    ));
    assert!(!authorize_repository_read(
        "node-1", "run-1", "repo-1", None, &excluded
    ));
    assert!(!authorize_repository_read(
        "node-2",
        "run-1",
        "repo-1",
        Some(&seat),
        &excluded
    ));
    assert!(!authorize_repository_read(
        "node-1",
        "run-2",
        "repo-1",
        Some(&seat),
        &excluded
    ));
    assert!(!authorize_repository_read(
        "node-1",
        "run-1",
        "repo-2",
        Some(&seat),
        &excluded
    ));
    let excluded = HashSet::from(["repo-1".to_owned()]);
    assert!(!authorize_repository_read(
        "node-1",
        "run-1",
        "repo-1",
        Some(&seat),
        &excluded
    ));
}

#[tokio::test]
async fn issued_member_credentials_can_apply_seating_within_the_repository_scope() {
    use std::{collections::HashSet, sync::Arc};

    use azami_application::{InitialSeating, RunLifecycle, SeatingCommand};
    use azami_server::formation::{
        FormationDefinition, MemberId, RoleId, RunId, RunStart, SeatBinding, SeatingActor,
        SeatingChange,
    };
    use azami_server::observations::{
        ObservationProjection, ObservationReport, PaneObservation, PaneView, ReportOutcome,
        SessionObservation,
    };
    use azami_server::worker_access::{
        ActiveRepositorySeat, MemberBinding, MemberCredentials, PendingMemberCredential,
        authorize_repository_read,
    };
    use azami_storage::{MigrationMode, Storage};
    use secrecy::SecretString;

    let node = "node-1";
    let generation = "generation-1";
    let repository = "repository-1";
    let run = RunId("run-1".into());
    let coordinator = RoleId("coordinator".into());
    let reviewer = RoleId("reviewer".into());
    let lead = MemberId("lead".into());
    let reviewer_member = MemberId("reviewer".into());
    let seat = |pane: &str, session: &str| SeatBinding {
        node_id: node.into(),
        pane_id: pane.into(),
        session_id: session.into(),
    };
    let lead_seat = seat("lead-pane", "lead-session");
    let reviewer_seat = seat("reviewer-pane", "reviewer-session");
    let observed = |binding: &SeatBinding| PaneObservation {
        pane_id: binding.pane_id.clone(),
        label: None,
        session: Some(SessionObservation {
            session_id: binding.session_id.clone(),
            agent_runtime_id: None,
            activity: None,
        }),
    };
    let mut observations = ObservationProjection::new(node, generation);
    assert_eq!(
        observations.report(
            node,
            generation,
            1,
            ObservationReport::Snapshot(vec![observed(&lead_seat), observed(&reviewer_seat)]),
        ),
        ReportOutcome::Accepted,
    );
    let current = |observation: &ObservationProjection, binding: &SeatBinding| {
        binding.node_id == node
            && matches!(observation.pane(&binding.pane_id), PaneView::Current(pane)
                if pane.observation.session.as_ref().is_some_and(|session|
                    session.session_id == binding.session_id))
    };

    let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap().unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let operator = SeatingActor::Operator {
        operator_id: "operator-1".into(),
    };
    let initial = lifecycle.start_with_seating(
        &SeatingCommand { run: &run, command_id: "start", occurred_at: 1, actor: &operator },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n",
                ).unwrap(),
                definition_digest: "fixture-digest".into(),
                azami_version: "0.0.2".into(),
                policy_version: "1".into(),
            },
            operator_id: "operator-1".into(),
            communication_tag: None,
            source_run: None,
            seats: vec![SeatingChange::Add {
                role: coordinator.clone(),
                member: lead.clone(),
                binding: lead_seat.clone(),
            }],
        },
        |binding| current(&observations, binding),
    ).await.unwrap();
    let binding = MemberBinding::from_run(&initial.projection, &lead).unwrap();
    let now = Instant::now();
    let lifetimes = ServerCredentialLifetimes::resolve(Some(10), None).unwrap();
    let authorization = PendingMemberCredential::prepare(node, &binding, &observations)
        .unwrap()
        .confirm(node, &binding, &binding, &observations, now, lifetimes)
        .unwrap();
    let mut credentials = MemberCredentials::default();
    let member_token = credentials
        .issue(authorization, &binding, &observations, now)
        .unwrap()
        .unwrap();

    let management = WorkerManagement::authorize(WorkerPrincipal::Operator).unwrap();
    let origin = "https://example.com";
    let mut pairing = management.pairing_link(origin, node, now, lifetimes);
    let mut worker_credential = None;
    assert_eq!(
        pairing
            .redeem(
                origin,
                EnrollmentScope::Worker,
                now,
                async |enrolled_node| {
                    assert_eq!(enrolled_node, node);
                    worker_credential = Some(SecretString::from("worker-enrollment-fixture"));
                    Ok::<_, std::convert::Infallible>(())
                }
            )
            .await
            .unwrap(),
        PairingOutcome::Enrolled(node),
    );
    let worker_credential = worker_credential.unwrap();
    let changes = [SeatingChange::Add {
        role: reviewer.clone(),
        member: reviewer_member.clone(),
        binding: reviewer_seat.clone(),
    }];
    let revision = initial.projection.seating_revision(&changes);
    let PaneView::Current(target) = observations.pane(&reviewer_seat.pane_id) else {
        panic!("the target fixture must have a current observation");
    };
    let expected_observation = target.revision.clone();
    let excluded = HashSet::new();

    // Compose the production credential and repository-read boundaries with
    // the application command, without duplicating a write authorization policy.
    let apply = async |credential: &SecretString,
                       requested_repo: &str,
                       at: Instant,
                       observations: &ObservationProjection| {
        let current_run = lifecycle.load_run(&run).await.unwrap().unwrap();
        let current_seat = MemberBinding::from_run(&current_run, &lead).unwrap();
        let repository_seat = ActiveRepositorySeat {
            run_id: &current_seat.run_id,
            repository_id: repository,
            node_id: &current_seat.node_id,
        };
        if !credentials.authenticate(credential, &current_seat, observations, at)
            || !authorize_repository_read(
                node,
                &run.0,
                requested_repo,
                Some(&repository_seat),
                &excluded,
            )
        {
            return None;
        }
        let actor = SeatingActor::Member {
            role: current_run.member_role(&lead).unwrap().clone(),
            member: MemberId(current_seat.member_id),
            session_id: current_seat.session_id,
        };
        Some(
            lifecycle
                .apply_seating_plan(
                    &SeatingCommand {
                        run: &run,
                        command_id: "seat-reviewer",
                        occurred_at: 2,
                        actor: &actor,
                    },
                    &revision,
                    &changes,
                    |binding| {
                        current(observations, binding)
                            && matches!(observations.pane(&binding.pane_id), PaneView::Current(pane)
                        if pane.revision == expected_observation)
                    },
                )
                .await
                .unwrap(),
        )
    };

    let before = storage.read_run_events(&run).await.unwrap();
    for (credential, requested_repo, at) in [
        (&worker_credential, repository, now),
        (&member_token, "other-repository", now),
        (
            &member_token,
            repository,
            now + lifetimes.member_credential(),
        ),
    ] {
        assert!(
            apply(credential, requested_repo, at, &observations)
                .await
                .is_none()
        );
        assert_eq!(storage.read_run_events(&run).await.unwrap(), before);
    }
    let applied = apply(&member_token, repository, now, &observations)
        .await
        .unwrap();
    assert_eq!(
        applied.projection.occupant(&reviewer),
        Some(&reviewer_member)
    );
    assert_eq!(
        applied.projection.seat_binding(&reviewer_member),
        Some(&reviewer_seat)
    );
    let records = storage.read_run_events(&run).await.unwrap();
    assert_eq!(records.len(), before.len() + 2);
    assert!(records[before.len()..].iter().all(|record| {
        record.seating_actor.as_ref()
            == Some(&SeatingActor::Member {
                member: lead.clone(),
                role: coordinator.clone(),
                session_id: lead_seat.session_id.clone(),
            })
    }));

    let replaced = seat("lead-pane", "replacement-session");
    assert_eq!(
        observations.report(
            node,
            generation,
            2,
            ObservationReport::PaneUpdated(observed(&replaced))
        ),
        ReportOutcome::Accepted,
    );
    assert!(
        apply(&member_token, repository, now, &observations)
            .await
            .is_none()
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap(), records);
}
