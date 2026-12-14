# Workspace boundary audit

Independent static review of `16710fc`, the local `origin/develop` at
inspection. Scope includes all workspace manifests and sampled source paths for
ownership, exported types, repeated behavior, size and the Stage 1 CLI cutover.
Severity describes user impact first. Confidence in a source path is distinct
from confidence in a runtime symptom. Effort is a rough estimate for one
developer including focused regression coverage. No build, runtime reproduction,
database access, benchmark or full workspace check was performed.

## Boundary baseline

- **Dependency direction.** Offline Cargo metadata with no resolution/build
  reported 20 workspace packages and 36 distinct direct workspace crate pairs,
  counting declarations across dependency kinds. Compared with the allowed
  directions in `xtask/src/main.rs:435–558` and the reachability rules at
  `:567–600`, no disallowed workspace edge or path was found. In particular,
  no CLI/Worker/MCP/Web path reaches application/storage, no Server path
  reaches i18n, and Herdr's sole workspace edge is plugin. The policy and
  assembly exception are documented in
  `docs/adr/0002-layout-and-boundaries.md:112–131`. This is a declared graph
  audit, with no claim about feature-dependent execution.
- **Domain purity.** `domain/formation/Cargo.toml:9–15` declares serde,
  serde_spanned, thiserror and TOML plus test-only proptest. A source search
  found no sqlx, generated protocol, or storage import in the domain.
  Connection generations, session binding, correlation and receipts appear
  as values checked by transitions (`domain/formation/src/run.rs:67–144,
  1048–1076,1143–1204`). Runtime observation and provider I/O remain in the
  Worker (`apps/worker/src/delivery.rs:819–875,1258–1283`). Pool construction
  references are in storage. The presence of a generation or a native
  route name alone is not evidence of transport I/O in the domain.
- **Names and sizes.** The tracked Rust filenames and module directories
  inspected comply with the snake_case character rule. The `xtask` Cargo
  name is an established tooling exception (`xtask/Cargo.toml:1–2`,
  `xtask/src/main.rs:553–558`). Fixed tool filenames and existing helper
  conventions are allowed by `docs/conventions/naming.md:11–29`. Source
  counts below are physical lines from the tracked checkout. The 58,843-line
  generated protocol file is excluded from authoring-size recommendations.

## Findings in priority order

### B1. A Task continuation can apply one cursor to several seats

**Fact.** Stage 1 requires an explicit Team for pagination and forbids reusing
a scoped cursor for a different seat
(`openspec/changes/rename-run-to-team/design.md:224–238`).
`InboxArgs` accepts a numeric continuation independently of its Team
(`apps/cli/src/formation.rs:1444–1464`). The binary routes Task list to a
scoped read, filters only when a Team is present, then clones the original
arguments for each verified seat and substitutes only the actor
(`apps/azami/src/main.rs:303–306,789–825`). The application filters events
with sequence greater than the supplied value before making the page
(`packages/application/src/run_reads.rs:283–303`). Terminal output renders a
continuation flag without the Team (`apps/cli/src/formation.rs:1550–1558`,
`locales/en.ftl:74`). The existing parser example covers a continuation with
an explicit Team (`apps/cli/src/lib.rs:1001–1007`).

**Impact and confidence.** Medium user-facing correctness risk. For a caller
seated in several Teams, a cursor copied from one group can skip earlier
events in the other groups while the read still looks successful. Reads remain
authorized per seat. This is a high-confidence source mismatch and a
statically inferred symptom. Effort small to medium, approximately half to one
day including a multi-seat fixture and terminal/JSON continuation coverage.
Overlaps B2 on current CLI guidance and B6 on dispatch ownership.

### B2. Recovery output still calls Task list “inbox”

