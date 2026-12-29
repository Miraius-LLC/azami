# Plugin Host Services

## Purpose

Define the public Rust contracts through which the Worker observes a host and supplies resolved provider settings.

## Requirements

### Requirement: Worker observation subscription

The public plugin contract SHALL expose a typed initial observation snapshot,
ordered changes, and an explicit loss of continuity. The Worker SHALL publish
its normalized observations to the server. The picker SHALL read the server
projection through the shared client and use its affected binding revisions
when submitting a seating plan.

#### Scenario: The Worker starts observing the host

- **WHEN** the Worker subscribes through the enabled Herdr provider
- **THEN** it receives a snapshot and applies subsequent changes in order before publishing the normalized observations
- **AND** the picker reads the resulting server view through the shared client

#### Scenario: The subscription loses continuity

- **WHEN** the provider detects a gap or loses its connection
- **THEN** it explicitly reports loss of continuity
- **AND** the Worker requires a fresh snapshot before treating the observations as current

#### Scenario: A seating plan references a changed binding

- **WHEN** a confirmed plan carries a binding revision that differs from the current revision in the server projection used by the picker
- **THEN** the command requires refreshed observations and renewed confirmation

### Requirement: Resolved settings at provider activation

The Worker SHALL obtain resolved provider settings from `azami-config` and
supply only the provider's declared non-secret values through the public
plugin contract. Provider services SHALL use the supplied values.

#### Scenario: The Worker activates an enabled provider

- **WHEN** the Worker resolves settings for an enabled provider
- **THEN** it supplies a typed settings view containing the provider's declared non-secret values
- **AND** credentials and configuration layers stay outside the view

### Requirement: Public API compatibility and dependency boundaries

The public Rust host services SHALL be additive to existing hook contracts.
The release compatibility gate SHALL check `azami-plugin` against the
configured baseline under the workspace’s minor-compatibility rule.
Providers SHALL use the public plugin contract as their only workspace
dependency. The bundled Herdr provider SHALL own native Herdr I/O.
Formation domain code SHALL remain independent of plugin services and
terminal integrations.

#### Scenario: An existing hook-only plugin builds with the expanded contract

- **WHEN** an implementation of the existing public hooks is built against the expanded API
- **THEN** it compiles without implementing Worker services or changing its existing hooks

#### Scenario: A proposed release changes the public plugin API

- **WHEN** the release gate compares the API against the configured baseline
- **THEN** an incompatible public Rust API change fails the minor-compatibility check

### Requirement: Restored foreground owner with helper processes

To restore a Herdr Claude seat in the background, the observer SHALL verify one foreground owner, its process generation, live conversation, and current window. It SHALL withhold proof if the owner is missing or duplicated, a job is stopped, or another Herdr foreground entry is named `claude` or `codex`.

Delivery SHALL separately verify the registered conversation and owning PID.

#### Scenario: The verified owner is accompanied by helpers

- **WHEN** the restored window's foreground group contains the qualified conversation owner and helper processes
- **THEN** the observer verifies the matching owner and permits the existing seat recovery path to continue

#### Scenario: The owner is ambiguous or has changed

- **WHEN** Herdr's foreground list contains an additional entry named `claude` or `codex`, omits the qualified PID, or duplicates it, or the generation, foreground state, or window fails its live check
- **THEN** the observer withholds the seat rebind evidence
