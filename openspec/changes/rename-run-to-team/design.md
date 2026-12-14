# Design

## Stage 1: authoritative command table

This table is the sole command/argument contract for this change and its help and
contact dependencies. Stage 1 is the syntax/default/help cutover; Stage 2 is not
advertised or implemented by it. Other designs must reference this table rather
than maintain a competing copy. `T`, `M`, `K`, `N` mean --team, --member, --task,
--machine. Stage 1 accepts immutable IDs, not the future readable names. O means
--operator is supported; otherwise authority is the verified Member seat.

| Command | Team | Member | Task | Machine | Positional form | O / omission and operation inputs |
| --- | --- | --- | --- | --- | --- | --- |
| team create | Optional source T | — | — | — | None in Stage 1; new name reserved for Stage 2 | O; --formation and explicit --seat plan; Member source defaults to own Team |
| team show | T | — | — | — | Team | O; own Team default; ambiguous reads return authorized per-seat results |
| member add | T | — | — | — | ROLE@LABEL entries, repeatable | O; --add ROLE@LABEL repeatable; automatic IDs, vacant Roles only |
| member delete | T | Required M, repeatable | — | — | Members | O; remove explicit seats, never history |
| member move | T | Explicit destination entries | — | — | ROLE=MEMBER entries, repeatable | O; --move ROLE=MEMBER repeatable; same Member/session; reject unfinished Tasks |
| team close | Required explicit T | — | — | — | Team | O; never infer target; existing closure checks |
| team abandon-input | Required explicit T | — | — | — | Team | O only; required --delivery evidence reference, --reason, --command-id |
| team list | — | — | — | Optional N | None | O; all active same-owner Teams across Nodes; never a Team selector disguised as a filter |
| member show | Optional T | M, default self; coordinator is symbolic target | — | — | Member | O; no selectors returns verified own seats as a list, including zero/multiple |
| task list | T | self only | — | — | Member (self only) | Work assigned to self and cancellation notices; other-person targets rejected; scoped multi-seat reads |
| member list | T | — | — | — | Team | O; authorized same-Team rows only, never a cross-Team roster |
| task create | T | Required explicit M | — | — | Recipient Member | Exactly one acting seat; --summary, --acceptance, --touching, body stdin; no --title yet |
| task write | T | — | K | — | Task | Required --kind progress/result (no default); stdin; omitted K only for one currently held open Task |
| task read | T | — | K | — | Task | Report bodies; omitted K only for one currently held open Task; paging |
| task wait | T | — | Required explicit K, repeatable | — | Tasks | Always state monitored Tasks; --timeout, --progress, --after |
| task close | T | — | Required explicit K | — | Task | Coordinator explicitly identifies the result it accepts; --command-id |
| task cancel | T | — | Required explicit K | — | Task | O; never infer Task; --reason and --command-id |
| pane list | — | — | — | Optional N | None | O; authorized panes across own verified contexts; no --team authority pseudo-filter |
| skills show | — | — | — | — | Optional skill role (content, not identity) | Offline guidance |
| skills install | — | — | — | — | None | Local --agent option |
| skills status | — | — | — | — | None | Local version/ownership inspection |
| skills update | — | — | — | — | None | Human maintenance; update installed Azami skills; preserve user edits |
| hooks update | — | — | — | — | None | Human maintenance; retarget owned hooks to the invoking Azami |
| worker update | — | — | — | — | None | Human maintenance; replace executable and restart with saved settings |
| skills uninstall | — | — | — | — | None | Local --agent option |

Human preparation remains under existing server/worker/hooks/config objects,
reachable through `azami help setup`. Stage 1 adds skills/hooks/worker update
with the maintenance contract below; other setup syntax and authority remain
unchanged. No worker rename/join naming is added. --help, --version,
--json and the established --lang placement remain available. The operational
objects above plus the existing setup objects constitute the Stage 1 tree.

## Stage 1 maintenance update (separate implementation task)

The three update commands are Stage 1 requirements, but their implementation is
split from the agent syntax cutover. They appear under `azami help setup` only
when implemented; this design does not claim the current executable supports
them. They use local installation ownership, not Team/Member/Operator selectors.

