//! Drive the public enrollment prompts using the trial's owned PTYs.
//! Keep the one-use approval values and the terminal transcript private.
use super::processes::Processes;
use serde_json::Value;
use std::{
    io,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const APPROVED: &str = "Approved. The requester can finish registration.";
const READY: &str = "Registration is ready";
const MANAGER_UNAVAILABLE: &str = "service_manager_unavailable";

pub enum ServiceFailure {
    NoManager,
    IsolatedTrial,
}

impl ServiceFailure {
    fn matches(&self, output: &[u8]) -> bool {
        let errors: &[_] = match self {
            Self::NoManager => &[MANAGER_UNAVAILABLE],
            Self::IsolatedTrial => &[
                MANAGER_UNAVAILABLE,
                "service_executable_unavailable",
                "service_definition_conflict",
                "service_configuration_invalid",
            ],
        };
        errors.iter().any(|error| contains(output, error))
    }
}

pub fn enroll(
    processes: &mut Processes,
    request: &mut Command,
    approve: &mut Command,
    expected: ServiceFailure,
    deadline: Instant,
) -> io::Result<String> {
    let requester = processes.interactive(request, "enrollment_request")?;
    processes.wait_output(requester, deadline, |output| {
        approval_value(output, b"Approval code ").is_some()
            && approval_value(output, b"Verification phrase ").is_some()
    })?;
    let transcript = processes.output(requester);
    let approver = processes.interactive(approve, "enrollment_approval")?;
    for (prompt, field) in [
        ("Approval code:", b"Approval code ".as_slice()),
        (
            "Leave it blank to exit:",
            b"Verification phrase ".as_slice(),
        ),
    ] {
        expect(processes, approver, deadline, prompt)?;
        let mut value = Zeroizing::new(
            approval_value(&transcript, field)
                .expect("observed prompt")
                .to_vec(),
        );
        value.push(b'\r');
        processes.send(approver, &value)?;
    }
    expect(processes, approver, deadline, APPROVED)?;
    finish(processes, approver, deadline, 0)?;
    expect(processes, requester, deadline, READY)?;
    processes.wait_output(requester, deadline, |output| expected.matches(output))?;
    finish(processes, requester, deadline, 5)?;

    let transcript = processes.output(requester);
    let marker = b"Register Worker Node ";
    let node = value_after(&transcript, marker)
        .and_then(|tail| tail.split(|&byte| byte == b'.').next())
        .filter(|node| {
            !node.is_empty()
                && node
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || b":_-".contains(b))
        })
        .ok_or_else(|| io::Error::other("missing registered Node ID"))?;
    Ok(String::from_utf8(node.to_vec()).expect("ASCII Node ID"))
}

fn value_after<'a>(output: &'a [u8], marker: &[u8]) -> Option<&'a [u8]> {
    let start = output
        .windows(marker.len())
        .position(|bytes| bytes == marker)?
        + marker.len();
    Some(&output[start..])
}

fn approval_value<'a>(output: &'a [u8], marker: &[u8]) -> Option<&'a [u8]> {
    let value = value_after(output, marker)?.get(..11)?;
    (value[5] == b'-'
        && value
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 5 || byte.is_ascii_uppercase() || byte.is_ascii_digit()))
    .then_some(value)
}

fn contains(output: &[u8], expected: &str) -> bool {
    value_after(output, expected.as_bytes()).is_some()
}

fn expect(
    processes: &Processes,
    index: usize,
    deadline: Instant,
    expected: &str,
) -> io::Result<()> {
    processes
        .wait_output(index, deadline, |output| contains(output, expected))
        .map_err(|error| {
            if contains(&processes.output(index), "enrollment_terminal_required:") {
                return io::Error::new(
                    error.kind(),
                    format!("terminal rejected while waiting for {expected:?}: enrollment_terminal_required"),
                );
            }
            io::Error::new(error.kind(), format!("waiting for {expected:?}: {error}"))
        })
}

fn finish(
    processes: &mut Processes,
    index: usize,
    deadline: Instant,
    expected: i32,
) -> io::Result<()> {
    let exit = processes.wait(index, deadline.saturating_duration_since(Instant::now()))?;
    if exit != expected {
        return Err(io::Error::other(format!(
            "terminal command exited {exit}, expected {expected}"
        )));
    }
    Ok(())
}

