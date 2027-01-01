//! Own the hidden terminal used by a provider startup notice.

use std::{
    fs::File,
    io,
    net::SocketAddrV4,
    os::unix::process::CommandExt as _,
    path::Path,
    process::{ExitCode, Stdio},
    time::{Duration, Instant},
};

use azami_client::{Delivery, DeliveryPurpose};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{Mode, OFlags, open},
    io::{FdFlags, fcntl_setfd},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{Winsize, tcsetwinsize},
};
use tokio::{process::Command, sync::oneshot, task::JoinHandle};

const EXECUTABLE: &str = "AZAMI_INTERNAL_STARTUP_NOTICE_EXECUTABLE";
pub(crate) const SENDER: &str = "AZAMI_INTERNAL_STARTUP_NOTICE_SENDER";

const SENDER_LIFETIME: Duration = Duration::from_secs(15);

/// The process that carries one notice to the provider.
pub(crate) struct NoticeSender {
    stop: oneshot::Sender<()>,
    ended: JoinHandle<()>,
}

impl NoticeSender {
    /// Stop the sender and wait until it can no longer submit its notice.
    pub(crate) async fn close(self) {
        let _ = self.stop.send(());
        let _ = self.ended.await;
    }
}

pub(super) struct NoticeText {
    pub notice: String,
    pub guidance: String,
    pub identity: Option<String>,
}

pub(super) fn notice_text(offer: &Delivery, reference: &str) -> Option<NoticeText> {
    if reference.len() != 8 || !reference.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let (kind, id, args) = match offer.purpose.as_known()? {
        DeliveryPurpose::Work => (
            "Task",
            offer.assignment_id.as_str(),
            serde_json::json!(["task", "list", "--json"]),
        ),
        DeliveryPurpose::TeamMessage if offer.delivery_id.starts_with("delivery:report:") => (
            "Report",
            offer.assignment_id.as_str(),
            serde_json::json!(["task", "read", "--", &offer.assignment_id]),
        ),
        DeliveryPurpose::TeamMessage => {
            let id = offer.message.as_option()?.message_id.as_str();
            (
                "Message",
                id,
                serde_json::json!(["message", "read", "--", id]),
            )
        }
        _ => return None,
    };
    let notice =
        if kind == "Message" && azami_formation::ShortReference::from_message_id(id).is_some() {
            format!("Azami Message {id}.")
        } else {
            // Explicit Task command IDs can include spaces and punctuation.
            // Only the registered Delivery reference belongs in the startup input.
            format!("Azami {kind} (delivery {reference}).")
        };
    let lookup = if kind == "Message" && id == offer.delivery_id {
        let args = if id.starts_with("start-unconfirmed:delivery:message:") {
            serde_json::json!(["message", "list", "--undelivered"])
        } else {
            serde_json::json!(["task", "list", "--json"])
        };
        serde_json::json!({"kind":"Status","id":id,"args":args})
    } else {
        serde_json::json!({"kind":kind,"id":id,"args":args})
    };
    Some(NoticeText {
        notice,
        guidance: format!(
            "Azami reference only. Invoke azami with the exact argument array below.\n{lookup}"
        ),
        identity: (kind != "Message").then(|| {
            format!(
                "Azami delivery identity: {}",
                serde_json::json!({"kind":kind,"id":id})
            )
        }),
    })
}

/// Attach the private child to its own PTY before replacing it with the provider.
pub fn startup_notice_child() -> Option<ExitCode> {
    let executable = std::env::var_os(EXECUTABLE)?;
    let session =
        rustix::process::setsid().and_then(|_| rustix::process::ioctl_tiocsctty(io::stdin()));
    if session.is_ok() {
        let _ = std::process::Command::new(executable)
            .args(std::env::args_os().skip(1))
            .env_remove(EXECUTABLE)
            .env(SENDER, "1")
            .exec();
    }
    Some(ExitCode::FAILURE)
}

/// Check the shared daemon that the provider currently discovers.
pub(super) async fn verify_server(
    executable: &Path,
    directory: &Path,
    expected: (u32, SocketAddrV4),
) -> bool {
    query_server(executable, directory)
        .await
        .is_some_and(|server| server.endpoint == expected)
}

/// Whether the expected shared daemon reports that it runs no turn at all.
pub(crate) async fn server_has_no_turns(
    executable: &Path,
    directory: &Path,
    expected: (u32, SocketAddrV4),
) -> bool {
    query_server(executable, directory)
        .await
        .is_some_and(|server| server.endpoint == expected && server.active_turns == Some(0))
}

#[derive(Debug, PartialEq, Eq)]
struct ServerStatus {
    endpoint: (u32, SocketAddrV4),
    active_turns: Option<u32>,
}

async fn query_server(executable: &Path, directory: &Path) -> Option<ServerStatus> {
    let output = Command::new(executable)
        .args(["server", "status"])
        .current_dir(directory)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    output.status.success().then_some(())?;
    server_status(std::str::from_utf8(&output.stdout).ok()?)
}

fn server_status(stdout: &str) -> Option<ServerStatus> {
    let field = |name| {
        let mut values = stdout.lines().filter_map(|line| line.strip_prefix(name));
        let value = values.next()?;
        values.next().is_none().then_some(value.trim())
    };
    (field("Status:")? == "running").then_some(())?;
    let pid = field("PID:")?.parse().ok()?;
    let address = field("Address:")?.strip_prefix("http://")?.parse().ok()?;
    Some(ServerStatus {
        endpoint: (pid, address),
        active_turns: field("Active turns:").and_then(|turns| turns.parse().ok()),
    })
}

