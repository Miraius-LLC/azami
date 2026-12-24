# Design

## End state

| Owner | End state |
| --- | --- |
| Azami core | The CLI uses verified execution targets and authorized seats. Core owns the Worker service lifecycle, native agent supervision, local proof, seat and Delivery decisions, and durable state. Help, configuration, diagnostics, skills, docs and default setup apply in a CLI-only installation. |
| Public contract | Opaque target and terminal-instance facts, optional host operations, scoped core commands for plugin UI, and declared setup assets. A CLI-owned launch can be a target regardless of its presentation. |
| Herdr plugin (`plugins/herdr`) | Maps panes to opaque target handles, observes its terminal, operates panes and renders its picker. Owns its manifest, connection configuration, setup instructions and skill. |
| Single executable composition boundary | Chooses and wires an optional bundled adapter and supplies scoped services. The binary dependency declaration and its composition module form this boundary. Use neutral feature names on the core side. Concrete adapter types stay private to composition and the plugin. Composition registers the adapter and binds its services without implementing picker, setup or endpoint policy. |
| No plugin enabled | Azami offers its core CLI, setup and service. Member operations become available after the independent CLI-owned launch has proved its seat. Bundling makes an adapter available to install. |

Core and the plugin depend on the public contract. Composition alone
selects the concrete adapter. Outside composition, core code and its
public surfaces have no Herdr names or pane assumptions. CLI commands
and arguments, config and environment keys, error codes and recovery
commands, localization, core skills, current core documentation and
initial setup follow the same rule. A target is an eligible execution
endpoint. A seat is an authorized placement. A terminal label is
display data.

Use one ownership question. Should the capability work without Herdr?
Azami owns the capabilities that should, through CLI entry points or
CLI-owned services. The plugin owns features that require Herdr.
The hook runtime in `packages/core` keeps its existing responsibility.

Stage the source moves separately where their interfaces allow it.
Change affected producers and consumers together on the fresh-Ledger
release path. Preserve authorization, identity equality, replay and
delivery semantics in the new representation.

## Minimum release condition for v0.0.3

The end state above is a minimum condition for releasing v0.0.3.
Before considering release:

- Core owns seat verification, provider supervision and the Worker
  lifecycle. The shipped Herdr integration supplies terminal facts,
  guarded actions, picker, setup, connection settings and its bundled
  skill from the plugin through the public contracts. The temporary
  adapter and branded core aliases have completed their migration.
- The product CLI builds without the plugin and completes the qualified
  CLI workflow. Run the bundled integration checks separately, including
  picker and setup, skill enablement and removal, and the existing seat
  and Delivery rejection cases. Verify the core vocabulary check in
  both product configurations.
- Carry forward the recorded verification of supported configurations
  and the remaining release checks. Completing this boundary makes
  the candidate eligible for further release review.

## Context

At `b5b8373e`, `azami-plugin-herdr` depends only on `azami-plugin`
among workspace crates. `azami-worker` uses the public contract. The
`azami` executable is allowed to link the bundled adapter, but its
launcher, MCP, managed Worker and Member entry modules also name the
adapter's types. The dependency graph is acyclic. Knowledge of agent
identity and terminal implementation still crosses the boundary in
both directions.

[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md) reserves
bundled plugin wiring for the executable and puts Herdr I/O in the
adapter. [ADR 0006](../../../docs/adr/0006-plugins.md) supplies the public
Rust contract. The
existing Claude and owned-launch methods extend the meaning of that
contract beyond terminal services. [ADR 0008](../../../docs/adr/0008-separate-formation-from-integration.md)
separates Formation from Integration. This extraction preserves that
division and introduces no new Formation or Integration policy.
[ADR 0017](../../../docs/adr/0017-own-member-sessions.md) gives Herdr
presentation, the foreground Azami process ownership of the provider and
conversation, the Worker publication of verified launch evidence, and
the Server control of placement. The current Herdr launch registry
implements part of the latter two local responsibilities.

## Disposition of current leaks

| Current item | Decision | End state |
| --- | --- | --- |
| `azami pane list`, `PaneCommand` and picker-view adaptation in the CLI | Generalize | Core exposes eligible execution targets and their status. Physical pane inventory, display labels and focus belong to plugin presentation. Use neutral target identifiers in core CLI and JSON. |
| `team create --seat ROLE=MEMBER@PANE` and related Member add/move selectors | Generalize | The parser already accepts `ROLE=MEMBER@LABEL` and resolves observed pane labels. Keep the seat argument structure. Resolve a verified target selector through a fresh view. Map Herdr label shortcuts inside the plugin. Check the target, session, observation revision and placement at the existing write boundary. |
| `delivery.allow_herdr` in config resolution and explain output | Remove | The audited value has no production Delivery consumer. Remove the stale field and explain output and document migration. Preserve route capability and input-admission checks. |
| `LocalHerdr`, `local_herdr`, `NoPaneContext` and their guidance | Generalize | Report local observation failure and missing verified local context with neutral typed stages. Preserve top-level failure semantics and retry rules. A plugin can supply its own recovery instructions. |
| `agent-runtime` `host_aliases.herdr` and `resolve_herdr_alias` | Move | The plugin translates terminal-reported aliases to canonical runtime ID values through the public contract. Core retains the catalog and verifies agent identity. Unknown aliases cannot satisfy a runtime check. |
| `setup.rs` Herdr probe, manifest lookup, link/enable, labels and help | Move | Core owns enrollment, core skills, agent hooks, service setup and generic user approval. The plugin supplies its own setup item, assets, skill and diagnostics. |
| `worker_service.rs` provider precedence, `provider_snapshot` and `verify_provider` Herdr branches | Move | The plugin owns Herdr-specific connection settings and its associated endpoint probe. Core owns install, start, stop, restart, upgrade, status, logs and service artifacts. The core service can start without an optional terminal endpoint. |
| Current core documentation, first-run defaults, locales, coordinator and Member skills | Generalize | Describe CLI workflows and verified targets. Move Herdr setup, popup, pane and terminal delivery instructions into plugin docs and skill. Keep historical evidence with its original commands outside current core guidance. |

### Fresh-Ledger cutover

The remaining cutover replaces the public command, configuration and
wire names together with their current consumers. Keep `azami pane
list`, its existing authorized scopes and filters, and the seat
argument structure. Cut the old inventory and JSON shape. Existing
selection and replay within the new Ledger still use the verified
revision, placement and original Command ID.

Keep protocol field and enum numbers where their semantics are the
same. Update generated bindings, endpoint paths and test fixtures as
one slice. Qualify on fresh SQLite and PostgreSQL Ledgers with matching
Server, Worker and CLI binaries. Remove the retired readers and CLI
aliases with their replacements.

### Release boundary inventory

This inventory was checked against `b71a2b3a3` and updated at
`ac17edf4`. It supersedes the
older implementation snapshots below. The change at `af8e8e531` moved
the lower-level renderer and event loop. The executable still holds
3,825 lines across the popup controller, projections, command adapters
and tests. That is the audited surface, not the number of lines to move.

