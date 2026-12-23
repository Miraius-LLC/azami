#[path = "../../../../azami/tests/support/fixture_operator.rs"]
mod reconnect_fixture_operator;

#[tokio::test]
#[ignore = "requires disposable PostgreSQL 19 and a separately built CLI"]
async fn postgres_team_close_reconnect_trial() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            let fixture = &*fixture;
            let cli = std::env::var_os("AZAMI_CLOSE_TRIAL_CLI").unwrap();
            let home = tempfile::tempdir().unwrap();
            let bearer = "fixture-operator-for-team-close-reconnect";
            reconnect_fixture_operator::FixtureOperator::register(
                database.url(),
                &fixture.origin,
                bearer,
            )
            .await;
            let _saved_operator = reconnect_fixture_operator::FixtureOperator::save(
                home.path(),
                &fixture.origin,
                bearer,
            );
            let transport = &fixture.transport;
            for round in 0..=20 {
                for condition in ["disconnected", "subscribed", "reconnecting"] {
                    let team = format!("run:{condition}-{round}");
                    let command = format!("close-{condition}-{round}");
                    fixture.seed(&team, "operator").await;
                    transport
                        .lifecycle
                        .rename_team(
                            &RunPrincipal::Operator {
                                operator_id: "operator".into(),
                            },
                            &RunId(team.clone()),
                            &format!("name-{condition}-{round}"),
                            2,
                            &azami_formation::TeamName::parse(&format!("{condition}-{round}"))
                                .unwrap(),
                            || Ok(()),
                        )
                        .await
                        .unwrap();
                    let connect = |generation: &str| {
                        transport.connections.connect(
                            "node",
                            generation,
                            WorkerResources::default(),
                            [
                                WORKER_OBSERVATIONS_CAPABILITY,
                                WORKER_DELIVERY_OFFERS_CAPABILITY,
                                WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                                WORKER_DIRECT_DELIVERY_CAPABILITY,
                            ]
                            .into_iter()
                            .map(str::to_owned)
                            .collect(),
                        );
                    };
                    let subscribe = |generation: &str| {
                        transport.connections.subscribe("node", generation).unwrap()
                    };
                    let observe = |generation: &str| {
                        let generation = generation.to_owned();
                        let team = team.clone();
                        async move {
                            fixture
                                .rpc("WorkerService/ReportObservations", "directory-worker")
                                .body(
                                    encode_proto(&ReportObservationsRequest {
                                        connection_generation: generation,
                                        sequence: 1,
                                        report: Some(
                                            report_observations_request::Report::Snapshot(
                                                Box::new(ObservationSnapshot {
                                                    panes: vec![ObservedPane {
                                                        pane_id: team.clone(),
                                                        window_id: Some("closure-window".into()),
                                                        session: ObservedSession {
                                                            session_id: team,
                                                            ..Default::default()
                                                        }
                                                        .into(),
                                                        ..Default::default()
                                                    }],
                                                    ..Default::default()
                                                }),
                                            ),
                                        ),
                                        ..Default::default()
                                    })
                                    .unwrap(),
                                )
                                .send()
                                .await
                                .unwrap()
                                .error_for_status()
                                .unwrap();
                        }
                    };
                    let generation = format!("generation-{condition}-{round}");
                    connect(&generation);
                    let mut stream = None;
                    match condition {
                        "disconnected" => transport
                            .connections
                            .request_disconnect("node", &generation),
                        "subscribed" => {
                            stream = Some(subscribe(&generation));
                            observe(&generation).await;
                        }
                        "reconnecting" => {
                            let old = subscribe(&generation);
                            connect(&command);
                            drop(old);
                        }
                        _ => unreachable!(),
                    }
                    let member = MemberId("leader".into());
                    let notice = format!("team-close:advance:{command}");
                    let mut close_command = std::process::Command::new(&cli);
                    close_command
                        .env_clear()
                        .env("HOME", home.path())
                        .env("XDG_CONFIG_HOME", home.path().join("xdg"))
                        .env("XDG_DATA_HOME", home.path().join("data"))
                        .env("AZAMI_SERVER_URL", &fixture.origin)
                        .args([
                            "--lang",
                            "en",
                            "--json",
                            "team",
                            "close",
                            &team,
                            "--operator",
                            "--command-id",
                            &command,
                        ]);
                    let close = tokio::task::spawn_blocking(move || {
                        let start = std::time::Instant::now();
                        let output = close_command.output().unwrap();
                        (output, start.elapsed().as_nanos())
                    });
                    let mut handoff = std::pin::pin!(async {
                        if condition == "reconnecting" {
                            super::super::direct_delivery::CLOSE_TRIAL_ADMITTED
                                .notified()
                                .await;
                            stream = Some(subscribe(&command));
                            observe(&command).await;
                        }
                        let Some(stream) = &mut stream else { return };
                        let offer = stream.next().await.unwrap().unwrap();
                        assert_eq!(offer.message.body, "Advance");
                        assert!(
                            !transport
                                .storage
                                .read_run_events(&RunId(team.clone()))
                                .await
                                .unwrap()
                                .iter()
                                .any(|row| matches!(
                                    row.entry.event.transition,
                                    RunTransition::End
                                ))
                        );
                        fixture
                            .rpc(
                                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                                "directory-worker",
                            )
                            .body(
                                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                                    delivery_id: offer.delivery_id,
                                    connection_generation: if condition == "reconnecting" {
                                        command.clone()
                                    } else {
                                        generation.clone()
                                    },
                                    window_id: offer.window_id,
                                    direct_offer_reference: offer.direct_offer_reference,
                                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                                    route: azami_protocol::azami::v1::DirectDeliveryRoute::Terminal
                                        .into(),
                                    ..Default::default()
                                })
                                .unwrap(),
                            )
                            .send()
                            .await
                            .unwrap()
                            .error_for_status()
                            .unwrap();
                    });
                    let (output, elapsed) = tokio::time::timeout(Duration::from_secs(8), async {
                        let cli_result = async { close.await.unwrap() };
                        if condition == "disconnected" {
                            cli_result.await
                        } else {
                            tokio::join!(cli_result, handoff.as_mut()).0
                        }
                    })
                    .await
                    .expect("the isolated close completed within its budget");
                    assert!(output.status.success(), "{condition}: {output:?}");
                    let response: serde_json::Value =
                        serde_json::from_slice(&output.stdout).unwrap();
                    let roles = response["result"]["unconfirmed_notice_roles"].as_array();
                    if condition == "disconnected" {
                        assert_eq!(roles.unwrap(), &[serde_json::json!("lead")]);
                    } else {
                        assert!(roles.is_none_or(Vec::is_empty));
                        assert_eq!(
                            transport
                                .storage
                                .formation_notice_status(&notice, &member)
                                .await,
                            "received"
                        );
                    }
                    assert_eq!(
                        transport
                            .storage
                            .read_run_events(&RunId(team.clone()))
                            .await
                            .unwrap()
                            .iter()
                            .filter(|row| matches!(row.entry.event.transition, RunTransition::End))
                            .count(),
                        1
                    );
                    println!("CLOSE_RECONNECT\t{condition}\t{round}\t0\t{elapsed}");
                }
            }
        })
        .await;
}
