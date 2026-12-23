## Context

Windows publishes verified owned launches directly. Its observation currently
omits the pane label, while Herdr exposes it through `pane.get`.

## Decisions

- Query the named pane through the authenticated Herdr adapter and require a
  matching response and terminal process generation.
- Carry the optional label with the owned launch observation. Refresh the label
  on the existing lifetime check, with a separate deadline from launch
  verification. A failed label read supplies no label and does not alter
  the outcome of ownership verification.
