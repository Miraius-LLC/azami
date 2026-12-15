# Design

## Context

The inspected checkout is on worktree-rename-assignment-to-task. This is
source inspection, not a mixed-version runtime test. The storage adapter
already separates frozen JSON from domain types: ledger/v1.rs:1-4 explicitly
owns field names and order, :15-30 encodes/decodes through Payload, and
TryFrom/into_transition map the domain. ledger.rs:1721 writes assignment_id
and :2817/:2947 reads and validates that column. Event classifications such
as assignment_closed remain literal strings (ledger.rs:1469).
All these paths are under packages/storage/src.

Protocol RPC names occur in packages/protocol/proto/azami/v1/formation.proto:
111,117-118,136. Its assignment_id fields occur throughout messages,
including :871. Generated types expose full names and TYPE_URLs
(packages/protocol/src/generated/azami.v1.rs:7978-7985).
Formation's raw TOML parser rejects unknown fields and accepts
assignment_defaults (domain/formation/src/definition.rs:73-82).
Worker guidance constructs report --assignment and inbox commands
(apps/worker/src/delivery.rs:1007-1027). CLI JSON emits assignment_id and
member_id explicitly (apps/cli/src/formation.rs:1007-1010).

## Goals / Non-Goals

**Goals:** Task as the domain/user concept, task as the command object,
and unchanged v0.0.2 stored encodings and protocol names, with the explicit
Run-start interoperability exception below. Behavior-preserving preparation
can land first; the public cutover
ships coherently before dependent v0.0.3 features.

**Non-Goals:** Task lifecycle changes, database migrations, a protocol v2,
new wait behavior, rewriting user content or historical records, changing
Formation package names, or agent-runtime task integration.

## Decisions

### Impact and boundary table

| Surface | Change or preserve | Reason and implementation boundary |
| --- | --- | --- |
| Domain and application Rust names | Rename Assignment/AssignmentId/AssignmentDefaults and related methods to Task/TaskId/TaskDefaults | Establish one domain vocabulary; update callers and tests together, including public Rust source consumers in the release notes. |
| CLI object and verbs | task create/close/cancel/reports; no assign alias | User decision; old scripts must change; task wait is reserved for its separate implementation, not a new feature here. |
| Human output, help, current docs and glossary | Task; Azami Task in agent-facing guidance | Explain ownership rather than confuse native Codex/Claude Code tasks with Azami's domain. |
| CLI selectors | Replace every existing --assignment selector with --task, no alias | Update report and any other actual selector consumers, help, hooks/templates and examples; do not invent an inbox selector where none exists. |
| CLI JSON keys and structured enum strings | task_id/task_ids and task-shaped cancellation/count/kind fields; no duplicate old keys | A deliberate public format break; serialize explicitly from unchanged wire/storage DTOs. Preserve unrelated values and nullable bodies. |
| CLI error code strings | Map known assignment vocabulary to task vocabulary, including task_* and member_has_open_tasks | Preserve numeric exit/retry classification; map only registered codes at the CLI boundary, never rewrite opaque server messages or stored strings. |
| Wire error codes | Preserve assignment_* and all existing codes | Old peers still classify errors; the CLI alone exposes renamed codes and localized Task prose. |
| Formation TOML | version = 1 with [task_defaults]; reject assignment_defaults with actionable source-location guidance | Defaults-free files stay unchanged; no alias or TOML translation layer; stored snapshots decode independently through frozen DTOs. |
| Stored Event kinds, payload keys/variant tags and ordering | Preserve all encodings, including run-start definition snapshots | Frozen storage DTOs map Task to the old Payload; new writes remain in the same format as old reads. No bulk replacement in frozen codecs. |
| SQL columns/tables/migrations and compatibility generation | Preserve | No data transformation is required; packages/storage/src/compatibility.rs:9-16 ties generation to readability, not Rust vocabulary. |
| IDs and retry/delivery identities | New server-created Task IDs use task:; existing IDs and committed retry results retain exact bytes | Never relabel an existing ID or change retry/delivery correlation; old assignment: values remain visible because they identify real stored work. |
| Protocol v1 service/RPC/message/field/enum/type URL names and numbers | Preserve all; use Task in internal adapters | Avoid route, ProtoJSON, Any/detail and generated API breaks while preserving old peers. Generated output must remain reproducible. |
| Agent-authored bodies, report bodies, old saved prompts and correlation markers | Preserve | They are content/evidence, not templates to rewrite; new Azami-owned header identifies the Task. |
| Existing OpenSpec change IDs, historical experiments/releases | Preserve paths and historical claims | Avoid breaking references or rewriting old evidence; reconcile active normative terminology and examples in the implementation candidate. |
| Other v0.0.3 features and domain/formation package | Preserve ownership and behavior | Integrate C+D with organize-cli-by-noun in one candidate; this change owns task create/close/cancel/reports and the layout change owns other command rearrangements. Rebase discover-member-identity and wait-for-task-reports afterward; do not absorb their implementations. |