- `azami skills update` refreshes installed Azami role skills from the invoking
  binary's bundled source, reusing the replacement and user-edit protection of
  repeated skills install. It preserves manually modified files and reports the
  existing conflict guidance. With no installed target, it directs the user to
  skills install instead of silently creating a new installation.
- `azami hooks update` retargets Azami-owned installed hook entries to the invoking
  executable's stable entry, retaining unrelated settings and the existing
  protection for user changes. It does not install hooks for a new agent target.
- `azami worker update` changes the owned autostart executable to the invoking
  Azami entry and restarts it with the saved configuration, working directory,
  Herdr socket, PATH and other saved environment. It must not reconstruct these
  settings from the caller's current shell or uninstall/reinstall the service.
  Preserve the existing ownership, graceful-stop and partial-failure recovery
  rules; report a failed replacement or restart without claiming success.
  Configuration, ledger and credentials remain intact. Status identifies the
  configured executable/version and the actual running state.

There is no server update. Worker restart remains recovery using the saved
executable; update deliberately selects the invoking executable. An absent owned
installation receives install guidance, not implicit registration. Updating an
unchanged integration remains safe; hand-edited or foreign registrations are not
silently replaced. Executable selection preserves stable symlink entries using
existing installation rules rather than pinning a Homebrew Cellar path.

This needs separate implementation because restart currently retains the saved
executable and install rejects a changed plan. Worker update therefore needs an
owned-definition transition with failure recovery, not an alias for either.
Tests use temporary settings and fake service managers, never live registration.
After Stage 1, investigate stable hook launchers, automatic skill replacement and
automatic Worker restart to reduce manual upgrade work; none is promised here.

## Hidden input aliases and object help (Stage 1)

Accept only these additional input spellings:

| Canonical input | Hidden alias |
| --- | --- |
| team / member / task / pane | teams / members / tasks / panes |
| list on each of those four objects | ls |

Aliases compose: `azami teams ls` has exactly the same parser, authority, defaults,
output and exit behavior as `azami team list`. Alias normalization occurs before
command intent construction, so alias spelling cannot change a replay fingerprint.
No delete alias (including rm), broad abbreviation matching, removed-command alias
or plural forms for other objects are introduced. This is an explicit finite list.

`azami help OBJECT` and `azami OBJECT --help` use the same localized clap-derived
object help and exit successfully without probing services or credentials. This
applies to all shipped object groups, including setup objects and skills; `help
setup` remains the dedicated human preparation topic. Accepted plurals work here
too: `azami help members` renders canonical member help. Global --lang/--json
placement and display behavior remain the same for both equivalent forms.
Unknown topics are ordinary usage errors. A bare object, singular or plural,
returns missing-subcommand usage/help with the normal usage-error status; it never
runs list, show, discovery or another default operation.

| Surface | Visibility rule |
| --- | --- |
| Root/leaf help, Usage, --help and help OBJECT | Singular objects and list only; no aliases annotation or alternate Usage |
| Shell completion suggestions (all supported shells) | Canonical objects and verbs only; never suggest plurals or ls |
| Completion after a user manually types an alias | Recognize the alias context and suggest canonical children/options; do not replace it with new alias suggestions |
| Generated command reference, man pages, examples and indexes | Canonical names only; no duplicate alias entries or alias appendix |
| Worker delivery, skills, errors/next_commands and retry commands | Canonical names only, regardless of the invocation spelling |
| Maintainer design and parser test fixtures | May name aliases to specify and verify their acceptance; not user command catalogs |

Do not assume hidden clap aliases disappear from every generator: verify generated
help, documentation and each supported completion script. Filter canonical command
metadata at the generation boundary where necessary while retaining alias parsing.
For removed commands, return normal parser usage errors; do not add a legacy-name
routing table, destination hint or migration-specific next command. Existing generic
parser behavior is not a promised redirect. This is separate from ordinary typed
failure guidance for supported commands. Upgrade notes can describe the cutover,
but must not advertise obsolete forms as accepted commands.

## Stage 2: explicitly deferred

| Deferred feature | Preserved decision, not Stage 1 help |
| --- | --- |
| Team names | create --name, positional new name, Formation-id seed and suffix allocation; name-or-ID T |
| team rename | Explicit target mandatory, --name and --command-id; current coordinator/owning Operator only |
| Machine names | worker join --name/short-hostname default, worker rename, name-or-ID N |
| Task titles | task create --title, authorized list/status display; Herdr window labels remain future integration |
| Messages | Independent message write and message read; questions, replies and cross-Team coordinator contact belong here |
| Cross-Team discovery/contact | Same-Operator boundary; coordinator lookup never sends; no implicit stdin write and no sending mode on member show |

