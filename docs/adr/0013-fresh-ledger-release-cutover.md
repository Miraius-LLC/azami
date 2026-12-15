# 0013 — Fresh Ledger for the v0.0.3 cutover

## Decision

Server startup and explicit migration initialize an empty destination.
An existing Ledger opens if its migration versions and checksums match.
Otherwise the Server refuses before applying migrations and gives recovery
guidance. SQLite performs its normal journal recovery.

Start public v0.0.3 on a [separate fresh Ledger](../operations/upgrade-v0-0-3.md)
with matching Server, Worker, and CLI builds. Archive the v0.0.2 deployment.
Identical migration histories may pass startup checks. Verify the public
cutover destination separately.

Development builds can reopen a compatible Ledger automatically. Verify a
backup before replacing the deployment. This policy supersedes the public
compatibility assumptions in ADRs [0003](0003-protocol-transport-and-auth.md),
[0004](0004-delivery-and-state.md), [0005](0005-storage-and-speed.md), and
[0011](0011-seated-run-authority.md) for this cutover.
