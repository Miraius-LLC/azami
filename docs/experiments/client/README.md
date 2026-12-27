# Client experiments

Experiments for the shared client in `packages/client`.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Shared Connect client latency](connect-latency.md)
- [Native root startup on macOS](macos-native-root-startup.md)
- [Picker observation and seating read](picker-read-contract.md)

## Raw samples

- [connect-latency-samples.csv](connect-latency-samples.csv)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-24 | Latency | Measure native root loading in a fresh macOS CLI process | Adopted | Direct macOS verification brings the isolated HTTPS read from 77.068 to 9.192 ms at the median, within 1 ms of bundled roots. Unknown, mismatched, and expired certificates are rejected. Windows and Linux load native roots in about 1 to 3 ms and keep that path. OS-installed private CA acceptance is still to be confirmed on a live deployment. | [Record](../client/macos-native-root-startup.md) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-19 | Size | Share type-independent Delivery RPC retry work | Declined | All dist pairs saved 128 bytes of .text against the registered 8 KiB floor. The Delivery reply symbol group was unchanged and both ELF files grew. | [Record](../client/delivery-reply-monomorphization.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-27 | Latency | Compare the AWS-LC and ring TLS providers | On hold | The candidate selects AWS-LC explicitly for HTTPS and PostgreSQL. Runtime, build, and distribution measurements are pending the verification window. | [Record](../client/aws-lc-tls-provider.md) |
| 2026-12-08 | Latency | Compare the shared Connect client with direct stubs | On hold | The paired median and p95 stayed within loopback A/A variation. | [Record](../client/connect-latency.md#trial-record) |

## Revisit conditions

- **Compare the AWS-LC and ring TLS providers** — Resume once verification capacity is available. Compare matched release builds on the same machine and exercise both the standard and restricted trust paths before interpreting performance. ([Record](../client/aws-lc-tls-provider.md))
- **Share type-independent Delivery RPC retry work** — Use matched Linux release and dist Azami builds when source or emitted-code inspection identifies substantial duplicated retry work. Keep the registered size, build-cost, and correctness criteria. ([Record](../client/delivery-reply-monomorphization.md))
- **Compare the shared Connect client with direct stubs** — Repeat the fixed cold, warm, and recovery workloads under controlled load and compare paired median and p95 against the preregistered A/A p95. ([Record](../client/connect-latency.md#trial-record))
