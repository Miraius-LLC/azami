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

### Requirement: Keep trying to start the first delivery child

The service managers do not restart a managed Worker host, so a host SHALL retry
a first delivery child when the failure can pass without any change. This covers
a version check or greeting that exceeds the start budget, a process ended by a
signal, a temporary lack of processes or memory, and an executable replaced
during the attempt. The first version check SHALL have the whole start budget.
Waits between attempts SHALL grow to a fixed limit, and attempts SHALL continue
until a child starts or the host is asked to stop. Each attempt SHALL use the
executable selected at that time. Every other start failure, including an exit
with a status code and another build, SHALL end the host with its reason.

Before the first attempt, the host SHALL validate its service registration from
the owned files alone. It SHALL wait a few seconds for a process that is
briefly checking the receipt lock before it reports that another Worker is running.

#### Scenario: The machine is too busy just after booting

- **WHEN** the version check or the first child exceeds its start budget
- **THEN** the host stops that process, keeps running, and starts another child after a short wait
- **AND** the log records the delay and the next attempt, and no operator action is needed once a child can answer in time

#### Scenario: The system ends the first child

- **WHEN** a signal ends the version check or the first child before it connects
- **THEN** the host records the signal and starts another child after a short wait

#### Scenario: The first child cannot run

- **WHEN** the first child exits with a status code before it connects, or belongs to another build
- **THEN** the host ends at once and the log gives the reason

#### Scenario: A request arrives between attempts

- **WHEN** an operator requests stop or activation while the host waits to try again
- **THEN** stop ends the host without another attempt
- **AND** activation is told that no child is available