Stage 2 message destinations follow the common selectors: `message write
coordinator` is shorthand for `message write --member coordinator`;
`message write --team ai-lab` selects the destination Team, and --member selects
the recipient under the eventual message policy. These are planned examples,
not Stage 1 executable commands. Detailed recipient defaults/authorization belong
to the Stage 2 message design; no new addressing flag is introduced.

A Stage 2 command is absent from Stage 1 help/completion/next_commands, not a
visible stub. Each Stage 2 feature needs reviewed artifacts before implementation.
`team create NAME` is specifically reserved for the new Team name; Stage 1 rejects
that positional input rather than treating it as the source Team. --team alone
selects the source; --operator create has no source and rejects --team.

## Context and compatibility

Run becomes Team in public/domain vocabulary; Formation remains the reusable
definition and package boundary. Existing run: IDs, historical recorded intent,
ledger payloads, snapshots, token claims, wire names/tags and user text remain
unchanged. New IDs retain run: in Stage 1. Explicit adapters separate public
team_id/source_team_id and Team error vocabulary from frozen wire/storage names.
Keep exit status, retry_safe, numeric values and old records. General writes
(Task create/write/close/cancel and Team create/close) retain their existing
content-based replay contract: the same command ID and recorded content return
the original result; changed content conflicts. CLI spelling does not change
that contract or require a storage/wire change. Only seating_intent, whose bytes
encode CLI selections, uses a new version and rejects legacy seating intent.

This design supersedes earlier iterations in this change. In particular there is
no member self, task report, task reports, root report/inbox, --as-member or
--as-team compatibility alias. Rename member current to member show, report to
task write, inbox to task list and task reports to task read.

## Shared verbs and atomic membership plans

The operational vocabulary has thirteen meanings: create makes a new object; list
lists entries; show inspects one selected object (own seats may be a scoped list);
add inserts into a containing object; delete removes from that container without
erasing history; move relocates the same identity; rename changes only its label;
close completes normally; cancel abandons without claiming completion; write
records content; read reads content; wait waits for the stated evidence; update
aligns an installed integration with the invoking Azami version. Not every
object implements every verb. Setup-only install/restart and Operator recovery
abandon-input remain local administrative operations, not alternative agent verbs.

Remove team seat and member coordinator as verbs. coordinator is a symbolic
Member target, so `member show coordinator` equals `member show --member coordinator`.
Likewise member show member-3 selects that Member, never the acting identity.
Resolve coordinator from an optional is_coordinator marker on each authorized
Member status row, derived from the recorded Formation coordinator Role. Never
infer it from Role spelling or row order. A peer missing that marker cannot
resolve this symbol and returns the existing unsupported-protocol failure;
explicit Member IDs still use its available authorized overview. This is an
additive read field, not a general-write intent or storage-contract change.
Task list replaces inbox but preserves incoming Task notice/cancellation visibility,
paging and unread-work guidance; do not reduce it to an open-Task-only view that
hides cancellation. Its own-work default means held/assigned work, not authored work.
Stage 2 messages are separate content and are not fabricated Tasks.

Batch membership syntax:

- `member add ROLE@LABEL ROLE@LABEL` or repeated `--add ROLE@LABEL` creates Member
  IDs and fills vacant Roles in one transaction, preserving former seat --add
  operation semantics while using the new intent version. Equal positional/flag entry lists
  are accepted, conflicting lists rejected; repeated entries are not silently deduped.
- `member delete MEMBER MEMBER` or repeated --member removes those current seats
  atomically. Targets are mandatory; never default deletion to self. Open Task
  holders cannot be removed, retired Member IDs cannot be reused, and all existing
  admission/fencing rules apply. History remains readable.
- `member move ROLE=MEMBER ROLE=MEMBER` or repeated --move moves the same Members
  and their sessions to different Roles as one plan. A swap is validated against
  the final plan, not rejected because its destination is initially occupied.
  No new Member ID, Task handover or conversation recovery is implied.

