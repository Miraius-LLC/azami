// Mount as a child module of shared_entry_compat.rs for the disposable PG fixture.
use super::*;

struct FileKeyring;

impl azami_config::CredentialKeyring for FileKeyring {
    fn read(
        &self,
        _: &azami_config::CredentialTarget,
    ) -> Result<Option<azami_config::SecretString>, azami_config::KeyringError> {
        Ok(None)
    }

    fn write(
        &self,
        _: &azami_config::CredentialTarget,
        _: &azami_config::SecretString,
    ) -> Result<(), azami_config::KeyringError> {
        Err(azami_config::KeyringError::Unavailable)
    }
}

#[tokio::test]
#[ignore = "requires a private PostgreSQL 19 restoration and installed CLI"]
async fn measure_team_writes() {
    let database = azami_storage::test_postgres_url("AZAMI_TEST_SURVEY_DATABASE").unwrap();
    let cli = PathBuf::from(std::env::var_os("AZAMI_SURVEY_CLI").unwrap());
    let output = PathBuf::from(std::env::var_os("AZAMI_SURVEY_OUTPUT").unwrap());
    let go = PathBuf::from(std::env::var_os("AZAMI_SURVEY_GO").unwrap());
    let pairs = std::env::var("AZAMI_SURVEY_ROUNDS")
        .unwrap()
        .parse::<i32>()
        .unwrap();
    let benchmark = Path::new(CURRENT);
    let mut fixture = Fixture::start_with_database(benchmark, false, Some(&database), true).await;
    stop(&mut fixture.server).await;
    fixture.listeners = None;
    fixture.server =
        Fixture::spawn(fixture.directory.path(), &cli, false, fixture.health, None).await;

    let path = fixture.directory.path();
    let enrollment = enrolled_worker::seed(&database, &fixture.origin).await;
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    azami_config::CredentialStore::new(Some(path.join("data/azami/credentials")), FileKeyring)
        .save_enrollment(&target, Ok(enrollment.credential.clone()))
        .unwrap();
    azami_config::save_worker_origin(&path.join("config/azami/worker-origin"), &fixture.origin)
        .unwrap();
    azami_config::save_worker_adapter(&path.join("config/azami/config.toml"), "herdr", true, None)
        .unwrap();
    herdr_registration::register(&path.join("config"));
    let herdr = start_fake_herdr(&fixture.socket);
    let (mut worker, seats) =
        start_worker_with_view(&fixture, &cli, |_| true, || fixture_seating_view(&fixture)).await;
    let worker_client = fixture_worker_client(&fixture);

    let formation = "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n";
    let formation_path = path.join("survey-formation.toml");
    std::fs::write(&formation_path, formation).unwrap();
    let formation_path = formation_path.to_str().unwrap();
    let mut out = std::fs::File::create(output).unwrap();
    use std::io::Write as _;
    writeln!(out, "case\tindex\texit\tns\tcode\tconnections\trpcs").unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    let focus = std::env::var("AZAMI_SURVEY_MESSAGE_FOCUS").ok();
    let offline = focus.as_deref() == Some("offline");
    let mut initial_seats = seats;
    if offline {
        let storage = azami_storage::Storage::connect(&database).await.unwrap();
        let node = "survey-offline-node";
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            node,
            &fixture.origin,
            &[77; 32],
        )
        .await
        .unwrap();
        let seat = initial_seats
            .iter_mut()
            .find(|seat| seat.member_id == "reviewer")
            .unwrap();
        seat.target = SeatTarget {
            node_id: node.into(),
            window_id: Some("survey-offline-window".into()),
            ..seat.target.as_option().unwrap().clone()
        }
        .into();
    }
    let mut gate = None;
    for index in -2..pairs {
        if index == 0 {
            let listener = tokio::net::UnixListener::bind(&go).unwrap();
            gate = Some(
                timeout(Duration::from_secs(35 * 60), listener.accept())
                    .await
                    .unwrap()
                    .unwrap()
                    .0,
            );
            std::fs::remove_file(&go).unwrap();
        }
        let seed = format!("survey-seed-{}", index + 2);
        let team_name = format!("survey-team-{}", index + 2);
        let team = azami_client::start_run_id(&seed);
        let mut request = StartRunRequest {
            team_name: seed.clone().into(),
            command_id: seed.clone().into(),
            formation_toml: formation.into(),
            initial_seats: initial_seats.clone(),
            ..Default::default()
        };
        if offline {
            fixture_operator::seed_retained_team(&database, request).await;
            for (label, args, body) in [
                (
                    "message-write-offline-pg",
                    vec![
                        "message",
                        "write",
                        "member",
                        "id=reviewer",
                        "--team",
                        team.as_str(),
                    ],
                    Some("Fixture Message to an offline Worker"),
                ),
                (
                    "message-list-offline-pg",
                    vec!["message", "list", "--team", team.as_str()],
                    None,
                ),
                (
                    "message-list-undelivered-offline-pg",
                    vec!["message", "list", "--undelivered", "--team", team.as_str()],
                    None,
                ),
            ] {
                trace.take_all();
                trace.take_requests();
                let started = std::time::Instant::now();
                let (status, document) = fixture.invoke_from(&cli, PANE, &args, body, false).await;
                let elapsed = started.elapsed().as_nanos();
                let _ = trace.take_all();
                let (connections, rpcs) = trace.take_requests();
                let (receipt, reason) = if body.is_some() {
                    (&document["result"], "notice_reason")
                } else {
                    (&document["messages"][0], "reason")
                };
                let code = receipt[reason].as_str().unwrap_or("-");
                writeln!(
                    out,
                    "{label}\t{index}\t{}\t{elapsed}\t{code}\t{connections}\t{rpcs}",
                    status.code().unwrap_or(-1)
                )
                .unwrap();
                assert!(status.success(), "{document}");
                assert_eq!(receipt["delivery_stage"], "waiting");
                assert_eq!(code, "worker_offline");
            }
            continue;
        }
        let launch = azami_cli::enrolled_create_source((PANE, SESSION), &seed).unwrap();
        request.worker_create = Some(launch).into();
        worker_client.start_run(request).await.unwrap();
        if focus.is_some() {
            let (status, seed) = fixture
                .invoke_from(
                    &cli,
                    REVIEW_PANE,
                    &["message", "write", "coordinator", "--team", team.as_str()],
                    Some("Fixture request for a reply"),
                    false,
                )
                .await;
            assert!(status.success(), "Message seed failed: {seed}");
            let message = seed["result"]["message_id"].as_str().unwrap();
            let (status, incoming) = fixture
                .invoke_from(
                    &cli,
                    PANE,
                    &["message", "read", message, "--team", team.as_str()],
                    None,
                    false,
                )
                .await;
            assert!(status.success(), "Message read failed: {incoming}");
            let sender = incoming["result"]["messages"][0]["source_member_id"]
                .as_str()
                .unwrap();
            let destination = format!("id={sender}");
            for (label, pane, args, body) in [
                (
                    "message-reply-pg",
                    PANE,
                    vec![
                        "message",
                        "write",
                        "member",
                        &destination,
                        "--team",
                        team.as_str(),
                    ],
                    Some("Fixture reply"),
                ),
                (
                    "message-list-pg",
                    PANE,
                    vec!["message", "list", "--team", team.as_str()],
                    None,
                ),
                (
                    "task-write-missing-target-pg",
                    REVIEW_PANE,
                    vec![
                        "task",
                        "write",
                        "-k",
                        "progress",
                        "--team",
                        team.as_str(),
                        "--command-id",
                        "fixture-report",
                    ],
                    Some("Fixture report without a Task"),
                ),
            ] {
                trace.take_all();
                trace.take_requests();
                let started = std::time::Instant::now();
                let (status, document) = fixture.invoke_from(&cli, pane, &args, body, false).await;
                let elapsed = started.elapsed().as_nanos();
                let _ = trace.take_all();
                let (connections, rpcs) = trace.take_requests();
                let code = document["code"].as_str().unwrap_or("-");
                writeln!(
                    out,
                    "{label}\t{index}\t{}\t{elapsed}\t{code}\t{connections}\t{rpcs}",
                    status.code().unwrap_or(-1)
                )
                .unwrap();
                match label {
                    "message-reply-pg" => assert!(status.success(), "{document}"),
                    "message-list-pg" => {
                        assert!(status.success(), "{document}");
                        assert_eq!(document["messages"].as_array().unwrap().len(), 1);
                    }
                    _ => {
                        assert_eq!(status.code(), Some(2), "{document}");
                        assert_eq!(code, "missing_target", "{document}");
                        assert_eq!(document["next_commands"][0], "azami task write --help");
                    }
                }
            }
            let (status, closed) = fixture
                .invoke_from(&cli, PANE, &["team", "close", team.as_str()], None, false)
                .await;
            assert!(status.success(), "{closed}");
            continue;
        }
        let mut created = None;
        for (label, args) in [
            (
                "team-create-pg",
                vec![
                    "team",
                    "create",
                    &team_name,
                    "--team",
                    &seed,
                    "--formation",
                    formation_path,
                ],
            ),
            (
                "team-rename-pg",
                vec![
                    "team",
                    "rename",
                    team.as_str(),
                    "--name",
                    &format!("{seed}-renamed"),
                ],
            ),
            ("team-list-coordinator-pg", vec!["team", "list"]),
            ("team-show-id-pg", vec!["team", "show", team.as_str()]),
            (
                "team-show-unknown-pg",
                vec!["team", "show", "azami-latency-no-such-team"],
            ),
            ("team-close-pg", vec!["team", "close", team.as_str()]),
        ] {
            trace.take_all();
            trace.take_requests();
            let started = std::time::Instant::now();
            let (status, body) = fixture.invoke_from(&cli, PANE, &args, None, false).await;
            let elapsed = started.elapsed().as_nanos();
            let _ = trace.take_all();
            let (connections, rpcs) = trace.take_requests();
            let code = body["code"].as_str().unwrap_or("-");
            writeln!(
                out,
                "{label}\t{index}\t{}\t{elapsed}\t{code}\t{connections}\t{rpcs}",
                status.code().unwrap_or(-1)
            )
            .unwrap();
            if label == "team-create-pg" && status.success() {
                created = body["result"]["team_id"].as_str().map(str::to_owned);
            }
        }
        if let Some(created) = created {
            let _ = fixture
                .invoke_from(&cli, PANE, &["team", "close", &created], None, false)
                .await;
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
    if let Some(mut gate) = gate {
        gate.write_all(b"ok\n").await.unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the launched private admin Server and PostgreSQL"]
async fn measure_node_admin() {
    use azami_storage::code_enrollment::{Registry, Reply, Request, Scope, Start};
    use sha2::{Digest as _, Sha256};
    let database = azami_storage::test_postgres_url("AZAMI_TEST_SURVEY_DATABASE").unwrap();
    let root = PathBuf::from(std::env::var_os("AZAMI_SURVEY_HOME").unwrap());
    let cli = PathBuf::from(std::env::var_os("AZAMI_SURVEY_CLI").unwrap());
    let output = PathBuf::from(std::env::var_os("AZAMI_SURVEY_OUTPUT").unwrap());
    let go = PathBuf::from(std::env::var_os("AZAMI_SURVEY_GO").unwrap());
    let expect = PathBuf::from(std::env::var_os("AZAMI_SURVEY_EXPECT").unwrap());
    let rounds = std::env::var("AZAMI_SURVEY_ROUNDS")
        .unwrap()
        .parse::<i32>()
        .unwrap();
    let origin = "https://127.0.0.1:49871";
    let config = root.join("server-canonical.toml");
    let storage = azami_storage::Storage::connect(&database).await.unwrap();
    let mut out = std::fs::File::create(output).unwrap();
    use std::io::Write as _;
    writeln!(out, "case\tindex\texit\tns\tcode").unwrap();
    let command = |program: &Path| {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", root.join("home"))
            .env("PATH", "/usr/bin:/bin")
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("XDG_RUNTIME_DIR", root.join("runtime"));
        command.kill_on_drop(true);
        command
    };
    let admin = |args: &[&str]| {
        let mut child = command(&cli);
        child
            .args(["--lang", "en", "--json", "server", "node"])
            .args(args)
            .arg("--config")
            .arg(&config);
        child
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        child
    };
    writeln!(out, "phase\tindex\tlaunch_us\tpreview_us\tdecision_us").unwrap();
    let mut gate = None;
    for index in -2..rounds {
        if index == 0 {
            let listener = tokio::net::UnixListener::bind(&go).unwrap();
            gate = Some(
                timeout(Duration::from_secs(35 * 60), listener.accept())
                    .await
                    .unwrap()
                    .unwrap()
                    .0,
            );
            std::fs::remove_file(&go).unwrap();
        }
        // Independent approval attempts share the same local administrator.
        // Reset only the disposable fixture's rate counters outside the timer.
        let reset = Command::new(std::env::var_os("AZAMI_SURVEY_PSQL").unwrap())
            .args([
                &database,
                "-X",
                "-v",
                "ON_ERROR_STOP=1",
                "-c",
                "DELETE FROM azami_enrollment_budget WHERE kind IN ('start', 'review')",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .unwrap();
        assert!(reset.success());
        let source = format!("survey-source-{}", index + 2);
        let fixture_node = enrolled_worker::seed(&database, origin).await.node_id;
        let new_attempt = |purpose| {
            let storage = &storage;
            let source = &source;
            async move {
                let mut random = [0_u8; 32];
                getrandom::fill(&mut random).unwrap();
                let token = hex::encode(random);
                let candidate = Sha256::digest(token.as_bytes()).into();
                let started = storage
                    .code_enrollment(
                        Registry {
                            origin,
                            source,
                            code_key: &[42; 32],
                        },
                        Request::Start(Start {
                            id: &token,
                            requester: random,
                            candidates: vec![(Scope::Worker, candidate)],
                            label: Some(purpose),
                            replacement: None,
                            current_worker: None,
                        }),
                    )
                    .await
                    .unwrap()
                    .unwrap();
                let Reply::Started(started) = started else {
                    panic!("synthetic attempt failed")
                };
                started
            }
        };
        let approval = new_attempt("survey approval".to_owned()).await;
        let cancellation = new_attempt("survey cancellation".to_owned()).await;
        for (label, args) in [
            ("server-node-list-pg", vec!["list"]),
            (
                "server-node-cancel-pg",
                vec!["cancel", &cancellation.attempt.id],
            ),
            ("server-node-delete-pg", vec!["delete", &fixture_node]),
        ] {
            let started = std::time::Instant::now();
            let output = timeout(Duration::from_secs(5), admin(&args).output())
                .await
                .unwrap()
                .unwrap();
            let elapsed = started.elapsed().as_nanos();
            let error =
                serde_json::from_slice::<serde_json::Value>(&output.stderr).unwrap_or_default();
            let code = error["code"].as_str().unwrap_or("-");
            writeln!(
                out,
                "{label}\t{index}\t{}\t{elapsed}\t{code}",
                output.status.code().unwrap_or(-1)
            )
            .unwrap();
        }
        let mut child = command(Path::new("/usr/bin/expect"));
        child
            .arg(&expect)
            .arg(&cli)
            .arg(&config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let started = std::time::Instant::now();
        let mut child = child.spawn().unwrap();
        let values = format!("{}\n{}\n", approval.code.unwrap(), approval.phrase.unwrap());
        child
            .stdin
            .take()
            .unwrap()
            .write_all(values.as_bytes())
            .await
            .unwrap();
        let output = timeout(Duration::from_secs(6), child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        writeln!(
            out,
            "server-node-add-pg\t{index}\t{}\t{}\t-",
            output.status.code().unwrap_or(-1),
            started.elapsed().as_nanos()
        )
        .unwrap();
        if let Ok(phases) = std::str::from_utf8(&output.stdout) {
            let phases = phases.trim();
            if phases.split('\t').count() == 3
                && phases.split('\t').all(|value| value.parse::<u64>().is_ok())
            {
                writeln!(out, "phase-node-add\t{index}\t{phases}").unwrap();
            }
        }
        let _ = admin(&["cancel", &approval.attempt.id]).status().await;
    }
    if let Some(mut gate) = gate {
        gate.write_all(b"ok\n").await.unwrap();
    }
}
