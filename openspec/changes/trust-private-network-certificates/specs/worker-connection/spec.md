## ADDED Requirements

### Requirement: Join a server through approved Worker enrollment

`azami worker join <server>` SHALL use [shared server approval](../server-client/spec.md#requirement-enroll-clients-and-workers-through-server-approval).
A successful join SHALL grant only Worker scope and keep the existing
authenticated Node binding on reconnect.

#### Scenario: Approve a Worker

- **WHEN** an Operator approves a pending Worker through shared server approval
- **THEN** the original Worker obtains a credential limited to Worker scope
- **AND** reconnecting with that credential resumes the same Node identity

#### Scenario: Preserve the Node through re-pairing

- **WHEN** an enrolled Worker successfully re-pairs to the same origin after a certificate change
- **THEN** the server binds the replacement credential to the same Node
- **AND** existing Runs keep their association with that Node