Stage 1 has no --plan FILE and no mixed add/delete/move invocation. Each verb
accepts any number of its own entries and commits them in one atomic operation.
A multi-Member move can swap Roles against the final plan; it does not remove and
recreate people. Mixed replacement is deferred until a concrete need establishes
its interface. Do not emulate an atomic mixed plan with a CLI loop or claim that
separate delete/add invocations are atomic.

All entries are validated against one Team/binding/revision before commit. Any
invalid entry leaves all seats unchanged. Preserve final Role/pane uniqueness,
retired Member-ID checks, admission fences and the prohibition on moving or deleting
Members with unfinished Tasks. Move spelling is destination-first ROLE=MEMBER,
aligned with ROLE=MEMBER@LABEL in initial seating; it preserves Member/session
identity, not Task handover. Example:
`azami member move reviewer=member-2 builder=member-3 --team TEAM`.
Transfer with Task handover is not exposed by the current CLI and is not added in
Stage 1. Domain support, if present, does not make a public Transfer command exist.

Only membership commands carrying seating_intent use a new versioned intent.
Their bytes encode the CLI selection, so legacy seating command IDs are replayable
only through the old CLI's original seating intent. Reject old seating intent
through new membership syntax without changing records. This restriction does not
apply to general writes: Task create/write/close/cancel and Team create/close
continue comparing recorded content (recipient, body, acceptance criteria and
other existing operation facts), regardless of old or new CLI spelling. Do not
add a general-write intent version, change storage/wire contracts, or namespace
command IDs as part of this syntax cutover.
New member-add intent must not retain a caller-supplied as_member selector field:
record the verified acting Member ID and authority kind as authenticated context
(with immutable Team ID), separately from ordered add entries. Operator mode has
no fabricated Member. Keep the historical as_member field frozen in old receipts.
Within the new version, alias/positional equivalence has one normalization, and
retries retain recorded actor/targets/allocated IDs. Same ID with changed intent
conflicts. Finish in-flight legacy seating recovery with the old CLI before upgrading.

## Selector and authority rules

The five common identity/authority options are --team, --member, --task,
--machine and --operator. Only meaningful options in the table are accepted.
--member targets a person, including self/coordinator, never selects who acts.
--machine narrows authorized list rows by immutable Node ID in Stage 1, never
selects a credential. Exact names and naming persistence wait for Stage 2.

The actor comes from verified local seats. Explicit --team may narrow those seats
where accepted. Missing context means own context, not the most recently used
Team or an Operator fallback. Writes require exactly one verified eligible seat;
zero/multiple seats stop with --team guidance. If multiple seats remain in one
Team, use the intended seated pane; do not revive an actor flag. Preserve verified
origin/pane/session and resolved IDs through execution and retries; binding changes
stop before writing. Display authority and selected identities, including failures.

Reads do not arbitrarily choose among own seats: member show returns all verified
own seats, with an empty list and guidance for zero seats. Other context reads
aggregate authorized per-seat results in stable Team/Member-ID order, with explicit
scope on every group, or report a scoped failure without claiming a complete result.
Team-scoped cursors must not be reused for a different seat; explicit --team is
required for continuing a paginated context. Missing target Task remains an error
when it cannot resolve uniquely, even on reads. Never broaden other-person access
because a caller has several seats. Operator mode is explicit, never falls back,
and requires target IDs for scoped operations because it has no own seat.

team list and pane list reject --team. Their server authorization evaluates the
verified caller contexts without selecting one as a write actor. Union only rows
authorized by those contexts, deduplicate by immutable ID and retain the owner
boundary. No eligible context fails with seat/setup guidance; it does not use an
Operator token. Directory cursors bind the verified context set and filters;
context change requires a fresh read, not silent privilege expansion.

For task write/read, “own Task” means currently assigned to the verified actor,
open and not canceled, not Tasks the coordinator created. A Result does not close
it. Omitted K resolves only if exactly one such authorized Task exists in one
unambiguous context. Zero/multiple candidates stop with --task guidance. task wait
and task close always require explicit Tasks, including for coordinators. No latest
Task heuristic. task create always requires an explicit recipient; explicit self
is allowed subject to normal creation permission, but omission is never self.

team close, task cancel and team abandon-input require explicit targets even with
one candidate. Stage 2 team rename will do the same. Explicit positional targets
count. Task cancel's Team may be derived under normal own-context rules, but its
Task is mandatory; never use --member or --task to choose an acting identity.

