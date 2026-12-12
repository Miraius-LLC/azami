+++
[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "Live Formation replacement timing"
status = "On hold"
reason = "The Ledger and connection evidence verify continuity. Timing covers deployment and backup and does not establish a comparative speedup."
anchor = "trial-live-replacement"
revisit_when = "Repeat the same live Run inputs with a matched backup, stop-to-readiness and reconnect probes. Preregister the timing budget and A/A spread before comparing variants, and require unchanged Ledger evidence and automatic reconnect."

[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "Live Report retry timing"
status = "On hold"
reason = "The initial submission returned Unavailable during outage. This trial does not observe a lost reply after a committed Report or compare recovery latency."
anchor = "trial-live-report-retry"
revisit_when = "Use the same seated identity path, stdin body and command ID with a fixed deadline. Measure from the client on a monotonic clock and separate pre-commit Unavailable from a lost post-commit reply. Preregister the latency threshold and require one durable Report in each arm."
+++

# Live Formation with server replacement

On December 12, 2026, a coordinator agent assigned two implementation
tasks to agents on Linux and macOS through a central Azami server. The
coordinator read their reports and closed both Assignments after a live
server replacement. The Operator ended the Run.

## Trial records

The trial statuses below concern timing. The functional outcomes are recorded independently in the corresponding evidence sections.

| Method and decision | Target (file:line) | Baseline and candidate | Machine conditions | Results and comparison | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-live-replacement"></a> 12 Dec 2026 — Live Formation replacement timing — **On hold** | `apps/server/src/lib.rs:325`; `apps/worker/src/connection.rs:988` at the replacement revision. | Server `1bfe00ec` → `9233f6dc`; Worker and CLI `9233f6dc` throughout. Image digest for this Run: Not measured. | Linux amd64 VM, PostgreSQL 19, direct TLS, Linux and macOS Workers. CPU assignment and competing load: No machine conditions recorded. | One observed swap: 9.00 s stop-to-readiness including backup; Worker disconnections 6.452 s (Linux), 6.053 s (macOS). Single assign-to-Receipt observations: 2.70 s and 1.14 s; treat cross-host intervals as approximate because the clock offset was not measured. A/A and paired A/B: Not measured. | The Ledger and connection evidence verify continuity. Timing covers deployment and backup and does not establish a comparative speedup. | Yes for this reference timing; VM, backup, database and network paths are included. | Public [replacement observations](#server-replacement). Raw timing journal SHA-256: Not measured. | Repeat the same live Run inputs with a matched backup, stop-to-readiness and reconnect probes. Preregister the timing budget and A/A spread before comparing variants, and require unchanged Ledger evidence and automatic reconnect. |
| <a id="trial-live-report-retry"></a> 12 Dec 2026 — Live Report retry timing — **On hold** | `packages/client/src/lib.rs:1394` (Member Report retry) and `apps/server/src/run_commands.rs:496` (SubmitReport), source entry points at `9233f6dc`. | Same container before/after. Recorded image digest `d7ff7f722a211231a891a48f2cf7e88f9f5efaae58936abd285ded9509b33efe`; source commit for that digest and CLI build: Not measured. | Linux server, PostgreSQL 19, TLS/HTTP/2; isolated macOS Worker; separate clocks without offset calibration. CPU assignment and competing load: No machine conditions recorded. | One swap, 7.209 s stop-to-readiness including PostgreSQL backup; one automatic retry yielded one saved Report. A/A and paired A/B: Not measured. | The initial submission returned Unavailable during outage. This trial does not observe a lost reply after a committed Report or compare recovery latency. | Yes for placement and observed wall time; the clocks are not calibrated for cross-host subtraction. | Public [retry observations](#report-retry-during-a-live-replacement). Image digest is a deployment identifier; raw timing journal SHA-256: Not measured. | Use the same seated identity path, stdin body and command ID with a fixed deadline. Measure from the client on a monotonic clock and separate pre-commit Unavailable from a lost post-commit reply. Preregister the latency threshold and require one durable Report in each arm. |

## Configuration

The server ran in a Linux amd64 VM with a PostgreSQL 19 Ledger and
direct TLS. Both Workers and test CLI builds used `9233f6dc`. The
server started at `1bfe00ec` and moved to `9233f6dc` during the Run.
Both Workers used their own registration, receipt socket, and Herdr
session. The Linux coordinator and Member shared an isolated provider
profile. The macOS Member used its existing Codex login with hooks
installed for the disposable repository.

The coordinator used Claude Code with default permissions and a
fixture CLI on its `PATH`. The Linux Member used Claude Code with
`bypassPermissions` and a session-only `crossSessionInbound: accept`
setting. The macOS Member used Codex. Each Member started from the same
Git commit and changed two separate files in its own checkout. The
coordinator received the Run ID, Member IDs, task descriptions, and the
CLI entry point. It used `--help` to find the available operations.

## Outcome and timings

The Operator started the Run and seated all three agents. The coordinator
issued both Assignments through the CLI. Each Member implemented its task,
ran the standard-library unit tests, committed its two files, and submitted
one result report. Each Member transcript contained one input for its
Delivery. Each Delivery produced one `turn_started` Receipt from
`agent_hook`.

| Implementation | Checks | Assign call to Receipt | Receipt to report confirmation | Report confirmation to close confirmation |
| --- | --- | ---: | ---: | ---: |
| Normalize label case and whitespace in Python | 6 unit tests passed | 2.70 s | 35.05 s | 9 min 8.69 s |
| Split a length into bounded half-open ranges in Python | 6 unit tests passed | 1.14 s | 44.39 s | 9 min 23.79 s |

These are single wall-clock observations. The assign calls are timed
from the coordinator's transcript, the Receipts from the server Ledger,
and the report and close confirmations from the respective CLI results.
The confirmations for the macOS Member came from a separate host.
Clock offsets between hosts were not measured, so cross-host intervals
are approximate. The final column includes the replacement, the pause
before resuming the coordinator, and its permission prompts. Preparation
and seating were outside those intervals. The Operator confirmed Run end
23.52 s after the second close confirmation.
The final status showed the Run ended, zero open Assignments, zero pending
Deliveries, and the original two Receipts. An independent fixture check
confirmed the file scope of both commits and reran both sets of six tests.

## Server replacement

The coordinator paused before closing either Assignment. The VM
replacement reached readiness 9.00 s after the stop request, including
backup. The VM-side comparison across the switch found the same
18 Events and 29 Ledger rows for this Run. The CLI showed Ledger sequence 131,
two open Assignments, and both Receipts after readiness.

The Worker connection logs recorded 6.452 s of disconnection on Linux
and 6.053 s on macOS from connection loss to reconnect. Both Workers
reconnected without intervention, and all three panes returned to
`current`. Both reports in that Run were saved before the stop request.

## Report retry during a live replacement

A separate Run on December 12, 2026 used the live Linux server with
direct TLS over HTTP/2 and PostgreSQL 19. An isolated macOS Worker and
fixture provider supplied the seated Member identity. The fixture
[used the documented Report recovery path](../../conventions/cli.md#report-recovery)
with one CLI process, a fixed body on standard input, and a 180-second
client deadline that included coordination. The probe recorded the
SubmitReport call and reply boundaries. It held the first call after
handshake until the client observed the listener become unavailable.

| Observation | Evidence |
| --- | --- |
| Identity | Run `run:retry-p2-2139b6a27391`, command `retry-p2-2139b6a27391-report`, Report `report:retry-p2-2139b6a27391-report` |
| Stop and backup | Stop requested 04:47:36.702 UTC. Docker stop exited 0 at 04:47:36.804. The operator confirmed the container stopped at 04:47:37.383 and the PostgreSQL backup exited 0. |
| Replacement | The same container started at 04:47:40.837 UTC with image digest `sha256:d7ff7f722a211231a891a48f2cf7e88f9f5efaae58936abd285ded9509b33efe`. The readiness check passed at 04:47:43.911, 7.209 s after the stop request. |
| First SubmitReport | The client observed the outage at 04:47:36.817131 UTC. The RPC call began at 04:47:36.822527 and returned `Unavailable` at 04:47:36.827983. |
| Automatic retry | The same CLI process called SubmitReport with the original command ID at 04:47:43.650456 UTC, then received a successful reply at 04:47:43.724205 and exited 0. |
| Durable result | The server-side query filtered by Run and command ID found one Event of type `assignment_reported` at sequence 142, with `occurred_at` 04:47:43.706 UTC. The CLI history also contained one matching Report. |
| Cleanup | The coordinator accepted the Result and closed the Assignment. The Operator ended the Run and revoked the fixture Worker. A separate status read confirmed the Run ended with zero open Assignments and zero pending Deliveries. |

The client and server timestamps came from separate clocks. Their
offset was not measured. The successful retry used the restarted
server and returned before the operator's successful readiness probe
was recorded. This was one observed replacement.

For the case where SubmitReport commits before its response is lost,
see the [scripted CLI recovery fixture](../server/report-recovery-deadline.md#lost-response-after-a-committed-report).
Its terminal HTTP 504 and client-side deadline were each injected after
a prior commit. The live replacement recorded here observed
`Unavailable` on the initial submission during the outage.

## Human intervention and CLI guidance

A person signed in to the isolated Claude Code profile and confirmed
trust for the coordinator's repository and the disposable Codex
repository. The Linux Member shared the isolated login. The fixture
operator corrected launch environment variables and relaunched test
processes when the expected CLI path or session identity was missing.
The Operator performed the planned Run start and end.

The permission log captured seven coordinator shell prompts: one
declined compound status check before replacement and six one-time
approvals afterward. The approvals covered two help calls, two Report
reads, and two Assignment closures. Earlier help and Assignment calls
appear only in the transcript, so the log does not establish a complete
count for setup or dispatch.

The declined status check omitted `--as-member`. After guidance to
select the Member explicitly, the coordinator issued both Assignments.
After replacement it used the fixture's configured `azami` executable
to read and close them.

The trial identified several places where the CLI could guide a new
coordinator more clearly. A Member status example could make
`--as-member` easier to find. The assignment help could show how
`--summary` carries the work description and repeated `--acceptance`
flags carry the completion conditions. A command ID example and
consistent argument labels would help callers reuse IDs when needed.
The coordinator found report readback under `assign reports` after
checking the assignment help.