| Area and observed path | Disposition | Owner and reason |
| --- | --- | --- |
| Popup entry, keys, layout, origin and shortcut settings in `apps/azami/src/herdr_picker.rs` and `herdr_picker/terminal.rs`; `apps/cli/src/lib.rs::HerdrPickerPopup`; `plugins/herdr/popup/herdr-plugin.toml` | Move to plugin | Put the controller, terminal-dependent view projection, configuration lookup and strings beside the existing renderer. Relocate the existing manifest entry behind enabled-plugin dispatch and remove the host-specific clap variant. |
| Create/review/apply and reconciliation in `herdr_picker/create.rs`, `herdr_picker/seats.rs` and `apps/cli/src/formation.rs` | Keep in core | Expose only the picker operations actually called: readable settings, eligible targets and Team views, draft review, write and lookup. Use plain data and scoped operations, with credentials, actor checks, binding/revision checks and Command IDs still held by Azami. Keep the lookup of an already-recorded write ahead of rechecking a mutable target. A UI selection grants no authority. |
| Hook receipt plumbing in `apps/azami/src/main.rs::run_hook_receipt` and `plugins/herdr/src/lib.rs::hook_target` | Move host selection to composition | The Unix early entry currently names the optional crate without its feature guard. Composition supplies an optional hint reader. Without an adapter, forward the existing session-only report. With it, a hint still requires verified foreground and session evidence. Release, prompt and start receipts keep their core paths and budgets. |
| Caller context, launch placement and Worker construction in `main.rs`, `formation_entry.rs`, `managed_claude.rs`, `managed_codex.rs`, `owned_codex.rs` and `owned_worker/windows.rs` | Move host discovery and environment policy, retain core authority | Keep the adapter type, endpoint selection, host environment reads and pane-to-target mapping behind composition. Reuse the current `TerminalHost` and `WorkerHost` seams. Native launch, OS process proof, caller binding, targeted hook validation and the lifetime of an owned service belong to Azami. Preserve independent targets during adapter withdrawal. |
| Setup and service endpoints in `apps/azami/src/setup.rs`, `worker_service.rs` and `plugins/herdr/src/{setup,service}.rs` | Keep the existing split, finish the wiring | `Plugin::setup` and `WorkerServiceAdapter` already exist. Keep the core setup stages and service lifecycle, and move the remaining concrete resolution and recovery text to the adapter. The selected endpoint and adapter hint stay plugin-scoped. A stopped adapter cannot disable core enrollment or owned delivery. |
| Runtime mapping in `packages/agent-runtime/{definitions,src}` and `apps/worker/src/host.rs` | Move the alias mapping | Resolve the exact Herdr label in the adapter and pass a runtime ID or an unknown observation. Core keeps the runtime catalog and still verifies the actual process and session. Remove the single-host alias table from runtime definitions. |
| Session identifiers in `apps/worker/src/claude_binding.rs` and `plugins/herdr/src/observation.rs::session_binding`; classifier in `packages/storage/src/ledger.rs::is_stock_codex_session` and its Server callers | Use neutral identity in core | Keep the terminal's identifiers opaque and remove core parsing of the host-shaped tuple. Carry the routing/proof distinction through the existing verified observation and launch fields where possible. Add a typed runtime/launch fact only if those fields cannot express the distinction. The Ledger still enforces the same eligibility and receipt checks. |
| Reconnect in `apps/worker/src/reconnect.rs`, `apps/server/src/workers/reconnect.rs` and `packages/storage/src/ledger/reconnect.rs` | Use neutral identity in core | Replace the `herdr` and `different_herdr` field and outcome labels with terminal incarnation and `different_terminal`. Update `formation.proto`, generated bindings and local control JSON together. A different incarnation remains a refusal with manual recovery. |
| Pane contracts in `packages/plugin/src/worker.rs`, `packages/protocol/proto/azami/v1/formation.proto`, `apps/cli/src/{lib,formation}.rs` and Server/Worker observation and seating | Use neutral names in core | Use target IDs, observations and target inventory for the public Rust contract, wire and JSON, including seat references and delivery destinations. Keep owner and foreground evidence. Literal panes remain meaningful in adapter code and integration tests. Remove the redundant inventory command and unconsumed `delivery.allow_herdr` setting. |
| Diagnostics and configuration in `packages/client/src/lib.rs`, `apps/cli/src/{failure,member_current,formation}.rs`, `packages/config/src/{explain,resolve}.rs` and the product catalogs | Use neutral names in core, move adapter text | Rename `LocalHerdr`, reconnect codes, shared picker-close message keys and pane-specific recovery. Keep timing and authorization classification, including next commands that use `pane list`. Move popup-only messages and host-specific service hints to the adapter. |
| Current guides, examples and skills in `docs/getting-started.md`, `docs/configuration.md`, `docs/worker-service*.md`, `apps/cli/assets/skills/` and `plugins/herdr/` | Move Herdr guidance, retain core guidance | Default installation and role skills describe the CLI and verified targets. The plugin documents panes, socket selection, its setup, popup and skill. Historical experiments, release evidence and ADR discussions may identify the host they document. |
| `Cargo.toml`, `apps/azami/Cargo.toml`, executable composition, plugin manifest and bundled integration fixtures | Retain intentional references | Dependency declaration, registration and packaging must identify the bundled adapter. Host-specific end-to-end tests can identify their fixture. Neutral core tests and modules use generic observations. A renderer or manifest requires Herdr, whereas the shared vocabulary and assertions do not. |

Finish the existing scoped picker seam instead of exposing a general
command executor or adding a plugin process. The views crossing into
the adapter contain public values and opaque selectors. Existing
Azami services own the safety checks and resolve uncertain responses.
The hook composition and vocabulary changes can proceed independently
of the remaining popup controller move.

### Enabled adapters and Worker-owned proof

The following decisions govern assembly, the private picker entry and
the fresh-Ledger cutover. Earlier implementation descriptions are
historical where they show implicit activation or prefix-based proof.

| Audit | Design | Acceptance |
| --- | --- | --- |
| 41 · One activation decision | Executable composition resolves the existing managed plugin registration into an optional enabled adapter. Require a current plugin installation registration. Missing, deactivated or unreadable state supplies no adapter. On Windows the registration written by `azami plugin install` is the activation record, as on Unix. Route Worker start and install, hooks, launch and private popup dispatch through that same decision. Resolve `HERDR_PANE_ID`, socket and executable overrides and saved endpoints only after activation. On Windows, check activation before finding `herdr.exe`, reading a Herdr socket override or opening its endpoint. | On Unix and Windows, use a bundled build with a reachable fixture, Herdr variables, and a saved endpoint. With the plugin missing or disabled, require zero host subprocesses and connections and a working native path. Enable it and verify that the override selects the intended endpoint. Uninstall while the Worker and fixture are live, then restart with the saved endpoint still present. Require zero host subprocesses, connections and subscriptions after deactivation on both platforms. |
| 43 · Verified kind and opaque ID | A target carries a Worker-verified kind alongside its opaque ID. Distinguish an independent native target and an adapter-backed target through existing ownership evidence, with an unverified candidate unable to establish a seat. The Worker derives the kind after verifying the source and reports it with the target and current observation revision. The Server checks that bound fact in seating, Delivery, terminal withdrawal and reconnect; it does not infer kind from a selector, display label, session encoding or `tty:`/SQL `LIKE` test. Normalize current host-reported labels at the adapter entry. Remove the old readers in the same change that replaces the representation. | A plugin target with a `tty:`-shaped ID grants no native authority. A verified native target with no such prefix still works. Cover observation collision and withdrawal, managed and native delivery, receipt admission and reconnect on fresh SQLite and PostgreSQL databases. |
| 44 · Facts cross the adapter boundary | Herdr reports pane/target and terminal incarnation, peer stamp, foreground process and raw reported session facts. The Worker owns Claude and Codex process, launch, session, hook and native socket verification and derives normalized agent identity and eligibility. Move the remaining verifier bodies from paths such as `plugins/herdr/src/observation.rs` (Codex thread probe and qualifier call) to the Worker side of `packages/plugin/src/worker.rs`. Preserve the same-process and same-incarnation observation boundaries. Picker views consume eligibility and status from the Worker, without deriving authority from Agent classes. | Exercise valid and missing evidence, process or terminal changes and a stale hook. A host hint can trigger a refreshed observation. It cannot qualify a target or admit delivery by itself. |
| 45 · Move the existing Picker entry | Keep the existing manifest invocation as a private plugin-owned entry routed by composition after activation. Remove it from the core command tree. The plugin owns popup launch, rendering, keys and host operations. Keep `azami agent create claude` as a core native launch. The plugin may open its pane and invoke this same entry. Use the common scoped CLI/Worker operations for eligibility, review, authorization, seating and outcome lookup. | Bundled and enabled, the existing manifest opens the popup and the confirmed seating flow works. Disabled or excluded, its private entry does no host I/O. Core help and completion contain no popup entry. The standalone Claude launch can proceed with no adapter. |

For facts the running Worker already holds, the CLI reads its verified
view through the existing local Worker boundary. This covers caller
context, targets, window identity, host status and routing decisions.
Keep that result scoped to the invocation and observation revision.
An unavailable or stale response leads to the existing typed refusal
or an independently verified native path. A CLI fallback does not open
the host socket or rebuild authority from environment variables. The
existing setup and service management paths can inspect their own
installation data when the Worker is stopped.

Discovery may inspect installation files to offer the plugin. An
explicit install or enable operation can perform its own registration
work before a runtime adapter exists. Setup proceeds through that
operation only after the plugin item is confirmed. General
`setup --yes` for a fresh or disabled installation does not activate
the plugin. The runtime handle becomes usable after registration is
confirmed. On disable or removal, withdraw the runtime handle and
release its subscription through the existing Worker apply or restart
path before completing deactivation. If an enabled registration is
absent, a saved endpoint or old child report cannot authorize any new
adapter operation.

