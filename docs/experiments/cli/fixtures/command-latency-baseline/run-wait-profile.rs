use std::io;
use std::process::{Command, Output, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn sample(
    binary: &str,
    team: &str,
    task: &str,
    index: usize,
    phase_probe: bool,
) -> io::Result<Output> {
    let label = if phase_probe { "probe" } else { "control" };
    let mut command = Command::new(binary);
    command
        .args([
            "--lang",
            "en",
            "task",
            "wait",
            task,
            "--team",
            team,
            "--timeout",
            "1",
            "--json",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.env_remove("AZAMI_WAIT_PHASE_PROBE");
    if phase_probe {
        command.env("AZAMI_WAIT_PHASE_PROBE", "1");
    }
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let start = Instant::now();
    let output = command.output()?;
    let duration = start.elapsed().as_nanos();
    println!(
        "sample {index} {label} {epoch} {duration} {}",
        output.status.code().unwrap_or(-1)
    );
    if phase_probe {
        for line in String::from_utf8_lossy(&output.stderr).lines() {
            if let Some(phase) = line.strip_prefix("WAIT_PHASE ") {
                let fields: Vec<_> = phase.split_whitespace().collect();
                let number = |value: &str| value.parse::<u128>().is_ok();
                let allowed_label = |value: &str| {
                    value
                        .bytes()
                        .all(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                };
                let valid = match fields.as_slice() {
                    ["mark", label, ns] => allowed_label(label) && number(ns),
                    ["rpc", method, start, end] => {
                        allowed_label(method) && number(start) && number(end)
                    }
                    ["connection", start, end, ok] => number(start) && number(end) && number(ok),
                    ["batch", budget, held] => number(budget) && number(held),
                    ["observation", wall] => number(wall),
                    _ => false,
                };
                if valid {
                    println!("phase {index} {phase}");
                }
            }
        }
    }
    Ok(output)
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [control, probe, team, task] = args.as_slice() else {
        return Err(io::Error::other(
            "usage: run-wait-profile CONTROL PROBE TEAM TASK",
        ));
    };
    for index in 0..=20 {
        let (unmodified, measured) = if index % 2 == 0 {
            (
                sample(control, team, task, index, false)?,
                sample(probe, team, task, index, true)?,
            )
        } else {
            let measured = sample(probe, team, task, index, true)?;
            (sample(control, team, task, index, false)?, measured)
        };
        let matched = unmodified.status.success()
            && measured.status.success()
            && !unmodified.stdout.is_empty()
            && unmodified.stdout == measured.stdout;
        println!("matched {index} {}", u8::from(matched));
    }
    Ok(())
}
