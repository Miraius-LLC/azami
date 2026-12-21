"""Drive a descriptor handoff using the real Azami hook, with synthetic evidence."""

from concurrent.futures import ThreadPoolExecutor
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time


SYSTEM = platform.system()
HOOK = Path(sys.argv[1]).resolve(strict=True)
OLD = Path(sys.argv[2]).resolve(strict=True)
NEW = Path(sys.argv[3]).resolve(strict=True)


def sample(pid):
    try:
        if SYSTEM == "Linux":
            with Path(f"/proc/{pid}/smaps_rollup").open() as stream:
                return {
                    line.split(":")[0]: int(line.split()[1])
                    for line in stream if line.startswith(("Rss:", "Pss:"))
                }
        output = subprocess.run(
            ["/bin/ps", "-o", "rss=", "-p", str(pid)],
            capture_output=True, text=True, timeout=1, check=True,
        )
        return {"Rss": int(output.stdout.strip())}
    except (OSError, ValueError, subprocess.SubprocessError):
        return {}


def footprint(pid):
    if SYSTEM != "Darwin":
        return {}
    output = subprocess.run(
        ["/usr/bin/vmmap", "-summary", str(pid)],
        capture_output=True, text=True, timeout=5,
    )
    fields = dict(re.findall(r"^(Physical footprint(?: \(peak\))?):\s+([0-9.]+[KMG])", output.stdout, re.M))
    return fields or {"footprint_exit": output.returncode}


def events(root):
    logfile = root / "events"
    if not logfile.exists():
        return {}
    found = {}
    for line in logfile.read_text().splitlines():
        fields = line.split()
        if len(fields) == 4:
            name, stamp, pid, inode = fields
            found[name] = (int(stamp), int(pid), int(inode))
    return found


def wait_event(root, process, name):
    limit = time.monotonic() + 4
    while time.monotonic() < limit:
        value = events(root).get(name)
        if value is not None:
            return value
        if process.poll() is not None:
            raise RuntimeError(f"worker stopped before {name}: exit {process.returncode}")
        time.sleep(0.001)
    raise RuntimeError(f"fixture deadline for {name}")


