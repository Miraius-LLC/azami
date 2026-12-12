# Design

## Context

[ADR 0006](../../../docs/adr/0006-plugins.md#loading-and-activation) places
the bundled Herdr plugin behind the public plugin contract.
[Agent and shell integration](../../../docs/architecture/agent-and-shell-integration.md)
describes the surrounding setup. The
[Formation file](../../../docs/formation-file.md) defines ordered Roles and
identifies the coordinator Role. The
[Run lifecycle](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md)
defines seating and authorization.

## Goals / Non-Goals

**Goals**

- Use one picker for initial seating and changes to a running Run.
- Let the caller review observations from the server, select Roles
  with arrow keys, and see the result of a Run command.
- Keep the initial flow focused on observation, Run start, and seating
  changes. Give the disband action its own confirmation after v0.0.2.
- Provide equivalent English and Japanese controls and outcomes.

**Non-Goals**

- Author Formation definitions in the picker.
- Add new Role categories or change the coordinator's authority.
- Turn the picker into an Assignment editor or a pane transcript viewer.

## Decisions

### Read settings and agent capabilities at the integration boundary

Resolve any azami-owned picker settings through `azami-config` at the
application boundary. Use the shared locale configuration and let Herdr
own launch bindings and popup sizing. The Formation definition supplies
Role order. The Worker provider uses `AgentDefinition` and its adapter
for agent-specific observations. The picker receives normalized values
from the server client. Optional capabilities may be unavailable for a
given session.

Resolve locks on local settings with `azami-config`. A local lock
applies only to that user's actions through the picker or CLI. The
server deployment lock independently governs server policy.

Follow [ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
for dependency placement. The Herdr plugin owns its manifest and terminal
integration. The application wires configuration, the Run client, and
the shared localization API into the picker. Keep the Formation rules
in the domain and the durable Run state behind the server API. Use the
terms in [Context](../../../CONTEXT.md) to distinguish a Herdr pane, an
agent session, and a Member. A Herdr event updates observations, while a
Formation Event records a server-side fact.

### Keep the Formation definition authoritative

For a new Run, open the picker with a selected Formation definition and an
unassigned draft. A running Run opens with its current seating and the Roles
from its definition. If no definition has been chosen for a new Run, offer
the definition selection step before showing the seating controls.

Up and Down move focus. Right cycles through Unassigned followed by the
Role names in the order declared in the Formation. In the current TOML
format, a Role's declared `id` is its name. Left reverses the cycle, including
the wrap at either end. The coordinator's Role appears under its declared
name. Seating an agent session in any Role makes it a Member of the Run.

### Use the Herdr plugin host

The host capabilities below were checked against Herdr v0.9.5 (socket
protocol 22, schema version 1). See the versioned
[plugin guide](https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/plugins.mdx)
and [socket API](https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/socket-api.mdx).
The bundled schema from `herdr api schema --json` documents the host
capabilities used at the plugin and Worker provider boundaries.

| Surface | Herdr owns | The Azami plugin supplies |
| --- | --- | --- |
| Launch | Manifest actions for workspace and pane contexts, keybindings, and structured invocation context | Start or edit actions that pass the relevant context to the picker |
| Window | Manifest popup entrypoint and `plugin.pane.open`; Herdr manages the frame, focus, terminal input, sizing, and close lifecycle | Formation-specific pane rows, Role selection, and confirmation inside the popup |
| Observations | Built-in agent detection, status, pane metadata, snapshot, and socket events | Worker provider consumes host observations; the picker renders the server's view |

Read the invoking workspace and tiled pane from `HERDR_PLUGIN_CONTEXT_JSON`.
Herdr's session-modal popup has no pane identity of its own. Let Herdr
restore focus when the picker exits. If Herdr reports that another modal
is active, show a concise retry outcome without opening another surface.

### Authorize the Run actor

The server authorizes Run operations through the lifecycle contract.
The authenticated Operator creates the first Run of a Formation. A
current coordinator Member can start a follow-on Run of the same
Formation with the same owning Operator. The Operator or current
coordinator Member can change seating or end a Run they control.

An Operator uses their own client credentials in the CLI or picker.
An agent acting as a Member uses a short-lived Member token issued by
its local Worker after verifying the pane-to-session binding. For a
coordinator's follow-on start, the picker supplies the source Run
internally and the server preserves its Operator. The server records
the authenticated actor separately from Run ownership. Popup context
locates the Run and pane. Authenticated credentials establish authority.

### Apply a draft through the Run interface

The picker calls the server for Run operations. Arrow keys update the local
draft. Enter submits it and reports the server's outcome. Esc discards it.
The server owns authority checks, seating rules, preservation of open
Assignments, and durable Events. Role changes that would strand open work
must be resolved through the Run's handover rules before they can be applied.
A draft based on changed seating or unavailable panes remains editable for
the caller to review before a new confirmation.

The `establish-formation-run-lifecycle` change defines the server operations and their
failure, retry, and coordinator rules. For a new Run, send one command
with the Formation and all initial seating, including the coordinator
Role. For an active Run, send one command with the confirmed additions,
removals, and moves and the opaque seating-plan revision from the edited
view. A seating change or a change to an affected Member's open
Assignments invalidates that revision.
Use the binding revisions in the same server view to form each
placement precondition described by `establish-formation-run-lifecycle`. A changed,
stale, or unavailable target binding requires refresh and confirmation.
Unrelated pane updates leave those preconditions valid. A move of an already seated
session to another Role is an explicit reseating operation from the
lifecycle contract. Show its source and
destination before confirmation. The server owns validation of final
seating, coordinator authority, and open Assignments. A reseat preserves
Member identity and requires that the Member's open Assignments are
resolved before the move.

The server commits the command's Events and saved outcome together in
one transaction. The picker reports one outcome for the whole draft.
If the result is unknown, retain the command ID, intent, and actor.
Retry after possible submission only when the shared client confirms the
server's idempotency guarantee for the operation. A matching retry
returns a saved outcome when present. Otherwise, offer to inspect the
Run and keep the outcome uncertain. When a Member token is rejected,
direct the caller to the Worker to restore the binding and refresh the
Run. This recovery sends no Run command and preserves the chosen actor.
Review refreshed seating before confirming changed intent with a new
command ID.

Each Role has one seat. If several panes select it, mark the affected rows
and keep Enter from submitting while the conflict remains. Keep the current
occupant's choice until the caller explicitly changes it. Show additions,
removals, and moves before Enter applies the draft. If a concurrent update
changes an occupant, request a review of the refreshed draft.

### Read the server's current pane observations

The Herdr provider in the Worker reads `session.snapshot` and Herdr
socket events, such as `pane.updated` and `pane.agent_status_changed`.
The Worker reconciles observations after a disconnect or an event gap
and reports its normalized pane, agent, and activity observations to the
server. The server maintains one authoritative, revisioned view for
picker display and seating validation.

The picker uses the shared client's `ReadPickerView` contract for
server-projected panes and, when a Run is selected, its Roles and seating.
Stale panes can appear in the display. Only current bindings with a
revision can be selected as placement targets. The picker uses that same
view when confirming a draft. All native Herdr observation I/O belongs to
the Worker provider. The shared client call exists. The live server read
handler and picker integration remain pending.

### Make activity useful in a small terminal

Use a compact pane list with one visible focus marker and a detail area
for the focused pane. Show Herdr pane labels and a short activity
description. When labels coincide, use the available workspace and tab
labels as context. An available Formation Assignment can explain the
work shown in the focused row. Show optional model and activity metadata
from the server view. Shared agent and model values appear once in a
summary. Rows highlight values that differ.

Render the observation freshness from the server view. Use stale for a
retained observation whose continuity was lost and unavailable when
there is no observation to display. Use current values for the shared
summary. Keep the focus visible on narrow terminals. Surface concise
success, conflict, and recovery text for Run commands. Use Formation
names and Run start times in the UI. Keep pane and Run identifiers,
observation and ledger revisions, write locations, and account names
out of the picker display.

### Keep destructive actions apart

In a follow-up, declare a separate Herdr workspace and pane action to
open the disband confirmation. Resolve the Run from the invocation
context and show the Formation name and Run start time. If multiple Runs
match, require explicit selection. If the visible context is ambiguous,
keep confirmation unavailable. Carry the selected Run identity internally
to the server. The initial focus is Cancel. The action uses the same host
popup lifecycle and obeys Herdr's single-popup limit.

### Resolve interface messages through the shared catalog

Use `add-localized-messages` for picker controls, status text, confirmation
messages, and results. Use the shared locale selection and fallback rules.
The picker renderer supplies its own text and maps Formation and pane
observations to generic message keys and named values. It displays Role
names from the Formation definition unchanged.

The shared localization package `packages/i18n` provides a public API
for message keys, named values, and rendering. The picker, third-party
plugins, and future features can use this API. It is independent of
`domain/formation` and `plugins/herdr`. The dependency rules in
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
and the xtask workspace checker capture and enforce that direction as
part of `add-localized-messages`.

Render Formation names and Herdr pane labels verbatim.
Verify that focus and navigation stay legible in English and Japanese
terminal layouts.

### Screen sketches

Starting a Run with the example Roles Lead, Build, and Verify:

```text
Start a Formation
Release prep

Most panes: Claude Code · Model A

  Pane              Activity             Role
> Build server      Fixing a test        Build
  Release notes     Editing docs         Lead
  Verify release    Running checks      Verify    Codex · Model B
  Scratch           Idle                Unassigned

Build server
Fixing a test

↑ ↓ Choose pane     ← → Change Role     Enter Start Run     Esc Cancel
```

The edit screen keeps the original Role names in every supported
language. In this example, one pane is staged for removal.

```text
Edit seating
Release prep

  Pane              Activity             Role
  Build server      Fixing a test        Build
  Release notes     Editing docs         Lead
> Verify release    Running checks       Unassigned

Verify release
Remove this pane from the Run

↑ ↓ Choose pane     ← → Change Role     Enter Apply changes     Esc Cancel
```

The disband dialog, deferred until after v0.0.2:

```text
Disband Run?
Release prep
Started Dec 8 at 14:32
This ends the Run and releases its seated panes.

> Cancel           Disband Run
```

## Verification and measurement

Use a deterministic server client fixture for seating, cancellation,
conflict, and fresh, stale, or unavailable Worker observations. Exercise
a stale observation revision independently of a stale Run revision.
Run a separate smoke check against the documented Herdr version for
manifest invocation, popup focus, and a Worker observation reaching the
picker through the server.

Measure the native action invocation to the first usable picker frame,
arrow-key input to the next rendered selection, and a Herdr activity event
to the rendered update. Use a monotonic clock and mark each boundary at
the action or input source and at the terminal frame that shows the
result. Measure the initial server observation read and Run request
separately to identify where launch or confirmation spends time. Exercise
a small and a larger synthetic workspace with fixed pane data. Record cold
and warm launches separately. Report sample counts and p50, p95, and p99 in
milliseconds with the versions and test conditions.

Record the fixture, entry point, conditions, and decision criteria under
[Experiments](../../../docs/experiments/README.md) before collecting
results. Keep the measured results and any relevant decision record
linked from that experiment. This draft defines the measurement plan.

## Risks / Trade-offs

Terminal width limits the information that can fit on every row. Keep the
focused pane's details accessible and use the compact list for comparisons.
Pane and seating observations can change during editing. Applying through
the server with an explicit refresh step keeps those changes visible.

## Follow-up delivery display

Add Delivery outcomes after `add-message-delivery` defines the server
read contract for them. Herdr text submission belongs to the Worker and
requires a host-enforced expected-session precondition at submission.
Herdr v0.9.5 exposes no such precondition on the pane-send request.
An expected-session precondition is a proposed Herdr extension.

For v0.0.2 the Message delivery contract verifies the native Claude Code
and Codex routes. On hosts without the Herdr precondition, the contract
keeps the Herdr route visibly held and notifies the coordinator.
The follow-up picker reads that outcome from the server client.

## Open questions
- Could Herdr expose reusable terminal list, detail, and confirmation
  components to plugins? In v0.9.5 the plugin host provides the popup
  terminal; the picker renders its own Formation controls inside it.
- Could Herdr expose common optional activity and model metadata across
  agent integrations? In v0.9.5 the record provides semantic status with
  optional titles and extensible metadata; the picker can display a model
  or richer activity only when a source supplies it.
- Where should the start flow direct the caller to author a Formation when
  no definitions are available?
