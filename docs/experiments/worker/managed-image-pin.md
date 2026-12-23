+++
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
title = "Measure managed Worker image pinning on Linux"
status = "Adopted"
reason = "The repeat after the reservation found a 1.40 ms paired median difference within A/A variation. Keep direct copying under the existing supervisor ordering."
revisit_when = "Repeat with the same image size, filesystem, and pin entry point if a process launch can overlap the managed host's pin."
+++

# Managed Worker image pinning on Linux

## Preregistration

Compare the direct copy at `dfd88328` and the subprocess copy at
`e8d06a0ce` in `apps/azami/src/managed_worker.rs:739`. Use the bodies
from those commits with a fixture that supplies the same source executable
and state directory. Retain the original permission change, image
fingerprint, protocol offer sequence, and real executable probe. The
measured interval covers one pin from temporary-directory creation through
protocol verification. Cleanup and the input's reference digest are
outside that interval. Record the copy phase separately to distinguish
process startup from fingerprinting and negotiation.

On one Linux x86-64 host, use release-mode Rust 1.100.1 and the same
already-built 63,495,432-byte Azami executable at `d6257deb` on ext4.
Warm the source once and use new private output files for every sample.
Use four warm-ups, 20 A/A pairs and 40 A/B pairs, alternating A/B and B/A.
Record median, p95 as descriptive, paired spread, and observed peak summed
RSS for the fixture and its children. RSS sampling can miss short peaks
and counts shared pages per process. Measure the copy command's separate
peak RSS in an untimed-for-latency cohort. Record machine load and failed
or invalid samples. Do not use an active Server, Worker, Agent, or Ledger.

Prefer the implementation with no additional process or lock if the
current production call graph already orders all process creation in the
pinning process. If an actual concurrent production launch exists,
compare serialization at its owning boundary with subprocess isolation.
Reject a narrower candidate if it leaves that launch able to inherit the
writer. Treat a paired latency difference within the A/A spread as
unresolved.

## Conditions

The fixture extracts the copy blocks, fingerprinting, and negotiation from
the two source revisions. Its measured interval excludes runtime startup.
The fixture runs a multi-threaded Tokio runtime on a development host.
Its reference image is the same release-mode executable in both cohorts,
SHA-256 `9bad9e9f8e084ac62d8c3068c1b43327f8d529e13ecd719eb0f74d48fea811c7`.
GNU coreutils 9.12 supplies the candidate's copy process. The fixture
samples `/proc` at roughly 1 ms and collects the case's `wait4` peak RSS.
The separate copy-only cohort uses GNU time around the copy process with
the same arguments and environment.

The fixture runs under the shared Linux check queue and uses fresh
temporary directories on ext4. It reuses one warmed source image. The
host has 32 logical CPUs on an AMD Ryzen 9 9955HX. The result describes
this workload and filesystem. It does not estimate steady-state Worker
memory or the full time to replace a managed Worker.

## Production reachability

In both tested source lines, initial pinning and delivery-child launch
run sequentially in `supervise_host`. The installer and retirement
events enter `serve_host`, which awaits activation or recovery before
handling another event. Protocol probes and the child launch sit on that
same path. The concurrently running observation, Receipt, and relay
tasks use process facts and the established sockets. The native
provider commands that launch external processes run in the delivery
child. A fork in that child cannot inherit a descriptor the supervisor
opened after launching it.

The forced Linux reproduction and the parallel protocol fixture both
show the inode-level failure if a peer fork retains the write
descriptor. Source review found no concurrent process launch in the
pinning supervisor on the supported paths reviewed here. A new process
launch in a supervisor background task would reopen that question.

## Results

**Excluded Linux cohort.** The run started during a reserved host window.
The samples and original observations remain available for audit. They
are excluded from release verification and the pin cost decision. Repeat
the preregistered cohorts in an available window.

All 20 A/A and 40 A/B pairs completed. All pins verified the same source
digest and negotiated protocol 3. The host's one-minute load changed
from 7.64 to 6.86 during the cohort. Another shared-queue job was active.
The alternating ordering and adjacent repeat pairs account for some of
that variation. They do not establish an exclusive-host result.

| Metric | Direct p50 / p95 / max | Subprocess p50 / p95 / max | Paired median B−A | Absolute A/A p95 |
| --- | ---: | ---: | ---: | ---: |
| Full pin (ms) | 49.39 / 52.79 / 53.43 | 51.47 / 54.78 / 62.41 | +1.59 | 2.42 |
| Copy phase (ms) | 11.33 / 12.50 / 12.54 | 12.72 / 14.79 / 16.28 | +1.25 | 1.19 |
| Sampled summed peak RSS (MiB) | 6.96 / 8.56 / 9.66 | 7.03 / 8.93 / 9.93 | −0.01 | 3.97 |

