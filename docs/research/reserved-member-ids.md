# Reserved Member ID research

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** Investigation only.

## Observations

- At `5d9f806`, the CLI `SeatSelection` rejects ASCII case variants of
  `self` and `coordinator` in the Member position (apps/cli/src/formation.rs:1788–1808).
  The CLI smoke test expects `reserved_member_id` and exit 2 for a mixed-case
  value (apps/azami/tests/cli_smoke.rs:45–63). Member show interprets the
  lowercase words as selectors before matching an ordinary ID
  (apps/cli/src/member_current.rs:193–215). The Role name is separate.
- The v0.0.2 CLI's corresponding parser checks only that the three parts
  are nonblank (v0.0.2:apps/cli/src/formation.rs:1275–1292). It passes the
  Member text through to the initial-seat request or seating-plan request
  (same file:1314,1650–1660,1737–1743). Current RPCs decode the text into
  `MemberId` for either initial seating or plan changes
  (apps/server/src/run_commands.rs:215–224,673,742–762). The ID is a string
  wrapper (domain/formation/src/lib.rs:30). The domain checks Role, occupancy,
  Member uniqueness and session binding without a reserved-word check
  (domain/formation/src/run/seating.rs:336–372). Legacy `SeatMember` replay
  also accepts such IDs (domain/formation/src/run.rs:1154–1174).
- The storage roundtrip fixture writes an initial seat with the literal
  Member ID `coordinator` and checks an exact retry against the original
  result, with a binding callback that would panic on a new write
  (packages/storage/src/ledger.rs:3356–3358,3424–3432,3513–3523).
  The v0.0.2 source has that same literal fixture
  (v0.0.2:packages/storage/src/ledger.rs:3230). I parsed the checked-in
  release capture (34 JSONL rows) and ledger-v1 sample (8 lines), including
  nested transition JSON. Neither had an exact case-insensitive match in the
  Member, actor, or handover ID fields checked
  (the [archived release capture](https://github.com/Miraius-LLC/azami/tree/353a25d23414d9a6a43e3819158dc013bc735171/packages/storage/tests/fixtures/v0.0.2) and
  packages/storage/tests/fixtures/ledger-v1.jsonl). The release capture is a
  selected sample, as its README explains. No database was opened, and
  the roundtrip and smoke tests were read without executing them.
- Existing retry handling distinguishes a committed command from a new
  insertion. The old CLI can look up a seating intent before resolving
  current panes (v0.0.2:apps/cli/src/formation.rs:1677–1699). The server
  authorizes the lookup and Ledger matches the stored intent and actor
  (apps/server/src/run_commands.rs:320–345,
  packages/application/src/run_commands.rs:568–581,
  packages/storage/src/ledger.rs:759–795). On write, storage looks up a
  committed Command ID in the writer transaction and returns the replay
  before the new-write path (packages/storage/src/ledger.rs:2174–2182,
  2243–2281). A retry still has to match the recorded Run, intent or
  event batch, and actor (same file:2859–2897,2969–2994) and pass the
  applicable server authorization. Keeping the Command ID while changing
  an original reserved ID to another ID can produce a conflict.

## Implications to evaluate

Both spellings could exist in a real Ledger even though the checked-in
capture has no matching Member ID. An authorized old CLI or direct client
could have chosen either spelling. A literal ID can be shadowed by the
selectors in Member show. The code does not establish how often this occurs
or whether a specific installation contains one.

The shared RPC decoder is early enough to see every explicit placement, but
a blanket check there would also reject historical payloads before exact
retry matching. The common post-lookup, pre-append seating validation covers
both new team creation and seating changes
(packages/application/src/lib.rs:107–132,193–240,
packages/storage/src/ledger.rs:2712–2722,
packages/storage/src/ledger/seating.rs:58–130). `Add.member` and
`Transfer.successor` introduce IDs. `Vacate.member`, `Reseat.member`, and
`Transfer.outgoing` address existing IDs and may be needed to operate or
remove a historical seat (domain/formation/src/run/seating.rs:82–111,355–369).
The placement helper includes Reseat, so treating every placement as a new
ID would also affect historical members. Putting the rule in the shared
domain replay validator or ID decoder would also affect reading old data,
because replay passes recorded batches to the same seating validation
(domain/formation/src/run/seating.rs:428–470).

Compatibility cases to distinguish are historical history reads, exact
authorized retry, conflicting reuse of a Command ID, references to existing
seats, and an uncommitted old-client request introducing a reserved ID.
The existing seating RPC and error output already carry validation failures
(apps/server/src/run_commands.rs:694–697,891–911). These cases can be examined
without a new command.

## Server enforcement audit

Rechecked at `16343da`. Formation validates Role IDs and the coordinator
Role reference (`domain/formation/src/definition.rs:114`); Member IDs come
from the seating request. A Role named `self` or `coordinator` is valid.
The v0.0.2 parser passes nonblank Member IDs through unchanged
(`v0.0.2:apps/cli/src/formation.rs:1275–1314`). Its server decodes Add and
Transfer without a reservation check
(`v0.0.2:apps/server/src/run_commands.rs:655–697`). This also applies to
direct callers of those RPCs. The checked-in releases are examples and
cannot establish what was stored on any deployment.

Check new Add members and Transfer successors in the existing writer
transaction after authorization and committed-command lookup, before
testing the target observation or writing any Event. This covers initial
seating and both existing-Role and new-Role adds. Keep readers, Event
decoders and replay unchanged. Existing Member IDs remain valid for
removal, movement, transfer out and authorized work. Authorized
matching command retries keep the recorded result and altered requests
under the same Command ID still conflict. Use Team status or the
authorized Member list to see exact historical IDs. The lowercase
`member show` aliases retain their selector meanings. Resolve `self` once
to the verified caller's literal ID, including when that ID is
`coordinator` and their Role is not the coordinator Role.
