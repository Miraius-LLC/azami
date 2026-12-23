+++
date = "2026-12-16"
topic = "storage"
trial_kind = "diagnosis"
title = "Qualify coordinator announcement resource budgets"
status = "Adopted"
reason = "Batched collision checks kept maximum-audience sends and lookups within the preregistered targets in the measured PostgreSQL fixture."
revisit_when = "Repeat the traced sends after a change to audience resolution, Message persistence, or receipts."
+++

## Preregistration

Qualify the first implementation (`836f86cf`) and its review candidate
against the design targets of 512 SQL statements, 500 ms per writer
transaction, and 65,536 bytes per response. No timing improvement is
claimed. If the baseline cannot run the instrumented fixture without
changing its product code, record that limitation and assess the
candidate against the fixed targets only.

Use the PostgreSQL shared-entry CLI integration fixture on a disposable
database with a synthetic Worker and a fixed announcement body. Run a
two-Team cohort, then a 32-recipient cohort with long active histories
and 128 ended Teams for the same owner. The maximum cohort has a fresh
ordinary ledger writer running in a second pool during each send. Run
one warm-up followed by three samples per authority and cohort. Check
one connection and two application RPCs per send, exact audience size
for that authority, and the same recipient count on read-only lookup.

Count completed PostgreSQL statements, including transaction boundaries,
from server-side logging and exclude the separate fixture writer.
Report writer hold from acquisition of the PostgreSQL writer lock to
completion of COMMIT in the same backend. Capture the HTTP response
body lengths for both RPCs on sends and lookups. Do not infer wire size
from CLI JSON. Report ranges and any missed targets. Stop a cohort on
a fixture, SQL accounting, or outcome error and retain its output.

Use the debug integration test binary under the shared check queue,
record its revision and digest, the toolchain and host, and any
concurrent workloads. All connections use loopback.

## Conditions

The clean product and fixture revision was `6ef33c3a`. The debug CLI
SHA-256 was `91e69d236dfc30c1139dd3906ab8093e64eab6883ba4122ac9e99974e90280e5`.
The host was an arm64 Mac with 18 logical CPUs, macOS 27.3, Rust
1.100.1 and a disposable PostgreSQL 19.0 cluster. It used the shared
queue. Approximate one-minute load before admission was 20. Host load
and the PostgreSQL background notice scheduling were uncontrolled.
The database and test accounts were synthetic. For the maximum case,
each active Team had at least 256 Task events. An independent storage
pool appended an ordinary Task event every 10 ms plus writer wait and
execution time. The Operator's cohort used 32 active Teams. The
coordinator's cohort used 33 so that excluding the sender still gave
32 recipients.

The opt-in probe in revision `6ef33c3a` is
`apps/azami/tests/shared_entry_compat/announcement_budget.rs`. Reproduce the
trial from that revision, which still contains the broadcast command.
Use a disposable PostgreSQL cluster with
`log_line_prefix = '%n|%p|%a|'`, `log_min_duration_statement = 0`, and
`log_parameter_max_length = 0`. Set `AZAMI_TEST_ANNOUNCEMENT_PG_LOG` to
the cluster log and supply the disposable database via
`AZAMI_TEST_POSTGRES_ANNOUNCEMENT_URL` and
`AZAMI_TEST_POSTGRES_DISPOSABLE=1`. Run
`cargo test --locked -p azami --test shared_entry_compat postgres_coordinator_announcements_use_shared_entry -- --ignored --nocapture`.
A sample's SQL count is an upper bound. It includes Server maintenance
statements issued within the invocation interval, and excludes the
separate ordinary writer. The hold metric uses the longest transaction
that inserted the announcement preparation or opened its submission
savepoint. It excludes unrelated writer transactions and acquisition
wait. Bytes are the larger of the two response bodies, excluding HTTP
framing. The largest lookup reported here is for the maximum audience
with these fixture IDs. It does not characterize the longest possible
identifiers or a maliciously large request.

## Results

Three measured sends and three measured lookups per cohort and authority
completed. Sample zero is the warm-up and remains in the raw records.

| Cohort | Authority | Send SQL | Writer hold (ms) | Send bytes | Lookup SQL | Lookup bytes |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Typical | Coordinator | 43 | 3 | 175 | 14 | 95 |
| Typical | Operator | 50 | 3–4 | 109 | 11 | 73 |
| 32 recipients | Coordinator | 445–472 | 105–120 | 1039–1075 | 135–157 | 1039–1075 |
| 32 recipients | Operator | 438 | 98–114 | 1044 | 128–129 | 1044 |

All measured invocations used one transport and two application RPCs.
Every maximum send overlapped two to three ordinary writer commits.
Lookup never took the writer lock. The fixed time limits qualified on
this host and workload. There was no controlled A/A or A/B comparison
against `836f86cf`. Early observations motivated batching the child ID
collision check, and are preserved as diagnostic evidence without
attributing a timing improvement to the code change.

[Raw records](fixtures/coordinator-announcement-budget/candidate.csv) ·
[Attempt log](fixtures/coordinator-announcement-budget/attempts.tsv) ·
[SHA-256](fixtures/coordinator-announcement-budget/SHA256SUMS)

## Decision

Keep collision checks for every child ID and evaluate them in one SQL
statement inside the writer transaction. The final samples met the
512-statement, 500 ms, and 64 KiB targets for both authorities. Keep
these as verification objectives. The disposable cluster was stopped
and removed after the run.

## Revisit conditions

Repeat the same workload if audience resolution, Message persistence,
receipt encoding, or the applicable limits change. Requalify time on
the deployment class of interest.
