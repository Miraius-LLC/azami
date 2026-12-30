# service-autostart Specification

## Purpose

Define verification at registration boundaries for managed Azami services.

## Requirements

### Requirement: Verify the current pane before saving the implicit socket

A new managed Worker installation that selects the implicit default socket
from inside a Herdr pane SHALL verify that pane in the selected socket's
read-only snapshot before creating a service registration. It SHALL NOT
require an agent session ID or try another socket.

#### Scenario: Current pane is missing from the snapshot

- **WHEN** the implicit default socket returns a snapshot without the invoking pane
- **THEN** installation stops before writing or starting the service
- **AND** the failure explains how to specify the intended socket

#### Scenario: Provider snapshot is unavailable

- **WHEN** the selected provider cannot return a snapshot
- **THEN** installation reports the provider as unavailable and stops before writing or starting the service

#### Scenario: An existing install path applies

- **WHEN** a socket was explicitly selected, no current pane was supplied, or a saved registration is being reused
- **THEN** installation uses the existing checks for that path

### Requirement: Explain how to recover from an unsafe systemd configuration ancestor

When a systemd Worker service operation refuses an unsafe configuration
directory ancestor, the CLI SHALL identify the ancestor and give guidance
for both existing registrations and new installations in the selected
language.

#### Scenario: The configuration directory ancestor is unsafe

- **WHEN** an unsafe ancestor prevents a Worker service operation
- **THEN** the diagnostic directs users with a registered unit to ask the administrator to check the existing path
- **AND** it directs users who have yet to register a unit to choose a trusted absolute XDG_CONFIG_HOME directory they own

### Requirement: Resolve the implicit Herdr socket consistently

Setup, new Worker service registration, and Worker startup SHALL share
Herdr socket selection. Explicit socket paths and saved registrations
SHALL retain precedence. A valid `HERDR_SESSION` fixes the endpoint even
before the session starts. Implicit selection SHALL prefer a listening
unnamed socket, then a listening main socket, then the unnamed path.
Setup and service registration SHALL probe the selected endpoint.

#### Scenario: Only main is listening

- **WHEN** socket selection is implicit, the unnamed socket is definitively unavailable, and the main socket accepts connections
- **THEN** Azami selects the main socket

#### Scenario: Both sockets have stopped

- **WHEN** socket selection is implicit and neither socket has a listener
- **THEN** the Worker waits for Herdr at the unnamed path

#### Scenario: The requested session has not started

- **WHEN** a valid `HERDR_SESSION` selects an unavailable session and no explicit socket path was supplied
- **THEN** the Worker waits at that session's socket
- **AND** setup reports the selected endpoint's probe failure without changing sessions

#### Scenario: The requested session name is invalid

- **WHEN** `HERDR_SESSION` would select the endpoint but has invalid syntax
- **THEN** Azami reports a configuration error with instructions to correct or unset the variable

### Requirement: Preserve the registered Worker and Receipt intake during compatible replacement

Managed Worker child replacement SHALL verify the selected executable and
require the running host and replacement child to share the managed child
contract before preparation. An unsupported or unowned registration SHALL
be preserved and diagnosed with the applicable next action. A change to the
managed contract requires restarting the selected host and child together.
Current Receipt intake SHALL continue during compatible child replacement.

#### Scenario: The selected child has a different contract

- **WHEN** the selected executable cannot use the running host's child contract
- **THEN** replacement SHALL refuse before preparation and keep the running child active

### Requirement: Wait for capacity when resolving managed window targets

Read-only window lookups through the managed Worker SHALL wait for capacity within the existing local observation deadline. A lookup waiting for capacity SHALL leave seat continuation and reconnect available.

#### Scenario: Concurrent lookups fill the available capacity

- **WHEN** a lookup reaches a managed Worker whose lookup capacity is in use
- **THEN** the Worker makes it eligible as capacity becomes available before its deadline
- **AND** continuation and reconnect can proceed while the lookup waits

#### Scenario: A lookup expires before producing an observation

- **WHEN** the local observation deadline expires while a lookup is waiting
- **THEN** the caller receives a timeout distinct from a completed lookup with no matching window

### Requirement: Preserve the Worker adapter when registration cannot be read

An explicit Worker restart SHALL preserve the saved adapter and report that its registration could not be verified if the enabled adapter's local registration is unreadable or incomplete. Confirmed absence or disablement SHALL continue to remove the adapter from the restart plan.

#### Scenario: A previously readable registry becomes unreadable

- **GIVEN** the Worker has a saved terminal adapter and local approval
- **WHEN** the user requests a restart and the adapter's registry cannot be read
- **THEN** the command reports the unverified registration before changing the saved adapter
