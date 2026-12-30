use std::{
    env,
    hint::black_box,
    io,
    process::Command,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn burn(deadline: Instant, stop: &AtomicBool) -> u64 {
    let mut value = 0u64;
    let mut iterations = 0u64;
    while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
        for _ in 0..4096 {
            value = black_box(value.wrapping_mul(6364136223846793005).wrapping_add(1));
        }
        iterations += 4096;
    }
    black_box(value);
    iterations
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let first = args.next().expect("driver path or --short");
    if first == "--short" {
        let milliseconds = args
            .next()
            .unwrap()
            .to_string_lossy()
            .parse::<u64>()
            .unwrap();
        burn(
            Instant::now() + Duration::from_millis(milliseconds),
            &AtomicBool::new(false),
        );
        return Ok(());
    }

    let cores = thread::available_parallelism()?.get();
    let sustained = (cores * 6).div_ceil(5);
    let short_lanes = 4;
    let barrier = Arc::new(Barrier::new(sustained + short_lanes + 1));
    let stop = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + Duration::from_secs(60);
    let executable = env::current_exe()?;
    let workers: Vec<_> = (0..sustained)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                barrier.wait();
                burn(deadline, &stop)
            })
        })
        .collect();
    let lanes: Vec<_> = [850, 950, 1050, 1150]
        .into_iter()
        .map(|milliseconds| {
            let barrier = Arc::clone(&barrier);
            let stop = Arc::clone(&stop);
            let executable = executable.clone();
            thread::spawn(move || -> io::Result<usize> {
                let mut batches = 0;
                barrier.wait();
                while !stop.load(Ordering::Relaxed) {
                    let remaining = deadline
                        .saturating_duration_since(Instant::now())
                        .as_millis();
                    if remaining == 0 {
                        break;
                    }
                    let status = Command::new(&executable)
                        .args(["--short", &remaining.min(milliseconds).to_string()])
                        .status()?;
                    if !status.success() {
                        return Err(io::Error::other(status.to_string()));
                    }
                    batches += 1;
                }
                Ok(batches)
            })
        })
        .collect();

    println!("CHURN_START,{cores},{sustained},{short_lanes}");
    barrier.wait();
    let status = Command::new(first).args(args).status();
    let completed_under_load = Instant::now() < deadline;
    stop.store(true, Ordering::Relaxed);
    for (index, worker) in workers.into_iter().enumerate() {
        println!("CHURN_STOP,{index},{}", worker.join().unwrap());
    }
    for (index, lane) in lanes.into_iter().enumerate() {
        let batches = lane.join().unwrap()?;
        assert!(batches > 0);
        println!("LANE_STOP,{index},{batches}");
    }
    if !completed_under_load {
        return Err(io::Error::other("measurement outlived the load deadline"));
    }
    let status = status?;
    if !status.success() {
        return Err(io::Error::other(status.to_string()));
    }
    Ok(())
}
