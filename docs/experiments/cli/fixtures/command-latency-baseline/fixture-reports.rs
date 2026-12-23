        if let Ok(rounds) = std::env::var("AZAMI_LATENCY_ROUNDS") {
            let rounds: usize = rounds.parse().unwrap();
            fixture.directory.write("latency-team.toml",
                "version = 1\nid = 'aux'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n");
            let call = |round: usize, key: &str, pane: &str, args: Vec<&str>, body: Option<&str>| {
                let key = key.to_owned();
                let began = crate::delay_trace::epoch();
                let started = std::time::Instant::now();
                let invocation = invoke(pane, &args, body);
                async move {
                    let output = invocation.await.unwrap();
                    let elapsed = started.elapsed().as_nanos();
                    let code = output.status.code().unwrap_or(-1);
                    if key.starts_with("seed-") {
                        assert!(output.status.success(), "{key} failed: {output:?}");
                    } else {
                        if std::env::var_os("AZAMI_DELAY_PROFILE").is_some() {
                            crate::delay_trace::trace(&key, round, began, started, &output);
                        }
                        println!("{key}\t{round}\t{code}\t{elapsed}");
                        if code != 0 {
                            eprintln!("FIXTURE {key} {round}: {output:?}");
                        }
                    }
                    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap_or_default()
                }
            };
            let layout = fixture.config.to_str().unwrap();
            if let Ok(index) = std::env::var("AZAMI_LATENCY_TRANSPORT_INDEX") {
                let call = |case: &'static str, pane: &str, args: &[&str], body: Option<&str>| {
                    let invocation = invoke(pane, args, body);
                    let index = index.clone();
                    async move {
                        let output = invocation.await.unwrap();
                        let stderr = std::str::from_utf8(&output.stderr).unwrap();
                        let mut connections = 0;
                        let mut rpcs = 0;
                        let mut prepare = 0;
                        let mut execute = 0;
                        for line in stderr.lines() {
                            let mut words = line.split_whitespace();
                            if words.next() != Some("WAIT_PHASE") {
                                continue;
                            }
                            match words.next() {
                                Some("connection") => connections += 1,
                                Some("rpc") => {
                                    rpcs += 1;
                                    match words.next() {
                                        Some("PrepareFormationEntry") => prepare += 1,
                                        Some("ExecuteFormationEntry") => execute += 1,
                                        _ => {}
                                    }
                                }
                                _ => {}
                            }
                        }
                        let status = output.status.code().unwrap();
                        assert!(connections > 0 && rpcs > 0, "{case} emitted no transport trace");
                        if case.starts_with("isolated-") {
                            println!("{case}\t{index}\t{status}\t{connections}\t{rpcs}\t{prepare}\t{execute}");
                        } else {
                            assert_eq!(status, 0, "{case} failed to seed the fixture");
                        }
                    }
                };
                for id in ["transport-close", "transport-cancel"] {
                    call("seed-task", "lead-pane", &[
                        "task", "create", "reviewer", "--team", run, "--summary", "Fixture task",
                        "--acceptance", "Report a result", "--command-id", id,
                    ], None).await;
                }
                call("seed-result", "review-pane", &[
                    "task", "write", "task:transport-close", "--team", run, "--kind", "result",
                ], Some("Fixture result")).await;
                let commands: [(&str, &[&str], Option<&str>); 6] = [
                    ("isolated-team-list", &["team", "list"], None),
                    ("isolated-task-close", &["task", "close", "task:transport-close", "--team", run], None),
                    ("isolated-task-cancel", &["task", "cancel", "task:transport-cancel", "--team", run,
                        "--reason", "Fixture canceled"], None),
                    ("isolated-message-write", &["message", "write", "member", "--member", "reviewer",
                        "--team", run], Some("Fixture message")),
                    ("isolated-team-rename", &["team", "rename", run, "--name", "transport-renamed",
                        "--command-id", "transport-rename"], None),
                    ("isolated-team-close", &["team", "close", run], None),
                ];
                for (case, args, body) in commands {
                    call(case, "lead-pane", args, body).await;
                }
                heartbeat.finish().await;
                herdr.abort();
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
            }
            if subscribed_close {
                use azami_protocol::azami::v1::{
                    DeliveryAction, DirectDeliveryOutcome, DirectDeliveryRoute,
                    ReportDirectDeliveryOutcomeRequest,
                };
                assert!(worker.supports_direct_delivery());
                let mut offers = worker.subscribe_deliveries().await.unwrap();
                let receiver = worker.clone();
                let (received, mut confirmations) = tokio::sync::mpsc::unbounded_channel();
                let subscriber = tokio::spawn(async move {
                    while let Some(offer) = offers.receive().await.unwrap() {
                        if offer.action.as_known() == Some(DeliveryAction::DirectHandOff) {
                            let delivery_id = offer.delivery_id;
                            receiver.report_direct_delivery_outcome(ReportDirectDeliveryOutcomeRequest {
                                delivery_id: delivery_id.clone(),
                                window_id: offer.window_id,
                                direct_offer_reference: offer.direct_offer_reference,
                                outcome: DirectDeliveryOutcome::HandedOff.into(),
                                route: DirectDeliveryRoute::Terminal.into(),
                                ..Default::default()
                            }).await.unwrap();
                            received.send(delivery_id).unwrap();
                        }
                    }
                });
                let storage = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();
                for round in 0..=rounds {
                    let aux = format!("subscribed-close-{round}");
                    let aux_run = format!("run:{aux}");
                    call(round, "seed-close-team", "lead-pane", vec![
                        "team","create",&aux,"--operator","--formation","latency-team.toml",
                        "--seat","lead=auxiliary@work-d","--command-id",&aux
                    ], None).await;
                    let close = format!("subscribed-end-{round}");
                    let outcome = call(round, "team-close-subscribed", "lead-pane", vec![
                        "team","close",&aux_run,"--operator","--command-id",&close
                    ], None).await;
                    let roles = &outcome["result"]["unconfirmed_notice_roles"];
                    assert!(roles.is_null() || roles.as_array().is_some_and(Vec::is_empty), "{outcome}");
                    let member = azami_formation::MemberId("auxiliary".into());
                    let advance = format!("team-close:advance:{close}");
                    let delivery = azami_storage::messages::formation_notice_delivery_id(&advance, &member);
                    timeout(Duration::from_secs(2), async {
                        while confirmations.recv().await.as_deref().unwrap() != delivery {}
                    }).await.expect("close notice must be acknowledged on the subscribed Worker");
                    assert_eq!(storage.formation_notice_status(&advance, &member).await, "received");
                }
                subscriber.abort();
                heartbeat.finish().await;
                herdr.abort();
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
            }
            if std::env::var_os("AZAMI_LATENCY_SEAT_PROFILE").is_some() {
                for round in 0..=rounds {
                    let output = invoke("lead-pane", &[
                        "message", "write", "member", "--member", "reviewer", "--team", run,
                    ], Some("Fixture message")).await.unwrap();
                    assert!(output.status.success(), "fixture Message was rejected");
                    let stderr = std::str::from_utf8(&output.stderr).unwrap();
                    let mut phases = stderr.lines().filter_map(|line| line.strip_prefix("SEAT_PHASE\t")).peekable();
                    assert!(phases.peek().is_some(), "seat probe did not emit timings");
                    for phase in phases {
                        println!("message-write\t{round}\t{phase}");
                    }
                }
                heartbeat.finish().await;
                herdr.abort();
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
            }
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
