+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Reuse the Codex queue capability in a running Worker"
status = "In progress"
reason = "Qualification is pending."
revisit_when = "Compare matched warm direct Messages to the same verified stock Codex fixture, including process and RPC counts."
+++

# Codex queue capability probes

## Preregistration

The baseline is `f0ca1c9a`. Change only the Worker's executable capability
probe in `apps/worker/src/delivery.rs`. The probe currently runs
`codex queue --help` and requires successful exit with both `--thread` and
`--message` in UTF-8 output. Keep the provider and window checks, input
attempt, content, and receipt semantics. Keep the saved-environment service
diagnostic independent from the running Worker.

Use one PostgreSQL 19 container on loopback and a synthetic, seated, busy
stock Codex target. Keep the Server, sender CLI, fresh Ledger per cohort,
terminal observation, load, build profile, toolchain, fixture and 20
sequential unique Messages fixed. Change the Worker executable only.
Use one warm-up Message per cohort, then 20 samples. Run A/A, A/B, and B/A in
that order, with a fresh Worker for each side. A sample starts immediately
before the seated `message write`; record send exit and complete receipt of
the input by the fake Codex separately. Count Codex child modes, Codex
request/reply pairs, and attributed Server requests separately. Record
warm p50, p95 and p99 in milliseconds and describe the tails as descriptive.

Adopt if a known, unchanged native executable drops the warm help process
count from one per Delivery to zero, both sides deliver the exact body
once to the same conversation, and the input path and attributed RPC
counts agree. Claim a wall-time gain only if the matched median gain
exceeds the median absolute A/A paired difference. Reject a miss or duplicate
and stop on an unexpected route, failure, or uncontrolled resource
contention. Record all exclusions and preserve the observations.

## Conditions

Pending.

## Results

Pending.

## Decision

In progress.

## Revisit conditions

Use the same seated Message, Worker and PostgreSQL fixture with 20 samples
per side to recheck process savings and latency after changes to the route.
