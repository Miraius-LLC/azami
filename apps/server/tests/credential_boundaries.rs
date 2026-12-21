use std::time::{Duration, Instant};

use azami_config::ServerCredentialLifetimes;
#[test]
fn a_return_to_the_same_observed_binding_does_not_revive_old_bearers() {
    use azami_server::observations::{
        ObservationProjection, ObservationReport, PaneObservation, SessionObservation,
    };
    use azami_server::worker_access::{MemberBinding, MemberCredentials, PendingMemberCredential};

    let binding = |pane: &str, placement: &str| MemberBinding {
        node_id: "node".into(),
        run_id: "run".into(),
        member_id: "lead".into(),
        pane_id: pane.into(),
        session_id: format!("session-{pane}"),
        window_id: None,
        placement_event: placement.into(),
    };
    let a = binding("a", "old-a");
    let b = binding("b", "old-b");
    let returned = binding("a", "new-a");
    let pane = |seat: &MemberBinding| PaneObservation {
        window_id: None,
        workspace_id: None,
        pane_id: seat.pane_id.clone(),
        label: None,
        owned_launch: None,
        session: Some(SessionObservation {
            window_rebind_verified: false,
            session_id: seat.session_id.clone(),
            agent_runtime_id: None,
            activity: None,
            continuity_only: false,
            foreground_launch: None,
            reconnect_source: None,
        }),
    };
    let mut projection = ObservationProjection::new("node", "generation");
    projection.report(
        "node",
        "generation",
        1,
        ObservationReport::Snapshot(vec![pane(&a), pane(&b)]),
    );
    let now = Instant::now();
    let lifetimes = ServerCredentialLifetimes::resolve(None, None).unwrap();
    let mut credentials = MemberCredentials::default();
    let mut issue = |seat: &MemberBinding| {
        let authorization = PendingMemberCredential::prepare("node", seat, &projection)
            .unwrap()
            .confirm("node", seat, seat, &projection, now, lifetimes)
            .unwrap();
        credentials
            .issue(authorization, seat, &projection, now)
            .unwrap()
            .unwrap()
    };
    let old_a = issue(&a);
    let old_b = issue(&b);
    let new_a = issue(&returned);
    let old_pending = PendingMemberCredential::prepare("node", &a, &projection).unwrap();
    assert!(
        old_pending
            .confirm("node", &a, &returned, &projection, now, lifetimes)
            .is_none()
    );
    assert!(!credentials.authenticate(&old_a, &returned, &projection, now));
    assert!(!credentials.authenticate(&old_b, &returned, &projection, now));
    assert!(credentials.authenticate(&new_a, &returned, &projection, now));
}

#[test]
fn a_returning_old_window_cannot_prepare_a_credential_for_the_new_seat() {
    use azami_server::observations::{
        ObservationProjection, ObservationReport, PaneObservation, SessionObservation,
    };
    use azami_server::worker_access::{MemberBinding, PendingMemberCredential};

    let seat = MemberBinding {
        node_id: "node".into(),
        run_id: "run".into(),
        member_id: "lead".into(),
        pane_id: "same-pane".into(),
        session_id: "same-conversation".into(),
        window_id: Some("new-window".into()),
        placement_event: "new-placement".into(),
    };
    let pane = |window: &str| PaneObservation {
        window_id: Some(window.into()),
        workspace_id: None,
        pane_id: seat.pane_id.clone(),
        label: None,
        owned_launch: None,
        session: Some(SessionObservation {
            window_rebind_verified: false,
            session_id: seat.session_id.clone(),
            agent_runtime_id: None,
            activity: None,
            continuity_only: false,
            foreground_launch: None,
            reconnect_source: None,
        }),
    };
    let mut observation = ObservationProjection::new("node", "generation");
    observation.report(
        "node",
        "generation",
        1,
        ObservationReport::Snapshot(vec![pane("new-window")]),
    );
    let pending = PendingMemberCredential::prepare("node", &seat, &observation).unwrap();
    observation.report(
        "node",
        "generation",
        2,
        ObservationReport::Snapshot(vec![pane("old-window")]),
    );
    let lifetimes = ServerCredentialLifetimes::resolve(None, None).unwrap();
    assert!(
        pending
            .confirm(
                "node",
                &seat,
                &seat,
                &observation,
                Instant::now(),
                lifetimes
            )
            .is_none()
    );
    assert!(PendingMemberCredential::prepare("node", &seat, &observation).is_none());
}