## Positional and administrative inputs

Each verb has at most one primary positional target, as listed above. Normalize
positional and flag inputs under the same verified context; accept identical
identities and reject conflicts before any write. Wait compares ordered Task lists,
not their concatenation. In Stage 2, create's positional NAME and --name must agree;
neither can stand for source --team.

--delivery on team abandon-input is an explicit administrative evidence reference,
not a sixth shared actor/Team/Member/Task/machine selector. Keep it local to that
Operator-only recovery verb, require it with the explicit Team, and verify that
its Delivery belongs to that Team. Do not infer “the latest” unresolved input or
move the evidence ID into an unrelated --task. This exception is documented in
help setup, not advertised as a global selector.

Content controls retain --summary, --acceptance, --touching, --kind, stdin bodies,
and existing --reason on cancellation/abandonment. Replay uses --command-id;
presentation uses --json/--lang. Formation/seating plans, paging and timeout controls
remain operation data. This syntax cutover does not replace reason options or
rewrite historical fingerprints. self and coordinator are reserved Member selector
words and cannot be newly assigned as Member IDs: team create --seat must reject
both (including the explicit-ID seating path). Generated Member IDs must avoid them.
Do not reject a Formation Role named coordinator; Role and Member are different.
Existing stored IDs remain readable; new symbol resolution never silently impersonates
such legacy IDs. Resolve or close affected active work through the old CLI before
cutover, and include the legacy-ID audit in upgrade readiness.

task close requires only the Task ID, not a separate report/result ID: the server's
existing eligibility rules determine the result being accepted. It does not add a
new result-selection contract. task write always requires --kind progress or result.
The primary-target multiplicity exceptions are exactly add/delete/move/wait: each
can take multiple ordered positional entries (or equivalent repeated flags). Other
primary positional targets are singular. Contradicting lists fail before action.

## Read visibility and directory

Use the sibling, unmerged show-run-member-status proposal as a design dependency
for the row projection and redaction for member show and
team show. It is not evidence of an available develop implementation. Same-Team coordinators/owning Operators see authorized Members;
ordinary Members see themselves. A request for another Member must not reveal its
existence to an unauthorized caller. member show coordinator reads own-Team coordinator
metadata only in Stage 1; member list follows existing same-Team visibility, not
cross-Team roster access. Neither command sends, consumes a message body or creates
work; nonempty redirected stdin is rejected with guidance that messaging is not
available in this stage.

team list contains active Teams of the same stored Operator owner across every
Node of the configured server. Operator sees owned Teams; current coordinators
see same-owner Teams; ordinary Members are denied. Foreign/unknown targets are
indistinguishable. Filter before pagination; unknown owner fails closed. No server
federation or local-repository restriction. --machine filters by the coordinator's
Node, not another Member. pane list applies N after its existing authorization.
Omitted N includes all authorized Nodes. Unseated Teams do not match N; disconnected
but seated coordinators do. Team lifecycle, not connectivity, defines active.

Rows contain team_id, nullable team_name, nullable Formation display name and
nullable coordinator_node_name. In Stage 1 do not manufacture unimplemented names:
use null where no authoritative stored name exists; retain ID for disambiguation.
No window/pane/session/address/credential data. Later naming enriches these fields
without widening visibility. Unsupported directory/overview servers report unsupported,
never an empty or own-Team fallback. New reads may use additive capability-gated
RPCs; do not alter existing operation wire contracts.

## Help and integration ownership

Root help begins with “Defaults to self. With multiple seats, use --team.”
Japanese: “省いたら自分。席が 2 つ以上なら --team（team list と pane list は例外）”。
English adds “Except team list and pane list.”For member show this is narrowing
guidance, not a claim that its default list fails. Each verb explains mandatory
exceptions such as explicit Task/recipient inputs. Show azami --version in root
help. Order operational objects task, team, member, pane, skills and derive actual
verbs/options from clap. Human setup/maintenance is reached through azami help setup,
not a competing Advanced command hierarchy. Retain ordinary --help discoverability.
team abandon-input is hidden from root summaries, normal Team help and completion;
help setup owns its recovery section, and explicit team abandon-input --help still
works. Its command reference is generated only in the setup/recovery documentation.

