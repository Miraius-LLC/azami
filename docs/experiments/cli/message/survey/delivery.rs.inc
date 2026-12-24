    if let Some(control) = std::env::var_os("AZAMI_SURVEY_DELIVERY_CONTROL") {
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
        check_seat(&fixture, reviewer.as_mut().unwrap(), "reviewer", &reviewer_member, &reviewer_target).await;
        let listener = tokio::net::UnixListener::bind(control).unwrap();
        let rounds = std::env::var("AZAMI_SURVEY_ROUNDS").unwrap().parse::<usize>().unwrap();
        let mut gate = None;
        for index in 0..rounds + 2 {
            if index == 2 {
                println!("survey-ready");
                let (connection, _) = listener.accept().await.unwrap();
                let mut line = String::new();
                let mut connection = tokio::io::BufReader::new(connection);
                connection.read_line(&mut line).await.unwrap();
                assert_eq!(line.trim(), "measure");
                gate = Some(connection.into_inner());
            }
            let body = format!("Synthetic delivery latency Message {index}.");
            let (sender, response) = tokio::sync::oneshot::channel();
            *busy.survey_message.lock().unwrap() = Some((body.clone(), sender));
            let label = format!("SURVEY-{index}");
            let begin = Instant::now();
            let sent = fixture.step(
                &mut lead,
                &label,
                &["message", "write", "member", "reviewer", "--team", TEAM],
                Some(&body),
            ).await;
            let delivery = format!("delivery:{}", sent["result"]["message_id"].as_str().unwrap());
            let observed = timeout(TIMEOUT, response).await;
            let Ok(Ok((reading_at, reading_ms))) = observed else {
                println!("sample\tdelivery-read-start\t{index}\t1\t{}", begin.elapsed().as_nanos());
                panic!("The recipient never issued a model request containing the new Message");
            };
            println!("sample\tdelivery-read-start\t{index}\t0\t{}", reading_at.duration_since(begin).as_nanos());
            let accepted = sent["result"]["accepted_unix_ms"].as_u64().unwrap();
            let db_to_model_ms = i128::try_from(reading_ms).unwrap() - i128::from(accepted);
            println!("phase\taccepted-to-model\t{index}\t{db_to_model_ms}");
            let confirmed = until("durable direct receipt", async || {
                let count = azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                    &storage, &delivery,
                ).await.unwrap();
                (count == 1).then_some(())
            }).await;
            let () = confirmed;
            assert_eq!(user_input_turns(&fixture.profile.join("sessions"), &body).len(), 1);
        }
        gate.unwrap().write_all(b"done\n").await.unwrap();
        return;
    }
