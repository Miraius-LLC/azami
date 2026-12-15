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
writes nothing. After a stale or replaced binding, refresh the view,
retain unaffected selections, and require another review and confirmation.
Unrelated updates leave valid selections alone.

Use the existing explicitly selected Operator credential for creation.
Show the active authority and make creation unavailable under a Member
view. A missing credential gives setup guidance. The popup never
switches authority after a failed operation or asks the agent for a
token. Apply the shared configuration locks.

After confirmation, retain the effective input including the Formation
snapshot, actor, Command ID and immutable Team ID derived by the shared
create path. Block duplicate confirmation while pending. If the result
is uncertain, show the original IDs and offer read-only inspection by
Team ID with the original Operator authority. An empty directory or a
current name alone cannot establish that the command did not commit.
Do not resend until the caller inspects the outcome. Offer a manual
retry only under the existing idempotency contract with the same input
and IDs. Never create new intent automatically.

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
  credentials and private headers. In Auto Title setup guidance, document
  `HERDR_AUTO_TITLE_PANES=false` to keep its tab and workspace features
  while disabling its pane label writes. The popup changes no configuration,
  keybinding, pane label or environment variable.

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
release. Exact popup dimensions, the launcher's packaging details, and
native focus and key behavior remain implementation verification. If
latency is measured, preregister the trial and include the experiment
record and index with any performance decision.
