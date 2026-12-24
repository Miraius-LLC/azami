## Decisions

- Resolve a Team name through the existing verified Formation entry selector.
  Pass the resolved Team ID to the close operation and its retry guidance.
- Select the inferred Task from the coordinator's verified Team snapshot.
  The Ledger projection already tracks whether a Result belongs to the
  current assignment. Use the prepared target ID for execution and automatic
  reconciliation. Recovery guidance spells out the Task and Team IDs.
- Resolve an omitted addition window through the same candidate rules used to
  verify explicit windows. Carry the selected Node, pane, and window identity
  into the existing one-shot seating intent.
