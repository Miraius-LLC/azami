# Tasks

Implement the initial picker with the atomic start and seating commands
from `establish-formation-run-lifecycle`, the `connect-workers-to-server` observation
view through `add-server-client`, and the public localization API from
`add-localized-messages`.

## 1. Connect the picker to Formation Runs

- [ ] 1.1 Declare Herdr workspace and pane actions and a native popup
  entrypoint. Use Herdr invocation context for starting or editing a Run.
  Exercise popup input, close and focus restoration, and the busy outcome
  against the documented host version.
- [ ] 1.2 Read the server's revisioned view of Worker pane and agent
  observations through the client. Read Role order and current seating
  from the Run interface. Use the resolved server endpoint and unary
  budget for the CLI-hosted popup, and verify both in the wired popup.
  Exercise stale and unavailable observations and recovery through the
  shared client.
  - [x] 1.2.1 Open the picker through the shared client and exercise the
    projection at the picker boundary with fixture responses. Keep Role
    order, pane and session identity, and revision checks in the view.
  - [ ] 1.2.2 Exercise recovery and seating refresh through the shared
    client. Carry affected pane-to-session binding revisions in the
    seating proposal for server-side freshness checks. Verify that the
    server rejects a proposal when a displayed binding becomes stale.
- [ ] 1.3 Send one Run command per confirmed draft, including all initial
  seating or all seating changes. Use the shared lifecycle start and
  apply-plan commands with the application authorization policy.
  Exercise a move of an already seated
  session within the same Run. Verify permission checks, preservation of
  open Assignments, and refresh on a stale observation or seating-plan
  revision without showing either revision. Exercise a failed multi-pane
  change with no partial effect, and lost responses with and without a
  server idempotency guarantee. Cover the Operator's first Run and a
  coordinator's follow-on Run of the same Formation. Verify that Events
  preserve ownership and the actor. Exercise recovery from a rejected
  Member token without replaying the command or changing the actor.

Tasks 1.2 and 1.2.2 carry the popup wiring and refresh checks from
[shared client tasks 1.4 and 2.5](../add-server-client/tasks.md).
Tasks 1.2 and 1.3 carry the picker integration from
[Run lifecycle task 6.4.1](../establish-formation-run-lifecycle/tasks.md#6-shared-application-and-seating).

## 2. Implement keyboard selection and confirmation

- [ ] 2.1 Implement pane focus, bidirectional cycling through Unassigned
  and the definition's ordered Roles, Enter to apply, and Esc to discard.
  - [x] 2.1.1 Exercise the draft and its English and Japanese display
    through a fixture client. Verify cyclic Role selection, focus changes,
    confirmation, discard, and that internal identifiers stay out of the
    display.
  - [ ] 2.1.2 Connect the Herdr popup's keyboard input and redraw loop to
    the draft and the server client.
- [ ] 2.2 Verify that changing focus preserves the draft and that only a
  confirmation changes seating. Exercise both starting a Run and adding,
  removing, and moving panes in an active Run.
- [ ] 2.3 Show additions, removals, and moves before submission. Mark
  conflicting pane rows and prevent submission until each Role has at
  most one selected pane. Exercise a concurrent seating change.

## 3. Render and localize the picker

- [ ] 3.1 Render Herdr pane labels, activity with stale and unavailable
  states, Role choices, and Run command outcomes. Identify Runs by
  Formation name and start time. Summarize shared fresh agent and model
  values. Check that internal IDs and account names stay out of the UI.
- [ ] 3.2 Use the public localization API for English and Japanese.
  Keep picker text and mappings in the renderer. Preserve user-supplied
  Role names and pane labels, and check the dependency rules delivered
  by `add-localized-messages`. Use the shared display preference lookup
  and verify OS locale selection and English fallback in the popup.
  This carries the picker portion of
  [shared config task 2.2.2](../add-shared-config/tasks.md#2-consumers-and-compatibility).
- [ ] 3.3 Check the screen in both locales and at a narrow terminal width.
  Verify focus visibility, role selection, confirmation, and readable
  recovery text when seating changes while the picker is open.

## 4. Verify integration and latency

- [ ] 4.1 Verify azami-owned settings through `azami-config` and
  agent-specific capabilities through `AgentDefinition` and adapters.
  Check the workspace dependency rules, the user's local configuration
  lock, and a session with missing optional metadata.
- [ ] 4.2 Run fixture-based behavior checks and a native Herdr smoke
  check. Cover Esc cancelling without a server mutation, conflicts,
  stale observations, reconnect, and rejection of stale binding
  revisions. Verify that unrelated observations preserve the draft.
- [ ] 4.3 Measure launch to first usable frame, key input to selection,
  and Herdr event to rendered activity. Record the fixture, conditions,
  criteria, sample count, and p50, p95, and p99 in `docs/experiments`.
  Link any adoption decision to the recorded evidence.

## 5. Follow-up actions and delivery display

- [ ] 5.2 After `add-message-delivery` defines the outcome read contract,
  display held and unconfirmed Delivery outcomes from the server client.
  Exercise the visible held outcome from a host without the send-time
  precondition and the corresponding coordinator notification.
  Verify that displaying an unconfirmed outcome submits no input.

## Deferred after v0.0.2

- [ ] 5.1 Add the separate Herdr disband action using the
  `establish-formation-run-lifecycle` end command. Identify the selected Run by
  Formation name and start time, default to Cancel, and exercise an
  ambiguous match.
