## REMOVED Requirements

### Requirement: Verify the current pane before saving the implicit socket

**Reason**: The invoking terminal context and its validation belong to
the selected adapter. Worker service registration also supports a plan
without an adapter.
**Migration**: The replacement requirement preserves the implicit
endpoint, unavailable endpoint and existing installation path checks
through the adapter contract. Migrate saved adapter settings without
changing the effective endpoint.

## ADDED Requirements

### Requirement: Verify an optional adapter endpoint before saving an implicit selection

Worker service installation SHALL support a plan without a terminal
adapter. When a selected adapter derives an implicit default endpoint
from the invoking terminal context for a new registration, the adapter
SHALL verify that context in the selected endpoint's read-only snapshot
before core writes or starts the service. The check SHALL require no
agent session ID and SHALL NOT try another endpoint.

#### Scenario: The selected endpoint cannot verify the current context

- **WHEN** the implicitly selected endpoint returns a snapshot without the invoking terminal context
- **THEN** installation stops before writing or starting the service
- **AND** the adapter explains how to select the intended endpoint

#### Scenario: The selected endpoint is unavailable

- **WHEN** the selected adapter cannot read the endpoint snapshot
- **THEN** the adapter reports the endpoint as unavailable and installation stops before writing or starting the service

#### Scenario: An existing installation path applies

- **WHEN** an endpoint was explicitly selected, no current terminal context was supplied, or a saved registration is being reused
- **THEN** installation uses the existing checks for that path

#### Scenario: No adapter is selected

- **WHEN** a user installs the Worker without an optional terminal adapter
- **THEN** the service plan omits the adapter endpoint and the Worker can start

### Requirement: Report when plugin settings take effect on the Worker

A plugin setup change SHALL preserve the effective endpoint when
migrating a saved service plan, explicit setting or launch-time
override. Setup SHALL report whether the running Worker reflects the
approved configuration. If a restart or correction is required, setup
SHALL identify the necessary existing operation or configuration source.

#### Scenario: A plugin is added or removed while a Worker is running

- **WHEN** the approved configuration differs from the running configuration
- **THEN** setup reports the Worker change pending and identifies the existing steps to apply it
- **AND** Core continues providing the Worker service while the plugin change is pending

#### Scenario: Restart applies an approved managed Worker plan

- **WHEN** an approved adapter change can be applied and the user restarts the managed Worker
- **THEN** the existing restart flow updates the managed service definition and matching manifest before starting the replacement
- **AND** status reports applied only after the current delivery child reports the approved effective endpoint or confirms the adapter is absent

#### Scenario: Restart a stopped Worker while the approved adapter is unavailable

- **WHEN** the managed Worker is stopped and the approved adapter endpoint cannot be resolved or reached
- **THEN** restart starts the Worker from its verified saved definition
- **AND** status reports the adapter settings as pending

#### Scenario: Both endpoints respond while the old Worker is running

- **WHEN** the saved plan has changed but the current child still reports the original endpoint and both endpoints are reachable
- **THEN** status continues to report pending
- **AND** a missing or stale report also leaves the change pending

#### Scenario: A plugin endpoint setting is migrated

- **WHEN** migration resolves a saved plan, explicit setting or launch-time override
- **THEN** the Worker uses the same effective endpoint after that migration
- **AND** an override retains its launch scope
- **AND** if the effective endpoint cannot be verified, setup preserves the current running service and identifies the configuration to repair

### Requirement: Limit Worker status to explicitly enabled terminal adapters

Worker status SHALL report endpoint availability only for an adapter
explicitly enabled in the managed Worker's local configuration. An
availability check SHALL establish whether the endpoint responds without
subscribing or verifying windows or conversations.

#### Scenario: Managed Worker is running

- **WHEN** Worker status has a saved enabled endpoint and a running managed Worker
- **THEN** it reports the latest observation result and time for that endpoint from the existing local Worker reply
- **AND** it reports unknown when the Worker has no matching observation without contacting the adapter directly

#### Scenario: Selected executable changes while the Worker is running

- **WHEN** the running Worker reports the build of its delivery child
- **THEN** status uses that build for the running child and reuses it for the selected executable only while the selected file identity matches

#### Scenario: Bundled adapter without approval or with disabled approval

- **WHEN** Worker status is read before an adapter is enabled, or after it is disabled while the saved service still points to its former endpoint
- **THEN** text and JSON omit availability and endpoint details
- **AND** status performs no request to that endpoint

#### Scenario: Enabled adapter responds with no windows

- **WHEN** an explicitly enabled adapter returns a valid empty view
- **THEN** Worker status reports the endpoint as available
- **AND** the result describes endpoint responsiveness independently of Worker admission and Server connectivity