The popup plan relocates an existing entry and adds no command,
subcommand or user-facing alias. A replacement requiring a new
invocation would need a separate command decision before implementation.

### RPC and stored representation replacement

Change the producers, consumers, generated bindings and fixtures
together. Remove the retired RPCs, wire and DB string readers, CLI
aliases and older-client branches in the same change as their
replacements. Use verified route and launch evidence for ownership
and Delivery authority. The new representation still supports Command
ID lookup and Receipt reconciliation within the new Ledger.

Stop the Server and all Nodes for replacement. Start matching
binaries on the fresh Ledger. Qualification uses the new contract
on both backends and needs no mixed-version or timed overlap phase.

### Receipt authority after target withdrawal

Use verified target kind for selecting or admitting a new attempt.
A delayed Receipt is checked against the original attempt's persisted
Bind and input admission. Resolve that attempt by its recorded
Delivery and attempt identity and match the evidence to the recorded
Node and session. Keep the existing proof and duplicate checks.
An unavailable, withdrawn or rebound target cannot alter what that
attempt admitted. A matching delayed Receipt may settle only the
original attempt. Missing or mismatched Bind and admission evidence
remains invalid.

Replace the prefix predicates for live admission in
`packages/storage/src/ledger/messages/direct.rs` with verified target
facts where those predicates still enforce a live rule. Remove
`is_stock_codex_session` from `packages/storage/src/ledger.rs` and
delete its Server and storage caller branches with the retired stock
route. Delayed Receipt logic uses the persisted attempt evidence
throughout.

Exercise SQLite and PostgreSQL with a host-backed ID shaped like
`tty:`, a verified native ID without that prefix, and a Receipt
arriving after the original target is withdrawn or rebound. Require
the matching Receipt to settle the original attempt once. Reject an
otherwise similar Receipt with a missing or mismatched admission.

## Responsibility by symbol

The two availability columns refer to the behavior at `b5b8373e`
with the Herdr executable and endpoint absent. A generic command may
already run while its authorized Member operation is unavailable.

| Current code or behavior | Works without Herdr today | Should work without Herdr | Destination and change |
| --- | --- | --- | --- |
| `HerdrWorkerProvider`, subscription, `verified_foreground` host query, and Windows `PaneProcessInfo` | No | No | Herdr plugin. Discover and authenticate the Herdr endpoint, report its foreground and pane facts, translate its commands. Separate these observations from agent identity checks. |
| `packages/plugin/src/worker.rs` `WorkerHost`, pane observations and guarded `Submission` | The Rust contract can compile. Its Herdr implementation needs Herdr. | Yes, as an optional host contract | Public contract. Keep terminal facts and guarded actions. An adapter can be absent; ordinary CLI logic has its own authority path. Remove Claude and Worker generation knowledge from the host contract. |
| `worker.rs` Claude registration and conversation resolution; `observation.rs` `ClaudeLaunches` and `ClaudeReconciliation` | No for Herdr-backed Member verification. Managed Claude can open a local terminal on supported Unix. | Yes for native identity and a qualified CLI seat | Core. Split native resolution, hook history and reconnect policy from the Herdr pane query. Keep unsupported Member cases closed until an equally scoped source of evidence is available. |
| `owned.rs` `Launches`, `Registration`, `Peers`, `OwnedLaunchVerifier`, and the ownership/channel pieces of `windows_owned.rs` | Plain owned Codex can launch. The Member relay and its observation require Herdr. | Yes | Core. Move the private rendezvous, native process checks and launch registry to Azami. Supply optional terminal facts for a Herdr-backed seat or independently verified evidence for a CLI-owned seat. |
| `ObservationUpdates::owned_launch`, `continuity_only`, `foreground_claude_launch`, and `OwnedLaunch::connection_generation` | No for current pane-backed publication | Yes for a verified local launch | Core. Merge owned and native evidence inside the Worker and scope it to the current connection. Raw Herdr subscriptions remain plugin services. |
| `main.rs`, `owned_worker.rs`, `owned_mcp.rs`, `owned_codex.rs`, and `managed_worker.rs` | Partial. Some launches or Worker operation succeed without a seat. Native Member entry names Herdr types. | Yes for the native and CLI workflow | Core plus composition. Remove concrete host types from native call sites and select the optional host in composition. |
| `herdr_picker.rs` and `herdr_picker/terminal.rs` popup, key bindings, Herdr context and shortcuts | Some UI can render with default context. The Herdr popup and focused-pane integration require Herdr. | No for the Herdr presentation | Plugin. Move rendering, interaction, and Herdr context interpretation; preserve their source inputs and output. |
| `herdr_picker/create.rs` Team draft review and commit, inventory/read operations and uncertain outcome lookup | Operator reads can use a saved credential. Pane-backed create needs the current source pane and seat evidence. | Yes for Team commands and their safety rules | Core. Expose scoped read, preview, submit and lookup services to the popup. Keep command IDs, selected revisions, credential storage and reconciliation in Azami. |
| `setup.rs` Herdr probe, manifest lookup, `inspect_herdr`, `install_herdr`, and `link_herdr` | No | No | Plugin. Attach detection, path lookup, link/enable operations and Herdr-specific instructions to the optional setup step. Keep generic registration, skills, agent hooks, user confirmation and setup output in core. |
| `worker_service.rs` `plan`, `provider_snapshot`, and `verify_provider` Herdr branches | The foreground enrolled Worker can run without Herdr. The service planner derives a Herdr socket and its install/check paths probe the provider. | No for the Herdr-specific checks. Yes for Worker service lifecycle. | Move Herdr socket precedence, availability and invoking-pane validation to the plugin. Keep service supervision, enrollment, executable identity, replacement, status and logs in core. Allow a service plan without the optional terminal provider. |
| Terminal-targeted automatic handoff, focus, and pane inventory | No for Herdr-targeted actions | No for Herdr-targeted actions | Plugin supplies optional actions and guarded submission. Core retains Task state, admission, deferral, attempt correlation and Receipt policy. An owner-native App Server route has its own capability and qualification. The baseline CLI workflow works through manual Task reads or waits. |

## Herdr plugin surface

Use this inventory to review future additions. Add a row when a new
Herdr-only capability needs a public contract or lifecycle owner. The
inventory records ownership decisions; implementation uses the adapter's
code and declarations.

| Capability | Herdr plugin | Azami boundary |
| --- | --- | --- |
| Observation | Herdr endpoint discovery, pane inventory, foreground process and terminal-instance facts, ordered changes and gaps | Worker validates native process, conversation and seat evidence. |
| Terminal actions | Pane focus, opening or splitting panes, and guarded terminal input through supported Herdr commands | Core decides Delivery authority and reconciles its outcome. |
| Formation picker | Popup presentation, terminal controls, focused-pane context and shortcuts | Core supplies authorized inventory, preview, apply and lookup operations. |
| Plugin setup and connection settings | Herdr executable and manifest discovery, registration, enablement, endpoint selection and probe | Core owns enrollment, the entire Worker service plan and lifecycle, user approval and common diagnostics. |
| Agent guidance | Package the dedicated skill under `plugins/herdr/skills/` and supply it through the public plugin contract | Core owns the separate CLI role guidance and applies generic managed installation and removal to the bundle supplied at activation. |

## Herdr-free CLI workflow

This is a source review on Linux and macOS unless otherwise stated.
The Windows owned tools take a separate launcher/Worker path; ordinary
Member CLI branches guarded by `cfg(unix)` need their own qualification.
The enrolled foreground Worker already has a no-Herdr fixture that
starts the Worker and observes an empty picker.

