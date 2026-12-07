# Web UI and monitoring

The Phase 1 design makes the azami Web UI the primary interface for
day-to-day work. Coordinators, Members, reviewers, and operators can inspect
a Run and act on its work
without installing a monitoring stack. The overview starts with counts of
lost Members, overdue Assignment acknowledgments, and stuck Deliveries.
Each count opens the affected list. Stuck Deliveries show how long they
have been waiting.

Operators who already run Prometheus and Grafana can use them to monitor
trends and alert on conditions they choose. Prometheus scrapes the azami
server's `/metrics` endpoint. Grafana queries Prometheus and links to the
corresponding Web UI views for investigation. Database access stays behind
the azami server. Use Grafana Alerting or Prometheus alerting rules with
Alertmanager for notifications. [Prometheus alerting overview](https://prometheus.io/docs/alerting/latest/overview/)

## Screens and their data

The server provides the Web UI with current-state projections and history.
The append-only ledger is authoritative. Current-state projections are updated
in the same transaction as the event append and can be rebuilt from events.
Use the ledger sequence to order facts across Nodes and the server timestamp
to measure elapsed time between events. Display a source timestamp separately
when it helps explain an observation.
[ADR 0004](../adr/0004-delivery-and-state.md) defines these ledger guarantees.

| Screen | Who uses it and what they need to know | Ledger facts and read model |
| --- | --- | --- |
| Formation list and overview | A coordinator wants to see available Formations, active Runs, and what needs attention. | Formation definitions and Run-start facts feed the Run list. Member loss, Assignment transitions, and Delivery receipt projections supply the attention counts. |
| Run timeline and progress | A coordinator or reviewer wants to see what happened in order, what moved forward, and where work is waiting. | Order the Run's events by ledger sequence. Include the Formation definition digest, azami version, and policy version recorded at Run start. The Run projection shows Assignment progress and wait queues. |
| Members and Assignments | A coordinator wants each Member's Role, Node, current Assignment, time since the last Receipt and heartbeat, and any loss that needs attention. A Member wants their own scope, acceptance criteria, and history. | Seating, loss, and reseating events establish placement. Receipt and liveness observations supply the latest timestamps. Assignment transitions from creation through closure feed current status and the per-Assignment timeline. |
| Delivery receipts | A coordinator wants to see where a Message stopped, how long it has waited, and what confirms each stage. | Read the recorded stages and their sources. The pending Delivery projection shows its latest evidenced stage and wait age. The history includes supporting observations when available. |
| Nodes and resources | An operator wants to see connected Nodes, available capacity, and the age of the resource information before placing work. | The Node projection uses connection and lease state. Resource report events from worker handshakes provide the latest sample and its history. Show its timestamp and distinguish missing data from a measured zero. |
| Failures and retries | A Member or coordinator wants to understand what failed, whether it can be retried, and what can be retried on the same candidate or work item. | Failure events supply the result code, class, retryability, and the resource snapshot at failure. The Assignment projection shows current retry eligibility. Authorized, retained failure text is available from the content record. |
| Candidates and reviews | A reviewer or coordinator wants the exact change under review, the verdict, and the checks and evidence behind it. | Candidate and review events expose repository, base and head commits, reviewer, verdict, typed evidence references, and selected checks with their rationale. The candidate view links to the relevant Assignment history. |

Delivery details preserve the difference between `sent` (server acceptance
for dispatch), `received` (worker handoff to the pane), and `turn_started`
(agent acceptance observed by an agent-side hook). Screen observations can
help explain a delay. An agent-side Receipt establishes that the agent
accepted the input. Assignment acknowledgment has its own event.

The UI continues to show retained event metadata when a Message or report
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

After the metric names stabilize, ship a Grafana dashboard JSON file that
uses the Prometheus data source. Add opt-in OpenTelemetry Protocol (OTLP)
trace export later through a plugin. The server writes structured JSON logs
to standard output and redacts secrets before writing logs or ledger data.

## Open questions

- Which ages should mark an Assignment acknowledgment as overdue or a Delivery
  as stuck?
- Which Node resource measurements are shown initially, and how does the UI
  distinguish a stale sample from an unavailable one?
- Which latency buckets best describe completed Assignment acknowledgment waits?
