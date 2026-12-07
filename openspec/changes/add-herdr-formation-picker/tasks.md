# Tasks

## 1. Connect the picker to Formation Runs

- [ ] 1.1 Add the bundled Herdr plugin's picker entry for starting a
  Run from a selected definition and for editing a running Run.
- [ ] 1.2 Read the candidate panes, their authorized activity summaries,
  Role order, and current seating through the existing integration boundaries.
- [ ] 1.3 Apply the confirmed draft through the Run interface. Verify
  authorization, seating validation, preservation of open Assignments,
  and refresh on stale seating or an unavailable pane.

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

- [ ] 3.1 Render pane identity, current activity or an unknown status,
  Role choices, and outcomes. Show shared agent and model values once and
  distinguish the rows that have different values.
- [ ] 3.2 Use the public localization and message APIs for English and
  Japanese. Keep picker text and mappings in the renderer, and Herdr
  delivery in the adapter. Preserve user-supplied Role names and pane
  titles, and check the dependency rules delivered by
  `add-localized-messages`.
- [ ] 3.3 Check the screen in both locales and at a narrow terminal width.
  Verify focus visibility, role selection, confirmation, and readable
  recovery text when seating changes while the picker is open.
