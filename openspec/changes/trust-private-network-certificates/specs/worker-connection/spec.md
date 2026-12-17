## ADDED Requirements

### Requirement: Join a server through approved Worker enrollment

Interactive Interactive `azami worker join <server>` SHALL default to shared server
approval when supported. A successful join SHALL grant only Worker scope
and preserve the authenticated Node binding on reconnect. Approval,
negotiation, or trust errors SHALL NOT switch to legacy enrollment.

#### Scenario: Explicit legacy input during the transition

- **WHEN** a caller invokes the legacy input path during the [two-release transition](../server-client/spec.md#requirement-retire-pre-issued-worker-pairing-in-two-releases)
- **THEN** Worker join preserves its existing explicit-input and Server validation behavior

#### Scenario: Approve a Worker

- **WHEN** an Operator approves a pending Worker through [shared server approval](../server-client/spec.md#requirement-require-live-verification-before-approving-enrollment)
- **THEN** the original Worker obtains a credential limited to Worker scope
- **AND** reconnecting with that credential resumes the same Node identity

#### Scenario: Preserve the Node through re-pairing

- **WHEN** an enrolled Worker successfully re-pairs to the same origin with verified authority for the existing Node
- **THEN** the server binds the replacement credential to the same Node
- **AND** existing Runs keep their association with that Node
