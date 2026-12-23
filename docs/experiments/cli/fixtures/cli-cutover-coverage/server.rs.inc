
#[tokio::test]
async fn cutover_latency_server_commands() {
    use std::time::Instant;
    use azami_server::enrollment_admin::{self, Request, Response};

    let binary = std::env::var_os("AZAMI_CUTOVER_CLI").unwrap();
    let rounds = std::env::var("AZAMI_CUTOVER_ROUNDS").unwrap().parse::<u32>().unwrap();
    let ca = FixtureCa::new();
    println!("case\tindex\texit\tns\tload1\tload5\tload15\treason");
    let sample = async |home: &std::path::Path, round: u32, name: &str, args: &[&str]| {
        let mut command = tokio::process::Command::new(&binary);
        command.env_clear().env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("PATH", "/usr/bin:/bin").current_dir(home)
            .args(["--lang", "en", "--json"]).args(args)
            .kill_on_drop(true).stdin(Stdio::null());
        let start = Instant::now();
        let output = tokio::time::timeout(Duration::from_secs(10), command.output())
            .await.unwrap().unwrap();
        let elapsed = start.elapsed();
        let body: serde_json::Value = serde_json::from_slice(
            if output.status.success() { &output.stdout } else { &output.stderr },
        ).unwrap_or_default();
        println!("{name}\t{round}\t{}\t{}\t\t\t\t{}",
            output.status.code().unwrap_or(-1), elapsed.as_nanos(), body["code"].as_str().unwrap_or(""));
        body
    };
    for round in 0..=rounds {
        let scratch = tempfile::tempdir_in("/tmp").unwrap();
        let home = scratch.path().canonicalize().unwrap();
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let mut server = Server::start_with_database(&home.join("server"), &ca, false, Some(database.url()), false)
            .await;
        let config = server.config.to_str().unwrap();
        let client = CodeEnrollmentClient::new(&server.origin, 4_000).unwrap()
            .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap()).unwrap();
        let candidate = format!("cutover-enrolled-worker-synthetic-fixture-{round}");
        let digest: [u8; 32] = Sha256::digest(&candidate).into();
        let node = format!("node:{}", hex::encode(digest));
        let storage = azami_storage::Storage::connect(database.url()).await.unwrap();
        azami_storage::test_fixtures::seed_enrolled_worker(&storage, &node, &server.origin, &digest)
            .await.unwrap();
        drop(storage);
        let pending = async |start_id: &str| {
            client.start(StartCodeEnrollmentRequest {
                start_id: start_id.into(),
                requester_proof: vec![42; 32],
                candidates: vec![CodeEnrollmentCandidate {
                    scope: EnrollmentScope::Worker.into(),
                    bearer_digest: Sha256::digest(start_id).to_vec(),
                    ..Default::default()
                }],
                ..Default::default()
            }, None).await.unwrap()
        };
        let cancel = pending("cutover-synthetic-cancel").await;
        let approve = pending("cutover-synthetic-approve").await;
        let listing = sample(&home, round, "server-node-list", &["server", "node", "list", "--config", config]).await;
        if let Some(nodes) = listing["result"]["nodes"].as_array() {
            assert!(nodes.iter().any(|entry| entry["id"] == node));
        }
        sample(&home, round, "server-node-cancel",
            &["server", "node", "cancel", &cancel.attempt.attempt_id, "--config", config]).await;
        sample(&home, round, "server-node-delete",
            &["server", "node", "delete", &node, "--config", config]).await;
        sample(&home, round, "server-show", &["server", "show", "--config", config]).await;
        sample(&home, round, "server-show-config", &["server", "show", "config", "--config", config]).await;
        let code = approve.code.unwrap().expose_secret().to_owned();
        let phrase = approve.verification_phrase.unwrap().expose_secret().to_owned();
        let approval_binary = binary.clone();
        let approval_home = home.clone();
        let approval_config = server.config.clone();
        let (exit, elapsed) = tokio::task::spawn_blocking(move || {
            let mut pty = Terminal::new();
            let start = Instant::now();
            let mut child = Command::new(approval_binary)
                .env_clear().env("HOME", &approval_home)
                .env("XDG_CONFIG_HOME", approval_home.join("config"))
                .env("XDG_DATA_HOME", approval_home.join("data"))
                .current_dir(&approval_home)
                .args(["--lang", "en", "server", "node", "add", "--config"])
                .arg(approval_config)
                .stdin(pty.slave.try_clone().unwrap())
                .stderr(pty.slave.try_clone().unwrap())
                .stdout(Stdio::null()).spawn().unwrap();
            pty.wait_output(&mut child, "Approval code:");
            pty.wait_hidden(&mut child);
            pty.send(format!("{code}\r").as_bytes());
            pty.wait_output(&mut child, "Leave it blank to exit:");
            pty.wait_hidden(&mut child);
            pty.send(format!("{phrase}\r").as_bytes());
            let status = child.wait().unwrap();
            (status.code().unwrap_or(-1), start.elapsed())
        }).await.unwrap();
        println!("server-node-add-scripted\t{round}\t{exit}\t{}\t\t\t\t", elapsed.as_nanos());
        let settings = azami_server::Config::load(Some(&server.config), None, None).unwrap();
        let Response::Nodes(inventory) = enrollment_admin::request(&settings, Request::ListNodes { after: String::new() }).await.unwrap() else {
            panic!("expected enrollment inventory");
        };
        assert!(inventory.entries.iter().any(|entry| entry.id == approve.attempt.attempt_id && entry.state == "approved"));
        server.task.abort();
        assert!((&mut server.task).await.unwrap_err().is_cancelled());
        let mut restored = Server::start_with_database(
            &home.join("restored"), &ca, false, Some(database.url()), true,
        ).await;
        let reset = sample(&home, round, "server-node-delete-all",
            &["server", "node", "delete", "--all", "--config", restored.config.to_str().unwrap()]).await;
        assert_eq!(reset["result"]["status"], "confirmed");
        let settings = azami_server::Config::load(Some(&restored.config), None, None).unwrap();
        let Response::Nodes(after_reset) =
            enrollment_admin::request(&settings, Request::ListNodes { after: String::new() })
                .await.unwrap() else { panic!("expected inventory after reset") };
        assert!(!after_reset.entries.iter().any(|entry| entry.state == "approved"));
        restored.task.abort();
        assert!((&mut restored.task).await.unwrap_err().is_cancelled());
    }
}
