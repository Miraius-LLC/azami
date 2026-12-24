+++
[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Measure shared Formation entry for Message commands"
status = "Adopted"
reason = "All three reads used one connection and two RPCs instead of three and six. Only the lookup timing improvement cleared the baseline A/A spread."
anchor = "results"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Start the initial Message shared-entry database fixture"
status = "Stopped"
reason = "A client-only PostgreSQL installation and an unrelocated Server bottle both failed before the disposable cluster started. No timed sample ran."
revisit_when = "Retry with a working relocated PostgreSQL 19 Server and compatible client on the same loopback fixture."
anchor = "stopped-fixture"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Measure shared Formation entry for new Message sends"
status = "Adopted"
reason = "Healthy sends used one connection and two RPCs instead of four and seven. Local timing was within the baseline A/A spread."
anchor = "send-comparison-results"
+++

# Message command latency through shared Formation entry

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/message-shared-entry`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/message-shared-entry).

## Preregistration

Compare the CLI at baseline `3ca66512` with the shared-entry candidate
on a disposable matching-build Server, Worker, Herdr fixture, and
PostgreSQL ledger. Record the candidate revision, binary digests, OS,
CPU, toolchain, build profile, limits, cache state and competing load
when sampling. Use optimized builds with warmed server and database
caches and one isolated CLI invocation at a time. Both revisions include
the Message storage snapshot and notice scan change. This isolates the
CLI entry change. The earlier command census at `ec282484` supplies a
larger-history reference, not the comparator for these paired timings.

Seed one source and one recipient with stable active seats and a retained
Message. Alternate inbox `message read`, exact `message read MESSAGE-ID`, source
`message write --team TEAM-ID --command-id COMMAND-ID </dev/null`.
Set up the retained Message outside sampling. Reset fixture counters
outside each sample and retain a body digest and setup steps. Reuse the
shared-entry compatibility proxy and isolated CLI HOME with a two-seat,
one-Message fixture. Compare exit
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
New sends are setup only for this stage. Register their own comparison
if they move to shared entry.

## Conditions

Target entry point is `apps/azami/src/team_messages.rs:22`.
The paired run compared the baseline archive `3ca66512` with candidate
`1a31d73c`. Both used optimized Rust 1.100.1 builds, macOS 27.3 on an
18-logical-CPU arm64 shared host, and PostgreSQL 19.0 over loopback.
Each fixture ran its own Server and Worker, using a synthetic Herdr
provider and an isolated CLI HOME. Each had two seats and one Message.
One-minute host load was 45.33 before and 41.44 after the run. The
shared resource queue admitted the run without waiting. No quiet window
was used. Treat the latency figures as machine-dependent.

The baseline binary's SHA-256 was
`449df3fb16cdcbc38034ce6cd661b03b3f4e519d47a5298b00e5d53713fbdfc2`.
The candidate binary's SHA-256 was
`48a661e51ffd2d3b305721ae560265eaa10224b84bd19a927211dbd6fde8d220`.
The synthetic body is defined by `MESSAGE_BODY` in the
[test fixture](../../../apps/azami/tests/shared_entry_compat.rs). Its
SHA-256 is
`1c18bada83f246904ee78bb5d64695afecbf8a4313605f21a437ac9606c94031`.

### Stopped fixture

The first PostgreSQL launch used an installation that supplied `initdb`
but had no adjacent `postgres` binary. A second attempt used an
unrelocated bottle and failed dynamic library loading. No timed samples
were attempted in either run. A relocated 19.0 Server and the compatible
client on PATH resolved both failures.

### Reproduce the comparison

Provide a PostgreSQL 19 server bin directory through `AZAMI_TEST_PG_BIN`
and a compatible `psql` on PATH. Use the shared resource queue for the
build and trial. The [runner](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/message-shared-entry/postgres.sh)
owns and stops its temporary loopback cluster and both databases. The
test uses the baseline archive's compilation and the candidate test's
matching release binary. The timer includes the CLI process and fixture
JSON decoding. The proxy counts HTTP connections carrying RPCs and
counts the handshake as an RPC.

```sh
mkdir -p target/message-baseline-src target/message-baseline-bin
git archive 3ca66512 | tar -x -C target/message-baseline-src
baseline_target="$PWD/target"
run-heavy-check -- sh -c '
    cd target/message-baseline-src
    CARGO_TARGET_DIR="$1" cargo build --locked --release -p azami &&
        cp "$1/release/azami" "$1/message-baseline-bin/azami"
' baseline "$baseline_target"
AZAMI_TEST_MESSAGE_BASELINE="$PWD/target/message-baseline-bin/azami" \
    run-heavy-check -- sh docs/experiments/storage/fixtures/message-shared-entry/postgres.sh \
        cargo test --locked --release -p azami --test shared_entry_compat \
        postgres_message_reads_and_lookup_use_shared_entry -- --ignored --nocapture
```

## Results

There were 18 warm-ups, 72 A/A samples and 72 A/B samples. All exited
successfully. Every baseline invocation used three successful
connections and six RPCs. Every candidate invocation used one
connection and two RPCs. The fixture checked the same endpoints and
synthetic body and compared lookup notice state within each pair.

| Command | Baseline median / p95 (ms) | Candidate median / p95 (ms) | Paired median saved (ms) | Max absolute A/A pair difference (ms) |
| --- | ---: | ---: | ---: | ---: |
| Inbox | 14.86 / 15.95 | 10.72 / 11.67 | 3.87 | 4.19 |
| Exact Message ID | 14.59 / 15.59 | 11.23 / 12.69 | 3.66 | 4.19 |
| Command ID lookup | 14.97 / 16.59 | 11.20 / 12.33 | 3.95 | 2.45 |

There are 12 pairs per form. The p95 is the sample maximum and is
descriptive. The [raw samples](fixtures/message-shared-entry/samples.csv)
and their [checksums](fixtures/message-shared-entry/SHA256SUMS) retain
each exit and measurement. The trial stopped both Servers and Workers
and stopped and removed the temporary PostgreSQL cluster.

## Decision

Use shared entry for the three measured forms. Each meets the connection
and RPC target. Only lookup crossed the observed A/A spread. The inbox
and exact-read samples moved in the same direction, with timing
inconclusive against that gate. The comparison does not measure fresh
sends, native notice latency or the cost of scanning larger Team histories.

## Revisit conditions

Preregister a separate comparison for fresh sends. Repeat the paired
read trial with the same commands and a larger fixture before attributing
history-dependent latency to client transport.

## Send comparison preregistration

Use the same paired fixture and an optimized baseline at `1ed0d8f9`,
the merge of the snapshot integration into the read candidate. Compare a new same-Team
send with the same sender, destination and synthetic body. Each sample
gets a fresh Command ID. Match the recorded sender and recipient, verify
one additional Message per invocation and finish below the sender and
recipient quotas. Count successful connections and API requests. Require
four connections and seven RPCs on the baseline and one connection and two
RPCs on the candidate. Report wall time and characterize ordinary variation
using separate A/A and A/B pairs. Use one warm-up pair, two A/A and three
A/B pairs, alternating order. This bounds the baseline to eight notices
for one recipient. Keep failures and stop on a contract discrepancy.
Only connection and RPC counts are adoption criteria for this stage.

## Send comparison results

On 2026-12-16, the completed send trial compared `1ed0d8f9` with
`8f406543` using the same optimized Rust 1.100.1, macOS 27.3 arm64 and
PostgreSQL 19.0 loopback setup as the read comparison. The shared queue
admitted the trial without waiting. One-minute load was 14.04 before
and 17.96 after. No quiet window was used. The baseline and candidate
binary SHA-256 values were, respectively,
`601c440cd67203371188824d6d299cbc15b2a4ad53c3fbaad012c5130f0343cb`
and `4d358caa6322c77e7c3af3bdca39a583db45bca26ec4325fc61d978ebfdfe2a1`.

All 12 invocations exited successfully and each recorded exactly one
Message with a pending notice. The proxy counted four connections and
seven RPCs for every baseline invocation and one connection and two
RPCs for every candidate invocation. In the three A/B pairs, median
wall time was 13.991 ms on the baseline and 10.489 ms on the candidate.
The paired median saving was 1.403 ms. The maximum absolute A/A
difference was 2.077 ms. The timing change is inconclusive on this
fixture. These samples do not measure native notice delivery or
network latency between machines.

Adopt shared entry for new Message sends based on the connection and
RPC counts. See the [raw send samples](fixtures/message-shared-entry/send-samples.csv)
and their [checksums](fixtures/message-shared-entry/SHA256SUMS).

### Reproduce the send comparison

Follow the read comparison procedure using baseline archive `1ed0d8f9`.
For the archived build, use a trusted checkout configuration or invoke
the pinned Cargo and Rust compiler directly. The first baseline build
attempt stopped at the untrusted archive configuration. It produced no
timed sample and was repeated with the pinned compiler.

```sh
AZAMI_TEST_MESSAGE_SEND_BASELINE="$PWD/target/message-send-baseline-bin/azami" \
    run-heavy-check -- sh docs/experiments/storage/fixtures/message-shared-entry/postgres.sh \
        cargo test --locked --release -p azami --test shared_entry_compat \
        postgres_message_write_recovers_pre_dispatch_gate_and_uncertain_submit -- --ignored --nocapture
```
