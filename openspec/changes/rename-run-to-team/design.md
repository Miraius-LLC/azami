# Design

## Context

See proposal.md for motivation. The Assignment-to-Task rename establishes the
precedent for changing public/domain vocabulary while freezing ledger and wire
representations. `show-run-member-status` owns the authorized Member summary;
this change owns its new entry point, not a competing status implementation.

### Evidence and proposed choices

Verified at the planning base: `apps/cli/src/formation.rs` defines the Run
commands and explicit Member/Operator selectors; `apps/cli/src/member_current.rs`
emits run_id and run status guidance; `packages/protocol/src/lib.rs` generates
`run:{command_id}`. The sibling `show-run-member-status` design supplies the
projection and visibility policy; it is a dependency, not evidence that the
current binary already supports that overview. Domain-wide Team naming, frozen
new-ID prefixes and local row selection are recommendations in this proposal;
compatibility still requires the tests listed below.

## Goals / Non-Goals

Make the visible object recognizable as a team, preserve identity and replay,
and offer one-Member inspection. Do not change Formation structure, lifecycle,
seating, Task ownership, or existing per-Team permissions. The directory adds
explicit metadata visibility without inventing a new status store.

## Decisions

### Vocabulary and boundary

Recommend changing the domain and CONTEXT.md to Team, rather than a CLI-only
synonym. A Team is one execution of a Formation, with its own Members, Tasks,
and lifecycle; it is not a reusable Formation or an OS account group. Rename
Rust Run/RunId and live application terminology to Team/TeamId. Keep
`domain/formation` and package boundaries. A CLI-only rename would leave two
names in errors, skills, and contributions, unlike the Task precedent.

Stored event names, JSON payloads, snapshots, database tables/columns, token
claims, RPC/message names, field numbers, capability identifiers, and canonical
command fingerprints remain unchanged. Use explicit boundary DTOs/adapters;
never let a Rust rename alter serialized history implicitly. The new directory uses an additive RPC/capability, not a change to those existing
contracts. No data migration or Formation schema bump is needed. Formation roles and task_defaults stay as
written; stored Formation snapshots and their hashes remain readable.

Treat identifiers as opaque: retain existing `run:` IDs byte-for-byte, including
in new Team JSON. Recommend retaining `run:` for newly generated IDs too in this
change. Unlike changing the public noun, changing ID generation brings replay
and old-server differences without helping command discovery. Never rewrite
command IDs, saved receipts, cursor contents, or user-authored text. Retrying a
recorded creation must return the same identity, even after the Team ends.

### Public surface

| Before | After |
| --- | --- |
| run start/status/seat/end/abandon-input | team start/status/seat/end/abandon-input |
| run seat --add / --seat / --vacate / --reseat | team seat with the same mutually exclusive modes |
| --run ID, on every public command | --team ID |
| member current | member self |
| report | task report |
| inbox | member inbox |
| no coordinator lookup | member coordinator [TEAM] (access policy pending) |
| no Team-scoped Member list | member list TEAM (access policy pending) |
| no global active directory | team list |
| no targeted Member read | member MEMBER_ID |
| structured run_id / source_run_id | team_id / source_team_id |
| public Run/run noun in messages, JSON keys and enum/code names | Team/team noun |

Implementation must inventory every public JSON key, enum value and error code
before changing it, and check in an explicit old/new mapping with fixtures.
Only schema-defined Run vocabulary is translated, including nested authority and
selected-context output. Wire errors translate at the CLI boundary. Exit codes,
retry_safe, numbers, null/availability semantics and user strings stay unchanged.
`scope: run` in the status overview becomes `scope: team`; self/none are unchanged.
Do not recursively replace text in arbitrary JSON or rewrite opaque values.
No legacy CLI/flag aliases or dual public JSON fields are retained. Ordinary
parser errors and existing typo hints handle obsolete syntax.

`member self` remains an argumentless discovery read and returns all verified
seats, not a silently chosen Team. For mutations, keep unique-seat inference,
partial selectors and pinned binding checks; continuing work should specify
--team because another Team ending can change the sole inferred seat.

### Targeted Member read

`azami member MEMBER_ID --team TEAM_ID --as-member CALLER` reads a target through
the caller's verified seat. As with team status, explicit Member mode and
Operator mode never fall back to each other. Operator mode requires the selected
Team and its owning Operator authority; missing credentials are an error.
Member mode can use the existing selector inference rules. The positional target
is never the actor selector. Help gives both authority forms explicitly.