**Fact.** The fallback on the Team display and live catalog strings for
payload size, deferred recovery and an unsupported Worker point users to
“inbox” (`apps/cli/src/formation.rs:794–797`;
`locales/en.ftl:140–141,473–485`; `locales/ja.ftl:140–141,485`).
The unsupported-capability output renders that key directly
(`apps/cli/src/formation.rs:395–411,460–466`). Current CLI guidance mixes
this wording with the new command in the same section
(`docs/conventions/cli.md:207–233`). Team status JSON also explicitly publishes
the old-noun key `recovery_details_in_inbox`
(`apps/cli/src/formation.rs:645–654,689–699`), separate from the wire field
(`apps/server/src/formation_reads.rs:143–155`). The cutover guard targets
obsolete command forms and specific tokens, with no general ban on the word
inbox (`xtask/src/command_surface.rs:27–42,146–179,230–244`).

**Impact and confidence.** Low to medium discoverability cost on precisely the
recovery path where an agent needs an actionable next command. High confidence
about the literal output paths. Renaming the JSON key without checking existing
readers could create a new compatibility break. Effort small for guidance and
docs. JSON treatment is a separate contract decision. Overlaps B1 in terminal
continuation and B5 in distinguishing CLI from wire naming.

### B3. Task list repeatedly computes the full cancellation summary

**Fact.** The Task-list page filters ledger rows through `inbox_entry` before
taking the first page. For each matching Delivery event kind, including
ordinary Delivery reservation/Receipt rows, the function builds and sorts all
cancellation summaries before checking whether the given ID is present.
The page builds that full list again for per-entry attachments
(`packages/application/src/run_reads.rs:296–322,557–575`). The summary method
clones identifiers, inspects receipt stages and sorts
(`domain/formation/src/run/cancellation.rs:23–66`). The shared read already
loads and replays the Team history (`packages/application/src/run_reads.rs:398–417`).

**Impact and confidence.** Medium maintenance and potential latency risk in a
long-lived Team. For E inspected matching rows and C notices, repeated list
construction and sorting can add roughly E times the summary work, before
page-level attachment. High confidence about repeated work. Visible delay,
frequency and scale were not measured. Effort small to medium for eliminating
the repeated projection and verifying order, visibility and receipt fidelity.
Overlaps B1 on the Task list regression fixture and B7 on notice identity.
This observation does not establish a case for replacing replay generally.

### B4. Application results and Server reexports expose storage contracts

**Fact.** The application issues typed domain operations but public methods
return storage-owned `LedgerCommandResult` and `LedgerError`, including some
callback signatures (`packages/application/src/run_commands.rs:394–404,
537–545,573–582`). Seat discovery exports a vector of storage-owned seat
records and takes a storage-typed confirmation callback
(`packages/application/src/lib.rs:304–319`). The ledger command result
contains raw event sequences and the whole domain projection
(`packages/storage/src/ledger.rs:237–242`). Server create consumes that
projection to find the Delivery and decide whether to dispatch
(`apps/server/src/run_commands.rs:499–525`). Server facade also reexports
storage errors and the domain crate (`apps/server/src/lib.rs:3–5`).

**Impact and confidence.** Medium coupling. Changing persistence result or error
classification can require changes in Server handlers even when the HTTP
contract is supposed to stay stable. This is a public Rust type leak across
internal crates, not a disallowed Cargo edge or a demonstrated wire break.
High confidence. Medium to large effort, roughly two to four days for a small
set of actual consumers plus compatibility checks. Overlaps B6 around ledger
transactions. Transaction-local confirmation, authorization and idempotency
are functional boundaries to retain in any later change.

### B5. Generated wire names and types cross the client facade

**Fact.** Client publicly reexports generated request/response types for Tasks,
Teams and Worker operations (`packages/client/src/lib.rs:17–53`).
CLI handlers then construct request values and map responses to presentation
names in place (`apps/cli/src/formation.rs:885–905,1301–1327,1466–1496`).
The Team write and status serializers already alias their identifier to the
current public name (`apps/cli/src/formation.rs:163–175,645–654`).
Stage 1 deliberately preserves existing opaque IDs and frozen transport and
storage vocabulary (`CONTEXT.md:11–16,38–45`).

