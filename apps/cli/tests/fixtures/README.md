# Team status JSON fixtures

`team-status.json` fixes the complete Team status JSON envelope, including
the current Member overview, commands, null fields and empty arrays. The
opaque Task IDs, delivery reason codes, and Receipt timestamps are part
of the rendering contract.

The cases include the full overview, a Member's own overview, an ended
coordinator's restricted overview with late Receipts, and an older
response without an overview. The fixture supplies responses at the
rendering boundary. Authorization and projection are exercised in the
Server and application tests.
