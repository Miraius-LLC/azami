use super::worker::{input_result, mac_footprint};
use super::{Process, output, poll, scratch};
use crate::experiments::{Result, file_digest, invalid};
use nix::fcntl::{Flock, FlockArg};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write as _},
    os::unix::{fs::DirBuilderExt as _, net::UnixListener},
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn memory(pid: u32) -> Map<String, Value> {
    if cfg!(target_os = "linux") {
        fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (key, tail) = line.split_once(':')?;
                if !matches!(key, "Rss" | "Pss") {
                    return None;
                }
                Some((
                    key.into(),
                    json!(tail.split_whitespace().next()?.parse::<u64>().ok()?),
                ))
            })
            .collect()
    } else {
        let mut values = Map::new();
        if let Ok(rss) = output(
            Command::new("/bin/ps").args(["-o", "rss=", "-p", &pid.to_string()]),
            1,
        ) && let Ok(rss) = rss.trim().parse::<u64>()
        {
            values.insert("Rss".into(), json!(rss));
        }
        values
    }
}

fn footprint(pid: u32) -> Map<String, Value> {
    if cfg!(target_os = "macos") {
        mac_footprint(pid).unwrap_or_else(|_| Map::from_iter([("footprint_exit".into(), json!(1))]))
    } else {
        Map::new()
    }
}

type Event = (u64, u32, u64);

fn events(root: &Path) -> Result<BTreeMap<String, Event>> {
    let file = match fs::read_to_string(root.join("events")) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
    };
    let mut result = BTreeMap::new();
    for line in file.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if let [name, stamp, pid, inode] = fields.as_slice() {
            result.insert(
                (*name).into(),
                (
                    stamp.parse().map_err(|_| invalid("invalid Event stamp"))?,
                    pid.parse().map_err(|_| invalid("invalid Event PID"))?,
                    inode.parse().map_err(|_| invalid("invalid Event inode"))?,
                ),
            );
        }
    }
    Ok(result)
}

fn event(root: &Path, process: &mut Process, name: &str) -> Result<Event> {
    poll(name, 4, || {
        if let Some(value) = events(root)?.get(name) {
            return Ok(Some(*value));
        }
        if let Some(status) = process.0.try_wait()? {
            return Err(invalid(format!("Worker stopped before {name}: {status}")));
        }
        Ok(None)
    })
}

fn owns_lock(path: &Path, expected: bool) -> Result<()> {
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
        Ok(_) if !expected => Ok(()),
        Err((_, nix::errno::Errno::EWOULDBLOCK)) if expected => Ok(()),
        _ => Err(invalid("receipt lock ownership differed")),
    }
}

fn timestamp() -> Result<u64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| invalid(error.to_string()))?;
    u64::try_from(elapsed.as_nanos()).map_err(|_| invalid("fixture timestamp overflow"))
}

fn ms(ns: u64) -> f64 {
    (ns as f64 / 10000.0).round_ties_even() / 100.0
}

struct Hook {
    ms: f64,
    start: u64,
    ack: bool,
}

fn hooks(binary: &Path, env: &[(&str, &Path); 2], phase: &str) -> Result<Vec<Hook>> {
    thread::scope(|scope| {
        let jobs=(0..6).map(|number|scope.spawn(move || {
            let reference=format!("{phase}-{number}");
            let payload=json!({"hook_event_name":"UserPromptSubmit","session_id":"fixture-session",
                "prompt":format!("fixture\n\n[azami-delivery:v1 {reference} {}]","a".repeat(64))});
            let now=timestamp()?;
            let (status,stderr)=input_result(Command::new(binary).arg("hook-receipt").env_clear()
                .envs(env.iter().copied()).envs([("PATH","/usr/bin:/bin"),("LC_ALL","C")]),&serde_json::to_vec(&payload)?,4)?;
            if !status.success() {return Err(invalid(format!("unexpected hook {status}")));}
            Ok(Hook {ms:ms(timestamp()?.saturating_sub(now)),start:now,ack:stderr.is_empty()})
        })).collect::<Vec<_>>();
        jobs.into_iter()
            .map(|job| job.join().map_err(|_| invalid("fixture hook panicked"))?)
            .collect()
    })
}

