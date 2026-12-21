+++
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
title = "Measure native Codex launcher registration footprint"
status = "Adopted"
reason = "Busy delivery and one Receipt passed in both topologies. The launcher footprint change was within the baseline repeat spread."
+++

# Native Codex launch registration footprint

## Preregistration

Compare `d93b459b` with the candidate in the same build profile on the
same machine. Launch the same explicitly resumed disposable thread with
Codex 0.179.0 in an ordinary PTY. Capture the launcher and guardian's
physical footprint and RSS while idle. Use three serial samples per
condition with no unrelated fixture jobs. Use the no-plugin and plugin
topologies for separate correctness checks. Require one input in the
original busy turn and one started receipt on the disposable Ledger.
The Responses endpoint is local and synthetic.

Report a physical-footprint difference as descriptive unless it exceeds
the baseline repeat spread. Stop on an incorrectly routed or duplicate
Message. Record stopped runs and whether both processes were measurable.

## Conditions

The baseline and candidate used Cargo's default debug profile and Rust
1.100.1 on arm64 macOS 27.3 with 18 logical CPUs, no VM and no dedicated
CPU reservation. One-minute load at launch ranged from 19 to 23. The
harness ran in the shared check queue, used a new disposable home and
resumed a synthetic thread on an isolated App Server. The launcher
entry point is `apps/azami/src/managed_codex.rs:30`. The exact launch
arguments were `azami agent run codex -- resume THREAD`. Memory came from
`vmmap -summary PID` and `ps -o rss= -p PID`. Only the Azami launcher and
guardian were sampled for memory.

Each completed launch contributed three readings, repeated in two
separate launch cycles per build. The newer cohorts used the same
launcher executable for the PTY and Herdr modes. The Codex and Herdr
versions were 0.179.0 and 0.9.5 respectively. A local fake Responses
service ran an inert tool on a fixture file gate. A loopback Azami
Server and Worker used a fresh SQLite Ledger. A single Operator Message
was sent while the tool was running. After the gate released, the
harness read the actual Codex history and the Receipt state from SQLite.
All inputs were synthetic.

| Executable | SHA-256 |
| --- | --- |
| Azami baseline `d93b459b` | `cd8eee998eeaaebf9472bff3283d3334fb448a6e33c391e0883c25f7454c52a4` |
| Azami candidate before commit | `7179eccbffd947207cafef32f07b597ede871db6b2ed09c22bcd4b00b879ba79` |
| Codex 0.179.0 | `dff4bebb18d09865a49a8175b4872cbeebeef752e60cdce0d061fa94ad5ab7bf` |

The two repeated baseline launches bracketed the final candidate
cohorts. Samples within a process do not estimate launch-to-launch
variation. No startup or delivery latency claim follows from this
memory trial.

## Results

| Condition | Launches / readings | Launcher + guardian footprint (MiB) | Summed RSS (KiB) |
| --- | ---: | ---: | ---: |
| Baseline | 2 / 6 | 12.688–12.828 | 28,704–28,832 |
| Candidate | 2 / 6 | 12.781–12.844 | 30,112–30,160 |

The median of the two launch footprints increased by 0.055 MiB. Baseline
repeat spread was 0.141 MiB. Summed RSS includes shared pages and
increased by about 1.34 MiB. The footprint change is within baseline
spread. Both measurements are machine-dependent.

Two candidate runs per topology delivered exactly one input in the
original busy turn and recorded one matching start Receipt on the
Server. Each topology exposed one seat target. The native caller also
ran `azami member show` successfully from a Codex tool. Loading an
additional selectable thread withdrew the native observation.
The preliminary candidate stopped on a busy turn because Codex had
loaded a `thread_title` helper. The final candidate distinguishes that
helper from an additional selectable thread. Setup attempts also stopped
on a fixture enrollment header, reused profile and fixture PTY cleanup.
Those attempts are preserved with the original journals.

The [selected samples](native-codex-launch-registration-samples.jsonl)
have SHA-256
`049a861d3091b790962e1ee40cc1e7951da7f082959dfdf7fc499e8fdee6bfe7`.
The complete journals and executable harness are available from the
maintainers using the following digests. They include fixture-local
paths and identifiers.

| Original | SHA-256 |
| --- | --- |
| Baseline journal | `ab88a854af4e3ec2d2404ced51e26cbebd7fd4cecad9994e5c31b531b2c8b5b6` |
| Native journal | `bd9f8840dc39eec6ef6d45d91d36c2890b80666a85355b1aab7d20fc853af972` |
| Plugin journal | `3680a32c323b59ee1a799a079331d71b752bef674d1fbce16ab36ae763c72841` |
| Python harness | `34a162678629a1062d0d497a687f3c8155762b83e46810aadacf4f2e5969acec` |

The isolated launcher, listener, Worker, Server and model were stopped
after each final run. The original artifacts were retained separately.

## Decision

Adopt native registration for an explicit Codex resume. Preserve the
existing plugin path and require verified loaded-thread evidence before
using the native route. The busy delivery and Receipt checks passed,
and the measured change in launcher footprint is within the baseline
repeat spread.

## Revisit conditions

The actual Codex binary was exercised on macOS. The Linux binary smoke test
was not run. Repeat on Linux and with more separate launches if a portable memory
estimate is needed. Compare foreground observation and receipt
verification at representative numbers of running native sessions
before drawing conclusions about Worker CPU cost.
