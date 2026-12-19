# Spec Delta

## ADDED Requirements

### Requirement: Reconnect a Member from a replacement Claude conversation in the same live pane

On macOS and Linux, `azami member reconnect` SHALL recover a stale
Member or coordinator only from a verified new foreground Claude
conversation on the same enrolled Node, OS user, live Herdr server
instance and canonical pane. The Worker SHALL have observed the old
Claude generation there and SHALL positively verify its exit. It SHALL
authenticate the local peer and match caller ancestry and current
conversation binding. Worker enrollment alone SHALL NOT authorize a move.

#### Scenario: A fresh Claude follows a normal exit in the same pane

- **WHEN** the Worker observed the old foreground Claude, the OS confirms its exit, and a plain new Claude in that same running Herdr pane invokes reconnect with a verified different binding
- **THEN** the Server transfers the single eligible placement in one write, preserving its Team, Member and Role, whether the caller replaces a coordinator or another Member
- **AND** the new placement can use its Tasks, Reports and retained Messages without an Operator token

#### Scenario: Claude crashes without a session hook

- **WHEN** the previously observed Claude crashes and no SessionEnd hook runs, but the Worker positively verifies the old process generation has ended and the replacement meets the same-pane requirements
- **THEN** reconnect can recover the seat without a hook from the old process

#### Scenario: Exit or continuity is unproven

- **WHEN** the old Claude is alive, the OS cannot positively establish exit, the Worker never observed the launch or lost its history, the machine or Herdr restarted, Herdr handed off through a live update, the target or OS user differs, or the requesting provider is unsupported
- **THEN** reconnect changes no placement and reports the failed evidence and the next appropriate action
- **AND** a pane label, reused PID or missing observation does not substitute for positive exit and continuity evidence

#### Scenario: The replacement identity is not ready

- **WHEN** the foreground caller exists but the Worker cannot yet verify its new native conversation binding
- **THEN** reconnect changes no placement and distinguishes waiting for a verified new binding from loss of the old process evidence

#### Scenario: The caller has more than one eligible placement

- **WHEN** the verified replacement could recover more than one placement
- **THEN** reconnect changes no placement and asks for an immutable Team ID using `--team`, revealing only Teams supported by the caller's same-pane evidence
- **AND** a selection that still leaves zero or more than one eligible placement does not select a Member arbitrarily

#### Scenario: The evidence changes during the write

- **WHEN** the Worker connection generation, enrollment, source placement or new binding revision no longer matches the checked request before the write takes effect
- **THEN** the shared writer refuses the stale request
- **AND** two requests against the same old placement cannot both advance it

#### Scenario: Old input was already admitted or is uncertain

- **WHEN** a placement is reconnected and an earlier Delivery may already have sent input, or admission lacks definitive evidence of non-submission
- **THEN** reconnect does not replay that input and late Receipts remain attached to the original attempt
- **AND** only eligible pending work follows the existing rebind rules, preserving the identity and remaining budget of an eligible Message notice
- **AND** the old placement can no longer authorize Member requests or new input admission

#### Scenario: The reconnect response is lost

- **WHEN** the verified successor reconciles the original reconnect Command ID
- **THEN** the Server checks the original intent and destination binding and reports the recorded outcome or that an outcome cannot be confirmed
- **AND** reconciliation writes no placement or Delivery and reveals no other caller's outcome
