+++
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
title = "Measure TCP_NODELAY on routine HTTPS reads"
status = "On hold"
reason = "The isolated HTTPS reads shed one or two 40 ms waits. The rollout-path comparison is pending."
revisit_when = "Validate the same read matrix on the deployed path before treating the isolated result as an operational latency improvement."
+++

# TCP_NODELAY on routine HTTPS reads

## Preregistration

Compare baseline `3d772b61`, which includes the committed-history changes
in `8be22407`, and candidate `b297aaf5`. The previous latency study
(`549476e9`) found a roughly 40 ms phase on isolated short HTTPS reads.
Keep all request, authorization, TLS verification, and Delivery semantics
the same. Set TCP_NODELAY at the shared client connector and inside the
API TLS acceptor. Keep the public health listener and plain HTTP API
listener outside the Server socket change.

Run Member list (explicit Team), Member show (implicit Team), Task list
(explicit Team), and Team list (Coordinator). Use the real release CLI,
Server, Worker, and Herdr, a single Team with synthetic observed panes,
and a fresh PostgreSQL 19 cluster in each arm. Use a private test CA with
the normal Azami trust import path. The Task inbox is empty to keep
delivery state from changing the timed responses.

Run A1, B1, B2, A2 in the shared test slot. Take two warm-ups and 12 timed
invocations per operation per arm. Rotate the operation order and report
all attempts. Use the A1–A2 comparison to bound ordinary median and tail
variation. Report p50 and nearest-rank p95 for each arm and pooled
version. Compare normalized responses, exit codes, and eligible read
scopes. Report tail observations without assigning causes to timing gaps
that do not carry evidence.

Use Linux user and network namespaces with only loopback enabled. Count
outgoing packet records, once per packet, on the CLI-to-API IPv4 TCP flow
identified by its opening SYN. Count both directions, separate
payload-bearing packets from control packets, and retain TCP payload
bytes and timing metadata. PostgreSQL, health, Herdr, and the long-lived
Worker connection are excluded. These are loopback capture records under
the kernel's segmentation and aggregation rules, not a WAN frame count.
Record command timestamps and query durations from the disposable
PostgreSQL cluster to inspect outliers. Never collect message contents,
TLS keys or production traffic in the evidence.

## Conditions

Linux x86-64 shared development host, Rust 1.100.1 release profile,
PostgreSQL 19.0, Herdr 0.9.5, and certificate-verified loopback
HTTPS. All traffic stayed inside each fixture's fresh network namespace.
No resource affinity or CPU isolation was used. One-minute host load
during timed samples was 5.15–5.88. Both binaries reused the repository
lockfile. The isolation used an empty inbox and one small Team rather
than a copy of the deployed Ledger.

| Binary | SHA-256 |
| --- | --- |
| Baseline | `bffa49313a8031cd5478250ac77540194942074c52e3d968990f882a1de04628` |
| Candidate | `6c4cb7063163734ee3fd32252bb69275d521955783f793a12a39d574020639ee` |

A preliminary baseline smoke exercised all four commands and verified
that each packet could be counted once with its outbound marker. It
ran outside the timed comparison and had no samples in the final
table. Packet timestamps use the kernel receive timestamp for outgoing
loopback records. The per-command window starts at subprocess launch
and includes up to 20 ms after exit for eligible teardown packets.
Application payloads, addresses, and TCP sequence values are absent
from the retained evidence.

## Results

All 192 measured reads and 32 warm-ups exited zero. One new API TCP
connection was identified for every invocation. Normalized responses
were stable within each independent fixture. Member list and Task list
also had identical normalized output digests across all four fixtures.
Member show and Team list carry fixture-specific data, so their digests
are compared within each fixture.

| Operation | Baseline p50 / p95 (ms) | Candidate p50 / p95 (ms) | Total packets p50 | Data packets p50 | TCP payload bytes p50 |
| --- | --- | --- | --- | --- | --- |
| Member list | 51.21 / 52.66 | 10.42 / 11.64 | 27 → 29 | 18 → 19 | 3,436 → 3,436 |
| Member show | 92.66 / 94.71 | 11.09 / 13.49 | 30 → 31 | 19 → 20 | 3,658 → 3,657.5 |
| Task list | 51.42 / 54.09 | 10.60 / 12.87 | 27 → 29 | 18 → 19 | 3,301 → 3,300.5 |
| Team list | 51.59 / 54.98 | 10.76 / 12.97 | 27 → 29 | 18 → 19 | 3,363 → 3,363 |

Each pooled cell has 24 samples, so nearest-rank p95 is the
23rd value. Individual arms of 12 samples use the maximum as
nearest-rank p95. A1 and A2 wall medians were within 0.86 ms for
each operation. Both candidates lowered the median for each
operation compared with both baselines. Peak timing varied even
between baseline arms.

Without NODELAY, the largest median payload interval was 40.48–40.65 ms,
depending on the operation. With NODELAY it was 1.10–1.59 ms.
The baseline Member show trace around its pooled p95 had two
payload gaps. A Server ACK arrived 40.69 ms after the small previous
client payload, with the next client payload immediately following.
Later a client ACK arrived 41.04 ms after a Server payload, with
the next Server payload immediately following. This packet ordering
and the change under NODELAY support the Nagle and delayed ACK
interaction. The trace has no duplicate payload sequence in any
of the 192 measured connections.

The remaining high candidate tail samples were different. Two B2
commands took 112.64 and 113.47 ms. The first observed IPv4 SYN
was 105.55 and 107.24 ms after command launch. The largest
payload gaps afterwards were 1.74 and 1.46 ms and the longest
recorded fixture SQL durations were 0.219 and 0.073 ms. Another
outlier of 34.54 ms had 28.43 ms before SYN. The TCP option
does not explain these pre-connect intervals. This capture did not
separate CLI startup, scheduling, local authority observation, and
name/address selection before the IPv4 connection. The previous
experiment did not capture packets and its particular tail samples
cannot be classified retrospectively.

[Raw numeric evidence](fixtures/tcp-nodelay-routine-reads/) includes
each timed command, packet timestamps and lengths, the longest
concurrent logged database duration, and the per-arm summaries.
Database log timestamps have millisecond resolution; the recorded
durations are a cross-check for a long query in the command window,
not proof that every logged event belonged to that RPC.

## Decision

The product patch is suitable for review and the before/after
measurement on the deployed path. The fixture shows 41–82 ms less
median latency and one or two additional loopback TCP packets per
command. The shared client connector covers Worker connections too.
The TLS acceptor sets the option on the accepted TCP stream before
TLS. No new application requests or changes to authentication,
redirect handling, or Delivery logic are involved. The deployed
benefit and packet cost depend on where TLS terminates, the workload
and the operating systems.

## Revisit conditions

Repeat with the same authorized read scopes and the same deployed
path before and after installing the candidate. Keep percentile
sample counts and operational load together. If the pre-SYN tail
recurs, correlate the CLI authority observation and local scheduling
within that interval before changing another stage. Establish the
remaining authenticated request overhead before proposing a
single-request protocol.

## Verification

Both release builds and the packet fixture exited zero. Candidate
client and Server library tests passed with 67 and 109 successes.
The standard opt-in client microbenchmark and ten PostgreSQL CI
library cases were ignored by that test command. The HTTPS fixture
above used PostgreSQL 19 separately. Neither production nor a
workspace-wide check was part of this run.
