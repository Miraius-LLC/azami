## MODIFIED Requirements

### Requirement: Interoperate with preceding compatible versions

Shared entry SHALL require confirmed support on the issuing Server. For
the shared seated Task and Team operations and Task wait covered by the
Formation CLI, a missing capability SHALL cause typed incompatibility
without fallback. Elsewhere, any retained legacy fallback SHALL require
confirmed feature absence before dispatch. An authentication failure or
uncertain mutation SHALL NOT trigger downgrade. Existing stored Events,
command outcomes, and activation behavior SHALL survive supported
rollout and rollback.

#### Scenario: A covered seated entry meets an unsupported peer

- **WHEN** the covered Unix entry cannot be served by the peer
- **THEN** the CLI returns typed incompatibility before using a standalone RPC to complete the operation

#### Scenario: A retained independent path serves a current caller

- **WHEN** a matching peer serves an independent Operator or supported non-Unix operation outside the affected routes
- **THEN** that operation preserves its authority, output, and committed effects

#### Scenario: Issuer loss after possible dispatch

- **WHEN** a replacement Server rejects the old proof after possible dispatch
- **THEN** any reconciliation requires fresh authority and the original ID and intent
