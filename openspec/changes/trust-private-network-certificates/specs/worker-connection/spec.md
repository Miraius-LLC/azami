## ADDED Requirements

### Requirement: Provision HTTPS trust for Worker registration

The Server-side export SHALL contain the configured public CA certificate
and canonical HTTPS origin. The Worker import SHALL report that origin and
save trust locally for the same origin, including its port. The code
registration and reconnect paths SHALL use the imported CA only at that origin
and retain TLS chain, server identity, and validity checks. Endpoints
without an imported CA SHALL retain the existing transport policy.

#### Scenario: Join and restart with a provisioned CA

- **WHEN** the Worker imports the trusted export and joins the HTTPS origin with a valid registration code
- **THEN** enrollment succeeds, and the Worker can restart with the saved credential and the same Node ID

#### Scenario: The private endpoint fails verification

- **WHEN** the CA is wrong, the certificate is invalid for the endpoint or expired, or the private endpoint uses a different origin or port
- **THEN** TLS verification fails before sending registration proof or a Worker credential

### Requirement: Join a server through approved Worker enrollment

Interactive `azami node add SERVER` SHALL use approved code registration. A successful join SHALL grant only Worker scope
and preserve the authenticated Node binding on reconnect. Approval,
negotiation, or trust errors SHALL NOT switch to legacy enrollment.

#### Scenario: Approve a Worker

- **WHEN** an Operator approves a pending Worker through [shared server approval](../server-client/spec.md#requirement-require-live-verification-before-approving-enrollment)
- **THEN** the original Worker obtains a credential limited to Worker scope
- **AND** reconnecting with that credential resumes the same Node identity

#### Scenario: Preserve the Node through credential replacement

- **WHEN** an enrolled Worker successfully re-pairs to the same origin with verified authority for the existing Node
- **THEN** the server binds the replacement credential to the same Node
- **AND** existing Runs keep their association with that Node
