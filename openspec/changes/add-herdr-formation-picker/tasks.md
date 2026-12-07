# Tasks

## 1. Connect the picker to Formation Runs

- [ ] 1.1 Declare Herdr workspace and pane actions and a native popup
  entrypoint. Use Herdr invocation context for starting or editing a Run.
  Exercise popup input, close and focus restoration, and the busy outcome
  against the documented host version.
- [ ] 1.2 Read panes, agent sessions, and display metadata from Herdr's
  snapshot and one picker-scoped event subscription. Read Role order and
  seating from the Run interface. Exercise disconnection and event-gap
  refresh.
- [ ] 1.3 Apply the confirmed draft through the Run interface. Verify
  authorization, seating validation, preservation of open Assignments,
  and refresh on stale seating or an unavailable pane.
- [ ] 1.4 Revalidate the intended pane and session immediately before
  Delivery. Exercise a replacement session and a missing binding.

## 2. Implement keyboard selection and confirmation

- [ ] 2.1 Implement pane focus, bidirectional cycling through Unassigned
  and the definition's ordered Roles, Enter to apply, and Esc to discard.
- [ ] 2.2 Verify that changing focus preserves the draft and that only a
  confirmation changes seating. Exercise both starting a Run and adding,
  removing, and moving panes in an active Run.
- [ ] 2.3 Add the separate Run actions view and a disband confirmation
  focused on Cancel. Verify that seating confirmation keeps the Run active
  and that cancelling disbanding preserves the draft.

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
