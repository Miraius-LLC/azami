# Phase 1 acceptance evidence inventory

**Date:** 2026-12-14.

**Follow-up:** Investigation only.

Source checkout: `5d9f806`. This inventory
separates the observed daily workflow, existing acceptance records, and
checks that still need evidence. It makes no milestone decision.

## Contract and open work

- `TODO.md:182–185` points to lifecycle task 5.1. The full milestone uses
  one SQLite server and one Team across one x86-64 Linux Worker Node and
  two Arm64 macOS Worker Nodes on the same tailnet. Three Teams, two
  Worker machines, and two clients are three different counts
  (`docs/adr/0007-phase-1-scope-and-central-server.md:65–81`,
  `openspec/changes/establish-formation-run-lifecycle/tasks.md:77–87`).
- Task 5.1 also asks for closure and repository evidence from two clients.
  Lifecycle 4.1, 4.2 and 8.4.1 separately track projection comparison,
  Delivery reconciliation and the shared recovery evidence
  (`tasks.md:65–75,123–127` in the same change). The v0.0.2 single-host,
  second-machine and release checks have a separate scope
  (`docs/roadmap/v0-0-2.md:62–83`).
- ADR 0007's shipping row requires a retrievable Candidate and review
  evidence with repository refs unchanged. Its linked manual Integration
  tasks 1.1–1.4 and 2.5 are open
  (`openspec/changes/record-manual-integration/tasks.md:3–12,21–26`).
  A normal review, merge or push does not produce this evidence.

## Observed evidence and its limits

| Acceptance item | Facts and source | Evidence still needed |
| --- | --- | --- |
| Start from TOML | The deployment report describes three Teams. A scoped `azami team show --team … --json` read returned one open Team with three open Tasks. | The read confirms access to an active Team. Match the intended acceptance Team to its validated TOML and recorded start Event. |
| Connect Nodes | The deployment report describes Workers on two machines. Earlier release records separately show two-host SQLite and PostgreSQL live delivery and a separate PostgreSQL server VM with Linux/macOS Workers (`docs/release/v0-0-2.md:29–43`). | Show three simultaneous Worker Nodes of the required architectures on the same tailnet and SQLite deployment. A third machine hosting only the server does not meet the Worker/seat criterion. Show a Ledger resource report per handshake, subject to the source gap below. |
| Seat coordinator and both clients' agents | Pre-reboot records show five seated Roles in each of two Teams. The [recorded reboot check](../../openspec/changes/autostart-services/tasks.md#current-macos-acceptance-boundary) describes eight Codex windows and one Claude Code window reopening, with seats returning. | Join the seating Events to the same three Worker Nodes, including the coordinator Role and existing Herdr sessions for both agent runtimes. Counts and reopened windows alone do not map seats to Nodes or runtimes. |
| Cross-Node work and report | Earlier two-host trials exercised both native routes, matching Receipts and Reports (`docs/release/v0-0-2.md:38–43`). After reboot, one new Task was received once and its Result was accepted. | The post-reboot round trip does not identify the Node pair or establish both native routes. For the acceptance Team retain one matched cross-Node Task/Delivery/report chain for each route, dispatch and agent-hook turn start, plus a pane-handoff Receipt where evidenced. |
| Independent client and closure | A scoped Team read succeeded from one Member context. An unrestricted Team directory read was denied with `team_actor_required`. Neither is a paired client comparison. Both pre-reboot snapshots were open. | Compare authorized views of the same Team, Members/placements, Task state, Receipts, reports and eventual closure from two independently connected clients at the same Ledger checkpoint. Use existing Team/Member/pane and Task reads where authorized. Compare shared facts under their visibility rules. Using Claude and Codex is a separate criterion. |
| Separate server and Worker restarts during flight | The deployment report describes two server replacements and a Mac reboot. The supplied server log has two listening records and one drain record; these lines alone do not tie each replacement to a specific Delivery. Before reboot, each of the two Teams showed zero open Tasks, zero pending Deliveries, and one deferred Delivery. Earlier PostgreSQL live replacement preserved original reports and separately verified a one-result Report retry (`docs/release/v0-0-2.md:102–118`). Earlier isolated SQLite tests recorded the non-submission, confirmed, uncertain and unavailable-route cases (`docs/experiments/formation/single-host-acceptance.md:772–789`). | Recovering normal work after restart is evidenced. The required in-flight cross-Node cases during both separate restarts are not evidenced by the available daily snapshots. A new Task after reboot and a previously deferred Delivery do not demonstrate interruption recovery. Capture IDs and causal events before/after, along with submission counts/evidence. |
| Candidate and repository evidence | The manual Integration task requires fixed repository/base/head/reviewer/verdict evidence visible to the coordinator and a second authorized client, with refs unchanged. Its relevant tasks are open. | Retrieve the recorded Candidate and review evidence from the same acceptance Ledger and compare refs before/after recording. A Git ref check alone is only half the evidence. |

