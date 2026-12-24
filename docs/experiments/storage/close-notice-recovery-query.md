+++
date = "2026-12-24"
topic = "storage"
trial_kind = "diagnosis"
title = "Bound the frozen Team close notice lookup"
status = "Adopted"
reason = "The existing Message source index removed the historical notice scan on SQLite and PostgreSQL 19 and preserved frozen recovery."
+++

# Frozen Team close notice lookup

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/close-notice-recovery-query`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/close-notice-recovery-query).

## Preregistration

Compare the full waiting delivery query at 459e17b47 with a source-index
bound on recent operator Messages. Keep the notice deadline and frozen
destination contract. Adopt the bound if it removes the scan of old rows,
preserves every ordered result, and improves the long-history timing beyond
the median absolute A/A difference on both backends. Use the historical
pending-only filter as a plan control, since it suppresses legitimate recovery.

Use the real baseline migrations and a synthetic fixture with a current
ordinary Message and up to 10,000 historical notice rows, half addressed
to the queried Node. Include a cohort with a frozen, suppressed notice
still within its deadline and an expired frozen notice in the history.
Run on one ARM64 macOS host with SQLite and a disposable PostgreSQL 19
container. Analyze the schema after seeding. Measure both pane-specific
and Node-wide reads. Use six warmups, 12 alternating same-version A/A
pairs and 24 alternating A/B pairs per cohort with no concurrent clients.
Measure warmed SQLite statement fetches and PostgreSQL execution time from
ANALYZE. Preserve plans, wall samples, and expected delivery IDs. Abort any
cohort with mismatched outputs or database errors.

## Conditions

A is 459e17b47bbbe86cdb3d35352932fc0a03eeea36 and B is
ccc7d1cd835867c583319f3f512305c67e3687bb. The plan control is A with
the legacy pending predicate applied only to the frozen destination
branch. See [the reproducer](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/close-notice-recovery-query/compare.ts).
Run it from the repository root with
`bun docs/experiments/storage/close-notice-recovery-query/compare.ts BACKEND HISTORY_ROWS COHORT OUTPUT_PREFIX`.
For PostgreSQL set `AZAMI_CLOSE_QUERY_FIXTURE` to a loopback URL for a
disposable PostgreSQL 19 database. The helper creates a private fixture
schema and removes it when finished.

The host was macOS 27.3 on an Apple M5 Pro with 18 logical CPUs and no CPU
pinning. SQLite 3.54.0 ran in the Bun 1.5.0 process. PostgreSQL 19.0 used
a Linux ARM64 Debian container in a two-vCPU VM with 3 GiB allocated and
`en_US.utf8` database collation. The one-minute host load moved from 6.73
to 7.23. Samples were sequential with one client. Other host activity
was not isolated, so the absolute times apply only to this run.

The fixture has two frozen addresses and one ordinary Message in
addition to the history rows. Both frozen addresses are expired in the
ordinary cohort. One frozen address is eligible for recovery in the
recovery cohort. Both scopes must return the same ordered rows and
values across A and B. For PostgreSQL the timed samples use literal
parameters to match custom-plan access paths, and one forced generic
plan per version and scope checks prepared execution. SQLite samples
time execution and row fetch from the same prepared statement. The
values do not include a remote CLI or a database connection.

## Results

| DB | Historical rows | Cohort | Scope | Before median (ms) | After median (ms) | A/A absolute difference median (ms) | Pending-filter plan control (ms) |
| --- | ---: | --- | --- | ---: | ---: | ---: | ---: |
| SQLite | 0 | Ordinary | Node | 0.0029 | 0.0030 | 0.0003 | 0.0038 |
| SQLite | 0 | Ordinary | Pane | 0.0039 | 0.0039 | 0.0002 | 0.0038 |
| SQLite | 10,000 | Ordinary | Node | 0.8980 | 0.0072 | 0.0082 | 0.0041 |
| SQLite | 10,000 | Ordinary | Pane | 0.9214 | 0.0109 | 0.0518 | 0.0057 |
| SQLite | 10,000 | Recovery | Node | 0.8406 | 0.0139 | 0.0066 | — |
| SQLite | 10,000 | Recovery | Pane | 0.8866 | 0.0144 | 0.0066 | — |
| PostgreSQL | 0 | Ordinary | Node | 0.1075 | 0.1035 | 0.0145 | 0.0965 |
| PostgreSQL | 0 | Ordinary | Pane | 0.0795 | 0.0800 | 0.0100 | 0.0855 |
| PostgreSQL | 10,000 | Ordinary | Node | 0.3670 | 0.0820 | 0.0195 | 0.0640 |
| PostgreSQL | 10,000 | Ordinary | Pane | 0.3095 | 0.0670 | 0.0215 | 0.0645 |
| PostgreSQL | 10,000 | Recovery | Node | 0.4015 | 0.0885 | 0.0245 | — |
| PostgreSQL | 10,000 | Recovery | Pane | 0.4285 | 0.1080 | 0.0160 | — |

All 12 scope/backend/fixture combinations completed with matching ordered
results, 12 A/A pairs and 24 A/B pairs per combination. The 8 ordinary
combinations also have 24 control/B pairs. With 10,000 historical rows,
SQLite changed the frozen lookup from a notice table scan to a search
of `azami_messages_source_rate` and an exact command lookup.
PostgreSQL dropped from filtering 10,002–10,003 notice rows and hitting
167 notice blocks to an index scan on the Message source range and no
notice table scan. The forced generic plans use a bitmap scan on
`azami_messages_source_rate`, with an exact notice lookup. The source-range
step hit 2–3 blocks. The small fixture still uses a trivial scan, with
differences within the ordinary A/A variation.

The pending-filter control shows the value of the now-inapplicable
partial index. On the long ordinary fixture, the candidate measured
3–5 µs more than the control on SQLite and 2.5–18 µs more on
PostgreSQL. That control omits the suppressed notice in the recovery
cohort. An earlier exploratory run before capturing generic plans had
the same access-path change. On its long ordinary fixture the node
median went from 0.7065 to 0.0047 ms on SQLite and from 0.353 to 0.074 ms on
PostgreSQL. Those exploratory raw samples were superseded by the final
captured runs. A smoke fixture that used a text value for a strict SQLite
BLOB failed before recording timing and was corrected to use bytes.

### Evidence

The [checksums](close-notice-recovery-query/SHA256SUMS) cover the script,
original TSV samples and gzip-compressed JSON plans. The ordinary and
recovery filenames identify the cohort and the history count. The
container and its disposable volume are removed after verification.

## Decision

Reuse `azami_messages_source_rate` for the short live notice interval
and join the notice by its exact command. Closure Messages have empty
source Team and Member fields, and their accepted time and notice deadline
use the same transaction time sample. The additional range therefore
retains every still-live frozen notice. Leave the exact notice deadline
and delivery state checks in place. No index or migration change is
needed.

An ordinary Message and a closure notice also use the same direct claim
and publication boundary for stock Claude. After the claim commits and
before publication, a disconnect can leave a delivery whose input is
unconfirmed. On reconnect the existing reference is offered for
reconciliation. The native worker refuses to resubmit a Message to
stock Claude in that case. An ordinary sender can see `unknown` in the
sent list when the registry has no live offer and there is no Receipt.
Team close shows receipt unconfirmed in the initial response, with no
later per-seat confirmation attached to that response. Keep the shared
delivery behavior. The source shows a scheduling window between COMMIT
and the synchronous stream publication check, with no intervening
network exchange or intentional wait. Its duration and event frequency
were not measured. A rejected channel send can provide definite evidence
of nonpublication to release that exact claim. A process crash after
commit still lacks that evidence.

## Revisit conditions

Repeat the same queries if an ordinary fixture grows in execution time
with old notices, a supported deployment stops using the source index
on long history, or a burst of recent operator Messages makes the
bounded lookup the dominant cost. For the delivery behavior, revisit
when the shared direct route has a reliable way to establish that an
offer never reached the Worker.
