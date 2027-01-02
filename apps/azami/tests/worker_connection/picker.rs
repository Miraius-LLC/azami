use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::unix::ffi::OsStrExt,
    path::Path,
    process::Child,
    time::{Duration, Instant},
};

use azami_client::{
    ConnectedWorker, DeliverySubscription, ObservationSnapshot, ObservedPane, ObservedSession,
    ReadRunStatusRequest, WorkerObservationReport,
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
    ExchangeLost,
    MixedExchangeLost,
    ClosureLost,
    RemovalLost,
    StaleRemoval { split_additions: bool },
    InitialSeatFocus,
    CustomRole,
    NameOnly(&'static str),
    ShortReview,
    ReadGuards,
    LegacyLanguage(Option<&'static str>),
    PendingConversation,
    OpenedWindow,
    Disband(Disband),
}

/// The Worker address of a window before Herdr can identify its agent's conversation.
pub(super) const OPENED_ADDRESS: &str = "tty::opened";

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

/// Limit a hang. A correct Picker reports each awaited change well before this.
const FIXTURE_WAIT: Duration = Duration::from_secs(60);

struct Popup {
    child: Child,
    terminal: File,
    _receipt: Option<crate::receipt_socket::FixtureTargets>,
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
        azami_config::prepare_worker_adapter(
            &fixture.directory.0.join("xdg/azami/config.toml"),
            "herdr",
            true,
            None,
        )
        .unwrap()()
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
                crate::receipt_socket::serve_fixture_targets(listener, socket)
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
        self.wait_for_frame(expected, |frame| frame.contains(expected))
    }

    fn settled_frame(&mut self, expected: &str) -> String {
        self.wait_for_frame(expected, |frame| {
            frame.contains(expected) && (frame.contains("Connected") || frame.contains("接続済み"))
        })
    }

    fn ready_pane(&mut self, name: &str) -> String {
        self.ready_panes(&[name])
    }

    fn ready_panes(&mut self, names: &[&str]) -> String {
        self.wait_for_frame(&names.join(", "), |frame| {
            (frame.contains("Connected") || frame.contains("接続済み"))
                && names.iter().all(|name| {
                    frame.lines().any(|row| {
                        row.contains(name) && (row.contains("Unselected") || row.contains("未選択"))
                    })
                })
        })
    }

    async fn exit_status(&mut self) -> std::process::ExitStatus {
        tokio::time::timeout(FIXTURE_WAIT, async {
            loop {
                if let Some(status) = self.child.try_wait().unwrap() {
                    return status;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the Picker exits")
    }

    fn wait_for_frame(&mut self, expected: &str, condition: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + FIXTURE_WAIT;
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
                    "↵ apply (empty uses the lead-only definition)",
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
async fn picker_confirms_coordinator_exchange_after_losing_its_reply() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-exchange-lost"),
        Some(Scenario::ExchangeLost),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_reports_only_observed_rows_when_a_mixed_exchange_loses_its_reply() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-mixed-exchange-lost"),
        Some(Scenario::MixedExchangeLost),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_checks_the_original_closure_after_losing_its_reply() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-closure-lost"),
        Some(Scenario::ClosureLost),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_checks_the_original_removal_after_losing_its_reply() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-removal-lost"),
        Some(Scenario::RemovalLost),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_preserves_unaffected_marks_when_a_reviewed_removal_changes() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-stale-removal"),
        Some(Scenario::StaleRemoval {
            split_additions: false,
        }),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_keeps_committed_additions_visible_if_a_later_removal_is_refused() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-partial-adjustment"),
        Some(Scenario::StaleRemoval {
            split_additions: true,
        }),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_selects_a_nonfirst_role_from_a_formation_file() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-custom-role"),
        Some(Scenario::CustomRole),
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

async fn active_teams(fixture: &ServerFixture) -> Vec<azami_formation::Run> {
    azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap()
        .read_team_directory_snapshot()
        .await
        .unwrap()
}

fn focus_next(popup: &mut Popup, name: &str) {
    popup.press(b"\x1b[B");
    tokio::task::block_in_place(|| {
        popup.wait_for_frame(name, |frame| {
            frame
                .lines()
                .any(|line| line.contains("❯") && line.contains(name))
        })
    });
}

fn wait_for_selectable_window(popup: &mut Popup) {
    tokio::task::block_in_place(|| popup.ready_pane("verify desk"));
}

fn create_two_seated(fixture: &ServerFixture, socket: &Path) {
    let mut popup = Popup::open(fixture, socket, "en");
    wait_for_selectable_window(&mut popup);
    popup.press(b"nexchange\r");
    focus_next(&mut popup, "verify desk");
    popup.press(b" \t\r");
    tokio::task::block_in_place(|| popup.frame("Review initial seating"));
    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame("Team created"));
}

fn open_two_seated(fixture: &ServerFixture, socket: &Path) -> Popup {
    create_two_seated(fixture, socket);
    let mut popup = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| popup.ready_pane("docs desk"));
    focus_next(&mut popup, "verify desk");
    popup
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_keeps_window_focus_when_seats_arrive_before_verified_windows() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-initial-seat-focus"),
        Some(Scenario::InitialSeatFocus),
    )
    .await;
}

pub(super) fn exercise_initial_seat_focus(fixture: &ServerFixture, socket: &Path) {
    use rustix::fs::{CWD, Mode, mkfifoat};

    create_two_seated(fixture, socket);
    let stub = fixture.directory.0.join("git-gate");
    std::fs::create_dir(&stub).unwrap();
    let gate = stub.join("git.gate");
    mkfifoat(CWD, &gate, Mode::RUSR | Mode::WUSR).unwrap();
    let mut release = OpenOptions::new()
        .read(true)
        .write(true)
        .open(gate)
        .unwrap();
    crate::executable_fixture::write_executable(
        stub.join("git"),
        "#!/bin/sh\nIFS= read -r ready < \"$0.gate\" || exit 1\nPATH=${PATH#*:}\nexport PATH\nexec git \"$@\"\n",
        0o700,
    );
    let path = std::env::join_paths(
        std::iter::once(stub).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut popup = Popup::open_with_host(fixture, socket, socket, "en", path);
    let focused = |frame: &str, name: &str| {
        frame
            .lines()
            .any(|row| row.contains('❯') && row.contains(name))
    };
    tokio::task::block_in_place(|| {
        let initial = popup.wait_for_frame("seats before verified windows", |frame| {
            frame.contains("Team exchange")
                    && frame.contains("★ Coordinator")
                    && frame.contains("Reading windows")
                    // A duplicated preview and seat list can precede the local Node read.
                    && (!frame.contains("Seats in other places") || !frame.contains("lead desk"))
        });
        popup.press(b"\x1b[B");
        let early = popup.wait_for_frame("a moved focus", |frame| {
            frame.contains("Reading windows")
                && (focused(frame, "verify desk") || focused(frame, "test desk"))
        });
        popup.press(b" ");
        popup.frame("Wait for the window list, then press Space again.");
        release.write_all(b"ready\n").unwrap();
        let settled = popup.ready_pane("docs desk");
        assert!(settled.contains("7 windows"), "{settled}");
        assert!(
            settled.lines().any(|row| {
                row.contains("verify desk")
                    && row.contains("Member")
                    && !row.contains("→ Unselected")
            }),
            "early Space changed the Member role: {settled}"
        );
        println!("Early Space was refused while the window list was held.");
        assert!(
            focused(&initial, "lead desk") && focused(&early, "verify desk"),
            "focus before Down:\n{initial}\nfocus after Down:\n{early}"
        );
        assert!(
            focused(&settled, "verify desk"),
            "focus after reading:\n{settled}"
        );
    });
}

pub(super) async fn exercise_stale_removal(
    fixture: &ServerFixture,
    socket: &Path,
    split_additions: bool,
    change_window: impl AsyncFnOnce(),
) {
    let mut popup = open_two_seated(fixture, socket);
    popup.press(b" ");
    tokio::task::block_in_place(|| popup.frame("→ Unselected"));
    focus_next(&mut popup, "docs desk");
    popup.press(b" ");
    if split_additions {
        focus_next(&mut popup, "test desk");
        popup.press(b" ");
    }
    popup.press(b"\t\r");
    tokio::task::block_in_place(|| popup.frame("Review seat changes"));
    change_window().await;
    popup.press(b"\r");
    let result =
        tokio::task::block_in_place(|| popup.frame("None of the remaining changes were applied."));
    if split_additions {
        assert!(
            result.contains("[Applied] docs desk") && result.contains("[Applied] test desk"),
            "{result}"
        );
        assert!(result.contains("[Pending] verify desk"), "{result}");
    }
    let [run]: [_; 1] = active_teams(fixture).await.try_into().unwrap();
    let occupied = run
        .effective_roles()
        .filter_map(|role| {
            let member = run.occupant(&role.id)?;
            Some(run.seat_binding(member)?.pane_id.as_str())
        })
        .collect::<Vec<_>>();
    if split_additions {
        assert_eq!(
            occupied,
            ["lead-pane", "verify-pane", "docs-pane", "test-pane"]
        );
    } else {
        assert_eq!(occupied, ["lead-pane", "verify-pane"]);
    }
    popup.press(b"r");
    let refreshed = tokio::task::block_in_place(|| popup.frame("Seat changed"));
    assert!(
        refreshed
            .lines()
            .any(|row| row.contains("verify desk") && row.contains("Seat changed")),
        "{refreshed}"
    );
    assert_eq!(
        refreshed
            .lines()
            .any(|row| row.contains("docs desk") && row.contains("→ Member")),
        !split_additions,
        "{refreshed}"
    );
}

pub(super) async fn exercise_custom_role(fixture: &ServerFixture, socket: &Path) {
    let mut popup = Popup::open(fixture, socket, "en");
    wait_for_selectable_window(&mut popup);
    popup.press(b"f");
    tokio::task::block_in_place(|| popup.frame("empty uses the lead-only definition"));
    popup.press(b"\rnselected-role\r");
    focus_next(&mut popup, "verify desk");
    popup.press(b"  \t\r");
    let preview = tokio::task::block_in_place(|| popup.frame("Review initial seating"));
    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame("Team created"));
    let [run]: [_; 1] = active_teams(fixture).await.try_into().unwrap();
    assert!(
        run.occupant(&azami_formation::RoleId("verify".into()))
            .is_none()
    );
    let member = run
        .occupant(&azami_formation::RoleId("observe".into()))
        .unwrap_or_else(|| panic!("observe was not assigned: {preview}"));
    assert_eq!(run.seat_binding(member).unwrap().pane_id, "verify-pane");
    assert!(
        preview.contains("verify desk (observe) → Member"),
        "{preview}"
    );
}

pub(super) async fn exercise_exchange_lost(
    fixture: &ServerFixture,
    socket: &Path,
    proxy: &super::response_loss::Proxy,
) {
    let mut popup = open_two_seated(fixture, socket);
    popup.press(b"  \t\r");
    tokio::task::block_in_place(|| popup.frame("Review seat changes"));

    let discard = hold_committed_reply(proxy, &mut popup).await;
    let [run]: [_; 1] = active_teams(fixture).await.try_into().unwrap();
    let coordinator = run
        .occupant(&run.start_facts().definition.coordinator)
        .unwrap();
    assert_eq!(
        run.seat_binding(coordinator).unwrap().pane_id,
        "verify-pane"
    );
    drop(discard);
    let observed = tokio::task::block_in_place(|| popup.frame("[Applied] lead desk"));
    assert!(observed.contains("[Applied] verify desk"), "{observed}");
    assert!(!observed.contains("Seat changes applied."), "{observed}");
}

pub(super) async fn exercise_mixed_exchange_lost(
    fixture: &ServerFixture,
    socket: &Path,
    proxy: &super::response_loss::Proxy,
) {
    let mut popup = Popup::open(fixture, socket, "en");
    wait_for_selectable_window(&mut popup);
    popup.press(b"nmixed-exchange\r");
    focus_next(&mut popup, "verify desk");
    popup.press(b" ");
    focus_next(&mut popup, "docs desk");
    popup.press(b"  \t\r");
    let preview = tokio::task::block_in_place(|| popup.frame("Review initial seating"));
    assert!(
        preview.contains("docs desk (observe) → Member"),
        "{preview}"
    );
    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame("Team created"));
    drop(popup);

    let mut popup = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| popup.ready_pane("test desk"));
    focus_next(&mut popup, "verify desk");
    popup.press(b"  ");
    focus_next(&mut popup, "docs desk");
    popup.press(b" ");
    focus_next(&mut popup, "test desk");
    popup.press(b" \t\r");
    let preview = tokio::task::block_in_place(|| popup.frame("Review seat changes"));
    assert!(
        preview.contains("docs desk (observe) → Unselected"),
        "{preview}"
    );
    assert!(
        preview.contains("test desk (observe) → Member"),
        "{preview}"
    );

    let lost = proxy.hold_next("POST /azami.v1.WorkerService/ExecuteFormationEntry ".into());
    popup.press(b"\r");
    let deadline = tokio::time::Instant::now() + FIXTURE_WAIT;
    tokio::time::timeout_at(deadline, lost.arrived)
        .await
        .unwrap()
        .unwrap();

    // Another command exchanges only the two Roles while Picker's request is held.
    let mut command = fixture.directory.azami();
    command
        .env_remove("AZAMI_SERVER_URL")
        .env("HERDR_PANE_ID", "lead-pane")
        .env("HERDR_SOCKET_PATH", socket)
        .env("XDG_RUNTIME_DIR", socket.parent().unwrap())
        .args([
            "--json",
            "member",
            "move",
            "member-1",
            "member-2",
            "--team",
            "mixed-exchange",
            "--role",
            "verify",
            "--role",
            "lead",
        ]);
    let competing =
        tokio::time::timeout_at(deadline, tokio::process::Command::from(command).output())
            .await
            .unwrap()
            .unwrap();
    assert!(competing.status.success(), "{competing:?}");
    let [run]: [_; 1] = active_teams(fixture).await.try_into().unwrap();
    for (role, pane) in [("lead", "verify-pane"), ("observe", "docs-pane")] {
        let member = run.occupant(&azami_formation::RoleId(role.into())).unwrap();
        assert_eq!(run.seat_binding(member).unwrap().pane_id, pane);
    }
    // Close the client's connection without forwarding the mixed request.
    drop(lost.forward);
    let result = tokio::task::block_in_place(|| popup.frame("[Applied] lead desk"));
    assert!(result.contains("[Applied] verify desk"), "{result}");
    assert!(result.contains("[Unknown] docs desk"), "{result}");
    assert!(result.contains("[Unknown] test desk"), "{result}");
    assert!(!result.contains("Seat changes applied."), "{result}");
}

pub(super) async fn exercise_closure_lost(
    fixture: &ServerFixture,
    socket: &Path,
    proxy: &super::response_loss::Proxy,
) {
    let mut popup = open_two_seated(fixture, socket);
    popup.press(b"\t\x1b[C\r");
    tokio::task::block_in_place(|| popup.frame("Review Team closure"));
    let discard = hold_committed_reply(proxy, &mut popup).await;
    assert!(active_teams(fixture).await.is_empty());
    drop(discard);
    tokio::task::block_in_place(|| popup.frame("The closure outcome is unknown."));
    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame("Team closed"));
}

pub(super) async fn exercise_removal_lost(
    fixture: &ServerFixture,
    socket: &Path,
    proxy: &super::response_loss::Proxy,
) {
    let mut popup = open_two_seated(fixture, socket);
    popup.press(b" \t\r");
    tokio::task::block_in_place(|| popup.frame("Review seat changes"));
    let discard = hold_committed_reply(proxy, &mut popup).await;
    let [run]: [_; 1] = active_teams(fixture).await.try_into().unwrap();
    assert_eq!(
        run.effective_roles()
            .filter_map(|role| run.occupant(&role.id))
            .count(),
        1
    );
    drop(discard);
    tokio::task::block_in_place(|| popup.frame("Could not confirm the seat changes."));
    let mut unneeded_write =
        proxy.drop_next("POST /azami.v1.WorkerService/ExecuteFormationEntry ".into());
    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame("Seat changes applied."));
    assert!(matches!(
        unneeded_write.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    ));
}

