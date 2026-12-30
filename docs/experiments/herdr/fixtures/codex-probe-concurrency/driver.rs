use std::{
    env,
    hint::black_box,
    io::{self, Write},
    process::Command,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let executable = args.next().expect("test binary");
    let delay = args.next().expect("reply delay");
    let mode = args.next().expect("load mode");
    let cores = if mode == "cpu" {
        thread::available_parallelism()?.get()
    } else {
        0
    };
    let barrier = Arc::new(Barrier::new(cores + 1));
    let stop = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + Duration::from_secs(60);
    let workers: Vec<_> = (0..cores)
        .map(|seed| {
            let barrier = Arc::clone(&barrier);
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                let mut value = seed as u64;
                let mut iterations = 0u64;
                barrier.wait();
                while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
                    for _ in 0..4096 {
                        value = black_box(value.wrapping_mul(6364136223846793005).wrapping_add(1));
                    }
                    iterations += 4096;
                }
                black_box(value);
                iterations
            })
        })
        .collect();
    barrier.wait();
    println!("LOAD,{},{}", &mode.to_string_lossy(), cores);
    let mut out = io::stdout().lock();
    let result = (|| {
        for repetition in 0..5 {
            let mut order = [1, 4, 8, 16];
            order.rotate_left(repetition % 4);
            if repetition % 2 == 1 {
                order.reverse();
            }
            for limit in order {
                let output = Command::new("/usr/bin/time")
                    .args(["-lp"])
                    .arg(&executable)
                    .args([
                        "sweep_codex_probe_concurrency",
                        "--nocapture",
                        "--test-threads=1",
                    ])
                    .env("AZAMI_PROBE_CONCURRENCY", limit.to_string())
                    .env("AZAMI_PROBE_DELAY", &delay)
                    .output()?;
                if Instant::now() >= deadline {
                    return Err(io::Error::other("CPU load or cohort deadline expired"));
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
                    "RESULT,{},{},{sweep},{},{},{},{}",
                    mode.to_string_lossy(),
                    repetition + 1,
                    metric("user"),
                    metric("sys"),
                    metric("instructions retired"),
                    metric("cycles elapsed"),
                )?;
                out.flush()?;
            }
        }
        Ok(())
    })();
    stop.store(true, Ordering::Relaxed);
    for (core, worker) in workers.into_iter().enumerate() {
        writeln!(out, "STOP,{core},{}", worker.join().unwrap())?;
    }
    result
}
