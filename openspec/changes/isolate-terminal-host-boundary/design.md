# Design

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
Rust contract and keeps external plugin compatibility separate. The
existing Claude and owned-launch methods extend the meaning of that
contract beyond terminal services. [ADR 0008](../../../docs/adr/0008-separate-formation-from-integration.md)
separates Formation from Integration. This extraction preserves that
division and introduces no new Formation or Integration policy.
[ADR 0017](../../../docs/adr/0017-own-member-sessions.md) gives Herdr
presentation, the foreground Azami process ownership of the provider and
conversation, the Worker publication of verified launch evidence, and
the Server control of placement. The current Herdr launch registry
implements part of the latter two local responsibilities.

## Goals and scope

Use one ownership question for each capability. Should it work when
Herdr is absent? If it should, Azami owns the behavior and a CLI entry
point or a CLI-owned service can use it without the plugin. If the
feature requires Herdr itself, its implementation belongs in the
plugin. The executable selects and wires bundled services at one
composition boundary. The native agent, Worker and Server each retain
their current role. The hook runtime in `packages/core` keeps its
existing responsibility.

The source extraction preserves the current CLI, wire and Ledger
behavior. The Herdr-free Member workflow is the target that exposes
misplaced dependencies. Enabling a new way to verify and use a Member
seat requires a separate behavior change and qualification. Existing
deployments retain their current checks while that work is pending.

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
| Setup and service integration | Herdr executable and manifest discovery, registration and enablement, provider socket selection and readiness probe | Core owns enrollment, service planning and supervision, user approval and common diagnostics. |
| Agent guidance | Declare and supply a dedicated Herdr skill with pane workflow and terminal-specific caveats | Core owns CLI role guidance and performs managed installation and removal using the plugin's declaration. |

## Herdr-free CLI workflow

This is a source review on Linux and macOS unless otherwise stated.
The Windows owned tools take a separate launcher/Worker path; ordinary
Member CLI branches guarded by `cfg(unix)` need their own qualification.
The enrolled foreground Worker already has a no-Herdr fixture that
starts the Worker and observes an empty picker.

| Operation | Current Herdr-free behavior and stopping point | Desired CLI behavior |
| --- | --- | --- |
| Seat a Member with `azami member add` | The CLI normalizes the action to internal `RunSubcommand::Seat`. An Operator invocation does not need a local pane; `formation.rs::seat_run` still resolves a target from the Server's picker observations and applies a revision-bound plan. A remote qualified pane can be seated from a plain shell, but a local Herdr-free Worker contributes no seatable target. The Member-authorized path needs its own local binding as well. | An eligible CLI-owned launch supplies a current selectable target. The authorized seating operation binds that precise launch; selecting a name or process never creates authority. |
| Read Tasks with `task list` or `task read` | `run_scoped_read` enters `formation_entry::contexts`; the report read uses `dispatch_single_task`. Both reach `prepare_entry`, whose `MemberConfiguration::capture` requires `HERDR_PANE_ID` before RPC. `observe_member_connection` then queries the live Herdr binding. | Read the authorized Member's Tasks and Reports under the CLI-owned placement. |
| Create a Task with `task create` | `dispatch_single_task` prepares the creation under the same local binding and enrolled Worker. A recipient selector does not supply the caller's proof. | Use the same coordinator authority and recipient checks from a verified CLI-owned seat. |
| Read a Message with `message read` | `team_messages::shared_read` uses the Member read in `formation_entry` and the same local Member preparation. | Read only the Messages available to that placement under the existing privacy rules. |
| Write a Message with `message write` | Member writes use `formation_entry::send_message` and Member preparation. Unix Operator announcements take the separate saved-credential path through `operator_message`; that route cannot stand in for Member authority. | Send under the verified Member identity, preserving audience, content and retry checks. Retain the separate Operator command. |
| Wait with `task wait` | `formation_entry::wait_reader` opens and renews the reader through Member Prepare. Flags and checkpoints cannot supply its missing local proof. | Open or resume a wait with the same deadline, task selection, placement and scope checks. |
| Return a Result with `task write --kind result` | `dispatch_single_task` prepares the Result using the same local Member binding and sends the original Command ID. Codex's owned MCP can also return a Result after its launch has qualified. | Submit and reconcile the Result under the verified CLI-owned placement. Preserve same-Command-ID recovery and reject writes after loss of authority. |
| Run `azami agent run codex` | `owned_codex::run` can start its local console and App Server. `owned_mcp::Launch::for_supported_worker` returns no Member launch without `HERDR_PANE_ID`. With a Team selected, `from_environment` returns `NotConnected` and `run` reports an owned Worker verification error. With no selection, the console runs without Member tools. | Launch the conversation in a normal terminal and make it seatable once the core establishes its local proof. An ordinary unseated launch retains its CLI behavior. |

