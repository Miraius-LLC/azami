+++
[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Measure shared Formation entry for Message commands"
status = "On hold"
reason = "The command-path comparison is preregistered and awaits the candidate."
revisit_when = "Run the paired CLI comparison on the disposable matched-build fixture once the shared Message entry is available."
anchor = "results"
+++

# Message command latency through shared Formation entry

## Preregistration

Compare the CLI at baseline `ec282484` with the shared-entry candidate
on a disposable matching-build Server, Worker, Herdr fixture, and
PostgreSQL ledger. Record the candidate revision, binary digests, OS,
CPU, toolchain, build profile, limits, cache state and competing load
when sampling. Use optimized builds with warmed server and database
caches and one isolated CLI invocation at a time.

Seed one source and one recipient with stable active seats and a retained
Message. Alternate exact `message read MESSAGE-ID`, source
`message write --team TEAM-ID --command-id COMMAND-ID </dev/null` and
`message write member --member MEMBER-ID` with fixed synthetic stdin.
Use a fresh command per send, reset fixture counters outside each sample
and retain the payload digest plus fixture setup steps. Compare exit
status, endpoint IDs, payload digest and notice state. Normalize only
newly minted IDs and timestamps. Keep bodies and credentials out of logs.

Count connector establishments and application RPCs separately,
including negotiation. Require one connection and two RPCs per healthy
candidate invocation and retain the recovery and authority tests on
SQLite and PostgreSQL. Record wall time separately. Use three warm-ups
and twelve alternating pairs per action for baseline A/A and A/B, with
a 15-minute sampling budget after setup. Report median and descriptive
p95. Claim a time improvement only if the paired median improvement
exceeds baseline A/A spread. Preserve failed or interrupted samples with
their reason and stop on any output or authorization discrepancy.

## Conditions

Target entry point is `apps/azami/src/team_messages.rs:22`.
Candidate and machine conditions will be recorded at execution.

## Results

Not measured. See the [prior latency trial](live-read-latency.md#results)
for the earlier measurement, which is separate from this comparison.

## Decision

Pending the candidate and comparison. Keep publishable raw counts, elapsed
samples and their SHA-256 with the result.

## Revisit conditions

Repeat the same fixture and pairing when both command routes are available.