async fn hold_committed_reply(
    proxy: &super::response_loss::Proxy,
    popup: &mut Popup,
) -> tokio::sync::oneshot::Sender<()> {
    let lost = proxy.hold_next("POST /azami.v1.WorkerService/ExecuteFormationEntry ".into());
    popup.press(b"\r");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    tokio::time::timeout_at(deadline, lost.arrived)
        .await
        .unwrap()
        .unwrap();
    lost.forward.send(()).unwrap();
    let response = tokio::time::timeout_at(deadline, lost.responded)
        .await
        .unwrap()
        .unwrap();
    assert!(response.contains(" 200 "), "{response}");
    lost.return_response
}

pub(super) async fn coordinator_status(
    fixture: &ServerFixture,
    team_id: &str,
) -> azami_client::ReadRunStatusResponse {
    use azami_client::formation_entry::{
        Intent, PrepareFormationEntryRequest, execute_formation_entry_response::Result,
    };

    let intent = Intent::TeamShow;
    let prepared = fixture
        .worker_client_for_origin(&fixture.origin)
        .prepare_formation_entry(PrepareFormationEntryRequest {
            version: 1,
            route: i32::from(intent.route() as u8).into(),
            team_id: team_id.into(),
            pane_id: "lead-pane".into(),
            session_id: r#"["fixture","codex","lead-session"]"#.into(),
            payload_digest: intent.payload_digest().to_vec(),
            ..Default::default()
        })
        .await
        .unwrap()
        .unwrap();
    let response = prepared
        .execute(
            ReadRunStatusRequest {
                run_id: team_id.into(),
                ..Default::default()
            }
            .into(),
        )
        .await
        .unwrap();
    let Result::Statuses(statuses) = response else {
        panic!("expected Team status for {team_id}: {response:?}");
    };
    let [status] = statuses.contexts.try_into().unwrap();
    assert_eq!(status.run_id, team_id);
    status
}