def check_lock(path):
    with path.open("r+b") as probe:
        try:
            fcntl.flock(probe, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return
        raise AssertionError("receipt lock was available to another owner")


def send_hook(env, phase, number):
    identifier = f"{phase}-{number}"
    payload = json.dumps({
        "hook_event_name": "UserPromptSubmit",
        "session_id": "fixture-session",
        "prompt": f"fixture\n\n[azami-delivery:v1 {identifier} {'a' * 64}]",
    }).encode()
    start = time.time_ns()
    result = subprocess.run(
        [HOOK, "hook-receipt"], env=env, input=payload, capture_output=True, timeout=4,
    )
    elapsed = round((time.time_ns() - start) / 1_000_000, 2)
    if result.returncode != 0:
        raise AssertionError(f"unexpected hook exit {result.returncode}")
    return {"ms": elapsed, "start_ns": start, "ack": not result.stderr}


def process_stats(process, finish, target):
    while not finish.wait(0.01):
        if process.poll() is not None:
            return
        reading = sample(process.pid)
        if reading:
            target.append((time.time_ns(), reading))


def run(label, delay, candidate="ok"):
    failure = candidate == "fail"
    with tempfile.TemporaryDirectory(prefix="azexec-", dir="/tmp") as directory:
        root = Path(directory).resolve()
        for name in ("runtime/azami-hooks", "spool", "home"):
            (root / name).mkdir(mode=0o700, parents=True)
        env = {
            "HOME": str(root / "home"),
            "XDG_RUNTIME_DIR": str(root / "runtime"),
            "PATH": "/usr/bin:/bin",
            "LC_ALL": "C",
        }
        with socket.socket(socket.AF_UNIX) as control, ThreadPoolExecutor(max_workers=6) as pool:
            control.bind(str(root / "control.sock"))
            control.listen(1)
            control.settimeout(5)
            process = subprocess.Popen(
                [OLD, root, "start", NEW, str(delay), candidate],
                env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            )
            finish = threading.Event()
            readings = []
            sampler = threading.Thread(target=process_stats, args=(process, finish, readings))
            try:
                steady = wait_event(root, process, "steady")
                check_lock(root / "receipt.lock")
                before_memory = sample(process.pid) | footprint(process.pid)
                before = list(pool.map(lambda n: send_hook(env, "before", n), range(6)))
                assert all(row["ack"] for row in before)
                with control.accept()[0] as peer:
                    sampler.start()
                    peer.sendall(b"e")
                executing = wait_event(root, process, "exec")
                entered = wait_event(root, process, "entered")
                assert steady[1:] == executing[1:] == entered[1:]
                check_lock(root / "receipt.lock")
                during = list(pool.map(lambda n: send_hook(env, "during", n), range(6)))
                after = []
                after_memory = {}
                accepting_ms = None
                if failure:
                    assert process.wait(5) == 42
                    with (root / "receipt.lock").open("r+b") as next_owner:
                        fcntl.flock(next_owner, fcntl.LOCK_EX | fcntl.LOCK_NB)
                else:
                    accepting = wait_event(root, process, "accepting")
                    assert accepting[1:] == steady[1:]
                    if candidate == "fallback":
                        assert wait_event(root, process, "old_reentered")[1:] == steady[1:]
                    accepting_ms = round((accepting[0] - executing[0]) / 1_000_000, 2)
                    wait_event(root, process, "drained")
                    check_lock(root / "receipt.lock")
                    after = list(pool.map(lambda n: send_hook(env, "after", n), range(6)))
                    assert all(row["ack"] for row in after)
                    wait_event(root, process, "complete")
                    after_memory = sample(process.pid) | footprint(process.pid)
                    with control.accept()[0] as peer:
                        peer.sendall(b"q")
                    assert process.wait(5) == 0
                receipts = list((root / "spool").iterdir())
                during_saved = sorted(
                    json.loads(path.read_bytes())["delivery_id"]
                    for path in receipts if path.name.startswith("during-")
                )
                expected = [f"during-{number}" for number in range(6)]
                if label == "past-deadline":
                    assert len(during_saved) == len(set(during_saved))
                    assert set(during_saved) <= set(expected)
                else:
                    assert during_saved == ([] if failure else expected), during_saved
                if label in ("fast", "brief-pause", "cooperative-fallback"):
                    assert all(row["ack"] for row in during)
                if label in ("past-deadline", "failed-image"):
                    assert all(not row["ack"] for row in during)
                summary = {
                    "case": label, "injected_delay_ms": delay, "same_pid_inode": True,
                    "exec_to_entry_ms": round((entered[0] - executing[0]) / 1_000_000, 2),
                    "exec_to_acceptance_ms": accepting_ms,
                    "hooks_started_before_acceptance": None if failure else sum(
                        row["start_ns"] < accepting[0] for row in during
                    ),
                    "during_hooks_ms": [row["ms"] for row in during],
                    "during_acks": sum(row["ack"] for row in during),
                    "during_spool_files": len(during_saved),
                    "before_memory_kib": before_memory, "after_memory_kib": after_memory,
                    "peak_process_samples_kib": {
                        key: max((row.get(key, 0) for _, row in readings), default=0)
                        for key in before_memory if key in ("Rss", "Pss")
                    },
                    "memory_samples": len(readings), "fixture_exit": process.returncode,
                }
                print(json.dumps(summary), flush=True)
            finally:
                finish.set()
                if sampler.ident is not None:
                    sampler.join(timeout=2)
                if process.poll() is None:
                    process.kill()
                    process.wait()


os.umask(0o077)
print(json.dumps({
    "platform": platform.platform(),
    "hook_sha256": hashlib.file_digest(HOOK.open("rb"), "sha256").hexdigest(),
    "old_bytes": OLD.stat().st_size,
    "new_bytes": NEW.stat().st_size,
}), flush=True)
for label, delay, outcome in (
    ("fast", 0, "ok"), ("brief-pause", 300, "ok"),
    ("brief-pause", 300, "ok"), ("fast", 0, "ok"),
    ("past-deadline", 1500, "ok"), ("failed-image", 300, "fail"),
    ("cooperative-fallback", 150, "fallback"),
):
    run(label, delay, outcome)
