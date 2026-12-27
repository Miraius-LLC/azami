+++
date = "2026-12-27"
topic = "herdr"
trial_kind = "latency"
title = "Reuse qualified Claude evidence in a selected window lookup"
status = "Adopted"
reason = "Removed one redundant Herdr foreground read per verified Claude lookup while preserving the live conversation and event checks."
revisit_when = "Repeat the baseline when selected window qualification or lifecycle fencing changes."
+++

# Selected window read cost

## Preregistration

Use the isolated Claude PTY, fake Herdr, and SQLite fixture at
`56a841728`. Use one serial CLI at a time. Measure each selected lookup,
and each Herdr foreground call within it. Record the disposable socket
peer's response times as a local estimate. Keep the underlying foreground
identity and the A-to-B refusal as correctness gates. Time warm runs with
the same harness for both binaries and reverse pair order each time. Use
an A/A baseline before comparing paired medians and descriptive p95.
Measure with and without a fixed 12 ms foreground reply delay, which
models the cost of a slow round trip without claiming real-host speedup.
Use 40 measured CLI calls per revision and condition after two warm-up
commands per fixture. A reduction in reads is required.
An undelayed median increase over 5 ms warrants stopping for diagnosis.

## Conditions

Physical Apple M5 Pro, macOS 27.3, rustc 1.100.1, debug binaries, warm
incremental build cache, two build jobs and one active CLI at a time.
Foreground reply delays were applied in the disposable endpoint only.
Other work shared the host. The one-minute load at the two paired run
starts was 31.79 and 33.21. Two warm-up pairs in each cell were excluded.
Each pair reversed the order of its predecessor. The same harness used
the CLI from its test build for both sides and selected the old or new
binary only when starting each fixture's Worker.

The phase baseline was `56a841728`. For the paired run, the old product
source was built with the count regression commit `65176d48f` and the
candidate with `82f18e635`. Worker binary SHA-256:

- Baseline `69d17e95c99b662a4c059a82709b87490c8108e40d7c67681ebce7e70b35d083`
- Candidate `298804bfdf2171826ee0ab3eefaecf69f427130708dba030711a18e5b331e76d`

The phase harness and comparison use the public `azami --json member show
--team TEAM` entry point. The test-only patches and full logs can be
obtained from the project maintainers. The product check is in
`plugins/herdr/src/observation.rs:554` at `reconcile_window_session`.
The first two foreground reads are in
`apps/worker/src/claude/qualified/mod.rs:1224` at `resolve_claude_at`.

## Results

### Baseline lookup phases

There were 80 lookups across 40 commands. The unit is ms. Nested rows
cannot be added to their parents. A single command performs two lookups.

| Interval | Median | p95 |
| --- | ---: | ---: |
| Connect and subscribe | 0.165 | 0.222 |
| Read the snapshot | 0.233 | 0.300 |
| Subscribe plus snapshot in the same lookup | 0.394 | 0.502 |
| Qualify the Claude conversation | 0.789 | 1.028 |
| First foreground call, inside qualification | 0.071 | 0.132 |
| Second foreground call, inside qualification | 0.098 | 0.171 |
| Additional rebind check after qualification | 0.111 | 0.201 |
| Third foreground call, inside rebind check | 0.079 | 0.160 |
| Selected lookup | 1.319 | 1.677 |
| Whole profiled CLI | 20.840 | 22.985 |

The row for the additional rebind check is the estimated local cost
removed by the candidate. The subscribe-plus-snapshot row bounds the
observed cost of those requests in this fixture and does not measure
the cost or benefit of a shared subscription design.

### Paired CLI runs

All 40 CLI calls per side and condition completed successfully. Values are
median / descriptive p95 in ms. The last column is the distribution of
per-pair differences, side two minus side one.

| Comparison | Delay per foreground reply | Side one | Side two | Paired difference |
| --- | ---: | ---: | ---: | ---: |
| Baseline vs. baseline | 0 ms | 22.791 / 26.255 | 21.857 / 30.161 | -0.540 / 3.993 |
| Baseline vs. baseline | 12 ms | 108.785 / 116.271 | 107.156 / 118.488 | -0.908 / 3.601 |
| Baseline vs. candidate | 0 ms | 22.440 / 27.363 | 21.881 / 27.586 | -0.279 / 2.876 |
| Baseline vs. candidate | 12 ms | 107.029 / 110.661 | 79.294 / 94.346 | -28.003 / -9.535 |

Without an injected delay, the median and p95 differences were within
the baseline-only spread. With the 12 ms delay, the median fell by 27.735
ms and p95 fell by 16.315 ms. Two saved foreground trips per CLI account
for 24 ms of injected delay. This fixture does not establish a production
tail-latency improvement.

The regression test counts the additional foreground requests after a
successful Claude qualification. It failed with one request on the
baseline and passed with zero on the candidate. The previous CLI control
still refused a replaced conversation before Execute, and the Herdr
observation suite still rejects lifecycle gaps and changes to the selected
window.

- [Phase samples](fixtures/selected-window-read-cost/selected-window-phases.tsv)
  SHA-256 `f336b821cb7832ee67d5aaa8a2a1504205e4d33834747792f9b9b9c632bfaa62`
- [Pair samples](fixtures/selected-window-read-cost/selected-window-pairs.tsv)
  SHA-256 `21d4a6cecd606fe896006ff25511f86abdb1f9ef13e7e4ef72089bf940e80704`

The fixtures stopped their isolated Server, Worker, and PTY children after
the samples. No live terminal or ledger was used.

## Decision

Reuse the Claude proof already collected under the selected window's
subscription. The extra foreground call could reaffirm the same
conversation or supply no proof. The live Worker qualifier already reads
the foreground on both sides of its registration and socket checks. Keep
both reads and keep the lifecycle fence. Background rebinds and Codex
qualification retain their separate checks.

Keep the existing per-lookup subscription for now. The background
subscription processes events, refreshes snapshots, and publishes
observation changes in sequence. Its health notification does not carry
a pane snapshot or a lifecycle position. Reuse would need a snapshot
generation and a way to detect gaps or relevant queued events until the
caller has finished checking. The timing results do not justify using
the published snapshot as fresh evidence on its own. Wall time and the
cost of a Herdr round trip depend on scheduling and fixture conditions.

## Revisit conditions

Use the same paired CLI and regression tests if the provider gains a
snapshot/event fence that can be shared with selected lookups. Before
replacing the temporary subscription, exercise an in-flight pane change and
an event gap with the shared stream, in addition to the changed-conversation
control. Compare the subscription and snapshot intervals separately.