| Operation | Current Herdr-free behavior and stopping point | Desired CLI behavior |
| --- | --- | --- |
| Create the first Team and seat its coordinator with `azami team create` | The unseated path uses `create_from_enrolled_pane`, the enrolled Worker and the verified local source. Without a terminal adapter, this path has no source evidence. Server `check_owned_coordinator` also excludes current owned targets from the coordinator role. | A verified foreground CLI-owned caller lists eligible vacant targets and creates a new Team through the same enrolled unseated authority. Its own launch takes the coordinator Role. |
| Seat a Member with `azami member add` | The CLI normalizes the action to internal `RunSubcommand::Seat`. An Operator invocation does not need a local pane; `formation.rs::seat_run` still resolves a target from the Server's picker observations and applies a revision-bound plan. A remote qualified pane can be seated from a plain shell, but a local Herdr-free Worker contributes no seatable target. The Member-authorized path needs its own local binding as well. | An eligible CLI-owned launch supplies a current selectable target. The authorized seating operation binds that precise launch; selecting a name or process never creates authority. |
| Read Tasks with `task list` or `task read` | `run_scoped_read` enters `formation_entry::contexts`; the report read uses `dispatch_single_task`. Both reach `prepare_entry`, whose `MemberConfiguration::capture` requires `HERDR_PANE_ID` before RPC. `observe_member_connection` then queries the live Herdr binding. | Read the authorized Member's Tasks and Reports under the CLI-owned placement. |
| Create a Task with `task create` | `dispatch_single_task` prepares the creation under the same local binding and enrolled Worker. A recipient selector does not supply the caller's proof. | Use the same coordinator authority and recipient checks from a verified CLI-owned seat. |
| Read a Message with `message read` | `team_messages::shared_read` uses the Member read in `formation_entry` and the same local Member preparation. | Read only the Messages available to that placement under the existing privacy rules. |
| Write a Message with `message write` | Member writes use `formation_entry::send_message` and Member preparation. Unix Operator announcements take the separate saved-credential path through `operator_message`; that route cannot stand in for Member authority. | Send under the verified Member identity, preserving audience, content and retry checks. Retain the separate Operator command. |
| Wait with `task wait` | `formation_entry::wait_reader` opens and renews the reader through Member Prepare. Flags and checkpoints cannot supply its missing local proof. | Open or resume a wait with the same deadline, task selection, placement and scope checks. |
| Return a Result with `task write --kind result` | `dispatch_single_task` prepares the Result using the same local Member binding and sends the original Command ID. Codex's owned MCP can also return a Result after its launch has qualified. | Submit and reconcile the Result under the verified CLI-owned placement. Preserve same-Command-ID recovery and reject writes after loss of authority. |
| Run `azami agent create codex` | `owned_codex::run` can start its local console and App Server. `owned_mcp::Launch::for_supported_worker` returns no Member launch without `HERDR_PANE_ID`. With a Team selected, `from_environment` returns `NotConnected` and `run` reports an owned Worker verification error. With no selection, the console runs without Member tools. | Launch the conversation in a normal terminal and make it seatable once the core establishes its local proof. An ordinary unseated launch retains its CLI behavior. |

## Decisions

### Public terminal facts and actions

Keep the public contract in `packages/plugin`. Evolve the existing
`WorkerHost` and its observation types in place. The following is a
shape for the boundary, using illustrative names for the new fields.
It does not require a separate trait for each operation.

```rust
struct ForegroundProcess {
    terminal: TerminalInstance,
    target: TargetId,
    process: ProcessInstance,
}

struct ProcessInstance {
    pid: u32,
    birth: ProcessBirth,
}

trait WorkerHost: Send + Sync {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>;
    fn foreground<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<ForegroundProcess>, HostUnavailable>>;
    fn submit<'a>(&'a self, request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome>;
}
```

`TerminalInstance` identifies the observed live terminal incarnation.
It changes on replacement even when a path and host handle are reused.
`ProcessBirth` is an opaque equality key from an OS process observation.
A PID by itself cannot establish continuity. Preserve target upserts,
removals and the subscription's explicit gap/disconnect outcome.
Use `TargetObservation` at the public boundary. The Herdr adapter
keeps its pane identity and maps it to an opaque target handle. A
CLI-owned launch does not create a synthetic pane. A
terminal without a positive observation for a required check returns
unsupported, missing or unavailable through the existing typed
diagnostic path. A label, a cached snapshot or an absent capability
cannot satisfy the check. `submit` retains its host-enforced
precondition across both typing and submission. When a terminal action
can run but its effect cannot be determined, the Worker handles
reconciliation using the existing uncertain outcome. The native resolver
keeps producing the existing binding IDs and normalization byte for byte.
A terminal operation token stays local to its adapter and does not
become a Formation binding or a persisted provider identity.

Keep separate evidence at each boundary. The native Worker derives
verified local observation and launch evidence. The Server keeps
`MemberBinding`, `BindingRevision`, the placement event and the Node
authorization gate. The [seat reconnect design](../archive/2026-12-21-reconnect-member-seat/design.md)
retains its predecessor proof and recovery rules.

The companion [owned Delivery design](../deliver-tasks-to-owned-codex/design.md)
places opaque recorded Bind evidence in Formation as
`NativeHook { session_id, token_digest, native_session_id }` or
`Owned { session_id, revision_digest }`. It places construction and
interpretation of external owned session IDs in `packages/protocol`,
re-exported by the client for the Worker and CLI. The Server adapts the
Bind fields after live placement is verified. The Ledger codec writes
the current representation. The plugin deals in terminal facts and
its own opaque operation tokens.

### Compose observations from independent sources

Keep a single Worker publisher and a single ordering for each Node
connection. Keep published adapter IDs byte for byte and reserve the
`native-launch:` prefix for target IDs derived from native launch
identities. The bundled adapter passes through terminal pane IDs such
as `w1:p1`. The Azami v0.0.1 and v0.0.2 release trees contain no adapter
publication in the reserved namespace. This reservation applies before
either source answers, so it needs neither subscription ordering nor
persisted reservations.
The shared terminal subscription rejects and logs adapter claims in
the reserved space whether the adapter runs alone or alongside the
CLI source. Only the owning source can update or withdraw each target.
Send at most one record per ID to the Server, whose snapshot projection
indexes observations by ID.

Local verification can publish its first snapshot even when an
optional adapter cannot connect. An adapter gap, disconnect or
replacement withdraws only targets sourced from that adapter and
publishes a snapshot with still-verified independent CLI targets.
Reconnection adds adapter-backed targets only after fresh verification.
A Worker generation change invalidates authority from both sources and
requires revalidation before either can contribute a target. Use the
existing observation and Node gate paths.

In one mixed-source test, start with an independently verified CLI
target and a distinct adapter-backed target. Have the adapter claim the
CLI ID in both a snapshot and an incremental update. Check that the
outgoing observations retain the original CLI owner and revision, and
that the adapter cannot seat through the conflicting record. Then
disconnect the adapter and replay its delayed update and removal.
Only the adapter's distinct target is withdrawn; the same CLI target
and revision remain visible and usable.

### Herdr UI and service integration contracts

The existing `Plugin` and `HookRegistry` expose Server-start hooks.
`WorkerProvider` and `WorkerHost` expose activation, observations and
submission. They do not supply the popup's configured read and seating
operations, setup installation steps, or the Worker service's provider
probe and plan contribution. Moving all of `herdr_picker/create.rs` into
the plugin as written would import the CLI/client or copy its authority
logic, contrary to the workspace boundary.

Move the picker entry and presentation from `herdr_picker.rs` and
`herdr_picker/`, the Herdr setup steps from `setup.rs`, and the Herdr
endpoint policy from `worker_service.rs` into `plugins/herdr`. Keep the
existing authorization and mutation paths callable through the public
contract. The composition module only registers and wires the adapter.

Introduce the following small host interfaces only when a caller moves.
Keep their DTOs independent of CLI, wire, Ledger and concrete adapter
types. The executable supplies the implementations.

| Missing contract | Minimum shape and ownership |
| --- | --- |
| Popup operations | Supply sanitized settings and inventories, a Team creation preview, confirmation of the exact reviewed draft, and lookup by the original Command ID through a scoped handle. The existing core CLI/Member path captures the authorized actor, verifies the source and targets, and builds the RPCs. The popup renders values and selects targets. It receives neither credentials nor a general RPC or command runner. |
| Optional setup contribution | Read-only discovery lets a plugin report whether it is usable. An available item supplies a stable plugin ID, localized label and summary, default selection and a narrow handle to inspect and apply a lifecycle action. The result contains structured state and optional recovery guidance. The plugin resolves its assets and invokes its own tools. Core presents the returned items and owns selection, confirmation, enrollment and common output. |
| Optional adapter connection settings | The plugin resolves and checks its own connection settings and reports availability. Core persists the approved plugin-scoped selection alongside its service plan and retains the private paths, process ownership and lifecycle. A plan can omit the adapter and still run the core service. |

