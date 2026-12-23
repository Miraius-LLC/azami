        if let Ok(rounds) = std::env::var("AZAMI_LATENCY_ROUNDS") {
            let rounds: usize = rounds.parse().unwrap();
            fixture.directory.write("latency-team.toml",
                "version = 1\nid = 'aux'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n");
            let call = |round: usize, key: &str, pane: &str, args: Vec<&str>, body: Option<&str>| {
                let key = key.to_owned();
                let started = std::time::Instant::now();
                let invocation = invoke(pane, &args, body);
                async move {
                    let output = invocation.await.unwrap();
                    let elapsed = started.elapsed().as_nanos();
                    let code = output.status.code().unwrap_or(-1);
                    if key.starts_with("seed-") {
                        assert!(output.status.success(), "{key} failed: {output:?}");
                    } else {
                        println!("{key}\t{round}\t{code}\t{elapsed}");
                        if code != 0 {
                            eprintln!("FIXTURE {key} {round}: {output:?}");
                        }
                    }
                    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap_or_default()
                }
            };
            let layout = fixture.config.to_str().unwrap();
            let supplementary = std::env::var_os("AZAMI_LATENCY_SUPPLEMENT").is_some();
            for round in 0..=rounds {
                let create_id = format!("latency-create-{round}");
                let cancel_id = format!("latency-cancel-{round}");
                let created = format!("task:{create_id}");
                let cancelled = format!("task:{cancel_id}");
                let aux = format!("latency-aux-{round}");
                let aux_run = format!("run:{aux}");
                let rename = format!("latency-renamed-{round}");
                if supplementary {
                    call(round, "team-rename","lead-pane",vec![
                        "team","rename",run,"--name",&rename,"--command-id",&rename
                    ], None).await;
                    call(round, "team-list-operator","lead-pane",vec![
                        "team","list","--operator"
                    ], None).await;
                    call(round, "member-rebind-preview","lead-pane",vec![
                        "member","rebind","reviewer","--team",run
                    ], None).await;
                    let enrolled = super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
                    call(round, "worker-revoke","lead-pane",vec![
                        "worker","revoke",&fixture.origin,&enrolled.node_id
                    ], None).await;
                    continue;
                }
                call(round, "task-create", "lead-pane", vec![
                    "task","create","reviewer","--team",run,"--summary","Fixture task",
                    "--acceptance","Report a result","--command-id",&create_id
                ], None).await;
                call(round, "seed-cancel", "lead-pane", vec![
                    "task","create","reviewer","--team",run,"--summary","Fixture cancellation",
                    "--acceptance","Report a result","--command-id",&cancel_id
                ], None).await;
                call(round, "task-write-progress","review-pane", vec![
                    "task","write",&created,"--team",run,"--kind","progress"
                ], Some("Fixture progress")).await;
                call(round, "task-write-result","review-pane", vec![
                    "task","write",&created,"--team",run,"--kind","result"
                ], Some("Fixture result")).await;
                call(round, "task-close","lead-pane",vec!["task","close",&created,"--team",run],
                    None).await;
                call(round, "task-cancel","lead-pane",vec![
                    "task","cancel",&cancelled,"--team",run,"--reason","Fixture cancellation"
                ], None).await;
                call(round, "message-write","lead-pane",vec![
                    "message","write","member","--member","reviewer","--team",run
                ], Some("Fixture message")).await;
                // Retain the original argument-refusal case for replay of the series.
                call(round, "team-rename","lead-pane",vec![
                    "team","rename",run,"--name",&rename
                ], None).await;
                call(round, "team-create","lead-pane",vec![
                    "team","create",&aux,"--operator","--formation","latency-team.toml",
                    "--seat","lead=auxiliary@work-d","--command-id",&aux
                ], None).await;
                call(round, "team-close","lead-pane",vec!["team","close",&aux_run,"--operator"],
                    None).await;
                let added = call(round, "member-add","lead-pane",vec![
                    "member","add","helper-3@work-c","--team",run
                ], None).await;
                let member = added["result"]["added"].as_array()
                    .and_then(|items| items.iter().find(|item| item["role_id"] == "helper-3"))
                    .and_then(|item| item["member_id"].as_str()).map(str::to_owned);
                if let Some(member) = member {
                    let movement = format!("helper-4={member}");
                    call(round, "member-move","lead-pane",vec![
                        "member","move",&movement,"--team",run
                    ], None).await;
                    call(round, "member-delete","lead-pane",vec![
                        "member","delete",&member,"--team",run
                    ], None).await;
                }
                call(round, "server-check-config","lead-pane",vec![
                    "server","check-config","--config",layout
                ], None).await;
                call(round, "server-check-ready","lead-pane",vec![
                    "server","check-ready","--config",layout
                ], None).await;
                call(round, "worker-recover","lead-pane",vec![
                    "worker","recover",&fixture.origin
                ], None).await;
            }
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
