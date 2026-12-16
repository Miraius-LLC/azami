# Formation CLI

## Purpose

Provide command-line access to authorized Formation operations and their
recorded outcomes for people and agents.

## ADDED Requirements

### Requirement: Expose one Formation intent per invocation

The CLI SHALL expose `task create`, `report`, `run status`, and `inbox`, and SHALL
expose pane inspection as `pane list` and group start, seating, and end
under `run`. Each
invocation SHALL express one intent. The CLI SHALL obtain observable
pane, session, and revision values from the system. Explicit selectors
SHALL identify the intended logical work or seating selection. The CLI
SHALL use clap as the source for parsing, help, and completion.

#### Scenario: Resolve the caller and target without raw observations

- **WHEN** a seated Member invokes `report` for an intended Assignment
- **THEN** the CLI resolves its verified context without accepting raw pane, session, or revision inputs

#### Scenario: Ask for an unambiguous logical target

- **WHEN** the CLI cannot determine one intended target from the supplied intent and authorized context
- **THEN** it returns actionable guidance for selecting the target and performs no mutation

### Requirement: Continue reports for the selected Task

The CLI SHALL use a report page token only to resume the selected Task.

#### Scenario: Reject a continuation from another Task

- **WHEN** a caller reads a Task with a token from another Task
- **THEN** the Server rejects the token within the authorized report read and returns no page
- **AND** the CLI offers a first-page command for the selected Task and Team with the same page size

#### Scenario: Start over after an invalid report token

- **WHEN** the supplied report page token is malformed
- **THEN** the CLI identifies the rejected token option and offers the same read from the first page
- **AND** the diagnostic retains the same classification in terminal and JSON output

### Requirement: Authenticate Formation commands as their actual actor

An Operator SHALL use their own Client credential. A Member SHALL use
a short-lived Member token issued under the Worker contract for the
verified pane and session. The CLI SHALL pass the acting credential
through the shared client. The server SHALL enforce its scope and
check current authority. Secrets SHALL stay out of argv and output.

#### Scenario: Reject an obsolete Member binding

- **WHEN** a Member token is expired or its scoped session binding has been replaced
- **THEN** the request fails without writing an Event
- **AND** the CLI uses `client_member_credential_rejected` under the shared client contract and directs the caller to restore the Worker binding and inspect Run state
- **AND** recovery preserves the actor and does not replay the mutation

#### Scenario: Preserve Operator identity

- **WHEN** the Run's Operator uses an authorized lifecycle command
- **THEN** its recorded actor is the Operator authenticated by the Client credential

### Requirement: Inspect observed panes before starting a Run

The CLI SHALL expose `pane list` to read the authorized picker view using
the Operator's shared Client without a Run ID. It SHALL display each
observed pane's Node ID, pane ID, label, freshness, and binding revision
when available. JSON output SHALL put the list under `result.panes`.

#### Scenario: Inspect observations without changing a Run

- **WHEN** an authenticated Operator invokes `azami pane list` before starting a Run
- **THEN** the CLI reads the server's picker view and displays the available observations
- **AND** the command creates no Run or Ledger Event

### Requirement: Explain observed pane seating readiness

The CLI SHALL explain each pane's seating readiness using only the
existing picker response. It SHALL preserve existing JSON fields and add
`seating` with `status`, `guidance`, and `next_commands` to each
`result.panes` row. Terminal guidance SHALL be localized and JSON guidance
SHALL be English. Status and next commands SHALL be language-independent.

#### Scenario: Keep pane guidance read-only

- **WHEN** a successful pane read contains ready, unready, or unknown rows, or no rows
- **THEN** the listing remains a successful read and an empty view remains an empty list
- **AND** displaying guidance submits no agent input and changes no seating
- **AND** a failed observation request retains the existing command-failure contract

#### Scenario: Explain a pending native session before seating

- **GIVEN** a current pane has no session and has the recognized `IdentityPending` reason with `InteractWithAgent` recovery action
- **WHEN** the Operator runs `azami pane list`
- **THEN** the row has seating status `identity_pending`
- **AND** guidance says to leave pane input to a human, ask them to complete the first turn in that pane, and then refresh seating
- **AND** `next_commands` contains `azami pane list`

#### Scenario: Identify every pending seat in a seating batch

- **GIVEN** one or more requested Roles target uniquely labeled, current, vacant panes whose session identities are pending
- **WHEN** the CLI validates seats for `azami team create` or `azami member add` using one pane view
- **THEN** it reports duplicate or otherwise invalid selections before reporting pending identity
- **AND** when pending identity alone blocks the batch, it lists each pending Role and pane label, explicitly says to send no input to those panes, and asks a human to complete the first turn in each pane before retrying
- **AND** it submits no seating changes or pane input for the refused batch
- **AND** enrolled creation may diagnose pending identity only within its authorized vacant-pane view

