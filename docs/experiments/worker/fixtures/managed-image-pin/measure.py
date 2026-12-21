"""Measure a managed image pin from two source revisions on Linux."""

import argparse
import csv
import hashlib
import os
import subprocess
import sys
import time
from pathlib import Path

BASE = "dfd883285"
CANDIDATE = "e8d06a0ce"
SOURCE = "apps/azami/src/managed_worker.rs"


def source(repo, revision):
    return subprocess.check_output(
        ["git", "-C", repo, "show", f"{revision}:{SOURCE}"], text=True
    )


def section(text, start, end):
    return text[text.index(start):text.index(end)]


def program(repo):
    a, b = (source(repo, revision) for revision in (BASE, CANDIDATE))
    functions = []
    for name, text in (("a", a), ("b", b)):
        pin = section(text, "async fn pin_image(", "async fn probe_child_version(")
        pin = pin.replace("fn pin_image(", f"fn pin_{name}(")
        copy_start = {"a": "    std::fs::copy", "b": "    #[cfg(target_os"}[name]
        pin = pin.replace(copy_start, "    let copy_start = Instant::now();\n" + copy_start, 1)
        pin = pin.replace("    std::fs::set_permissions", "    let copy_ns = copy_start.elapsed().as_nanos();\n    std::fs::set_permissions", 1)
        pin = pin.replace("        protocol_version,", "        protocol_version,\n        copy_ns,", 1)
        functions.append(pin)
    return "\n".join([
        r"""
use std::{io::{self, Read as _}, os::unix::fs::PermissionsExt as _, path::{Path, PathBuf}, process::Stdio, time::{Duration, Instant}};
use tokio::{io::AsyncReadExt as _, process::Command, time::timeout};
use sha2::{Sha256, Digest as _};

#[derive(Debug)]
enum Error { Io(io::Error), Protocol, Timeout, TargetChanged, ChildProtocolMismatch }
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self { Self::Io(error) }
}
struct HostPlan { executable: PathBuf, state: PathBuf }
struct PinnedImage { protocol_version: u32, directory: tempfile::TempDir, executable: PathBuf, copy_ns: u128 }

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Error> {
    let mut args = std::env::args_os().skip(1);
    let variant = args.next().unwrap();
    let plan = HostPlan { executable: args.next().unwrap().into(), state: args.next().unwrap().into() };
    let selection = args.next().unwrap().into_string().unwrap();
    let start = Instant::now();
    let image = if variant == "a" { pin_a(&plan, &selection).await? } else { pin_b(&plan, &selection).await? };
    let elapsed = start.elapsed().as_nanos();
    assert!(image.executable.starts_with(image.directory.path()));
    println!("{elapsed}\t{}\t{}", image.copy_ns, image.protocol_version);
    Ok(())
}
""",
        *(
            line for line in b.splitlines()
            if line.startswith("const ")
            and line.split()[1].split(":")[0] in {
                "CHILD_PROTOCOL", "LEGACY_CHILD_VERSION", "LATE_RECEIPT_CHILD_VERSION",
                "CONTINUATION_CHILD_VERSION", "ADAPTER_STATUS_CHILD_VERSION",
                "CHILD_VERSION", "OWNED_RECEIPT_CHILD_VERSION", "PROBE",
            }
        ),
        section(b, "pub(crate) fn fingerprint(", "fn nonce("),
        *functions,
        section(b, "async fn probe_child_version(", "fn host_child_link("),
    ])


def resident_kib(pid):
    try:
        statm = Path(f"/proc/{pid}/statm").read_text().split()
        return int(statm[1]) * os.sysconf("SC_PAGE_SIZE") // 1024 if len(statm) > 1 else 0
    except (FileNotFoundError, ProcessLookupError):
        return 0


def measure(binary, arguments):
    with subprocess.Popen([binary, *arguments], stdout=subprocess.PIPE) as child:
        peak_group = peak_child = 0
        while True:
            waited, status, usage = os.wait4(child.pid, os.WNOHANG)
            if waited:
                child.returncode = os.waitstatus_to_exitcode(status)
                break
            try:
                # The harness's main thread drives pin; the separate pool runs idle.
                pids = Path(f"/proc/{child.pid}/task/{child.pid}/children").read_text().split()
            except (FileNotFoundError, ProcessLookupError):
                pids = []
            children = sum(resident_kib(pid) for pid in pids)
            peak_child = max(peak_child, children)
            peak_group = max(peak_group, children + resident_kib(child.pid))
            time.sleep(0.001)
        output = child.stdout.read().decode().strip()
        if child.returncode:
            raise RuntimeError(f"{arguments[0]} exited {child.returncode}: {output}")
        elapsed, copy, protocol = map(int, output.split())
        return elapsed, copy, protocol, usage.ru_maxrss, peak_group, peak_child


def run(args):
    with args.image.open("rb") as image:
        digest = hashlib.file_digest(image, "sha256").hexdigest()
    # The preflight digest also warms the shared source image.
    binary = args.scratch / "target/release/pin"
    for variant in "abab":
        measure(binary, [variant, args.image, args.scratch, digest])
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["cohort", "pair", "position", "variant", "pin_ns", "copy_ns", "protocol",
                     "wait4_peak_kib", "sampled_group_peak_kib", "sampled_children_peak_kib"])
    protocol = None
    for cohort, pairs in (("aa", 20), ("ab", 40)):
        for pair in range(1, pairs + 1):
            order = "aa" if cohort == "aa" else "ab" if pair % 2 else "ba"
            for position, variant in enumerate(order, 1):
                row = measure(binary, [variant, args.image, args.scratch, digest])
                protocol = protocol or row[2]
                if row[2] != protocol:
                    raise ValueError("protocol output differed")
                writer.writerow([cohort, pair, position, variant, *row])


parser = argparse.ArgumentParser()
parser.add_argument("phase", choices=["prepare", "measure"])
parser.add_argument("repo", type=Path)
parser.add_argument("scratch", type=Path)
parser.add_argument("image", type=Path)
args = parser.parse_args()
if args.phase == "prepare":
    (args.scratch / "src").mkdir(parents=True, exist_ok=True)
    (args.scratch / "Cargo.toml").write_text("""
[package]
name = "pin"
version = "0.0.0"
edition = "2024"

[dependencies]
sha2 = "=0.11.3"
tempfile = "=3.27.0"
tokio = { version = "=1.54.2", features = ["rt-multi-thread", "macros", "io-util", "process", "time"] }
""")
    (args.scratch / "src/main.rs").write_text(program(args.repo))
else:
    run(args)
