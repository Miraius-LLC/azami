use std::{
    env,
    io::{self, Write},
    process::Command,
    time::{Duration, Instant},
};

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let executable = args.next().expect("test executable");
    let delay = args.next().expect("delay case");
    let deadline = Instant::now() + Duration::from_secs(55);
    let mut out = io::stdout().lock();
    for pair in 0..10 {
        let mut order = [1, 4, 8];
        order.rotate_left(pair % 3);
        if pair % 2 == 1 {
            order.reverse();
        }
        for limit in order {
            let output = Command::new("/usr/bin/time")
                .args(["-lp"])
                .arg(&executable)
                .args([
                    "sweep_codex_adoption_gate",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env("AZAMI_PROBE_CONCURRENCY", limit.to_string())
                .env("AZAMI_PROBE_DELAY", &delay)
                .output()?;
            if Instant::now() >= deadline {
                return Err(io::Error::other("cohort exceeded its budget"));
            }
            if !output.status.success() {
                out.write_all(&output.stdout)?;
                out.write_all(&output.stderr)?;
                return Err(io::Error::other(output.status.to_string()));
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let sweep = stdout
                .lines()
                .find_map(|line| line.find("SWEEP,").map(|offset| &line[offset + 6..]))
                .expect("sweep row");
            let metric = |label: &str| {
                stderr
                    .lines()
                    .find_map(|line| {
                        let line = line.trim();
                        line.strip_prefix(label)
                            .or_else(|| line.strip_suffix(label))
                            .map(str::trim)
                    })
                    .expect("resource metric")
            };
            writeln!(
                out,
                "RESULT,{},{sweep},{},{},{}",
                pair + 1,
                metric("user"),
                metric("sys"),
                metric("instructions retired")
            )?;
            out.flush()?;
        }
    }
    Ok(())
}
