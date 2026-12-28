+++
[[trials]]
date = "2026-12-29"
topic = "server"
trial_kind = "latency"
title = "Measure Member Show through a managed Worker during delivery sweeps"
status = "On hold"
reason = "The old build delayed four calls before Prepare by 8.43 to 8.80 seconds. The narrow Server removed that wait in the tested workload. No call reached the deadline."
revisit_when = "Use the same CLI and managed Worker with a connected generation, recording local lookup failures and each Prepare request when the ten-second deadline is reached."
anchor = "managed-member-show"

[[trials]]
date = "2026-12-29"
topic = "server"
trial_kind = "latency"
title = "Set up the managed Member Show fixture"
status = "Unmeasurable"
reason = "Initial attempts failed before a complete matched sample. Their exclusions and the repaired comparison are recorded."
anchor = "setup-attempts"
+++

# Managed Member Show during legacy delivery sweeps

## Preregistration

The question was whether the legacy notice sweep can delay Member Show
through a connected managed Worker, and whether changing just the Server
removes that delay. The pre-run plan specified six calls ten seconds apart
without a start Receipt and six with a start Receipt for each version pair.
A ten-second failure with the same Worker generation was the target. The
first Prepare arrival separated local delay from an HTTP wait. No gate was
held by the harness.

## Conditions

- The [preceding HTTP comparison](worker-dispatch-admission.md) supplies the
  PostgreSQL seed and the 300 microsecond client-to-database TCP relay. This
  trial uses the same 449 expired notices over three seats, 39 over four
  seats, four enrolled Nodes, a 30,000-Event Team, and disposable PostgreSQL
  19.0. The high-load Node is a real managed Worker parent and child.
  Three peers use fixture HTTP connections. The Herdr substitute presents
  25 high-load windows over a private Unix socket and starts no visible window.
- Both CLI and Worker child run the same build per pair. The Worker parent
  uses that revision's managed host from the integration test binary.
  Server uses that revision's API router, registry, dispatch, and Storage
  in a Server test process. The Rust test entry point is
  `workers::team_directory_tests::disconnect_trial::postgres_disconnect_trial`.
  The managed host fixture entry is `member_show_trial_managed_host`.
  The measured CLI invocation is `azami --json member show`.
- The fixture invokes the production dispatch loop once per sample and uses
  its candidate SELECT as the signal. The Receipt group submits a valid
  start Receipt through the managed parent's local Unix intake. It waits
  briefly for a Server Receipt arrival before invoking the CLI. A retry from
  the prior call can satisfy that signal and some calls reached Prepare
  before their new Receipt reached the Server. The raw HTTP trace records
  these cases. Each duration includes CLI process startup. No-response and
  connection-generation outcomes are kept with each sample.
- Measured code includes
  `2a69f579c:apps/azami/src/managed_worker.rs:2085` and `:2360`,
  and `2a69f579c:apps/server/src/workers.rs:2138`.
  `e6013402c` contains `5b124cd57`, which lets the managed host service
  lookups while a Receipt is pending.

- Server `2a69f579c10719b6ab171dbd91291527d8d2aeea` with local `2a69f579c10719b6ab171dbd91291527d8d2aeea`. The median added database round trip was 0.645 ms.
- Server `4cde0b3f6cdd526e8b5decd8c05fec9f90ea81be` with local `2a69f579c10719b6ab171dbd91291527d8d2aeea`. The median added database round trip was 0.579 ms.
- Server `4cde0b3f6cdd526e8b5decd8c05fec9f90ea81be` with local `e6013402c59cd669f01d6db4aec118197e040f7e`. The median added database round trip was 0.566 ms.
- Server `14e97ba1e9ec5375f46a26e9c3f31e88d4fb7cf9` with local `14e97ba1e9ec5375f46a26e9c3f31e88d4fb7cf9`. The median added database round trip was 0.542 ms.

No separate A/A block, alternate-order pairs, or tail percentiles were run.

## Results

<a id="managed-member-show"></a>

