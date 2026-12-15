## ADDED Requirements

### Requirement: Recover a command within its original deadline

During an approved single-Server development replacement, the client SHALL
wait and repeat a transiently blocked operation only when transport or a
recognized Server response establishes that the operation did not reach
execution. The original deadline, authority, Command ID, and input SHALL
apply across recovery. For a possibly dispatched write, the client SHALL
reconcile the original Command ID with the original authority before taking
another write action.

#### Scenario: Resume an operation after definitive pre-execution unavailability

- **WHEN** the connection cannot be established before dispatch or the Server returns a recognized transient pre-execution refusal
- **THEN** the client waits within the remaining command deadline and repeats the original operation without changing its authority or input
- **AND** a transport failure after possible write dispatch does not by itself authorize resubmission

#### Scenario: Reprepare the original seat after restart

- **WHEN** an authenticated preparation identifies missing current observation evidence for the pinned seat, or the Server confirms before execution that this invocation's preparation has expired across replacement
- **THEN** the client waits within the original deadline and revalidates the original placement and local binding before resuming the original command
- **AND** an authorization refusal, changed binding, or opaque credential rejection ends the command immediately

#### Scenario: Reconcile a write whose reply is missing

- **WHEN** a write may have committed but its response was not observed
- **THEN** the client resolves the matching recorded result with the original Command ID and authority
- **AND** an inconclusive lookup leaves the result unknown without submitting another write
- **AND** an original operation proven unwritten may be submitted with the original Command ID before the deadline

#### Scenario: Report a prolonged outage

- **WHEN** a retryable interruption continues until the command's existing deadline
- **THEN** the CLI exits within that deadline using its typed deadline or outcome-unknown diagnostic and preserves the original Command ID for recovery
- **AND** it prints at most one localized waiting notice on interactive stderr after one second and keeps noninteractive and JSON output free of waiting notices
