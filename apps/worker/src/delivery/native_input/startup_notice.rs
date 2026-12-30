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
use tokio::process::Command;

const EXECUTABLE: &str = "AZAMI_INTERNAL_STARTUP_NOTICE_EXECUTABLE";
pub(crate) const SENDER: &str = "AZAMI_INTERNAL_STARTUP_NOTICE_SENDER";
const SENDER_LIFETIME: Duration = Duration::from_secs(15);

pub(super) struct NoticeText {
    pub notice: String,
    pub guidance: String,
}

pub(super) fn notice_text(offer: &Delivery, reference: &str) -> Option<NoticeText> {
    if offer.purpose.as_known() == Some(DeliveryPurpose::Work) {
        azami_formation::ShortReference::from_task_id(&offer.assignment_id)?;
        return Some(NoticeText {
            notice: format!("Azami Task {} (delivery {reference}).", offer.assignment_id),
            guidance: "Find it in `azami task list --json`.".into(),
        });
    }
    if offer.purpose.as_known() != Some(DeliveryPurpose::TeamMessage) {
        return None;
    }
    if offer.delivery_id.starts_with("delivery:report:") {
        azami_formation::ShortReference::from_task_id(&offer.assignment_id)?;
        return Some(NoticeText {
            notice: format!(
                "Azami Report for Task {} (delivery {reference}).",
                offer.assignment_id
            ),
            guidance: format!("Read it with `azami task read {}`.", offer.assignment_id),
        });
    }
    let id = &offer.message.as_option()?.message_id;
    let reference = id.strip_prefix("message:message-write-")?;
    (reference.len() == 64 && reference.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| {
        NoticeText {
            notice: format!("Azami Message {id}."),
            guidance: format!("Read it with `azami message read {id}`."),
        }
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
    let Ok(output) = Command::new(executable)
        .args(["server", "status"])
        .current_dir(directory)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
    else {
        return false;
    };
    output.status.success()
        && std::str::from_utf8(&output.stdout)
            .ok()
            .and_then(server_status)
            == Some(expected)
}

fn server_status(stdout: &str) -> Option<(u32, SocketAddrV4)> {
    let field = |name| {
        let mut values = stdout.lines().filter_map(|line| line.strip_prefix(name));
        let value = values.next()?;
        values.next().is_none().then_some(value.trim())
    };
    (field("Status:")? == "running").then_some(())?;
    let pid = field("PID:")?.parse().ok()?;
    let address = field("Address:")?.strip_prefix("http://")?.parse().ok()?;
    Some((pid, address))
}

pub(super) fn launch(
    executable: &Path,
    directory: &Path,
    session: &str,
    notice: &str,
) -> io::Result<()> {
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
    tokio::spawn(async move {
        tokio::select! {
            _ = child.wait() => return,
            _ = drain => {},
            () = tokio::time::sleep(SENDER_LIFETIME) => {},
        }
        let _ = child.kill().await;
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::server_status;

    #[test]
    fn shared_status_requires_one_running_daemon_with_a_pid_and_address() {
        let running = "Status: running\nPID: 42\nAddress: http://127.0.0.1:1234\nMode: local\n";
        assert_eq!(
            server_status(running),
            Some((42, "127.0.0.1:1234".parse().unwrap()))
        );
        assert!(server_status(&running.replace("running", "unreachable")).is_none());
        assert!(server_status(&running.replace("PID: 42\n", "")).is_none());
        assert!(server_status(&format!("{running}PID: 43\n")).is_none());
    }
}