The full-pin difference is within the observed A/A spread. The largest
absolute A/A difference was 2.50 ms.
The copy phase consistently took longer in the subprocess samples
(minimum paired difference 0.10 ms). The sampled whole-pin peak RSS
also falls within the repeat band. The separate copy process peaked
at 2,016–2,020 KiB in five runs, with a median of 2,016 KiB
(1.97 MiB). That is transient process RSS. It includes shared pages,
so adding it to the host's RSS would not yield extra physical memory.
The raw whole-case `wait4` high-water column is flat at 19,600 KiB
across all cases and provides no discrimination. The sampled totals
can miss short peaks.

### Repeat after the host window reopened

After operations released the host reservation, rerun the original four
warm-ups, 20 A/A pairs, and 40 alternating A/B pairs. The source image,
harness binary, and fixture lockfile have the same digests as in the
excluded cohort. All samples completed with protocol 3. The one-minute
load was 5.94 before and 5.34 after. One other shared-queue job ran
throughout the cohort.

| Metric | Direct p50 / p95 / max | Subprocess p50 / p95 / max | Paired median B−A | Absolute A/A median / p95 |
| --- | ---: | ---: | ---: | ---: |
| Full pin (ms) | 48.73 / 51.52 / 53.28 | 50.78 / 52.98 / 53.25 | +1.40 | 1.44 / 20.38 |
| Copy phase (ms) | 11.07 / 11.84 / 15.47 | 12.38 / 13.73 / 14.00 | +1.26 | 0.63 / 3.09 |
| Sampled summed peak RSS (MiB) | 7.12 / 9.61 / 9.88 | 6.92 / 9.32 / 9.77 | −0.12 | 1.26 / 4.09 |

The full-pin difference does not separate from ordinary variation on
this host. The p95 of absolute A/A differences includes spikes, and the
paired median B−A is also below the median absolute A/A difference.
The sampled group RSS differences are within the repeat spread. The
copy subprocess itself peaked at 2,012–2,016 KiB across five runs, with
a median of 2,016 KiB (1.97 MiB).

[Repeat paired samples](fixtures/managed-image-pin/authorized-pin.csv)
have SHA-256
`0e693e4e62685cccd397c176e4d39c38661e2c55878d4bf229da52d295794fb3`.
[Repeat copy-only peak RSS](fixtures/managed-image-pin/authorized-copy-rss-kib.txt)
has SHA-256
`2d0aba873fe514cff0a78f5666ed85d4e50ef547588d32f735deb627c64a7a79`.

## Decision

Keep the in-process production copy. The repeat's full-pin latency
and sampled peak RSS changes fell within A/A variation. The managed
supervisor already orders startup, replacement, probe, and child launch. An additional
lock would repeat that ordering on the known entry points. Extending
a lock across all hypothetical future spawn sites would create a new
constraint with no current caller to protect. Keep the Linux test
fixture writes isolated. Run the two unit tests that exercise pinning
in an individual test process and retain their original checks and
deadlines. Keep the separate Receipt Listener unlock fix on the
everyday branch.

## Verification

On macOS, release `264a082f2` passed 18 managed Worker unit tests
and everyday `3c1008591` passed 14. Both passed `azami` all-target Clippy
with warnings denied. After the reservation, Linux repeated the same
unit-test counts at default parallelism. The installer-disconnect
replacement integration test also passed on each branch. The reserved
window runs remain excluded.

## Revisit conditions

Reopen if a background process launch is added to the supervisor or
a concurrent fork is observed in an actual install trace. Compare
the same image and pin entry point with the actual overlapping launch.
A candidate must prevent the inherited writer before comparing its
paired latency and peak memory.

The [fixture](../../../xtask/src/experiments/native/image_pin.rs) generates the pin
harness from the recorded revisions. With both commits available in a
checkout, create a private scratch directory and copy the reference
image there. Run `cargo xtask experiment managed-image-pin prepare REPO SCRATCH IMAGE`, copy
the [fixture lockfile](fixtures/managed-image-pin/pin-cargo.lock) to
`SCRATCH/Cargo.lock`, then run `cargo build --release --locked` in
that directory. From the Azami checkout root, run
`cargo xtask experiment managed-image-pin measure REPO SCRATCH IMAGE`
for the CSV. The runner uses Linux `/proc` and GNU `/usr/bin/time` for
the sampled and peak RSS columns. For the five copy-only samples, run
`/usr/bin/time -f %M env -i PATH=/usr/bin:/bin cp -- IMAGE OUTPUT`
with a new output each time.

Originals are [paired samples](fixtures/managed-image-pin/pin.csv)
(SHA-256 `fd0f87370ab2e8338e43b7dd46c567bf09a8915b176095886a321e0343f2547c`)
and [copy-only peak RSS](fixtures/managed-image-pin/copy-rss-kib.txt)
(SHA-256 `99a2cbbc5c992ff54f748138d58703d6b11fda80003e50040c14d3015e79a8ff`).
The fixture lockfile's SHA-256 is
`e4a20c7820501552957d8c738df2a98d526e6bf87e9a34ff9d0356b2376a7800`;
the measured harness binary's is
`65c529194cc522bff03584cc65761f1002fdf13c23e5bc7df9e27f8c19ebc562`.
