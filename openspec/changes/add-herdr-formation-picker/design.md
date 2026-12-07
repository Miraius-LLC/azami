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

### Apply a draft through the Run interface

The bundled Herdr plugin opens the CLI picker through its UI manifest. The
picker calls the server for Run operations. Arrow keys only update the local
draft. Enter
submits the draft and reports the server's outcome. Esc discards the draft.
The server owns authority checks, seating rules, preservation of open
Assignments, and durable Events. Role changes that would strand open work
must be resolved through the Run's handover rules before they can be applied.
A draft based on changed seating or unavailable panes remains editable for
the operator to review before a new confirmation.

### Observe the pane and verify its session before delivery

The Herdr adapter reads a structured snapshot of pane identities, agent
sessions, and activity, then applies supported Herdr events. Refresh the
snapshot after a disconnect or an event gap. Follow the
[Herdr integration boundary](../../../docs/architecture/agent-and-shell-integration.md)
for structured agent status. Keep observation scoped to the picker and
the adapter's existing session lifecycle. Parse structured responses in
the adapter. Use the session binding from Herdr as evidence instead of
inferring it from a process ID, matching JSON text in shell, or running
one persistent watcher per pane.

Immediately before a Delivery to a Herdr pane, the adapter reads the current
pane-to-session binding and compares it with the intended recipient.
Hold the Delivery and offer a refresh if the binding changed or cannot be
verified. A replacement session requires a new confirmed target.

### Make activity useful in a small terminal

Use a compact pane list with one visible focus marker and a detail area
for the focused pane. The list shows pane titles and a short activity
description. Details show the pane's identity and the current work when it
is available to the operator. Shared agent and model values appear once in
a summary. Rows highlight values that differ. Label a retained observation
as stale when its freshness cannot be confirmed, and show unavailable when
no observation can be displayed. Use fresh values for the shared summary.
Preserve an identifiable focus even in a smaller terminal.

A user-supplied or opt-in account name can supplement the focused pane's
details when its association with the current session is verified. Clear
the name when the binding changes or becomes unverifiable. Keep account
names out of delivery targeting.
Display concise success, conflict, or recovery messages. Ledger versions
and write locations are part of the server contract and stay out of the
picker.

### Keep destructive actions apart

Expose disbanding through a separate Run actions view. Applying seating
always applies the draft. Opening the disband dialog shows the targeted Run
and explains its effect. The initial focus is Cancel, and returning from
the dialog preserves any unapplied seating draft.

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
Disband Release prep?
This ends the Run and releases its seated panes.

> Cancel           Disband Run
```

## Risks / Trade-offs

Terminal width limits the information that can fit on every row. Keep the
focused pane's details accessible and use the compact list for comparisons.
Pane and seating observations can change during editing. Applying through
the server with an explicit refresh step keeps those changes visible.

## Open questions

- Where should the start flow direct an operator to author a Formation when
  no definitions are available?
