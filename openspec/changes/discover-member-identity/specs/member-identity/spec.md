# Member identity

## Purpose

Let an agent discover its verified active Member seats and find an existing
Member command form without needing or assuming Operator authority.

## ADDED Requirements

### Requirement: Discover all active seats for the verified caller

The CLI SHALL expose `azami member current` without command arguments or an
Operator token. It SHALL list all current seats for the verified local
binding, excluding ended Runs, without selecting an actor. JSON SHALL
provide sorted `result.seats` with `run_id`, `member_id`, `role`, and
per-seat `next_commands` for explicit Member status.

#### Scenario: Discover one or several seats

- **WHEN** a verified caller has one or several active seats
- **THEN** member current returns all matching seats sorted by Run ID then Member ID with exit 0
- **AND** multiple seats require explicit Run and Member selection for later commands
- **AND** result-level guidance is null and result-level next_commands is empty
- **AND** each seat carries a shell-quoted, clap-supported Member status command with that seat's explicit Run and Member selectors, also shown in terminal output

#### Scenario: No active seat remains

- **WHEN** local binding verification succeeds but no matching current seat exists, including when all matching Runs ended
- **THEN** member current succeeds with an empty seats array
- **AND** guidance asks the caller to have the Operator or coordinator seat the agent and next_commands contains azami member current for rechecking afterward
- **AND** the result does not expose ended Runs

### Requirement: Verify discovery through the Worker boundary

Discovery SHALL use the enrolled Worker's authenticated Node and fresh
local pane/session verification, matched to current server observations
and seating. A selected pane SHALL match live observations; discovery SHALL
NOT claim calling-process identity or isolation within the trusted OS user.
Discovery SHALL NOT expose credentials, create Events, change seats, or
supply authority for a subsequent command.

#### Scenario: Select another real pane within the trusted OS user

- **WHEN** a user with access to the enrolled Worker credential selects another real pane on that Node through HERDR_PANE_ID
- **AND** its unique local observation and current server binding match
- **AND** any supplied Claude Code caller session matches that observation
- **THEN** discovery returns that selected pane's active Run, Member and Role
- **AND** it does not claim that the invoking process originated in that pane or prevent impersonation within the same OS user

#### Scenario: Reject an inconsistent Claude Code caller session

- **WHEN** Claude Code supplies a caller session ID and it differs from the current Claude session observed in the selected pane
- **THEN** the CLI refuses Member reads and writes before requesting authority from the Server
- **AND** it tells the caller to ask a person to resume from the correct pane and verify the seat without disclosing either session ID

#### Scenario: Reject absent or replaced binding

- **WHEN** the pane is absent, ambiguous, changed, stale, or cannot be verified locally or against the authenticated Node
- **THEN** discovery returns the owning typed Member connection failure without displaying seats
- **AND** it does not fall back to Operator credentials or return an empty successful result

#### Scenario: Keep reads complete and scoped

- **WHEN** discovery reads current seats for a verified binding
- **THEN** it returns only that Node and binding's active occupants
- **AND** a failed or incomplete read returns no partial seat list
- **AND** a later Member command verifies its own credential and current authority

### Requirement: Guide definitive rejections without communication

For definitive Operator authentication or actor rejections, the CLI SHALL
put `azami member current` first in next_commands, once, without extra IPC or
network communication. It SHALL preserve original code, exit, retry safety,
and remaining next commands in relative order, and SHALL NOT discover seats or rerun the
rejected command. Message text SHALL remain unchanged except for credential
provenance wording owned by `explain-cli-mistakes`.

#### Scenario: Add a static next command

- **WHEN** an Operator invocation fails with client_authentication_failed or run_actor_required, including missing local Operator credentials
- **THEN** the diagnostic puts azami member current first and only once, followed by the remaining existing next commands in their original relative order
- **AND** rendering it performs no provider, Worker or server calls and requires no pane or capability verification

#### Scenario: Offer identity inspection without a Member form

- **WHEN** pane list or another Operator command without a Member equivalent is definitively rejected with an eligible code
- **THEN** it receives the same static azami member current next command
- **AND** the diagnostic does not invent a Member form of the rejected command

#### Scenario: Keep uncertain and Member outcomes unchanged

- **WHEN** a command already uses Member authority, has an uncertain outcome, or fails outside the eligible rejection codes
- **THEN** its diagnostic remains unchanged except for definitive Member binding-rejection guidance owned exclusively by `explain-cli-mistakes`
- **AND** that exception preserves opaque Run/Member rejection, code, exit and retry safety; no discovery, extra communication or actor-switch retry occurs
- **AND** this change owns discovery and the static Operator hint; `explain-cli-mistakes` owns credential provenance wording and the static Member hint, with hints deduplicated

#### Scenario: Separate explicit discovery from the original rejection

- **WHEN** the caller follows the hint and member current fails verification
- **THEN** member current reports its own typed failure without revising the previous command's diagnostic or executing it again

### Requirement: Preserve compatibility and presentation contracts

The discovery API SHALL be an additive capability-gated Worker read.
Existing Member issuance and Operator command behavior SHALL remain
available to older clients. Terminal guidance SHALL follow the display
language and JSON guidance SHALL remain English without credential values.

#### Scenario: Connect to a server without discovery support

- **WHEN** an explicit member current reaches a server without the discovery capability
- **THEN** it returns client_protocol_incompatible, exit 13, retry_safe false, and azami --version guidance
- **AND** a rejected Operator command still receives the static member current hint without probing server support

#### Scenario: Render identity without secrets

- **WHEN** the same discovery result or supplemented rejection is rendered with English and Japanese preferences
- **THEN** terminal guidance is localized and JSON fields and English guidance are identical
- **AND** tokens, preparation proofs, and raw session IDs are absent from output

### Requirement: Omit Member selectors for one verified seat in v0.0.3

Member-mode commands SHALL allow omitted `--run` and/or `--as-member` in the required second stage of v0.0.3. They SHALL fill missing selectors only from one complete verified active seat and require supplied selectors to match. Explicit selectors SHALL retain existing verification. Dual-authority commands SHALL require explicit Member-mode intent, never infer it from missing Operator credentials.

#### Scenario: Resolve one seat before dispatch

- **WHEN** an intentionally invoked Member-mode command omits one or both selectors and discovery verifies exactly one active seat matching any supplied selector
- **THEN** missing selectors are filled from that seat
- **AND** normal Member credential exchange and current-authority checks still apply before dispatch

#### Scenario: Reject ambiguous or unavailable selection

- **WHEN** selectors are omitted and discovery returns zero or multiple seats matching the supplied selectors, a supplied selector mismatches, or verification fails
- **THEN** the command stops before dispatch with a typed actionable failure and member current guidance
- **AND** it does not choose between multiple matching seats, overwrite supplied IDs, or fall back to Operator authority

#### Scenario: Retain the discovered binding through dispatch

- **WHEN** selector inference verifies a seat and its origin, pane and session
- **THEN** the invocation retains that binding through credential preparation and renewal
- **AND** a changed origin, pane or session stops the command before its write, even when Run and Member IDs are unchanged

#### Scenario: Distinguish selection from authorization after a failure

- **WHEN** a command fails after its Run and Member have been selected
- **THEN** terminal and JSON diagnostics retain the selected IDs and identify them as selection rather than write authorization
- **AND** no selected IDs are inferred or displayed when selection itself fails
