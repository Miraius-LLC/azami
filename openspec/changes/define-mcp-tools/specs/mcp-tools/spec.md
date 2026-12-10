# MCP tools delta

## Purpose

Define the Formation MCP endpoint planned after v0.0.2.

## ADDED Requirements

### Requirement: Publish the Phase 1 MCP tool allowlist

The Phase 1 `azami mcp` endpoint SHALL advertise the following tools over
stdio. Each tool SHALL invoke one intent from the
corresponding CLI command.

#### Scenario: Discover tools for a Formation Run

- **WHEN** a client requests the Phase 1 tool list
- **THEN** the endpoint advertises the seven listed intents and their input and output schemas
- **AND** the list excludes Member seating, other Run and Node management actions, and local setup and administration

| Tool | CLI intent | Successful result |
| --- | --- | --- |
| `azami_report` | Record progress or a result for an Assignment. | Recorded report identity. |
| `azami_send` | Send a Message to a recipient in a Run. | Recorded Message identity and the Delivery outcome recorded for the command. |
| `azami_inbox` | Read incoming Messages. | A bounded page of Messages and any continuation token. |
| `azami_status` | Inspect the current state of a Run. | The Run status view. |
| `azami_run_start` | Start a Run from Formation TOML. | Run identity and recorded start version facts. |
| `azami_assign` | Give a Member bounded work with acceptance criteria. | Recorded Assignment identity. |
| `azami_node_list` | Inspect Nodes available to a Run. | The visible Nodes and their available resource information. |

### Requirement: Derive MCP schemas from shared command types

MCP SHALL derive its input schema from the typed argument record used by
the corresponding clap command. It SHALL derive its output schema from
the shared CLI JSON success and failure types. Both entry points SHALL
use the same argument defaults and validation. The output schema SHALL
have an object root and describe both the success object under `result`
and the shared failure report at the root.

#### Scenario: Submit the same report through either interface

- **WHEN** a client supplies the same report intent through the CLI and MCP
- **THEN** both interfaces construct the same typed operation and call the same client method
- **AND** MCP returns the shared success value under `result` in structured content and its JSON text representation

#### Scenario: Supply a Formation without local file access

- **WHEN** an agent calls `azami_run_start` with Formation TOML text
- **THEN** the endpoint passes the same typed TOML value that the CLI obtains from its input source
- **AND** the tool takes no local file path or shell command as an input source

### Requirement: Preserve mutating command identity across retries

Mutating tools SHALL require a caller-supplied `command_id` and forward it
unchanged to the server. Read-only tools SHALL omit it. The server SHALL
apply the Run ledger's command intent rules across the deployment. A new
command's events and result range SHALL commit atomically. A matching retry
SHALL return the original outcome through the last event of the command.
Reusing the ID for a different intent SHALL return a command conflict
without writing anything.

#### Scenario: Retry a report after the response is lost

- **WHEN** a report was recorded and the authorized caller repeats the call with the same `command_id` and arguments after another lifecycle command has advanced the Run
- **THEN** the tool returns the original result and the ledger contains one report for the command
- **AND** the retry adds no event or command result

#### Scenario: Retry a CLI command through MCP

- **WHEN** a CLI command was recorded and the same authorized actor submits the same intent and `command_id` through MCP
- **THEN** the server returns the recorded result and writes no events or command result

#### Scenario: Reuse a command ID for different work

- **WHEN** a CLI command was recorded and an MCP call reuses its `command_id` for a different Run, actor, or ordered transition
- **THEN** the shared failure report returns `ledger_command_conflict`, `retry_safe: false`, and the corrective commands and exit code defined for the equivalent CLI failure
- **AND** neither the events nor the recorded result changes

### Requirement: Use the shared ledger write boundary

MCP mutations SHALL use the
[Run ledger write boundary](../../../../specs/run-ledger/spec.md#requirement-reject-credentials-at-the-ledger-write-boundary)
shared with CLI mutations. The tool SHALL report that boundary's rejection
through the shared failure report and SHALL omit the submitted text and
matched value from diagnostics.

#### Scenario: Reject a credential in a new Assignment

- **WHEN** `azami_assign` submits an Assignment summary or acceptance condition containing a credential recognized by the ledger
- **THEN** the tool returns `ledger_contains_secret`, `retry_safe: false`, and the corrective commands and exit code defined for the equivalent CLI failure
- **AND** no event or command result is committed

#### Scenario: Reject a credential when starting a Run

- **WHEN** `azami_run_start` submits inline Formation TOML whose default acceptance condition contains a credential recognized by the ledger
- **THEN** the shared write boundary rejects the Run start and the tool returns `ledger_contains_secret`
- **AND** no Run start event or command result is committed

#### Scenario: Reject a credential in event metadata

- **WHEN** a mutating tool submits a command whose event envelope includes caller-supplied text containing a credential recognized by the ledger
- **THEN** the tool returns the same shared credential rejection and the entire command remains unwritten

### Requirement: Preserve version 1 replay

MCP SHALL use the shared server reads and recorded command results.
The ledger SHALL decode events by their stored schema version and
preserve the frozen version 1 payload representation for version 1
transitions.

#### Scenario: Rebuild state from an earlier version 1 event

- **WHEN** `azami_status` reads a Run that the server rebuilds from a previously stored version 1 event
- **THEN** the ledger decodes the original payload and reconstructs its lifecycle facts
- **AND** the event stays unchanged and replay skips the new-write credential check

### Requirement: Return the shared actionable failure report

A known tool's failure SHALL use the shared CLI report in structured
content and JSON text with `isError: true`. Every tool failure kind SHALL
have a shared classification with `code`, `message`, `retry_safe`,
`next_commands`, and a nonzero `exit_code` before registration. The exit
code is data and the session SHALL remain available. Protocol faults SHALL
use JSON-RPC errors.

#### Scenario: Reject an invalid tool argument

- **WHEN** a client calls a known tool with an unsupported field or invalid value
- **THEN** the tool returns `invalid_arguments`, `retry_safe: false`, a readable message, at least one corrective command, and `exit_code: 2`
- **AND** it makes no request to the central server and the MCP session continues

#### Scenario: Reject an unknown tool

- **WHEN** a client calls a name outside the tool allowlist
- **THEN** the endpoint returns a JSON-RPC error

### Requirement: Use the shared central server client

The MCP endpoint SHALL use the same azami client connection and
authorization path as the CLI. It SHALL keep credentials out of tool
arguments and results, and keep stdout reserved for MCP protocol traffic.

#### Scenario: Call a tool without permission

- **WHEN** an agent calls a tool that the current client credentials do not authorize
- **THEN** the server denies the operation through the same authorization rules as for the CLI
- **AND** MCP returns `permission_denied`, `retry_safe: false`, and the corrective commands and exit code defined for the equivalent CLI failure without disclosing the credentials