#[test]
fn a_return_to_the_same_observed_binding_does_not_revive_old_bearers_after_refresh() {
    use azami_server::observations::{
        ObservationProjection, ObservationReport, PaneObservation, SessionObservation,
    };
    use azami_server::worker_access::{MemberBinding, MemberCredentials, PendingMemberCredential};

    let binding = |pane: &str, placement: &str| MemberBinding {
        node_id: "node".into(),
        run_id: "run".into(),
        member_id: "lead".into(),
        pane_id: pane.into(),
        session_id: format!("session-{pane}"),
        window_id: None,
        placement_event: placement.into(),
    };
    let a = binding("a", "old-a");
    let b = binding("b", "old-b");
    let returned = binding("a", "new-a");
    let pane = |seat: &MemberBinding| PaneObservation {
        owned_launch: None,
        pane_id: seat.pane_id.clone(),
        window_id: None,
        workspace_id: None,
        label: None,
        session: Some(SessionObservation {
            window_rebind_verified: false,
            session_id: seat.session_id.clone(),
            agent_runtime_id: None,
            activity: None,
            continuity_only: false,
            foreground_launch: None,
            reconnect_source: None,
        }),
    };
    let mut projection = ObservationProjection::new("node", "generation");
    projection.report(
        "node",
        "generation",
        1,
        ObservationReport::Snapshot(vec![pane(&a), pane(&b)]),
    );
    let now = Instant::now();
    let lifetimes = ServerCredentialLifetimes::resolve(None, None).unwrap();
    let mut credentials = MemberCredentials::default();
    let mut issue = |seat: &MemberBinding| {
        let authorization = PendingMemberCredential::prepare("node", seat, &projection)
            .unwrap()
            .confirm("node", seat, seat, &projection, now, lifetimes)
            .unwrap();
        credentials
            .issue(authorization, seat, &projection, now)
            .unwrap()
            .unwrap()
    };
    let old_a = issue(&a);
    let old_b = issue(&b);
    let new_a = issue(&returned);
    let old_pending = PendingMemberCredential::prepare("node", &a, &projection).unwrap();
    assert!(
        old_pending
            .confirm("node", &a, &returned, &projection, now, lifetimes)
            .is_none()
    );
    assert!(!credentials.authenticate(&old_a, &returned, &projection, now));
    assert!(!credentials.authenticate(&old_b, &returned, &projection, now));
    assert!(credentials.authenticate(&new_a, &returned, &projection, now));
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
            enrolled_create: None,
        },
    )
    .unwrap();
    assert!(MemberBinding::from_run(&run, &member, "placement").is_none());
    run.apply_seating_plan(&[SeatingChange::Add {
        role: RoleId("coordinator".into()),
        member: member.clone(),
        binding: SeatBinding {
            window_id: None,
            node_id: "node-1".into(),
            pane_id: "pane-1".into(),
            session_id: "session-1".into(),
        },
    }])
    .unwrap();
    let binding = MemberBinding::from_run(&run, &member, "placement").unwrap();
    let pane = |session_id: &str| PaneObservation {
        pane_id: binding.pane_id.clone(),
        window_id: None,
        workspace_id: None,
        label: None,
        owned_launch: None,
        session: Some(SessionObservation {
            window_rebind_verified: false,
            continuity_only: false,
            session_id: session_id.into(),
            agent_runtime_id: None,
            activity: None,
            foreground_launch: None,
            reconnect_source: None,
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
        ObservationReport::PaneUpdated(Box::new(pane("session-2"))),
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
        window_id: None,
        node_id: node.into(),
        pane_id: pane.into(),
        session_id: session.into(),
    };
    let lead_seat = seat("lead-pane", "lead-session");
    let reviewer_seat = seat("reviewer-pane", "reviewer-session");
    let observed = |binding: &SeatBinding| PaneObservation {
        pane_id: binding.pane_id.clone(),
        window_id: None,
        workspace_id: None,
        label: None,
        owned_launch: None,
        session: Some(SessionObservation {
            window_rebind_verified: false,
            continuity_only: false,
            session_id: binding.session_id.clone(),
            agent_runtime_id: None,
            activity: None,
            foreground_launch: None,
            reconnect_source: None,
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
    let _reader = storage.register_ledger_reader().await.unwrap();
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
                enrolled_create: None,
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
    let binding = MemberBinding::from_run(&initial.projection, &lead, "placement").unwrap();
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

    // A registered Worker's credential is still outside the Member bearer store.
    let origin = "https://example.com";
    let worker_credential = SecretString::from("worker-enrollment-fixture");
    let worker_digest = {
        use secrecy::ExposeSecret as _;
        use sha2::{Digest as _, Sha256};
        Sha256::digest(worker_credential.expose_secret().as_bytes()).into()
    };
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &worker_digest)
        .await
        .unwrap();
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
        let current_seat = MemberBinding::from_run(&current_run, &lead, "placement").unwrap();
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
            ObservationReport::PaneUpdated(Box::new(observed(&replaced)))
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
