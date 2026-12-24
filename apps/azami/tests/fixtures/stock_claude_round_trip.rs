use super::*;

const TURNS: [(&str, &str, &str); 7] = [
    ("fixture-seed-one", "reviewer", "fixture-message-one"),
    ("fixture-seed-two", "reviewer", "fixture-message-two"),
    ("fixture-message-one", "leader", "fixture-reply-one"),
    ("fixture-message-two", "leader", "fixture-reply-two"),
    (
        "fixture-seed-alias-recovered",
        "leader",
        "fixture-alias-recovered",
    ),
    (
        "fixture-seed-plugin-stopped",
        "leader",
        "fixture-plugin-stopped",
    ),
    (
        "fixture-seed-plugin-restarted",
        "leader",
        "fixture-plugin-restarted",
    ),
];

pub(super) fn markers() -> [&'static str; TURNS.len()] {
    TURNS.map(|(_, _, marker)| marker)
}

fn body(marker: &str) -> String {
    let index = markers().iter().position(|value| *value == marker).unwrap();
    format!(
        "{marker}\n{}",
        ["i", "j", "k", "l", "m", "n", "o"][index].repeat(1100)
    )
}

pub(super) fn send_command(root: &Path, marker: &str) -> String {
    format!(
        "AZAMI_TEST_STOCK_MARKER={marker} {}",
        helper_command(root, "send")
    )
}