fn send(listener: &UnixListener, message: &[u8]) -> Result<()> {
    poll("handoff control connection", 5, || {
        match listener.accept() {
            Ok((mut peer, _)) => {
                peer.write_all(message)?;
                Ok(Some(()))
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error.into()),
        }
    })
}

fn check(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(invalid(message))
    }
}

fn during_saved(root: &Path) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for entry in fs::read_dir(root.join("spool"))? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with("during-") {
            let value: Value = serde_json::from_slice(&fs::read(entry.path())?)?;
            ids.push(
                value["delivery_id"]
                    .as_str()
                    .ok_or_else(|| invalid("missing saved delivery ID"))?
                    .into(),
            );
        }
    }
    ids.sort();
    Ok(ids)
}

fn run_case(
    hook: &Path,
    old: &Path,
    new: &Path,
    label: &str,
    delay: u64,
    candidate: &str,
) -> Result<()> {
    let directory = scratch("/tmp", "azexec-")?;
    let root = directory.path();
    for name in ["runtime/azami-hooks", "spool", "home"] {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root.join(name))?;
    }
    let home = root.join("home");
    let runtime = root.join("runtime");
    let env = [
        ("HOME", home.as_path()),
        ("XDG_RUNTIME_DIR", runtime.as_path()),
    ];
    let control = UnixListener::bind(root.join("control.sock"))?;
    control.set_nonblocking(true)?;
    let mut process = Process::start(
        Command::new(old)
            .arg(root)
            .arg("start")
            .arg(new)
            .args([&delay.to_string(), candidate])
            .env_clear()
            .envs(env)
            .envs([("PATH", "/usr/bin:/bin"), ("LC_ALL", "C")])
            .stdin(Stdio::null())
            .stdout(Stdio::null()),
    )?;
    let same = |a: Event, b: Event| (a.1, a.2) == (b.1, b.2);
    let steady = event(root, &mut process, "steady")?;
    owns_lock(&root.join("receipt.lock"), true)?;
    let pid = process.id();
    let mut before = memory(pid);
    before.extend(footprint(pid));
    check(
        hooks(hook, &env, "before")?.iter().all(|row| row.ack),
        "before hook did not acknowledge",
    )?;
    let stop = AtomicBool::new(false);
    let (signal, wake) = mpsc::channel::<()>();
    let failure = candidate == "fail";
    thread::scope(|scope| {
        let stop_ref = &stop;
        let sampler = scope.spawn(move || {
            let mut samples = Vec::new();
            while !stop_ref.load(Ordering::Acquire) {
                if wake.recv_timeout(Duration::from_millis(10)).is_ok() {
                    break;
                }
                let row = memory(pid);
                if !row.is_empty() {
                    samples.push(row);
                }
            }
            samples
        });
        let result: Result<Value> = (|| {
            send(&control, b"e")?;
            let executing = event(root, &mut process, "exec")?;
            let entered = event(root, &mut process, "entered")?;
            check(
                same(steady, executing) && same(executing, entered),
                "process or listener inode changed",
            )?;
            owns_lock(&root.join("receipt.lock"), true)?;
            let during = hooks(hook, &env, "during")?;
            let mut after = Map::new();
            let mut accepting = None;
            let exit = if failure {
                let status = process.wait(5)?;
                check(status.code() == Some(42), "failed image exit differed")?;
                owns_lock(&root.join("receipt.lock"), false)?;
                42
            } else {
                let accepted = event(root, &mut process, "accepting")?;
                accepting = Some(accepted);
                check(
                    same(steady, accepted),
                    "accepted process or listener inode changed",
                )?;
                if candidate == "fallback" {
                    check(
                        same(steady, event(root, &mut process, "old_reentered")?),
                        "fallback process or listener changed",
                    )?;
                }
                event(root, &mut process, "drained")?;
                owns_lock(&root.join("receipt.lock"), true)?;
                check(
                    hooks(hook, &env, "after")?.iter().all(|row| row.ack),
                    "after hook did not acknowledge",
                )?;
                event(root, &mut process, "complete")?;
                after = memory(pid);
                after.extend(footprint(pid));
                send(&control, b"q")?;
                check(process.wait(5)?.success(), "handoff fixture failed")?;
                0
            };
            let saved = during_saved(root)?;
            let expected = (0..6)
                .map(|number| format!("during-{number}"))
                .collect::<Vec<_>>();
            if label == "past-deadline" {
                check(
                    saved.windows(2).all(|pair| pair[0] != pair[1])
                        && saved.iter().all(|id| expected.contains(id)),
                    "invalid subset of saved hooks",
                )?;
            } else {
                check(
                    if failure {
                        saved.is_empty()
                    } else {
                        saved == expected
                    },
                    "unexpected saved hooks",
                )?;
            }
            check(
                during
                    .iter()
                    .all(|row| row.ack == !matches!(label, "past-deadline" | "failed-image")),
                "unexpected hook acknowledgment",
            )?;
            Ok(
                json!({"case":label,"injected_delay_ms":delay,"same_pid_inode":true,
                "exec_to_entry_ms":ms(entered.0-executing.0),"exec_to_acceptance_ms":accepting.map(|value|ms(value.0-executing.0)),
                "hooks_started_before_acceptance":accepting.map(|value|during.iter().filter(|row|row.start<value.0).count()),
                "during_hooks_ms":during.iter().map(|row|row.ms).collect::<Vec<_>>(),
                "during_acks":during.iter().filter(|row|row.ack).count(),"during_spool_files":saved.len(),
                "before_memory_kib":before,"after_memory_kib":after,"fixture_exit":exit}),
            )
        })();
        stop.store(true, Ordering::Release);
        let _ = signal.send(());
        let samples = sampler
            .join()
            .map_err(|_| invalid("process sampler panicked"))?;
        let mut result: Value = result?;
        result["memory_samples"] = json!(samples.len());
        result["peak_process_samples_kib"] = json!(
            ["Rss", "Pss"]
                .into_iter()
                .filter(|key| before.contains_key(*key))
                .map(|key| (
                    key,
                    samples
                        .iter()
                        .filter_map(|sample| sample.get(key)?.as_u64())
                        .max()
                        .unwrap_or(0)
                ))
                .collect::<BTreeMap<_, _>>()
        );
        println!("{result}");
        Ok(())
    })
}

