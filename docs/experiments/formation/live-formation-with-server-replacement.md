# Live Formation with server replacement

On December 12, 2026, a coordinator agent assigned two implementation
tasks to agents on Linux and macOS through a central azami server. The
coordinator read their reports and closed both Assignments after a live
server replacement. The Operator ended the Run.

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
`current`. Both reports were saved before the stop request. Report
recovery across replacement with the same command ID remains unverified
in this exercise. See the [Report recovery procedure](../../conventions/cli.md#report-recovery).

## Human intervention and CLI guidance

A person signed in to the isolated Claude Code profile and confirmed
trust for the coordinator's repository and the disposable Codex
repository. The Linux Member shared the isolated login. The fixture
operator corrected launch environment variables and relaunched test
processes when the expected CLI path or session identity was missing.
The Operator performed the planned Run start and end.

The fixture's permission log records seven coordinator shell prompts.
It captured one refusal before replacement and six one-time approvals
after replacement. The earlier help and assignment calls are visible in
the coordinator transcript without matching prompts in the permission
log. The log counts recorded interventions, and does not establish
whether any additional prompts appeared during setup or dispatch.

| Prompt | Count | Decision |
| --- | ---: | --- |
| Compound status check with a shell variable and a pipeline, with `--as-member` missing | 1 | Declined |
| Help for `assign reports` and `assign close` | 2 | Approved |
| Read each stored report with `assign reports` | 2 | Approved |
| Close each original Assignment | 2 | Approved |

The coordinator had been given an absolute CLI path and used a shell
variable to shorten it. After declining the compound status check, the
fixture operator prompted it to call the CLI directly with
`--as-member lead`. The coordinator then issued both Assignments before
the switch. After the switch, it used the bare `azami` command from the
fixture's `PATH` to read the reports and close the Assignments.

The trial identified several places where the CLI could guide a new
coordinator more clearly. A Member status example could make
`--as-member` easier to find. The assignment help could show how
`--summary` carries the work description and repeated `--acceptance`
flags carry the completion conditions. A command ID example and
consistent argument labels would help callers reuse IDs when needed.
The coordinator found report readback under `assign reports` after
checking the assignment help.