### Stage B preparation (base `e6d8092`)

The integration base is `e6d8092`; the previously pending implementations have
landed. Member inventory/discovery, Worker connection reporting, and their
server/client/storage tests are included in dependent-use searches. Their
protocol DTOs, capability strings and public output remain unchanged. The following are compilation units within
one mechanical B candidate, not independently scheduled parallel renames.

| Boundary | B action and inventory | Names that must remain |
| --- | --- | --- |
| `domain/formation` | Rename `Assignment`, `AssignmentId`, `AssignmentDefaults`, `AssignmentState` to their `Task` equivalents. Rename `Issue/Handover/Acknowledge/Cancel/CloseAssignment`, `Invalid/Duplicate/UnknownAssignment`, `AssignmentClosed`, `RunHasOpenAssignments`, and seating `OpenAssignments`. Rename internal `assignment(s)`, `assignment_generation`, `issue_assignment`, `handover_assignment`, `open_assignment(_mut)`, `open_assignments_for`, and their callers. | Existing error messages/codes and ID bytes; the crate/package name stays unchanged. |
| `packages/application` | Rename `AssignmentCancellation`, `AssignmentReportEntry/Page`, `InboxKind::AssignmentIssued/HandedOver/Canceled`; internal assignment/status/cancellation fields; `RunIntent::Assign/CloseAssignment/CancelAssignment`; `assign*`, `close_assignment`, `cancel_assignment`, `read_assignment_reports`. Use `create_task*` for `assign*`. | Explicit old transport/output mappings until D. Do not rename a same-spelled protocol type by accident. |
| Ordinary adapter helpers | Rename storage `append_assignment_delivery/fenced_delivery/cancellation`, `assignment_delivery`; server `AssignmentOfferReservation`, reservation/dispatch and command helpers; domain references in server/Worker/client/tests. | Wire-facing methods may retain the protocol spelling at the explicit adapter. `TaskClosure` (formerly `AssignmentClosure`) and other compatibility classifications retain their old public codes. |
| Permanent storage/wire boundary | Change only the domain side of conversions in `ledger/v1.rs`, report/seating codecs and transport adapters. | `Payload`/`Work`/`Definition` DTO names and fields, Event registry names, `EventRow` SQL mappings, SQL/migrations, proto/generated bindings, RPC specs, wire errors, snapshots and release fixtures. No fixture regeneration. |
| Public surfaces deferred to D | Keep CLI command/argument structs and derive names, client JSON DTOs, locale keys/text, headers, help, current docs/glossary and Formation `RawFormation.assignment_defaults`. If a domain field becomes `task_defaults`, pin its serialized spelling with `serde(rename = "assignment_defaults")` and map the raw parser/storage DTO explicitly. | `assign`, `--assignment`, JSON `assignment_id(s)` and nested count/kind/cancellation names, errors including `member_has_open_assignments`, `[assignment_defaults]`, and new-ID `assignment:` policy until the C+D candidate. Opaque old IDs/bodies/markers remain even after D. |