pub(super) async fn exercise_name_only(fixture: &ServerFixture, socket: &Path, language: &str) {
    let (ready, optional, review, created) = if language == "ja" {
        (
            "lead desk",
            "定義ファイル（任意）",
            "最初の着席を確認",
            "チームを作成しました",
        )
    } else {
        (
            "lead desk",
            "Definition file (optional)",
            "Review initial seating",
            "Team created",
        )
    };
    let teams = async || active_teams(fixture).await;
    let mut popup = Popup::open(fixture, socket, language);
    let initial = tokio::task::block_in_place(|| popup.settled_frame(ready));
    popup.press(b"ndemo\r\t\r");
    let reviewed = tokio::task::block_in_place(|| popup.frame(review));
    assert!(initial.contains(optional), "{initial}");
    let coordinator = if language == "ja" {
        "司令塔"
    } else {
        "Coordinator"
    };
    assert!(
        reviewed.contains(&format!("lead desk (lead) → {coordinator}")),
        "{reviewed}"
    );
    assert!(!reviewed.contains("verify desk ("), "{reviewed}");
    assert!(teams().await.is_empty());

    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame(created));
    let listed = teams().await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name().map(|name| name.as_str()), Some("demo"));
    let status = coordinator_status(fixture, &listed[0].id().0).await;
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
    observation_sequence: u64,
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
            observation_sequence,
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
    storage.sweep_messages_dispatching(|_| {}).await.unwrap();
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

    let offer = tokio::time::timeout(FIXTURE_WAIT, deliveries.receive())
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
    language: &str,
    worker: &ConnectedWorker,
    proxy: Option<&super::response_loss::Proxy>,
    (change_window, mut change_addition_window, next_observation): (
        impl AsyncFnOnce(),
        impl AsyncFnMut(bool, bool),
        impl FnOnce() -> u64,
    ),
) {
    let ja = language == "ja";
    let mut popup = Popup::open(fixture, socket, language);
    let ready = "lead desk";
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
    let teams = async || active_teams(fixture).await;
    let initial = tokio::task::block_in_place(|| popup.ready_pane("verify desk"));
    assert!(
        initial.contains("formation.toml")
            && initial.contains("lead desk")
            && initial.contains("verify desk"),
        "{initial}"
    );
    assert!(!initial.contains("lead-session"));

    // Name the Team, assign both roles, and review. All inputs fit on the opening screen.
    popup.press(b"ndemo\r");
    focus_next(&mut popup, "verify desk");
    popup.press(b" \t\r");
    let reviewed = tokio::task::block_in_place(|| popup.frame(review));
    let (coordinator, member) = if ja {
        ("司令塔", "メンバー")
    } else {
        ("Coordinator", "Member")
    };
    assert!(
        reviewed.contains(&format!("lead desk (lead) → {coordinator}")),
        "{reviewed}"
    );
    assert!(
        reviewed.contains(&format!("verify desk (verify) → {member}")),
        "{reviewed}"
    );
    assert!(teams().await.is_empty());

    if !ja {
        // Escape returns to the draft without dispatch. A fresh review is required.
        popup.press(b"\x1b");
        tokio::task::block_in_place(|| popup.settled_frame(ready));
        assert!(teams().await.is_empty());
        popup.press(b"\r");
        tokio::task::block_in_place(|| popup.frame(review));
    }
    // The reviewed binding changes before confirmation. The draft stays editable.
    change_window().await;
    popup.press(b"\r");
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
    popup.press(b"\t");
    if !refreshed
        .lines()
        .any(|row| row.contains("❯") && row.contains("verify desk"))
    {
        focus_next(&mut popup, "verify desk");
    }
    popup.press(b" \t\r");
    tokio::task::block_in_place(|| popup.frame(review));
    let lost = proxy
        .filter(|_| ja)
        .map(|proxy| proxy.hold_next("POST /azami.v1.FormationService/StartRun ".into()));
    popup.press(b"\r");
    if let Some(lost) = lost {
        tokio::time::timeout(FIXTURE_WAIT, lost.arrived)
            .await
            .unwrap()
            .unwrap();
        lost.forward.send(()).unwrap();
        let response = tokio::time::timeout(FIXTURE_WAIT, lost.responded)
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
            "知らせを登録しました"
        } else {
            "Notice queued."
        }),
        "{success}"
    );
    let listed = teams().await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name().map(|name| name.as_str()), Some("demo"));
    assert!(success.contains("demo"), "{success}");
    assert!(!success.contains(&listed[0].id().0), "{success}");
    let status = coordinator_status(fixture, &listed[0].id().0).await;
    assert_eq!(status.seated_roles, 2);
    for _ in 0..2 {
        popup.press(b"\r");
        tokio::task::block_in_place(|| popup.frame(created));
    }
    let pane = "lead-pane";
    let mut deliveries = worker.subscribe_deliveries().await.unwrap();
    let mut first = collect_notices(&mut deliveries, &["lead-pane"]).await;
    let offer = first.remove("lead-pane").unwrap();
    assert_eq!(offer.pane_id, pane);
    assert_eq!(offer.run_id, listed[0].id().0);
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
    assert_eq!(contexts[0]["result"]["team_id"], listed[0].id().0);
    assert_eq!(contexts[0]["actor"]["member_id"], "member-1");
    let seat = &contexts[0]["result"]["member_overview"]["members"][0];
    assert_eq!(seat["role_id"], "lead");
    assert_eq!(seat["seat"]["pane_id"], pane);
    let mut seated = Popup::open(fixture, socket, language);
    let expected = if ja { "チーム demo" } else { "Team demo" };
    let frame = tokio::task::block_in_place(|| {
        seated.wait_for_frame(expected, |frame| {
            frame.contains(expected)
                && frame.lines().any(|row| {
                    row.contains("lead desk") && row.contains(&format!("★ {coordinator}"))
                })
        })
    });
    assert!(
        !frame.contains("node_id") && !frame.contains("lead-pane"),
        "{frame}"
    );
    assert!(!frame.contains("★ lead"), "{frame}");
    let posted = from_coordinator(&[
        "message",
        "read",
        &offer.message.message_id,
        "--team",
        &listed[0].id().0,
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
        let member_frame = tokio::task::block_in_place(|| {
            member.wait_for_frame("the Member can use the seat keys", |frame| {
                frame.contains("Team demo")
                    && frame.contains("Connected")
                    && frame.contains("space role")
            })
        });
        assert!(member_frame.contains("verify desk"));
        member.press(b" ");
        tokio::task::block_in_place(|| member.frame("This seat cannot add Members."));
        member.press(b"\t\r");
        let status = coordinator_status(fixture, &listed[0].id().0).await;
        assert_eq!(status.seated_roles, 2);

        tokio::task::block_in_place(|| seated.ready_panes(&["docs desk", "test desk"]));
        focus_next(&mut seated, "verify desk");
        focus_next(&mut seated, "docs desk");
        seated.press(b" ");
        focus_next(&mut seated, "test desk");
        seated.press(b" \t\r");
        let review = tokio::task::block_in_place(|| seated.frame("Review seat changes"));
        assert!(
            review.contains("docs desk (member-2) → Member")
                && review.contains("test desk (member-3) → Member"),
            "{review}"
        );
        assert!(
            review.contains("Confirmation queues a notice for the coordinator."),
            "{review}"
        );
        change_addition_window(true, false).await;
        seated.press(b"\r");
        tokio::task::block_in_place(|| {
            seated.frame("A selected window or the seating plan changed.")
        });
        let after_refusal = coordinator_status(fixture, &listed[0].id().0).await;
        assert_eq!(after_refusal.seated_roles, 2);
        assert_eq!(after_refusal.ledger_sequence, status.ledger_sequence);
        change_addition_window(false, true).await;
        seated.press(b"r");
        tokio::task::block_in_place(|| {
            seated.wait_for_frame("both unchanged marks", |frame| {
                frame.contains("space role")
                    && ["docs desk", "test desk"].into_iter().all(|name| {
                        frame
                            .lines()
                            .any(|row| row.contains(name) && row.contains("→ Member"))
                    })
            })
        });
        seated.press(b"\t\r");
        let reviewed = tokio::task::block_in_place(|| seated.frame("Review seat changes"));
        assert!(
            reviewed.contains("docs desk (member-2) → Member")
                && reviewed.contains("test desk (member-3) → Member"),
            "{reviewed}"
        );
        let lost = proxy
            .expect("the supported English fixture has a response proxy")
            .hold_next("POST /azami.v1.WorkerService/ExecuteFormationEntry ".into());
        seated.press(b"\r");
        tokio::time::timeout(FIXTURE_WAIT, lost.arrived)
            .await
            .unwrap()
            .unwrap();
        lost.forward.send(()).unwrap();
        let response = tokio::time::timeout(FIXTURE_WAIT, lost.responded)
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
        let mut added_seats = collect_notices(&mut deliveries, &["lead-pane"]).await;
        let committed = coordinator_status(fixture, &listed[0].id().0).await;
        assert_eq!(committed.seated_roles, 4);
        change_addition_window(true, false).await;
        let lookup = proxy
            .unwrap()
            .hold_next("POST /azami.v1.WorkerService/PrepareFormationEntry ".into());
        seated.press(b"\r");
        tokio::time::timeout(FIXTURE_WAIT, lookup.arrived)
            .await
            .unwrap()
            .unwrap();
        lookup.forward.send(()).unwrap();
        let read = tokio::time::timeout(FIXTURE_WAIT, lookup.responded)
            .await
            .unwrap()
            .unwrap();
        assert!(read.contains(" 200 "), "{read}");
        lookup.return_response.send(()).unwrap();
        tokio::task::block_in_place(|| seated.frame("Seat changes applied."));
        let reconciled = coordinator_status(fixture, &listed[0].id().0).await;
        assert_eq!(reconciled.seated_roles, committed.seated_roles);
        assert_eq!(reconciled.ledger_sequence, committed.ledger_sequence);
        change_addition_window(false, true).await;
        let delta = added_seats.remove("lead-pane").unwrap();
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
            &listed[0].id().0,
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
        let status = coordinator_status(fixture, &listed[0].id().0).await;
        assert_eq!(status.seated_roles, 4);

        let team = &listed[0].id().0;
        let add_args = [
            "--json",
            "member",
            "add",
            "--team",
            team,
            "--command-id",
            "coordinator-package-add",
            "--new-role",
            "package@operator desk",
        ];
        let added = from_coordinator(&add_args).await.unwrap();
        assert!(added.status.success(), "{added:?}");
        let result: serde_json::Value = serde_json::from_slice(&added.stdout).unwrap();
        assert_eq!(result["result"]["added"][0]["role_id"], "package");
        assert!(from_coordinator(&add_args).await.unwrap().status.success());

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
        assert!(
            tokio::time::timeout(Duration::from_millis(1200), deliveries.receive())
                .await
                .is_err()
        );
        let status = coordinator_status(fixture, team).await;
        assert_eq!(status.seated_roles, 6);
        let sequence = next_observation();
        let publish = |sequence, lifetime: &str| {
            let pane = ObservedPane {
                pane_id: "reused-pane".into(),
                label: Some("reused desk".into()),
                window_id: Some(lifetime.into()),
                window_seatable: true,
                ..Default::default()
            };
            worker.report_observations(
                sequence,
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![
                        ObservedPane {
                            pane_id: "lead-pane".into(),
                            session: ObservedSession {
                                session_id: r#"["fixture","codex","lead-session"]"#.into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        },
                        pane,
                    ],
                    ..Default::default()
                })),
            )
        };
        publish(sequence, "first-window").await.unwrap();
        let args = [
            "--json",
            "member",
            "add",
            "--team",
            team,
            "--command-id",
            "lost-window-add",
            "--new-role",
            "replacement@reused desk",
        ];
        let hold = proxy
            .unwrap()
            .hold_next("POST /azami.v1.WorkerService/ExecuteFormationEntry ".into());
        let (lost, ()) = tokio::join!(from_coordinator(&args), async {
            tokio::time::timeout(FIXTURE_WAIT, hold.arrived)
                .await
                .unwrap()
                .unwrap();
            drop(hold.forward);
        });
        let lost = lost.unwrap();
        let diagnostic: serde_json::Value = serde_json::from_slice(&lost.stderr).unwrap();
        assert_eq!(diagnostic["code"], "client_outcome_unknown", "{diagnostic}");
        publish(sequence + 1, "replacement-window").await.unwrap();
        let advice = diagnostic["next_commands"].as_array().unwrap();
        let follow =
            if diagnostic["retry_same_command"]
                .as_str()
                .is_some_and(|command| command.starts_with("azami member add "))
            {
                from_coordinator(&args).await.unwrap()
            } else {
                assert!(
                    advice.iter().any(|command| command
                        .as_str()
                        .is_some_and(|command| command.starts_with("azami team show ")
                            && command.contains(team))),
                    "{diagnostic}"
                );
                from_coordinator(&["--json", "team", "show", team])
                    .await
                    .unwrap()
            };
        assert!(follow.status.success(), "{follow:?}");
        let after = coordinator_status(fixture, team).await;
        assert_eq!(
            after.seated_roles, status.seated_roles,
            "following {diagnostic} seated the replacement window"
        );
        assert_eq!(
            after.ledger_sequence, status.ledger_sequence,
            "{diagnostic}"
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), deliveries.receive())
                .await
                .is_err()
        );

        verify_notice_capacity(fixture, socket, worker, team, &mut deliveries, sequence + 2).await;
    }
    println!("review {language}: {reviewed}\ncreated {language}: {success}");
}