pub fn check_image(container: &str, origin: &str) -> io::Result<()> {
    let mut processes = Processes::default();
    let result = check_enrollment(&mut processes, container, origin);
    let cleanup = if result.is_ok() {
        processes.cleanup_completed()
    } else {
        processes.cleanup()
    };
    result?;
    if cleanup.signal_failed || cleanup.inspection_failed || !cleanup.remaining_pids.is_empty() {
        return Err(io::Error::other(
            "image enrollment fixture process cleanup failed",
        ));
    }
    Ok(())
}

fn check_enrollment(processes: &mut Processes, container: &str, origin: &str) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(90);
    let config = "/fixture/server.toml";
    let azami = |terminal, args: &[&str]| {
        let mut command = Command::new("docker");
        command
            .args([
                "exec",
                if terminal { "-it" } else { "-i" },
                "-e",
                "HOME=/fixture/state",
                "-e",
                "SSL_CERT_FILE=/fixture/ca.pem",
                "-e",
                "XDG_CONFIG_HOME=/fixture/state/config",
                "-e",
                "XDG_DATA_HOME=/fixture/state/data",
                "-e",
                &format!("AZAMI_SERVER_URL={origin}"),
                container,
                "azami",
                "--lang",
                "en",
            ])
            .args(args);
        command
    };

    let node = enroll(
        processes,
        &mut azami(true, &["node", "add", origin]),
        &mut azami(true, &["server", "node", "add", "--config", config]),
        ServiceFailure::NoManager,
        deadline,
    )?;
    println!("Node enrollment succeeded");
    let restart = processes.spawn(
        Command::new("docker").args(["restart", "--timeout", "12", container]),
        "restart_server",
        None,
        false,
        false,
    )?;
    finish(
        processes,
        restart,
        deadline.min(Instant::now() + Duration::from_secs(20)),
        0,
    )?;

    let ready_deadline = deadline.min(Instant::now() + Duration::from_secs(30));
    loop {
        let show = processes.spawn(
            &mut azami(false, &["server", "show", "--config", config]),
            "server_show",
            None,
            false,
            false,
        )?;
        if processes.wait(
            show,
            ready_deadline.saturating_duration_since(Instant::now()),
        )? == 0
        {
            break;
        }
        if Instant::now() >= ready_deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Server did not become ready after restart",
            ));
        }
        thread::sleep(Duration::from_secs(1));
    }

    let registration = processes.interactive(
        &mut azami(true, &["node", "add", origin]),
        "repeat_registration",
    )?;
    expect(processes, registration, deadline, READY)?;
    expect(processes, registration, deadline, MANAGER_UNAVAILABLE)?;
    finish(processes, registration, deadline, 5)?;

    let worker = processes.interactive(&mut azami(true, &["worker", "start"]), "worker_start")?;
    expect(processes, worker, deadline, "Worker connected and running.")?;
    processes.send(worker, b"\x03")?;
    finish(processes, worker, deadline, 0)?;

    let deletion = processes.spawn(
        &mut azami(
            false,
            &["server", "node", "delete", &node, "--config", config],
        ),
        "revoke_node",
        None,
        false,
        false,
    )?;
    finish(processes, deletion, deadline, 0)?;
    // The docker command has no remote TTY. Collect the CLI's JSON
    // diagnostic using the local capture PTY, where stderr is retained.
    let refused = processes.spawn(
        &mut azami(false, &["--json", "worker", "start"]),
        "refused_worker",
        None,
        true,
        true,
    )?;
    finish(processes, refused, deadline, 12)?;
    let output = processes.output(refused);
    let line = output
        .rsplit(|&byte| byte == b'\n')
        .find(|line| !line.iter().all(u8::is_ascii_whitespace));
    let denial: Value = line
        .and_then(|line| serde_json::from_slice(line).ok())
        .ok_or_else(|| io::Error::other("revoked Worker did not return a JSON diagnostic"))?;
    if denial["diagnostic"]["reason"] != "remote_credential_rejected" {
        return Err(io::Error::other(
            "revoked Worker did not report remote_credential_rejected",
        ));
    }
    println!("Worker enrollment, connection, revocation and rejection succeeded");
    Ok(())
}
