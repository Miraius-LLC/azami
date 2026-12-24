# Design

Treat the literal `0` as the initial position in both Task wait modes.
For explicit targets, initialize the existing per-Task cursor as if no
continuation had been supplied. Keep the original argument for command
rendering. All-open replay keeps its existing checkpoint behavior.
No Server, wire, or Ledger changes are required.
