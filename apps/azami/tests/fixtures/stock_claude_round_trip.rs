use super::*;

const TURNS: [(&str, &str, &str); 4] = [
    ("fixture-seed-one", "reviewer", "fixture-message-one"),
    ("fixture-seed-two", "reviewer", "fixture-message-two"),
    ("fixture-message-one", "leader", "fixture-reply-one"),
    ("fixture-message-two", "leader", "fixture-reply-two"),
];

pub(super) fn markers() -> [&'static str; 4] {
    TURNS.map(|(_, _, marker)| marker)
}

fn body(marker: &str) -> String {
    let index = markers().iter().position(|value| *value == marker).unwrap();
    format!("{marker}\n{}", ["i", "j", "k", "l"][index].repeat(1100))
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
            "--member",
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
    if model.mode == "alias-restart" && trigger == "fixture-message-two" {
        fs::write(model.root.join("alias-provider-restored"), b"").unwrap();
    }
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
                    .wait("original alias", Duration::from_secs(10), |windows| {
                        !matches(windows, "leader", restored, &lead).is_empty()
                    })
                    .await;
                assert_eq!(matches(windows, "leader", restored, &lead).len(), 1);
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
        tokio::time::timeout_at(deadline, async {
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
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("both native Message handoffs");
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
        println!("{turn}: full input 1, turn hook 1, full reply 1, ledger handoffs 2");
    }
    if mode == "mixed" {
        drop(plugin.take().unwrap());
        fs::write(root.join("plugin-stopped"), b"").unwrap();
        windows
            .wait(
                "Message during plugin outage",
                Duration::from_secs(13),
                |windows| !matches(windows, "leader", "fixture-plugin-stopped", &lead).is_empty(),
            )
            .await;
        plugin = Some(windows.plugin(root.join("config/herdr/sessions/main/herdr.sock")));
        timeout(
            Duration::from_secs(8),
            plugin.as_ref().unwrap().snapshot.notified(),
        )
        .await
        .unwrap();
        fs::write(root.join("plugin-restarted"), b"").unwrap();
        windows
            .wait(
                "Message after plugin restart",
                Duration::from_secs(13),
                |windows| !matches(windows, "leader", "fixture-plugin-restarted", &lead).is_empty(),
            )
            .await;
        for marker in ["fixture-plugin-stopped", "fixture-plugin-restarted"] {
            assert_eq!(matches(windows, "leader", marker, &lead).len(), 1);
        }
    }
    assert!(!root.join("unexpected-foreground").exists());
    drop(plugin);
}
