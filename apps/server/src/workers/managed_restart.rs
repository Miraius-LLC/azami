use std::{
    collections::{HashMap, HashSet},
    sync::Weak,
    time::{Duration, Instant},
};

use azami_formation::SeatBinding;
use azami_protocol::azami::v1::{
    ManagedClaudePhase, ManagedRestartStatus, ReportManagedClaudeRequest,
    RequestManagedRestartRequest,
};
use azami_storage::{
    ObservedWindowRebind,
    managed_restart::{ExitedLaunch, RestartIntent, RestartReservation},
};
use uuid::Uuid;

use super::*;
use crate::{observations::PaneView, run_commands::ledger_error};

const EXIT_LEASE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct ManagedLaunches {
    by_pane: HashMap<(String, String), ParentConnection>,
}

struct ParentConnection {
    parent: String,
    id: String,
    worker_generation: Option<String>,
    live: Weak<()>,
    launch: Option<Launch>,
}

struct Launch {
    session: String,
    exited_at: Option<Instant>,
}

impl ManagedLaunches {
    fn exited(&self, binding: &SeatBinding) -> Result<ExitedLaunch, LedgerError> {
        let key = (binding.node_id.clone(), binding.pane_id.clone());
        let connection = self
            .by_pane
            .get(&key)
            .filter(|connection| connection.live.strong_count() != 0)
            .ok_or(LedgerError::ManagedParentUnavailable)?;
        let launch = connection
            .launch
            .as_ref()
            .filter(|launch| launch.session == binding.session_id)
            .ok_or(LedgerError::ManagedParentUnavailable)?;
        let exited = launch.exited_at.ok_or(LedgerError::ManagedChildRunning)?;
        if exited.elapsed() >= EXIT_LEASE {
            return Err(LedgerError::ManagedParentUnavailable);
        }
        Ok(ExitedLaunch {
            parent: connection.parent.clone(),
            session: launch.session.clone(),
        })
    }
}

fn phase(name: &str) -> ManagedRestartStatus {
    ManagedRestartStatus {
        phase: name.into(),
        ..Default::default()
    }
}

fn status(saved: RestartReservation) -> ManagedRestartStatus {
    let successor_member_id = if saved.phase == "seated" {
        saved.successor_id
    } else {
        String::new()
    };
    ManagedRestartStatus {
        command_id: saved.command_id,
        team_id: saved.run_id,
        member_id: saved.member_id,
        phase: saved.phase,
        successor_member_id,
        role_id: saved.role_id,
        ..Default::default()
    }
}

impl WorkerTransport {
    pub(super) async fn request_managed_restart(
        &self,
        pending: &super::formation_entry::PreparedEntry,
        placement: &azami_storage::MemberPlacement,
        proof: &str,
        commit_gate: Option<&Arc<tokio::sync::Mutex<()>>>,
        request: RequestManagedRestartRequest,
    ) -> Result<ManagedRestartStatus, ConnectError> {
        if Uuid::parse_str(&request.command_id).is_err() {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        let seat = &placement.seat;
        let origin = pending.origin.as_str();
        let successor_session = Uuid::new_v4().to_string();
        let successor_member = format!("member-{}", Uuid::new_v4());
        let target = MemberId(request.member_id);
        let saved = self
            .storage
            .managed_restart_request(
                (&request.command_id, &target),
                (
                    &seat.run,
                    &seat.member,
                    &pending.binding,
                    (origin, &pending.worker_digest),
                ),
                request.fresh.then_some(RestartIntent {
                    origin,
                    successor_session: &successor_session,
                    successor_member: &successor_member,
                }),
                commit_gate,
                |binding| {
                    self.managed_launches
                        .lock()
                        .expect("managed launch registry")
                        .exited(binding)
                },
                |current| {
                    if current != placement.event_id {
                        return Err(LedgerError::FormationPreparationRejected);
                    }
                    self.confirm_entry_live(pending)?;
                    self.consume_entry_proof(pending, proof)
                        .map_err(|_| LedgerError::FormationPreparationRejected)
                },
            )
            .await
            .map_err(ledger_error)?;
        let mut response = saved.map_or_else(|| phase("missing"), status);
        response.team_id = seat.run.0.clone();
        response.member_id = target.0;
        response.command_id = request.command_id;
        Ok(response)
    }

    fn managed_claude_revision(
        &self,
        binding: &SeatBinding,
        require_full_observation: bool,
    ) -> Option<(String, String)> {
        self.connections
            .with_active_projection(&binding.node_id, |generation, projection| {
                let PaneView::Current(pane) = projection.pane(&binding.pane_id) else {
                    return None;
                };
                let session = pane.observation.session.as_ref()?;
                let revision = if require_full_observation {
                    projection.current_input_binding_revision(
                        &binding.node_id,
                        &binding.pane_id,
                        &binding.session_id,
                    )?
                } else {
                    &pane.revision
                };
                (session.session_id == binding.session_id
                    && session.agent_runtime_id.as_deref() == Some("claude-code"))
                .then(|| (generation.to_owned(), revision.opaque_token()))
            })
            .flatten()
    }

    async fn confirm_managed_replacement(
        &self,
        binding: &SeatBinding,
        revision: &(String, String),
        coordinator: &SeatBinding,
        parent_live: impl FnOnce() -> bool,
    ) -> Result<tokio::sync::RwLockReadGuard<'_, ()>, LedgerError> {
        let guard = self.connections.create_observations.read().await;
        (parent_live()
            && self.managed_claude_revision(binding, true).as_ref() == Some(revision)
            && discovery_revision(&self.connections, coordinator).is_some())
        .then_some(guard)
        .ok_or(LedgerError::TargetSessionIneligible)
    }

