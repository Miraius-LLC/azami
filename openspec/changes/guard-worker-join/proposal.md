# Guard Worker enrollment replacement

## Why

Redeeming a new pairing input can replace the local Worker credential or
switch its saved server. The old Node still owns its seats, but the new
credential cannot act on them.

## What changes

- Require a terminal confirmation or `--replace` when join finds an
  existing local enrollment.
- Identify the old enrollment and its active Teams and seats where the
  Server can verify them. Explain how to preserve the old enrollment or
  retire its Node after cleanup.
- Preserve first-time enrollment and its hidden or piped pairing input.

## Impact

This adds a read-only Worker RPC and changes join's CLI, diagnostics,
and documentation. The ledger, credential format, and enrollment protocol
remain compatible with existing data.
