        if let Ok(rounds) = std::env::var("AZAMI_EVERYDAY_ROUNDS") {
            let rounds: usize = rounds.parse().unwrap();
            assert!((1..=20).contains(&rounds));
            assert!(fixture.database_url.starts_with("sqlite:"));
            assert!(fixture.listeners.api_address().ip().is_loopback());
            assert!(std::env::var_os("AZAMI_LATENCY_CLI").is_some());
            let call = |round: usize, case: &str, pane: &str, args: &[&str], body: Option<&str>| {
                let case = case.to_owned();
                let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
                let start = std::time::Instant::now();
                let invocation = invoke(pane, args, body);
                async move {
                    let output = invocation.await.unwrap();
                    let ns = start.elapsed().as_nanos();
                    let code = output.status.code().unwrap_or(-1);
                    if !case.starts_with("seed-") {
                        println!("{case}\t{round}\t{code}\t{ns}");
                    }
                    if code != 0 {
                        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap_or_default();
                        eprintln!("CASE_FAILURE {case} {round} {code} {}", error["code"]);
                    }
                    if case.starts_with("seed-") {
                        assert_eq!(code, 0, "fixture setup failed in {case}");
                    }
                    if std::env::var_os("AZAMI_EVERYDAY_PHASES").is_some() {
                        println!("EVERYDAY_INTERVAL\t{case}\t{round}\t{epoch}\t{}", epoch + ns);
                    }
                    for line in String::from_utf8_lossy(&output.stderr).lines() {
                        if line.starts_with("WAIT_PHASE ") || line.starts_with("SEAT_PHASE\t") {
                            println!("EVERYDAY_PHASE\t{case}\t{round}\t{line}");
                        }
                    }
                    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap_or_default()
                }
            };
            let lead = "lead-pane";
            let review = "review-pane";
            let begin = std::time::Instant::now();
            call(0, "seed-result-task", lead, &["task","create","reviewer","--team",run,
                "--summary","Fixture Task","--acceptance","Fixture acceptance","--command-id","baseline-task"], None).await;
            call(0, "seed-result", review, &["task","write","task:baseline-task","--team",run,"-k","result"], Some("Fixture Result")).await;
            let sent = call(0, "seed-message", lead, &["message","write","member","id=reviewer","--team",run], Some("Fixture Message")).await;
            let message = sent["result"]["message_id"].as_str().map(str::to_owned);
            let config = fixture.config.to_str().unwrap();
            println!("EVERYDAY small");
            for round in 0..=rounds {
                if begin.elapsed() >= Duration::from_secs(48) { break; }
                for (case, pane, args) in [
                    ("team-list", lead, vec!["team","list"]),
                    ("team-show", lead, vec!["team","show",run]),
                    ("member-show",lead,vec!["member","show","--team",run]),
                    ("member-list",lead,vec!["member","list",run]),
                    ("task-list",lead,vec!["task","list","--team",run]),
                    ("task-list-all",lead,vec!["task","list","--all","--team",run]),
                    ("task-read",lead,vec!["task","read","task:baseline-task","--team",run]),
                    ("task-wait-existing",lead,vec!["task","wait","task:baseline-task","--team",run,"--timeout=1"]),
                    ("message-list",lead,vec!["message","list","--team",run]),
                    ("message-read",review,vec!["message","read","--team",run]),
                    ("message-history",review,vec!["message","read","--history","--team",run]),
                    ("pane-list",lead,vec!["pane","list"]),
                    ("node-show",lead,vec!["node","show"]),
                    ("config-show",lead,vec!["config","show"]),
                    ("skills-show",lead,vec!["skills","show"]),
                    ("skills-read-member",lead,vec!["skills","read","member"]),
                    ("root-help",lead,vec!["help"]),
                    ("setup-help",lead,vec!["setup","--help"]),
                    ("version",lead,vec!["--version"]),
                    ("server-check-ready",lead,vec!["server","show","--config",config]),
                    ("server-check-config",lead,vec!["server","show","--config",config,"config"]),
                ] {
                    call(round, case, pane, &args, None).await;
                }
                if let Some(message) = &message {
                    call(round, "message-read-id", review, &["message","read",message,"--team",run], None).await;
                }
                let create = format!("everyday-create-{round}");
                let task = format!("task:{create}");
                call(round,"task-create",lead,&["task","create","reviewer","--team",run,"--summary","Fixture Task","--acceptance","Fixture acceptance","--command-id",&create],None).await;
                call(round,"task-write-progress",review,&["task","write",&task,"--team",run,"-k","progress"],Some("Fixture Progress")).await;
                call(round,"task-write-result",review,&["task","write",&task,"--team",run,"-k","result"],Some("Fixture Result")).await;
                call(round,"task-close",lead,&["task","close",&task,"--team",run],None).await;
                let cancel = format!("everyday-cancel-{round}");
                let cancelled = format!("task:{cancel}");
                call(round,"seed-cancel",lead,&["task","create","reviewer","--team",run,"--summary","Fixture Task","--acceptance","Fixture acceptance","--command-id",&cancel],None).await;
                call(round,"task-cancel",lead,&["task","cancel",&cancelled,"--team",run,"--reason","Fixture cancel"],None).await;
                call(round,"message-write",lead,&["message","write","member","id=reviewer","--team",run],Some("Fixture Message")).await;
                let added = call(round, "member-add", lead, &["member","add","helper-3@work-c","--team",run], None).await;
                let member = added["result"]["added"].as_array().and_then(|rows| rows.iter()
                    .find(|row| row["role_id"] == "helper-3")).and_then(|row| row["member_id"].as_str());
                if let Some(member) = member {
                    call(round, "member-move", lead, &["member","move",member,"--role","helper-4","--team",run], None).await;
                    call(round, "member-delete", lead, &["member","delete",member,"--team",run], None).await;
                }
                let rename = format!("everyday-name-{round}");
                call(round,"team-rename",lead,&["team","rename",run,"--name",&rename,"--command-id",&rename],None).await;
                let team = format!("everyday-aux-{round}");
                call(round, "team-create", lead, &["team","create",&team,"--formation","formation.toml","--team",run,"--seat","lead=leader@lead","--command-id",&team], None).await;
            }
            let storage = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();
            let nodes = [enrollment.node_id.clone()];
            let digest = storage.seed_idle_history(&azami_formation::RunId(run.into()), &nodes, 11_800, 24).await.unwrap();
            println!("EVERYDAY_HISTORY 11800 {digest}");
            for round in 0..=rounds {
                if begin.elapsed() >= Duration::from_secs(56) { break; }
                call(round,"task-list-history",lead,&["task","list","--team",run],None).await;
                call(round,"task-list-all-history",lead,&["task","list","--all","--team",run],None).await;
            }
            println!("EVERYDAY_WALL_MS {}", begin.elapsed().as_millis());
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