**Impact and confidence.** Medium coupling, low immediate user impact where the
adapter maps correctly. Generated container types, enum numbers and protocol
field names can constrain multiple surfaces if wire evolution arrives first.
High confidence about exposure, no current compatibility failure established.
Medium to large effort if widened beyond a single consumer. Overlaps B2 on
the display boundary and B4 on contract ownership. Do not classify legacy
wire IDs, RPC names or stored event kinds as missed public renames.

### B6. Ledger, Worker delivery and the assembly binary concentrate unrelated changes

**Fact.** Physical lines include 5,159 in `packages/storage/src/ledger.rs`,
4,186 in `apps/worker/src/delivery.rs`, 3,533 in
`apps/cli/src/formation.rs`, and 2,807 in `apps/azami/src/main.rs`, including
inline tests. Ledger's `append_in_transaction` spans lines 2339–2681 and
combines retry lookup, credential fencing, projection, derived events and
persistence. Worker delivery combines native adapter selection/admission
(`apps/worker/src/delivery.rs:819–1046`) and hook transport/persistence
(`:3059–3814`). The assembly entry precedes general dispatch with early
Task-list routing at `apps/azami/src/main.rs:303–306`, yet has a second
Task-list arm at `:751–754`. No caller of that arm through this entry was
found in the inspected path.

**Impact and confidence.** Medium maintenance risk and no defect established
by size alone. High confidence about ownership and size, medium confidence
about refactoring cost and benefits. Effort small for confirming redundant
dispatch ownership, large for any aggregate file split. Overlaps B1 (dispatch)
and B4 (transaction results). An extraction would need focused evidence for
write rollback, reader gating, retries, lease/receipt behavior and seated
scoping. Generated protocol output is not a comparison target.

### B7. Message identity and shell rendering have duplicate rules

**Fact.** The domain formats the cancellation Message ID for the read summary
and the Server constructs it again when emitting the notice
(`domain/formation/src/run/cancellation.rs:56–66`,
`apps/server/src/workers/registry/cancellation.rs:72–85`). They agree
today. CLI's shell quoting and Worker's normal-ID quoting have the same
single-quote rule (`apps/cli/src/lib.rs:58–61`,
`apps/worker/src/delivery.rs:1115–1128`). The Worker additionally uses ANSI-C
quoting for control bytes to keep a Delivery header on one physical line.
CLI and Worker generate some equivalent Task guidance independently
(`apps/cli/src/formation.rs:1040–1055,1461–1464`,
`apps/worker/src/delivery.rs:1079–1090`).

**Impact and confidence.** Low now, with a risk of mismatched notice identity
or unusable copyable guidance after future changes. High confidence about
duplication, no divergence demonstrated. Small effort to pin a contract
at the next touch, potentially medium if sharing code across crates. Overlaps
B2 on guidance and B3 on notice projection. Shell behavior differs for some
inputs, so straight deduplication or a new CLI-to-Worker dependency would be
unjustified.

## Proposed disposition

- **Do.** Prioritize B1 with a two-Team continuation regression. Fix B2's
  human-facing recovery wording as a focused change and review JSON readers
  before any key change. For B3, preserve page order and evidence in a focused
  fixture, then investigate cost under the existing experiment procedure if
  a performance claim is needed.
- **Defer.** B4/B5 until another consumer or a storage/protocol change makes
  a concrete contract worth separating. B6 until touching one owning path
  with a demonstrable regression burden. B7 until a notice identity,
  quoting, or command-guide change gives a focused trigger. Keep independent
  checks for cases whose behavior differs.
- **Decline.** A new cross-surface dependency or wholesale renaming of frozen
  IDs, event payloads and protocol names. The declared graph is compliant,
  and blanket changes would add dependency or compatibility cost without
  resolving the observed CLI scope and recovery problems. File length and
  established tool names alone do not justify a repository-wide rewrite.

The ordering is input for the coordinator and maintainer. This audit changed
no implementation or design.