    async fn queue_managed_replacement_dispatch(&self, restart: &RestartReservation) {
        // Both placements are in the same terminal. Its dispatch queue
        // withdraws the old offers before it dispatches to the successor.
        if let Some((generation, _)) = self.connections.direct_gate(&restart.node_id) {
            self.queue_observed_direct_dispatch(
                &restart.node_id,
                &generation,
                false,
                &HashSet::from([restart.pane_id.clone()]),
                ObservedWindowRebind {
                    retired_placements: HashSet::from([restart.placement.clone()]),
                    ..Default::default()
                },
            );
        }
        let team = RunId(restart.run_id.clone());
        match self.storage.pending_moved_message_senders(&team).await {
            Ok(recipients) => {
                for recipient in recipients {
                    self.wake_direct(recipient);
                }
            }
            Err(error) => {
                tracing::warn!(%error, "Could not read committed delivery notices for changed seats");
            }
        }
    }

    pub(super) async fn watch_managed_claude(
        &self,
        ctx: RequestContext,
        request: ReportManagedClaudeRequest,
    ) -> ServiceResult<ServiceStream<impl Encodable<ManagedRestartStatus> + Send + use<>>> {
        use futures_util::StreamExt as _;

        if request.pane_id.is_empty() || Uuid::parse_str(&request.parent_id).is_err() {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        let node = self.authenticate(&ctx).await?;
        let id = Uuid::new_v4().to_string();
        let live = Arc::new(());
        let worker_generation = self
            .connections
            .with_active_projection(&node, |generation, _| generation.to_owned());
        // A continuing Worker can restore its accepted Running report before
        // reporting exit. An initial watch has no such binding.
        let launch = if request.binding_session_id.is_empty() {
            None
        } else {
            if request.phase.as_known() != Some(ManagedClaudePhase::Running)
                || Uuid::parse_str(&request.session_id).is_err()
            {
                return Err(ConnectError::invalid_argument("invalid_arguments"));
            }
            if worker_generation.is_none() {
                return Err(ConnectError::unavailable("worker_generation_unavailable"));
            }
            Some(Launch {
                session: request.binding_session_id,
                exited_at: None,
            })
        };
        let mut parents = self
            .managed_launches
            .lock()
            .expect("managed launch registry");
        parents
            .by_pane
            .retain(|_, connection| connection.live.strong_count() != 0);
        parents.by_pane.insert(
            (node, request.pane_id),
            ParentConnection {
                parent: request.parent_id,
                id: id.clone(),
                worker_generation,
                live: Arc::downgrade(&live),
                launch,
            },
        );
        let stream = futures_util::stream::once(async move {
            Ok(ManagedRestartStatus {
                parent_connection: id,
                ..Default::default()
            })
        })
        .chain(futures_util::stream::once(async move {
            let _live = live;
            std::future::pending::<Result<ManagedRestartStatus, ConnectError>>().await
        }));
        Response::ok(Box::pin(stream) as ServiceStream<_>)
    }

    pub(super) async fn report_managed_claude(
        &self,
        ctx: RequestContext,
        request: ReportManagedClaudeRequest,
    ) -> Result<ManagedRestartStatus, ConnectError> {
        if request.pane_id.is_empty()
            || Uuid::parse_str(&request.parent_id).is_err()
            || Uuid::parse_str(&request.session_id).is_err()
            || request.binding_session_id.is_empty()
        {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let binding = SeatBinding {
            window_id: None,
            node_id: node.clone(),
            pane_id: request.pane_id,
            session_id: request.binding_session_id,
        };
        let pane = (node.clone(), binding.pane_id.clone());
        let key = ExitedLaunch {
            parent: request.parent_id,
            session: binding.session_id.clone(),
        };
        let native_exit = request.phase.as_known() == Some(ManagedClaudePhase::Exited)
            && azami_formation::PlainClaudeSession::parse(&key.session).is_some();
        let exit_generation = if native_exit {
            let Some(generation) = self
                .connections
                .with_active_projection(&node, |generation, _| generation.to_owned())
            else {
                return Ok(phase("unobserved"));
            };
            Some(generation)
        } else {
            None
        };
        let is_current = |connection: &ParentConnection| {
            connection.parent == key.parent
                && connection.id == request.parent_connection
                && connection.live.strong_count() != 0
                && exit_generation.as_ref().is_none_or(|generation| {
                    connection.worker_generation.as_ref() == Some(generation)
                })
        };
        let parent_live = || {
            self.managed_launches
                .lock()
                .expect("managed launch registry")
                .by_pane
                .get(&pane)
                .is_some_and(is_current)
        };
        if !parent_live() {
            return Ok(phase("unobserved"));
        }
        match request.phase.as_known() {
            Some(ManagedClaudePhase::Running) => {
                if self.managed_claude_revision(&binding, false).is_none() {
                    return Ok(phase("unobserved"));
                }
                let mut launches = self
                    .managed_launches
                    .lock()
                    .expect("managed launch registry");
                let Some(connection) = launches
                    .by_pane
                    .get_mut(&pane)
                    .filter(|entry| is_current(entry))
                else {
                    return Ok(phase("unobserved"));
                };
                if connection.launch.as_ref().is_some_and(|launch| {
                    launch.session == key.session && launch.exited_at.is_some()
                }) {
                    return Ok(phase("unobserved"));
                }
                connection.launch = Some(Launch {
                    session: key.session.clone(),
                    exited_at: None,
                });
                Ok(phase("running"))
            }
            Some(ManagedClaudePhase::Exited) => {
                {
                    let mut launches = self
                        .managed_launches
                        .lock()
                        .expect("managed launch registry");
                    let Some(connection) = launches
                        .by_pane
                        .get_mut(&pane)
                        .filter(|entry| is_current(entry))
                    else {
                        return Ok(phase("unobserved"));
                    };
                    if connection
                        .launch
                        .as_ref()
                        .map_or(native_exit, |launch| launch.session != key.session)
                    {
                        return Ok(phase("unobserved"));
                    }
                    connection.launch = Some(Launch {
                        session: key.session.clone(),
                        exited_at: Some(Instant::now()),
                    });
                }
                let saved = self
                    .storage
                    .claim_managed_restart(
                        (&node, &binding.pane_id),
                        (origin, &digest),
                        &key,
                        |parent, coordinator| {
                            let node = &node;
                            let key = &key;
                            let binding = &binding;
                            let exit_generation = &exit_generation;
                            async move {
                                let guard = self.connections.create_observations.read().await;
                                (parent_live()
                                    && discovery_revision(&self.connections, &coordinator)
                                        .is_some()
                                    && self
                                        .managed_launches
                                        .lock()
                                        .expect("managed launch registry")
                                        .exited(binding)
                                        .is_ok_and(|launch| launch.parent == parent)
                                    && self.connections.with_active_projection(
                                        node,
                                        |generation, projection| {
                                            if exit_generation
                                                .as_deref()
                                                .is_some_and(|expected| expected != generation)
                                            {
                                                return false;
                                            }
                                            match projection.pane(&binding.pane_id) {
                                                PaneView::Current(pane) => {
                                                    pane.observation.session.as_ref().is_none_or(
                                                        |session| session.session_id == key.session,
                                                    )
                                                }
                                                PaneView::Unavailable => {
                                                    native_exit && projection.is_current()
                                                }
                                                PaneView::Stale(_) => false,
                                            }
                                        },
                                    ) == Some(true))
                                .then_some(guard)
                            }
                        },
                    )
                    .await
                    .map_err(ledger_error)?;
                Ok(saved.map_or_else(
                    || phase("waiting"),
                    |saved| ManagedRestartStatus {
                        successor_session_id: saved.successor_session.clone(),
                        ..status(saved)
                    },
                ))
            }
            Some(ManagedClaudePhase::Started) => {
                let Some(revision) = self.managed_claude_revision(&binding, true) else {
                    return Ok(phase("unobserved"));
                };
                let original = ExitedLaunch {
                    parent: key.parent.clone(),
                    session: request.exited_session_id,
                };
                let observed_binding = &binding;
                let result = self
                    .storage
                    .complete_managed_restart(
                        &node,
                        (origin, &digest),
                        (&request.command_id, &original),
                        (&binding, &request.session_id),
                        |coordinator| async move {
                            self.confirm_managed_replacement(
                                observed_binding,
                                &revision,
                                &coordinator,
                                parent_live,
                            )
                            .await
                        },
                    )
                    .await
                    .map_err(ledger_error)?;
                if result.phase == "seated" {
                    self.queue_managed_replacement_dispatch(&result).await;
                }
                Ok(status(result))
            }
            Some(ManagedClaudePhase::NoStart | ManagedClaudePhase::Unseated) => {
                let original = ExitedLaunch {
                    parent: key.parent.clone(),
                    session: request.exited_session_id,
                };
                let result = self
                    .storage
                    .finish_managed_restart_unseated(
                        &node,
                        (origin, &digest),
                        (&request.command_id, &original, &request.session_id),
                        request.phase.as_known() == Some(ManagedClaudePhase::NoStart),
                        parent_live,
                    )
                    .await
                    .map_err(ledger_error)?;
                self.withdraw_moved_direct_offers(&RunId(result.run_id.clone()))
                    .await;
                Ok(status(result))
            }
            _ => Err(ConnectError::invalid_argument("invalid_arguments")),
        }
    }
}

#[cfg(test)]
mod tests {
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_formation::{FormationDefinition, RoleId, RunStart, SeatingActor, SeatingChange};
    use azami_protocol::azami::v1::{
        ObservationSnapshot, ObservedPane, ObservedSession, report_observations_request,
    };

    use super::*;

    #[tokio::test]
    async fn native_exit_refuses_a_stale_generation_and_a_different_launch() {
        let database = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Arc::new(Storage::connect(database.url()).await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let origin = "http://127.0.0.1:8000";
        let secret = "managed-exit-fixture";
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            "node",
            origin,
            &digest(secret),
        )
        .await
        .unwrap();
        let transport = WorkerTransport::new(
            storage,
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes {
                client: None,
                worker: None,
            },
        );
        transport
            .connections
            .connect("node", "current", Default::default(), vec![]);
        let parent = "10000000-0000-4000-8000-000000000001";
        let session = "20000000-0000-4000-8000-000000000001";
        let binding = format!("claude:tty:42:123:{session}");
        let pane = ("node".into(), "native".into());
        let live = Arc::new(());
        let report = async |binding_session_id: String| {
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                axum::http::header::AUTHORIZATION,
                format!("Bearer {secret}").parse().unwrap(),
            );
            let mut extensions = axum::http::Extensions::new();
            extensions.insert(RequestOrigin(origin.into()));
            transport
                .report_managed_claude(
                    RequestContext::new(headers).with_extensions(extensions),
                    ReportManagedClaudeRequest {
                        pane_id: "native".into(),
                        parent_id: parent.into(),
                        parent_connection: "watch".into(),
                        phase: ManagedClaudePhase::Exited.into(),
                        session_id: session.into(),
                        binding_session_id,
                        ..Default::default()
                    },
                )
                .await
                .unwrap()
                .phase
        };
        for (generation, reported) in [
            ("retired", binding.clone()),
            ("current", "claude:tty:42:123:another-session".into()),
        ] {
            transport.managed_launches.lock().unwrap().by_pane.insert(
                pane.clone(),
                ParentConnection {
                    parent: parent.into(),
                    id: "watch".into(),
                    worker_generation: Some(generation.into()),
                    live: Arc::downgrade(&live),
                    launch: Some(Launch {
                        session: binding.clone(),
                        exited_at: None,
                    }),
                },
            );
            assert_eq!(report(reported).await, "unobserved");
            assert!(
                transport
                    .managed_launches
                    .lock()
                    .unwrap()
                    .exited(&SeatBinding {
                        node_id: "node".into(),
                        pane_id: "native".into(),
                        session_id: binding.clone(),
                        window_id: None,
                    })
                    .is_err_and(|error| matches!(error, LedgerError::ManagedChildRunning))
            );
        }
    }

    #[tokio::test]
    async fn managed_restart_rolls_back_when_the_replacement_observation_becomes_continuity_only() {
        exercise_managed_restart(false).await;
    }

    #[tokio::test]
    async fn managed_restart_reply_does_not_wait_for_an_unrelated_node() {
        exercise_managed_restart(true).await;
    }

    async fn exercise_managed_restart(block_other_node: bool) {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let origin = "http://127.0.0.1:8000";
        let secret = "fixture-managed-restart";
        let token = digest(secret);
        azami_storage::test_fixtures::seed_enrolled_worker(&storage, "node", origin, &token)
            .await
            .unwrap();
        let transport = WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes {
                client: None,
                worker: None,
            },
        );
        transport.connections.connect(
            "node",
            "generation",
            Default::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
        );
        let team = RunId("run:restart-observation".into());
        let coordinator = MemberId("leader".into());
        let member = MemberId("member".into());
        let leader = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "lead".into(),
            session_id: "lead-session".into(),
        };
        let old = SeatBinding {
            window_id: None,
            pane_id: "member".into(),
            session_id: "old-session".into(),
            ..leader.clone()
        };
        let replacement = SeatBinding {
            window_id: None,
            session_id: "replacement-session".into(),
            ..old.clone()
        };
        let launch = ExitedLaunch {
            parent: "10000000-0000-4000-8000-000000000001".into(),
            session: old.session_id.clone(),
        };
        transport.lifecycle.start_with_seating(
            &SeatingCommand {
                run: &team,
                command_id: "start",
                occurred_at: 1,
                actor: &SeatingActor::Operator { operator_id: "operator".into() },
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'work'\n",
                    ).unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "0.0.3".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![
                    SeatingChange::Add { role: RoleId("lead".into()), member: coordinator.clone(), binding: leader.clone() },
                    SeatingChange::Add { role: RoleId("work".into()), member: member.clone(), binding: old },
                ],
            },
            |_| true,
        ).await.unwrap();
        let command = "restart";
        let native_uuid = "20000000-0000-4000-8000-000000000001";
        let worker = (origin, &token);
        let actor = (&team, &coordinator, &leader, worker);
        let reservation = storage
            .managed_restart_request(
                (command, &member),
                actor,
                Some(RestartIntent {
                    origin,
                    successor_session: native_uuid,
                    successor_member: "successor",
                }),
                None,
                |_| Ok(launch.clone()),
                |_| Ok(()),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            storage
                .claim_managed_restart(("node", "member"), worker, &launch, |_, _| async {
                    Some(())
                })
                .await
                .unwrap()
                .unwrap()
                .phase,
            "claimed"
        );
        let publish = |sequence, continuity_only| {
            let panes = [(&leader, false), (&replacement, continuity_only)].map(
                |(binding, continuity_only)| ObservedPane {
                    pane_id: binding.pane_id.clone(),
                    session: ObservedSession {
                        session_id: binding.session_id.clone(),
                        agent_runtime_id: Some("claude-code".into()),
                        continuity_only,
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                },
            );
            transport
                .connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "generation".into(),
                        sequence,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: panes.into(),
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    },
                )
                .unwrap();
        };
        publish(1, false);
        let revision = transport
            .managed_claude_revision(&replacement, true)
            .unwrap();
        let before = storage.read_run_events(&team).await.unwrap();
        let complete = async |downgrade| {
            storage
                .complete_managed_restart(
                    "node",
                    worker,
                    (command, &launch),
                    (&replacement, native_uuid),
                    async |coordinator| {
                        if downgrade {
                            // The transaction has staged the Transfer. The observation
                            // can change until the final read guard is acquired.
                            publish(2, true);
                            assert_eq!(
                                transport
                                    .managed_claude_revision(&replacement, false)
                                    .as_ref(),
                                Some(&revision)
                            );
                        }
                        transport
                            .confirm_managed_replacement(
                                &replacement,
                                &revision,
                                &coordinator,
                                || true,
                            )
                            .await
                    },
                )
                .await
        };
        assert!(matches!(
            complete(true).await,
            Err(LedgerError::TargetSessionIneligible)
        ));
        assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
        assert_eq!(
            storage
                .managed_restart_request(
                    (command, &member),
                    actor,
                    None,
                    None,
                    |_| Ok(launch.clone()),
                    |_| Ok(())
                )
                .await
                .unwrap()
                .unwrap()
                .phase,
            "claimed"
        );
        publish(3, false);
        if !block_other_node {
            let result = complete(false).await.unwrap();
            assert_eq!(result.phase, "seated");
            let current = transport.lifecycle.load_run(&team).await.unwrap().unwrap();
            assert_eq!(
                current.seat_binding(&MemberId(result.successor_id)),
                Some(&replacement)
            );
            return;
        }

        transport.connections.connect(
            "unrelated",
            "other-generation",
            Default::default(),
            vec![azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.into()],
        );
        let _subscription = transport
            .connections
            .subscribe("unrelated", "other-generation")
            .unwrap();
        let unrelated = transport.connections.direct_gate("unrelated").unwrap().1;
        let blocked = unrelated.lock().await;
        let mut target = transport
            .connections
            .subscribe("node", "generation")
            .unwrap();
        let gate = transport.connections.direct_gate("node").unwrap().1;
        let held_target = gate.lock().await;
        assert!(transport.connections.send_direct(
            "node",
            "generation",
            reservation.placement,
            Delivery {
                delivery_id: "old-offer".into(),
                run_id: team.0.clone(),
                member_id: member.0.clone(),
                pane_id: replacement.pane_id.clone(),
                expected_session_id: launch.session.clone(),
                action: azami_protocol::azami::v1::DeliveryAction::DirectHandOff.into(),
                ..Default::default()
            },
            None,
        ));
        use futures_util::{FutureExt as _, StreamExt as _};
        assert_eq!(
            target
                .next()
                .now_or_never()
                .unwrap()
                .unwrap()
                .unwrap()
                .delivery_id,
            "old-offer"
        );

        let live = Arc::new(());
        transport.managed_launches.lock().unwrap().by_pane.insert(
            (replacement.node_id.clone(), replacement.pane_id.clone()),
            ParentConnection {
                parent: launch.parent.clone(),
                id: "watch".into(),
                worker_generation: Some("generation".into()),
                live: Arc::downgrade(&live),
                launch: None,
            },
        );
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {secret}").parse().unwrap(),
        );
        let mut extensions = axum::http::Extensions::new();
        extensions.insert(RequestOrigin(origin.into()));
        let started = transport.report_managed_claude(
            RequestContext::new(headers).with_extensions(extensions),
            ReportManagedClaudeRequest {
                pane_id: replacement.pane_id.clone(),
                parent_id: launch.parent.clone(),
                parent_connection: "watch".into(),
                phase: ManagedClaudePhase::Started.into(),
                session_id: native_uuid.into(),
                binding_session_id: replacement.session_id.clone(),
                command_id: command.into(),
                exited_session_id: launch.session,
                ..Default::default()
            },
        );
        tokio::pin!(started);
        let reply = tokio::time::timeout(Duration::from_secs(6), &mut started).await;
        let current = transport.lifecycle.load_run(&team).await.unwrap().unwrap();
        assert_eq!(
            current.seat_binding(&MemberId("successor".into())),
            Some(&replacement)
        );
        assert!(current.seat_binding(&member).is_none());
        let result = reply
            .expect("the committed restart must reply even while dispatch is blocked")
            .unwrap();
        assert_eq!(result.phase, "seated");
        assert_eq!(result.successor_member_id, "successor");
        assert!(target.next().now_or_never().is_none());
        drop(held_target);
        let withdrawal = tokio::time::timeout(Duration::from_secs(2), target.next())
            .await
            .expect("the committed restart must withdraw the old offer on its Node")
            .unwrap()
            .unwrap();
        assert_eq!(withdrawal.delivery_id, "old-offer");
        assert_eq!(
            withdrawal.action.as_known(),
            Some(azami_protocol::azami::v1::DeliveryAction::WithdrawDirect)
        );
        assert!(target.next().now_or_never().is_none());
        drop(blocked);
    }
}
