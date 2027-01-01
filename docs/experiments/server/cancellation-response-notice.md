+++
date = "2027-01-01"
topic = "server"
trial_kind = "latency"
title = "Assemble only the canceled Task's notice"
status = "Adopted"
reason = "A cancellation response assembles one notice instead of every notice in the Team. With 65 to 89 notices, the median lookup fell from about 53 to 1.6 microseconds. Command latency did not change measurably."
+++

# Assemble only the canceled Task's notice

## Preregistration

After committing a cancellation, `cancel_task_with_authority`
(`apps/server/src/run_commands.rs:1369`) assembled and sorted every
cancellation notice in the Team to return one. The candidate looks up
that Task's notice and assembles only it. A Task can register at most one
notice, so the lookup is unambiguous.

Each sample times one cancellation through that function and then 50
lookups on the resulting Team. The fixture starts with 64 canceled Tasks
and cancels one more per pair, so a lookup sees 65 to 89 notices. Collect
25 A/A and 25 A/B pairs per database, alternating the order in each pair.
Each arm has its own identically seeded database and a fresh process per
sample. Adopt if the number of assembled notices falls to one and the
median lookup is at least twice as fast, outside the A/A spread. Claim a
command saving only if its A/B median exceeds the A/A difference and
spread. Keep failed samples and stop on the first one. The p95 of 25
samples is descriptive.

## Conditions

The baseline is `549804fd2` with the same test-only counter and the
assembly moved into a shared function. The candidate is the commit that
adds this record. Both are debug Rust test binaries (rustc 1.101.0), run
one at a time on a shared Apple M1 Max with macOS 27.3. The one-minute
load was 7.33 at the start and 8.40 at the end. SQLite used local files.
PostgreSQL 19.0 ran in a disposable ARM64 guest with two CPUs and 3 GiB of
RAM. Per-core use was not recorded. The binary SHA-256 values were
`dbedbf08331e8d1f0c833760008041a15e9b908da6fe046b327fda2552fd224c` (baseline) and
`b022715335a0eeac4a13171446b8695b3c8118a12c13ab24cea2c98e51863796` (candidate).

The timed [probe](fixtures/cancellation-response-notice/probe.patch)
applies to the candidate. The count check stays in the test suite:

```sh
cargo test --locked -p azami-server --lib cancel_task_projects_only_the_canceled_task_notice
```

Add `-- --ignored` and the [disposable PostgreSQL
setup](../../development.md#continuous-integration) for PostgreSQL.

## Results

All 200 samples completed and returned the expected notice.

| Database | Cohort | Lookup p50 / p95, first arm (µs) | Lookup p50 / p95, second arm (µs) | Paired lookup saving p50 (µs) | Notices assembled |
| --- | --- | ---: | ---: | ---: | --- |
| SQLite | A/A | 55.578 / 62.840 | 53.845 / 62.281 | 0.448 | 65–89 in both |
| SQLite | A/B | 53.278 / 60.756 | 1.500 / 2.112 | 52.174 | 65–89 → 1 |
| PostgreSQL 19 | A/A | 53.981 / 62.667 | 53.781 / 60.677 | 0.778 | 65–89 in both |
| PostgreSQL 19 | A/B | 53.595 / 62.212 | 1.636 / 2.499 | 52.533 | 65–89 → 1 |

| Database | Cohort | Command p50, first arm (ms) | Command p50, second arm (ms) | Paired saving p50 (ms) | Pairs faster |
| --- | --- | ---: | ---: | ---: | ---: |
| SQLite | A/A | 7.573 | 7.477 | 0.096 | 15 of 25 |
| SQLite | A/B | 7.132 | 7.026 | 0.118 | 14 of 25 |
| PostgreSQL 19 | A/A | 20.229 | 19.867 | 0.230 | 14 of 25 |
| PostgreSQL 19 | A/B | 19.330 | 19.098 | 0.352 | 16 of 25 |

Before the change, a Team with 32 notices failed the count check on both
databases:

```text
cancellation notice summaries assembled for cancel_task_with_authority
  left: 32
 right: 1
```

[Raw samples](fixtures/cancellation-response-notice/samples.tsv) SHA-256
`43ae9526eeca9744fbfeec70715e678d4ff3738cb087c0b2241a7dc2dc706fce`.

## Decision

Adopt the single lookup. Its cost no longer includes assembling or
sorting other notices. The saving is about 0.05 ms per cancellation in a
debug build, within the command's own variation, so this is not a command
latency claim. The single and sorted reads share one assembly function,
and a domain test compares every entry across pending, deferred,
unsupported, and received notices. The count does not depend on the
machine. The times do.

## Revisit conditions

Repeat if a Task can own more than one cancellation notice, or if the
response needs facts about other notices.