pub(super) fn send(root: &Path) {
    let marker = std::env::var("AZAMI_TEST_STOCK_MARKER").unwrap();
    let (_, recipient, marker) = TURNS.iter().find(|(_, _, name)| *name == marker).unwrap();
    let mut child = std::process::Command::new(CURRENT)
        .args([
            "--json",
            "message",
            "write",
            "member",
            "--team",
            "native-fixture",
            recipient,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(body(marker).as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    if output.status.success() {
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        let message = result["result"]["message_id"].as_str().unwrap();
        let pending = root.join(format!("{marker}.pending"));
        fs::write(&pending, format!("delivery:{message}")).unwrap();
        fs::rename(pending, root.join(format!("{marker}.delivery"))).unwrap();
    }
    append(
        root.join("sent.log"),
        &[output.stdout, output.stderr].concat(),
    );
    assert!(
        output.status.success(),
        "sending the fixture Message failed"
    );
}

pub(super) fn model_command(model: &Model, messages: &[Value]) -> Option<(&'static str, String)> {
    let contents: Vec<_> = messages
        .iter()
        .rev()
        .take_while(|message| message["role"] != "assistant")
        .flat_map(|message| {
            let content = &message["content"];
            match content {
                Value::String(text) => vec![text.as_str()],
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|item| item["text"].as_str())
                    .collect(),
                _ => Vec::new(),
            }
        })
        .collect();
    let mut issued = model.issued.lock().unwrap();
    let &(trigger, _, marker) = TURNS.iter().find(|(trigger, _, _)| {
        !issued.contains(trigger) && contents.iter().any(|text| text.contains(trigger))
    })?;
    issued.insert(trigger);
    Some((marker, send_command(&model.root, marker)))
}

fn matches(windows: &Windows, role: &str, marker: &str, session: &str) -> Vec<String> {
    windows
        .records()
        .into_iter()
        .filter(|row| row[0] == role && row[1] == "UserPromptSubmit" && row[3] == session)
        .filter_map(|row| {
            row[4]
                .as_str()
                .filter(|prompt| prompt.contains(marker))
                .map(str::to_owned)
        })
        .collect()
}

fn clear_input_echo(screen: &[u8]) -> bool {
    // Ignore cursor movement between parts of the input line.
    let mut visible = Vec::new();
    let mut bytes = screen.iter().copied().peekable();
    while let Some(byte) = bytes.next() {
        if byte == 27 && bytes.next_if_eq(&b'[').is_some() {
            for control in bytes.by_ref() {
                if (0x40..=0x7e).contains(&control) {
                    break;
                }
            }
        } else {
            visible.push(byte);
        }
    }
    contains(&visible, b"/clear")
}

pub(super) async fn run(windows: &mut Windows, mode: &str) {
    let root = windows.root.clone();
    let leader = windows.children["leader"].pid;
    let reviewer = windows.children["reviewer"].pid;
    println!("fixture terminals ready: {leader}, {reviewer}");
    let mut plugin = matches!(mode, "herdr" | "mixed" | "alias-restart")
        .then(|| windows.plugin(root.join("config/herdr/herdr.sock")));
    fs::write(
        root.join("ready-windows"),
        format!("{leader}\n{reviewer}\n"),
    )
    .unwrap();
    if mode == "mixed" {
        windows
            .wait("native leader published", Duration::from_secs(12), |_| {
                root.join("show-native-leader").is_file()
            })
            .await;
        let _ = plugin.as_ref().unwrap().updates.send(());
    }
    windows
        .wait("seating", Duration::from_secs(25), |_| {
            root.join("seated").exists()
        })
        .await;

    let original = windows.session("reviewer");
    let lead = windows.session("leader");
    let restart = matches!(mode, "restart" | "alias-restart");
    let turns = if matches!(mode, "herdr" | "mixed") {
        &["one"][..]
    } else {
        &["one", "two"][..]
    };
    for &turn in turns {
        if turn == "two" && restart {
            fs::write(root.join("restart-worker"), b"").unwrap();
            windows
                .wait("Worker restart", Duration::from_secs(18), |_| {
                    root.join("worker-restarted").exists()
                })
                .await;
            if mode == "alias-restart" {
                let restored = "fixture-alias-recovered";
                windows
                    .submit("leader", "fixture-seed-alias-recovered")
                    .await;
                windows
                    .wait("original alias", Duration::from_secs(10), |windows| {
                        !matches(windows, "leader", restored, &lead).is_empty()
                    })
                    .await;
                let prompts = matches(windows, "leader", restored, &lead);
                assert_eq!(prompts.len(), 1);
                assert!(prompts[0].contains(&body(restored)));

                let show = async || {
                    fixture_command(&root, Path::new(CURRENT))
                        .env("HERDR_PANE_ID", "reviewer")
                        .args(["--json", "team", "show", "native-fixture"])
                        .output()
                        .await
                        .unwrap()
                };
                let waiting = show().await;
                assert_eq!(waiting.status.code(), Some(15), "{waiting:?}");
                let refusal: Value = serde_json::from_slice(&waiting.stderr).unwrap();
                assert_eq!(
                    refusal["diagnostic"]["reason"], "member_observation_unavailable",
                    "{refusal}"
                );
                assert!(waiting.stdout.is_empty());

                // Publish the adapter replacement before the next CLI reads its
                // correspondence. The preceding delivery exercised native fallback.
                fs::write(root.join("alias-provider-restored"), b"").unwrap();
                let _ = plugin.as_ref().unwrap().updates.send(());
                let socket = azami_worker::hook_receipts::socket_path_for_runtime(Some(
                    &root.join("runtime"),
                ))
                .unwrap();
                timeout(Duration::from_secs(6), async {
                    loop {
                        let resolved = azami_worker::target_resolution::call(
                            &socket,
                            &azami_worker::target_resolution::Request {
                                sources: vec!["reviewer".into()],
                            },
                        )
                        .await;
                        if let Ok(targets) = resolved
                            && targets.iter().any(|target| {
                                target.target == "reviewer" && target.session.is_some()
                            })
                        {
                            break;
                        }
                        sleep(Duration::from_millis(20)).await;
                    }
                })
                .await
                .expect("the Worker recovered the reviewer adapter correspondence");
                let recovered = show().await;
                assert!(recovered.status.success(), "{recovered:?}");
                let view: Value = serde_json::from_slice(&recovered.stdout).unwrap();
                assert_eq!(
                    view["result"]["contexts"][0]["actor"]["member_id"], "reviewer",
                    "{view}"
                );
            }
        } else if turn == "two" {
            windows
                .wait("reviewer Stop", Duration::from_secs(10), |windows| {
                    windows
                        .records()
                        .iter()
                        .any(|row| row[0] == "reviewer" && row[1] == "Stop" && row[3] == original)
                })
                .await;
            let terminal = windows.children.get_mut("reviewer").unwrap();
            let offset = terminal.screen.len();
            terminal.terminal.send(b"/clear");
            windows
                .wait("echo of /clear", Duration::from_secs(10), |windows| {
                    clear_input_echo(&windows.children["reviewer"].screen[offset..])
                })
                .await;
            windows
                .children
                .get_mut("reviewer")
                .unwrap()
                .terminal
                .send(b"\r");
            windows
                .wait(
                    "completed clear in the new session",
                    Duration::from_secs(10),
                    |windows| {
                        let registration = windows.registration("reviewer");
                        registration["sessionId"].as_str().is_some_and(|session| {
                            session != original
                                && fs::read_to_string(root.join("reviewer-cleared"))
                                    .is_ok_and(|clear| clear == session)
                        })
                    },
                )
                .await;
        }
        let current = windows.session("reviewer");
        windows
            .submit("leader", &format!("fixture-seed-{turn}"))
            .await;
        let incoming = format!("fixture-message-{turn}");
        let reply = format!("fixture-reply-{turn}");
        let (input, response) = (body(&incoming), body(&reply));
        let deadline = Instant::now() + Duration::from_secs(13);
        let handoffs = tokio::time::timeout_at(deadline, async {
            loop {
                windows
                    .wait(
                        "reply prompt",
                        deadline.saturating_duration_since(Instant::now()),
                        |windows| !matches(windows, "leader", &reply, &lead).is_empty(),
                    )
                    .await;
                let states = azami_storage::test_fixtures::fixture_direct_message_states(
                    &windows.model.database,
                    &input,
                    &response,
                )
                .await
                .unwrap();
                if states.len() == 2 && states.iter().all(|state| state == "handed_off") {
                    if matches!(mode, "plain" | "restart") {
                        let mut accepted = 0;
                        for marker in [&incoming, &reply] {
                            if let Ok(delivery) = fs::read_to_string(root.join(format!("{marker}.delivery"))) {
                                let receipts = azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                                    &windows.model.database, &delivery,
                                ).await.unwrap();
                                let notices = azami_storage::test_fixtures::fixture_direct_message_notice_count(
                                    &windows.model.database, &delivery,
                                ).await.unwrap();
                                assert_eq!(notices, 0, "{marker}: unexpected non-delivery notice");
                                accepted += receipts;
                            }
                        }
                        if accepted != 2 {
                            sleep(Duration::from_millis(20)).await;
                            continue;
                        }
                    }
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        if let Err(error) = handoffs {
            for (role, marker, session, text) in [
                ("reviewer", &incoming, &current, &input),
                ("leader", &reply, &lead, &response),
            ] {
                let states = azami_storage::test_fixtures::fixture_direct_message_states(
                    &windows.model.database,
                    text,
                    text,
                )
                .await;
                let prompts = matches(windows, role, marker, session);
                eprintln!(
                    "{turn} {role}: matching prompts {}, direct delivery states {states:?}",
                    prompts.len()
                );
            }
            eprintln!(
                "Fixture Message writes: {}",
                fs::read_to_string(root.join("sent.log")).unwrap_or_default()
            );
            panic!("both native Message handoffs: {error}");
        }
        for (role, marker, session, body) in [
            ("reviewer", &incoming, &current, &input),
            ("leader", &reply, &lead, &response),
        ] {
            let entries = matches(windows, role, marker, session);
            assert_eq!(entries.len(), 1, "{role}: {marker}");
            assert!(entries[0].contains(body), "{role}: incomplete {marker}");
        }
        if turn == "two" {
            if restart {
                assert_eq!(current, original);
            } else {
                assert!(matches(windows, "reviewer", &incoming, &original).is_empty());
            }
        }
        println!("{turn}: full input 1, full reply 1, ledger handoffs 2");
    }
    if mode == "mixed" {
        drop(plugin.take().unwrap());
        check_plugin_delivery(windows, &lead, "plugin-stopped").await;
        plugin = Some(windows.plugin(root.join("config/herdr/sessions/main/herdr.sock")));
        timeout(
            Duration::from_secs(8),
            plugin.as_ref().unwrap().snapshot.notified(),
        )
        .await
        .unwrap();
        check_plugin_delivery(windows, &lead, "plugin-restarted").await;
    }
    assert!(!root.join("unexpected-foreground").exists());
    drop(plugin);
}

async fn check_plugin_delivery(windows: &mut Windows, session: &str, checkpoint: &str) {
    fs::write(windows.root.join(checkpoint), b"").unwrap();
    let checked = windows.root.join(format!("{checkpoint}-checked"));
    let deadline = Instant::now() + Duration::from_secs(13);
    tokio::time::timeout_at(deadline, async {
        windows
            .wait(
                "Server-side observation check",
                deadline.saturating_duration_since(Instant::now()),
                |_| checked.exists(),
            )
            .await;
        windows
            .submit("leader", &format!("fixture-seed-{checkpoint}"))
            .await;
        let marker = format!("fixture-{checkpoint}");
        windows
            .wait(
                "Message to the native window",
                deadline.saturating_duration_since(Instant::now()),
                |windows| !matches(windows, "leader", &marker, session).is_empty(),
            )
            .await;
        let prompts = matches(windows, "leader", &marker, session);
        assert_eq!(prompts.len(), 1);
        assert!(prompts[0].contains(&body(&marker)));
    })
    .await
    .unwrap_or_else(|_| panic!("{checkpoint}: native Message did not reach the window"));
}
