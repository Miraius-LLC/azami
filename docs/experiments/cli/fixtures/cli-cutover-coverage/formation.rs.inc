// Included in the existing seated CLI fixture after it creates keep-alive
// traffic and supplies the observed panes.
{
    if let Some(binary) = std::env::var_os("AZAMI_CUTOVER_CLI") {
        let team = seed(
            "cutover-before",
            [("lead", "leader", "lead"), ("review", "reviewer", "review")],
        ).await.run_id;
        let rounds = std::env::var("AZAMI_CUTOVER_ROUNDS").unwrap().parse::<u32>().unwrap();
        println!("case\tindex\texit\tns\tload1\tload5\tload15\treason");
        for round in 0..=rounds {
            let name = format!("cutover-{round}");
            let role = if round % 2 == 0 { "helper-1" } else { "review" };
            for (case, args) in [
                ("team-list", vec!["team", "list"]),
                ("team-rename", vec!["team", "rename", &team, "--name", &name]),
                ("member-move-role", vec!["member", "move", "reviewer", "--team", &team, "--role", role]),
            ] {
                let mut command = fixture.directory.azami_at(std::path::Path::new(&binary));
                command.env("HERDR_PANE_ID", "lead-pane")
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .args(["--lang", "en", "--json"])
                    .args(args)
                    .stdin(Stdio::null());
                let (output, elapsed) = tokio::task::spawn_blocking(move || {
                    let start = std::time::Instant::now();
                    let output = command.output().unwrap();
                    (output, start.elapsed())
                }).await.unwrap();
                let body: serde_json::Value =
                    serde_json::from_slice(if output.status.success() { &output.stdout } else { &output.stderr })
                        .unwrap_or_default();
                if output.status.success() && case == "team-rename" {
                    assert_eq!(body["result"]["team_name"], name);
                }
                if output.status.success() && case == "team-list" {
                    assert!(body["result"]["teams"].as_array().unwrap().iter().any(|entry| {
                        entry["team_id"] == team || entry["id"] == team || entry["run_id"] == team
                    }));
                }
                println!("{case}\t{round}\t{}\t{}\t\t\t\t{}",
                    output.status.code().unwrap_or(-1), elapsed.as_nanos(),
                    body["code"].as_str().unwrap_or(""));
            }
        }
        azami_config::CredentialStore::new(
            Some(fixture.directory.0.join("data/azami/credentials")), azami_config::OsKeyring,
        ).forget_worker(&fixture.origin).unwrap();
        heartbeat.finish().await;
        herdr.abort();
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
}
