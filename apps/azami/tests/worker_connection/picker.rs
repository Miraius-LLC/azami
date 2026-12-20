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

pub(super) enum Scenario {
    Create(&'static str, Guide),
    ShortReview,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Guide {
    Supported,
    Unavailable,
    Downgrade,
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
}

impl Popup {
    fn open(fixture: &ServerFixture, socket: &Path, language: &str) -> Self {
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
        let manifest: toml::Table = toml::from_str(include_str!(
            "../../../../plugins/herdr/popup/herdr-plugin.toml"
        ))
        .unwrap();
        let command = manifest["panes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pane| pane["id"].as_str() == Some("picker"))
            .unwrap()["command"]
            .as_array()
            .unwrap();
        let [executable, args @ ..] = command.as_slice() else {
            panic!("picker command must name an executable");
        };
        assert_eq!(executable.as_str(), Some("azami"));
        let child = fixture
            .directory
            .azami()
            .env_remove("AZAMI_SERVER_URL")
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("HERDR_PANE_ID", "not-the-launching-window")
            .env("HERDR_SOCKET_PATH", socket.with_extension("unused"))
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, socket)
            .env(
                "HERDR_PLUGIN_CONTEXT_JSON",
                serde_json::json!({
                    "focused_pane_id": "lead-pane",
                    "focused_pane_cwd": fixture.directory.0,
                })
                .to_string(),
            )
            .args(["--lang", language])
            .args(args.iter().map(|arg| arg.as_str().unwrap()))
            .stdin(slave.try_clone().unwrap())
            .stdout(slave.try_clone().unwrap())
            .stderr(slave)
            .spawn()
            .unwrap();
        Self {
            child,
            terminal: master.into(),
        }
    }

    fn press(&mut self, keys: &[u8]) {
        self.terminal.write_all(keys).unwrap();
    }

    fn frame(&mut self, expected: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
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
            if poll(&mut fds, Some(&timeout)).unwrap() == 0 {
                continue;
            }
            let count = self.terminal.read(&mut buffer).unwrap_or_else(|error| {
                panic!(
                    "popup ended before {expected}: {error}; {}",
                    String::from_utf8_lossy(&output)
                )
            });
            assert!(count > 0);
            output.extend_from_slice(&buffer[..count]);
            let rendered = String::from_utf8_lossy(&output);
            if let Some(start) = rendered.rfind("\x1b[2J")
                && rendered[start..].contains(expected)
                && rendered[start..].contains("Esc")
            {
                return rendered[start..].into();
            }
        }
    }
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
        Some(Scenario::Create("en", Guide::Supported)),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enrolled_popup_explains_a_stale_seat_and_preserves_the_draft_in_japanese() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-create-ja"),
        Some(Scenario::Create("ja", Guide::Supported)),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enrolled_popup_preserves_the_last_message_slot_on_a_pre_guide_worker() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-pre-guide-worker"),
        Some(Scenario::Create("en", Guide::Unavailable)),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enrolled_popup_preserves_the_last_message_slot_after_worker_downgrade() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-guide-downgrade"),
        Some(Scenario::Create("en", Guide::Downgrade)),
    )
    .await;
}

