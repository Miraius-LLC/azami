# Web UI and monitoring

The UI is deferred beyond v0.0.3. [ADR 0014](../adr/0014-keep-checks-and-shipping-outside-core.md)
supersedes the Candidate and check evidence screens below.

The planned Phase 1 Web UI gives the coordinator, Members, reviewers,
and Operators a way to inspect a Team and act on its work without installing
a monitoring stack. v0.0.2 uses the CLI for Team operations and reads.
The screens and drill-down links below describe the design. The overview starts with counts of
lost Members, overdue Task acknowledgments, and stuck Deliveries.
Each count opens the affected list. Stuck Deliveries show how long they
have been waiting.

Operators can scrape the [available Server metrics](metrics.md#available-server-metrics)
in v0.0.2. The [dashboard proposal](metrics.md#phase-1-grafana-dashboard-proposal)
describes how Grafana would link aggregate trends to Web UI views. Database
access stays behind the server. Alerting is handled by the monitoring stack.
See the [Prometheus alerting overview](https://prometheus.io/docs/alerting/latest/overview/).

## Screens and their data

The planned Web UI reads Projections and Event history from the Server.
The Ledger and Projection guarantees are defined in
[ADR 0004](../adr/0004-delivery-and-state.md#phase-1-ledger-data).
Use the ledger sequence to order facts across Nodes and the server timestamp
to measure elapsed time between events. Display a source timestamp separately
when it helps explain an observation.

| Screen | Who uses it and what they need to know | Ledger facts and read model |
| --- | --- | --- |
| Formation list and overview | A coordinator wants to see available Formations, active Teams, and what needs attention. | Formation definitions and Team-start facts feed the Team list. Member loss, Task transitions, and Delivery receipt projections supply the attention counts. |
| Team timeline and progress | A coordinator or reviewer wants to see what happened in order, what moved forward, and where work is waiting. | Order the Team's events by ledger sequence. Include the Formation definition digest, Azami version, and policy version recorded at Team start. The Team projection shows Task progress and wait queues. |
| Members and Tasks | A coordinator wants each Member's Role, Node, current Task, time since the last Receipt and heartbeat, and any loss that needs attention. A Member wants their own scope, acceptance criteria, and history. | Seating, loss, and reseating events establish placement. Receipt and liveness observations supply the latest timestamps. Task transitions from creation through closure feed current status and the per-Task timeline. |
| Delivery receipts | A coordinator wants to see where a Message stopped, how long it has waited, and what confirms each stage. | Read the recorded stages and their sources. The pending Delivery projection shows its latest evidenced stage and wait age. The history includes supporting observations when available. |
| Nodes and resources | An operator wants to see connected Nodes, available capacity, and the age of the resource information before placing work. | The Node projection uses connection and lease state. The planned resource history would supply samples from Worker handshakes. Show its timestamp and distinguish missing data from a measured zero. |
| Failures and retries | A Member or coordinator wants to understand what failed, whether it can be retried, and what can be retried on the same candidate or work item. | Failure events supply the result code, class, retryability, and the resource snapshot at failure. The Task projection shows current retry eligibility. Authorized, retained failure text is available from the content record. |
| Candidates and reviews | A reviewer or coordinator wants the exact change under review, the verdict, and the checks and evidence behind it. | Candidate and review events expose repository, base and head commits, reviewer, verdict, typed evidence references, and selected checks with their rationale. The candidate view links to the relevant Task history. |

Delivery details preserve the difference between `sent` (server acceptance
for dispatch), `received` (worker handoff to the pane), and `turn_started`
(agent acceptance observed by an agent-side hook). Screen observations can
help explain a delay. An agent-side Receipt establishes that the agent
accepted the input. Task acknowledgment has its own event.

The proposed UI continues to show retained Event metadata when a Message or report
body has expired. Separate the age of a pending item from completed wait times
calculated from recorded transitions. Show usage with its recorded
`known`, `unknown`, or `not_applicable` status and confidence.

## Phase 1 Prometheus metrics

[Metrics](metrics.md) defines the server and Worker metric families, label
rules, and proposed Grafana panels.

## Usage and later integrations

Use the provider's OpenTelemetry data for token usage and cost when
available. Keep unknown values explicit and preserve their status and
confidence. Phase 1 does not estimate a charge from observed text or from a
missing provider value.

The [dashboard proposal](metrics.md#phase-1-grafana-dashboard-proposal)
owns the Grafana export plan. Opt-in OpenTelemetry Protocol (OTLP) trace
export through a plugin is also planned. The server writes structured JSON
logs to standard output and redacts secrets before writing logs or Ledger data.

## Open questions

- Which ages should mark a Task acknowledgment as overdue or a Delivery
  as stuck?
- Which Node resource measurements are shown initially, and how does the UI
  distinguish a stale sample from an unavailable one?
- Which latency buckets best describe completed Task acknowledgment waits?