fn platform() -> Result<String> {
    let arch = output(Command::new("uname").arg("-m"), 2)?;
    if cfg!(target_os = "macos") {
        let release = output(Command::new("/usr/bin/sw_vers").arg("-productVersion"), 2)?;
        Ok(format!(
            "macOS-{}-{}-{}-64bit",
            release.trim(),
            arch.trim(),
            if arch.trim() == "arm64" {
                "arm"
            } else {
                "i386"
            }
        ))
    } else {
        let release = output(Command::new("uname").arg("-r"), 2)?;
        let libc = output(Command::new("getconf").arg("GNU_LIBC_VERSION"), 2)?;
        Ok(format!(
            "Linux-{}-{}-with-{}",
            release.trim(),
            arch.trim(),
            libc.trim().replace(' ', "")
        ))
    }
}

pub(super) fn run(hook: &str, old: &str, new: &str) -> Result<()> {
    let hook = Path::new(hook).canonicalize()?;
    let old = Path::new(old).canonicalize()?;
    let new = Path::new(new).canonicalize()?;
    println!(
        "{}",
        json!({"platform":platform()?,"hook_sha256":file_digest(&hook)?.1,
        "old_bytes":old.metadata()?.len(),"new_bytes":new.metadata()?.len()})
    );
    for (label, delay, candidate) in [
        ("fast", 0, "ok"),
        ("brief-pause", 300, "ok"),
        ("brief-pause", 300, "ok"),
        ("fast", 0, "ok"),
        ("past-deadline", 1500, "ok"),
        ("failed-image", 300, "fail"),
        ("cooperative-fallback", 150, "fallback"),
    ] {
        run_case(&hook, &old, &new, label, delay, candidate)?;
    }
    Ok(())
}
