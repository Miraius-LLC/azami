# installation-convergence Specification

## Purpose

Restore delivery after an unexpected managed Worker child exit while preserving verified admission and Receipt ownership.

## Requirements

### Requirement: Recover an unexpectedly exited delivery child once

A live managed Worker host SHALL attempt recovery at most once during its
lifetime. Recovery requires OS-confirmed exit and reaping of the former child,
the same registration, and verification of the same executable. A stop, restart,
or replacement request SHALL take precedence. Recovery SHALL retain queued Receipts and use
verified admission. It SHALL NOT authorize repetition of admitted, in-progress,
or uncertain input.

#### Scenario: The delivery child exits unexpectedly

- **WHEN** the host verifies and reaps the exited child and all recovery conditions hold
- **THEN** the same host starts one child and opens its new generation through verified admission
- **AND** the new child forwards retained Receipts and leaves admitted or uncertain input to existing reconciliation

#### Scenario: The recovery attempt fails or the child exits again

- **WHEN** the sole recovery attempt fails or another delivery child exits unexpectedly after that attempt
- **THEN** delivery stays stopped, and the log and existing `azami node show` diagnostics give the reason and direct the operator to `azami worker restart`

#### Scenario: A deliberate action supersedes recovery

- **WHEN** an operator requests stop, restart, or replacement before recovery starts
- **THEN** the host follows the requested operation without using unexpected-exit recovery