Within Herdr, keep the popup context, tabs, keyboard bindings, workspace
labels, display choices and plugin asset handling. Keep generic Team
draft rules, selection of an authenticated source, inventory reads and
retry/lookup state in the existing Azami command paths. Herdr may add
automatic pane handoff when it can enforce the current pane and input
preconditions. Pane inventory and focus are optional terminal features.
The users of the standalone CLI can create, inspect, wait on and report
Tasks independently of pane handoff. A future owner-native automatic
route is a separate qualified capability of the core App Server path,
with the same one-attempt admission and Receipt semantics.

### Interactive setup

Today `apps/azami/src/setup.rs` includes `Component::HerdrPlugin`
alongside skills, hooks and Worker service. It detects the Herdr
executable, locates the bundled manifest, builds `plugin list` and
`plugin link` invocations, and formats Herdr-specific failures and retry
commands. `--yes` selects available steps and can link a new Herdr
registration disabled. Move this implementation and its diagnostics
into `plugins/herdr`. The setup UI receives available items through the
public contract and uses the existing review and apply flow.

Present two stages in this order:

1. **Azami** offers the core role skills and hooks for detected agents
   and the Worker service on supported systems. The choices, selection
   rules and enrollment handling are the same with or without plugins.
2. **Plugins** lists the available contributions. Omit this stage
   entirely when none are offered. Herdr contributes an optional item
   when it is available. A new or disabled integration requires its
   own confirmation. Applying the confirmed Herdr item
   enables the plugin and installs its dedicated skill together.
   Preflight the skill destinations, confirm the registration and apply
   the bundle through the shared installer. Show plugin-specific
   progress, outcomes and next steps only for the item the user selects.
   Skipping a plugin leaves its existing installation alone and finishes
   with the CLI getting-started guidance.

Availability discovery uses passive installation information. The
plugin owns detection, manifest lookup and registration inspection.
Core uses the availability returned by the public contract. Defer
host commands or probes for an inactive adapter until the user
explicitly applies its installation. Keep
core JSON results generic and attach returned plugin outcomes only to
selected items. When there are no
plugin items, complete setup successfully if the selected core steps
succeed. A core failure continues to report its own diagnosis.

`azami setup --yes` applies the core defaults without prompting.
It leaves plugin activation unchanged. The installation path enables
the integration and installs its dedicated skill after the user
confirms that item or names it in the management command. Use the existing
registration or activation setting for this distinction. Preserve
unmanaged registrations and report their actual state after an explicit
operation. When Herdr is unavailable, setup completes with the
selected core items and CLI guidance.

After the user selects and confirms the Herdr item:

```text
$ azami setup
Azami
  [x] Agent skills (Codex)
  [x] Agent hooks (Codex)
  [x] Worker service
  Continue

Plugins
  [x] Herdr integration and its agent skill
  Apply selected items

Setup complete.
  Azami tools and Worker service are ready.
  Herdr integration and its agent skill are ready.
  Next: follow the Herdr plugin's getting-started guide.
```

With no plugin available:

```text
$ azami setup
Azami
  [x] Agent skills (Codex)
  [x] Agent hooks (Codex)
  [x] Worker service
  Apply selected items

Setup complete.
  Azami tools and Worker service are ready.
  Next: follow the CLI getting-started guide to start an agent,
  select a verified target and send a first Task.
```

#### Add or remove a plugin after setup

Use the approved top-level plugin commands. `azami setup` uses the same
installation path after the user confirms the plugin item.

| Intent | Command | Effect |
| --- | --- | --- |
| Install or refresh the integration | `azami plugin install herdr` (aliases `add`, `update`) | Establish or refresh the managed registration and install its declared skill. |
| Uninstall the integration | `azami plugin uninstall herdr` (alias `remove`) | Deactivate the integration, remove its managed registration and unchanged installed skill, and preserve edited files and the bundled package. |

Core resolves a declared plugin ID and forwards the action through the
public contract. Setup uses the same implementation and generic
result. An omitted item in setup changes neither registration nor
settings.

Registration and skill installation have separate outcomes within the
selected item. If registration fails, skip skill installation and show
the registration error. If registration succeeds and the skill step
fails, report the overall item as incomplete. Show both outcomes and
the retry command, for example:

```text
Herdr integration: enabled
Herdr agent skill: could not update the agent's skill directory
Setup incomplete.
  Retry: azami plugin install herdr
```

Retry the same item against actual state: recognize a matching enabled
registration and apply the missing bundle using existing ownership
checks. If removal of a managed registration succeeds but skill cleanup
fails, report the remaining effect and repeat
`azami plugin uninstall herdr` to finish cleanup. Keep the plugin
descriptor available for that operation, even after registration is
gone. Report edited or unmanaged files as preserved. The Worker, role
skills and hooks stay outside these plugin actions.

#### Apply plugin endpoint changes to the Worker

Before applying a selected enable, disable or removal, inspect the
Worker's effective endpoint and source using the same resolution as
its real launch. Carry the winning endpoint into the approved
plugin-scoped service settings on migration. Verify these three inputs
independently: the persisted service plan, an explicit configuration
value, and a start-time override. Preserve the winning endpoint when
inputs differ and preserve the invocation-only scope of an override.
If resolution is ambiguous or unavailable, keep the working plan and
report the source to repair. Avoid selecting a guessed endpoint.

Save activation through the existing plugin registration path.
Uninstall saves deactivation and withdraws active I/O in that operation.
Use the existing stop and restart operations to end the current
subscription and stop dispatch to the adapter. Stop the old running
Worker before committing deactivation if stopping is needed to prevent
it from using the old handle. A restart must recheck current registration
and omit the adapter when it is inactive, even if the service definition
still contains its former endpoint. Leave a previously stopped Worker
stopped. Report a failed stop or restart through the existing service
diagnostic. A failed restart must never restore a running adapter
after deactivation has been saved.

On Windows, plugin uninstall uses the existing scheduled Worker stop
path when the running process can be verified. When a manually started
Worker is still running and its exit cannot be confirmed, return a typed
refusal before removing the plugin registration or its skill. Tell the
user to stop the Worker in the terminal where it was started and show
the same `azami plugin uninstall HERDR_ID` invocation to run afterward.
An unconfirmed scheduled stop also leaves registration unchanged. The
Windows fixture covers a scheduled Worker, a live manual Worker, and
registration retention on an unconfirmed stop.

For endpoint changes on an installed plugin, update the managed
definition through the existing restart path.
Under the current service lock, validate the loaded job and saved
manifest against the old definition, and render the approved plan with
the change limited to that adapter. Stage the new definition and its
matching manifest together. After stopping the verified old job,
replace the pair using existing ownership and safe write helpers, then
load the updated definition and start the Worker. On Linux reload the
unit before starting. On macOS unload the old job and bootstrap the
updated definition. If the update cannot finish, restore the previous
owned pair or use existing recovery. Start only from a matching pair.
A plain install reuses the saved plan. A stopped service applies the
same plan update before its next managed start.

Report **applied** only when the existing authenticated managed Worker
status identifies the running delivery child and its current
incarnation, and the child's report matches the approved effective
endpoint or explicitly confirms that the adapter is absent. Carry that
outcome from the active child through the existing status exchange.
Keep a missing, stale or mismatched report **pending**. A saved
manifest, a process using the same binary, or a reachability probe
cannot confirm application. Test an old live child using the original
endpoint while both old and new endpoints are reachable. Status stays
pending until the replacement child reports the approved endpoint.
For removal, also verify the active subscription closes and the
replacement reports no adapter. Keep the bundled binary, an available
endpoint and stale settings in the Unix and Windows fixtures. Probe the
independent Worker path and assert zero new host subprocesses,
connections and subscriptions after deactivation and restart.

A foreground Worker applies the setting at its next start under the
same invocation settings. Confirm from its own runtime observation
and report pending if confirmation is unavailable. A surviving override
is visible in the result and must be corrected at its source.
Disablement or removal changes only that adapter's plan and
observations. When a restart changes the Worker generation, revalidate
both adapter-backed and independent sources.

Make `docs/getting-started.md` the CLI path for installation, enrollment,
Worker setup and a first Task using verified CLI targets. Move
terminal-specific setup, pane and picker walkthroughs into the plugin's
documentation under `plugins/herdr`. The plugin item supplies its own
getting-started link after successful activation. Update these guides
with the product change so each shows commands supported by that build.

### Separate core role skills from Herdr guidance

