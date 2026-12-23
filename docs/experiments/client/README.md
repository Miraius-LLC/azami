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

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-19 | Size | Share type-independent Delivery RPC retry work | Declined | All dist pairs saved 128 bytes of .text against the registered 8 KiB floor. The Delivery reply symbol group was unchanged and both ELF files grew. | [Record](../client/delivery-reply-monomorphization.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-24 | Latency | Measure native root loading in a fresh macOS CLI process | On hold | The SecTrust prototype cut the isolated HTTPS median by 67.257 ms and p95 by 67.745 ms versus native root enumeration. OS-installed private-CA qualification is pending. | [Record](../client/macos-native-root-startup.md) |
| 2026-12-08 | Latency | Compare the shared Connect client with direct stubs | On hold | The paired median and p95 stayed within loopback A/A variation. | [Record](../client/connect-latency.md#trial-record) |

## Revisit conditions

- **Measure native root loading in a fresh macOS CLI process** — Verify OS-installed CA acceptance and rejection of invalid chains, names and expiration, then repeat the 20-trio HTTPS comparison on a production candidate. ([Record](../client/macos-native-root-startup.md))
- **Share type-independent Delivery RPC retry work** — Use matched Linux release and dist Azami builds when source or emitted-code inspection identifies substantial duplicated retry work. Keep the registered size, build-cost, and correctness criteria. ([Record](../client/delivery-reply-monomorphization.md))
- **Compare the shared Connect client with direct stubs** — Repeat the fixed cold, warm, and recovery workloads under controlled load and compare paired median and p95 against the preregistered A/A p95. ([Record](../client/connect-latency.md#trial-record))
