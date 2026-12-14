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
contracts. The vocabulary-only rename needs no data migration or Formation schema bump.
The naming extension below adds storage migrations and reader compatibility gates. Formation roles and task_defaults stay as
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
| no coordinator lookup | member coordinator [--team TEAM] (access policy pending) |
| no Team-scoped Member list | member list [--team TEAM] (access policy pending) |
| no global active directory | team list |
| no editable Team name | team start --name NAME; team rename TEAM --name NAME |
| no targeted Member read | member show --member MEMBER_ID |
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

### Common selectors and self defaults (addenda 3 and 4)

There are exactly four identity/authority options: --team (target Team), --member
(target person, including self/coordinator), --task (target Task), and --operator
(explicit Operator authority). Remove --as-member and --as-team without aliases.
Neither a target ID nor a symbolic Member value chooses who acts.

Without --operator, discover the caller's verified local seats. --team can narrow
those seats to that Team. Exactly one matching seat permits execution; zero or
multiple matching seats stop with safe selection guidance, never selecting by
order, repository, recency, --member or --task. If an explicit cross-Team read has
no matching local seat, a single verified local seat may supply the caller only
where the same-owner coordinator discovery policy permits it. Multiple source seats cannot be
chosen with another flag: stop and ask the caller to use the intended seated pane.
This is a deliberate limitation of the four-option design, not permission to
invent a source selector. Zero verified seats always stops Member-mode actions.

Resolve omitted --team to the actor's Team; omitted --member to the actor itself.
Resolve --member self to that same person, not an identically named Member in
another Team. Resolve --member coordinator to the selected Team's current
coordinator under the approved visibility policy, then apply the operation's
normal authorization. Symbolic resolution does not confer coordinator authority.
If the actor is not a Member of a cross-Team target, self cannot fabricate a target
there: stop and request a valid target, or the coordinator lookup where allowed.
self/coordinator are reserved selector words; existing literal-ID collisions must
be inventoried before implementation and must never silently address another person.

For operations addressing existing Tasks, omitted --task means exactly one open,
non-canceled Task currently owned by the actor in the selected Team. A Result
does not close a Task. Zero or two or more candidates stop with --task guidance;
never choose the latest Task or one owned by --member. Inspect only authorized
candidates. Explicit --task can address historical Tasks where the existing verb
allows it. Create produces a new Task and does not infer an existing one. Pin
resolved IDs and verified origin/pane/session through execution and retries;
revalidate ownership/authority at the existing server boundary. A changed binding
stops before writing. Defaults are intent resolution, not weaker permission.

--operator is supported only where the operation already grants Operator authority
or a new approved policy does so. It never falls back to a seat. Operator mode has
no own Team, Member or Task: require applicable targets explicitly, and reject self
without a verified Member identity. Global team list and new team start have no
existing target to require. Report author remains the verified actor, not --member.
Show authority and resolved Team/Member/Task IDs in text and JSON, including selected
IDs on failure. Continuing work should pin --team and --task: defaults may change
when another Team ends or another Task closes.

### Positional shorthand and input classes

Each verb has at most one primary target kind in the table below. Its positional
form and named option are equivalent, not two independent selectors. If both
are supplied, normalize and resolve them under one verified context: accept the
same identity, reject different identities before action with both spellings in
usage guidance. Do not echo secret input. For multi-Task wait, compare ordered
Task-ID lists; do not silently concatenate conflicting positional/flag lists.
All other identity kinds use flags. A Task ID never chooses the actor's seat.

Content options are --title, --summary, --acceptance, --touching, --kind and stdin for the
body. Keep --command-id for replay and --json/--lang for presentation. These are
not identity selectors. Preserve verb-specific controls such as wait timeout,
pagination, Formation input and atomic seating plan syntax; do not turn their
Role/pane data into actor selectors. Existing --reason content maps to stdin on
cancel/abandon-input rather than introducing a second body channel. Empty required
content remains an error. The cutover must preserve stored command intent after
input normalization, including retry fingerprints.

### Complete agent command argument table

T/M/K mean --team/--member/--task with the defaults above. A dash means the flag
is rejected. Member authority is default; O means --operator is also supported.
P marks an authority policy still pending. Each row retains appropriate display
and replay controls, not options that have no meaning for that verb.