pub(super) fn launch(
    executable: &Path,
    directory: &Path,
    session: &str,
    notice: &str,
) -> io::Result<NoticeSender> {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    fcntl_setfd(&master, FdFlags::CLOEXEC)?;
    rustix::fs::fcntl_setfl(&master, OFlags::NONBLOCK)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let path = ptsname(&master, Vec::new())?;
    let slave = File::from(open(
        path.as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    tcsetwinsize(
        &slave,
        Winsize {
            ws_row: 24,
            ws_col: 100,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )?;
    let mut child = Command::new(std::env::current_exe()?)
        .env(EXECUTABLE, executable)
        .env("TERM", "xterm-256color")
        .current_dir(directory)
        .args(["--server", "--resume", session, "-i", notice])
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave))
        .kill_on_drop(true)
        .spawn()?;
    let drain = tokio::task::spawn_blocking(move || {
        let deadline = Instant::now() + SENDER_LIFETIME;
        let mut bytes = [0; 4096];
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            let mut fds = [PollFd::new(&master, PollFlags::IN)];
            let timeout = Timespec {
                tv_sec: remaining.as_secs().try_into().unwrap_or_default(),
                tv_nsec: remaining.subsec_nanos().into(),
            };
            match poll(&mut fds, Some(&timeout)) {
                Ok(0) => break,
                Err(rustix::io::Errno::INTR) => continue,
                Err(_) => break,
                Ok(_) => match rustix::io::read(&master, &mut bytes[..]) {
                    Ok(0) => break,
                    Ok(_) | Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {}
                    Err(_) => break,
                },
            }
        }
    });
    let (stop, stopped) = oneshot::channel();
    let ended = tokio::spawn(async move {
        tokio::select! {
            _ = child.wait() => return,
            _ = drain => {},
            () = tokio::time::sleep(SENDER_LIFETIME) => {},
            Ok(()) = stopped => {},
        }
        let _ = child.kill().await;
    });
    Ok(NoticeSender { stop, ended })
}

#[cfg(test)]
mod tests {
    use super::{ServerStatus, notice_text, server_status};
    use azami_client::{Delivery, DeliveryPurpose};

    #[test]
    fn task_and_report_notices_exclude_the_user_selected_id() {
        let id = r#"task:explicit "quoted" 空白"#;
        let mut offer = Delivery {
            purpose: DeliveryPurpose::Work.into(),
            assignment_id: id.into(),
            ..Default::default()
        };
        let task = notice_text(&offer, "fe12ab34").expect("valid Task command ID");
        assert_eq!(task.notice, "Azami Task (delivery fe12ab34).");
        assert!(task.guidance.contains(&serde_json::to_string(id).unwrap()));
        assert!(notice_text(&offer, "fe12\nab34").is_none());

        offer.purpose = DeliveryPurpose::TeamMessage.into();
        offer.delivery_id = "delivery:report:example".into();
        let report = notice_text(&offer, "a1b2c3d4").expect("Report for a custom Task");
        assert_eq!(report.notice, "Azami Report (delivery a1b2c3d4).");
        assert!(
            report
                .guidance
                .contains(&serde_json::to_string(id).unwrap())
        );
    }

    fn sender_notice(delivery_id: &str) -> super::NoticeText {
        let mut offer = Delivery {
            purpose: DeliveryPurpose::TeamMessage.into(),
            delivery_id: delivery_id.into(),
            ..Default::default()
        };
        offer.message.get_or_insert_default().message_id = delivery_id.into();
        notice_text(&offer, "1234abcd").expect("sender notification")
    }

    #[test]
    fn start_unconfirmed_notifications_can_start_a_turn() {
        let notice = sender_notice(&format!(
            "start-unconfirmed:delivery:message:message-write-{}",
            "0".repeat(64)
        ));
        assert_eq!(notice.notice, "Azami Message (delivery 1234abcd).");
        assert!(
            notice
                .guidance
                .contains(r#"["message","list","--undelivered"]"#)
        );
    }

    #[test]
    fn task_non_delivery_notifications_can_start_a_turn() {
        let notice = sender_notice("non-delivery:task-notice:task:explicit-task-id");
        assert_eq!(notice.notice, "Azami Message (delivery 1234abcd).");
        assert!(notice.guidance.contains(r#"["task","list","--json"]"#));
    }

    #[test]
    fn shared_status_requires_one_running_daemon_with_a_pid_and_address() {
        let running = "Status: running\nPID: 42\nAddress: http://127.0.0.1:1234\nMode: local\n";
        let status = |active_turns| {
            Some(ServerStatus {
                endpoint: (42, "127.0.0.1:1234".parse().unwrap()),
                active_turns,
            })
        };
        assert_eq!(server_status(running), status(None));
        for (turns, known) in [("0", Some(0)), ("2", Some(2)), ("none", None)] {
            let listed = format!("{running}Active turns: {turns}\n  a turn title\n");
            assert_eq!(server_status(&listed), status(known));
        }
        assert!(server_status(&running.replace("running", "unreachable")).is_none());
        assert!(server_status(&running.replace("PID: 42\n", "")).is_none());
        assert!(server_status(&format!("{running}PID: 43\n")).is_none());
    }
}
