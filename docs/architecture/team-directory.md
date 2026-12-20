# Active Team directory read API

This page records the original API design and its implementation checks.
For current CLI usage, see [Team discovery and selection](../conventions/cli.md#selectors-and-authority).

`FormationService.ListActiveTeams` is an additive read gated by
`formation.active-team-directory`. The shared client negotiates this capability
before dispatch and reports protocol incompatibility on older servers, rather
than returning an empty or own-seat listing. The CLI parser and public terminology
cutover are owned by the separate Stage 1 CLI implementation.

The request accepts an optional immutable `machine_id`, a `page_size` (0 means
50; 1–100 is accepted), and a continuation `page_token`. There is no Team selector.
The response has `teams` and `next_page_token`; an empty token ends that live read.
Rows contain the immutable Team ID and optional coordinator Node ID. Team name,
Formation display name, and coordinator Node name are absent until authoritative
naming data exists; this read does not invent or persist names. No pane/session,
credential, work, report or owner detail is serialized.

An authenticated Operator sees only Teams with that stored nonempty owner.
A Member credential first has to match its current seat. The server then evaluates
all active seats at the same verified Node/pane/session binding, retaining only
owners for which a seat currently holds the coordinator Role. It does not choose
one Team as a write actor. Ordinary-only contexts, stale seats, unknown owners,
and Worker credentials fail. Each page repeats this authorization. Other owners'
Teams cannot consume page slots or appear through a machine filter.

Storage replays a consistent read-only ledger snapshot without creating credentials,
indexes, names, or events. Application code authorizes and filters that snapshot.
Rows sort by immutable Team ID. `machine_id` matches the coordinator's binding,
not another Member's Node; unseated coordinators do not match, while disconnected
but seated coordinators do. This read spans Nodes on one server, not repositories
or server federation. Liveness is not a condition for an active Team.

The opaque continuation binds the verified context set, owners, filter, and page
size, plus the last returned ID. Changed contexts or filters reject continuation
as invalid arguments; restart with an empty token. The cursor is not authority:
all rows are authorized again even if a caller modifies the continuation offset.
No raw context material is placed in the cursor. Pages are live snapshots rather
than a frozen export; concurrent starts/ends may change membership. Consumers
must follow every token and fail visibly if a page cannot be retrieved, rather
than presenting partial rows as a complete listing.

No existing wire tags, event payloads or migrations change. Existing ledger reader
compatibility remains intact. Focused coverage lives in application
`tests/team_directory.rs`, server read-route/paging tests, client capability tests,
and the storage discovery fixture shared with its ignored PostgreSQL counterpart.

## Implementation verification

The implementation checkout passed `mise run check` (exit 0): 762 tests passed,
36 skipped, plus formatting, Clippy, dependency boundaries, generated binding
verification and documentation tests. OpenSpec strict validation passed all 43
items. Earlier attempts found test-only compile errors (a missing seat-vacate
member and a Bytes/Vec conversion); both were fixed before the successful run.
PostgreSQL tests were not run: the local Docker daemon was unavailable, and no
existing service or user configuration was changed. SQLite directory coverage
ran successfully. This check preceded the CLI integration.

### Directory regression coverage

The follow-up test change passed one complete `mise run check` invocation
(exit 0; 765 passed, 37 skipped). Focused HTTP and SQLite runs also passed.
The first focused replacement attempt reused the occupied session and was
rejected by the existing seating rule; the fixture now replaces the coordinator
with a new session. No production behavior changed.

- `team_directory_rejects_replaced_coordinator_credential_and_cursor` uses real
  Worker preparation/exchange and HTTP authentication. After replacement, the old
  credential fails with and without its cursor; the new credential rejects the
  old cursor and can restart and finish the listing.
- `team_directory_foreign_teams_do_not_change_page_counts_or_tokens` compares all
  pages before/after inserting foreign-owner Teams before, between and after the
  visible IDs, for both Operator and coordinator credentials. It also resumes an
  existing cursor after insertion.
- `sqlite_team_directory_preserves_owner_node_and_lifecycle_scope` and
  `postgres_team_directory_preserves_owner_node_and_lifecycle_scope` share a storage
  contract checking complete owner/Node/lifecycle facts and unchanged ledger data.
  Authorization remains in the application; storage retains even foreign/ended
  facts needed to authorize the read. The PostgreSQL test is ignored by default
  and selected by CI's `postgres_` filter, with its own disposable schema. It was
  not executed locally, as requested; no Docker or existing service was started.
