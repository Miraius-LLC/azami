use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::unix::ffi::OsStrExt,
    path::Path,
    process::Child,
    time::{Duration, Instant},
};

use azami_client::{
    Client, ConnectedWorker, DeliverySubscription, ListActiveTeamsRequest, ObservationSnapshot,
    ObservedPane, ObservedSession, ReadRunStatusRequest, WorkerObservationReport,
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{FdFlags, fcntl_setfd},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{Winsize, tcsetwinsize},
};

use super::{ServerFixture, enrolled_team_create_fixture};
use crate::herdr_registration;

pub(super) enum Scenario {
    Create(&'static str),
    NameOnly(&'static str),
    ShortReview,
    ReadGuards,
    LegacyLanguage,
    PendingLanguage,
    Disband(Disband),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Disband {
    Ready,
    Missing,
    NewTask,
    SeatChange,
    SeatChangeBeforeConfirmation,
    Cli,
}

fn resize(terminal: &File, width: u16, height: u16) {
    tcsetwinsize(
        terminal,
        Winsize {
            ws_row: height,
            ws_col: width,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .unwrap();
}

struct Popup {
    child: Child,
    terminal: File,
    _receipt: Option<azami_worker::hook_receipts::Listener>,
}

impl Popup {
    fn open(fixture: &ServerFixture, socket: &Path, language: &str) -> Self {
        Self::open_at(fixture, socket, language, "lead-pane")
    }

    fn open_at(fixture: &ServerFixture, socket: &Path, language: &str, pane: &str) -> Self {
        Self::open_for_pane(
            fixture,
            socket,
            socket,
            language,
            std::env::var_os("PATH").unwrap_or_default(),
            pane,
        )
    }

    fn open_with_host(
        fixture: &ServerFixture,
        socket: &Path,
        opening: &Path,
        language: &str,
        command_path: std::ffi::OsString,
    ) -> Self {
        Self::open_for_pane(
            fixture,
            socket,
            opening,
            language,
            command_path,
            "lead-pane",
        )
    }

    fn open_for_pane(
        fixture: &ServerFixture,
        socket: &Path,
        opening: &Path,
        language: &str,
        command_path: std::ffi::OsString,
        pane: &str,
    ) -> Self {
        azami_config::save_worker_adapter(
            &fixture.directory.0.join("xdg/azami/config.toml"),
            "herdr",
            true,
            None,
        )
        .unwrap();
        herdr_registration::register(&fixture.directory.0.join("xdg"));
        let runtime = opening.parent().unwrap();
        let receipt_socket =
            azami_worker::hook_receipts::socket_path_for_runtime(Some(runtime)).unwrap();
        let receipt = (!azami_worker::hook_receipts::worker_running(&receipt_socket).unwrap())
            .then(|| {
                let listener =
                    azami_worker::hook_receipts::Listener::bind(&receipt_socket).unwrap();
                listener.publish_provider_socket(socket).unwrap();
                listener
            });
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let path = ptsname(&master, Vec::new()).unwrap();
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .open(Path::new(std::ffi::OsStr::from_bytes(path.to_bytes())))
            .unwrap();
        resize(&slave, 92, 29);
        let child = fixture
            .directory
            .azami()
            .env_remove("AZAMI_SERVER_URL")
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("HERDR_PANE_ID", "not-the-launching-window")
            .env("NO_COLOR", "1")
            .env("HERDR_SOCKET_PATH", opening)
            .env("PATH", command_path)
            .env("XDG_RUNTIME_DIR", opening.parent().unwrap())
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, socket)
            .env(
                "HERDR_PLUGIN_CONTEXT_JSON",
                serde_json::json!({
                    "focused_pane_id": pane,
                    "workspace_id": "work",
                    "focused_pane_cwd": fixture.directory.0,
                })
                .to_string(),
            )
            .args(["--lang", language, "herdr-picker-popup"])
            .stdin(slave.try_clone().unwrap())
            .stdout(slave.try_clone().unwrap())
            .stderr(slave)
            .spawn()
            .unwrap();
        Self {
            child,
            terminal: master.into(),
            _receipt: receipt,
        }
    }

    fn press(&mut self, keys: &[u8]) {
        self.terminal.write_all(keys).unwrap();
    }

    fn frame(&mut self, expected: &str) -> String {
        self.frame_for(expected, Duration::from_secs(5))
    }

    fn frame_for(&mut self, expected: &str, budget: Duration) -> String {
        self.wait_for_frame(expected, budget, |frame| frame.contains(expected))
    }

    fn settled_frame(&mut self, expected: &str) -> String {
        self.wait_for_frame(expected, Duration::from_secs(5), |frame| {
            frame.contains(expected)
                && (frame.contains("Worker connected") || frame.contains("Worker 接続済み"))
        })
    }

    fn ready_pane(&mut self, name: &str) {
        self.wait_for_frame(name, Duration::from_secs(5), |frame| {
            frame.contains("Worker connected")
                && frame
                    .lines()
                    .any(|row| row.contains(name) && row.contains("Ready"))
        });
    }

    fn wait_for_frame(
        &mut self,
        expected: &str,
        budget: Duration,
        condition: impl Fn(&str) -> bool,
    ) -> String {
        let deadline = Instant::now() + budget;
        let mut output = Vec::new();
        let mut buffer = [0; 8192];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "missing {expected:?}: {}",
                String::from_utf8_lossy(&output)
            );
            let timeout = Timespec {
                tv_sec: remaining.as_secs() as i64,
                tv_nsec: remaining.subsec_nanos().into(),
            };
            let mut fds = [PollFd::new(&self.terminal, PollFlags::IN)];
            match poll(&mut fds, Some(&timeout)) {
                Ok(0) | Err(rustix::io::Errno::INTR) => continue,
                result => {
                    result.unwrap();
                }
            }
            let count = match self.terminal.read(&mut buffer) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Ok(count) => count,
                Err(error) => panic!(
                    "popup ended before {expected}: {error}; {}",
                    String::from_utf8_lossy(&output)
                ),
            };
            assert!(
                count > 0,
                "popup reached EOF before {expected:?}, status {:?}, terminal output: {:?}",
                self.child.try_wait().unwrap(),
                String::from_utf8_lossy(&output)
            );
            output.extend_from_slice(&buffer[..count]);
            let rendered = String::from_utf8_lossy(&output);
            if let Some(start) = rendered.rfind("\x1b[2J") {
                let frame = terminal_text(&rendered[start..]);
                let footer = frame.lines().last().unwrap_or_default();
                let complete = [
                    "q close",
                    "q back",
                    "q 閉じる",
                    "q 戻る",
                    "↵ apply",
                    "↵ 適用",
                ]
                .into_iter()
                .any(|end| footer.ends_with(end));
                if condition(&frame) && complete {
                    return frame;
                }
            }
        }
    }
}

fn terminal_text(frame: &str) -> String {
    let mut text = String::new();
    let mut input = frame.chars().peekable();
    let mut row: Option<u16> = None;
    while let Some(ch) = input.next() {
        if ch == '\x1b' && input.next_if_eq(&'[').is_some() {
            let mut arguments = String::new();
            for end in input.by_ref() {
                if ('@'..='~').contains(&end) {
                    if end == 'H' {
                        let new_row = arguments
                            .split(';')
                            .next()
                            .and_then(|value| value.parse().ok());
                        if row != new_row {
                            text.push('\n');
                            row = new_row;
                        }
                    }
                    break;
                }
                arguments.push(end);
            }
        } else {
            text.push(ch);
        }
    }
    text
}

impl Drop for Popup {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enrolled_popup_creates_with_the_reviewed_seats_in_english() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-create-en"),
        Some(Scenario::Create("en")),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enrolled_popup_explains_a_stale_seat_and_preserves_the_draft_in_japanese() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-create-ja"),
        Some(Scenario::Create("ja")),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_creates_a_team_by_name_in_english() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-name-only-en"),
        Some(Scenario::NameOnly("en")),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_creates_a_team_by_name_in_japanese() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-name-only-ja"),
        Some(Scenario::NameOnly("ja")),
    )
    .await;
}

