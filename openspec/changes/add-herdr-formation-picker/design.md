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
- Let the operator review pane activity, select Roles with arrow keys, and
  see the result of an action.
- Give destructive actions an independent confirmation flow.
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
Role order. Represent any agent-specific observation or delivery behavior
through `AgentDefinition` and its adapter and pass normalized values to
the picker. Optional capabilities may be unavailable for a given session.

Follow [ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
for dependency placement. The Herdr plugin owns its manifest and terminal
integration. The application wires configuration, the Run client, and
the shared localization APIs into the picker. Keep the Formation rules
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
The bundled schema from `herdr api schema --json` describes the socket
methods; `herdr api snapshot` and `herdr pane get` expose the live read
shapes.

| Surface | Herdr owns | The azami plugin supplies |
| --- | --- | --- |
| Launch | Manifest actions for workspace and pane contexts, keybindings, and structured invocation context | Start or edit actions that pass the relevant context to the picker |
| Window | Manifest popup entrypoint and `plugin.pane.open`; Herdr manages the frame, focus, terminal input, sizing, and close lifecycle | Formation-specific pane rows, Role selection, and confirmation inside the popup |
| Observations | Built-in agent detection, status, pane metadata, snapshot, and socket event subscriptions | A view of the host data alongside Formation seating and any available Run activity |

Read the invoking workspace and tiled pane from `HERDR_PLUGIN_CONTEXT_JSON`.
Herdr's session-modal popup has no pane identity of its own. Let Herdr
restore focus when the picker exits. If Herdr reports that another modal
is active, show a concise retry outcome without opening another surface.

### Apply a draft through the Run interface

The picker calls the server for Run operations. Arrow keys update the local
draft. Enter submits it and reports the server's outcome. Esc discards it.
The server owns authority checks, seating rules, preservation of open
Assignments, and durable Events. Role changes that would strand open work
must be resolved through the Run's handover rules before they can be applied.
A draft based on changed seating or unavailable panes remains editable for
the operator to review before a new confirmation.

The `extend-run-lifecycle` change defines the server operations and their
failure, retry, and coordinator rules. For a new Run, send one command
with the Formation and all initial seating, including the coordinator
Role. For an active Run, send one command with the confirmed additions,
removals, and moves and the opaque Run revision from the edited view.
A move of an already seated session to another Role is an explicit
reseating operation from the lifecycle contract. Show its source and
destination before confirmation. The server owns validation of final
seating, coordinator authority, and open Assignments. A reseat preserves
Member identity and requires that the Member's open Assignments are
resolved before the move.

The server commits the command's Events and saved outcome together in
one transaction. The picker reports one outcome for the whole draft.
If the result is unknown, retain the command ID and intent so an exact
retry returns the saved outcome without applying the draft twice.
Review refreshed seating before confirming changed intent with a new
command ID.

Each Role has one seat. If several panes select it, mark the affected rows
and keep Enter from submitting while the conflict remains. Keep the current
occupant's choice until the operator explicitly changes it. Show additions,
removals, and moves before Enter applies the draft. If a concurrent update
changes an occupant, request a review of the refreshed draft.

### Observe panes through the Herdr API

The Herdr adapter bootstraps pane and agent observations with
`session.snapshot`. Use one `events.subscribe` connection for the open
picker. Subscribe to pane lifecycle, metadata, and agent events such as
`pane.updated`, `pane.agent_detected`, and `pane.agent_status_changed`.
The adapter consumes Herdr's detection results as typed data. Reconcile
events with the snapshot and refresh after a disconnect or a gap that
prevents reconciliation. Follow the
[Herdr integration boundary](../../../docs/architecture/agent-and-shell-integration.md)
for structured agent status.

### Display the Message delivery outcome

Use `add-message-delivery` for the dispatch contract and outcomes. The Worker
adapter can send text only when the send operation itself guarantees that
it reaches the intended agent session. `pane.get` and its
`agent_session` field are observations for the picker and cannot guard
a subsequent send.

On a host without that guarantee, leave the Delivery visibly held without
using the text route. If the result of an attempted guarded send cannot be
established, leave it unconfirmed without retrying it. The Worker reports
both outcomes through the delivery interface independently of the picker.
The picker displays the outcome and allows the operator to refresh pane
information. Refreshing the view has no dispatch effect.

### Make activity useful in a small terminal

Use a compact pane list with one visible focus marker and a detail area
for the focused pane. The list shows pane titles and a short activity
description. Render Herdr's pane label or terminal title, semantic agent
status, and any applicable display metadata. An available Formation
Assignment can explain the work shown in the focused row. Model and task
detail depend on the data the host or Run supplies. Shared agent and model
values appear once in a summary. Rows highlight values that differ. Label a retained observation
as stale while the event stream is disconnected or an event cannot be
reconciled with the current snapshot. Resume showing observations as
current after a fresh snapshot and a working subscription have been
reconciled. Show unavailable when no observation can be displayed.
Use fresh values for the shared summary.
Preserve an identifiable focus even in a smaller terminal.

A user-supplied or opt-in account name can supplement the focused pane's
details when its association with the current session is verified. Clear
the name when the binding changes or becomes unverifiable. Keep account
names out of delivery targeting.
Display concise success, conflict, or recovery messages. Ledger versions
and write locations are part of the server contract and stay out of the
picker.

### Keep destructive actions apart

Declare a separate Herdr workspace and pane action to open the disband
confirmation. The seating popup has no disband control. The action resolves
the Run from its invocation context, prompts for a selection if several
Runs match, and shows the Formation ID and unique Run ID before confirming.
The initial focus is Cancel. The action uses the same host popup lifecycle
and obeys Herdr's single-popup limit.

### Resolve interface messages through the shared catalog

Use `add-localized-messages` for picker controls, status text, confirmation
messages, and results. Use the shared locale selection and fallback rules.
The picker renderer supplies its own text and maps Formation and pane
observations to generic message keys and named values. It displays Role
names from the Formation definition unchanged. The Herdr adapter owns
delivery to panes.

The shared localization and message packages provide public, general-purpose
APIs for this picker, third-party plugins, and future features. Their
interfaces use generic message types and are independent of
`domain/formation` and `plugins/herdr`. The dependency rules in
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
and the xtask workspace checker capture and enforce that direction as part
of the shared localization change.

Render Formation names, pane titles, and other supplied values verbatim.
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

Build server · p7
Fixing a test

↑ ↓ Choose pane     ← → Change Role     Enter Start Run     Esc Cancel
```

Editing the same Run in Japanese shows the original Role names. This
example shows a pane staged for removal.

```text
座席を編集
Release prep

  ペイン              状態                役割
  Build server        テストを修正中      Build
  Release notes       文書を編集中        Lead
> Verify release      検査を実行中        未割り当て

Verify release · p9
このペインを Run から外します

↑ ↓ ペインを選ぶ     ← → 役割を変える     Enter 変更を適用     Esc キャンセル
```

The separate destructive action dialog:

```text
Disband Run?
Formation: release-prep
Run: run-7d3
This ends the Run and releases its seated panes.

> Cancel           Disband Run
```

## Verification and measurement

Use a deterministic Herdr adapter fixture and a Run service fixture for
seating, cancellation, conflict, reconnect, and delivery-binding cases.
Run a separate smoke check against the documented Herdr version for
manifest invocation, popup focus, snapshot, and event handling.

Measure the native action invocation to the first usable picker frame,
arrow-key input to the next rendered selection, and a Herdr activity event
to the rendered update. Use a monotonic clock and mark each boundary at
the action or input source and at the terminal frame that shows the
result. Measure the initial snapshot and server request separately to
identify where launch or confirmation spends time. Exercise a small and
a larger synthetic workspace with fixed pane data; record cold and warm
launches separately. Report sample counts and p50, p95, and p99 in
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

## Open questions

- Could Herdr provide a send operation that guarantees the target session
  at dispatch? The v0.9.5 pane-send request has no expected-session field.
  Until a host provides the guarantee, the Message delivery contract
  keeps the text route disabled and shows the held outcome.
- Could Herdr expose opt-in account labels bound to a native session?
  The v0.9.5 pane response supplies session identity but has no standard
  account label. Omit the label unless a source can verify the association.
- Could Herdr expose reusable terminal list, detail, and confirmation
  components to plugins? In v0.9.5 the plugin host provides the popup
  terminal; the picker renders its own Formation controls inside it.
- Could Herdr expose common optional activity and model metadata across
  agent integrations? In v0.9.5 the record provides semantic status with
  optional titles and extensible metadata; the picker can display a model
  or richer activity only when a source supplies it.
- Where should the start flow direct an operator to author a Formation when
  no definitions are available?
