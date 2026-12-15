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