pub(super) async fn exercise_name_only(
    fixture: &ServerFixture,
    socket: &Path,
    operator: &Client,
    language: &str,
) {
    let (ready, optional, review, created) = if language == "ja" {
        (
            "この窓",
            "定義ファイル（任意）",
            "最初の着席を確認",
            "チームを作成しました",
        )
    } else {
        (
            "This window",
            "Definition file (optional)",
            "Review initial seating",
            "Team created",
        )
    };
    let teams = async || {
        operator
            .list_active_teams(ListActiveTeamsRequest::default())
            .await
            .unwrap()
            .teams
    };
    let mut popup = Popup::open(fixture, socket, language);
    let initial = tokio::task::block_in_place(|| popup.settled_frame(ready));
    popup.press(b"ndemo\r\r");
    let reviewed = tokio::task::block_in_place(|| popup.frame(review));
    assert!(initial.contains(optional), "{initial}");
    assert!(reviewed.contains("lead  →  lead desk"), "{reviewed}");
    assert!(!reviewed.contains("verify —"), "{reviewed}");
    assert!(teams().await.is_empty());

    popup.press(b"c");
    tokio::task::block_in_place(|| popup.frame(created));
    let listed = teams().await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].team_name.as_deref(), Some("demo"));
    let status = operator
        .read_run_status(ReadRunStatusRequest {
            run_id: listed[0].team_id.clone(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(status.vacant_role_ids.is_empty());
    let members = &status.member_overview.as_option().unwrap().members;
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].role_id, "lead");
    assert_eq!(members[0].is_coordinator, Some(true));
    assert_eq!(members[0].seat.as_option().unwrap().pane_id, "lead-pane");
}

async fn verify_notice_capacity(
    fixture: &ServerFixture,
    socket: &Path,
    worker: &ConnectedWorker,
    team: &str,
    deliveries: &mut DeliverySubscription,
) {
    use azami_formation::{MemberId, RunId};
    use azami_storage::test_fixtures::{
        fill_fixture_notice_capacity, fixture_pending_notice_counts,
    };

    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let (ordinary, guides) = fixture_pending_notice_counts(&storage).await.unwrap();
    assert_eq!(ordinary, 0);
    assert!(guides > 0);
    // Keep the verify seat bound in the Ledger while its pane is absent from
    // the current observation. Fixture notices stay pending without being offered.
    worker
        .report_observations(
            3,
            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: "lead-pane".into(),
                    session: ObservedSession {
                        session_id: r#"["fixture","codex","lead-session"]"#.into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }],
                ..Default::default()
            })),
        )
        .await
        .unwrap();
    fill_fixture_notice_capacity(&storage, &RunId(team.into()), &MemberId("member-2".into()))
        .await
        .unwrap();
    storage.sweep_messages().await.unwrap();
    assert_eq!(
        fixture_pending_notice_counts(&storage).await.unwrap(),
        (255, guides)
    );

    let mut command = fixture.directory.azami();
    command
        .env("HERDR_PANE_ID", "lead-pane")
        .env("XDG_RUNTIME_DIR", socket.parent().unwrap())
        .args(["--json", "message", "write", "coordinator", "--team", team]);
    let output = tokio::process::Command::from(command)
        .stdin(File::open(fixture.directory.0.join("formation.toml")).unwrap())
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let message_id = result["result"]["message_id"].as_str().unwrap();
    assert_eq!(
        fixture_pending_notice_counts(&storage).await.unwrap(),
        (256, guides)
    );

    let offer = tokio::time::timeout(Duration::from_secs(4), deliveries.receive())
        .await
        .expect("the current Worker receives the ordinary Message")
        .unwrap()
        .unwrap();
    assert_eq!(offer.run_id, team);
    assert_eq!(offer.pane_id, "lead-pane");
    assert_eq!(
        offer.purpose.as_known(),
        Some(azami_client::DeliveryPurpose::TeamMessage)
    );
    assert_eq!(offer.message.message_id, message_id);
}

