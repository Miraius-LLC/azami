## Context

The CLI observes its local pane, then the Server checks the Worker's
observation during Prepare and Execute. Each can return the same diagnosis.

## Decisions

- Carry the stage alongside the existing observation failure kind. Classify
  local Herdr failures at the observation call and Server refusals at their
  RPC boundaries. Preserve the last classified failure during retry.
- Render a localized sentence and an additive `diagnostic.observation_stage`
  value. Omit the field where the existing failure has no known stage.
- Use the existing error path for missing or mismatched seats and for
  interrupted or uncertain outcomes.