Keep `azami-coordinator` and `azami-member` in the core skill assets.
Their guidance must work for a CLI-only session. Cover selecting the
verified acting seat and Team, managing Tasks and Messages, waiting,
reporting and recovery through supported CLI commands. If a command
requires a verified seat, state that prerequisite and direct the
reader to their coordinator when it is absent. Core skills contain
no reference by name to the separate plugin skill. The Herdr plugin
declares one dedicated, explicitly invoked supplement shared by both
roles. It covers the Herdr parts in this audit, including how to use
the picker or interpret a pane-specific diagnostic. Core role
authority remains unchanged when the supplement is present.

The following audit uses the English bundles at `b5b8373e`. Line
numbers refer to the two `SKILL.md` files under
`apps/cli/assets/skills/`.

| Current guidance | Keep or express in the CLI role skill | Move to the Herdr skill |
| --- | --- | --- |
| Coordinator line 10, Team creation from an unseated pane with `@[THIS PANE LABEL]` | Keep the authorized creation workflow, enrolled Worker where required, Formation file, repeatable `--seat` and naming rules. Document the supported CLI entry and verified target form once qualified. Check current help and ask for a valid target when the installed release cannot establish one. | The unseated Herdr source pane, pane-label example, and picker workflow for choosing or confirming the source and destinations. |
| Coordinator line 13 and Member line 12, contacting agents and avoiding pane input | Keep Tasks and Messages as the route for agent coordination. The rule against typing directly into another agent's terminal applies across terminal adapters. | The concrete Herdr pane operations to avoid for agent input and any terminal-specific boundary on allowed UI actions. |
| Coordinator line 15 and Member line 20, resolving one's seat by Team or choosing a pane | Keep `azami member show`, exact Team and Member IDs, checking the Formation and stopping when the acting seat is ambiguous. | How to select the intended Herdr pane and how to recognize a stale or missing pane observation. |
| Coordinator line 17 and Member line 14, Codex `/clear` and Claude forks or `/clear` | Keep the general requirement to reverify the seat after a conversation change. The Claude session-change warning applies to the runtime itself and can stay in provider guidance within the core skill. | The observed Herdr/Codex old-thread behavior, its Delivery consequence and the Herdr-specific `/clear` warning. |
| Coordinator lines 37 and 39–40, replay after restart and Receipt checks | Keep replay by CLI and the distinction between a Task Report and a Delivery Receipt. Apply the Receipt check when a delivery attempt exists. | Explain a pane-specific delivery problem only where Herdr can contribute evidence. |
| Coordinator lines 53–54, a normal prompt in a verified foreground Claude continuation can move a seat | Keep rechecking the current seat with `member show` and following qualified recovery commands. Avoid promising automatic movement in a CLI-only environment until that proof is qualified. | The current Herdr-backed foreground continuation behavior and its prerequisites. The core still owns the proof and movement rules. |
| Coordinator lines 56–59 and 61, rebind and managed Claude restart | Keep validated references, coordinator-only Operator recovery, and the `azami agent create claude` path with its platform, exit, open-Task and unresolved-input conditions. Require the same authorization on either launch path. | Any instructions for locating a replacement pane and the eligibility of a pane opened through the Herdr launcher. |

The rest of the Task, Message, wait, retry and evidence instructions
belong in core. Keep both the explicit-invocation front matter and the
provider policy that prevents implicit invocation. A rollout audit
checks the skill body and its metadata together, including what
`azami skills read` emits. Generic instructions must remain truthful
while any CLI-only seating feature is still unavailable.
Refresh unchanged installed core bundles through the existing explicit
skill update. Keep edited copies under the existing conflict policy
and report that their guidance may still contain the old Herdr steps.

### Declare and reconcile the Herdr skill

