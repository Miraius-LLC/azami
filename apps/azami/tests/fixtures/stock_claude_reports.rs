use super::*;

pub(super) const LEAD: &str = "fixture-pane";
pub(super) const REVIEWER: &str = "review-pane";

pub(super) fn pid_socket(pid: u32) -> PathBuf {
    PathBuf::from("/private/tmp/cc-socks").join(format!("{pid}.sock"))
}

fn progress() -> String {
    format!("fixture progress\n{}", "p".repeat(1100))
}

fn result() -> String {
    format!("fixture result\n{}", "r".repeat(1100))
}

pub(super) async fn hold_progress(model: &Model, messages: &[Value]) {
    if messages.last().unwrap()["content"]
        .to_string()
        .contains("fixture progress")
    {
        fs::write(model.root.join("progress-in-turn"), b"").unwrap();
        let _ = timeout(Duration::from_secs(12), async {
            loop {
                if azami_storage::test_fixtures::fixture_direct_report_rows(&model.database)
                    .await
                    .unwrap()
                    .iter()
                    .any(|(state, body, _)| state == "handed_off" && body == &result())
                {
                    fs::write(model.root.join("result-while-active"), b"").unwrap();
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
    }
}

pub(super) async fn native_prompt(windows: &mut Windows, role: &str, prompt: &str) {
    windows.submit(role, prompt).await;
    windows
        .wait(prompt, Duration::from_secs(10), |windows| {
            windows.records().iter().any(|row| {
                row[0] == role
                    && row[1] == "UserPromptSubmit"
                    && row[4].as_str().unwrap().contains(prompt)
            })
        })
        .await;
}

fn check_prompts(windows: &Windows) -> bool {
    let records = windows.records();
    let prompts: Vec<_> = records
        .iter()
        .filter(|row| row[0] == LEAD)
        .filter_map(|row| {
            row[4]
                .as_str()?
                .strip_prefix("<cross-session-message ")?
                .split_once('\n')
                .map(|(_, prompt)| prompt)
        })
        .collect();
    let body = progress();
    let progress: Vec<_> = prompts.iter().filter(|text| text.contains(&body)).collect();
    let body = result();
    let result: Vec<_> = prompts.iter().filter(|text| text.contains(&body)).collect();
    if progress.is_empty() || result.is_empty() {
        return false;
    }
    assert_eq!((progress.len(), result.len()), (1, 1));
    assert!(progress[0].starts_with("Task task:matrix-task | reviewer | 途中経過"));
    assert!(result[0].starts_with("Task task:matrix-task | reviewer | 結果 | azami task close 'task:matrix-task' --team='run:entry-compat'"));
    true
}

async fn delivered(windows: &Windows) -> bool {
    azami_storage::test_fixtures::fixture_direct_report_rows(&windows.model.database)
        .await
        .unwrap()
        == [
            ("handed_off".into(), progress(), true),
            ("handed_off".into(), result(), true),
        ]
}

pub(super) async fn run(windows: &mut Windows) {
    let root = windows.root.clone();
    let path = PathBuf::from(std::env::var_os(HERDR).unwrap());
    let plugin = windows.plugin(path);
    let registration = root.join(format!(
        "home/.claude/sessions/{}.json",
        windows.children[LEAD].pid
    ));
    let updates = plugin.updates.clone();
    let directory = root.clone();
    let _observer = Background(tokio::spawn(async move {
        let hidden_registration = directory.join("hidden-coordinator-registration.json");
        let mut visible = true;
        loop {
            let current = !directory.join("hide-coordinator").exists();
            if current != visible {
                if current {
                    fs::rename(&hidden_registration, &registration)
                } else {
                    fs::rename(&registration, &hidden_registration)
                }
                .unwrap();
                visible = current;
                let _ = updates.send(());
            }
            sleep(Duration::from_millis(20)).await;
        }
    }));
    fs::write(root.join("terminal-fixture-ready"), b"").unwrap();
    let deadline = Instant::now() + Duration::from_secs(45);
    tokio::time::timeout_at(deadline, async {
        loop {
            windows
                .wait(
                    "whole Progress and Result prompts",
                    deadline.saturating_duration_since(Instant::now()),
                    check_prompts,
                )
                .await;
            if delivered(windows).await {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Report delivery and start evidence");
    fs::write(root.join("reports-received"), b"").unwrap();
    windows
        .wait("the Worker to stop", Duration::from_secs(10), |_| {
            root.join("worker-stopped").exists()
        })
        .await;
    native_prompt(windows, LEAD, "fixture report verification barrier").await;
    assert!(check_prompts(windows));
    assert!(delivered(windows).await);
    println!("stock Claude received each whole Report once");
}