| Command | Team | Member target | Task target | Primary positional target | Authority / other inputs |
| --- | --- | --- | --- | --- | --- |
| team start | T (source Team in Member mode) | — | — | Team (source) | Member/O; --formation, --seat plan, optional --name; new Team returned; O rejects source |
| team rename | T | — | — | Team | Member coordinator/O owner; --name required, --command-id |
| team status | T | — | — | Team | Member/O; authorized overview |
| team seat | T | — | — | Team | Member/O; --add, --seat, --vacate, --reseat plans and existing conflicts |
| team end | T | — | — | Team | Member/O; existing closure checks |
| team abandon-input | T, explicit | — | — | Team | O only; --delivery, reason body on stdin |
| team list | T (authority context only) | — | — | Team (authority context) | Member/O; all active same-owner Teams regardless of T; pagination; O needs no T |
| member self | T | self only | — | Member (self only) | Member; unique own-seat identity, no arbitrary target |
| member show | T | M | — | Member | Member/O; shared status row |
| member inbox | T | self only | — | Member (self only) | Member; own incoming work, existing paging |
| member coordinator | T | coordinator only | — | Team | Member/O lookup; same-owner policy, contact writes owned separately |
| member list | T | — | — | Team | Member/P; selected Team's Members |
| task create | T | M | — | Member (recipient) | Member; --title, --summary, --acceptance, --touching, body stdin |
| task report | T | — | K | Task | Member; --kind, body stdin; actor authors report |
| task reports | T | — | K | Task | Member; pagination |
| task wait | T | — | K, repeatable | Tasks | Member; --timeout, --progress, --after |
| task close | T | — | K | Task | Member; existing acceptance checks |
| task cancel | T | — | K | Task | Member/O; reason body stdin |
| pane list | T (authority context) | — | — | Team (authority context) | Member/O; existing visible pane scope |
| skills show | — | — | — | None (role is content, not identity) | Offline; optional coordinator/member role |
| skills install | — | — | — | None | Local; optional --agent |
| skills status | — | — | — | None | Local installed/bundled versions |
| skills uninstall | — | — | — | None | Local; optional --agent |

For fixed-self/coordinator verbs, omission means the verb's declared target;
explicit incompatible --member values fail rather than changing intent.
member self now resolves one seat: zero/multiple seats produce a diagnostic with
safe candidate/selection guidance, not a successful arbitrary identity. This
supersedes the earlier all-seats-success draft. Offline skills still need no seat.
Team list is the explicit all-Team listing exception: --team selects only the
calling seat's context and never filters rows. Its existing authority table stays.
Seating plans contain explicit destination Role/pane/Member data; --add still
creates Member IDs automatically and never defaults a plan to self.

Examples: `member show member-3` equals `member show --member member-3`;
`task close task:x` equals `task close --task task:x`; `member coordinator`
uses the caller's Team, and `member coordinator OTHER` equals
`member coordinator --team OTHER`. Add azami and required content when presenting
executable examples. Cross-Team coordinator access is limited by the same-owner policy below.

### Targeted Member read

`azami member show --member MEMBER_ID --team TEAM_ID` reads the target through
the caller's verified seat. --operator explicitly selects existing Operator
permissions. `member show MEMBER_ID` is equivalent shorthand. Bare
`member MEMBER_ID` remains rejected; named targets never choose the actor.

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

### Short Task titles

Add optional `task create --title TITLE`, a coordinator-authored display label,
separate from summary, acceptance criteria and the stdin body. Recommend 1–80
Unicode scalar values, nonblank single-line text without control characters;
reject invalid explicit input without silently trimming or truncating. Omission
stores null for compatibility with existing Tasks and scripts. Never synthesize
a title by copying potentially sensitive body text. Existing Task authorization
and immutable IDs remain unchanged.

Include nullable title in authorized Task lists and each open Task's team status
row, retaining task_id as the identity. Multiple Tasks each keep their own title;
never infer ownership or completion from it. Preserve the shared status proposal's
visibility rules. Future Herdr labels may render team-name|member-id|title, but
no window rename or provider integration belongs to this change. Escape display
separators/control syntax at that future boundary, not by altering stored titles.

Add explicit versioned title data and optional transport fields with old-history
null defaults. Include supplied title in new command intent and receipts; same
command ID with a changed title conflicts. Legacy receipts replay unchanged.
Older servers lacking title support must reject an explicit title rather than
silently discard it; omitted titles retain existing compatibility. Coordinate the
additive persistence and reader gates with naming, without rewriting old events.

### Team names: authoritative contract

