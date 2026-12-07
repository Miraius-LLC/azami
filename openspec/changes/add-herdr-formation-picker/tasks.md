# Tasks

Implement after the atomic start and seating commands and the Run end
command from `extend-run-lifecycle`, the public APIs from
`add-localized-messages`, and the guarded delivery contract from
`add-message-delivery` are available.

## 1. Connect the picker to Formation Runs

- [ ] 1.1 Declare Herdr workspace and pane actions and a native popup
  entrypoint. Use Herdr invocation context for starting or editing a Run.
  Exercise popup input, close and focus restoration, and the busy outcome
  against the documented host version.
- [ ] 1.2 Read panes, agent sessions, and display metadata from Herdr's
  snapshot and one picker-scoped event subscription. Parse typed
  responses and use Herdr's session reference for the live binding.
  Read Role order and seating from the Run interface. Exercise
  disconnection and event-gap refresh.
- [ ] 1.3 Send one Run command per confirmed draft, including all initial
  seating or all seating changes. Exercise a move of an already seated
  session within the same Run. Verify permission checks, preservation of
  open Assignments, and refresh on a stale Run revision without showing
  the revision. Exercise a failed multi-pane change with no partial
  effect and a lost response followed by an exact retry with the same
  command ID.
- [ ] 1.4 Display the held and unconfirmed outcomes from the Message
  delivery interface. Exercise a replaced session, a host without a
  guarded route, an unknown send result without retry, and a held
  outcome while the picker is closed.

## 2. Implement keyboard selection and confirmation

- [ ] 2.1 Implement pane focus, bidirectional cycling through Unassigned
  and the definition's ordered Roles, Enter to apply, and Esc to discard.
- [ ] 2.2 Verify that changing focus preserves the draft and that only a
  confirmation changes seating. Exercise both starting a Run and adding,
  removing, and moving panes in an active Run.
- [ ] 2.3 Add the separate Herdr disband action and a confirmation that
  identifies the Run and focuses Cancel. Verify cancellation and that
  seating confirmation keeps the Run active.
- [ ] 2.4 Show additions, removals, and moves before submission. Mark
  conflicting pane rows and prevent submission until each Role has at
  most one selected pane. Exercise a concurrent seating change.

## 3. Render and localize the picker

- [ ] 3.1 Render pane identity, activity with stale and unavailable states,
  Role choices, and outcomes. Summarize shared fresh agent and model values.
  Verify that an optional account name appears only while its current
  session binding is confirmed.
- [ ] 3.2 Use the public localization and message APIs for English and
  Japanese. Keep picker text and mappings in the renderer, and Herdr
  delivery in the adapter. Preserve user-supplied Role names and pane
  titles, and check the dependency rules delivered by
  `add-localized-messages`.
- [ ] 3.3 Check the screen in both locales and at a narrow terminal width.
  Verify focus visibility, role selection, confirmation, and readable
  recovery text when seating changes while the picker is open.

## 4. Verify integration and latency

- [ ] 4.1 Verify azami-owned settings through `azami-config` and
  agent-specific capabilities through `AgentDefinition` and adapters.
  Check the workspace dependency rules and exercise a session with
  missing optional metadata.
- [ ] 4.2 Run fixture-based behavior checks and a native Herdr smoke
  check. Cover Esc cancelling without a server mutation, conflicts,
  stale observations, reconnect, and changed delivery bindings.
- [ ] 4.3 Measure launch to first usable frame, key input to selection,
  and Herdr event to rendered activity. Record the fixture, conditions,
  criteria, sample count, and p50, p95, and p99 in `docs/experiments`.
  Link any adoption decision to the recorded evidence.
