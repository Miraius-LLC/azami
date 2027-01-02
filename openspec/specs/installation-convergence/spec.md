# installation-convergence Specification

## Purpose

Restore delivery after an unexpected managed Worker child exit while preserving verified admission and Receipt ownership.

## Requirements

### Requirement: Recover an unexpectedly exited delivery child without a crash loop

A live managed Worker host SHALL start at most one recovery child until a child
has kept running for ten minutes after it first became ready. Recovery requires
OS-confirmed exit and reaping of the former child,
the same registration, and verification of the same executable. A stop, restart,
or replacement request SHALL take precedence. Recovery SHALL retain queued Receipts and use
verified admission. It SHALL NOT authorize repetition of admitted, in-progress,
or uncertain input.

#### Scenario: The delivery child exits unexpectedly

- **WHEN** the host verifies and reaps the exited child and all recovery conditions hold
- **THEN** the same host starts one child and opens its new generation through verified admission
- **AND** the new child forwards retained Receipts and leaves admitted or uncertain input to existing reconciliation

#### Scenario: The machine is too busy to start the recovery child

- **WHEN** the version check or greeting of a recovery child times out or is ended by a signal, or the system has no process or memory to spare
- **THEN** the host tries again after a growing wait, and the attempt does not count as the recovery
- **AND** a stop or replacement request during the wait takes precedence

#### Scenario: Another executable is selected before recovery

- **WHEN** the selected executable changes after the child exited unexpectedly and before its recovery
- **THEN** the host starts neither executable and directs the operator to `azami worker restart`

#### Scenario: The recovered child keeps running

- **WHEN** a child exits unexpectedly ten minutes or more after it first became ready
- **THEN** the host can recover again, even if it already recovered once

#### Scenario: The recovery attempt fails or the child exits again

- **WHEN** recovery fails for another reason, or the recovered child exits within those ten minutes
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

#### Scenario: An operator checks a Worker that is still trying

- **WHEN** the host waits to start a child again
- **THEN** `azami node show` says that the Worker is trying again by itself and when to check its logs

#### Scenario: A request arrives between attempts

- **WHEN** an operator requests stop or activation while the host waits to try again
- **THEN** stop ends the host without another attempt
- **AND** activation is told that no child is available

### Requirement: Finish an interrupted replacement on a busy machine

After the old delivery child has retired, a busy machine SHALL NOT leave delivery
stopped. The host SHALL report the failed installation and keep trying to start
the selected replacement with growing waits. Any other failure SHALL stop
delivery with guidance to run `azami worker restart`.

#### Scenario: The replacement does not answer in time

- **WHEN** the old child has retired and the new child exceeds its start budget
- **THEN** the installer learns that no child is available
- **AND** the host starts the same replacement by itself once the machine can run it

#### Scenario: The retired child exits late

- **WHEN** the old child has retired but exits only after the installer's wait has ended
- **THEN** the host starts the replacement once the old child has been reaped

#### Scenario: The replacement exits before it opens

- **WHEN** the replacement connects and then exits before delivery opens
- **THEN** the host starts it once more, which uses up the recovery
- **AND** if the recovery was already used and no child has run for ten minutes since, or the replacement exits again, the host reports that delivery stopped

#### Scenario: A newer executable is installed during the wait

- **WHEN** an operator installs another executable while no child is running after a retirement
- **THEN** the host starts the newer executable instead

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