Use symbol-aware whole-identifier edits with an explicit mapping, never a
repository-wide substring replacement. Inventory `Assignment`, `assignment`
and `assign` occurrences in tracked Rust sources; classify each residual as a
frozen adapter, deferred public name, or remaining internal use. Exclude string
and comment tokens, generated files, fixtures, migrations and public text from
automatic edits. Update internal comments/test names separately after reviewing
the code diff. Do not add compatibility aliases to the domain just to compile.

1. Rename the four domain types and all their dependent Rust references in one
   unit; check `-p azami` to compile the application graph.
2. Rename domain transitions/errors/fields/methods together with exhaustive
   matches and storage conversions. Keep error strings and DTO spellings fixed;
   run domain tests and Stage A SQLite fixtures before continuing.
3. Rename application read/command/authorization symbols and dependent server,
   Worker and client helpers together. Keep old output on the DTO side of every
   mapping; compile the application graph again. Field shorthand must become
   explicit where names differ (`assignment_id: task_id`, for example).
4. Review residuals, run Stage A wire tests and generated-binding verification,
   then the existing CLI/delivery/retry tests and B.2's full check once. Run
   PostgreSQL only with a disposable service and report it separately. Recheck
   after integration; these preparation results do not close B.1/B.2.

Rehearsal: an ignored disposable archive of `9fe27ea`, with its own Cargo target,
received token-only replacements for the four types (21 files). A second probe
renamed the domain defaults field while preserving raw TOML and storage DTO
names with explicit conversions and a serde rename. Both `cargo check --locked
-p azami` passes succeeded. Domain tests passed 24 cases; Stage A SQLite passed
2 and protocol fixtures passed 2. Release fixtures and protocol source/generated
files were unchanged. The remaining transition/application/helper waves were
not applied or compiled in this rehearsal. No full workspace check, PostgreSQL,
generated-binding regeneration or live mixed-peer workflow ran. This is a
correctness rehearsal, not a performance measurement.

Compilation cannot protect serde/clap/SQLx-derived names, locale interpolation
keys, emitted command suggestions, JSON nesting, or literal ID/retry prefixes.
Inspect those boundaries explicitly and compare old/new help, JSON/errors,
Formation parsing, native delivery text and recovered IDs. Stage A fixes
representative encodings, not every public output or every mixed-peer behavior;
its success alone is insufficient to merge B.

Stage B implementation on `e6d8092` completed all four units. Remaining
Assignment-shaped Rust identifiers are the frozen storage DTO/EventRow fields,
protocol types and methods, deferred CLI/output types, and compatibility-test
names describing the unchanged public workflow. Domain retains only the raw
`assignment_defaults` parser boundary; application source has no Assignment
identifiers. No internal compatibility aliases were added. Client methods now
use `create_task`, `close_task`, `cancel_task` and `list_task_reports`, delegating
to the unchanged generated RPC methods. The CLI only updates these calls and
its error type (now `TaskCompletionError`); its arguments, dispatch shape and output remain unchanged.
See tasks.md for the executed verification and the unexecuted PostgreSQL check.

### Preserve protocol v1 wholesale

Recommendation: do not rename the proto schema in this cut. Map the old
transport DTOs to Task types at the client/server/Worker boundaries.
Keeping field numbers and wire types while changing a field's source name
can preserve binary protobuf decoding, but not its default ProtoJSON name
or generated source API. Keeping explicit json_name could protect that JSON
key, but message renaming still changes type URLs used in typed details or
Any. RPC renaming changes the Connect HTTP route; field numbers cannot
repair it. Enum identifier changes can also change JSON enum values.
This partial-renaming complexity has no user benefit over the boundary map.
Do not advertise a new protocol capability or version for vocabulary alone.

