# Workspace boundary audit A

## Scope and observations

Inspected commit `16710fc`, the same commit as remote `develop` at the
start of the audit. The baseline is ADR 0002, the dependency policy in
`xtask/src/main.rs:435–604`, and `docs/conventions/naming.md`. Evidence
below is static. Impact and effort are estimates and no runtime behavior,
latency, or security incident was measured. No build or test ran.

- Offline, locked Cargo metadata with `--no-deps` showed **20 workspace
  packages, 36 distinct directed workspace edges and 38 dependency
  declarations** (including build and development kinds). Comparing the
  edges with the declared allowlist found zero disallowed edges. Traversal
  found no CLI/MCP/Web/Worker path to application or storage and no server
  path to i18n. The executable's direct application and storage dependencies
  are test edges (`apps/azami/Cargo.toml:47–50`). Herdr's only workspace
  dependency is the plugin contract (`plugins/herdr/Cargo.toml:10)).
- Formation has no workspace edge out. Its normal dependencies are Serde,
  Serde spans, TOML and thiserror (`domain/formation/Cargo.toml:9–13`).
  The inspected domain code contains no SQL pool, RPC call, or terminal I/O.
  The pool is private to storage (`packages/storage/src/lib.rs:72–80`).
  See A3 for a presentation contract carried by a pure projection.
- Static line counts excluded generated Rust. The largest test file was
  `apps/azami/tests/cli_smoke.rs` (7,216 lines), followed by
  `packages/storage/src/ledger.rs` (5,159) and
  `apps/worker/src/delivery.rs` (4,186). The counts include inline tests.
  Among tracked Rust filenames, the only non-snake-case basename was
  the generated `azami.v1.rs`. Product crate names use the documented
  prefix, with the executable and workspace tooling using conventional
  names. No bulk filename change is indicated by that inventory.

## Findings

| ID | Observed fact and evidence | Estimated impact, confidence, effort and overlap |
| --- | --- | --- |
| A1 | **Operator rejection still lacks the path to verified identity.** The Operator wrapper in `apps/cli/src/failure.rs:320–324` only sets actor metadata. Missing Operator credentials are classified with configuration guidance in the same file, and actor denial guidance at lines 883–905 ends up with the public code `team_actor_required`. The unfinished checklist still names the removed current-member command (`openspec/changes/discover-member-identity/tasks.md:29–50`). | **Medium, high confidence from code, small.** A seated agent using an Operator form can stop at the credential diagnostic instead of finding its seat. Already covered by the discovery change. Check the public Team error spelling at integration time. Related to A2 and A6. |
| A2 | **Surface orchestration spans several copies of discovery, selection and presentation.** `apps/azami/src/main.rs:638–680` prepares the Team directory anchor, lines 789–860 perform scoped reads, lines 861–969 implement member inspection and lines 970–1055 handle pane lists. All reuse underlying binding/client setup, but each selects contexts and builds output or annotates errors independently. The binary reaches 2,807 lines, with 308 lines in `run_command` alone (481–788). | **Medium maintenance risk, high confidence on duplication, medium effort.** A change to missing-seat or actor metadata behavior could reach one entry point first. No demonstrated authorization bypass. Same area as A1 and A6. Operator, one-Team, per-Team and directory-anchor behavior differ, so common text alone does not establish interchangeable behavior. |
| A3 | **Recovery presentation uses unchecked strings across three layers.** The pure domain projects `state`, `reason_code` and `proof_kind` as strings (`domain/formation/src/run/recovery.rs:201–213,229–298`). The server rewrites state on runtime gates and counts by string (`apps/server/src/formation_reads.rs:132–153,432–455`). The CLI and locale catalog then interpret the same vocabulary (`apps/cli/src/formation.rs:539–571`, `locales/en.ftl`, `cli-delivery-recovery`). | **Medium, high confidence on coupling, medium effort.** A spelling change could miscount waiting/blocked/uncertain delivery or select different guidance. No current count mismatch was found. Keep runtime observations at their owning boundary. Overlaps A7 in DTO vocabulary only. |
| A4 | **Seating retry has a wire subformat defined in both endpoint implementations.** The CLI emits canonical bytes for versions 2 and 3 (`apps/cli/src/formation.rs:1660–1683,2663–2684`); the protocol declares optional bytes (`packages/protocol/proto/azami/v1/formation.proto:771,1057`), and the server independently recognizes the prefix and validates the tuple before hashing (`apps/server/src/run_commands.rs:790–843`). | **Medium compatibility risk, high confidence on the split contract, medium effort.** A future encoding change can prevent a retry from finding an already committed command. Recorded digests and older intent bytes constrain changes. No current disagreement in the version markers was found. Overlaps A5's transaction and retry verification. |
| A5 | **Ledger command coordination and tests are hard to review together.** `packages/storage/src/ledger.rs:2339–2682` contains the 344-line `append_in_transaction`; the file also owns event decoding, replay, delivery projection and inline backend tests (3558 onward). The Worker has distinct responsibilities within one 4,186-line file, including native input (513 onward), offer processing (718,819) and hook receipts (3019 onward). The executable test's `member_report_contract` starts at `apps/azami/tests/cli_smoke.rs:3200` and exercises many paths with both backends. | **Medium maintenance risk, high confidence on size and ownership, medium effort for test-only moves and large effort for transaction changes.** Size itself demonstrates no bug. Splitting an authorization/commit fence carelessly can change replay or handoff guarantees. Overlaps A4 for command retry tests and A3 for delivery evidence. |
| A6 | **Current prose and package metadata still use old role/lifecycle names.** `docs/getting-started.md:564–584` labels public Team overview scope as Run. `domain/formation/Cargo.toml:3` describes Runs and Assignments. `locales/en.ftl:136` and `locales/ja.ftl:136` still say Assignee in live pending-delivery recovery. Current help and the inspected live command templates use the new noun/verb forms. Old CLI spellings in `docs/operations/upgrade-v0-0-3.md:53–54` are labeled historical examples. | **Low, high confidence, small.** These descriptions add vocabulary for someone trying to match the displayed Team/Member to CLI help. A1 is an actionable missing hint, separately owned. Preserve frozen wire names, stored event names and IDs as specified in `CONTEXT.md:12–17,45–54`. |
| A7 | **Client DTOs and application/storage error types cross public Rust surfaces.** `packages/client/src/lib.rs:17–53` re-exports generated wire DTOs including old Run and Assignment names. `packages/application/src/lib.rs:29–45,93–97` exposes `LedgerError` and concrete `Storage` where it assembles lifecycle operations. `apps/server/src/lib.rs:3–5` re-exports storage failures; `apps/azami/src/main.rs:1983–1999` uses those to produce startup diagnostics. SQLx pools stay private. | **Low now, high confidence, medium to large effort.** Rust consumers of those signatures are coupled to the adapter and transport representations. The declared dependency direction allows these paths, and no unintended client dependency on storage was found. Revisit on a stable independent client API or actual second adapter requirement. A3 shares only the public recovery vocabulary. |
| A8 | **Quoting looks duplicated but the contracts differ.** CLI POSIX literal quoting is in `apps/cli/src/lib.rs:58–61`. The Worker delivery frame uses the same single-quote escaping for ordinary values and an ANSI-C representation for controls to keep physical lines intact (`apps/worker/src/delivery.rs:1107–1129`). | **Low, high confidence, small to combine mechanically but broader to prove equivalent.** Sharing the full function could change copy/paste or single-line delivery behavior. No current ordinary input difference was found. No overlap with the authorization paths. |

## Suggested disposition

- **Do.** Resolve A1 in the existing discovery change and verify both
  definitive rejection codes against the current CLI classifier. Correct
  the live vocabulary in A6. Both are small, user-facing changes.
- **Defer.** Revisit A2 on the next change that must update several
  context readers together. Revisit A3 when a recovery state is added or
  counts diverge. Revisit A4 before the next seating intent version.
  Keep A5 to test organization or an independently motivated behavior
  change, with existing backend, retry and fencing tests as constraints.
  Revisit A7 when a consumer actually needs a stable Rust facade or a
  second storage adapter. Current evidence does not justify that cost.
- **Reject.** A wholesale rename of frozen Run/Assignment identifiers
  would break the stored or wire contract for no visible gain. A blanket
  dependency rewrite has no demonstrated forbidden edge to correct.
  Reject full consolidation of A8 because its two callers have different
  output contracts.
