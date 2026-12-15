# Design

## Context

The [Herdr research](../../../docs/research/herdr-picker-and-labels.md#central-popup-internal-tabs-and-shortcuts)
records the clauth popup pattern and Auto Title controls. The existing
picker has draft, localization and shared-client fixtures in
`apps/cli/tests/formation_picker.rs` and
`apps/cli/src/formation_picker/server.rs`. The server implements
`ReadPickerView` in `apps/server/src/run_commands.rs`. The live
manifest, popup and input loop still need wiring. The current Team
directory returns IDs. The first popup release uses the Team naming
change's authoritative names.

## Goals / Non-Goals

Let an Operator create a named Team with initial seating and inspect it
without leaving Herdr. Keep one write path in the popup and reuse the
existing authority and ledger boundaries. Use the matching v0.0.3 CLI,
server and Worker. Existing-Team mutations, auth setup and title updates
remain outside this release.

## Decisions

### Use one Herdr-managed popup

Declare one manifest action with a centered terminal popup entrypoint.
Herdr owns popup sizing, input delivery, closing and focus restoration.
Read `HERDR_PLUGIN_CONTEXT_JSON` for the invoking workspace and pane.
The popup has no seat of its own. Treat the context as a view hint and
resolve authority through Azami credentials. Keep native observations
in the Worker. Follow [ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#cli-and-picker)
and [ADR 0006](../../../docs/adr/0006-plugins.md).

The popup process renders Picker, Teams and Settings in one tab bar.
Tab and Shift+Tab switch views and preserve the draft. Text inputs and
confirmation have explicit focus and show their controls. Escape from
confirmation returns to the draft. Escape from the draft cancels and
closes the popup without a write. Reuse the configured display language
and keep supplied names and labels unchanged apart from escaping them
for terminal display. The launcher can be invoked through Herdr's action
command without a key. Document a user-chosen unused binding and leave
`prefix+f` and `prefix+a` out of the recommended bindings. If another
modal is active, tell the caller to close it before reopening Azami.

### Picker creates one Team

Take one explicit local Formation TOML path and parse it through the
same validator used for Team creation. Take the required name under
the Team naming contract. Begin with an empty draft. Show the Roles
in declaration order and mark the coordinator Role. Up and Down move
among pane rows. Left and Right cycle eligible rows through the declared
Roles and Unassigned. Show pane labels, available workspace/tab context,
and observation freshness. Distinguish duplicate labels by authorized
context and keep the actual target identity internally. Use current
binding revisions and the existing seating eligibility rules to enable
selection. For a pending identity, prompt the user to interact with
the agent in that pane once and refresh.

Review the proposed placements against the empty initial seating.
Require the coordinator and reject duplicate Roles or pane targets
before confirmation. Allocate stable initial Member IDs once for the
confirmed intent using the existing ID constraints, including reserved
names. Submit one shared lifecycle create request containing the name,
validated definition and all initial seats with their binding revisions.
The server validates and commits the whole draft. A rejected placement
writes nothing when the server definitively refuses it before commit.
After that refusal, refresh a stale or replaced binding, retain unaffected
selections and require a new review. For a definitive name conflict,
preserve the Formation input, typed name and seating draft and focus the
name field. A corrected draft requires fresh confirmation and a new
Command ID. Unrelated updates leave valid selections alone.

Use the existing explicitly selected Operator credential for creation.
Show the active authority and make creation unavailable under a Member
view. A missing credential gives setup guidance. The popup never
switches authority after a failed operation or asks the agent for a
token. Apply the shared configuration locks.

### Keep one pending create record outside the popup

Before dispatch, durably save one pending record in Azami's owner-only
local state. Store the normalized server origin, original Operator identity
and mode, Command ID and derived immutable Team ID. Require the complete
credential-free create intent needed for exact replay, including the
confirmed Formation snapshot, name, seats and binding preconditions.
The record must reproduce the confirmed request even if the source TOML
changes. Never save credentials, authorization headers or process
environment. Keep the file private and publish it atomically without
replacing an unresolved record. Dispatch only after the complete record is
durable. If exact intent cannot be safely saved, stop before dispatch and
explain what prevented the save and how to proceed. Guide the caller to fix
the state directory for a storage failure, or to correct and reconfirm input
that cannot be stored without secrets. Omit the secret values from guidance.
This slot covers one create, with no queue, history or automatic sender.

On reopening, read the record before enabling new creation. Re-establish
the same Operator authority at the recorded server through the existing
credential resolver and inspect the original immutable Team ID in the
context of the original Command ID. Do not substitute the current name,
server or actor. Empty reads, permission denials and network failures
leave the record pending. A Team's current name alone is insufficient to
verify the outcome. Use the existing status read for inspection and the
existing create receipt semantics for exact replay. If the status read
does not identify the original command, keep the record pending. After
inspection, the caller can manually retry with the same authority, original
IDs and complete saved intent under the existing idempotency contract.
This also covers a popup that closed just after saving, before any request
was sent. An empty inspection keeps recovery pending and still allows
this exact manual retry when the original authority is available.
Clear the slot once the original success or definitive pre-commit refusal
has been established. Retain it when the popup closes with outcome unknown.

The server authorizes the caller and checks for an existing matching
create result before applying current name reservation or binding checks.
Only a new write checks both under the commit fence. In particular, a
delayed or lost reply after commit remains uncertain at the client.
Disconnection, a changed observation or a reused name during the wait
cannot return the popup to an editable draft. Only a definitive refusal
of the original attempt before commit can do that. An exact replay of
the committed command retrieves its original result even after an
observation changes or the original name is reused.

### First installation through the first Team

Use Herdr 0.9.5 as the initial acceptance baseline, with the matched
Azami release that includes Team naming. Publish one installable Herdr
manifest source at a pinned release ref. Document the exact
`herdr plugin install --ref REF OWNER/REPO[/SUBDIR]` invocation with
the actual source and ref before release. The qualified action is
`azami.open`. Document `herdr plugin action invoke azami.open` as
the launch path without a key. Verify that the released manifest
declares that action.

From a fresh Herdr session without the plugin, install Azami and the
plugin, then use the [existing server and Operator setup](../../../docs/getting-started.md#start-a-local-server)
and [Worker enrollment and startup](../../../docs/getting-started.md#enroll-and-start-a-worker).
Verify that the Worker sees a ready agent pane using the existing pane
inventory. Provide the [minimal Formation TOML](../../../docs/formation-file.md#minimal-example)
as the one-file starting point. Open the action without a key, select
the configured Operator, choose the file, supply a name, seat the
coordinator, review and confirm. Verify the created name, ID and seat
in Teams. Put the procedure and recovery for install, action launch or
missing configuration in the shipped guide outside the popup.

### Teams and Settings are read-only

- **Teams** uses the shared directory read behind `team list` with its
  pagination and owner scope. Show the authoritative Team name with its
  immutable ID for selection and inspection. Fetch detail only for the
  selected ID through the authorized read behind `team show`. Show
  available Role, Member, vacancy and observation state. Distinguish empty,
  denied, refresh failure and unavailable observation. A directory row
  does not grant detail authority. Preserve the selected ID across refresh
  and keep context changes subject to the existing cursor contract.
  Use the selected Operator or independently verified invoking Member
  authority. Ordinary Members gain no directory access.
- **Settings** reads the effective public endpoint, display language,
  authority mode and settings sources through the shared configuration
  resolver used by `config explain`. Show where to correct them and omit
  credentials and private headers. The popup changes no configuration,
  keybinding, pane label or environment variable.

In a separate coexistence note, explain that Auto Title can keep tab and
workspace features with `HERDR_AUTO_TITLE_PANES=false` if the user wants
to suppress its pane label writes. The first-Team procedure works with the
user's existing Auto Title settings.

The popup passes typed data through the shared client, including
`ReadPickerView` for Picker observations. These typed interfaces also
serve the CLI, so the popup needs no additional public read command.
Use manual refresh and read on first opening or selecting a detail.
For errors, describe the failed action, the cause that can safely be
disclosed, and the next step. Never expose session IDs, revisions or
credential material.

## Deferred work

| Feature | Revisit when |
| --- | --- |
| Fill vacancies, move or remove Members, or close an existing Team | Daily popup use shows repeated trips to the CLI for these actions. Use the existing authority and stale-plan checks, with explicit review of affected work. |
| Coordinator follow-on creation | Operators report that initial creation through the popup is working but coordinators repeatedly need it. Verify the invoking pane's current seat before enabling the action. |
| Settings edits and code authentication | Initial connection through the existing setup repeatedly blocks adoption. Define issuance, exchange, persistence and recovery before adding the write. |
| Automatic pane names and Task-title display | Team and pane labels in the popup prove insufficient in daily use. Establish how to preserve manual labels and prevent two writers before changing stored labels. |
| Formation file discovery and live refresh | Explicit file selection or manual refresh causes repeated selection or freshness problems in normal use. |

## Verification

Keep the existing draft, localization and seating fixtures. Add checks
for each tab, authorization, pending identity, stale bindings and lost
responses. Use a disposable Herdr smoke run to verify the manifest,
focus, tab navigation, narrow layout and Esc in English and Japanese.
Test a competing modal, a deliberately chosen unused binding and
unchanged manual labels. Validate all recovery steps against the
executable commands available at the implementation revision.

Verify the launcher and three views on a documented Herdr build before
release. Walk the published first-install procedure in a disposable
environment, including the install command and launch with no binding.
Exact popup dimensions, the published manifest path and ref, and native
focus and key behavior remain implementation verification. If
latency is measured, preregister the trial and include the experiment
record and index with any performance decision.
