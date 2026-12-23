#[path = "delay-trace.rs"]
mod delay_trace;

use std::io;
use std::process::{Command, Stdio};
use std::time::Instant;

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [cli, team, message] = args.as_slice() else {
        return Err(io::Error::other(
            "usage: run-message-read-comparison CLI TEAM MESSAGE_ID",
        ));
    };
    for sample in 0..=20 {
        for (case, id) in [
            ("message-read-inbox", None),
            ("message-read-one", Some(message)),
        ] {
            let mut command = Command::new(cli);
            command.args(["--lang", "en", "--json", "message", "read", "--team", team]);
            command.args(id);
            let began = delay_trace::epoch();
            let started = Instant::now();
            let output = command
                .env("AZAMI_WAIT_PHASE_PROBE", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()?;
            let elapsed = started.elapsed().as_nanos();
            delay_trace::trace(case, sample, began, started, &output);
            if !output.status.success() || output.stdout.is_empty() {
                return Err(io::Error::other(format!("{case} sample {sample} failed")));
            }
            let body = String::from_utf8_lossy(&output.stdout);
            if !body.contains(message.as_str()) {
                return Err(io::Error::other(format!(
                    "{case} sample {sample} read a different Message"
                )));
            }
            println!("{case}\t{sample}\t0\t{elapsed}");
        }
    }
    Ok(())
}