[ADR 0006](../../../docs/adr/0006-plugins.md#installation-and-updates)
assigns skill declarations to plugins and makes installation/removal
host responsibilities. Apply its explicit, conflict-preserving core
skill installer policy to this bundled contribution. The dedicated skill lives under `plugins/herdr/skills/<skill-id>/`.
Package its `SKILL.md` and provider policy with the Herdr plugin assets.
The installed plugin payload carries that directory under its own root.
The core skill assets in `apps/cli/assets/skills/` ship separately.
A core-only package carries none of the plugin skill assets.

The Herdr UI manifest describes actions and panes for Herdr. Use
Azami's existing bundled `Plugin` registration to declare a
`SkillBundle` through the public contract. The descriptor supplies
the plugin-owned skill ID, Markdown and provider policy bytes from
the packaged plugin directory. The plugin resolves those assets
relative to its verified package root; it cannot choose an agent
installation path or write into one. Apply the installer only to
validated paths and names through the existing core ownership checks.

The core `skills read/install/status/uninstall` selection and
`apps/cli/assets/skill-revisions.txt` cover the core bundles only.
The generic installer receives the plugin's name and bytes as
operation data. Its code contains neither the plugin skill name nor
its contents. Compute the current revision from the supplied files
and record the normal per-destination `.azami-owned.json` on
publication. Keep any packaged revision metadata with the plugin
payload. Reuse agent discovery, provider preferences, duplicate
checks, locking, staging and revision verification. The installer
keeps old backups when it cannot verify a shipped revision for the
selected plugin. Check the declared name against the core and other
bundled names. Use the existing uninstall ownership checks against
the selected plugin bundle. Keep startup and version probes read-only.

- Use the explicit plugin install step in the setup flow above.
  Preflight the selected agent destinations. Once the existing Herdr
  status probe confirms the expected bundled registration is enabled,
  install the declared skill through the shared installer. A disabled
  registration leaves the supplement absent.
- Use plugin uninstall through the same Azami integration.
  After the managed registration is removed,
  apply the existing uninstall operation to the plugin's declared
  skill for all recorded provider destinations in the supported roots.
  Capture the descriptor before removing the package, and keep the
  payload available until skill cleanup completes. Move verified owned
  files out of discovery into the existing backup
  location. Keep edited or unowned files and report conflicts with
  the remaining path. Core role skills and local preferences are
  outside the plugin's ownership.
- Herdr registration and skill files have separate transactions.
  Report partial effects when the second step fails. Retrying a
  confirmed operation converges on the verified activation state
  and reuses the same files and ownership checks. If Herdr status is
  unavailable, report it and preserve the files. A direct Herdr
  link/disable performed outside Azami has no hook in the current
  installer. Reconcile it at the next explicit Azami management
  operation after verifying the state. Full synchronous handling of
  changes made outside Azami would require a Herdr lifecycle
  notification and is outside this extraction.

### Prove a CLI-owned seat

Reuse the connected, enrolled Worker and existing operator authorization,
placement record, revision, connection generation and final Node gate.
The Azami launcher already owns the provider child and conversation.
Reuse its private owner and tool channels, OS peer authentication,
process birth and executable identity, ancestor and lifetime checks,
and its initial handshake and revocation. These checks establish who
is connected to the launch. Today Herdr also proves that the owner
chain is foreground in the particular terminal instance and pane.
The private channel alone does not supply that assertion, and
`HERDR_PANE_ID`, a native session string, a PID or a CLI selector is
never proof of the caller.

**Decision (2026-12-20): a CLI-owned seat is valid only while its
launch is verified in the foreground of the terminal.** This applies
equally to the coordinator and Members, including the unseated
creation caller. Leave this route unavailable on an operating system
where the Worker cannot verify foreground ownership. For the first
Herdr-free route, qualify only a launch Azami owns. Have
the enrolled Worker publish an opaque target for that launch after the
local handshake and OS process checks. An authorized CLI seating
operation selects that target and pins its revision. Member CLI calls
need a local channel that binds that particular invocation to the live
owner or authorized descendant and the fixed placement. Keep the
credentials in the Worker. Do not pass reusable seat or Worker tokens
in arguments or environment, or silently exchange Operator authority
for a Member operation. Check the owner, provider/tool or caller
incarnation, placement and current Worker generation again at the
existing operation boundaries. Owner or tool EOF, replacement, loss
of verified foreground or a generation change invalidates the
observation and buffered protected results. An uncertain submitted
Result keeps its existing Command ID for reconciliation.

The missing inputs are an authentic terminal incarnation and a check
that the owned process is current in that terminal, plus a proof for a
standalone CLI subprocess rather than just the existing two MCP
tools. A Unix implementation can investigate pinning the controlling
terminal and checking its foreground process group together with
process birth, ancestry and a private channel. Qualify terminal
replacement, background processes and caller lineage under the actual
launcher. A Windows implementation must independently establish the
console or pseudoconsole attachment and foreground guarantee, with
the existing logon, process handle and named-pipe checks. Unix
observations are insufficient to promise Windows parity. Keep Member
operations unavailable on a platform where the needed proof cannot
be established. Arbitrarily launched stock claude/codex shells lack
the owner handshake and are outside this initial route.

Private process and channel proof alone would allow a backgrounded
owner to keep the seat. Foreground loss revokes CLI-owned authority
at the existing admission and response boundaries. A separately
enrolled Operator and an unseated conversation retain their existing
capabilities.

### Seat the coordinator through the verified CLI

Today `check_owned_coordinator` in
`apps/server/src/run_commands.rs` rejects owned coordinator seating,
and the [owned session design](../own-member-sessions/design.md#two-member-operations)
keeps that role outside its two-tool MCP scope. Among owned targets,
permit coordinator seating only through the verified CLI-owned path. The Worker can
advertise an unseated target after the launch and foreground proof
are current on the enrolled connection, before any Team exists.
Advertisement has no acting authority. Preserve the enrolled unseated
creation path in the [CLI conventions](../../../docs/conventions/cli.md)
and the scope of [ADR 0011](../../../docs/adr/0011-seated-run-authority.md).
The CLI obtains its current launch from the local Worker before it lists
eligible vacant targets or creates a new Team. The Server checks the
enrolled Worker and the current observation for that launch. Use the
saved enrollment origin and existing enrolled creation,
vacancy and Command ID reconciliation paths. The caller supplies no
Operator credential or additional approval.

The only change to the source evidence is that the Worker verifies the
owned launch, foreground and calling process instead of verifying an
adapter-backed terminal target. The invocation's own verified launch
must take the coordinator Role. Every other initial seat must be vacant
and pass the existing eligibility and revision checks. Check the
current launch, Worker generation and seating revisions at the existing
write boundary and Node gate. The creation actor remains the enrolled
Worker; the source is scoped to creation and lookup of its original
Command ID. It grants no access to existing Teams, Worker revocation
or Ledger administration. Preserve explicit Operator creation as a
separate existing entry point.

On Unix, the launch registers the stable controlling-terminal target
through the same private Worker channel as the owned tools. The Worker
matches the kernel peer to the native launcher and relates the CLI
caller to its live provider process. It publishes the owned observation
independently of any terminal adapter. The existing preparation carries
the current Worker generation and uses the existing owned commit fence.
The tool channel still supplies its restricted actor selection.

Each subsequent CLI invocation proves its caller through the native
launch channel and uses the existing Server, Team, role, placement
and revision checks. The coordinator uses the same proof of
foreground, caller and placement as the Member. Keep the current
authorization for Task creation, Report reads and close, without a
separate credential or Operator substitution. The launch-scoped MCP
remains limited to the existing assigned Task list and Result and
cannot select or act as the coordinator. Fail closed with the typed
eligibility or binding error when the proof is absent, including
platforms without a qualified foreground check.

Run one real CLI acceptance on each qualified Linux/macOS setup, with
the plugin excluded, an enrolled Worker, a disposable Server, two
independent ordinary terminals and a scripted Codex provider. Use a
Formation with coordinator role `lead` and Member role `reviewer`.
Start with the recorded Worker enrollment and no Operator credential
or bearer in the fixture's CLI configuration, environment or process
tree. The scripted provider runs the actual CLI commands as verified
descendants of the appropriate foreground launch, without model calls
or direct RPCs. `azami pane list` marks the invoking launch
in human output as `(current launch)` and its JSON item with
`is_self: true`. Derive the marker from caller proof for the current
launch and match it to exactly one current target in the existing
list response. Leave the marker absent if that match cannot be
proved. The JSON item's opaque `target_id` is a selection reference
only. The fixture requires a unique self match in each invocation,
reads `LEAD_TARGET` and `REVIEWER_TARGET` from those two items and
passes the reviewer's value to lead. `TASK_ID` is returned by Task
creation.

| Process | Command or action |
| --- | --- |
| Lead terminal | `azami agent create codex` and keep the verified launch foreground. |
| Reviewer terminal | `azami agent create codex` and keep the verified launch foreground. |
| Verified unseated reviewer descendant | `azami --json pane list`; take `target_id` from the unique `is_self: true` row and pass it to lead as `REVIEWER_TARGET`. |
| Verified unseated lead descendant | `azami --json pane list`; take `LEAD_TARGET` from its own unique `is_self: true` row and verify the separately supplied `REVIEWER_TARGET` is still listed as eligible and vacant. |
| Same verified unseated lead descendant | `azami team create first-review --formation formation.toml --seat "lead=lead@${LEAD_TARGET}" --seat "reviewer=reviewer@${REVIEWER_TARGET}"` creates the Team, seats its own launch as coordinator and seats the vacant reviewer through the enrolled creation transaction. |
| Verified lead descendant | `azami member show --team first-review` and verify the coordinator placement. |
| Verified reviewer descendant | `azami member show --team first-review` and verify the Member placement. |
| Verified lead descendant | `azami --json task create --team first-review reviewer --summary "Return the sum of 2 and 2" --acceptance "The Result gives the sum"` and retain the Task ID. |
| Verified reviewer descendant | `azami --json task list --team first-review` and verify assignment of that Task. |
| Verified reviewer descendant | `printf '%s\n' 'The sum is 4.' \| azami task write --team first-review "$TASK_ID" --kind result` reads the Result from standard input. |
| Verified lead descendant | `azami task read "$TASK_ID" --team first-review` and verify the Result body. |
| Verified lead descendant | `azami task close "$TASK_ID" --team first-review` and verify the Task is closed. |

Before successful creation, while both targets are still vacant, invoke
the same CLI command from a separate shell outside the owned launch.
Verify that the invocation fails and leaves the Ledger unchanged. This
exercises local caller discovery. The Server trusts the enrolled Worker
credential within the OS-user boundary in [ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md)
and checks the live observation, placement and revision. Also reject a different coordinator target or
an occupied participant in initial seating. A stale launch, another
Team or placement, and an MCP attempt to act as coordinator each fail
without a new Ledger effect.
Qualify Windows independently before enabling the same CLI authority
there. For now, `azami agent create claude` can launch and supervise a
local interactive conversation on supported Unix. Without the adapter
its managed seat relay cannot prove the terminal context. This design
keeps it unseated in that environment: no CLI seat, managed seat
restart or attachment recovery until its native foreground, caller
and conversation continuity are independently qualified. Existing
qualified adapter-backed Claude workflows keep their current behavior.

### OS process and channel ownership

The adapter authenticates its own terminal endpoint and observes which
process is foreground in a pane. Azami verifies that this process
matches its pinned OS process or fresh native observation, including
the terminal incarnation, before it derives seat or ownership evidence.
Keep the existing trust for enabled in-process adapters. An adapter
observation alone grants no Server authority.

- On Linux, keep Unix peer credentials, UID, process start/ancestry and
  executable identity checks in Azami's native implementation. On
  macOS, keep the corresponding peer PID/UID and BSD process-start
  observation and image checks. The adapter's OS code can authenticate
  the Herdr socket peer for its own terminal observations. Correlate
  both sides using the verified process incarnation before publishing.
- On Windows, keep Azami's local named pipe, peer PID, pinned process
  handle, birth time, image, SID and logon authentication comparison in
  the native implementation. Herdr still authenticates the terminal
  endpoint and supplies fresh `pane.process_info` facts. Preserve the
  current liveness, ancestry, deadline, reply correlation and local pipe
  access restrictions.
- Keep the owned relay ACK boundary, stream ownership, cancellation and
  EOF handling in the core-owned supervisor. Preserve the fresh
  handshake, current provider image and same-process checks before
  publication, the registry's no-reuse rule, and the rechecks before
  Prepare/Execute and response release. Withdrawal cancels local work
  and closes the tool stream. Worker reconnection cannot republish the
  old launch in a new generation. Keep the Server's existing
  ordering of withdrawal, protected response release and commit.
  Claude clear/resume, repeated IDs and same-ID compaction continue to
  follow their own verified lifecycle and existing delayed Receipt rules.

Use the executable's existing native launcher/relay modules for
private channels and local supervision, and the existing
`apps/worker` native modules for observation and Delivery policy.
Move shared predicates into the existing native owner that can serve
both consumers through their current dependency. Keeping the verifier
inside Herdr behind an ownership-shaped trait would reduce the first
diff, but would leave terminal adapters responsible for agent semantics
and make a second adapter reimplement them. Use the terminal-facts
boundary. No additional crate or service is needed.

## Migration and verification

The [implementation tasks](tasks.md) assign these release steps to
independently verifiable branches.

Transfer existing tests with their behavior. Compare the same
observable outcome before and after each move. In particular, use the
existing Worker observation and reconnect fixtures as the initial parity
checks, then exercise the normal launch and Delivery entry points.
Compare typed refusals, absence of input on refused paths, and unchanged
Ledger state where the operation is rejected. The extraction checks and the Herdr-free behavior checks are future verification.

### Prerequisite for enabling automatic Delivery

| Change | Verification |
| --- | --- |
| Give the owned Delivery route a narrow core interface to the current verified launch and its revocation. Reuse the existing native owner, Worker generation, Server gate and typed Bind evidence. A temporary private adapter supplies the existing terminal facts through composition. Maintain one source of proof and the existing write boundary. | Exercise launch verification, the first reconnect snapshot and revocation during admission and response release. Check typed refusal without input or a new Ledger effect. Verify that the Delivery caller depends only on core evidence. |

Connect the route through the core-owned provider connection and run
the [automatic Delivery design](../deliver-tasks-to-owned-codex/design.md)
qualification before stock retirement. Keep console and model turns,
authorization, admission and correlated turn-start Receipts ordered on
the core-owned provider connection. Verify no input before admission or
duplicate input on a lost reply, refusal on withdrawal, expiry or
ineligible ownership, reconciliation using the original identity, and
existing eligible routes on mixed Nodes. If the route needs a concrete
terminal adapter, has multiple sources of launch proof or misses
withdrawal at admission, complete that part of the extraction first.

### Must be complete before releasing v0.0.3

The remaining work can proceed in small changes alongside automatic
Delivery. Complete all rows and verify the end state before release.

| Order | Change | Verification |
| --- | --- | --- |
| 1. Complete the owned-launch extraction | Move the remaining private rendezvous, OS verification and launch registry to the existing native Azami owners. Remove the temporary adapter as its consumers migrate. Once the Delivery prerequisite is in place, this move can proceed alongside Delivery qualification. | Reuse Linux/macOS foreground and managed fixtures and the Windows standard-user foreground/pipe fixture. Check handshake and MCP tools, wrong peer or image, mismatched terminal or logon, PID reuse, dead owner/tool channel, relay cancellation and SQLite/PostgreSQL gate parity. An absent host cannot produce a host-backed launch. |
| 2. Move Claude observation and hooks | Move Claude-specific observation, clear history, reconnect, native socket resolution and hook verification into the native Worker. Remove the provider-specific public methods once their consumers have moved. Keep the currently shipping CLI and Worker generation behavior while making this move. | Reuse reconnect and Claude attachment fixtures for clear/resume, duplicate or delayed hooks, A-to-B-to-A, compact, ambiguous panes and unknown proof. Check old Member authority invalidation, current-matching delayed Receipt recording once, exact-target guarded submission, typed failures and explicit manual recovery on both applicable backends. |
| 3. Extract optional integration setup | Move picker presentation, registration, adapter connection settings and the declared skill into the plugin. Keep service planning, supervision and status in core. | Exercise explicit confirmation, absent and skipped contributions, and general `--yes` with no activation. Verify apply and restart, including a stale Worker report and a saved endpoint with the plugin disabled. Verify bundled skill installation, disable and removal with local edits preserved. |
| 4. Cut over public surfaces | Ship neutral target inventory, wire, diagnostics and configuration. Move Herdr-specific help, docs, defaults and skill references with each affected surface. | Check the new command, structured errors and JSON and verify that the retired command is unavailable. Check Command ID lookup on the fresh Ledger and that core setup and skills work by themselves. |
| 5. Enforce the end state | Require the vocabulary check and the plugin-excluded build at the existing workspace gate. | Run the full standalone coordinator and Member workflow with Worker enrollment only. Verify unseated creation and rejection of an unverified caller. Withdraw and restore a bundled adapter without disturbing an independent seat, and run the bundled input and Receipt fixtures. Demonstrate that a branded identifier outside composition fails the check. |

Move each data producer with its consumers. Preserve time budgets,
ordering and wire IDs where their semantics remain the same. Keep one
source of live authority, with verified identity and revision as the
preconditions for a write.

## Boundary checks and replacement

Keep `DEPENDENCY_RULES` for workspace edges, including development,
optional and platform-specific dependencies. Add a content check to
the existing workspace check. At the end state, reject the
case-insensitive substring `herdr` in core paths and authored
content, including qualified imports and re-exports, comments,
diagnostic IDs, locale resources, CLI help and JSON fields, config
and environment keys, templates, core skills, and current core docs
and setup materials. Scan tracked core test sources and golden
output as well. Move adapter-specific fixtures into plugin or
composition integration tests. The only exemption on the core side
is the single composition boundary with its concrete dependency
declaration and wiring. Scope the check to core-owned surfaces;
the plugin's own docs and historical records are separate. The
allowance is for the boundary's exact files, with no per-line
suppressions or directory-wide exceptions for native core callers.

Keep the report informational for the unmigrated slices during
extraction. Make each completed slice fail on introduction or
reintroduction of the term, then require the full check when the
last migration slices land. Use a separate command-surface fixture
for the plugin-free build to reject pane-only commands, config,
user-facing field names and assumptions in the core workflow.
The fixture tests core-authored data; user-supplied labels remain
opaque and are displayed safely.

### Build and run with the plugin excluded

An environment-only test leaves the adapter in the executable. Add an
explicit build configuration that excludes it entirely. At the
audited revision, `apps/azami/Cargo.toml` links
`azami-plugin-herdr` unconditionally and native Windows channel types
come from that crate. Make the adapter an optional dependency enabled
by default for the existing distribution, and gate the composition
module's imports, optional registrations and bundled UI assets on that
feature after the native pieces have moved. A default build keeps
the installed Herdr integration and manifest checks.

As a planned check, build the product entry point with
`cargo build --locked -p azami --no-default-features` once the optional
feature exists. Inspect the resolved graph to ensure it contains no
`azami-plugin-herdr`. Run the built CLI in a fresh environment without
a Herdr binary, socket, context variables or manifest. Check help,
enrollment, Operator commands, Worker start/status and a normal
unseated Codex launch first. After the separately qualified CLI-owned
seat path is enabled, add a loopback Server and a scripted provider.
Run the complete coordinator and Member CLI workflow above. Also
exercise Message read and write and wait through the real CLI. Exercise sibling invocation,
backgrounded owner, wrong terminal/incarnation, Worker replacement
and unavailable plugin branches. The rejection cases must retain
typed diagnostics and preserve Ledger state. Run the normal bundled
build and its Herdr-specific fixtures separately to preserve bundled
coverage. These checks are planned.

To replace Herdr, implement pane inventory, foreground and incarnation
queries, guarded terminal operations, and installation/presentation hooks
for the other terminal. Keep the Worker service lifecycle in core. Select that implementation in composition and
qualify the required evidence and input capabilities on each OS. The
existing native provider, MCP, Worker observation publisher, seat and
Delivery code remain reusable. A terminal that cannot prove foreground
ownership or enforce a guarded action offers only the capabilities it
can verify. Durable Team, seat, Result and Receipt formats remain
terminal-independent.

## Resolve the target once per foreground conversation

The Worker compares native and adapter observations by foreground process
start identity and conversation. It keeps the first adopted target and
window ID independent of seats. An exactly matching adapter contributes
its display label and a current correspondence to the adopted target.

The adopted address and its terminal leader survive observation gaps.
Missing or conflicting evidence withdraws the usable session until
verification resumes. A verified terminal closure or a completed
leader generation ends the choice. The existing pin stores the
address across Worker replacement.

The observation sequence test covers a Claude relaunch in the adopted
adapter window while the native view is absent, followed by an adapter
restart. When both views verify the replacement conversation, the
original address and adapter lookup must resolve to that conversation.

The CLI and picker query the current local Worker for that correspondence
over its existing same-user socket. The picker uses it for the source,
rows and selection rechecks. Existing placement, foreground and delivery
checks continue using the adopted target and conversation. An unavailable
source observation takes precedence over a concurrent read deadline.
