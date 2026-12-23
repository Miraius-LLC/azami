#[path = "delay-trace.rs"]
mod delay_trace;

use std::io;
use std::process::{Command, Stdio};
use std::time::Instant;

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [cli, team, reported, pending] = args.as_slice() else {
        return Err(io::Error::other(
            "usage: run-delay-live CLI TEAM REPORTED_TASK PENDING_TASK",
        ));
    };
    let cases: [(&str, &[&str]); 11] = [
        ("team-show", &["team", "show", "--team", team]),
        ("team-list", &["team", "list"]),
        ("member-show", &["member", "show", "--team", team]),
        ("member-list", &["member", "list", "--team", team]),
        ("pane-list", &["pane", "list"]),
        ("task-list", &["task", "list", "--team", team]),
        ("task-read", &["task", "read", reported, "--team", team]),
        (
            "task-wait-timeout",
            &["task", "wait", pending, "--timeout=1", "--team", team],
        ),
        (
            "message-read",
            &["message", "read", "--team", team, "--history"],
        ),
        (
            "message-list",
            &["message", "list", "--sent", "--team", team],
        ),
        ("worker-status", &["worker", "status"]),
    ];
    for sample in 0..5 {
        for (case, arguments) in cases {
            let began = delay_trace::epoch();
            let started = Instant::now();
            let output = Command::new(cli)
                .args(["--lang", "en", "--json"])
                .args(arguments)
                .env("AZAMI_WAIT_PHASE_PROBE", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output()?;
            delay_trace::trace(case, sample, began, started, &output);
        }
    }
    Ok(())
}