async fn capacity_stream(
    fixture: &ServerFixture,
    worker: &ConnectedWorker,
    guide: Guide,
    team: &str,
) -> DeliverySubscription {
    use azami_formation::{MemberId, RunId};
    use azami_storage::test_fixtures::{
        fill_fixture_notice_capacity, fixture_pending_notice_counts,
    };

    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let pending_guides = i64::from(guide == Guide::Downgrade);
    assert_eq!(
        fixture_pending_notice_counts(&storage).await.unwrap(),
        (0, pending_guides)
    );

    let replacement = if guide == Guide::Downgrade {
        let replacement = fixture
            .worker_client()
            .with_delivery_offers()
            .connect_input_worker(super::report(), true)
            .await
            .unwrap();
        assert_eq!(replacement.node_id(), worker.node_id());
        assert_ne!(replacement.generation(), worker.generation());
        Some(replacement)
    } else {
        None
    };
    let receiving_worker = replacement.as_ref().unwrap_or(worker);
    let sequence = if replacement.is_some() { 1 } else { 3 };
    // Keep the verify seat bound in the Ledger while its pane is absent from
    // the current observation. Fixture notices stay pending without being offered.
    receiving_worker
        .report_observations(
            sequence,
            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: "lead-pane".into(),
                    session: ObservedSession {
                        session_id: r#"["fixture","fixture-agent","lead-session"]"#.into(),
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
        (255, pending_guides)
    );
    receiving_worker.subscribe_deliveries().await.unwrap()
}

pub(super) async fn exercise(
    fixture: &ServerFixture,
    socket: &Path,
    operator: &Client,
    (language, guide): (&str, Guide),
    worker: &ConnectedWorker,
    proxy: Option<&super::response_loss::Proxy>,
    change_window: impl AsyncFnOnce(),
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
    let initial = tokio::task::block_in_place(|| popup.frame(ready));
    assert!(
        initial.contains("formation.toml")
            && initial.contains("lead desk")
            && initial.contains("verify desk"),
        "{initial}"
    );
    assert!(!initial.contains("lead-session"));
    if !ja && guide == Guide::Supported {
        assert!(initial.contains("lead desk�]52;unsafe"), "{initial}");
        assert!(!initial.contains("\x1b]52;"), "{initial}");
    }

    // Name the Team, assign both roles, and review. All inputs fit on the opening screen.
    popup.press(b"ndemo\r\x1b[C\x1b[B\x1b[D\r");
    let reviewed = tokio::task::block_in_place(|| popup.frame(review));
    assert!(reviewed.contains("lead  →  lead desk"), "{reviewed}");
    assert!(reviewed.contains("verify  →  verify desk"), "{reviewed}");
    if !ja && guide == Guide::Supported {
        assert!(
            reviewed.contains("lead  →  lead desk�]52;unsafe"),
            "{reviewed}"
        );
        assert!(
            !reviewed.contains("\x1b]52;") && !reviewed.contains("lead-session"),
            "{reviewed}"
        );
    }

    assert!(teams().await.is_empty());

    if !ja {
        // Escape returns to the draft without dispatch. A fresh review is required.
        popup.press(b"\x1b");
        tokio::task::block_in_place(|| popup.frame(ready));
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
    popup.press(b"\x1b[D\r");
    tokio::task::block_in_place(|| popup.frame(review));
    let lost =
        proxy.map(|proxy| proxy.hold_next("POST /azami.v1.FormationService/StartRun ".into()));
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
        success.contains("azami skills show coordinator"),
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
    let mut deliveries = if guide == Guide::Supported {
        worker.subscribe_deliveries().await.unwrap()
    } else {
        capacity_stream(fixture, worker, guide, &listed[0].team_id).await
    };
    if guide == Guide::Supported {
        let offer = tokio::time::timeout(Duration::from_secs(4), deliveries.receive())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(offer.pane_id, pane);
        assert_eq!(offer.run_id, listed[0].team_id);
        assert_eq!(offer.member_id, "member-1");
        assert_eq!(
            offer.expected_session_id,
            r#"["fixture","fixture-agent","lead-session"]"#
        );
        assert_eq!(
            offer.message.coordinator_guide_team_name.as_deref(),
            Some("")
        );
    } else {
        let _saved = crate::fixture_operator::FixtureOperator::save(
            &fixture.directory.0,
            &fixture.origin,
            super::OPERATOR,
        );
        let mut command = fixture.directory.azami();
        command.env("AZAMI_SERVER_URL", &fixture.origin).args([
            "message",
            "write",
            "--all",
            "--operator",
        ]);
        let output = tokio::process::Command::from(command)
            .stdin(File::open(fixture.directory.0.join("formation.toml")).unwrap())
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let offer = tokio::time::timeout(Duration::from_secs(4), deliveries.receive())
            .await
            .expect("ordinary Message reaches the pre-guide Worker")
            .unwrap()
            .unwrap();
        assert_eq!(
            offer.purpose.as_known(),
            Some(azami_client::DeliveryPurpose::TeamMessage)
        );
        assert_eq!(offer.run_id, listed[0].team_id);
        assert_eq!(offer.pane_id, pane);
        assert!(offer.message.message_id.starts_with("message:"));
        assert!(offer.message.coordinator_guide_team_name.is_none());
    }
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
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, socket)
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
    let guide = from_coordinator(&["skills", "show", "coordinator"])
        .await
        .unwrap();
    assert!(guide.status.success(), "{guide:?}");
    assert!(
        String::from_utf8(guide.stdout)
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
    println!("review {language}: {reviewed}\ncreated {language}: {success}");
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
            "C create Team",
        ),
        (
            "ja",
            15,
            "すべての席を確認できるよう、窓を広げてください。",
            "この窓",
            "C チームを作成",
        ),
    ] {
        let mut popup = Popup::open(fixture, socket, language);
        let draft = tokio::task::block_in_place(|| popup.frame(ready));
        assert!(draft.contains(if language == "ja" {
            "←→ 役割を割り当て"
        } else {
            "←→ assign role"
        }));
        popup.press(b"ndemo\r\x1b[C\r");
        let vacant = tokio::task::block_in_place(|| popup.frame(confirm));
        assert!(vacant.contains(if language == "ja" {
            "verify — 空席"
        } else {
            "verify — Unseated"
        }));
        popup.press(b"\x1b");
        tokio::task::block_in_place(|| popup.frame(ready));
        popup.press(b"\x1b[B\x1b[D\r");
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
        assert!(!short.contains(confirm) && !short.contains("→"), "{short}");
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
            popup.press(b"\x1b[C\r");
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