Task Results/progress use task write --kind result/progress. task wait defaults to
Results; --progress includes progress, and task read reads bodies. Missing-work
navigation is task list → member show → team show. Do not describe general
peer questions as task writes: independent message write/read is Stage 2. Worker
Task delivery may still instruct reporting bounded Task progress through task write.

Help and contact designs must consume this table. show-run-member-status and
contact-team-coordinators are sibling proposals not yet on develop; do not create
broken repository links or claim their APIs already ship. Track integration as
a prerequisite and verify capability availability in implementation. In particular contact-team-
coordinators at 67b65d0 must replace coordinator stdin/--send proposals with Stage 2
message write/read. Its naming rules remain owned here. The help design must remove
member self, task report/reports and any unshipped message/name/rename/title examples.
Synchronize parser, help, completion, skills, Worker delivery and recovery commands
in one Stage 1 candidate; leave immutable historical messages unchanged.

## Stage 2 retained design constraints

Team names: lowercase ASCII alphanumeric segments separated by single hyphens,
1–63 bytes. Explicit invalid/conflicting names fail; omitted name uses valid
Formation id and lowest free -2/-3 suffix with length-safe truncation. Invalid seed
requires --name. Names are server-wide unique among active Teams; end/rename frees
names. Immutable IDs and ongoing work never change. Names resolve once to IDs;
ongoing operations, replies and command retries pin IDs. Old unbound names never
redirect automatically; authorized unambiguous suggestions are permitted. Reused
names identify the new Team only on fresh resolution. Rename requires explicit
Team, current coordinator or owning Operator, --name and --command-id.

Machine names share grammar in a separate non-revoked-registration namespace.
worker join --name defaults to valid short hostname with suffix allocation;
disconnection does not release names. worker rename uses its own saved Worker
credential, or explicit owning Operator authority, and preserves Node identity.
Join token consumption/allocation and rename receipts are atomic. Old registrations
remain ID-addressable; no read-time backfill. Optional Task title is nonblank single
line, recommended 1–80 Unicode scalar values; old Tasks have null title. Titles are
content, not identity, and never inferred from report bodies.

Naming/title events and indexes need explicit storage compatibility policies,
versioned intent and reader gates. Stage 1 does not activate these migrations.
Old readers cannot be promised rollback after new Stage 2 events. Contact shares
immutable resolvers; it does not own another naming allocator. Message transport,
permissions and message write/read details belong to the Stage 2 proposal.

## Verification and rollout

Test every table row, explicit-required exceptions, zero/one/multiple seats and
Tasks, cross-owner denial, conflicting positional inputs and pinned-binding races.
Run parser checks over generated English/Japanese help and all guidance commands;
assert absent Stage 2 forms stay absent. Replay historical data and command receipts;
run disposable PostgreSQL only when available and report skips. Stage 1 rolls out
CLI/Worker/skills/scripts together; update JSON consumers and document obsolete
syntax. A rollback replaces that syntax generation together without renaming stored
IDs. Stage 2 has its own migration and rollback review. No implementation or live
service operation is part of this design update.

## Stage 1 completion gate

Ship the parser with every public surface updated together: help, docs, README,
both coordinator and Member skills, Worker-delivered Task text, error next commands,
and CONTEXT.md. Add an automated Azami check that fails when removed command syntax
remains in current docs or skills; cover both languages and executable snippets.
Use an explicit path allowlist only for frozen historical/experiment records and
labeled upgrade before/after examples, never a blanket exclusion of docs. Test the
checker with seeded obsolete forms and valid current forms so it cannot pass by
skipping the owning sources. Generated delivery/recovery commands must also pass
actual parser tests. OpenSpec/ADR migration explanations are not accepted syntax.

Upgrade documentation must state: finish in-progress legacy seating retries with
the old CLI, using the original command IDs and selections, before switching
versions. New membership syntax uses a new seating_intent version; there is no
legacy seating-intent translation. General writes may be retried through the new
CLI with the original command ID and unchanged recorded content, retaining the
existing same-result/conflict behavior. Preserve old stored data and receipts;
do not rewrite user bodies or regenerate an uncertain operation with a new ID. Handle reserved legacy Member IDs during that readiness
review. The organize-cli-by-noun mapping is a historical predecessor, not a second
current source of truth; this design's Stage 1 table alone governs implementation.