| Server | Worker and CLI | No Receipt (min / median / max, s) | Start Receipt (min / median / max, s) | Exit 7 |
| --- | --- | ---: | ---: | ---: |
| `2a69f579c` | `2a69f579c` | 0.118 / 0.124 / 0.349 | 0.124 / 8.571 / 8.901 | 0/12 |
| `4cde0b3f6` | `2a69f579c` | 0.115 / 0.119 / 0.322 | 0.141 / 0.157 / 0.192 | 0/12 |
| `4cde0b3f6` | `e6013402c` | 0.121 / 0.144 / 0.335 | 0.123 / 0.135 / 0.321 | 0/12 |
| `14e97ba1e` | `14e97ba1e` | 0.117 / 0.126 / 0.146 | 0.118 / 0.126 / 0.176 | 0/12 |

All 48 measured calls exited 0 and kept the same Worker connection
generation. Each completed with a Prepare and an Execute. Four old-build
calls overlapped a blocked Receipt and took 8.531–8.901 seconds. Their first
Prepare reached the Server after 8.432–8.798 seconds. The other two
Receipt-cohort calls started before their respective Receipt RPC had arrived.
All six Receipts were accepted by durable intake. The six long old-build
Receipt RPCs completed in 8.386–8.765 seconds, with the parent subsequently
retrying the same Receipt.

The old sweeps returned 449 candidates and attempted 898 updates affecting
zero rows per sweep. The later Servers returned zero candidates for the
same stored notices. The Server-only change reduced the Receipt-cohort
maximum to 0.192 seconds, with all first Prepare requests in that cohort
arriving within 66 ms.

[Public samples](managed-member-show-dispatch-delay.tsv) retain the timings,
outcomes and diagnostic fields without local paths. Their SHA-256 is
`ea8c33a5da9e18da3d3fa623825f81989a945cb1a9711987bdf0cb6dc571ecf3`. The original HTTP and
managed Worker journals, CLI output, and the test-only harness are retained
separately. Authorized readers can contact the maintainers with this record
and the applicable journal checksum.

| Original | SHA-256 |
| --- | --- |
| 2a69f579c / 2a69f579c request and sweep journal | `4569ad842fc8c72db8e415a51daf0421e7bd2ca6b80b579bbbc0c816a655364e` |
| 4cde0b3f6 / 2a69f579c request and sweep journal | `a71fbf96395e23777fc098c9f4be3135c7053d15d2d4181121cb3cd06e068382` |
| 4cde0b3f6 / e6013402c request and sweep journal | `ed2a23c4939baf77582a6cfcddaec0739bff5767f047acd2fb37704e0049966b` |
| 14e97ba1e / 14e97ba1e request and sweep journal | `70e2555e1e119b097d0f190b9b97ee4abef7dcc296dab279de326476b063ee08` |

The harness used an Apple Silicon macOS host with a disposable PostgreSQL VM.
No competing scheduled heavy experiment ran during an accepted group.
Host load, VM resource limits, and CPU ranges were not measured. The test
binary identities and version assignments are in the original journals.
The disposable databases and test processes were stopped after each group.


<a id="setup-attempts"></a>

### Setup attempts

One start failed to expose the Herdr socket through the managed local
endpoint. Warm-up ended with no caller context and no measured sample.
A second run confirmed six no-Receipt calls with the 449-row sweep but
failed before the Receipt cohort because the test harness had not attached
the Herdr host for receipt verification. A build attempt then failed on a
shadowed fixture variable. These attempts had exit 101 and were excluded
from the matched comparison. Their logs remain with the original evidence.

## Decision

Keep the earlier decision on the narrow Server change. In this workload
it removes the long Receipt-related local wait even with the old Worker.
The newer Worker contains the independent scheduling change, but there was
no seconds-long wait remaining in the Server-only pair to measure as an
additional improvement. These wall times depend on the database and host
scheduler. The production ten-second failure remains unconfirmed.

## Revisit conditions

Repeat the end-to-end invocation with the same seed and Worker held in the
same generation if production reports another ten-second Member Show.
Capture the Worker parent queue, Herdr lookup, the first Prepare arrival,
and every Prepare outcome. If Prepare is reached only near the deadline,
compare receipt overlap and local evidence. If multiple Prepare calls
return observation unavailable, compare the caller's observation revision
with the Server projection through the failure. Match the actual error
code and stage before calling the production timeout reproduced.