Reuse the ReadRunStatus response and authorized overview from
`show-run-member-status`, then select one row locally from that already-authorized
projection. No extra RPC or capability is necessary. The server still enforces
row visibility before serialization. An ordinary Member requesting another ID
receives the same permission failure whether that ID exists or not; do not
probe for it. A coordinator/owning Operator may select any currently seated row
in the selected Team. An absent row returns a typed member-not-found outcome
within that authorized Team, not a search across Teams.

Reuse exactly the seat, open_tasks, latest_report, latest_cancellation and
observation fields, ordering, redaction, ledger_sequence and renderer from the
status proposal. “Latest report” means authored by that Member, not the newest
report by someone else on a Task it holds. No body or transcript is added.
JSON uses the same overview envelope with one selected row. Unsupported overview
on an older server is unavailable/unsupported, never a fabricated empty Member
or a false not-found. Ended-Team and late-receipt restrictions remain those of
the shared status policy. Fetching all authorized rows costs more than a targeted
RPC, but avoids a new transport and duplicated authorization for this first read.

Reserve `self` for discovery. Use the argument terminator for a literal target
named self (`azami member --team TEAM --as-member CALLER -- self`). Treat old
`current` as obsolete syntax unless explicitly passed as a literal target after
`--`; test collisions and reject accidental compatibility aliases.

### Active-Team directory

`azami team list` means every active Team on the configured server, across
owners, Nodes and caller memberships. It is not a list of Formation templates
or a federation across servers. A Formation can have multiple active Teams;
return one row per Team and do not collapse them by Formation name. Active
means started and not ended, regardless of Worker connectivity or empty seats.
An ended Team disappears from this directory but remains in its ledger.

| Caller | Directory access | Detail access |
| --- | --- | --- |
| Authenticated Operator | All active Teams on this server | Existing ownership checks still apply to status and mutation. |
| Current verified coordinator | All active Teams on this server, including other owners | Full status only for Teams where the caller has existing authority. |
| Ordinary Member | Denied, not silently filtered to own Teams | Own row through the existing status policy. |
| Unauthenticated, stale or ended seat | Denied | Existing command-specific rules. |

This deliberately grants Operators and coordinators knowledge that other Teams
exist; it does not grant access to their Members, Tasks, reports, pane identities,
paths or configuration. Rows contain only team_id and the Formation's display
name (null if absent). Treat the display name as shared directory metadata and
document that boundary. Do not return owner identities, source files, definition
bodies, counts of Tasks or reports, or recovery commands implying detail access.
An ordinary Member denial must be independent of the number or names of Teams.
Use `member self` to discover that caller's own seats.

No flags selects Operator authority. `team list --as-member CALLER --team SOURCE`
selects a verified coordinator seat; existing unique-seat inference applies when
selectors are omitted in explicit Member mode. Here --team is the authority
source, never a directory filter; help must say so. Missing Operator credentials
never trigger seat fallback. Show the selected authority in text and JSON.

Add a capability-gated ListActiveTeams RPC (`formation.active-team-directory`)
with bounded pagination and opaque cursors bound to the authorized caller and
query. Authorize on every page before reading rows; never implement the feature
by reading all Team details in the CLI. Sort by stable Team ID, return no silent
truncation, and expose a next cursor. The unfiltered command traverses pages for
its complete listing; an explicit page-size/page-token requests one page for
automation. Document that this is a live listing, not an atomic snapshot across
pages: concurrent starts/ends can change membership. Do not claim completeness
if a page fails; return failure with the safe continuation cursor where valid.
Keep new wire fields additive and regenerate bindings. Older servers return
unsupported with upgrade guidance, never an own-Team or empty-directory fallback.

The directory is separate from `show-run-member-status`: that proposal continues
to own detailed row projection and its existing authorization. This change owns
only directory metadata and its new permission. The old/new-server compatibility
claim for the rename does not imply old servers support this new operation.

### Object-local report and inbox: adopted decision

Use `azami task report` and `azami member inbox`. Remove root `azami report`
and `azami inbox` without aliases. Inbox still reads the Member's incoming work
across Tasks; it is not `task inbox`. Report retains stdin, --task, --kind,
command-ID replay, authority, exit and retry semantics. Both use --team in the
new syntax generation. This replaces the earlier open alternatives; there is
no remaining report/inbox placement decision.

Update parser, completion, help, failure next_commands, Worker deliveries,
skills and executable examples together. Do not rewrite historical delivered
text or user report bodies. The upgrade mapping covers both root removals.
ADR 0009 no longer permits short root agent operations.

### Team-scoped Member discovery: shape decided, access pending