This change owns Team name allocation, grammar, resolution, reuse and rename.
`contact-team-coordinators` must consume this contract; its earlier permanent,
non-reusable names and no-rename alternative are superseded. Contact permissions
and message delivery remain that proposal's responsibility. Its same-owner directory boundary is adopted here; compare stored nonempty
owner IDs rather than assuming all Teams share the current deployment account.

Names use 1–63 ASCII bytes: `[a-z0-9]+(?:-[a-z0-9]+)*`. No spaces, uppercase,
Unicode, underscores, leading/trailing/repeated hyphens or colons. Exact case-
sensitive matching; reject explicit invalid names without normalization, with
valid examples. This compact shell-safe grammar cannot shadow opaque `run:` IDs.
`--name` is content, not a fifth identity selector. Names are unique among active
Teams across the configured server, independent of Formation or owner.

`team start --name NAME` requests that exact name. An active collision is a typed
conflict, not automatic suffixing; it discloses no owner or Team details. Without
--name, use Formation id as the seed, trying seed, seed-2, seed-3, and the lowest
free suffix thereafter. Existing names from every seed participate in the same
namespace. For suffix length, truncate the seed to fit 63 bytes and trim trailing
hyphens before appending the suffix. If the Formation id is not a valid seed,
stop with `--name` guidance instead of silently inventing a different base name.
No Formation file changes are required. Concurrent starts atomically allocate
different names and report the actual team_name and immutable team_id in text/JSON.

`azami team rename TEAM --name NEW --command-id ID` uses the ordinary Team
selector/shorthand rules; omission of TEAM uses the unique own-Team default.
Only that active Team's current coordinator or its owning Operator may rename
it. Another Team's coordinator, ordinary Members and non-owning Operators cannot.
Check authority before exposing name conflicts. Rename is one atomic ledger write,
recording actor, immutable Team ID, old/new names and command ID. Renaming to the
same name is a successful idempotent no-op receipt. Ended Teams cannot be renamed.
Names released by rename or end become immediately available; no permanent alias
reserves an old name. Tasks, reports, seats, history and ongoing deliveries retain
exactly their existing IDs and bindings.

Resolution and race rules:

1. --team and its positional shorthand accept a current active name or immutable
   ID. Names address active Teams only; use IDs for ended/historical Teams.
2. Resolve through the authenticated server under the operation's visibility
   policy, then pin the resulting immutable Team ID before lookup/write/contact.
   A concurrent rename does not redirect or cancel an already resolved operation;
   normal seat, ownership and lifecycle checks still apply to the pinned Team.
3. If an old name is unbound, fail without auto-following an alias. When the caller
   may discover the former Team, and exactly one authorized historical match is
   known, show its current name and ID as a suggestion, requiring an explicit new
   invocation. Otherwise use generic not-found/list guidance. Do not leak hidden
   Teams or guess among historical reuses.
4. If the old name has been reassigned, a fresh invocation resolves its current
   owner. A bare name cannot encode the user's former intention. Show resolved
   name and ID; advise using the ID for ongoing work and cross-Team reply links.
   Never claim that name reuse can safely retarget an old workflow automatically.
5. Retries use the original command ID and pinned Team ID. The server checks the
   recorded command receipt before resolving a mutable name again. Record both
   the original selector intent and resolved ID in the new naming receipt so a
   lost-response retry cannot rename or create a different Team. Same actor/ID
   and same normalized intent returns the original receipt even after end/reuse;
   changed requested content is a conflict. Compare positional/named synonyms
   under the recorded resolution, not today's namespace. Resolved defaults and
   suffixes are stored results, never recomputed during replay.

Add a capability-gated name resolver and rename RPC (`formation.team-names`),
and optional start-name input/result without changing existing wire tags.
Older servers reject name-dependent operations as unsupported; they must not
create an unnamed Team when the caller requested naming. ID-based existing
operations continue where otherwise supported. Name-aware servers allocate a
name even for old-client starts with omitted name; an invalid seed yields a safe
failure and upgrade/explicit-name guidance, never silent normalization.

Add versioned name allocation/rename events and a transactional active-name index
in storage; indexes must be reconstructible from ledger facts and Team end.
Use the same transaction/write fence for uniqueness, lifecycle, event and command
receipt. New-event writes require reader agreement, and migrations declare their
compatibility in packages/storage/src/compatibility.rs. Existing payloads and
fingerprints remain frozen; the new name-bearing start intent has an explicitly
versioned fingerprint. Historical recorded starts without names replay exactly
as recorded, not with a synthesized name. Mixed old readers cannot accept unknown
name events: gate writes before mutation and document upgrade/rollback limitations.
Rollback below the new reader generation is blocked once such facts are recorded;
this supersedes the earlier vocabulary-only rollback assurance for naming writes.

