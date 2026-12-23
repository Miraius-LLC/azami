        if std::env::var_os("AZAMI_ROUND_TRIP_PROFILE").is_some() {
            let sample = |case: &'static str, pane: &str, args: &[&str], body: Option<&str>| {
                let invocation = invoke(pane, args, body);
                let sql = round_trip_sql.clone();
                async move {
                    let output = invocation.await.unwrap();
                    let stderr = std::str::from_utf8(&output.stderr).unwrap();
                    let marker = |prefix: &str| stderr.lines().filter(|line| line.starts_with(prefix)).count();
                    let connections = marker("WAIT_PHASE connection ");
                    let requests = marker("WAIT_PHASE rpc ");
                    let subscribes = marker("SEAT_PHASE\tevents.subscribe\t");
                    let snapshots = marker("SEAT_PHASE\tsession.snapshot\t");
                    let relay = marker("SEAT_PHASE\tnative_caller\t");
                    let other_herdr = marker("SEAT_PHASE\tpane.get\t")
                        + marker("SEAT_PHASE\tpane.process_info\t")
                        + marker("SEAT_PHASE\tother_herdr_request\t");
                    let counts = std::mem::take(&mut *sql.0.lock().unwrap());
                    let inferred = counts.completions.saturating_sub(counts.begins);
                    assert!(output.status.success(), "{case} failed");
                    if !case.starts_with("seed-") {
                        println!(
                            "ROUND_TRIP {case}\t{connections}\t{requests}\t{}\t{}\t{subscribes}\t{snapshots}\t{other_herdr}\t{relay}",
                            counts.statements, inferred
                        );
                    }
                    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap_or_default()
                }
            };
            for case in ["round-trip-close", "round-trip-cancel"] {
                sample("seed-task", "lead-pane", &[
                    "task", "create", "reviewer", "--team", run, "--summary", "Synthetic task",
                    "--acceptance", "Record a result", "--command-id", case,
                ], None).await;
            }
            for (name, args) in [
                ("team-show", &["team", "show", "--team", run][..]),
                ("team-list", &["team", "list"][..]),
                ("member-show", &["member", "show", "--team", run][..]),
                ("member-list", &["member", "list", "--team", run][..]),
                ("pane-list", &["pane", "list"][..]),
                ("task-list", &["task", "list", "--team", run][..]),
                ("task-create", &["task", "create", "reviewer", "--team", run, "--summary",
                    "Synthetic task", "--acceptance", "Record a result", "--command-id", "round-trip-extra"][..]),
            ] {
                sample(name, "lead-pane", args, None).await;
            }
            sample("task-write-progress", "review-pane", &[
                "task", "write", "task:round-trip-close", "--team", run, "--kind", "progress",
            ], Some("Synthetic progress")).await;
            sample("task-write-result", "review-pane", &[
                "task", "write", "task:round-trip-close", "--team", run, "--kind", "result",
            ], Some("Synthetic result")).await;
            for (name, args) in [
                ("task-read", &["task", "read", "task:round-trip-close", "--team", run][..]),
                ("task-wait", &["task", "wait", "task:round-trip-close", "--team", run][..]),
                ("task-close", &["task", "close", "task:round-trip-close", "--team", run][..]),
                ("task-cancel", &["task", "cancel", "task:round-trip-cancel", "--team", run,
                    "--reason", "Synthetic cancellation"][..]),
            ] {
                sample(name, "lead-pane", args, None).await;
            }

            let message = sample("message-write", "lead-pane", &[
                "message", "write", "member", "--member", "reviewer", "--team", run,
            ], Some("Synthetic message")).await;
            let id = message["result"]["message_id"].as_str().unwrap();
            for (name, args) in [
                ("message-read-inbox", &["message", "read", "--team", run][..]),
                ("message-read-one", &["message", "read", id, "--team", run][..]),
                ("message-history", &["message", "read", "--history", "--team", run][..]),
            ] {
                sample(name, "review-pane", args, None).await;
            }
            sample("message-list-sent", "lead-pane", &["message", "list", "--sent", "--team", run], None).await;
            let added = sample("member-add", "lead-pane", &["member", "add", "helper-3@work-c", "--team", run], None).await;
            let member = added["result"]["added"].as_array().unwrap().iter()
                .find(|entry| entry["role_id"] == "helper-3").unwrap()["member_id"].as_str().unwrap();
            let movement = format!("helper-4={member}");
            sample("member-move", "lead-pane", &["member", "move", &movement, "--team", run], None).await;
            sample("member-delete", "lead-pane", &["member", "delete", member, "--team", run], None).await;
            sample("team-rename", "lead-pane", &[
                "team", "rename", run, "--name", "round-trip-team", "--command-id", "round-trip-rename",
            ], None).await;
            sample("seed-cancel-extra", "lead-pane", &[
                "task", "cancel", "task:round-trip-extra", "--team", run, "--reason", "Fixture cleanup",
            ], None).await;
            sample("team-close", "lead-pane", &["team", "close", run], None).await;
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
