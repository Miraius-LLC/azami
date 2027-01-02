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

The service managers do not restart a managed Worker host. The host SHALL retry a
first delivery child whose failure can pass without any change, using the
executable selected at each attempt. Waits SHALL grow to a fixed limit, and
attempts SHALL continue until a child starts or the host is asked to stop. Every
other start failure SHALL end the host with its reason.

#### Scenario: The machine is too busy just after booting

- **WHEN** the version check or the first child exceeds the whole start budget, or the system has no process or memory to spare
- **THEN** the host stops that process, keeps running, and starts another child after a short wait
- **AND** the log records the delay and the next attempt, and no operator action is needed once a child can answer in time

#### Scenario: The executable is replaced during an attempt

- **WHEN** the selected executable changes before its copy is verified
- **THEN** the host starts the newly selected executable after a short wait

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

### Requirement: Reach the first child on a busy machine

A managed Worker host SHALL validate its service registration from the owned
files alone. It SHALL allow a process that briefly checks the receipt lock a few
seconds to finish before it reports that another Worker is running.

#### Scenario: The service manager is slow to answer

- **WHEN** the service manager starts the host but does not answer queries in time
- **THEN** the host continues with valid owned files and refuses edited ones

#### Scenario: A check holds the receipt lock

- **WHEN** a process pauses while it checks whether a Worker is running
- **THEN** the host starts once that check ends
- **AND** the host still refuses to start beside another running Worker
