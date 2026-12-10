# Measure the Formation workflow

## Why

Controlled performance comparisons need equivalent fixtures, stable
measurement boundaries, and published evidence. Live acceptance needs
proof of behavior and can collect timestamps without drawing conclusions
about latency.

## What changes

- Track controlled timing for CLI help and operations, Worker guidance
  and connections, native Message Delivery, Run lifecycle, and manual
  Integration. Use the existing provisional budgets where defined.
- Retain live acceptance and deterministic behavior checks in the
  owning changes. Keep timing advisory for shared CI.
- Record inputs, conditions, limitations, and results under the
  [experiment guide](../../../docs/experiments/README.md#experiment-record).