Protocol names, routes, numbers and error strings remain frozen. This is
not a blanket bidirectional behavior guarantee: Run start sends Formation
TOML verbatim (apps/cli/src/formation.rs:1655-1657), and the server parses
it before looking up a recorded Run (apps/server/src/run_commands.rs:181,
:210). Mixed old/new Run start is outside the supported cutover. Do not
add a parser/transport translation layer or retry an old start with an
edited file. Coordinate server, Worker and CLI versions instead.

For existing Task create/report/read/close/cancel and delivery/receipt
routes, preserve old/new wire interpretation and test both directions.
An old server still returns assignment: IDs to a new client. Display them
unchanged. Worker-generated command text also needs a coordinated switch:
old --assignment and new --task are deliberately not interchangeable.
Do not infer mixed agent operation or Run start support from a successful
handshake. Generated bindings should remain unchanged and reproducible.

### Keep Formation version 1 and explain the rejected key

Keep version = 1. Accept task_defaults and reject assignment_defaults;
files without defaults require no edit. Old binaries reject the new table
through deny_unknown_fields; common definitions without defaults keep the
same meaning. Do not add aliases, a second parser or automatic conversion.

The rejection must identify the old key's line/column and say to replace
assignment_defaults with task_defaults while keeping version = 1. Validate
local Formation text in the CLI before sending Run start, so the useful
FormationParseError reaches human and JSON diagnostics rather than being
lost in the server's invalid_arguments mapping (run_commands.rs:181-182).
The server retains authoritative validation; direct RPC diagnostics need
not grow a new protocol detail. Use existing typed CLI failure boundaries
and localized explanation, without echoing the entire file or credentials.
Test the executable path, not just the parser error string.

Stored definitions use the frozen assignment_defaults DTO
(packages/storage/src/ledger/v1.rs:364, :417-445) and do not pass through
TOML parsing. Both old replay and new writes retain this encoding.
Run start hashes the raw TOML bytes (run_commands.rs:213); renaming a table
changes that digest even though version remains 1. Resolve unknown starts
with the original toolchain and original file before crossing versions.
The rename does not promise replay of edited Run-start input as identical
intent. Never suggest a new command ID to work around the conflict.

### Translate the CLI and generate IDs at their owners

Use explicit output mappings for assignment_id to task_id, assignment_ids
to task_ids, and all registered nested assignment-shaped JSON names and
enum strings. Map registered CLI failure codes such as
assignment_already_closed to task_already_closed and
member_has_open_assignments to member_has_open_tasks; unrelated codes,
exit values, retry safety and wire classification remain unchanged.
Inventory and test every public mapping, including errors from local
validation as well as remote rejections. Do not string-replace user bodies,
opaque details or identifiers.

The current creation path derives assignment: from command_id
(apps/server/src/run_commands.rs:398). Change only new committed creations
to task:. Look up/recover the original committed creation before deriving
a replacement identifier: retries spanning the upgrade must return the
original ID and compare the original intent, not conflict on a new prefix
or create a duplicate. Continue accepting old IDs in --task and all reads
and writes, without requiring a task: prefix. Preserve delivery IDs and
command IDs independently of the renamed task ID factory. Recovery must
authorize the caller and compare the original intent before returning
the recorded ID, including in the response, and retain transaction-level
uniqueness under concurrent retries. Do not use an existence check alone.

The reverse direction is different: an unmodified v0.0.2 server derives
assignment: even for a command that a newer server committed as task:.
Old-reader Ledger compatibility does not guarantee creation retry after
rollback. Resolve unknown Task creations with the newer toolchain before
rolling back, and use reads for already committed work afterward.

### Preserve the Ledger contract in both directions

Rename domain types, not frozen serialization names. Keep storage DTO names
where useful to make the boundary obvious; adjust only domain conversion
arms. Check all Event versions and special encoders (including report body
separation and seating intent), not just the v1 codec. Keep Event registry
names/versions, checksums, command-intent digests, actor identity, report
references and projection replay stable. A renaming-induced digest change
would break idempotent retries even if JSON still deserializes.

