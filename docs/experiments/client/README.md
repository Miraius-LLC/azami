# Client experiments

Experiments for the shared client in `packages/client`.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Shared Connect client latency](connect-latency.md)
- [Picker observation and seating read](picker-read-contract.md)

## Raw samples

- [connect-latency-samples.csv](connect-latency-samples.csv)

<!-- Generated topic decisions -->

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-19 | Size | Share type-independent Delivery RPC retry work | On hold | The release and dist symbol survey identifies a candidate. Implementation and paired measurements await review of the preregistration. | [Record](../client/delivery-reply-monomorphization.md) |
| 2026-12-08 | Latency | Compare the shared Connect client with direct stubs | On hold | The paired median and p95 stayed within loopback A/A variation. | [Record](../client/connect-latency.md#trial-record) |

## Revisit conditions

- **Share type-independent Delivery RPC retry work** — After review, compare the pinned Linux release and dist Azami builds and apply the registered size, build-cost, and correctness criteria. ([Record](../client/delivery-reply-monomorphization.md))
- **Compare the shared Connect client with direct stubs** — Repeat the fixed cold, warm, and recovery workloads under controlled load and compare paired median and p95 against the preregistered A/A p95. ([Record](../client/connect-latency.md#trial-record))