Existing unnamed Teams remain reachable by ID and show null team_name. An
active legacy Team can acquire its first name through rename; do not backfill
history or allocate names merely by reading. Their Formation snapshots remain
unchanged. Directory/status/help display team_name beside team_id and label the
Formation separately. Names disclose no extra authorization; visibility remains
operation-specific.

Illustration for three Teams, not a claim about live state: the first two use
the supplied Formation id azami-mini-2; the third uses a hypothetical docs-review
Formation because its actual id was not supplied.

| Start | Formation id | Assigned name | Immutable ID (illustrative) |
| --- | --- | --- | --- |
| First, no --name | azami-mini-2 | azami-mini-2 | run:example-a |
| Second, no --name | azami-mini-2 | azami-mini-2-2 | run:example-b |
| Third, no --name | docs-review | docs-review | run:example-c |

`azami team rename azami-mini-2-2 --name review --command-id rename-example`
changes only the second name; run:example-b and its work remain unchanged. After
the first Team ends, another start may receive azami-mini-2. A queued reply to
run:example-a must never switch to that successor. No live lookup is needed to
illustrate these rules, and no private machine/repository details are published.

### Active-Team directory

`azami team list` means every active Team on the configured server, across
Nodes and caller memberships within the authenticated Operator owner. It is not a list of Formation templates
or a federation across servers. A Formation can have multiple active Teams;
return one row per Team and do not collapse them by Formation name. Active
means started and not ended, regardless of Worker connectivity or empty seats.
An ended Team disappears from this directory but remains in its ledger.

| Caller | Directory access | Detail access |
| --- | --- | --- |
| Authenticated Operator | All active Teams owned by that Operator | Existing ownership checks still apply to status and mutation. |
| Current verified coordinator | All active Teams with the same Operator owner | Full status only for Teams where the caller has existing authority. |
| Ordinary Member | Denied, not silently filtered to own Teams | Own row through the existing status policy. |
| Unauthenticated, stale or ended seat | Denied | Existing command-specific rules. |

This grants Operators and coordinators knowledge of other same-owner Teams
only; it does not grant access to their Members, Tasks, reports, pane identities,
paths or configuration. Rows contain team_id, nullable team_name, the Formation's display name
(null if absent), and nullable coordinator_node_name. Treat these names as shared directory metadata and
document that boundary. Do not return owner identities, source files, definition
bodies, counts of Tasks or reports, or recovery commands implying detail access.
An ordinary Member denial must be independent of the number or names of Teams.
Use `member self` to discover that caller's own seats.

No flags uses the caller's uniquely verified seat. --team narrows the calling
seat context only; the result still includes every active same-owner Team. --operator
selects Operator authority explicitly. There is no --as-member or --as-team.

The directory spans every machine/Node connected to the same server under the
same Operator, not only the caller's local Node or repository. Expose the readable
Node name of the currently seated coordinator as coordinator_node_name. Resolve
it from the authoritative coordinator seat's Node registration, never from the
caller machine, an arbitrary Member or a pane label. Do not expose pane/window
names, session identifiers, addresses, credential details or extra Node metadata.
A disconnected Node does not remove the active Team; its registered display name
is still shown and is not a promise of connectivity or readiness. If no coordinator
is seated or a readable Node name is unavailable, return null and display a clear
“not seated” or “name unavailable” label as appropriate without inventing a host.
Readable Node names need not be unique and are labels, not selectors or authority.
Coordinator replacement uses the newly committed seat's Node on the next read;
each row must join one coherent seat/Node identity rather than mixing sessions.
Cross-machine coordination uses the same server's immutable Team IDs and contact
policy; no server federation or local-machine filtering is introduced.

Filter by the authenticated Operator owner before pagination or projection.
For coordinator calls use the owner of the verified source Team. Unknown owner
identity fails closed. Directory cursor scope includes owner and actor; recheck
on each page. A cross-owner Team and an unknown/unauthorized Team must have the
same unavailable outcome during coordinator lookup, with no name, ID, count or
historical-name suggestion disclosure. Ordinary Members may look up only their
own coordinator; current coordinators may look up same-owner peers; Operators
may inspect owned coordinators but cannot impersonate a coordinator to send.
Detailed contact writes remain owned by contact-team-coordinators. member list
is not approved as a cross-Team roster. Global active-name uniqueness still spans
owners: a collision returns only generic unavailable-name guidance, not owner data.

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

