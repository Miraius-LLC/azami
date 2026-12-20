## ADDED Requirements

### Requirement: Codex delivery checks its thread store

The Worker SHALL verify the exact pane thread before admission when it can
pin the queue RPC to the same Codex endpoint. An inconclusive lookup
SHALL preserve the existing binding and admission checks.

#### Scenario: The selected executable cannot see the pane thread

- **WHEN** the pinned Codex endpoint reports that the pane thread is absent
- **THEN** the Worker defers delivery without requesting input admission or issuing the queue RPC
- **AND** the delivery and Member observation show the store diagnostic

#### Scenario: The queue RPC fails after admission

- **WHEN** the Worker's Codex queue RPC fails or its reply is unavailable
- **THEN** the Worker records a fixed diagnostic category
- **AND** it preserves the uncertain outcome without recording the input body or the raw response

#### Scenario: An unadmitted Message notice reaches a missing Codex thread

- **WHEN** the pinned endpoint reports that the pane thread is absent before the notice is bound or admitted
- **THEN** the Worker SHALL use the existing bounded notice retry
- **AND** sender lookups SHALL show the cause during retries and after expiry
- **AND** the first successful admission SHALL permit only one input