#### Scenario: Do not present stale evidence as current readiness

- **GIVEN** a pane's freshness is stale, including a row retaining a revision or a pending-identity issue
- **WHEN** the Operator reads the pane list
- **THEN** the row has seating status `stale` and says that current seating cannot be confirmed
- **AND** guidance asks the Operator to inspect the intended pane and refresh with `azami pane list`, which is the sole next command
- **AND** the row does not claim that completing a first turn will fix the stale observation

#### Scenario: State uncertainty without guessing a cause

- **GIVEN** a row has unavailable or unknown freshness, missing binding evidence without the recognized pending-identity pair, an unknown issue or recovery action, or inconsistent evidence
- **WHEN** the row does not match the stale or recognized pending-identity cases
- **THEN** its seating status is `unknown` and guidance explicitly says that readiness and its reason cannot be determined
- **AND** guidance asks the Operator to inspect the intended pane and refresh with `azami pane list`, which is the sole next command
- **AND** the CLI does not invent a session failure or suggest bypassing binding verification

#### Scenario: Recognize a current binding after refresh

- **GIVEN** a current pane has a nonempty session ID and binding revision and no seating issue
- **WHEN** the Operator reads or refreshes the pane list
- **THEN** its seating status is `ready`, its guidance is null, and its next commands are empty
- **AND** readiness describes only the observed binding, leaving label selection and server seating preconditions unchanged

#### Scenario: Preserve machine output while adding guidance

- **WHEN** the same pane view is rendered as JSON with English and Japanese display preferences
- **THEN** both outputs have identical seating status, English guidance, and next commands
- **AND** existing `node_id`, `pane_id`, `label`, `freshness`, and `binding_revision` values and nullability are unchanged under `result.panes`
- **AND** the protocol and existing authentication and command-failure classifications remain unchanged

### Requirement: Apply Run start seating and end through the lifecycle

Only an Operator SHALL start the first Run of a Formation. A current
coordinator Member SHALL be allowed to start a follow-on Run of the same
Formation for its existing Operator. The Run's Operator and current
coordinator Member SHALL each be allowed to change seating or end the Run
under the lifecycle preconditions. The server SHALL record the
authenticated actor of each committed command.

#### Scenario: Start a follow-on Run as coordinator

- **WHEN** a current coordinator Member requests another Run of the Formation from their active source Run
- **THEN** the server derives the same Formation and owning Operator, applies initial seating under the lifecycle contract, and records the Member as the actor

#### Scenario: Refuse a start outside coordinator authority

- **WHEN** a Member tries to create the first Run, start a different Formation, or start after losing coordinator authority
- **THEN** the server rejects the command without creating a Run

#### Scenario: Exchange the occupants of two Roles

- **GIVEN** an Operator manages an active Run with two occupied Roles eligible for reseating
- **WHEN** the Operator invokes `azami run seat` for that Run with `--reseat first=second --reseat second=first`
- **THEN** the CLI submits one seating plan using the current seating and binding revisions from the server view
- **AND** the server exchanges both Roles atomically, preserving each Member's identity and session binding

#### Scenario: Preserve seating preconditions

- **WHEN** an Operator or current coordinator Member confirms a seating plan after an affected binding, seating, or an affected Member's open Assignments change
- **THEN** the server rejects the stale plan without partial seating or handover
- **AND** the CLI directs the caller to refresh and confirm the plan

#### Scenario: Enforce Run end prerequisites

- **WHEN** an authorized caller requests Run end while a lifecycle prerequisite remains unmet
- **THEN** the Run stays active and the CLI exposes the reason and a next action

### Requirement: Record Assignments and reports with shared operations

The CLI SHALL submit Assignment creation and reporting through the
shared client to the server's shared application operations. A current
coordinator Member SHALL supply a summary, scope, and acceptance
criteria when assigning a seated Member. Reporting SHALL use the
current assignee's verified Member identity. A report SHALL preserve
its recorded author and remain distinct from acknowledgment, Delivery
Receipts, and Assignment closure.

#### Scenario: Assign and report through the CLI

- **WHEN** the coordinator assigns work and the current assignee reports its result
- **THEN** the server records the Assignment and report with their actors

#### Scenario: Reject a report outside the current Assignment

- **WHEN** a Member outside the Assignment attempts to report on it
- **THEN** the server rejects the report without appending an Event