Reserve `azami member coordinator [TEAM]` for that Team's coordinator and
`azami member list TEAM` for that Team's Members. The positional TEAM is the
target Team ID, not a Formation name. This supports finding another Team's
coordinator from a different repository; repository location is not authority.
The target Team is distinct from any caller-seat authority source selector.

When coordinator omits TEAM, use verified local seat discovery and the existing
selector rules to resolve the caller's own Team. Exactly one eligible Team
resolves the target; zero seats or seats in multiple Teams stop without a lookup
and explain how to supply TEAM explicitly. Never choose the first, most recent,
or current-directory Team, and never fall back to Operator authority. Preserve
the discovered binding through execution and show the resolved Team. This is
target resolution, not authorization: the pending access policy still decides
whether the resolved lookup is permitted. An explicit target does not resolve
an ambiguous acting seat implicitly. `member list TEAM` still requires its target;
this default applies only to coordinator.

Only these command shapes are decided. The access-policy investigation owns
which Operators, coordinators and ordinary Members can discover other Teams'
Members, which fields they receive, and absent/ended/unauthorized outcomes.
Do not infer permission from the existing team list metadata table, silently
reuse its cross-Team permission, or expose names before that decision. Gate
implementation and final authorization scenarios on the investigation result.
Existing targeted Member inspection and team list permissions remain unchanged.
Reserve coordinator and list alongside self in the Member parser; literal
Member IDs matching command words use the existing argument-terminator rule.

### Alignment with object-first help

The help design at 9ffb59a calls the nested alternative A while the earlier
rename design called it B. The exact adopted spellings above are authoritative,
not those labels. Translate its run/current wording to team/self. Use root
object order task, team, member, pane, skills and descriptions Work, Team,
Members, Windows, Guidance (Japanese: 仕事、チーム、メンバー、窓、案内).
Member is no longer described only as Yourself because it includes target reads.

The root summary is `azami <object> <verb>` / `azami <物> <動詞>`.
List task report with Task verbs and member inbox with Member verbs; expose
team list with Team verbs. Keep the decided `member MEMBER_ID` target-read
syntax explicit in Member help rather than presenting the ID as a verb.
Show coordinator/list as planned until their policy and implementation land;
never advertise unavailable commands in executable help. Keep team abandon-input
in Team help and cleanup guidance, outside the routine root verb summary.

Match the help proposal's guidance semantics in both languages: questions use
`azami task report --kind progress`; `task wait` defaults to Results, --progress
includes questions/progress, and `task reports` reads bodies. Missing-work
navigation is `member inbox → member self → team status`: check unread requests,
actual seats and cancellation before escalating to the coordinator, then a human
for Worker inspection. Executable examples include azami and required selectors;
short navigation labels are not copy-and-run commands. `help setup` remains owned
by the help change and must not be advertised as available before it ships.

## Risks / Trade-offs

- Opaque run: prefixes look historical: explain opacity without inventing a
  second identity or requiring people to edit stored data.
- Rust renames can change serialization: frozen historical fixtures, protocol
  regeneration comparison, replay and recorded-command retries gate the cutover.
- Member summary proposal still uses Run/current: consume its policy unchanged,
  translate only this proposal's public vocabulary, and coordinate its docs.
- Old Worker instructions use old CLI syntax: CLI/Worker/skills/scripts must be
  deployed as one public-syntax generation. Do not promise arbitrary mixtures.

## Migration Plan

1. Land/reuse the shared Member summary. Inventory public schemas, record the pending Member discovery access policy, and document the exact output/error mapping.
2. Rename internal types behind frozen adapters; verify existing SQLite and
   disposable PostgreSQL histories, token/transport compatibility, and replay.
3. Cut over parser, JSON, help, completion, recovery commands, Worker guidance,
   installed skill sources and docs together. Update scripts using --run and
   run_id. Update current configuration examples only where they embed commands;
   Formation files and stored records need no edits. Preserve historical records.
4. Stop new coordination during local CLI/Worker replacement; resolve uncertain
   creations using their original command IDs before resuming. Do not blindly
   resend Tasks. Previously delivered text is immutable and may contain obsolete
   commands; upgrade notes supply the mapping, not an automatic replay.
5. Old servers remain usable for existing operations because wire contracts and
   IDs are frozen; new Member inspection requires the shared overview capability.
   Test old-server/new-client and new-server/old-client explicitly. Old clients
   still speak their wire contract but their output/guidance uses their generation.
6. Rollback replaces CLI, Worker and skills together. Stored data needs no
   downgrade; generation-specific scripts and JSON consumers must roll back too.

No implementation, service operation, or live data conversion occurs in this
planning change. Public current-use documentation changes with the executable.
