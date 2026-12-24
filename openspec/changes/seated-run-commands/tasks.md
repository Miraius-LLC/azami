# Tasks

Verified Team authority and filling vacant Roles (Stage A) were implemented
under the original commands, then moved to `run seat --add`. The
[proposal](proposal.md) extends those operations to creating Roles with
initial seats (Stage B). Each change requires review before implementation.

## 1. Explicit seated authority

- [x] 1.1 Compose the shared Member selector resolver with pane list and run start/seat/end/status; document explicit mode and source-Run selection, and verify zero/multiple matching seats reject omitted or partial selectors, a coordinator seated in two active Runs succeeds with both selectors explicitly supplied, and explicit mismatches and Operator rejection never switch actors.
- [x] 1.2 Expose the existing coordinator source_run_id start path using source-scoped picker preparation; verify active same-Formation success, ordinary-Member/cross-Formation/ended-source rejection, preserved actor/owner, original command retries and unchanged source Tasks.
- [x] 1.3 Add a capability-gated minimal Member pane inventory without relaxing full picker authority; regenerate bindings and verify field minimization, current-seat checks, absence of other Run/Task/session data, and old-server failure guidance. Document the deployment inventory visibility boundary.
- [x] 1.4 Enable Member-mode seat/end dispatch while preserving existing commit-time authorization and lifecycle rules; verify a coordinator changed after preparation cannot write, ordinary Members remain denied, and explicit Operator behavior is unchanged.

## 2. Fill vacant Roles under the original commands

- [x] 2.1 Add member add as an intrinsically Member-mode, add-only batch command with explicit Operator override; implement deterministic Member identities and canonical selector intent, and verify four additions use one atomic existing seating command with no vacates or hidden Run start.
- [x] 2.2 Preserve committed intent lookup before label resolution and return the original result on same-ID retries; verify renamed labels, changed intent, occupied Roles, binding changes and concurrent batches do not duplicate or partially add Members.
- [x] 2.3 Reuse expose-formation-cli readiness and localized guidance; verify pending identity, stale observations, duplicate labels and unsupported readiness evidence block all writes, with stable secret-free JSON output.
- [ ] 2.4 Document and exercise the four-window walkthrough with existing vacant Roles and active Tasks; verify the Run ID, existing Task IDs/assignees, Delivery state and reports remain unchanged, and each added pane can discover its seat without an Operator token. Assign a new Task to an added Member, verify inbox and report succeed from its own pane, and submit another report on a pre-existing Task from its original Member. Verify inbox/report rejection from another Node, another pane on the same Node, and an ended Run, without inbox disclosure, report writes or actor fallback.

## 2F. Fold the implemented addition path into Run seating

- [x] 2F.1 Add `run seat --add ROLE@LABEL ...`, accepting repeated groups in order. Preserve Operator defaults and require explicit `--as-member` for the coordinator; retain shared selector/binding pinning and selected-actor diagnostics. Reject `--add` mixed with `--seat`, `--vacate`, or `--reseat` before I/O; keep explicit-ID parsing unchanged.
- [x] 2F.2 Move the existing add-only adapter without changing its canonical intent version/tag, deterministic ID derivation, atomic RPC or output/error contracts. Exercise old-spelling recorded results through the new parser, renamed labels, uncertain responses, changed intent/mode, occupied Roles, binding changes and concurrent batches; verify no duplicate or partial additions.
- [x] 2F.3 Remove public `member add`, retaining `member current`. Update current help, recovery strings, docs and skills together. Test English/Japanese add/replace/remove help, all examples against clap, four additions, `--as-member` on agent inventory examples and existing readiness advice; preserve historical records.
- [x] 2F.4 Repeat the four-window and existing explicit seating regressions after the fold, including ordinary-Member rejection and no actor fallback. Run strict OpenSpec and appropriate workspace checks, reporting skips.

## 3. Acceptance for filling vacant Roles

- [ ] 3.1 Review the command authority matrix and proposed ADR 0011 against code and negative authorization tests; validate OpenSpec, focused client/server/storage entry points and the workspace check, reporting actual failures/skips. Track acceptance for creating Roles with initial seats separately.