### Requirement: Recover recorded state through status and inbox

The CLI SHALL read authorized Run state through `run status` and authorized
recipient records through `inbox`. Inbox SHALL return bounded results
with continuation where applicable. These Ledger-backed reads SHALL
expose recorded work and notices independently of pushed notification
success. Reads SHALL preserve the distinction between a committed fact,
pending delivery, and a confirmed Receipt.

#### Scenario: Recover state after a missing notification

- **WHEN** an authorized client reconnects after a pushed notification is unavailable
- **THEN** status or inbox exposes the relevant recorded state and its available Delivery evidence

#### Scenario: Read the recorded conditions for an incoming Assignment

- **WHEN** an authorized recipient reads an Assignment in the inbox
- **THEN** terminal output identifies its recorded allowed paths and acceptance criteria when present
- **AND** machine output retains the existing structured touching and acceptance fields

### Requirement: Read recorded Assignment reports

The CLI SHALL expose `azami task reports ASSIGNMENT --run RUN
--as-member MEMBER` as an authorized read through the shared client.
It SHALL show reports in ledger order with their author, kind, and retained
body. It SHALL expose the server's page token when more reports are
available and preserve metadata when the server omits an expired body.

#### Scenario: Read a result before closing an Assignment

- **WHEN** the coordinator reads an Assignment after its assignee records progress and a result
- **THEN** the CLI presents both reports in order, with their author and retained body
- **AND** following a page token continues after the preceding page
- **AND** reading the reports appends no Run Events

### Requirement: Preserve mutation identity across retries

The CLI SHALL preserve a mutation's command ID and intent under the
shared client retry contract. After possible dispatch without a resend
guarantee, it SHALL report the outcome as uncertain and direct the
caller to inspect recorded state.

#### Scenario: Recover a committed mutation with retry protection

- **WHEN** a report response is lost and the negotiated contract guarantees retry safety
- **THEN** a retry with the original command identity returns the recorded result without appending another report

#### Scenario: Inspect an uncertain mutation

- **WHEN** the client reports that a mutation may have committed without a resend guarantee and the CLI exposes a relevant status or inbox command
- **THEN** the CLI preserves the failure code and directs the caller to inspect with status or inbox
- **AND** retry safety is false in both terminal and JSON output

#### Scenario: Inspect a Run after an uncertain end

- **WHEN** the client cannot tell whether Run end committed
- **THEN** the CLI preserves `client_outcome_unknown` and retry safety remains false
- **AND** the next command reads the affected Run with `azami run status`

### Requirement: Present actionable outcomes in text and JSON

Failure output SHALL include the registered enum code, retry safety,
next commands, and the registered process exit status. The CLI SHALL
offer JSON for success and failure. It SHALL render terminal prose in the
selected presentation language and JSON diagnostic text in English through
shared i18n. An explicit `--lang` SHALL appear immediately after the
executable.

#### Scenario: Keep JSON diagnostics independent of presentation language

- **WHEN** a caller repeats the same failing invocation against the same server state with a leading `--lang ja` and then `--lang en`
- **THEN** the terminal diagnostics use the selected language
- **AND** in JSON mode both invocations return identical fields and values, including English diagnostic text

#### Scenario: Reject a misplaced language option

- **WHEN** a caller places `--lang` after a subcommand
- **THEN** the CLI returns the registered argument failure

### Requirement: Use the owning contract for failure mapping

The CLI SHALL use the Run lifecycle mapping for
`ledger_command_conflict` and the shared client mapping for
`client_deadline_exceeded`, `client_unavailable`, and
`client_outcome_unknown`. The process exit status and JSON
`exit_code` SHALL come from the same mapping.

#### Scenario: Retry committed seating after observations change

- **GIVEN** a seating command has committed with a recorded selection intent
- **WHEN** the authorized caller repeats the same command ID, Run, and selection
- **THEN** the CLI returns the recorded success before resolving current selections
- **AND** the server records no additional seating events
- **AND** a legacy record without a selection intent follows the resolved-plan replay contract

#### Scenario: Reuse a command identity for changed seating

- **WHEN** a caller submits a different seating plan using an already recorded command ID
- **THEN** the CLI reports `ledger_command_conflict` with the Run lifecycle exit status in the process result and in JSON
- **AND** it marks the invocation unsafe to retry and directs the caller to inspect the recorded outcome

#### Scenario: Classify a client failure

- **WHEN** the shared client reports a deadline, connection, or uncertain outcome failure
- **THEN** the CLI preserves that classification and uses the exit status and retry safety from the client contract