Use `azami member coordinator [--team TEAM]` and
`azami member list [--team TEAM]`. Both default to the caller's own uniquely
verified Team under the shared selector rules; zero or ambiguous seats stop with
selection guidance. --team names the target and verified seat discovery identifies the caller;
--member never selects authority. Repository location is not authority.

Coordinator discovery uses the same-owner policy above. The remaining access-policy
investigation owns member list visibility and its absent/ended/unauthorized outcomes.
Do not infer permission from the existing team list metadata table, silently
reuse its cross-Team permission, or expose names before that decision. Gate member list
implementation and final authorization scenarios on that investigation result.
Existing targeted Member inspection and team list permissions remain unchanged.
Use named target selectors; no positional Member ID parser exception remains.

### Alignment with object-first help

The help design at 9ffb59a calls the nested alternative A while the earlier
rename design called it B. The exact adopted spellings above are authoritative,
not those labels. Translate its run/current wording to team/self. Use root
object order task, team, member, pane, skills and descriptions Work, Team,
Members, Windows, Guidance (Japanese: 仕事、チーム、メンバー、窓、案内).
Member is no longer described only as Yourself because it includes target reads.

The root summary is `azami <object> <verb>` / `azami <物> <動詞>`.
List task report with Task verbs and member inbox with Member verbs; expose
team list with Team verbs. List show with the other Member verbs and describe --member as the target,
separately from the verified acting seat.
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
6. Rollback replaces CLI, Worker and skills together. Vocabulary-only stored data needs no downgrade; new naming events require the
   reader-generation rollback gate above. Scripts and JSON consumers must roll back too.

No implementation, service operation, or live data conversion occurs in this
planning change. Public current-use documentation changes with the executable.

## Reconciliation with contact-team-coordinators at 26c85c2

This comparison is against the specified commit, not a claim about later edits.
The contracts here own names and common arguments. The other worktree remains
unchanged; its owner applies these corrections. The same-Operator boundary is now
aligned here and is no longer an open policy conflict.

| Topic / reference in contact design | Required reconciliation |
| --- | --- |
| Context says rename spec still has --as-member/--as-team and positional restrictions | Stale: four selectors, verified actor, and equivalent primary positional targets are now authoritative here. Remove that claim. |
| Section 1: names start with a letter, maximum 48 characters | Use this design's 1–63 ASCII bytes, lowercase alphanumeric segments; a digit may start a name. |
| Section 1: invalid Formation id becomes team-N | Stop and request explicit --name; do not invent another seed. |
| Section 1 / Non-Goals: no explicit naming or rename | Adopt start --name and authorized team rename --name --command-id; this change owns both. |
| Section 1: names never reused after end | Names are unique only among active Teams and released on end or rename. Fresh name resolution can target a successor; ongoing work/replies/retries pin immutable IDs. |
| Section 1: allocation always resolves collisions automatically | Only omitted names get suffixes. Explicit occupied names fail without disclosure. |
| Section 2: directory has exactly team_id/team_name | This design also retains nullable Formation display name and coordinator_node_name as authorized same-owner metadata; list every Node on the same server, not only the caller machine. Align the row contract; never include Formation body/path or other-owner metadata. |
| Section 3: reply example uses a peer name | Use the original immutable peer Team ID in executable reply guidance, as its Section 5 already requires. Names are display labels, not stable reply targets. |
| Sections 2–3: four selectors, positional equivalence, self defaults, coordinator-only target | Consistent; preserve these rules and the zero/multiple-seat stop. Do not revive actor flags. |
| Section 2: same-owner directory and coordinator discovery | Adopted here: server-side owner filtering, ordinary Member own-coordinator only, opaque unavailable for foreign targets. No cross-Team roster permission follows. |
| Section 6: owns name allocation events/index | Naming schema, migration and event contract belong here; contact consumes the resolver and pins IDs. Avoid two independent allocators or event versions. |
| Contact has no task title | No contact Task is created. --title belongs to task create here; contact message bodies and purpose stay separate. |

The shared status proposal must additionally project nullable Task titles and
current Team names without expanding authorization. This is a dependency update,
not implementation of Herdr window labels or cross-Team Task visibility.
