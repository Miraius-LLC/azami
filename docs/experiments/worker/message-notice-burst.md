+++
date = "2026-12-15"
topic = "worker"
trial_kind = "latency"
title = "Measure the private Message notice queue"
status = "Adopted"
reason = "Three slots cut the median paired four-Message burst by 2.69 s outbound and 2.98 s inbound, with each notice enqueued once."
anchor = "preregistration"
+++

## Preregistration

Test whether increasing the Worker's pending private Message slots from one to
three shortens the time from the first committed Message to the last native
enqueue in a four-Message burst. Keep the Task slot, private body handling,
identity checks, input admission, deadlines, retry policy and Server unchanged.
The targets are `apps/worker/src/connection.rs:1119` and
`apps/server/src/workers/registry/messages.rs:6`.

Accept the change only if all scored notices reach the native queue exactly once
and each direction improves by more than both 750 ms and the largest absolute
A/A pair difference in that direction. Use the median signed paired difference,
A minus B. Count losses, duplicates and missing instrumentation as failures.
A correctness failure rejects the candidate and a broken environment stops
sampling until that run can be classified. Allow up to 12 minutes, excluding
builds. The small cohort supports a local comparison of the forced overlap.

## Conditions

- A: `589973ebbd145d6db6c3028b431d7b1ec8fe3347`, SHA-256
  `327b382cff4b724d7e053bf7d830614e24066376f75026148dd3b0dac0f44c44`.
- B: `d4dc8683951db8b34309fac6e3d94bbc6318638d`, SHA-256
  `ca98daa6ad34daf3cbbe209a492b86aabe6b46ee734df55c860992578643bca2`.
  The prototype uses a FIFO of three notifications in place of the single
  optional notice. Task priority is unchanged.
- Both are Rust 1.100.1 debug builds. Use the same Apple Silicon development
  host, 18 logical cores, 64 GiB, macOS 27.3 and Bun 1.4.5. The toolchain and
  binary dependency caches are already warm. Each sample starts a fresh SQLite
  database, a local Server, two Workers and a simulated Codex native queue.
  Run samples serially. Record start load and qualify shared-host noise.
- Run `bun docs/experiments/worker/fixtures/message-notice-burst/run.ts BIN`
  for each executable. The fixture sends to four Members serially and sends
  from those four Members to the coordinator concurrently. Hold the recipient
  Worker's native capability probe until the fourth first reservation, then
  for 160 ms. The measured endpoints are Ledger timestamps and native spool
  file creation on the same host. Report gate, post-gate, reservation, retry
  and admission times where recorded. This records queue insertion only.
- First run one warm-up and then three A/A pairs. Inspect the baseline breakdown
  before A/B. Run five A/B pairs in order AB, BA, AB, BA, AB. Each sample includes
  both directions. Keep failed or interrupted rows and their exit codes in the
  raw journal. Timing summaries use only complete rows and do not waive a
  correctness failure. p95 and p99 are descriptive for these sample counts.

## Results

### Baseline decomposition and A/A

Across the six scored A runs, all eight notices reached the simulated native
queue once in every sample. Values are seconds.

| Direction | First write to last enqueue p50 (range) | First write to gate release p50 | Gate release to last enqueue p50 (range) | Largest A/A pair difference |
| --- | --- | --- | --- | --- |
| Four Members, serial sends | 6.955 (6.942–6.968) | 5.080 | 1.871 (1.805–1.894) | 0.016 |
| Coordinator, concurrent sends | 6.468 (5.429–6.533) | 4.635 | 1.842 (1.807–1.864) | 1.049 |

The gate holds input through the fourth first reservation. The 1-second
Server scan and scheduling before gate release account for most of the span.
The ledger shows two or three capacity retries per direction per sample.
On some notices the retry collided with the held gate again. The final enqueue
after release still took roughly 1.8–1.9 seconds. A/A showed an extra scan
interval in some inbound samples, so judge that direction against its wider
observed spread. The fixture did not resolve a separate admission-time series
from the ledger. Use the native queue timestamp as the end point.

### Alternating A/B

Completed five paired trials in each direction. Every trial enqueued all
four notices in its direction once. Across the A/A and A/B scored samples,
all 128 native queue inputs occurred once. There were no rejected samples.
The one-minute load at sample start ranged from 17.22 to 27.84 on the shared
18-core host. Other load was not controlled.

| Direction | A → B by pair (s) | A p50 (range), s | B p50 (range), s | Paired gain p50 (range), s |
| --- | --- | --- | --- | --- |
| Serial sends to four Members | 6.956 → 4.216; 6.949 → 4.255; 6.943 → 4.264; 6.942 → 4.251; 5.934 → 4.221 | 6.943 (5.934–6.956) | 4.251 (4.216–4.264) | 2.691 (1.713–2.740) |
| Concurrent sends to the coordinator | 5.457 → 3.418; 6.428 → 3.510; 6.553 → 3.449; 6.465 → 3.485; 6.463 → 3.475 | 6.463 (5.457–6.553) | 3.475 (3.418–3.510) | 2.980 (2.039–3.104) |

| Direction | A and B p95/p99 (s) | Gate p50 A → B (s) | After gate p50 A → B (s) | Capacity retry events A → B |
| --- | --- | --- | --- | --- |
| Serial | 6.956/6.956 and 4.264/4.264 | 5.117 → 4.123 | 1.820 → 0.119 | 14 → 0 |
| Concurrent | 6.553/6.553 and 3.510/3.510 | 4.659 → 3.331 | 1.806 → 0.132 | 14 → 0 |

The nearest-rank p95 and p99 both correspond to each five-sample group's
maximum. The candidate removed retries in this fixture. The Server still
drives initial offers with its existing scan. The timing depends on the
host, loopback, provider and forced overlap, so these values describe the
fixture rather than an agent's attention or a production latency bound.

## Decision

Adopt three pending notices. Both median paired gains exceeded the
preregistered 750 ms threshold and their respective largest A/A differences
of 16 ms and 1,049 ms. Input counts matched in every pair. Ordinary Task
priority and capacity stay separate.

The [fixture](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/worker/fixtures/message-notice-burst/run.ts) and
[sampling program](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/worker/fixtures/message-notice-burst/samples.ts) generate the
[raw journal](fixtures/message-notice-burst/samples.jsonl).
Run the sampling program with `AA` or `AB`, the fixture path, the two
executable paths and a fresh output journal path. Each trial stops its
disposable Server and Workers, closes mock listeners and removes its
temporary database and spool. The journal retains only synthetic delivery
counts, load and times. The benchmark binaries and Git objects can be kept
locally for follow-up.

## Revisit conditions

Repeat the same paired fixture if queue or scan scheduling changes. Use the
same timing boundaries and no duplicate or missing native inputs. Measure
real agent attention or Task contention separately before making claims
about either workload.

SHA-256 of the tracked originals

- `run.ts` · `ac82da937eb41bd351aca94a86c46cac88b982436a23ac01adebd0050637b2b4`
- `samples.ts` · `5e9b24d47d0c55cf075abd23c1bf819617f01a21a34d439bc5aaf6f4801becd1`
- `samples.jsonl` · `a5c5adfbcf2d02fc2dd763aac6ba7a42f513c465a80022d05d1581644857fa71`

The timed fixture had SHA-256 `570804600ab00d9f0486df1e69dbea9feb1b5a07fe751ab0245784a8afd3b984`. The tracked copy removes only an extra final blank line.
