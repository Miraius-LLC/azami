# Design

## Context

The CLI inventory found duplicate selectors in the clap tree and
normalization, stale code-enrollment advice in both product catalogs, and
an old-peer negotiation branch in shared Formation entry. Current
`target list` also has an authorized unseated native path. Removing its
command without moving that path would break first seating.

## Goals / Non-Goals

- Use the smaller parser, guide, generated command, and completion surface
  in the same commit. Matching builds are the only deployment combination.
- Preserve canonical Ledger IDs, seat and audience authority, the Command
  ID reconciliation path, and matching-version non-Unix behavior.
- Leave Operator commands, `--operator`, credentials, and RPC policy to
  the separate Operator change. Only update the Node ID diagnostic.
- Keep `hook-receipt`, `worker forget`, and
  same-Node `worker join --replace`.
- The separate Herdr picker migration owns the popup, its command, and
  its integration. Leave `herdr-picker-popup` and `herdr_picker` outside
  this change.
  Keep frozen upgrade evidence, old-command rejection tests that protect
  the current boundary, and current Ledger readers.

## Decisions

### Proposed syntax for naming review

Confirm new and renamed commands against the shared CLI verb conventions
before changing the parser. The spellings below are proposals until that
review settles them.

| Intent | Current syntax after the cut |
| --- | --- |
| Read, write, or wait for a Task | `task read [TASK]`, `task write [TASK]`, `task wait [TASK ...]`. Acting scope stays `--team`. |
| Create, close, or cancel a Task | `task create MEMBER`, `task close TASK`, `task cancel TASK`. |
| Add, delete, move, or show Members | `member add ROLE@LABEL ...`, `member delete MEMBER ...`, `member move MEMBER [PANE]`, `member show [MEMBER]`. Keep distinct creation of a role through `--new-role`. |
| Select the Team being listed, shown, or changed | `member list [TEAM]`, `team show [TEAM]`, `team rename TEAM-ID`, `team close TEAM-ID`. The rename destination still uses `--name`. |
| Select a source Team while creating a Team | `team create NAME --team SOURCE`. The source differs from the positional name. |
| Address or reconcile a Message | `message write member SELECTOR`, `message write coordinator`, `message write TEAM`, `message write @all-coordinators`. Preserve the separate read-only `message write --command-id ID` invocation and its explicit scope. |
| Read sent Messages | `message list [--undelivered]`. |
| Discover panes and seating targets | `pane list`; use the Node selector and preserve the existing scope. |
| Register a Node or replace its credential | `node add SERVER` or `node add SERVER --replace`. |

Delete both target inputs when one is a hidden copy of the other. Strip
the retired Team seating subcommand and explicit acting-Member flag plumbing while
retaining the atomic seating-plan operation used by Member verbs. Any
selected, verified Member that still lives in application data remains
an authority value, not a parser field. Remove plural object names,
plural help topics, and every `ls` alias, including the inherited Pane
list alias. Keep independent output and recovery options. Move
`--config` to the actions that consume a deployment file. Keep that
file selection available after moving registration to `node add`.

Use a single positional Message selector. The proposed explicit
exact-Member spelling is `member id=MEMBER-ID`. It maps to the existing
exact-Member destination and never consults a Role when the ID is absent.
All other selectors retain the current Member-first, unique-Role
fallback. Use the exact spelling in generated instructions when using a
bare identifier could redirect the Message. An announcement uses the
proposed reserved operand `@all-coordinators`. The leading character
places it outside the Team-name and Team-ID grammars. Both announcement
flag spellings are removed. Existing selected Team, audience authority,
body, and lookup rules apply. No new wire shape is required for these
spellings.

### Naming review for service, enrollment, and seat operations

