# Design

## Context

The [Herdr research](../../../docs/research/herdr-picker-and-labels.md#central-popup-internal-tabs-and-shortcuts)
records the clauth popup pattern and Auto Title controls. The existing
popup at `0a120f3e` opens through its manifest, supports three tabs and
persists one protected recovery draft with fixtures. Its confirmed action
has no live named-create adapter (`apps/azami/src/herdr_picker.rs:528–550,606–609`).
The Server already implements `ReadPickerView`. Use the authoritative names
and immutable IDs from the Team naming work at `780698e5`. The Team Message
branch at `85f465e1` has native notice scanning and reservation in
`apps/server/src/workers/registry/messages.rs:6–74`. Reuse that infrastructure
when those dependencies are integrated.

### Agent Room reference

The source at Agent Room `9c45dcd63` was inspected without running it.

| Observed behavior | Adopt | Leave in Agent Room |
| --- | --- | --- |
| Confirm checks the active roster and saves selection before side effects. Once native launch returns, the Picker explains that the commander will start the Formation (`apps/herdr-plugin/src/formation/runtime.ts:913–949,969–1007`). | One confirmation, current selections and a visible outcome. | The local roster format, the extra commander round trip and multi-commander routing. Azami creates the Team before notifying its one coordinator. |
| The initial text asks the pane to start as commander and supplies workspace, repository root, commander and member pane IDs, and roster revision (`src/formation/adapters/picker-commander-launch.ts:43–98`). The commander skill explains the role and how to start and claim (`skills/formation-commander/SKILL.md:8–30`). | Explicit role, roster and a short first action. | Paths, raw pane/session identifiers, AR-specific start/claim commands and a second Team create. The Azami seat already exists. |
| The launcher checks the selected recipient twice before native input, uses Codex queue or Claude socket, keeps a process-local attempt set, and handles a Claude socket write with unknown acceptance as launched (`src/formation/adapters/picker-commander-launch.ts:117–173,188–237`). | Fresh recipient binding and native queuing behind ongoing work. | The launcher, in-memory deduplication and collapsing unknown acceptance into success. Azami uses its Ledger and Receipt evidence. |

## Goals / Non-Goals

Let a user create a named Team from an enrolled machine without leaving
Herdr, and inspect the result within the existing read permissions.
Guide its initial coordinator into the committed Team from both Picker and
CLI. Keep one write path in the popup and reuse the existing authority and
Ledger boundaries. Use matching CLI, Server and Worker builds. Existing-Team
mutations through Picker, code authentication and title updates remain deferred.

## Decisions

### Use one Herdr-managed popup

Declare one manifest action with a centered terminal popup entrypoint.
Herdr owns popup sizing, input delivery, closing and focus restoration.
Read `HERDR_PLUGIN_CONTEXT_JSON` for the invoking workspace and pane.
The popup has no seat of its own. Use the context to select the underlying
source pane for verification by the enrolled Worker. Keep native observations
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
same validator used for Team creation. Take the required name under the
Team naming contract and one optional purpose, also available as
`team create --purpose TEXT`. Trim surrounding whitespace and treat blank
input as absent. Limit the purpose to one line of 160 Unicode scalar values
and reject control characters. Validate on the Server before writing. Store
it as part of the Team's creation facts and exact replay intent. Authorized
`team show` displays it as user-supplied text or says no purpose is recorded
yet (JSON uses null for absence). Escape it for terminal display. Omit it
from the directory, notice payload and diagnostics. Begin with an empty
draft. Show the Roles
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
selections and require a new review. Show the coordinator as the initial
notice recipient and normalized purpose in the confirmation. For a definitive name conflict,
preserve the Formation input, typed name, purpose and seating draft and focus the
name field. A corrected draft requires fresh confirmation and a new
Command ID. Unrelated updates leave valid selections alone.

### Authorize fresh creation through the enrolled Worker

Pairing and joining already expresses the Operator's permission for the
machine. An active durable Worker registration at the selected origin
authorizes one kind of command: create a new Team and its initial seats.
Existing registrations gain this behavior with the new build and need no
new pairing, opt-in flag, create quota or extra confirmation. Retain the
Picker's existing draft review and Confirm action. Apply the normal create
syntax, input limits and Ledger conflict rules.

Picker uses the enrolled Worker to verify the invoking pane on its own
Node. A current, uniquely observed shell pane can be the source when a
person opens Picker from it. All seating targets still require current
native agent sessions. A workspace launch must resolve a current source
pane before creation is enabled. The source pane and selected coordinator
can differ. The CLI's local-coordinator rule and Picker's remote choice are
interface behavior. Both use the same bounded Server permission, and the
client-supplied channel cannot grant authority.

With neither `--operator` nor a source `--team`, `azami team create NAME …`
uses this path from a verified unseated agent pane. CLI requires the
initial coordinator seat to be that exact pane and native session. Seat
discovery must conclusively verify the unseated state. A stale, ambiguous
or failed verification cannot select Worker create authority. A seated
coordinator uses the existing same-Formation follow-on path, and an
explicit source selects that path. An ordinary seated Member cannot gain
create authority through a rejected Member request. An explicit
`--operator` keeps the existing Operator path. Neither client tries
another authority after a refusal.

The unseated CLI reads the Worker origin remembered by enrollment when no
origin is configured. That uses the saved Worker credential at its own
origin. An explicit `--operator` requires a client origin selected by the user.
If it is missing and the local Worker has a saved enrollment, report the
original command prefixed by an explicit `AZAMI_SERVER_URL` assignment and
send nothing. The suggested command does not include a credential.

For an explicit Command ID with no authority selectors, first allow the
authenticated Node and recorded source to reconcile an exact prior Worker
create. This read cannot create anything. It runs before the CLI chooses
the authority for a fresh write, since successful creation seats the
originally unseated pane. A mismatched stored intent fails. A definitive
absence leaves normal authority selection in place, and an unavailable
lookup leaves the result uncertain. An explicit Operator or source Team
never runs this Worker lookup.

Use a create-specific Worker-authenticated path with the shared create
validation and Ledger machinery. Derive ownership from the authenticated
Node's enrollment, independently of all client-supplied fields. The current
Server has one deployment Operator and only that Operator can issue Worker
pairing (`apps/server/src/workers.rs:258–280`,
`packages/application/src/authorization.rs:56–62`). Existing rows establish
that owner without issuing new credentials. If storing an explicit owner on
registrations, backfill it from that single-deployment invariant and record
it at pairing for fresh rows. Never infer an owner when the stored
deployment evidence is ambiguous. A non-enrolled shared credential, a
pairing link before join, a revoked registration, a client-provided Node ID
or a token for another origin cannot grant creation.

No Worker principal becomes an Operator or a Member through this create.
It cannot alter another Team, move or take an existing seat, issue or
revoke Worker registrations, or perform Ledger administration. A Member
seated by the command obtains ordinary seat-scoped authority independently
through the existing verified Member flow. The new mode uses only a
read of eligible same-owner placement targets and a read of the exact
create outcome under the original authority. It grants no general Team
list/detail, Task, report or Message access.

An agent in the same OS account can invoke this path and intentionally
create Teams. Herdr input and plugin context cannot establish human
presence or identify the invoking process within that account. Audit the
enrolled Node ID and verified source pane ID as a Worker-origin create,
with the channel (Picker or CLI) for context. Treat the channel as an
interface label, never as authority. Keep this attribution separate from
the selected coordinator and from the owning Operator. Record it with the
create result and project it into the existing authorized `team list`
output and JSON without opening that directory to unseated Workers.
Continue to show the immutable source IDs after a pane is renamed, closed
or moved. Omit session IDs and credentials. The record identifies the
observed window and machine, with no claim about the person or process.

Settings stays read-only. A missing or revoked enrollment shows the
existing pairing/join or recovery guidance on the effective origin.
Working enrollments never prompt for another approval. Future Settings
code authentication can cover Operator features that require separate
authority and is unnecessary for this create path.

### Seat vacant panes across the same Operator's machines

Picker and CLI can choose current unoccupied panes on other enrolled Nodes
owned by the same Operator. Picker may choose a remote coordinator. The
unseated CLI path keeps its coordinator local and may seat other Roles
remotely. Keep immutable Node and pane identifiers in the draft and use
the existing explicit target lookup for duplicate labels. Limit the
create-scoped inventory to eligible, vacant panes in the owner scope.
Filter at the Server before encoding `ReadPickerView`; the ordinary
observation projection includes unrelated panes and is not the response
for Worker creation. Show enough
information to choose a pane and diagnose freshness without disclosing the
Team, Member or Task that occupies any unavailable pane.

Under the Ledger writer fence, validate active source and target registrations,
their owner, and vacancy across all active Teams by Node and pane ID. A
different session in an occupied window does not make it vacant. Check the
CLI source's vacancy in this transaction as well. The writer fence orders
other seating writes and registration revocation with creation.

After the vacancy check, acquire a Server observation guard shared with
generation changes and observation updates. Recheck the live source and
target generations and exact pane bindings under it, then keep it through
database commit or rollback. Observation writers release this guard before
waiting for the Ledger writer; a create always takes the Ledger writer first.
The check uses the live lease at that final decision point. A reconnect or
session change that wins the guard first rejects the old draft; a change
ordered after commit follows normal seat-loss handling. Test the ordering
with barriers after vacancy and before the final checks, and verify that
revocation holding the writer first blocks create while revocation waiting
behind commit takes effect afterwards. Commit Team, name, purpose, seats and
source audit atomically, together with the notice when stage 2 is available.
A stale, occupied, revoked, foreign or ambiguous target rejects the entire
draft. Refresh and correct the affected selection using the existing
review, without revealing a foreign Team or Member. Existing authorized
seating commands retain their current behavior.

Cross-Node creation lets this OS account occupy another same-owner machine's
ready vacant pane and can cause the first notice to reach that machine.
This is part of the delegated authority. Current binding verification and
atomic vacancy checks guard against accidental selection and races. There
is no additional approval, remote key injection, or automatic movement of
existing work.

### Keep one pending create record outside the popup

Before dispatch, durably save one pending record in Azami's owner-only
local state. Store the normalized server origin, create authority, original
enrolled Node and source pane, Command ID and derived immutable Team ID.
Include the nonsecret binding preconditions required for replay. Require the complete
credential-free create intent needed for exact replay, including the
confirmed Formation snapshot, name, normalized purpose, seats and binding
preconditions. Apply the secret check to the purpose before persisting any
part of the request. On resumption reuse the same saved value.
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
the same enrolled Node authority and origin through the existing credential
resolver. Inspect the original immutable Team ID in the context of the
original Command ID and source pane. The scoped lookup can return the
recorded outcome without requiring the original pane still to be live
or vacant. A new write still requires current evidence for that source.
Do not substitute the current name, server or actor. Empty reads,
permission denials and network failures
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
For Worker-origin replay, check that the enrolling owner and original
Node authority still match before returning the result. Compare the
original source and intent with the stored command. Only a new write
checks current bindings and name availability under the commit fence.
In particular, a
delayed or lost reply after commit remains uncertain at the client.
Disconnection, a changed observation or a reused name during the wait
cannot return the popup to an editable draft. Only a definitive refusal
of the original attempt before commit can do that. An exact replay of
the committed command retrieves its original result even after an
observation changes or the original name is reused.

If the original registration is permanently revoked, a replacement Node
cannot inspect or replay the pending record as the former Node. Use the
existing Operator authority for a read-only resolution of the original
Command ID and Team ID at the saved origin. The Server matches the saved
source and intent within that owner's scope and settles the absence only
after observing durable revocation and checking the result under the writer
fence. This proves no in-flight create from that registration can still
commit. A matching committed result or that proven absence can clear the
local record without a new write to the Team. An inconclusive result leaves
it pending. This recovery does not change who may create a new Team.

### Guide the initial coordinator after commit

Use the same Server-side rule for Picker and `azami team create`. A fresh
create with an initial coordinator seat registers the notice automatically,
including an authorized CLI follow-on with an initial coordinator. If CLI
creation permits a Team with no initial coordinator seat, record that no
notice was due. Adding a coordinator later, renaming the Team, and retrying
a previously recorded create never register a new notice. CLI help and
Picker confirmation explain this input side effect before submission.
Use the new Team's ID throughout, even when its coordinator has other seats.

Write the notice registration and its original Delivery ID in the same
transaction as the Team, name, seats and create result. Scope the single
registration to the immutable Team and original create command. Capture the
initial coordinator's Member, Role, Node, pane, session and placement epoch
from the committed seats. Matching replay returns the original Team and
current notice evidence, without another registration. A rollback leaves
neither Team nor notice. Recover a committed pending notice on startup and
Worker reconnect, even if the popup closed or the Server stopped before
the first reservation. Reopening the popup handles create recovery only.

Use one additional notice purpose on the Team Message delivery path. Reuse
its bounded pending budget, conditional reservation, startup and reconnect
scan, generation fences and Receipt correlation. Keep ordinary Task offers
ahead of notices and keep existing private Message reads and sender rules.
A system notice needs neither a Task nor a Member-sent mailbox entry.
Render a bounded, versioned template with the creator's effective display
language captured at commit. Use only the generated immutable Team ID, the fixed coordinator role statement,
and fixed reading instructions. The earlier draft put the Team name and roster
in the notice; the coordinator now reads both through authorized `team show`.
Keep the purpose, roster, Role IDs, names, labels,
paths and session identifiers out of the text. Use the existing safe
formatting for generated commands and keep the notice stable across retry.

At reservation and again at input admission, require the original active
Team, coordinator Role, Member and placement epoch, and the authenticated
Node and live Worker generation. The Worker revalidates the native binding
at handoff. Movement, movement back, role transfer or Team closure makes
an unadmitted notice ineligible. Never redirect it to a successor. Apply the
existing restore fence so a backup admitted after restore cannot replay a
notice that may have reached a provider since the backup cutoff.

Use the verified native Codex queue or Claude socket. An active turn can
receive a valid native queue entry for later processing without interrupting
that turn. If the verified route cannot safely queue yet, keep the original
notice pending within the existing notice deadline. No synthetic keystrokes
or secondary provider route. Only affirmative evidence of non-submission and
the existing fenced recovery predicate permit another attempt under the same
Delivery ID. A timeout, disconnect, lost output or missing Receipt after
possible input stays uncertain and can only be settled by evidence. One
notice and at most one effective input are the contract. Delivery and agent
response depend on provider availability and safety evidence.

Stage 2 depends on the Team Message path distinguishing temporary native
route failures from terminal failures. Keep a definitely unsubmitted notice
pending when the route can recover. Test that the route recovers within the
same Worker generation and verify an uncertain input is never resubmitted.

The CLI create result and authorized Team detail show the committed Team
independently of notice evidence: pending (including offline or busy),
queued or handed off, Receipt observed, definitively undelivered or expired,
and input outcome unknown. Show a typed reason when known, including a
durable skip when the notice budget is full. Show queuing or handoff only
when supported by evidence. Receipt is evidence of its reported transport
or turn stage. To proceed without a confirmed notice,
show the original Team ID and a verified coordinator's `team show --team
TEAM-ID` and skill commands. Never ask the operator to create the Team again
to obtain a notice. Keep notice failures out of the create failure path once
the Team commits.

#### Initial notice text

English:

```text
Team <TEAM_ID> was created. You are this Team's coordinator.
Read `azami skills show coordinator`, `azami member show --team '<TEAM_ID>'`,
and `azami team show --team '<TEAM_ID>'`.
```

Japanese:

```text
Team <TEAM_ID> が作成されました。あなたはこの Team の司令塔です。
`azami skills show coordinator`、`azami member show --team '<TEAM_ID>'`、
`azami team show --team '<TEAM_ID>'` を確認してください。
```

The authorized Team detail supplies the roster and the user's optional
purpose. With no purpose yet, the coordinator can verify the roster and
wait for an objective.

### First installation through the first Team

Use Herdr 0.9.5 as the initial acceptance baseline, with the matched
Azami release that includes Team naming. Publish one installable Herdr
manifest source at a pinned release ref. Document the exact
`herdr plugin install --ref REF OWNER/REPO[/SUBDIR]` invocation with
the actual source and ref before release. The qualified action is
`azami.open`. Document `herdr plugin action invoke azami.open` as
the launch path without a key. Verify that the released manifest
declares that action.

From a fresh Herdr session without the plugin, install Azami and the plugin.
On an already enrolled machine, use that enrollment. Otherwise follow
[Worker enrollment and startup](../../../docs/getting-started.md#enroll-and-start-a-worker)
with an authorized Operator issuing the initial pairing link.
Verify that the Worker sees a ready agent pane using the existing pane
inventory. Provide the [minimal Formation TOML](../../../docs/formation-file.md#minimal-example)
as the one-file starting point. Open the action without a key, verify
the effective origin and enrolled machine, choose the file, supply a name, seat the
coordinator, review and confirm. Verify the created name, ID and initial
seating in the scoped create result. In the coordinator's window, verify
that the initial notice arrives when enabled and that the first commands
show the Team and purpose without Operator authority. Put the procedure
and recovery for install, action launch or
missing configuration in the shipped guide outside the popup.

### Enroll once on the fresh v0.0.3 deployment

Existing enrollment continues on the same admitted Ledger. The public
v0.0.3 cutover starts a fresh Ledger under ADR 0013
(`5cd27629:docs/adr/0013-fresh-ledger-release-cutover.md`).
That Ledger has no registrations to authenticate the old Worker tokens,
so the cutover requires a new pairing per machine. Importing old
credential digests, copying tokens or accepting unbound old enrollments
would extend the cutover's storage and credential scope. Keep the reset
boundary and reduce hands-on work through the existing commands. On the
Operator machine prepare one short-lived pairing link per required Node
against the new origin. Stage joining and verifying the new origin and
Node in one pass across the fleet. Keep old enrollments available at
their old origin for rollback. Document the exact sequence and safe,
per-machine transfer of each link. A fleet helper can be considered if
the existing one-time procedure proves burdensome. It need not change
the trust boundary or add a Team-create approval.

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
  authority. Ordinary Members gain no directory access. With only
  Worker-create authority, keep the confirmation and scoped create outcome
  visible and explain how the newly seated coordinator can open Team detail
  or directory under ordinary Member authority.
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
| Settings edits and code authentication | Operator-only operations need a setup flow on an untrusted machine. Worker-authorized Team create already uses pairing and join. |
| Automatic pane names and Task-title display | Team and pane labels in the popup prove insufficient in daily use. Establish how to preserve manual labels and prevent two writers before changing stored labels. |
| Formation file discovery and live refresh | Explicit file selection or manual refresh causes repeated selection or freshness problems in normal use. |

## Verification

Stage 1 builds on named Teams and ships Server and unseated CLI creation,
including scoped CLI recovery and the saved Worker origin. Stage 2 adds the
purpose and wires Picker creation to that path. It integrates automatic notice
after Team Message and its temporary
native route recovery are available. A stage 1 create produces no notice.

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