The two-machine and two-replacement totals came from the deployment report.
The inspected Team status, pane inventory, and server logs did not
independently establish the deployment backend, a second client view,
or historical container operations. The public reboot and release
records linked above provide separate evidence.

## Source findings and inferences

- **Source fact:** Worker handshake passes resources to
  `WorkerConnections::connect` at `apps/server/src/workers.rs:541–569`.
  The resources are stored in the current in-memory connection and read
  by generation (`apps/server/src/workers/registry.rs:105–111,141–160,422–430`).
  The inspected handler does not append a resource-report Event.
  **Implication:** a live resource report or its captured output cannot
  establish the ADR's durable Ledger requirement. A durable path or an
  explicit change to the acceptance contract would be needed if no other
  durable writer is found.
- **Source fact:** replay eligibility checks the fenced generation,
  open Task, unchanged seat and no admission/deferral/Receipt at
  `domain/formation/src/run.rs:844–862`. The replacement server test at
  `apps/server/src/workers/tests.rs:1955–1966` covers a committed offer
  case on fixtures. Receipt recording is a separate authorized path
  (`apps/server/src/workers.rs:1107–1184`).
  **Implication:** neither reconnect alone nor absence of a Receipt
  establishes that agent input is safe to repeat. A post-reboot round
  trip cannot be promoted to evidence for all three recovery outcomes.

## Shortest evidence path under the current criteria

1. Reuse existing evidence only for facts that can be joined to the
   same qualifying SQLite Team. If the daily deployment does not match
   the topology/backend or lacks recoverable evidence, use one isolated
   acceptance Team with the documented setup on the three required Nodes.
   Confirm topology, seats and backend before dispatching work. Check the
   resource-report and Candidate evidence prerequisites before claiming
   the full milestone; the operational run alone cannot supply missing
   durable product records.
2. Seat the coordinator and one Member on each remaining Worker Node.
   Use the two cross-Node native handoffs to capture Task/Delivery,
   dispatch, AgentHook Receipt and report identity. Read the same evidence
   from the two independently connected authorized clients. Where normal
   CLI output omits individual Ledger facts, use the existing authorized
   acceptance evidence capture, without inventing a new command.
3. In that Team run one controlled server replacement and one separate
   Worker restart with work in flight. Use the shared recovery cases:
   proven no input leads to exactly one submission, confirmed input
   reconciles without a second submission, and inconclusive input stays
   visibly unconfirmed with no new input. Correlate the transcript or
   equivalent evidence, Task/Delivery/report IDs and Receipts across both
   restarts. Capture both client views at closure. Include the Candidate
   and review readback with unchanged refs if the existing dependency can
   supply it.
4. Link the sanitized evidence and any remaining dependency in task 5.1.
   If a criterion cannot be exercised, record it as open. Closing with
   evidence for fewer Nodes or without the documented durable records
   would require an explicit scope decision. For any newly measured
   recovery latency, use the experiment record and index contract in
   `docs/experiments/README.md`.

This investigation ran read-only CLI help, task listing and one scoped
Team view, and inspected source and saved records. The rejected directory
read had no data; its downstream JSON parser consequently reported empty
input. No new acceptance trial, restart, automated test, or timing sample
was run.