Replay an actual pre-rename v0.0.2 fixture on both backends; compare current
state, IDs, reports, handovers, cancellations, delivery receipts and replay
of committed command IDs. Compare new writes against frozen wire/payload
fixtures and read them with the old supported reader where practical.
No migration or generation increase is justified solely by this rename.

### Make agent guidance identify Azami's work

Use `Azami Task` in English and `Azami の Task` in Japanese at the native
header/notice boundary, followed by Run ID, Member ID and the unchanged
Task ID. For example: `Azami Task assignment:example | Run run:example |
Member member-1`. The accompanying report command uses --task with the exact returned ID.
Do not call an agent runtime's own tool, thread or task an Azami Task.
Do not change the verbatim user-authored task body, delivery marker/token,
report payload, or language-selection rules.

## Risks / Trade-offs

- Visible interface changes break scripts and saved instructions: follow
  the single cutover procedure below; do not hide the break with aliases.
- Old IDs and old user-authored or historical prose remain visible by
  design: preserve identity and evidence rather than rewrite content.
- Broad replacement can corrupt persisted/wire contracts: review boundary
  maps and frozen fixtures separately from domain and presentation changes.

## Migration Plan

### Single cutover procedure for operators and agent automation

Use the following as the source for release guidance. Replace example IDs
with IDs retained from the original command result or failure diagnostic;
keep the original command ID, file and arguments for recovery. Authentication
uses the existing Operator token or verified Member context; do not paste
tokens into command arguments.

