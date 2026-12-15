# Metrics

The [v0.0.3 roadmap](../roadmap/v0-0-3.md#later-releases) defers new metrics
and dashboards. [ADR 0014](../adr/0014-keep-checks-and-shipping-outside-core.md)
supersedes the proposed check failure and integration metrics.

v0.0.2 exports the two Server counter families listed below. The planned
Phase 1 Grafana dashboard uses aggregate counts, rates, and durations and
links to the [planned Web UI](web-ui-and-monitoring.md) for individual
records. Alerting rules and notifications stay in the external monitoring
stack.

## Collection and export

The central server uses [prometheus-client](https://docs.rs/prometheus-client/latest/prometheus_client/registry/struct.Registry.html)
and exposes OpenMetrics at `/metrics` on its loopback health listener
over plain HTTP without credentials. Scrape it from the same host or
from a sidecar sharing the server container's network namespace.

### Available server metrics

| Metric | Type | Labels and values | Source and meaning |
| --- | --- | --- | --- |
| `azami_server_readiness_checks_total` | Counter | `outcome` = `ready`, `unavailable` | Completed `GET /readyz` responses by final outcome. |
| `azami_server_ledger_checks_total` | Counter | `outcome` = `ready`, `unavailable` | Completed ledger reachability probes from readiness requests. A failed probe or timeout is unavailable. Readiness can skip this probe while starting, draining, or without a current Ledger reader lease. These requests do not update this family. |

Both series in each family start at zero after a server restart. Scraping
returns the current counters without querying the Ledger. See
[server readiness](../operations/server.md#database-and-startup) for
probe behavior and troubleshooting.

### Planned collection

The server will export deployment-wide facts. Compute current counts and
ages from projections. Export committed event counts and completed waits
from ledger-derived aggregates. Count each fact once, including across
reconnects, replay, and projection rebuilds. Read aggregates without walking
the ledger history.
[ADR 0004](../adr/0004-delivery-and-state.md) defines the ledger evidence.

Workers will use separate registries on opt-in, restricted monitoring
listeners and continue to connect outbound to the server for coordination.
[ADR 0003](../adr/0003-protocol-transport-and-auth.md) defines that connection.
Worker counters and histograms reset on restart. A local handoff records a
Worker attempt, while the ledger records each confirmed Delivery stage.
Dashboards show the two observations separately.

The tables specify the metric names. For an ordinary Counter registration,
pass the name without `_total` to the registry. The encoder adds it. Use
base units, including seconds for time and bytes for sizes, and the
`azami_` prefix for application metrics.
[Prometheus metric and label naming](https://prometheus.io/docs/practices/naming/).

## Planned Phase 1 server metrics

| Metric | Type | Labels and values | Source and meaning |
| --- | --- | --- | --- |
| `azami_active_runs` | Gauge | None | Active Teams in the Team projection. |
| `azami_attention_items` | Gauge | `kind` = `lost_member`, `overdue_acknowledgment`, `stuck_delivery` | Count for each attention list on the overview. The kinds count different entities. |
| `azami_tasks_waiting` | Gauge | None | Tasks currently waiting in the dispatch queue. |
| `azami_task_ack_wait_seconds` | Histogram | None | Completed elapsed time from a Task's delivery transition to its acknowledgment transition. Compute from the paired ledger events. |
| `azami_delivery_pending` | Gauge | `stage` = `sent`, `received` | Pending Deliveries, grouped by the latest evidenced stage. |
| `azami_delivery_stages_total` | Counter | `stage` = `sent`, `received`, `turn_started` | Recorded Delivery stage facts, one observation per stage per Delivery. |
| `azami_oldest_stuck_delivery_age_seconds` | Gauge | None | Age of the oldest item in the stuck Delivery list. Zero when the list is empty. |
| `azami_task_failures_total` | Counter | `failure_class` = `check_failed`, `timeout`, `resource` | Recorded failure results, grouped by the ledger's class. |
| `azami_connected_workers` | Gauge | None | Workers currently connected to the server. Member liveness is evaluated separately from connection state. |
| `azami_node_resource_reports_total` | Counter | None | Node resource report events recorded from Worker handshakes. |
| `azami_reviews_recorded_total` | Counter | None | Review events recorded in the ledger. The planned Web UI would show verdicts and their evidence. |

Use the ledger server timestamps for elapsed times between committed
Task transitions. Treat current queue counts and completed waits as
separate measurements.

## Planned Phase 1 Worker metrics

| Metric | Type | Labels and values | Source and meaning |
| --- | --- | --- | --- |
| `azami_worker_server_connected` | Gauge | None | 1 while the Worker has an established connection to the server, 0 while disconnected. Use it to diagnose connection loss. |
| `azami_worker_reconnect_attempts_total` | Counter | None | Reconnection attempts started after an established connection drops. Use the rate to spot repeated reconnects. |
| `azami_worker_handoffs_in_flight` | Gauge | None | Local handoff attempts currently executing. Use it to see outstanding work in the Worker. |
| `azami_worker_handoff_attempts_total` | Counter | `outcome` = `handed_off`, `failed`, `unknown` | Local attempts reaching a reported outcome. A handoff completes when the Worker passes the Message to the pane. An uncertain handoff is recorded as unknown. |
| `azami_worker_handoff_duration_seconds` | Histogram | None | Elapsed time for local attempts reaching a reported outcome, including failed attempts. Use it to diagnose time spent on the Worker side of a Delivery. |
| `azami_worker_receipt_reports_total` | Counter | `outcome` = `response_ok`, `failed`, `unknown` | Receipt submissions grouped by RPC outcome. A successful response records submission success. Inspect the ledger to confirm a specific Receipt and its source. |

A process exit can interrupt an attempt before the Worker records an
outcome. Use the server's pending Delivery view and evidence to investigate
interrupted work. A successful pane handoff does not establish agent
acceptance. Measure local handoff duration with a monotonic clock.

## Label policy

- Use an explicit allowlist of label keys and finite values for each family.
  The tables provide the application label sets. Histograms also emit the
  Prometheus bucket boundary label.
- Keep Team, Task, Member, Message, Delivery, Node, and other record
  identifiers in the ledger and Web UI. Exclude identifiers, repository
  names, paths, commands, error text, and user-supplied values from labels.
- The planned Web UI would show individual Nodes and Roles. The planned
  Server metrics expose deployment aggregates. Prometheus can distinguish
  future Worker scrape targets using its own target metadata.
- For each added family, calculate the upper bound on series from the
  product of its label values, expected scrape target count, and histogram
  bucket series where applicable. Account for the histogram count and sum
  as well. Verify that new inputs do not create new label values at runtime.

## Phase 1 Grafana dashboard proposal

The proposed dashboard depends on the planned metric families and Web UI
views. Use Prometheus as the data source. Use one logical server scrape target per
deployment so a rolling replacement does not double-count projections.
For Worker counters, compute rates per target before aggregating across
Workers. Show unavailable scrapes as missing data, separate from measured
zeroes. Format elapsed results in seconds.
[Prometheus query functions](https://prometheus.io/docs/prometheus/latest/querying/functions/).

| Panel | Display and calculation | Web UI drill-down |
| --- | --- | --- |
| Work that needs attention | Three stats from `azami_attention_items`, one per kind. Show `azami_oldest_stuck_delivery_age_seconds` alongside the stuck count. | Lost Members, overdue acknowledgments, and stuck Deliveries. |
| Active Teams and waiting work | Time series for `azami_active_runs` and `azami_tasks_waiting`. | Team overview and Task wait queues. |
| Delivery progress | Current pending counts by stage from `azami_delivery_pending`. Plot the rate of `azami_delivery_stages_total` for each stage. | Delivery list and Receipt history. |
| Task acknowledgment wait | Median and 95th percentile of `azami_task_ack_wait_seconds` using histogram quantiles on bucket rates. Show the sample count for the selected interval. | Task timelines and overdue acknowledgments. |
| Failures and reviews | Plot the rate of `azami_task_failures_total` by class and the rate of `azami_reviews_recorded_total` in a separate panel. | Failure and retry details, or candidate and review evidence. |
| Worker and Node availability | Show `azami_connected_workers` and the rate of `azami_node_resource_reports_total`. With Worker scrapes enabled, show `azami_worker_server_connected` and the rate of `azami_worker_reconnect_attempts_total` per target. | Node list and latest resource reports. |
| Worker handoff and Receipt reporting | With Worker scrapes enabled, plot `azami_worker_handoffs_in_flight`, the rates of `azami_worker_handoff_attempts_total` and `azami_worker_receipt_reports_total` by outcome, and quantiles from `azami_worker_handoff_duration_seconds`. | Pending Deliveries and their Receipt history. |

Dashboard links lead to lists and views where an operator can select the
specific record. Ship dashboard JSON after the metric names settle. Provider
OpenTelemetry remains the source for usage and cost. Opt-in OTLP traces are
a later integration.
[Web UI and monitoring](web-ui-and-monitoring.md#usage-and-later-integrations).

## Open questions

- Which bucket boundaries fit acknowledgment waits and Worker handoff durations?
- How should Azami enable and authenticate the optional Worker scrape listener?