The following tables propose spellings for review. Rows marked approved
record a confirmed decision. The
[shared operational verbs](../../../docs/adr/0009-object-first-cli.md#shared-operational-verbs)
also apply to Server and Server-local administration. Select the verb
by what changes. A read-only inspection uses `show` or `list`; a recorded
outcome uses `read`; reassigning an existing identity uses `move`; adding
or removing a registration uses `add` or `delete` while preserving history.
The commands below omit the `azami` prefix. Selectors and flags show how
to disambiguate intents. Approval is recorded in the relevant rows.

#### Server and Server-local administration

| Current | Proposed | Reason |
| --- | --- | --- |
| `server start` | `server start` (approved exception) | Runs a foreground process using the selected deployment and applies the required Ledger schema changes during startup. |
| No Server CLI stop | `server stop` (approved 2026-12-23) | Stop the running Server process. |
| No Server CLI restart | `server restart` (approved 2026-12-23) | Restart the running Server process. |
| `server check-config` | `server show config` | Inspect and validate the candidate's effective startup configuration without binding, opening the Ledger, or writing. Keep startup overrides, redaction, and the aggregate failing exit status. |
| `server check-ready` | `server show` (approved) | Inspect live readiness. Keep the loopback probe and current exit contract for health checks. `show config` selects a separate, offline subject. |
| `server trust-export ORIGIN` (also proposed as `server show trust ORIGIN`) | Remove without replacement (decision 22) | Clients use the operating system trust store for HTTPS. |
| `server migrate` | Remove; schema migration runs on `server start` (approved) | Startup owns schema changes for the selected Ledger before readiness. Keep existing destination, transaction, deadline, and compatibility checks. |
| `server admin` (Node operations) | `server node` (approved) | Find Node operations under their subject and retain Server-local authorization. Entering the group performs no action. |
| No dedicated Server Node inventory | `server node list` (approved 2026-12-23) | Inspect pending approvals and registered Nodes under the same local authority. |
| `server admin approve` | `server node add` (approved) | Authorize a Node registration with its approval code. Keep preview, verification phrase, and confirmation. |
| `server admin client-status ORIGIN ID` | Remove with Operator credentials (approved) | The Client retirement owns the status query and its removal. |
| `server admin revoke-client ID` | Remove with Operator credentials (approved) | The Client retirement owns revocation and its removal. |
| `server admin revoke-worker NODE` | `server node delete NODE` (approved) | Remove that Node's active registration at the Server. Keep the revocation and audit record. |
| `server admin cancel ATTEMPT` | `server node cancel ATTEMPT` (approved) | End one pending or approved attempt without completing enrollment. |
| `server admin reset` | `server node delete --all` (approved) | Revoke restored registrations and close pending approvals in backup recovery mode only. Keep the existing recovery preconditions and retry identity. Team history is outside the target. |
| `server admin announce` (planned) | `server admin write message` | Record a Message for the reviewed coordinator audience. Keep audience confirmation and read-only lookup by Command ID under `server admin read message COMMAND`. |

Server administration uses the protected local authority.

Keep the offline configuration check and the live readiness probe
separate from schema changes. A readiness retry continues to probe the
running Server. A startup recovery command uses `server start` with the
original deployment settings when it is safe to retry. Apply only
supported migration histories and keep the Server unready if migration
fails or exceeds its startup budget.

#### Worker processes and service

| Current | Proposed | Reason |
| --- | --- | --- |
| `worker start` | `worker start` (approved exception) | Run the enrolled Worker in the foreground using its existing credential. |
| No Worker CLI stop | `worker stop` (approved 2026-12-23) | Stop the process while retaining enrollment and service registration. |
| `worker install` | Fold into `node add SERVER` | Node enrollment also brings the login service to the selected executable version. |
| `worker restart` | `worker restart` (approved exception) | Explicitly cycle the existing managed process while retaining the service and Node. |
| `worker uninstall` | Retire with Node enrollment changes | The Worker command group manages running processes through start, stop, and restart. |

#### Node identity and enrollment

Node is the public term for a host in a deployment. Worker names the
process and its login service. Node IDs and credentials belong to the
enrollment. A Worker can restart using the same Node identity.

| Current | Proposed | Reason |
| --- | --- | --- |
| `worker join SERVER` (including code and replace forms) | `node add SERVER` (approved); hidden alias `node update`; `node add SERVER --replace` | Use one registration entry. The replacement mode rotates the credential of the same Node. |
| `worker status` | `node show` (approved) | Inspect local enrollment and available Worker service and connection status. Report process presence and confirmed connectivity separately. |
| `worker recover SERVER` | `node add SERVER` (approved) | Verify the saved credential for the explicit origin and restore the local origin with the same Node identity. |
| `worker forget SERVER` | `node delete SERVER` (verb approved; origin operand proposed) | Remove the local protected credential for that origin. Server revocation remains a separate privileged operation. |
| `worker trust-import FILE` | Remove without replacement (decision 22) | Install any required private CA in the operating system trust store before Node enrollment. |
| `worker revoke SERVER NODE` | Remove; use `server node delete NODE` at the Server | Public revocation is retired by the enrolled-Node change. |
| `pane list --machine MACHINE-ID` and the same filter on the retired target listing | `pane list --node NODE-ID` | Select the same immutable identity with the common Node name. Preserve the filter input format and the existing authority and scope. |
| `login SERVER`, including the combined Worker form | Remove; use `node add SERVER` for enrollment | Daily use relies on the enrolled Node. Do not add a second Client login flow. |
| `approve` (remote) | Remove; use `server node add` at the Server | Approval resides at the protected local socket. |
| `operator forget`, `operator revoke-self` | Remove with Client credentials | Their local and remote Client stores or routes are retired by the enrolled-Node change. |
| `setup --server SERVER` (planned) | `node add SERVER` (approved) | Share the one approved enrollment flow. Move its guidance and deferred setup handoff with it. |
| `setup` (local preparation) | `setup` (approved exception) | Prepare skills, hooks and service together. Show the single enrollment command when needed and preserve deferred setup after approval. |

For a Server that uses a private CA, install the CA certificate in the
operating system trust store on the Node, then run `azami node add SERVER`
with the Server's HTTPS origin.

Use `Node` in English and `Node` in Japanese help and guidance when
referring to the enrolled machine, its ID, status, credential, or
removal. Use `Worker` for process startup, shutdown, restarts, service
management, and process logs. Apply these terms to parser diagnostics,
localized text, completion, documentation, skills, and generated next
commands together. Keep the existing wire and Ledger identities.

For the default `node add SERVER`, look up the credential for the exact
requested origin before applying enrollment-only terminal, HTTPS, and
origin-replacement checks. Reuse the authenticated check that verifies the
credential without opening a Worker connection generation. On success,
restore the saved origin and apply the normal update behavior with the same
Node identity. Preserve this path for JSON and noninteractive callers, for
a missing or different saved origin, and for endpoints already accepted by
the verification path, including loopback HTTP.

Start ordinary HTTPS code enrollment when the protected store reports no
registration for a fresh setup. Resume an existing pending attempt with its
original identity. If a compatible Server definitively refuses the saved
credential, explain the refusal and ask for confirmation in an interactive
terminal before starting a new enrollment. Preserve the saved credential
until its replacement is confirmed. A declined confirmation, noninteractive
call, store error, TLS error, timeout, or incompatible peer leaves enrollment
untouched. A different saved origin still blocks new enrollment under the
existing profile rules. Explicit `--replace` remains the same-Node rotation
operation.

#### Seats, delivery outcomes, and related commands

| Current | Proposed | Reason |
| --- | --- | --- |
| `help [TOPIC]` | `help [TOPIC]` (approved exception) | Explain how to use the CLI and show setup guidance. |
| `team abandon-input` | Remove without a replacement command (approved) | After the lease and grace period, the Server records still-unknown input and notifies the original sender. The Task stays open. |
| `member rebind MEMBER TARGET` and `member reconnect` | `member move MEMBER [PANE] [--team TEAM] [--command-id COMMAND] [--json]` (aliases `bind` and `rebind`) | Move the same Member to a verified pane in one invocation while retaining work and Role. Omit `PANE` to use the verified calling pane. |
| `member move ROLE=MEMBER` and `--move` | `member move MEMBER --role ROLE` (decision 21) | Pair Members and destination Roles in order. Apply the entire plan atomically and refuse moves blocked by unfinished Tasks. |
| Move preview and eight-digit confirmation | Remove (approved) | The writer rechecks the original binding and destination when applying the move. |
| Move with `--operator` | Remove (approved) | Use the enrolled Node credential for seat recovery, including when recovering the coordinator. |
| Move with `--reconcile` | `member move MEMBER [PANE] --command-id COMMAND` | Check the recorded outcome with the original Command ID and intent. A repeated command returns its recorded outcome without another move. |
| `member restart MEMBER --fresh` | `member move MEMBER --fresh` (removal candidate) | Revisit after automatic seating in the same pane can take over the fresh-conversation workflow. |
| `agent run PROVIDER` | `agent create PROVIDER` | Create a foreground Azami agent launch. Preserve the existing attach and resume inputs for the provider conversation. |
| `config explain` | `config show` (approved) | Inspect effective settings and their sources, including hook status and its source, with current redaction. This is the only action under `config`. |
| `config plugin enable ID` | `plugin install ID` (approved, aliases `add` and `update`) | Install or repair the managed integration through the top-level `plugin` object. |
| `config plugin remove ID` | `plugin uninstall ID` (approved, alias `remove`) | Remove the managed integration through the top-level `plugin` object. |
| `config plugin disable ID` | Remove (approved) | Use `plugin uninstall ID` and install the integration again when needed. |
| `hooks install`, `hooks uninstall` | `hooks install` (aliases `add` and `update`), `hooks uninstall` (alias `remove`), both approved | Add or remove owned hook entries in agent settings. Respect existing per-agent scope and ownership. |
| `skills install`, `skills uninstall` | `skills install` (aliases `add` and `update`), `skills uninstall` (alias `remove`), both approved | Add or remove owned skill registrations, preserving user edits. |
| `skills status` | `skills show` | Inspect installation metadata. |
| `skills show ROLE` | `skills read ROLE` | Read the bundled role guidance offline. |
| `pane list` and `target list` | `pane list` | Keep the existing pane inventory and authorized, eligible unseated discovery under one listing. |

#### Approved exceptions

Declare `bind` and `rebind` as clap aliases of `member move`. All three
spellings use the same arguments, authorization, and implementation.
Show one help row as `move (bind, rebind)` and use `member move` in
generated next commands.

For a seat move, verify the destination and the original binding under the
writer. Refuse while the original conversation is observable. Require
confirmation that it ended before moving the seat. The same decision applies
to coordinator recovery from the replacement pane. A locally entered
confirmation code and a separate preview are outside this workflow.

For hooks, skills, and plugins, declare `add` and `update` as clap aliases
of `install` and `remove` as the alias of `uninstall`. Each alias uses
the canonical action's implementation, arguments, and authorization. The
parser rejects `delete` for these objects. The help rows are
`install (add, update)` and `uninstall (remove)`. Help prose, examples,
and generated next commands use `install` and `uninstall`. Node enrollment
accepts the hidden `update` alias for `node add` only.

- Server and Worker may use `start`, `stop`, and `restart` for process
  lifecycle operations. The existing `start` commands launch foreground
  processes, and `worker restart` cycles the managed process on request.
- `setup` applies several local preparations in one guided invocation.
  Enrollment still has a single explicit command.
- `help` explains command usage and setup. It is available before a
  deployment or seat is selected.

The earlier Worker and Team spellings in this design describe the
separate alias-removal proposal. Apply the naming table only after
review, and reconcile overlaps with enrollment and service changes at
the same time. The review does not select an implementation order.
`node add` verifies an existing enrollment or enrolls a Node and registers or refreshes the
Worker login service.

### Settle expired input on the Server

Use the durable admission and original Delivery ID to find expired
unresolved input. Reuse the writer's existing lease and grace check,
database clock, and conservative monotonic check after Server restart.
Recheck matching Receipt, confirmed non-submission, and prior settlement
under the writer before recording anything. Wake settlement without
requiring further commands, a connected Worker, or Team activity.
Use the existing Message maintenance tick and advance a Ledger sequence
cursor to discover admissions. Retain unresolved candidates between
ticks. After a Server restart, the durable admissions and the conservative
lease check reconstruct the same decision.

The existing `delivery_input_abandoned` payload and Formation
`AbandonDeliveryInput` transition already preserve the difference
between unknown input and proven non-submission. The v1 Event cannot
record a Server decision with honest provenance. Both append and replay
require a lifecycle actor for that transition, and the current command
writer only allows a Member or Operator. Propose v2 of the same Event
kind for Server-originated expiry. Keep v1 and its historical actor
checks readable. The v2 Event links to the original admission and uses
one deterministic identity per Delivery; reuse the state transition
and replay semantics without borrowing a human actor or Command ID.
Confirm the Event proposal before implementation.

Reuse the existing direct Message and Report unknown-outcome state and
the per-Delivery non-delivery notice where those routes already carry the
outcome. The existing notice insert resolves the original sender from
the Message or Report facts. The Task failure helper excludes abandoned
input and targets the current coordinator, so reuse the notice queue
and rendering for Task without calling that definitive-failure helper
as-is. Resolve the original Task issuer from the issuance record.
Record the outcome and its single notice in the same transaction, then
wake the sender's existing delivery route. The notice states that input
could not be confirmed. Preserve late matching Receipts as evidence,
including after Team end, and keep settled attempts ineligible for new
input. At cutover, remove manual dispatch and its guidance together.

### Move discovery without widening scope

Adapt `pane list` at the existing CLI entry point. Seated and authorized
Operator inventory keeps its scope and readiness information. An owned
unseated caller gets its existing enrolled target query with positive
caller recheck and eligible-only filtering, including the current
launch. Share the projection where possible instead of serializing a
second inventory and reading it back. The canonical command must expose
the target identifier in terminal and JSON output for callers that
previously consumed target list. Use the same verified publisher and
visibility checks. For Windows, keep the existing platform entry and
scope rules.

### Correct reachable diagnostics before deleting dead catalog entries

Guide HTTP enrollment to HTTPS and live code approval. For a different
saved origin, give original-origin recovery or the documented separate
profile procedure. Do not offer same-origin `--replace` or recommend
forgetting credentials to solve an origin mismatch. For a malformed
Worker revocation ID, refer to current Worker status or enrollment
output. Do not alter revocation authorization. Verify old Fluent keys
against their Rust and Fluent references, then delete the unused
pairing-only variants, prompts, and tests that only instantiate them.
Keep the piped-secret refusal and current protected credential tests.

### Remove old-peer handling at the route boundary

Existing shared callers already select an intent before entry. Replace
the `Unimplemented` legacy Handshake and the old error-text match in
`packages/client/src/formation_entry.rs` with current route diagnostics.
Inventory every caller of the optional Prepare result before removing the
old-success sentinel. For Unix Task wait, only remove the standalone
branch after tracing successful and unsuccessful Prepare results from a
matching peer and pinning the behavior in tests. Rename or compile-gate
the reader so Windows and other non-Unix builds still use the supported
independent path. Preserve wait deadlines, cursors, scope rechecks,
renewal, and replay protections.

## Risks / Trade-offs

Scripts, examples, help, and completion material need to move with these
breaking changes. Update guidance and tests in the same implementation
commit, with no transitional alias. Reconcile the conflicting alias,
duplicate-target, and accepted-long-form text in the existing
`rename-run-to-team`, `group-help-by-purpose`, and
`shorten-cli-references` artifacts or their current normative owners.
Historical before-and-after examples are evidence of the cut. They
remain distinct from examples intended for the current release.