0. Before stopping anything, prepare artifacts from the same approved full
   commit for both the client machine (Worker and CLI) and the server machine,
   targeting each machine's OS and architecture. Record executable/image
   digests and retain the previous binaries/images and launcher configuration.
   A build on the client machine does not replace the remote server. For an
   unpublished server build, follow [build and run from source](../../../docs/operations/server.md#build-and-run-from-source)
   to build, transfer, verify and load a local image on the server machine;
   no release or registry publication is required. Stage and verify all
   artifacts before the outage. Do not copy an incompatible host executable
   to the server or rely on the package version alone to identify a build.

1. On the client machine, pause new work before upgrading. On v0.0.2, inspect affected work:

   ```sh
   azami status --run 'run:example'
   azami assign reports 'assignment:example' --run 'run:example' --as-member 'coordinator'
   ```

   Before rollback, use the corresponding new commands while the new
   toolchain is still installed:

   ```sh
   azami run status --run 'run:example'
   azami task reports 'task:example' --run 'run:example' --as-member 'coordinator'
   ```

   Empty reports do not prove creation failed. Read Run state and retain
   the original creation outcome. If necessary, reconcile with the original
   command ID and unchanged input under that same toolchain, following its
   failure guidance. Do not cross the upgrade/rollback boundary while an
   outcome is unresolved; do not mint another command ID or recreate work.
   If the Run ID or original identity cannot be recovered, stop this
   procedure for investigation. Review/close or cancel unwanted work when
   appropriate; closing every Task is not a storage-upgrade prerequisite.

2. On each client machine, stop agents from issuing commands and stop
   Workers. On the server machine, stop the server and take a consistent
   Ledger backup with the deployment's database tools. For SQLite, use its
   consistent backup procedure or a stopped database with required journal
   state; do not copy a live database file arbitrarily. For PostgreSQL, use
   its consistent backup/restore procedure. Verify the backup is restorable
   and retain it on protected storage. The isolated trial database is not
   the deployed Ledger backup.
   Follow [server replacement and backup](../../../docs/operations/server.md#replace-the-server)
   or [container replacement](../../../docs/operations/server.md#replace-a-container-or-switch-to-a-published-image)
   for the deployment's database/image procedure. Preserve old binaries,
   configuration and Formation files. Never edit stored Events or IDs.

3. Install the staged server artifact on the server machine and the matching
   Worker and CLI artifacts on each client machine as one coordinated update.
   Preserve the deployment's origin, credentials and configuration. Update
   service launchers, container defaults and probes with the new command
   paths from organize-cli-by-noun; the old launch commands are removed.
   Update scripts, JSON readers and registered error-code consumers.
   Use this Formation file change only if the defaults table exists:

   ```toml
   # Before: v0.0.2
   version = 1
   # Keep the existing id, coordinator and roles unchanged.
   [assignment_defaults]
   touching = ["src/"]
   acceptance = ["Checks pass"]
   ```

   ```toml
   # After: Task terminology
   version = 1
   # Keep the existing id, coordinator and roles unchanged.
   [task_defaults]
   touching = ["src/"]
   acceptance = ["Checks pass"]
   ```

   These are edited portions, not standalone Formation files. Definitions
   omitting defaults stay unchanged. Replace `azami assign` actions with
   `azami task` actions and `report --assignment` with `report --task`.
   Preserve the exact Task ID and any explicit command ID, body and reason.
   Follow organize-cli-by-noun for the other new command paths.

4. On the server machine, start the upgraded server first and wait for
   `Server listening`. Run its readiness probe on that same machine:

   ```sh
   azami server start --config server.toml
   # In another terminal:
   azami server check-ready --config server.toml
   ```

   After readiness succeeds, on each client machine start upgraded Workers
   with their existing
   configuration (`azami worker start --config worker.toml` where a file is
   used). Check their connections and observations using the
   [readiness procedure](../../../docs/operations/server.md#check-readiness).
   Only then resume agents with upgraded CLI installations. For containers,
   use the linked deployment procedure rather than starting another server.

5. Explicitly correct already delivered prompts before agents resume.
   For example, change `azami report --assignment 'assignment:example'`
   to `azami report --task 'assignment:example'`, retaining all original
   Run/Member/kind options and report input. Restarting a Worker does not
   rewrite displayed prompts. Keep open Tasks seated with the same IDs;
   do not resend a Delivery or create replacement work to change its text.

6. To roll back, first repeat step 1 using the new commands and resolve all
   unknown creations. Pause agents, stop Workers, then stop the server.
   On the server machine, check the rollback target's Ledger/schema/Event
   compatibility before starting it. If restoration is required, preserve a
   separate copy of candidate data, restore the verified pre-upgrade backup
   with the database's restore procedure, and restore the old server artifact
   and configuration. Restoring the backup discards all records written
   after that backup; do not automatically replay or merge them. The rename
   alone requires no restore if the old reader supports the current Ledger.
   On client machines, restore matching old Worker/CLI binaries, launchers,
   scripts, original Formation files and old prompt instructions.
   Start the old server on the server machine, verify readiness using
   its version's guide, start old Workers on client machines, then resume
   old CLI sessions.
   Existing task: IDs remain stored identities, not a request to recreate
   work. The rename alone needs no Ledger conversion, but old create
   retries cannot be assumed to recover new-prefix results. Follow the
   deployment/storage compatibility policy for any other release changes.

Publish one procedure and link it from release/current docs. Version-label
all old/new examples. The examples describe the coordinated final cutover,
not commands available during behavior-preserving preparation.

### Keep develop usable through A–D

A freezes compatibility fixtures and read/write boundaries. B renames
internal domain/application identifiers while retaining the old public
behavior and instructions. A and B can land independently after their
checks; do not publish final-cutover docs/glossary as current behavior early.
Prepare C (ID factory/retry recovery) and D (public CLI, Formation parser,
Worker guidance and docs) together on the cutover branch. Merge C and D
together with organize-cli-by-noun as one complete integration candidate
into develop and release them in the same version. This change owns task
create/close/cancel/reports; organize-cli-by-noun owns the other command
rearrangements. Neither public cutover lands first. Identity and waiting
features rebase after this shared base.
Every develop revision must build and support its currently documented
end-to-end workflow, since it is used for daily builds. Do not land a
half-switched CLI, Worker, parser or ID policy on develop.