async fn collect_notices(
    deliveries: &mut DeliverySubscription,
    panes: &[&str],
) -> std::collections::HashMap<String, azami_client::Delivery> {
    let mut notices = std::collections::HashMap::new();
    for _ in panes {
        let notice = tokio::time::timeout(FIXTURE_WAIT, deliveries.receive())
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enrolled_popup_blocks_creation_until_the_complete_review_fits() {
    enrolled_team_create_fixture(
        ServerFixture::new("popup-short-review"),
        Some(Scenario::ShortReview),
    )
    .await;
}

pub(super) async fn exercise_short(fixture: &ServerFixture, socket: &Path) {
    for (language, height, guidance, confirm) in [
        (
            "en",
            13,
            "Make this window larger to review every seat.",
            "↵ create Team",
        ),
        (
            "ja",
            14,
            "すべての席を確認できるよう、窓を広げてください。",
            "↵ チームを作成",
        ),
    ] {
        let mut popup = Popup::open(fixture, socket, language);
        tokio::task::block_in_place(|| popup.settled_frame("lead desk"));
        popup.press(b"ndemo\r\t\r");
        let vacant = tokio::task::block_in_place(|| popup.frame(confirm));
        let (coordinator, member) = if language == "ja" {
            ("司令塔", "メンバー")
        } else {
            ("Coordinator", "Member")
        };
        assert!(
            vacant.contains(&format!("lead desk (lead) → {coordinator}")),
            "{vacant}"
        );
        assert!(!vacant.contains("verify desk ("), "{vacant}");
        popup.press(b"\x1b");
        tokio::task::block_in_place(|| popup.ready_pane("verify desk"));
        popup.press(b"\t");
        focus_next(&mut popup, "verify desk");
        popup.press(b" \t\r");
        let review = tokio::task::block_in_place(|| popup.frame(confirm));
        assert!(
            review.contains(&format!("lead desk (lead) → {coordinator}"))
                && review.contains(&format!("verify desk (verify) → {member}"))
        );

        if language == "en" {
            resize(&popup.terminal, 12, 29);
            popup.press(b"?");
            let narrow = tokio::task::block_in_place(|| popup.frame("Make"));
            assert!(!narrow.contains("→") && !narrow.contains(confirm));
            popup.press(b"\r");
            tokio::task::block_in_place(|| popup.frame("Make"));
            resize(&popup.terminal, 92, 29);
            popup.press(b"?");
            tokio::task::block_in_place(|| popup.frame(confirm));
            assert!(active_teams(fixture).await.is_empty());
        }

        resize(&popup.terminal, 92, height);
        popup.press(b"?");
        let short = tokio::task::block_in_place(|| popup.frame(guidance));
        assert!(
            !short.contains(confirm) && !short.contains(" → "),
            "{short}"
        );
        println!("{language} ({height} rows): {short}");
        // Escape proves the application consumed Enter and stayed in the review.
        popup.press(b"\r\x1b");
        tokio::task::block_in_place(|| {
            popup.frame(if language == "ja" {
                "❯[確定]"
            } else {
                "❯[Confirm]"
            })
        });
        assert!(active_teams(fixture).await.is_empty());

        if language == "ja" {
            resize(&popup.terminal, 92, 29);
            // Remove the second assignment from the review before submitting.
            popup.press(b"\t \t\r");
            let review = tokio::task::block_in_place(|| popup.frame(confirm));
            assert!(review.contains("lead desk (lead) → 司令塔"), "{review}");
            assert!(!review.contains("verify desk ("), "{review}");
            popup.press(b"\r");
            tokio::task::block_in_place(|| popup.frame("チームを作成しました"));
            assert_eq!(active_teams(fixture).await.len(), 1);
            let team = active_teams(fixture).await.pop().unwrap();
            let status = coordinator_status(fixture, &team.id().0).await;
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

/// Put a Git on the path that reports its start through a pipe and then never answers.
fn stalled_git(
    fixture: &ServerFixture,
    attempt: u32,
    path: &std::ffi::OsStr,
) -> (std::ffi::OsString, tokio::net::unix::pipe::Receiver) {
    let stub = fixture.directory.0.join(format!("stalled-git-{attempt}"));
    std::fs::create_dir(&stub).unwrap();
    crate::executable_fixture::write_executable(
        stub.join("git"),
        "#!/bin/sh\necho started 1<> \"$0.started\"\nexec /bin/sleep 15\n",
        0o700,
    );
    let pipe = stub.join("git.started");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success(), "{made}");
    let started = tokio::net::unix::pipe::OpenOptions::new()
        .open_receiver(&pipe)
        .unwrap();
    let path =
        std::env::join_paths(std::iter::once(stub).chain(std::env::split_paths(path))).unwrap();
    (path, started)
}

pub(super) async fn exercise_read_guards(
    fixture: &ServerFixture,
    socket: &Path,
    mut change_local_session: impl AsyncFnMut(bool, bool),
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
    // The Picker closes without a key press.
    let status = wrong.exit_status().await;
    assert!(status.success(), "{status}");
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
    changing.press(b"ndemo\r");
    focus_next(&mut changing, "verify desk");
    changing.press(b" \t\r");
    let review = tokio::task::block_in_place(|| changing.frame("Review initial seating"));
    assert!(
        review.contains("lead desk (lead) → Coordinator"),
        "{review}"
    );
    assert!(!review.contains("verify desk ("), "{review}");
    assert!(active_teams(fixture).await.is_empty());
    change_local_session(false, false).await;
    changing.press(b"\x1b");
    tokio::task::block_in_place(|| changing.settled_frame("Session changed"));
    changing.press(b"r");
    let refreshed = tokio::task::block_in_place(|| changing.ready_pane("verify desk"));
    changing.press(b"\t");
    if !refreshed
        .lines()
        .any(|row| row.contains("❯") && row.contains("verify desk"))
    {
        focus_next(&mut changing, "verify desk");
    }
    changing.press(b" \t\r");
    let review = tokio::task::block_in_place(|| changing.frame("Review initial seating"));
    assert!(review.contains("verify desk (verify) → Member"), "{review}");
    // Change the Herdr conversation while the Server still has the reviewed binding.
    change_local_session(true, false).await;
    changing.press(b"\r");
    tokio::task::block_in_place(|| changing.frame("A selected window changed or is occupied."));
    assert!(active_teams(fixture).await.is_empty());
    drop(changing);

    // The Picker gives up on Git two seconds after it starts reading. An attempt proves the
    // behavior only when it finishes before that limit could pass, so a busy machine repeats it.
    // A Picker that waits for Git can never finish one.
    const GIT_READ_LIMIT: Duration = Duration::from_secs(2);
    let deadline = Instant::now() + FIXTURE_WAIT;
    let mut attempt = 0;
    loop {
        attempt += 1;
        assert!(
            Instant::now() < deadline,
            "no Picker closed while Git was outstanding in {attempt} attempts"
        );
        let (path, git_started) = stalled_git(fixture, attempt, &path);
        let opened = Instant::now();
        let mut slow = Popup::open_with_host(fixture, socket, socket, "en", path);
        let preview = tokio::task::block_in_place(|| slow.frame("lead desk"));
        if preview.contains("Connected") || !preview.contains("Loading") {
            continue;
        }
        if tokio::time::timeout(GIT_READ_LIMIT, git_started.readable())
            .await
            .is_err()
        {
            continue;
        }
        slow.press(b"\x1b[C");
        tokio::task::block_in_place(|| slow.frame("[Teams]"));
        slow.press(b"\x1b");
        let status = slow.exit_status().await;
        assert!(status.success(), "{status}");
        if opened.elapsed() < GIT_READ_LIMIT {
            break;
        }
    }

    let (path, _git_started) = stalled_git(fixture, 0, &path);
    let mut listed = Popup::open_with_host(fixture, socket, socket, "en", path.clone());
    tokio::task::block_in_place(|| listed.frame("lead desk"));
    listed.press(b"\x1b[C");
    // The Teams tab reads its list after the Picker gives up on Git. That read has its own
    // limit, so refresh as the screen asks when a busy machine exceeds it.
    let deadline = Instant::now() + FIXTURE_WAIT;
    loop {
        let frame = tokio::task::block_in_place(|| {
            listed.wait_for_frame("the Team list", |frame| {
                frame.contains("No active Teams in this directory.")
                    || frame.contains("could not be read in time")
            })
        });
        if frame.contains("No active Teams") {
            break;
        }
        assert!(Instant::now() < deadline, "{frame}");
        listed.press(b"r");
    }
    listed.press(b"\x1b");
    let status = listed.exit_status().await;
    assert!(status.success(), "{status}");

    let deadline = Instant::now() + FIXTURE_WAIT;
    // Only one limit for the whole read fits within twice that limit.
    let (mut timeout, shown) = loop {
        assert!(Instant::now() < deadline, "one timeout for the whole list");
        let started = Instant::now();
        let mut popup = Popup::open_with_host(fixture, socket, socket, "en", path.clone());
        let shown =
            tokio::task::block_in_place(|| popup.frame("Could not verify some repositories"));
        if started.elapsed() < 2 * GIT_READ_LIMIT {
            break (popup, shown);
        }
    };
    assert!(!shown.contains("verify desk"), "{shown}");
    timeout.press(b"l");
    let shown = tokio::task::block_in_place(|| timeout.frame("Repo unverified"));
    assert!(shown.contains("verify desk"), "{shown}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_formation_messages_use_the_actor_language_for_an_untagged_team() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-legacy-language"),
        Some(Scenario::LegacyLanguage(None)),
    )
    .await;
    for language in ["ja", "fr-CA"] {
        enrolled_team_create_fixture(
            ServerFixture::new("picker-recorded-language"),
            Some(Scenario::LegacyLanguage(Some(language))),
        )
        .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_reviews_a_window_without_a_conversation_but_excludes_a_shell() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-pending-language"),
        Some(Scenario::PendingConversation),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_seats_a_just_opened_window_that_settles_after_it_was_marked() {
    enrolled_team_create_fixture(
        ServerFixture::new("picker-opened-window"),
        Some(Scenario::OpenedWindow),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_announces_after_disbanding() {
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
async fn picker_sends_no_notice_if_work_arrives_before_disband_commits() {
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
    tokio::task::block_in_place(|| popup.ready_pane("verify desk"));
    popup.press(b"ndemo\r");
    focus_next(&mut popup, "verify desk");
    popup.press(b" \t\r");
    tokio::task::block_in_place(|| popup.frame("Review initial seating"));
    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame("Team created"));
    drop(popup);
    let visible = active_teams(fixture).await;
    let team = &visible[0].id().0;
    let read = || coordinator_status(fixture, team);

    let invoke = |args: &[&str]| {
        let mut command = fixture.directory.azami();
        command
            .env_remove("AZAMI_SERVER_URL")
            .env("HERDR_PANE_ID", "lead-pane")
            .env("HERDR_SOCKET_PATH", socket)
            .env("XDG_RUNTIME_DIR", socket.parent().unwrap())
            .args(args);
        tokio::task::spawn_blocking(move || command.output().unwrap())
    };
    let status = read().await;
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
            popup.settled_frame(if missing {
                "チーム demo"
            } else {
                "Team demo"
            })
        });
        popup.press(b"\t\x1b[C\r");
        if case == Disband::Ready {
            let blocked = tokio::task::block_in_place(|| popup.frame("Verify the release"));
            assert!(
                blocked.contains("Members with unfinished Tasks")
                    && blocked.contains("verify desk"),
                "{blocked}"
            );
            assert!(!blocked.contains("↵ confirm closure"), "{blocked}");
            popup.press(b"\r");
            assert_eq!(read().await.open_assignments, 1);
            assert!(!read().await.ended);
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
                "↵ 解散する"
            } else {
                "↵ confirm closure"
            })
        });
        assert!(confirmation.contains("demo"), "{confirmation}");
    }
    assert!(!read().await.ended);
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
        popup.press(b"\r");
        let frame = tokio::task::block_in_place(|| popup.frame("Review the closure again."));
        assert!(!frame.contains("↵ confirm closure"), "{frame}");
        let status = read().await;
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
                    .starts_with("azami: チーム「demo」は解散しました。")),
                "a stale confirmation registered a closure notice"
            );
        }
        return;
    }
    if matches!(case, Disband::NewTask | Disband::SeatChange) {
        let popup = popup.as_mut().unwrap();
        let expected = if case == Disband::NewTask {
            let created = create().await.unwrap();
            assert!(created.status.success(), "{created:?}");
            "This Team has open Tasks."
        } else {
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
            "Review the closure again."
        };
        popup.press(b"\r");
        let frame = tokio::task::block_in_place(|| popup.frame(expected));
        assert!(!frame.contains("↵ confirm closure"), "{frame}");
        if case == Disband::NewTask {
            assert!(frame.contains("r refresh"), "{frame}");
        }
        let status = read().await;
        assert!(!status.ended);
        assert_eq!(status.open_assignments, u64::from(case == Disband::NewTask));
        assert_eq!(
            status.seated_roles,
            if case == Disband::NewTask { 2 } else { 3 }
        );
        while let Ok(Ok(Some(offer))) =
            tokio::time::timeout(Duration::from_millis(100), deliveries.receive()).await
        {
            assert!(!offer.message.as_option().is_some_and(|message| {
                message
                    .body
                    .contains("azami: チーム「demo」は解散しました。")
            }));
        }
        return;
    }
    let cli = if let Some(popup) = &mut popup {
        popup.press(b"\r");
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
        let offer = tokio::time::timeout(FIXTURE_WAIT, deliveries.receive())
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
            .starts_with("azami: チーム「demo」は解散しました。");
        if is_closure {
            assert!(read().await.ended, "notice must follow closure");
            assert!(
                announced.insert(offer.pane_id.clone()),
                "a second notice for the same window"
            );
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
    } else {
        let finished = tokio::task::block_in_place(|| {
            popup.as_mut().unwrap().frame(if missing {
                "チームを解散しました"
            } else {
                "Team closed"
            })
        });
        assert!(finished.contains("verify"), "{finished}");
    }
    assert!(read().await.ended);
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

pub(super) async fn exercise_pending_conversation(
    fixture: &ServerFixture,
    socket: &Path,
    worker: &ConnectedWorker,
) {
    use azami_plugin::{TargetId, WorkerHost as _};

    let host = azami_plugin_herdr::HerdrWorkerProvider::default()
        .host(Some(socket))
        .unwrap();
    let mut panes = vec![ObservedPane {
        pane_id: "lead-pane".into(),
        label: Some("lead desk".into()),
        session: ObservedSession {
            session_id: r#"["fixture","codex","lead-session"]"#.into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }];
    // Both windows have no Server conversation. Only the first is a Codex window.
    for (pane, label) in [("verify-pane", "verify desk"), ("docs-pane", "docs desk")] {
        let target = TargetId(pane.into());
        panes.push(ObservedPane {
            pane_id: target.0.clone(),
            label: Some(label.into()),
            window_id: Some(host.window_id_at(&target).await.unwrap().unwrap()),
            window_seatable: pane == "verify-pane",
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
    tokio::task::block_in_place(|| popup.ready_pane("verify desk"));
    popup.press(b"\x1b[B");
    let frame = tokio::task::block_in_place(|| popup.frame("space role"));
    assert!(frame.contains("verify desk"), "{frame}");
    popup.press(b"\x1b[B");
    let shell = tokio::task::block_in_place(|| {
        popup.frame("If the agent is already running, press R to refresh.")
    });
    assert!(shell.contains("docs desk"), "{shell}");
    popup.press(b" ");
    tokio::task::block_in_place(|| {
        popup.frame("If the agent is already running, press R to refresh.")
    });
    popup.press(b"\x1b[A");
    tokio::task::block_in_place(|| popup.frame("space role"));
    popup.press(b"ndemo\r \t\r");
    let reviewed = tokio::task::block_in_place(|| popup.frame("Review initial seating"));
    assert!(
        reviewed.contains("lead desk (lead) → Coordinator"),
        "{reviewed}"
    );
    assert!(
        reviewed.contains("verify desk (verify) → Member"),
        "{reviewed}"
    );
    assert!(!reviewed.contains("docs desk ("), "{reviewed}");
    assert!(active_teams(fixture).await.is_empty());
    assert!(
        tokio::time::timeout(Duration::from_millis(100), deliveries.receive())
            .await
            .is_err()
    );
}

pub(super) async fn exercise_opened_window(
    fixture: &ServerFixture,
    socket: &Path,
    worker: &ConnectedWorker,
    settle: impl FnOnce(),
) {
    const CONVERSATION: &str = r#"["fixture","codex","replacement-session"]"#;
    let observed = |conversation: Option<&str>| {
        let session = |id: &str| {
            ObservedSession {
                session_id: id.into(),
                ..Default::default()
            }
            .into()
        };
        WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
            panes: vec![
                ObservedPane {
                    pane_id: "lead-pane".into(),
                    label: Some("lead desk".into()),
                    session: session(r#"["fixture","codex","lead-session"]"#),
                    ..Default::default()
                },
                ObservedPane {
                    alternate_target_id: Some("verify-pane".into()),
                    pane_id: OPENED_ADDRESS.into(),
                    window_id: Some(OPENED_ADDRESS.into()),
                    window_seatable: conversation.is_none(),
                    session: conversation.map(session).unwrap_or_default(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }))
    };
    worker.report_observations(2, observed(None)).await.unwrap();
    let mut popup = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| popup.ready_pane("verify desk"));
    popup.press(b"ndemo\r\t\r");
    tokio::task::block_in_place(|| popup.frame("Review initial seating"));
    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame("Team created"));
    drop(popup);

    let mut popup = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| popup.ready_pane("verify desk"));
    focus_next(&mut popup, "verify desk");
    popup.press(b" ");
    let marked = |frame: &str, name: &str| {
        frame
            .lines()
            .any(|row| row.contains('❯') && row.contains(name) && row.contains("→ Member"))
    };
    tokio::task::block_in_place(|| {
        popup.wait_for_frame("a marked new window", |frame| marked(frame, "verify desk"))
    });

    // The agent reports its conversation only after the window was marked.
    settle();
    worker
        .report_observations(3, observed(Some(CONVERSATION)))
        .await
        .unwrap();
    popup.press(b"r");
    let settled = tokio::task::block_in_place(|| popup.settled_frame("settled desk"));
    assert!(marked(&settled, "settled desk"), "{settled}");
    assert!(!settled.contains("Seat changed"), "{settled}");

    popup.press(b"\t\r");
    tokio::task::block_in_place(|| popup.frame("Review"));
    popup.press(b"\r");
    tokio::task::block_in_place(|| popup.frame("Seat changes applied."));
    let [run]: [_; 1] = active_teams(fixture).await.try_into().unwrap();
    let seats = run
        .effective_roles()
        .filter_map(|role| run.seat_binding(run.occupant(&role.id)?))
        .map(|seat| (seat.pane_id.as_str(), seat.session_id.as_str()))
        .collect::<Vec<_>>();
    assert!(seats.contains(&(OPENED_ADDRESS, CONVERSATION)), "{seats:?}");
}

pub(super) async fn exercise_legacy_language(
    fixture: &ServerFixture,
    socket: &Path,
    worker: &ConnectedWorker,
    recorded_language: Option<&str>,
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
            formation_notice_language: recorded_language.map(str::to_owned),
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
    assert_eq!(
        azami_formation::Run::replay(&events)
            .unwrap()
            .communication_tag(),
        recorded_language,
    );

    let mut deliveries = worker.subscribe_deliveries().await.unwrap();
    if recorded_language.is_some() {
        collect_notices(&mut deliveries, &["lead-pane"]).await;
    }
    let mut picker = Popup::open(fixture, socket, "en");
    tokio::task::block_in_place(|| picker.ready_pane("verify desk"));
    focus_next(&mut picker, "verify desk");
    picker.press(b" \t\r");
    let preview = tokio::task::block_in_place(|| picker.frame("Review seat changes"));
    assert!(
        preview.contains("verify desk (verify) → Member"),
        "{preview}"
    );
    picker.press(b"\r");
    tokio::task::block_in_place(|| picker.frame("Seat changes applied."));
    let mut notices = collect_notices(&mut deliveries, &["lead-pane"]).await;
    let lead = notices.remove("lead-pane").unwrap();
    assert_eq!(lead.member_id, "member-1");
    assert_eq!(lead.run_id, team.run_id);
    assert_eq!(
        lead.expected_session_id,
        r#"["fixture","codex","lead-session"]"#
    );
    assert_eq!(
        lead.action.as_known(),
        Some(azami_protocol::azami::v1::DeliveryAction::FencedHandOff)
    );
    let invoke = async |args: &[&str]| {
        let output = tokio::process::Command::from(fixture.directory.azami())
            .env("HERDR_PANE_ID", "lead-pane")
            .env("XDG_RUNTIME_DIR", socket.parent().unwrap())
            .args(["--lang", "en", "message"])
            .args(args)
            .args(["--team", &team.run_id])
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    let guidance = if recorded_language == Some("ja") {
        "チーム「demo」に席を追加しました"
    } else {
        "Seats added to Team \"demo\"."
    };
    let body = String::from_utf8(invoke(&["read", &lead.message.message_id]).await).unwrap();
    assert!(body.contains(guidance), "{body}");
    let inbox = invoke(&["read", "--history", "--json"]).await;
    let result: serde_json::Value = serde_json::from_slice(&inbox).unwrap();
    let messages = result["result"]["messages"].as_array().unwrap();
    assert_eq!(
        messages.len(),
        1 + usize::from(recorded_language.is_some()),
        "{result}"
    );
    assert_eq!(messages[0]["message_id"], lead.message.message_id);
}