## Decisions

### Public terminal facts and actions

Keep the public contract in `packages/plugin`. Evolve the existing
`WorkerHost` and its observation types in place. The following is a
shape for the boundary, using illustrative names for the new fields.
It does not require a separate trait for each operation.

```rust
struct ForegroundProcess {
    terminal: TerminalInstance,
    pane: TargetId,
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
        pane: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<ForegroundProcess>, HostUnavailable>>;
    fn submit<'a>(&'a self, request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome>;
}
```

`TerminalInstance` identifies the observed live terminal incarnation.
It changes on replacement even when the path and pane ID are reused.
`ProcessBirth` is an opaque equality key from an OS process observation.
A PID by itself cannot establish continuity. Preserve pane upserts,
removals and the subscription's explicit gap/disconnect outcome. A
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
authorization gate. The [seat reconnect design](../reconnect-member-seat/design.md)
retains its predecessor proof and recovery rules.

The companion [owned Delivery design](../deliver-tasks-to-owned-codex/design.md)
places opaque recorded Bind evidence in Formation as
`NativeHook { session_id, token_digest, native_session_id }` or
`Owned { session_id, revision_digest }`. It places construction and
interpretation of external owned session IDs in `packages/protocol`,
re-exported by the client for the Worker and CLI. The Server adapts the
existing Bind fields after live placement is verified. The Ledger codec
preserves the existing fields and versions. Reuse those types at those
boundaries. The plugin deals only in terminal facts and its own opaque
operation tokens. This extraction needs neither another evidence enum
nor another wire representation.

### Herdr UI and service integration contracts

The existing `Plugin` and `HookRegistry` expose Server-start hooks.
`WorkerProvider` and `WorkerHost` expose activation, observations and
submission. They do not supply the popup's configured read and seating
operations, setup installation steps, or the Worker service's provider
probe and plan contribution. Moving all of `herdr_picker/create.rs` into
the plugin as written would import the CLI/client or copy its authority
logic, contrary to the workspace boundary.

Introduce the following small host interfaces only when a caller moves.
Keep their DTOs independent of CLI, wire, Ledger and concrete adapter
types. The executable supplies the implementations.

| Missing contract | Minimum shape and ownership |
| --- | --- |
| Popup operations | Supply sanitized settings and inventories, a Team creation preview, confirmation of the exact reviewed draft, and lookup by the original Command ID through a scoped handle. The existing core CLI/Member path captures the authorized actor, verifies the source and targets, and builds the RPCs. The popup renders values and selects targets. It receives neither credentials nor a general RPC or command runner. |
| Optional setup contribution | A discover/inspect operation and an apply operation for a reviewed step, with structured outcome and retry guidance. The Herdr implementation locates its manifest, invokes Herdr and handles its own settings and diagnostics. Core controls selection, confirmation, enrollment and common output. |
| Optional service provider contribution | A resolved provider selection and a readiness check for that selection. Let Herdr interpret its socket environment and precedence, validate its invoking pane and report status, and let the service manager retain the approved plan, private paths and lifecycle. If no adapter is selected, the plan has no terminal endpoint and the service can still run with core capabilities. |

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
| Coordinator lines 56–59 and 61, rebind and managed Claude restart | Keep validated references, coordinator-only Operator recovery, and the `azami agent run claude` path with its platform, exit, open-Task and unresolved-input conditions. Require the same authorization on either launch path. | Any instructions for locating a replacement pane and the eligibility of a pane opened through the Herdr launcher. |

