# Design

## Context

A seat binds a Member to a Node, a pane, and a session. A Node is an enrolled
Worker registration. One machine can have more than one Node. The Worker
registry has no name column, and `MemberStatusSeat` carries only `node_id`
and `pane_id`. The Server resolves a Worker's Node from the request's origin
and bearer when it accepts the existing `WorkerHandshake`.

## Goals / Non-Goals

Let an already seated Node acquire a display name without a new enrollment,
an Operator token, or a seat change. Show the name with the ID in existing
authorized seat views and keep the same authorization and selectors.

The first release allows duplicate names. It leaves name allocation, suffixes,
hostname discovery, a rename command, and name-based selection to later work.
[ADR 0014](../../../docs/adr/0014-keep-checks-and-shipping-outside-core.md)
places check capacity and scheduling outside core. This change adds no
resource, load, or scheduling output.

## Decisions

### Set the name where the Worker starts

Use `[worker].display_name` in the existing Worker deployment format. Edit
the selected file when the Worker has an explicit `--config`. Without one,
a new Worker reads this setting from `worker.toml` beside the usual
`azami/config.toml` path resolved from `XDG_CONFIG_HOME` or `HOME`. A missing
file means the setting is absent. This default lookup supplies only the name.
An explicit deployment file takes precedence and supplies its usual settings.
The shared user, system, and repository configuration schemas stay as they
are, so an old CLI can run on the same machine.

For example, put this in the Worker's selected file:

```toml
[worker]
display_name = "build-box"
```

Restart a foreground Worker with its existing `azami worker start` invocation
or use `azami worker restart` for an installed service. The managed delivery
child uses the service's saved config selection or the same default lookup.
This works for workers originally installed without `--config`, without
reinstalling the service. Enrollment origin, credential, Node, and seats are
reused. A new Worker can follow exactly the same steps after enrollment.
The approval flow, setup prompts, and service definitions need no changes.

The Worker sends an optional string `display_name` in `WorkerHandshake`.
Absence preserves any saved name, including when an older Worker reconnects.
An explicit empty string clears it. For a nonempty value, trim surrounding
spaces and require a nonblank single line of at most 128 UTF-8 bytes, with no
control characters or line or paragraph separators. A bad name produces a
local diagnostic without sending the value or interrupting the Worker. The
Server validates separately and ignores malformed values while proceeding
with the normal handshake. Render valid names with the CLI's existing
single-line escaping for user-supplied strings. Duplicate names are allowed,
and the Node ID stays visible for disambiguation.

### Persist on the accepted handshake

Use the known origin, authenticated Node ID, and the same current, non-revoked
Worker credential in a conditional update to the registration. Perform it
only on an accepted Worker handshake, after the existing protocol, heartbeat,
and admission checks, and before acknowledging it. Use the same change for
repeated connections. Skip SQL for an absent value and avoid rewriting an
unchanged name. Recheck the credential in the update predicate so that a
revocation or credential replacement cannot let an older request rename the
registration. Use only the existing connection and storage paths. A
display-name store error is diagnosed without the supplied value and does
not turn accepted Worker traffic into a failed connection. The next normal
reconnect can send the setting again.

Add one nullable `display_name` column to `azami_worker_registrations`.
At this base the next migrations are SQLite 0019 and PostgreSQL 0015.
Use additive `ALTER TABLE ... ADD COLUMN` with no default, backfill, name
index, uniqueness rule, event rewrite, or minimum reader generation bump.
Declare both migrations in `packages/storage/src/compatibility.rs` at
`BASELINE_GENERATION`, with bounded fresh and additive-upgrade policies.
Use a 500 ms fresh and additive bound for each as a starting policy, and
verify the bounds against fixtures for both backends before shipping.
The baseline rows begin unnamed and keep their keys and credentials.

### Project names into authorized seats

After the existing status authorization, look up names only for Node IDs in
the authorized seat bindings. Reuse storage, batch the lookup across the
visible rows, and read from the registration even if the Worker is offline.
Unregistered or revoked Nodes, unnamed Nodes, and an unavailable name lookup
leave the existing ID-only view. Pass the optional value on
`MemberStatusSeat.node_display_name`. The shared status projection serves
direct `ReadRunStatus` and status reads prepared by Formation entry, so both
paths need the field. Do not use the Team directory's
`coordinator_node_name`.

The detailed views used by `team show`, `member show`, and the detailed
`member list` path show the label beside the unchanged Node ID and pane ID.
JSON keeps `seat.node_id` and `seat.pane_id`, omits
`seat.node_display_name` when absent, and keeps an absent seat as `null`.
The explicit Member-authority recipient list remains ID-only. For example,
the shortened seat object is

```json
{"node_id":"<node-id>","pane_id":"<pane-id>","node_display_name":"build-box"}
```

No label enters authorization, a seat binding, or command resolution.
Update the English and Japanese help for `worker start`, `worker restart`,
`team show`, and `member show`. In the configuration guide, show how to set
or clear the name and explain what an authorized viewer can see. Link to it
from the macOS and Linux Worker service guides and the Server enrollment
guide. The CLI conventions document the optional field and the existing ID
selector. Use synthetic values in every public example and fixture.

### Rollout and rollback

| Combination | Behavior |
| --- | --- |
| Older CLI, new Server | The existing RPC response and IDs still work. The CLI ignores the optional seat field and renders its prior output. |
| New CLI, older Server | Existing authorized seat views work using IDs. The field is absent. |
| Older Worker, new Server | The absent handshake field leaves a saved name intact. The Worker connects and delivers as before. |
| New Worker, older Server | The Server ignores the optional handshake field. The Worker connects and delivers as before. The name appears after a normal reconnect to an upgraded Server. |
| New CLI, Server, and Worker | Existing seats show the saved name beside the Node ID. Reconnects, including those without a name field, preserve the seat and the saved name. |

The two protobuf fields are optional extensions to existing messages. Check
the actual wire encoding with the preceding builds, including prepared status
reads. There is no replacement RPC, required field, capability dependency,
or retired request shape, so
[ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement)
does not require an N/N+1 retirement.

Mixed-version transport is separate from Ledger reuse. The previous Server
rejects migration history beyond its known prefix, even for an additive
column. For a development deployment that reuses its Ledger, verify a
pre-migration backup with the approved fallback build and follow
[cutover recovery](../../../docs/operations/upgrade-v0-0-3.md#roll-back-deliberately).
Use the approved compatible Ledger for rollback and account for any writes
made after the backup. Never strip migration history to let an older Server
open the upgraded Ledger. For a Worker rollback that uses an explicit
deployment file, remove the new key from that file before starting a build
whose strict deployment parser predates it. An older Worker ignores the
additional default Worker file when no deployment file is selected. The
older CLI can continue using the common user configuration.

## Risks / Trade-offs

A person can choose a misleading or duplicate name. The unchanged ID
disambiguates registrations, and authority still comes from enrollment and
seat verification. The configured name remains visible to authorized seat
readers when the Worker is offline. Publish an empty name on a later
connection to remove it. Reusing the handshake avoids a new command,
credential, and background publisher. Storage is touched on a configured
handshake and authorized status read, with no polling or heartbeat writes.