pub(super) async fn exercise(
    fixture: &ServerFixture,
    socket: &Path,
    operator: &Client,
    language: &str,
    worker: &ConnectedWorker,
    proxy: Option<&super::response_loss::Proxy>,
    (change_window, change_addition_window): (impl AsyncFnOnce(), impl Fn(bool)),
) {
    let ja = language == "ja";
    let mut popup = Popup::open(fixture, socket, language);
    let ready = if ja { "この窓" } else { "This window" };
    let review = if ja {
        "最初の着席を確認"
    } else {
        "Review initial seating"
    };
    let created = if ja {
        "チームを作成しました"
    } else {
        "Team created"
    };
    let teams = async || {
        operator
            .list_active_teams(ListActiveTeamsRequest::default())
            .await
            .unwrap()
            .teams
    };
    let initial = tokio::task::block_in_place(|| popup.settled_frame(ready));
    assert!(
        initial.contains("formation.toml")
            && initial.contains("lead desk")
            && initial.contains("verify desk"),
        "{initial}"
    );
    assert!(!initial.contains("lead-session"));

    // Name the Team, assign both roles, and review. All inputs fit on the opening screen.
    popup.press(b"ndemo\re\x1b[BE\r");
    let reviewed = tokio::task::block_in_place(|| popup.frame(review));
    assert!(reviewed.contains("lead  →  lead desk"), "{reviewed}");
    assert!(reviewed.contains("verify  →  verify desk"), "{reviewed}");
    assert!(teams().await.is_empty());

    if !ja {
        // Escape returns to the draft without dispatch. A fresh review is required.
        popup.press(b"\x1b");
        tokio::task::block_in_place(|| popup.settled_frame(ready));
        assert!(teams().await.is_empty());
        popup.press(b"\r");
        tokio::task::block_in_place(|| popup.frame(review));
    }
    // The reviewed binding changes before C. The original draft must stay editable.
    change_window().await;
    popup.press(b"c");
    let refused = tokio::task::block_in_place(|| {
        popup.frame(if ja {
            "窓が変わったか使用中"
        } else {
            "A selected window changed or is occupied."
        })
    });
    assert!(refused.contains("demo") && refused.contains(if ja { "R を押し" } else { "Press R" }));
    assert!(teams().await.is_empty());
    println!("refusal {language}: {refused}");
    popup.press(b"r");
    let refreshed = tokio::task::block_in_place(|| {
        popup.frame(if ja {
            "選んだ席の観測が変わりました"
        } else {
            "A selected binding changed."
        })
    });
    assert!(refreshed.contains("demo") && refreshed.contains("lead"));
    popup.press(b"E\r");
    tokio::task::block_in_place(|| popup.frame(review));
    let lost = proxy
        .filter(|_| ja)
        .map(|proxy| proxy.hold_next("POST /azami.v1.FormationService/StartRun ".into()));
    popup.press(b"c");
    if let Some(lost) = lost {
        tokio::time::timeout(Duration::from_secs(5), lost.arrived)
            .await
            .unwrap()
            .unwrap();
        lost.forward.send(()).unwrap();
        let response = tokio::time::timeout(Duration::from_secs(5), lost.responded)
            .await
            .unwrap()
            .unwrap();
        assert!(response.contains(" 200 "), "{response}");
        tokio::task::block_in_place(|| popup.frame("チームの作成結果を確認できません"));
        // Keep the committed response inaccessible until the client's retry budget ends.
        drop(lost.return_response);
        assert_eq!(teams().await.len(), 1);
        popup.press(b"\r");
    }
    let success = tokio::task::block_in_place(|| popup.frame(created));
    assert!(
        success.contains(if ja {
            "編成のメッセージが届いたか確認できていません"
        } else {
            "The formation Message delivery is unconfirmed."
        }),
        "{success}"
    );
    let listed = teams().await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].team_name.as_deref(), Some("demo"));
    assert!(success.contains(&listed[0].team_id), "{success}");
    let status = operator
        .read_run_status(ReadRunStatusRequest {
            run_id: listed[0].team_id.clone(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(status.seated_roles, 2);
    for key in [b"\r", b"c"] {
        popup.press(key);
        tokio::task::block_in_place(|| popup.frame(created));
    }
    let pane = "lead-pane";
    let mut deliveries = worker.subscribe_deliveries().await.unwrap();
    let mut first = collect_notices(&mut deliveries, &["lead-pane", "verify-pane"]).await;
    let offer = first.remove("lead-pane").unwrap();
    if let Some(welcome) = first.remove("verify-pane") {
        assert_welcome(fixture, socket, &welcome, "verify", true).await;
    }
    assert_eq!(offer.pane_id, pane);
    assert_eq!(offer.run_id, listed[0].team_id);
    assert_eq!(offer.member_id, "member-1");
    assert_eq!(
        offer.expected_session_id,
        r#"["fixture","codex","lead-session"]"#
    );
    assert!(
        offer
            .message
            .message_id
            .starts_with("message:formation-notice:")
    );
    assert!(offer.message.coordinator_guide_team_name.is_none());
    assert!(
        tokio::time::timeout(Duration::from_millis(1200), deliveries.receive())
            .await
            .is_err()
    );

    let from_coordinator = |args: &[&str]| {
        let mut command = fixture.directory.azami();
        command
            .env_remove("AZAMI_SERVER_URL")
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env("HERDR_PANE_ID", pane)
            .env("XDG_RUNTIME_DIR", socket.parent().unwrap())
            .args(args);
        tokio::process::Command::from(command).output()
    };
    let own = from_coordinator(&["member", "show", "--json"])
        .await
        .unwrap();
    assert!(own.status.success(), "{own:?}");
    let result: serde_json::Value = serde_json::from_slice(&own.stdout).unwrap();
    let contexts = result["result"]["contexts"].as_array().unwrap();
    assert_eq!(contexts.len(), 1);
    assert_eq!(contexts[0]["result"]["team_id"], listed[0].team_id);
    assert_eq!(contexts[0]["actor"]["member_id"], "member-1");
    let seat = &contexts[0]["result"]["member_overview"]["members"][0];
    assert_eq!(seat["role_id"], "lead");
    assert_eq!(seat["seat"]["pane_id"], pane);
    let mut seated = Popup::open(fixture, socket, language);
    let expected = if ja { "チーム demo" } else { "Team demo" };
    let frame = tokio::task::block_in_place(|| seated.frame(expected));
    assert!(
        frame.contains("demo · lead") && frame.contains("lead desk"),
        "{frame}"
    );
    assert!(
        !frame.contains("node_id") && !frame.contains("lead-pane"),
        "{frame}"
    );
    let posted = from_coordinator(&[
        "message",
        "read",
        &offer.message.message_id,
        "--team",
        &listed[0].team_id,
    ])
    .await
    .unwrap();
    assert!(posted.status.success(), "{posted:?}");
    let body = String::from_utf8(posted.stdout).unwrap();
    assert!(body.contains("チーム「demo」を編成しました"), "{body}");
    assert_eq!(status.communication_tag.as_deref(), Some("ja"));
    assert!(
        body.contains("lead desk") && body.contains("verify desk"),
        "{body}"
    );
    assert!(
        body.contains("azami skills read coordinator") && body.contains("azami task create"),
        "{body}"
    );
    let skill = from_coordinator(&["skills", "read", "coordinator"])
        .await
        .unwrap();
    assert!(skill.status.success(), "{skill:?}");
    assert!(
        String::from_utf8(skill.stdout)
            .unwrap()
            .contains("Coordinate an Azami Team")
    );
    assert!(
        !fixture
            .directory
            .0
            .join("home/.local/state/azami/herdr-picker")
            .exists()
    );
    if !ja {
        let mut member = Popup::open_at(fixture, socket, language, "verify-pane");
        let member_frame = tokio::task::block_in_place(|| member.frame("Team demo"));
        assert!(member_frame.contains("verify desk"));
        assert!(!member_frame.contains("space select"), "{member_frame}");
        member.press(b"\x1b[B nignored\r\rc");
        let status = operator
            .read_run_status(ReadRunStatusRequest {
                run_id: listed[0].team_id.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(status.seated_roles, 2);

        assert!(!frame.contains("space select"), "{frame}");
        seated.press(b"\x1b[B\x1b[B");
        tokio::task::block_in_place(|| seated.frame("space select"));
        seated.press(b"ndocs\r\x1b[Bntest\r\r");
        let mut review = tokio::task::block_in_place(|| seated.frame("Review seats to add"));
        assert!(
            review.contains("docs  →  docs desk") && review.contains("test  →  test desk"),
            "{review}"
        );
        if !review.contains("チーム「demo」に席を追加しました") {
            seated.press(b"\x1b[B");
            review =
                tokio::task::block_in_place(|| seated.frame("チーム「demo」に席を追加しました"));
        }
        assert!(
            review.contains("チーム「demo」に席を追加しました"),
            "{review}"
        );
        change_addition_window(true);
        seated.press(b"c");
        tokio::task::block_in_place(|| {
            seated.frame("A selected window or the seating plan changed.")
        });
        let after_refusal = operator
            .read_run_status(ReadRunStatusRequest {
                run_id: listed[0].team_id.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(after_refusal.seated_roles, 2);
        assert_eq!(after_refusal.ledger_sequence, status.ledger_sequence);
        change_addition_window(false);
        seated.press(b"r");
        tokio::task::block_in_place(|| seated.ready_pane("test desk"));
        seated.press(b"\x1b[Andocs\r\x1b[Bntest\r\r");
        tokio::task::block_in_place(|| seated.frame("Review seats to add"));
        let lost = proxy
            .expect("the supported English fixture has a response proxy")
            .hold_next("POST /azami.v1.WorkerService/ExecuteFormationEntry ".into());
        seated.press(b"c");
        tokio::time::timeout(Duration::from_secs(5), lost.arrived)
            .await
            .unwrap()
            .unwrap();
        lost.forward.send(()).unwrap();
        let response = tokio::time::timeout(Duration::from_secs(5), lost.responded)
            .await
            .unwrap()
            .unwrap();
        assert!(response.contains(" 200 "), "{response}");
        let unconfirmed =
            tokio::task::block_in_place(|| seated.frame("Seating result is unconfirmed."));
        assert!(
            unconfirmed.contains("check the same command"),
            "{unconfirmed}"
        );
        assert!(
            !unconfirmed.contains("azami member add --team"),
            "{unconfirmed}"
        );
        drop(lost.return_response);
        // Delivery offers are emitted only after the reservation Events commit.
        // Capture them before taking the Ledger sequence used to check replay.
        let mut added_seats =
            collect_notices(&mut deliveries, &["lead-pane", "docs-pane", "test-pane"]).await;
        let committed = operator
            .read_run_status(ReadRunStatusRequest {
                run_id: listed[0].team_id.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(committed.seated_roles, 4);
        change_addition_window(true);
        let lookup = proxy
            .unwrap()
            .hold_next("POST /azami.v1.WorkerService/PrepareFormationEntry ".into());
        seated.press(b"c");
        tokio::time::timeout(Duration::from_secs(5), lookup.arrived)
            .await
            .unwrap()
            .unwrap();
        lookup.forward.send(()).unwrap();
        let read = tokio::time::timeout(Duration::from_secs(5), lookup.responded)
            .await
            .unwrap()
            .unwrap();
        assert!(read.contains(" 200 "), "{read}");
        lookup.return_response.send(()).unwrap();
        tokio::task::block_in_place(|| seated.frame("Seats added."));
        let reconciled = operator
            .read_run_status(ReadRunStatusRequest {
                run_id: listed[0].team_id.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(reconciled.seated_roles, committed.seated_roles);
        assert_eq!(reconciled.ledger_sequence, committed.ledger_sequence);
        change_addition_window(false);
        let delta = added_seats.remove("lead-pane").unwrap();
        for (pane, role) in [("docs-pane", "docs"), ("test-pane", "test")] {
            assert_welcome(
                fixture,
                socket,
                &added_seats.remove(pane).unwrap(),
                role,
                true,
            )
            .await;
        }
        assert!(
            delta
                .message
                .message_id
                .starts_with("message:formation-notice:")
        );
        assert_eq!(delta.pane_id, "lead-pane");
        let published = from_coordinator(&[
            "message",
            "read",
            &delta.message.message_id,
            "--team",
            &listed[0].team_id,
        ])
        .await
        .unwrap();
        assert!(published.status.success(), "{published:?}");
        let delta = String::from_utf8(published.stdout).unwrap();
        assert!(
            delta.contains("チーム「demo」に席を追加しました"),
            "{delta}"
        );
        assert!(
            delta.contains("docs desk") && delta.contains("test desk"),
            "{delta}"
        );
        assert!(
            !delta.contains("lead desk") && !delta.contains("verify desk"),
            "{delta}"
        );
        seated.press(b"rr");
        assert!(
            tokio::time::timeout(Duration::from_millis(1200), deliveries.receive())
                .await
                .is_err()
        );
        let status = operator
            .read_run_status(ReadRunStatusRequest {
                run_id: listed[0].team_id.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(status.seated_roles, 4);

        let team = &listed[0].team_id;
        let operator_args = [
            "--lang",
            "en",
            "member",
            "add",
            "--operator",
            "--team",
            team,
            "--command-id",
            "operator-cli-add",
            "--new-role",
            "package@operator desk",
        ];
        let run_operator = async || {
            let mut command = fixture.directory.azami();
            command
                .env("AZAMI_SERVER_URL", &fixture.origin)
                .args(operator_args);
            tokio::process::Command::from(command)
                .output()
                .await
                .unwrap()
        };
        let added = run_operator().await;
        assert!(added.status.success(), "{added:?}");
        let mut added_seats =
            collect_notices(&mut deliveries, &["lead-pane", "operator-pane"]).await;
        let offer = added_seats.remove("lead-pane").unwrap();
        assert_welcome(
            fixture,
            socket,
            &added_seats.remove("operator-pane").unwrap(),
            "package",
            true,
        )
        .await;
        assert_eq!(offer.pane_id, "lead-pane");
        assert_eq!(offer.member_id, "member-1");
        assert!(
            offer
                .message
                .message_id
                .starts_with("message:formation-notice:")
        );
        use sha2::{Digest as _, Sha256};
        let binding = worker
            .bind_delivery_session(azami_client::BindDeliverySessionRequest {
                command_id: format!(
                    "worker-bind:{}:{}:{}",
                    offer.delivery_id,
                    worker.generation(),
                    offer.notice_attempt
                ),
                delivery_id: offer.delivery_id.clone(),
                session_id: offer.expected_session_id.clone(),
                native_session_id: Some("lead-session".into()),
                token_digest: Sha256::digest(b"fixture-cli-add").to_vec(),
                ..Default::default()
            })
            .await
            .unwrap();
        let (_, body) = worker
            .begin_delivery_input_with_body(
                &offer.delivery_id,
                &offer.expected_session_id,
                &binding,
                true,
            )
            .await
            .unwrap();
        let body = body.expect("the native route carries the recorded formation Message");
        assert!(
            body.contains("チーム「demo」に席を追加しました")
                && body.contains("package")
                && body.contains("operator desk"),
            "{body}"
        );
        assert!(
            !body.contains("verify desk") && !body.contains("test desk"),
            "{body}"
        );
        assert!(run_operator().await.status.success());

        let self_args = [
            "--json",
            "member",
            "add",
            "--team",
            team,
            "--command-id",
            "coordinator-cli-add",
            "--new-role",
            "self@self desk",
        ];
        let added = from_coordinator(&self_args).await.unwrap();
        assert!(added.status.success(), "{added:?}");
        let result: serde_json::Value = serde_json::from_slice(&added.stdout).unwrap();
        assert_eq!(result["result"]["added"][0]["role_id"], "self");
        assert!(from_coordinator(&self_args).await.unwrap().status.success());
        let mut added_seats = collect_notices(&mut deliveries, &["self-pane"]).await;
        assert_welcome(
            fixture,
            socket,
            &added_seats.remove("self-pane").unwrap(),
            "self",
            true,
        )
        .await;
        assert!(
            tokio::time::timeout(Duration::from_millis(1200), deliveries.receive())
                .await
                .is_err()
        );
        let status = operator
            .read_run_status(ReadRunStatusRequest {
                run_id: team.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(status.seated_roles, 6);
        verify_notice_capacity(fixture, socket, worker, team, &mut deliveries).await;
    }
    println!("review {language}: {reviewed}\ncreated {language}: {success}");
}

async fn collect_notices(
    deliveries: &mut DeliverySubscription,
    panes: &[&str],
) -> std::collections::HashMap<String, azami_client::Delivery> {
    let mut notices = std::collections::HashMap::new();
    for _ in panes {
        let notice = tokio::time::timeout(Duration::from_secs(4), deliveries.receive())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(
            notice
                .message
                .message_id
                .starts_with("message:formation-notice:")
        );
        assert!(panes.contains(&notice.pane_id.as_str()), "{notice:?}");
        assert!(notices.insert(notice.pane_id.clone(), notice).is_none());
    }
    notices
}

async fn assert_welcome(
    fixture: &ServerFixture,
    socket: &Path,
    notice: &azami_client::Delivery,
    role: &str,
    japanese: bool,
) {
    let mut command = fixture.directory.azami();
    command
        .env("HERDR_PANE_ID", &notice.pane_id)
        .env("XDG_RUNTIME_DIR", socket.parent().unwrap())
        .args([
            "--lang",
            "en",
            "message",
            "read",
            &notice.message.message_id,
            "--team",
            &notice.run_id,
        ]);
    let output = tokio::process::Command::from(command)
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{}: {output:?}", notice.pane_id);
    let body = String::from_utf8(output.stdout).unwrap();
    let expected = if japanese {
        format!("azami: チーム「demo」に入りました。あなたは {role} です。")
    } else {
        format!("azami: You joined Team demo. Your role is {role}.")
    };
    assert!(body.contains(&expected), "{body}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enrolled_popup_blocks_creation_until_the_complete_review_fits() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-short-review"),
        Some(Scenario::ShortReview),
    )
    .await;
}

pub(super) async fn exercise_short(fixture: &ServerFixture, socket: &Path, operator: &Client) {
    for (language, height, guidance, ready, confirm) in [
        (
            "en",
            13,
            "Make this window larger to review every seat.",
            "This window",
            "c create Team",
        ),
        (
            "ja",
            15,
            "すべての席を確認できるよう、窓を広げてください。",
            "この窓",
            "c チームを作成",
        ),
    ] {
        let mut popup = Popup::open(fixture, socket, language);
        let draft = tokio::task::block_in_place(|| popup.settled_frame(ready));
        assert!(draft.contains(if language == "ja" {
            "e 役割"
        } else {
            "e role"
        }));
        popup.press(b"ndemo\re\r");
        let vacant = tokio::task::block_in_place(|| popup.frame(confirm));
        assert!(vacant.contains(if language == "ja" {
            "verify — 空席"
        } else {
            "verify — Unseated"
        }));
        popup.press(b"\x1b");
        tokio::task::block_in_place(|| popup.settled_frame(ready));
        popup.press(b"\x1b[BE\r");
        let review = tokio::task::block_in_place(|| popup.frame(confirm));
        assert!(review.contains("lead  →  lead desk") && review.contains("verify  →  verify desk"));

        if language == "en" {
            resize(&popup.terminal, 12, 29);
            popup.press(b"?");
            let narrow = tokio::task::block_in_place(|| popup.frame("Make"));
            assert!(!narrow.contains("→") && !narrow.contains(confirm));
            popup.press(b"c");
            tokio::task::block_in_place(|| popup.frame("Make"));
            resize(&popup.terminal, 92, 29);
            popup.press(b"?");
            tokio::task::block_in_place(|| popup.frame(confirm));
            assert!(
                operator
                    .list_active_teams(ListActiveTeamsRequest::default())
                    .await
                    .unwrap()
                    .teams
                    .is_empty()
            );
        }

        resize(&popup.terminal, 92, height);
        popup.press(b"?");
        let short = tokio::task::block_in_place(|| popup.frame(guidance));
        assert!(
            !short.contains(confirm) && !short.contains("  →  "),
            "{short}"
        );
        println!("{language} ({height} rows): {short}");
        // Escape proves the application consumed the preceding C and stayed in the review.
        popup.press(b"c\x1b");
        tokio::task::block_in_place(|| popup.frame("formation.toml"));
        assert!(
            operator
                .list_active_teams(ListActiveTeamsRequest::default())
                .await
                .unwrap()
                .teams
                .is_empty()
        );

        if language == "ja" {
            resize(&popup.terminal, 92, 29);
            // Remove the second assignment. The review still names that Role as vacant.
            popup.press(b"e\r");
            let review = tokio::task::block_in_place(|| popup.frame(confirm));
            assert!(review.contains("verify — 空席"));
            popup.press(b"c");
            tokio::task::block_in_place(|| popup.frame("チームを作成しました"));
            assert_eq!(
                operator
                    .list_active_teams(ListActiveTeamsRequest::default())
                    .await
                    .unwrap()
                    .teams
                    .len(),
                1
            );
            let team = operator
                .list_active_teams(ListActiveTeamsRequest::default())
                .await
                .unwrap()
                .teams
                .pop()
                .unwrap();
            let status = operator
                .read_run_status(ReadRunStatusRequest {
                    run_id: team.team_id,
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(status.seated_roles, 1);
            assert_eq!(status.vacant_role_ids, ["verify"]);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_refuses_mixed_observations_and_can_close_while_git_waits() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-read-guards"),
        Some(Scenario::ReadGuards),
    )
    .await;
}

pub(super) async fn exercise_read_guards(
    fixture: &ServerFixture,
    socket: &Path,
    operator: &Client,
    change_local_session: impl Fn(bool),
) {
    let foreign = socket.with_extension("foreign");
    let _other_socket = tokio::net::UnixListener::bind(&foreign).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut wrong = Popup::open_with_host(fixture, socket, &foreign, "en", path.clone());
    let frame = tokio::task::block_in_place(|| wrong.frame("different Herdr session"));
    assert!(
        !frame.contains("lead desk") && !frame.contains("No pane observations"),
        "{frame}"
    );
    drop(std::mem::replace(
        &mut wrong.terminal,
        File::open("/dev/null").unwrap(),
    ));
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if let Some(status) = wrong.child.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("disconnect closes the Picker without a key press");
    drop(wrong);

    let runtime = foreign.parent().unwrap();
    let receipt = azami_worker::hook_receipts::socket_path_for_runtime(Some(runtime)).unwrap();
    let listener = azami_worker::hook_receipts::Listener::bind(&receipt).unwrap();
    listener.publish_provider_socket(&foreign).unwrap();
    let mut conflicting = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| conflicting.frame("different Herdr session"));
    drop(conflicting);
    drop(listener);

    let mut changing = Popup::open(fixture, socket, "en");
    let frame = tokio::task::block_in_place(|| changing.settled_frame("Session changed"));
    assert!(frame.contains("verify desk"), "{frame}");
    changing.press(b"ndemo\re\x1b[BE\r");
    let review = tokio::task::block_in_place(|| changing.frame("Review initial seating"));
    assert!(review.contains("verify — Unseated"), "{review}");
    assert!(!review.contains("verify  →  verify desk"), "{review}");
    assert!(
        operator
            .list_active_teams(ListActiveTeamsRequest::default())
            .await
            .unwrap()
            .teams
            .is_empty()
    );
    change_local_session(false);
    changing.press(b"\x1b");
    tokio::task::block_in_place(|| changing.settled_frame("Session changed"));
    changing.press(b"r");
    tokio::task::block_in_place(|| changing.ready_pane("verify desk"));
    changing.press(b"E\r");
    let review = tokio::task::block_in_place(|| changing.frame("Review initial seating"));
    assert!(review.contains("verify  →  verify desk"), "{review}");
    // Change only the local session. The Server still accepts the old view.
    change_local_session(true);
    changing.press(b"c");
    tokio::task::block_in_place(|| changing.frame("A selected window changed or is occupied."));
    assert!(
        operator
            .list_active_teams(ListActiveTeamsRequest::default())
            .await
            .unwrap()
            .teams
            .is_empty()
    );
    drop(changing);

    let stub = fixture.directory.0.join("slow-git");
    std::fs::create_dir(&stub).unwrap();
    crate::executable_fixture::write_executable(
        stub.join("git"),
        "#!/bin/sh\n: > \"$0.started\"\nexec /bin/sleep 15\n",
        0o700,
    );
    let git_started = stub.join("git.started");
    let path =
        std::env::join_paths(std::iter::once(stub).chain(std::env::split_paths(&path))).unwrap();
    let mut slow = Popup::open_with_host(fixture, socket, socket, "en", path.clone());
    tokio::task::block_in_place(|| slow.frame("Reading windows"));
    tokio::time::timeout(Duration::from_secs(1), async {
        while !git_started.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Git is running before Escape");
    let preview = tokio::task::block_in_place(|| slow.frame("lead desk"));
    assert!(
        !preview.contains("Worker connected") && preview.contains("Loading"),
        "{preview}"
    );
    slow.press(b"\t");
    tokio::task::block_in_place(|| slow.frame("[Teams]"));
    slow.press(b"\x1b");
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if let Some(status) = slow.child.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Escape closes Picker while Git is still outstanding");

    let started = Instant::now();
    let mut timeout = Popup::open_with_host(fixture, socket, socket, "en", path);
    let shown = tokio::task::block_in_place(|| timeout.frame("Could not verify some repositories"));
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "one timeout for the whole list"
    );
    assert!(!shown.contains("verify desk"), "{shown}");
    timeout.press(b"l");
    let shown = tokio::task::block_in_place(|| timeout.frame("Repo unverified"));
    assert!(shown.contains("verify desk"), "{shown}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_formation_messages_use_the_actor_language_for_an_untagged_team() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-legacy-language"),
        Some(Scenario::LegacyLanguage),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_sends_only_the_localized_first_turn_to_a_pending_window() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-pending-language"),
        Some(Scenario::PendingLanguage),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_announces_before_disbanding() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-disband"),
        Some(Scenario::Disband(Disband::Ready)),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_disbands_when_a_notice_does_not_reach_its_window() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-disband-missing"),
        Some(Scenario::Disband(Disband::Missing)),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_withdraws_the_notice_if_work_arrives_during_disband() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-disband-race"),
        Some(Scenario::Disband(Disband::NewTask)),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_requires_fresh_confirmation_when_a_seat_is_added() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-disband-seat-change"),
        Some(Scenario::Disband(Disband::SeatChange)),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_rejects_a_replaced_seat_before_confirmation_without_announcing() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-disband-before-confirmation"),
        Some(Scenario::Disband(Disband::SeatChangeBeforeConfirmation)),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_fixture_cli_closure_uses_the_same_notice() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-disband-cli"),
        Some(Scenario::Disband(Disband::Cli)),
    )
    .await;
}

pub(super) async fn exercise_disband(
    fixture: &ServerFixture,
    socket: &Path,
    operator: &Client,
    worker: &ConnectedWorker,
    case: Disband,
) {
    use azami_client::{
        DirectDeliveryOutcome, DirectDeliveryRoute, ReportDirectDeliveryOutcomeRequest,
    };
    use azami_plugin::{TargetId, WorkerHost as _};

    let missing = case == Disband::Missing;
    let host = azami_plugin_herdr::HerdrWorkerProvider::default()
        .host(Some(socket))
        .unwrap();
    let mut panes = Vec::new();
    for (pane, session, label) in [
        ("lead-pane", "lead-session", "lead desk"),
        ("verify-pane", "verify-session", "verify desk"),
    ]
    .into_iter()
    .chain(
        matches!(
            case,
            Disband::SeatChange | Disband::SeatChangeBeforeConfirmation
        )
        .then_some(("docs-pane", "docs-session", "docs desk")),
    ) {
        panes.push(ObservedPane {
            pane_id: pane.into(),
            label: Some(label.into()),
            window_id: host.window_id_at(&TargetId(pane.into())).await.unwrap(),
            session: ObservedSession {
                session_id: format!(r#"["fixture","codex","{session}"]"#),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
    }
    let mut deliveries = worker.subscribe_deliveries().await.unwrap();
    worker
        .report_observations(
            2,
            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                panes,
                ..Default::default()
            })),
        )
        .await
        .unwrap();

    let mut popup = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| popup.settled_frame("verify desk"));
    popup.press(b"ndemo\re\x1b[BE\r");
    tokio::task::block_in_place(|| popup.frame("Review initial seating"));
    popup.press(b"c");
    tokio::task::block_in_place(|| popup.frame("Team created"));
    drop(popup);
    let visible = operator
        .list_active_teams(ListActiveTeamsRequest::default())
        .await
        .unwrap();
    let team = &visible.teams[0].team_id;
    let read = || {
        operator.read_run_status(ReadRunStatusRequest {
            run_id: team.clone(),
            ..Default::default()
        })
    };

    let invoke = |args: &[&str]| {
        let mut command = fixture.directory.azami();
        command
            .env_remove("AZAMI_SERVER_URL")
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("HERDR_PANE_ID", "lead-pane")
            .env("HERDR_SOCKET_PATH", socket)
            .env("XDG_RUNTIME_DIR", socket.parent().unwrap())
            .args(args);
        tokio::task::spawn_blocking(move || command.output().unwrap())
    };
    let status = read().await.unwrap();
    let member = status
        .member_overview
        .as_option()
        .unwrap()
        .members
        .iter()
        .find(|member| member.role_id == "verify")
        .unwrap();
    let create = || {
        invoke(&[
            "task",
            "create",
            "--team",
            team,
            &member.member_id,
            "--summary",
            "Verify the release",
            "--acceptance",
            "Look at the output",
            "--command-id",
            "disband-active",
        ])
    };
    if case == Disband::Ready {
        let created = create().await.unwrap();
        assert!(created.status.success(), "{created:?}");
    }

    let mut popup = (case != Disband::Cli)
        .then(|| Popup::open(fixture, socket, if missing { "ja" } else { "en" }));
    if let Some(popup) = &mut popup {
        tokio::task::block_in_place(|| {
            popup.settled_frame(if missing { "d 解散" } else { "d disband" })
        });
        popup.press(b"d");
        if case == Disband::Ready {
            let blocked = tokio::task::block_in_place(|| popup.frame("Verify the release"));
            assert!(
                blocked.contains("Members with unfinished Tasks") && blocked.contains("verify"),
                "{blocked}"
            );
            assert!(!blocked.contains("c confirm closure"), "{blocked}");
            popup.press(b"c");
            assert_eq!(read().await.unwrap().open_assignments, 1);
            assert!(!read().await.unwrap().ended);
            let canceled = invoke(&[
                "task",
                "cancel",
                "task:disband-active",
                "--team",
                team,
                "--reason",
                "The release was postponed",
            ])
            .await
            .unwrap();
            assert!(canceled.status.success(), "{canceled:?}");
            popup.press(b"r");
        }
        let confirmation = tokio::task::block_in_place(|| {
            popup.frame(if missing {
                "c 解散する"
            } else {
                "c confirm closure"
            })
        });
        assert!(confirmation.contains("demo"), "{confirmation}");
    }
    assert!(!read().await.unwrap().ended);
    if case == Disband::SeatChangeBeforeConfirmation {
        let removed = invoke(&[
            "member",
            "delete",
            "--team",
            team,
            &member.member_id,
            "--command-id",
            "disband-seat-removed-before-confirmation",
        ])
        .await
        .unwrap();
        assert!(removed.status.success(), "{removed:?}");
        let added = invoke(&[
            "member",
            "add",
            "--team",
            team,
            "verify@docs desk",
            "--command-id",
            "disband-seat-replaced-before-confirmation",
        ])
        .await
        .unwrap();
        assert!(added.status.success(), "{added:?}");
        let popup = popup.as_mut().unwrap();
        popup.press(b"cc");
        let frame = tokio::task::block_in_place(|| {
            popup.frame_for("Review the closure again.", Duration::from_secs(8))
        });
        assert!(!frame.contains("c confirm closure"), "{frame}");
        let status = read().await.unwrap();
        assert!(!status.ended);
        assert_eq!(status.seated_roles, 2);
        let replacement = status
            .member_overview
            .as_option()
            .unwrap()
            .members
            .iter()
            .find(|seat| seat.role_id == "verify")
            .unwrap();
        assert_ne!(replacement.member_id, member.member_id);
        while let Ok(Ok(Some(offer))) =
            tokio::time::timeout(Duration::from_millis(100), deliveries.receive()).await
        {
            assert!(
                !offer.message.as_option().is_some_and(|message| message
                    .body
                    .starts_with("azami: チーム「demo」を解散します。")),
                "a stale confirmation registered an advance notice"
            );
        }
        return;
    }
    let started = Instant::now();
    let cli = if let Some(popup) = &mut popup {
        popup.press(b"cc");
        None
    } else {
        Some(invoke(&[
            "--json",
            "team",
            "close",
            team,
            "--command-id",
            "cli-disband",
        ]))
    };
    let mut announced = std::collections::BTreeSet::new();
    while announced.len() < 2 {
        let offer = tokio::time::timeout(Duration::from_secs(4), deliveries.receive())
            .await
            .expect("the Worker received the close notice")
            .unwrap()
            .unwrap();
        let Some(message) = offer.message.as_option() else {
            continue;
        };
        if offer.window_id.is_none() {
            continue;
        }
        let is_closure = message
            .body
            .starts_with("azami: チーム「demo」を解散します。");
        if is_closure {
            assert!(!read().await.unwrap().ended, "notice must precede closure");
            assert!(
                announced.insert(offer.pane_id.clone()),
                "a second notice for the same window"
            );
            if case == Disband::NewTask && announced.len() == 1 {
                let created = create().await.unwrap();
                assert!(created.status.success(), "{created:?}");
            }
            if case == Disband::SeatChange && announced.len() == 1 {
                let added = invoke(&[
                    "member",
                    "add",
                    "--team",
                    team,
                    "--new-role",
                    "docs@docs desk",
                    "--command-id",
                    "disband-seat-added",
                ])
                .await
                .unwrap();
                assert!(added.status.success(), "{added:?}");
            }
            if missing && offer.pane_id == "verify-pane" {
                continue;
            }
        }
        worker
            .report_direct_delivery_outcome(ReportDirectDeliveryOutcomeRequest {
                delivery_id: offer.delivery_id,
                window_id: offer.window_id,
                outcome: DirectDeliveryOutcome::HandedOff.into(),
                route: DirectDeliveryRoute::Terminal.into(),
                ..Default::default()
            })
            .await
            .unwrap();
    }
    assert_eq!(
        announced.into_iter().collect::<Vec<_>>(),
        ["lead-pane", "verify-pane"]
    );
    if let Some(cli) = cli {
        let result = cli.await.unwrap();
        assert!(result.status.success(), "{result:?}");
        let parsed: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(parsed["result"]["team_id"], team.as_str());
        let reconciled = invoke(&[
            "--json",
            "team",
            "close",
            team,
            "--command-id",
            "cli-disband",
        ])
        .await
        .unwrap();
        assert!(reconciled.status.success(), "{reconciled:?}");
        let parsed: serde_json::Value = serde_json::from_slice(&reconciled.stdout).unwrap();
        assert_eq!(parsed["result"]["closure_notice_status"], "replayed");
        assert!(parsed["result"].get("unconfirmed_notice_roles").is_none());
    } else if matches!(case, Disband::NewTask | Disband::SeatChange) {
        let mut withdrawn = std::collections::BTreeSet::new();
        while withdrawn.len() < 2 {
            let offer = tokio::time::timeout(Duration::from_secs(4), deliveries.receive())
                .await
                .expect("the Worker received the cancellation")
                .unwrap()
                .unwrap();
            if offer.window_id.is_some()
                && offer.message.as_option().is_some_and(|message| {
                    message
                        .body
                        .starts_with("azami: チーム「demo」の解散は取りやめになりました。")
                })
            {
                assert!(withdrawn.insert(offer.pane_id));
                if case == Disband::SeatChange {
                    worker
                        .report_direct_delivery_outcome(ReportDirectDeliveryOutcomeRequest {
                            delivery_id: offer.delivery_id,
                            window_id: offer.window_id,
                            outcome: DirectDeliveryOutcome::HandedOff.into(),
                            route: DirectDeliveryRoute::Terminal.into(),
                            ..Default::default()
                        })
                        .await
                        .unwrap();
                }
            }
        }
        let popup = popup.as_mut().unwrap();
        if case == Disband::SeatChange {
            let frame = tokio::task::block_in_place(|| {
                popup.frame_for("Review the closure again.", Duration::from_secs(8))
            });
            assert!(!frame.contains("c confirm closure"), "{frame}");
            popup.press(b"c");
            assert_eq!(read().await.unwrap().seated_roles, 3);
        } else {
            let frame = tokio::task::block_in_place(|| {
                popup.frame_for(
                    "Correction notice handoff unconfirmed",
                    Duration::from_secs(8),
                )
            });
            assert!(
                frame.contains("The Team did not close.") && frame.contains("verify"),
                "{frame}"
            );
        }
        let status = read().await.unwrap();
        assert!(!status.ended);
        assert_eq!(status.open_assignments, u64::from(case == Disband::NewTask));
        return;
    } else {
        let finished = tokio::task::block_in_place(|| {
            popup.as_mut().unwrap().frame_for(
                if missing {
                    "チームを解散しました"
                } else {
                    "Team closed"
                },
                Duration::from_secs(8),
            )
        });
        if missing {
            assert!(started.elapsed() >= Duration::from_secs(5));
            assert!(
                finished.contains("窓へ渡ったことを確認できなかった席")
                    && finished.contains("verify"),
                "{finished}"
            );
        } else {
            assert!(
                !finished.contains("Notice handoff unconfirmed"),
                "{finished}"
            );
        }
    }
    assert!(read().await.unwrap().ended);
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let history = storage
        .read_run_events(&azami_formation::RunId(team.clone()))
        .await
        .unwrap();
    assert_eq!(
        history
            .iter()
            .filter(|event| event.entry.event.transition == azami_formation::RunTransition::End)
            .count(),
        1
    );
}

pub(super) async fn exercise_pending_language(
    fixture: &ServerFixture,
    socket: &Path,
    operator: &Client,
    worker: &ConnectedWorker,
) {
    use azami_formation::{Run, RunId, RunTransition};
    use azami_plugin::{TargetId, WorkerHost as _};

    let target = TargetId("verify-pane".into());
    let host = azami_plugin_herdr::HerdrWorkerProvider::default()
        .host(Some(socket))
        .unwrap();
    let window = host.window_id_at(&target).await.unwrap().unwrap();
    let observed = |session: Option<&str>| {
        WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
            panes: vec![
                ObservedPane {
                    pane_id: "lead-pane".into(),
                    label: Some("lead desk".into()),
                    session: ObservedSession {
                        session_id: r#"["fixture","codex","lead-session"]"#.into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                },
                ObservedPane {
                    pane_id: target.0.clone(),
                    label: Some("verify desk".into()),
                    window_id: Some(window.clone()),
                    session: session
                        .map(|id| ObservedSession {
                            session_id: id.into(),
                            ..Default::default()
                        })
                        .into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }))
    };
    let mut deliveries = worker.subscribe_deliveries().await.unwrap();
    worker.report_observations(2, observed(None)).await.unwrap();
    let mut popup = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| popup.settled_frame("verify desk"));
    popup.press(b"ndemo\re\x1b[BE\r");
    let reviewed = tokio::task::block_in_place(|| popup.frame("Review initial seating"));
    assert!(reviewed.contains("verify  →  verify desk"), "{reviewed}");
    popup.press(b"c");
    tokio::task::block_in_place(|| popup.frame("Team created"));
    let notice = tokio::time::timeout(Duration::from_secs(4), deliveries.receive())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        notice.action.as_known(),
        Some(azami_client::DeliveryAction::SeatingNotice)
    );
    assert_eq!(notice.pane_id, "verify-pane");
    assert_eq!(notice.window_id.as_deref(), Some(window.as_str()));
    assert!(notice.message.as_option().is_none());
    assert_eq!(
        notice.seating_notice.body.as_deref(),
        Some(
            "azami: チーム「demo」に入りました。あなたは verify です。司令塔は lead です。仕事は司令塔から届きます。返事は要りません。届くまで待ってください。"
        )
    );

    let run_id = RunId(notice.run_id);
    let status = operator
        .read_run_status(ReadRunStatusRequest {
            run_id: run_id.0.clone(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(status.communication_tag.as_deref(), Some("ja"));
    assert_eq!(status.seated_roles, 2);
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let check_notices = async || {
        let events = storage
            .read_run_events(&run_id)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(
                    event.transition,
                    RunTransition::RecordOperatorMessage { .. }
                ))
                .count(),
            1,
            "only the coordinator receives a stored Message"
        );
        Run::replay(&events).unwrap()
    };
    assert!(
        check_notices()
            .await
            .seat_binding(&azami_formation::MemberId("member-2".into()))
            .unwrap()
            .awaiting_session()
    );
    worker
        .report_observations(3, observed(Some(r#"["fixture","codex","first-turn"]"#)))
        .await
        .unwrap();
    assert!(
        !check_notices()
            .await
            .seat_binding(&azami_formation::MemberId("member-2".into()))
            .unwrap()
            .awaiting_session()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), deliveries.receive())
            .await
            .is_err()
    );
}

pub(super) async fn exercise_legacy_language(
    fixture: &ServerFixture,
    socket: &Path,
    worker: &ConnectedWorker,
) {
    use azami_client::{SeatAdd, SeatTarget, StartRunRequest};
    let origin_path = fixture.directory.0.join("xdg/azami/worker-origin");
    let cli = fixture.worker_client(&origin_path);
    let formation = std::fs::read_to_string(fixture.directory.0.join("formation.toml")).unwrap();
    let source = azami_cli::enrolled_create_source(
        ("lead-pane", r#"["fixture","codex","lead-session"]"#),
        &("demo", &formation, [("lead", "member-1", "lead desk")]),
    )
    .unwrap();
    let view = azami_cli::read_enrolled_panes(&cli, &source).await.unwrap();
    let lead = view
        .panes
        .iter()
        .find(|entry| {
            entry
                .pane
                .as_option()
                .is_some_and(|pane| pane.pane_id == "lead-pane")
        })
        .unwrap();
    let team = cli
        .start_run(StartRunRequest {
            command_id: "legacy-language-fixture".into(),
            team_name: "demo".into(),
            formation_toml: formation,
            worker_create: source.into(),
            initial_seats: vec![SeatAdd {
                role_id: "lead".into(),
                member_id: "member-1".into(),
                target: SeatTarget {
                    node_id: lead.node_id.clone(),
                    pane_id: "lead-pane".into(),
                    session_id: r#"["fixture","codex","lead-session"]"#.into(),
                    binding_revision: lead.binding_revision.clone().unwrap(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        })
        .await
        .unwrap();
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let history = storage
        .read_run_events(&azami_formation::RunId(team.run_id.clone()))
        .await
        .unwrap();
    let events: Vec<_> = history.into_iter().map(|row| row.entry.event).collect();
    assert!(
        azami_formation::Run::replay(&events)
            .unwrap()
            .communication_tag()
            .is_none()
    );

    let mut deliveries = worker.subscribe_deliveries().await.unwrap();
    let mut picker = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| picker.ready_pane("verify desk"));
    picker.press(b"\x1b[B \r");
    let preview = tokio::task::block_in_place(|| picker.frame("Review seats to add"));
    assert!(preview.contains("verify  →  verify desk"), "{preview}");
    picker.press(b"c");
    tokio::task::block_in_place(|| picker.frame("Seats added."));
    let mut notices = collect_notices(&mut deliveries, &["lead-pane", "verify-pane"]).await;
    let welcome = notices.remove("verify-pane").unwrap();
    assert_welcome(fixture, socket, &welcome, "verify", false).await;
    let lead = notices.remove("lead-pane").unwrap();
    let mut command = fixture.directory.azami();
    command
        .env("HERDR_PANE_ID", "lead-pane")
        .env("XDG_RUNTIME_DIR", socket.parent().unwrap())
        .args([
            "--lang",
            "en",
            "message",
            "read",
            &lead.message.message_id,
            "--team",
            &team.run_id,
        ]);
    let output = tokio::process::Command::from(command)
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Seats added to Team \"demo\".")
    );
}
