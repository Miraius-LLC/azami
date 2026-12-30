+++
date = "2026-12-30"
topic = "storage"
trial_kind = "latency"
title = "Keep queued PostgreSQL writers out of the Ledger pool"
status = "Adopted"
reason = "With one held transaction and nine waiting writers, all seven baseline reads reached the 500 ms limit. After admission moved before checkout, all seven completed with a median of 2.640 ms and one connection occupied at the probe."
+++

# PostgreSQL Ledger writer admission

## Preregistration

Hold one production Ledger write transaction while nine more writers from
the same Storage attempt to enter. Let the writers run for 200 ms, then
read database time through the ordinary Ledger read transaction with a
500 ms deadline. Release the held writer and drain the queue after each
probe. Take seven samples per revision, with an idle control before each
contention sample. Adopt the candidate if every contended read completes
within the same deadline and every waiting writer finishes after release.

## Conditions

The target is `Storage::begin_ledger_write_with` and
`Storage::begin_ledger_read` in `packages/storage/src/ledger.rs`.
The product baseline is `a2d9ea0ebdb85d02a82e0c52c16303d46bf06137`.
The baseline probe revision was `71dabc13927dd598f2634b0ddbe85b96c0f743a1`. The candidate probe
revision was `fc98af1d180a7ade441ecbb057679271b03b6b38`.

Both runs used an arm64 macOS development host, a disposable PostgreSQL
19.0 service in a two-vCPU, 3 GiB VM, loopback transport, and the default
ten-connection pool. Tests used the unoptimized test profile. Shared
host activity was allowed. This is a controlled contention shape with
one Storage, no competing external writer, and a short, independent read.
The idle controls include the first connection warm-up in each cohort.

## Results

| Revision | Samples | Checkout at read start | Read completed by 500 ms | Read median | Largest read wait |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline | 7 | 10 | 0 | At least 500 ms | At least 500 ms |
| Candidate | 7 | 1 | 7 | 2.640 ms | 3.383 ms |

The baseline metric is right-censored. Idle control medians were 2.529 ms
and 1.317 ms, respectively. The candidate's maximum was also its
nearest-rank p95 with seven samples. The queued transactions completed
in both cohorts once released. The regression failed on the baseline
and passed on the candidate.

[Raw probe samples](postgres-writer-admission.tsv), SHA-256 `9cbdd00f9323d267c457115e24e040152fc5d449afeed4c7517723b4744a79aa`.

## Decision

Adopt the process-local PostgreSQL writer gate before connection
checkout. Retain the database writer lock for coordination across
independent Storage instances. The observed effect follows from leaving
the waiting writers outside the pool and is independent of absolute
database latency. The magnitude was measured on one host with one
disposable PostgreSQL service.

## Revisit conditions

Repeat this probe if multiple independent Storage instances become a
supported deployment pattern or if read-only requests can saturate the
pool without any waiting writer.