The rest of the Task, Message, wait, retry and evidence instructions
belong in core. Keep both the explicit-invocation front matter and the
provider policy that prevents implicit invocation. A rollout audit
checks the skill body and its metadata together, including what
`azami skills show` emits. Generic instructions must remain truthful
while any CLI-only seating feature is still unavailable.
Refresh unchanged installed core bundles through the existing explicit
skill update. Keep edited copies under the existing conflict policy
and report that their guidance may still contain the old Herdr steps.

### Declare and reconcile the Herdr skill

[ADR 0006](../../../docs/adr/0006-plugins.md#installation-and-updates)
assigns skill declarations to plugins and makes installation/removal
host responsibilities. Apply its explicit, conflict-preserving core
skill installer policy to this bundled contribution. The existing
Herdr UI manifest describes actions and panes for Herdr. Keep the
skill declaration on Azami's existing bundled `Plugin` registration,
through a small optional bundle descriptor alongside its public
services. Supply a stable unique skill name and the bundled
`SKILL.md` and provider policy asset. The plugin supplies no install
paths and does no filesystem mutation. This requires no new plugin
registry, custom manifest understood by Herdr or third-party loader.

The core skill installer currently enumerates a fixed pair of
bundles. Let it take a set of validated bundles for the operation.
The core `skills show/install/status/uninstall` role commands keep
their existing selection. The Herdr lifecycle passes its own
descriptor and reuses agent discovery, provider destination selection,
duplicate and Codex disable preferences, preflight and locking, staged
publication, revision checks, and `.azami-owned.json` records. Use the
existing revision generator for the declared assets so upgrades and
retention use the same history. Validate the declared name against
the core and other bundled names. The existing ownership record can
keep its format for this bundled case because the published skill name
is unique and checked against that declaration before touching its
destination. Keep the release's explicit installation behavior and
leave startup and version probes read-only.

- Use the existing Azami setup selection and Herdr link/enable step.
  Preflight the selected agent destinations and approve the changes
  with the existing interactive setup flow. An explicit noninteractive
  enable has equivalent selected scope. Once the already supported
  Herdr status probe confirms the expected bundled registration is
  enabled, install the declared skill through the shared installer.
  A disabled registration, including the default noninteractive link,
  leaves the supplement absent.
- Add a narrow explicit disable/remove path through the same Azami
  integration step. After Herdr confirms disablement or removal,
  apply the existing uninstall operation to the plugin's declared
  skill for all recorded provider destinations in the supported roots.
  Move verified owned files out of discovery into the existing backup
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

For the first Herdr-free route, qualify only a launch Azami owns. Have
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

An alternative could authorize a launch solely from its private
process/channel proof and explicitly drop the terminal-foreground
requirement. That would let a backgrounded launch retain authority
while the old Herdr path would revoke it. Reject that trade-off for
this design. Do not add a user-selectable bypass. An unseated
conversation or a separately enrolled Operator retains its existing
capabilities while a Member proof is unavailable.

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

Transfer existing tests with their behavior. Compare the same
observable outcome before and after each move. In particular, use the
existing Worker observation and reconnect fixtures as the initial parity
checks, then exercise the normal launch and Delivery entry points.
Compare typed refusals, absence of input on refused paths, and unchanged
Ledger state where the operation is rejected. The extraction checks and the Herdr-free behavior checks are future verification.

| Order | Change | Verification |
| --- | --- | --- |
| 1. Before connecting automatic Task Delivery | Extract the common foreground query and move owned rendezvous, OS verification, launch registry and verifier out of Herdr. Inject the host through composition. Attach verified launches to the existing Worker report inside Azami. Move only the owned launcher, MCP and Worker call sites needed for this connection. Preserve stock Codex rollout policy. | Existing Linux and macOS foreground and managed fixtures and the Windows standard-user foreground/pipe fixture. Check initial handshake and MCP tools, wrong peer or image, mismatched pane or logon, PID reuse, dead owner/tool channel, old generation in the first reconnect snapshot, Prepare/Execute and response release after loss. Check cancellation of the relay and unchanged Server gate outcomes on SQLite and PostgreSQL. Use an empty host fixture to confirm that missing terminal facts cannot produce a Herdr-backed launch. |
| 2. Connect Delivery through the qualified owned route | Land the owned boundary alongside current Delivery work before enabling the route. Keep the new Delivery policy on the core-owned provider connection. Order console/model turns, authorization, admission and the correlated turn-start Receipt there. Terminal presentation continues through its host contract. Follow the [automatic Delivery design](../deliver-tasks-to-owned-codex/design.md) for capability negotiation, qualification and stock retirement. | Verify no input before admission, no duplicate input on lost reply, refusal on withdrawal, expired lease or ineligible owner, reconciliation using the original identity, and the existing eligible routes on a mixed Node. Run that change's platform and workflow gates before retirement. |
| 3. After the owned route is connected | Move Claude-specific observation, clear history, reconnect, native socket resolution and hook verification into the native Worker. Remove the provider-specific public methods once their consumers have moved. Keep the currently shipping CLI and Worker generation behavior while making this move. | Reuse reconnect and Claude attachment fixtures for clear/resume, duplicate or delayed hooks, A-to-B-to-A, compact, ambiguous panes and unknown proof. Check old Member authority invalidation, current-matching delayed Receipt recording once, exact-target guarded submission, typed failures and explicit manual recovery on both applicable backends. |
| 4. Finish composition cleanup | Move remaining Herdr naming, picker actions, setup, service-specific configuration and the declared skill to the plugin and composition boundary. Remove transitional helpers and the provider-neutral callers' concrete imports. | Exercise setup and manifest lookup, picker actions and shutdown for Herdr. Verify that a disabled link installs no supplement, enable installs it for selected agents, remove takes only verified owned files out of discovery, and retries, edited files, disabled provider preferences and direct Herdr changes follow the same rules. Check that the core skills still work without Herdr and contain no plugin skill name. |

Move each data producer with its consumer or keep a one-step private
conversion at composition during migration. Do not add a second source
of live authority. Leave existing time budgets, ordering and wire IDs
in place. A fallback to display text would change security and release
behavior.

## Dependency checks and replacement

Keep the existing `DEPENDENCY_RULES` checks for all target, optional
and development edges. They already enforce the Herdr-to-plugin and
Worker-to-public-contract direction. The executable has an unrestricted
row and the checker cannot see module-level imports or domain knowledge
embedded in a public trait. After conversion, add a narrow check in the
existing workspace checks for concrete `azami_plugin_herdr` paths in
non-composition production modules of the executable. Include qualified
paths and re-exports in the check. Keep the composition exports typed as
public terminal handles or callbacks. Review public contract changes for
agent, Server and Ledger semantics. The terminal fixture in stage 4
checks substitution at the actual native workflow entry point.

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
Exercise seating, Task read and create, Message read and write, wait,
Result and closure through the real CLI. Exercise sibling invocation,
backgrounded owner, wrong terminal/incarnation, Worker replacement
and unavailable plugin branches. The rejection cases must retain
typed diagnostics and preserve Ledger state. Run the normal bundled
build and its Herdr-specific fixtures separately to preserve bundled
coverage. These checks are planned.

To replace Herdr, implement pane inventory, foreground and incarnation
queries, guarded terminal operations, and installation/presentation hooks
for the other terminal. Select that implementation in composition and
qualify the required evidence and input capabilities on each OS. The
existing native provider, MCP, Worker observation publisher, seat and
Delivery code remain reusable. A terminal that cannot prove foreground
ownership or enforce a guarded action offers only the capabilities it
can verify. Durable Team, seat, Result and Receipt formats remain
terminal-independent.