The earlier tasks track the implementation under the old commands.
For the remaining vacant-Role acceptance checks, follow the
[Team CLI command table](../archive/2026-12-24-rename-run-to-team/design.md#stage-1-authoritative-command-table)
and use `member add`, `member show`,
`task list` and `task write`. Preserve historical commands and outcomes above.

## 4. Prepare support for creating Roles with initial seats

- [ ] 4.1 Before implementing creation of Roles with initial seats, review the non-coordinator Role scope in ADR 0011 and confirm that the acceptance checks for filling vacant Roles are complete. Retain the acceptance goal of expanding an active Team beyond its original Roles.

## 5. Create Roles with initial seats

- [x] 5.1 Define effective Roles and new versioned Role-addition facts without changing original Formation start facts; audit all start.definition.roles consumers, implement replay and an explicit storage compatibility policy, and verify old Ledgers plus new-fact rejection by incompatible readers. Reuse the existing Event registry, reader leases and monotonic activation; add a new mechanism only for a demonstrated gap. On SQLite and disposable PostgreSQL separately, verify a live incompatible reader blocks activation and the complete Role-plus-seat write with no Role, seat, command-result or existing-work changes; retirement and expiry permit activation with compatible readers; valid additions then commit and replay; incompatible readers cannot rejoin after activation, even before the first Event or after all readers retire and restart.
- [x] 5.2 Add the capability-gated atomic Role-plus-seat command and regenerate bindings. Assert the acceptance header and original actor/intent, followed by the counted seating header and N ordered Add events. Check one- and four-Role batches, replay through the final Add, and rejection of truncated, extra, reordered and inconsistent ranges. On SQLite and disposable PostgreSQL, test lost-response replay after labels change, command ID conflicts in both directions between filling a vacant Role and creating a Role and fresh concurrent additions. Test ordinary Member, former coordinator, successor coordinator, another owner, another Team and closed Team retries separately, with no recorded allocation disclosed. Separately change the coordinator or binding after fresh preparation and verify transaction-time rejection without any writes.
- [x] 5.3 Enable repeatable `member add --new-role ROLE@LABEL` and effective-Role presentation in `team show` and the picker. Test malformed pairs, pre-dispatch rejection of mixing vacant-Role and new-Role inputs, help in both languages, and safe rejection on old servers. Test lost-response replay after labels change and intent conflicts across modes.
- [x] 5.4 Exercise the four-window walkthrough when every original Role is occupied and Tasks are active; verify new Roles and Members commit together, no cross-Team Task migration or Delivery duplication occurs, and restart/replay preserves the result. Run relevant integration checks and update the final TODO acceptance evidence.
- [x] 5.5 Use the shared ordered effective-Role projection for picker, Member discovery, Team list role consumers, seat ordering and older CLI reads against a compatible server. Verify continued visibility limits and that a same-Formation follow-on receives only the Roles in its submitted definition.
- [x] 5.6 Document the rollback boundary. On both backends show that an old reader can register before activation, and that compatible startup alone can activate the version and block old-reader admission before any Role-addition command. After activation verify compatible restart and old-reader refusal without altering registry state.
- [ ] 5.7 Verify one real native Delivery to a Member seated in an added Role. Follow the [live acceptance procedure](../../../docs/reviews/stage-b-seated-team-acceptance.md#one-live-native-delivery) and record the correlated prompt, Receipt, and Result.

### Role-addition implementation evidence

The CLI, capability, versioned Role event and counted seating range are
implemented. `coordinator_creates_four_roles_while_work_is_active` passed with
a disposable SQLite server, four scripted panes and fake enrollment. It checks
existing Task and Delivery state during expansion, work and a Result from an
added seat, replay after pane labels change, and no Role inheritance by a
follow-on Team. It restarts the fixture server and verifies the recorded
Role/Member/pane allocations, closed Task and single Result body.

`sqlite_ledger_core_roundtrip` and `postgres_ledger_core_roundtrip` passed
on SQLite and disposable PostgreSQL 19.0. They exercise activation,
authorization and retry, including malformed ranges and concurrent additions.
`postgres_coordinator_retries_stage_b_role_additions` also passed. After pane
labels changed, the same command returned the original allocation without a
new Event. The executable from `5996a5f` read the added allocations, the new
Member's Task and its Result from the compatible SQLite server. The
[acceptance record](../../../docs/reviews/stage-b-seated-team-acceptance.md)
contains the checks and the rollback boundary. One live native Delivery
remains unexecuted under 5.7.

## Server preparation for vacant-Role seating

The server/protocol/client portion of 1.3 adds the capability-gated minimal
Member inventory. Existing source-scoped picker, StartRun, seating and end
paths for 1.2/1.4 remain in place and have additional rejection/retry coverage.
Storage tests prepare all three coordinator mutations, replace the coordinator,
and verify the write boundary rejects every stale command without new Events.
The PostgreSQL counterpart uses a disposable schema and the `postgres_` CI filter.
CLI dispatch and presentation are implemented. Vacant-Role CLI coverage composes
the existing server authorization and atomic seating checks; PostgreSQL execution
remains unexecuted locally without the disposable CI service. The extended
added-Member work-loop acceptance in 2.4 and acceptance for creating Roles remain separate work.
