        if let Ok(rounds) = std::env::var("AZAMI_WRITES_ROUNDS") {
            use azami_protocol::azami::v1::{
                DeliveryAction, DirectDeliveryOutcome, DirectDeliveryRoute,
                ReportDirectDeliveryOutcomeRequest,
            };
            let mut offers = worker.subscribe_deliveries().await.unwrap();
            let receiver = worker.clone();
            let (receipts, mut confirmed) = tokio::sync::mpsc::unbounded_channel();
            let subscriber = tokio::spawn(async move {
                while let Some(offer) = offers.receive().await.unwrap() {
                    if offer.action.as_known() == Some(DeliveryAction::DirectHandOff) {
                        let id = offer.delivery_id;
                        let offered = std::time::Instant::now();
                        receiver.report_direct_delivery_outcome(ReportDirectDeliveryOutcomeRequest {
                            delivery_id: id.clone(),
                            window_id: offer.window_id,
                            direct_offer_reference: offer.direct_offer_reference,
                            outcome: DirectDeliveryOutcome::HandedOff.into(),
                            route: DirectDeliveryRoute::Terminal.into(),
                            ..Default::default()
                        }).await.unwrap();
                        receipts.send((id, offered, offered.elapsed())).unwrap();
                    }
                }
            });
            let call = |round: usize, case: &str, pane: &str, args: &[&str], body: Option<&str>| {
                let start = std::time::Instant::now();
                let invocation = invoke(pane, args, body);
                let case = case.to_owned();
                async move {
                    let output = invocation.await.unwrap();
                    let code = output.status.code().unwrap_or(-1);
                    if case.starts_with("seed-") {
                        assert!(output.status.success(), "{case}: {output:?}");
                    } else {
                        println!("sample\t{case}\t{round}\t{code}\t{}", start.elapsed().as_nanos());
                        if code != 0 {
                            eprintln!("{case}: {output:?}");
                        }
                    }
                    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap_or_default()
                }
            };
            let rounds = rounds.parse::<usize>().unwrap();
            let storage = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();
            for round in 0..=rounds {
                let create = format!("writes-create-{round}");
                let cancel = format!("writes-cancel-{round}");
                let task = format!("task:{create}");
                let canceled = format!("task:{cancel}");
                for (case, id) in [("task-create", &create), ("seed-cancel", &cancel)] {
                    call(round, case, "lead-pane", &[
                        "task", "create", "reviewer", "--team", run, "--summary",
                        "Report a result", "--acceptance", "Result recorded", "--command-id", id,
                    ], None).await;
                }
                call(round, "task-write", "review-pane", &[
                    "task", "write", &task, "--team", run, "--kind", "result",
                ], Some("Fixture result")).await;
                call(round, "task-close", "lead-pane",
                    &["task", "close", &task, "--team", run], None).await;
                call(round, "task-cancel", "lead-pane",
                    &["task", "cancel", &canceled, "--team", run, "--reason", "Fixture canceled"], None).await;
                call(round, "message-write", "lead-pane",
                    &["message", "write", "member", "reviewer", "--team", run],
                    Some("Fixture message")).await;
                if round > 10 { continue; }
                let team_cmd = format!("writes-team-{round}");
                let team = seed(&team_cmd,
                    [("lead", "leader", "lead"), ("review", "reviewer", "review")],
                ).await.run_id;
                let close = format!("writes-close-{round}");
                let began = std::time::Instant::now();
                let outcome = call(round, "team-close-subscribed", "lead-pane",
                    &["team", "close", &team, "--command-id", &close], None).await;
                let ended = std::time::Instant::now();
                let roles = &outcome["result"]["unconfirmed_notice_roles"];
                assert!(roles.is_null() || roles.as_array().is_some_and(Vec::is_empty), "{outcome}");
                let advance = format!("team-close:advance:{close}");
                for member in ["leader", "reviewer"] {
                    let member = azami_formation::MemberId(member.into());
                    assert_eq!(storage.formation_notice_status(&advance, &member).await, "received");
                }
                let mut count = 0;
                while let Ok((_, offered, report)) = confirmed.try_recv() {
                    if offered >= began && offered <= ended {
                        println!("receipt\t{round}\t{}\t{}",
                            offered.duration_since(began).as_nanos(), report.as_nanos());
                        count += 1;
                    }
                }
                assert!(count >= 2, "expected both close recipients to acknowledge delivery");
            }
            subscriber.abort();
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
