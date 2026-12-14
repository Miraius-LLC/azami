# Formation CLI delta

## MODIFIED Requirements

### Requirement: Expose one Formation intent per invocation

The CLI SHALL expose `task create`, short `report` and `inbox` entries,
`pane list`, and Run operations including `run status` directly below
`azami`, without a `formation` prefix. Removed spellings SHALL fail
normal argument validation. Each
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

### Requirement: Inspect observed panes before starting a Run

The CLI SHALL expose `pane list` to read the authorized picker view using
the Operator's shared Client without a Run ID. It SHALL display each
observed pane's Node ID, pane ID, label, freshness, and binding revision
when available. JSON output SHALL put the list under `result.panes`.

#### Scenario: Inspect observations without changing a Run

- **WHEN** an authenticated Operator invokes `azami pane list` before starting a Run
- **THEN** the CLI reads the server's picker view and displays the available observations
- **AND** the command creates no Run or Ledger Event

### Requirement: Recover recorded state through status and inbox

The CLI SHALL read authorized Run state through `run status` and authorized
recipient records through `inbox`. Inbox SHALL return bounded results
with continuation where applicable. These Ledger-backed reads SHALL
expose recorded work and notices independently of pushed notification
success. Reads SHALL preserve the distinction between a committed fact,
pending delivery, and a confirmed Receipt.

#### Scenario: Recover state after a missing notification

- **WHEN** an authorized client reconnects after a pushed notification is unavailable
- **THEN** run status or inbox exposes the relevant recorded state and its available Delivery evidence

#### Scenario: Read the recorded conditions for an incoming Assignment

- **WHEN** an authorized recipient reads an Assignment in the inbox
- **THEN** terminal output identifies its recorded allowed paths and acceptance criteria when present
- **AND** machine output retains the existing structured touching and acceptance fields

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
- **THEN** the CLI preserves the failure code and directs the caller to inspect with run status or inbox
- **AND** retry safety is false in both terminal and JSON output

#### Scenario: Inspect a Run after an uncertain end

- **WHEN** the client cannot tell whether Run end committed
- **THEN** the CLI preserves `client_outcome_unknown` and retry safety remains false
- **AND** the next command reads the affected Run with `azami run status`


## ADDED Requirements

### Requirement: Expose explicit resource actions without lengthening routine Member commands

The CLI SHALL advertise `task create`, `pane list`, `run status`,
`server start`, `server check-ready`, `worker start`, `hooks install`,
and `hooks uninstall`. Other existing public actions SHALL keep their
names. `report` and `inbox` SHALL remain canonical top-level commands
without a required resource prefix or additional verb.

#### Scenario: Find an action by its object

- **WHEN** a user reads the relevant resource help
- **THEN** task lists create, close, cancel, and reports; pane lists list; run lists start, seat, status, abandon-input, and end
- **AND** server lists start, check-ready, and migrate; worker lists start, join, recover, pairing, and revoke; hooks lists install and uninstall; config lists explain

#### Scenario: Submit a frequent Member operation

- **WHEN** a Member uses report or inbox with the post-rename options and existing input channels
- **THEN** the invocation remains supported and visible in top-level help without additional command words

### Requirement: Reject removed command forms through ordinary argument validation

Removed command forms SHALL fail the existing argument-error path without
operation dispatch. The CLI SHALL use normal clap parsing without custom
upgrade handlers, redirects, replacement hints, or alternate parsers for
removed syntax.

#### Scenario: Invoke a removed form

- **WHEN** a caller uses any assign form (including create, close, cancel, or reports), status, run panes, bare server or worker startup, server --check-ready, install hooks, or uninstall hooks
- **THEN** the CLI reports the normal argument error with the existing code and exit status
- **AND** it does not start a service, mutate state, or translate the invocation to another operation

### Requirement: Preserve unchanged agent entry points

Report and inbox SHALL retain their top-level command paths. Their arguments SHALL follow the contract after `rename-assignment-to-task`, including `report --task` rather than `--assignment`. Installed private hook-receipt paths, arguments, and input behavior SHALL remain unchanged and hidden; this layout change SHALL not require hook reinstallation.

#### Scenario: Use the post-rename report and inbox forms

- **WHEN** an agent invokes report or inbox with the post-rename arguments, including --task where Task selection is supported
- **THEN** the invocation is accepted without an additional command prefix or verb
- **AND** old Worker report instructions using --assignment require correction under the rename's upgrade policy; unchanged command paths do not imply argument compatibility

#### Scenario: Keep installed receipt handlers working

- **WHEN** an existing installed handler invokes a supported private hook-receipt form
- **THEN** it uses the existing private receipt behavior without reinstalling the handler
- **AND** the private route is absent from help

### Requirement: Update recovery command strings without changing failure structure

Recovery guidance SHALL use only the selected new command paths in both
terminal and JSON output. Using the post-rename contract from `rename-assignment-to-task` as the baseline, layout changes SHALL preserve JSON field
names and non-command values, error codes, retry safety, exit statuses,
and output streams. Command strings in next_commands and other
diagnostic fields SHALL change to the new forms. Success result
contracts and operation semantics SHALL remain unchanged.

#### Scenario: Receive a recovery action after a failure

- **GIVEN** a fixed post-rename operation response and command identity
- **WHEN** a caller receives a diagnostic containing a moved command
- **THEN** that command uses the new path while its target and retry identity remain intact
- **AND** JSON changes only in command strings, with the same error code, retry safety, and exit status

### Requirement: Advertise only canonical routes in grouped help

Top-level help SHALL show resource groups and short Member commands
under Commands, and server, worker, config, and hooks under Advanced.
Advanced SHALL be a help heading, not a command prefix. Help listings,
usage alternatives, and examples SHALL omit removed routes and
implicit actions. Help SHALL retain the existing language-selection
rules and derive available commands from clap definitions.

#### Scenario: Read top-level help

- **WHEN** a user requests top-level help
- **THEN** Commands includes run, task, pane, report, inbox, and the standard help entry
- **AND** Advanced lists server, worker, config, and hooks
- **AND** removed status, install, uninstall, and private hook-receipt are not listed

### Requirement: Place Member discovery under member current

When Member discovery is delivered, its canonical location SHALL be
`azami member current` and member SHALL appear in Commands. Its
identity discovery, authorization, output, and failure behavior SHALL
be defined by discover-member-identity. This layout change SHALL not
introduce an alternative identity operation or advertise an unavailable
implementation.

#### Scenario: Include the separately delivered discovery operation

- **WHEN** discover-member-identity is integrated
- **THEN** member current appears at the top-level member resource location
- **AND** no formation prefix is required
