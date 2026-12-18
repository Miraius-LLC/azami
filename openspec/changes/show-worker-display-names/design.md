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
child uses the service's saved `HOME`, `XDG_CONFIG_HOME` when present, and
`--config` when selected. Use those values to locate the file when editing an
installed service's settings. A service originally installed without
`--config` can use the default file without being reinstalled. Enrollment origin, credential, Node, and seats are
reused. A new Worker can follow exactly the same steps after enrollment.
The approval flow, setup prompts, and service definitions need no changes.

The Worker sends an optional string `display_name` in `WorkerHandshake`.
Absence preserves any saved name, including when an older Worker reconnects.
Only the exact empty string clears it. A nonempty value is valid if it is
a single line of at most 128 UTF-8 bytes. Preserve its contents. The
Server applies the same rule and treats an invalid value as absent.
Render names with the existing terminal escaping for user-supplied strings.
Duplicate names are allowed, and the Node ID stays visible for
disambiguation.

Decode only the explicit deployment file's `display_name` field as an
optional raw TOML value so a valid TOML value of the wrong type reaches
name validation. The rest of the file retains its existing strict decode,
including TOML syntax, other fields' types and values, and unknown fields.
The default file is used only as a name source. A missing default file
means no name. If it cannot be read or parsed, continue startup with no
name. A read or parse failure in the default file, or a wrong type,
multiline value, or oversized name from either source, produces one
redacted diagnostic per startup. Skip the name in the handshake and keep
running. Never emit the supplied value in that diagnostic.

### Persist on the accepted handshake

Complete the existing handshake admission and publish the new connection
generation inside the existing admission lock, `create_observations` write
guard, and Ready reference. Release all three before awaiting any
display-name SQL. Keep the successfully admitted response ready. If a valid
name is present, attempt one conditional write within the remaining
handshake deadline, leaving time to send that response. Return the admitted
response on storage error, timeout, or insufficient time. Report storage
errors without the supplied value. A later normal reconnect can send the
name again. The write adds no retry queue or background task.

Serialize name writes using the database's existing write locks. Acquire
only the target registration row lock on PostgreSQL or the SQLite writer
transaction, then check that the published connection generation is still
current for that Node. Take only a brief registry read for the check and
release it before awaiting SQL. Perform the conditional update and commit
while holding the database lock. A write overtaken before the generation
check is skipped. If the newer connection arrives after the check, its
write has to follow the older write under the same database lock, so the
older write cannot overwrite the newer value. Keep the Node ID, request
origin, current credential digest, and non-revoked state in the update
predicate. Skip SQL for an absent name and avoid rewriting an unchanged
name. Use no additional persistent ordering state or application lock that
an ordinary Worker or status path must take.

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
Share one optional lookup budget across all contexts in a status RPC. Use
the existing absolute request deadline for direct `ReadRunStatus` and for the
status reads prepared by Formation entry. Reserve time for existing status
checks, encoding, and sending the authorized response. If the lookup cannot
complete with time left for those steps, return the authorized seats with
their IDs. An unavailable lookup, unnamed Node, and unregistered or revoked
Node likewise yield the ID-only view. Pass the optional value on
`MemberStatusSeat.node_display_name`. Do not use the Team directory's
`coordinator_node_name`.

For the handshake write and status lookup, cap optional storage work at a
short interval and at no more than half the remaining RPC budget. Use a
25 ms cap initially and verify it on SQLite and PostgreSQL. Without a
caller deadline, the same short cap still applies. Include pool, lock,
and query time in the cap. Finish or cancel the optional work within that
budget so it cannot inherit the whole RPC deadline.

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
`team show`, and `member show`. Include the following instructions in the
configuration guide and link to them from the macOS and Linux Worker
service guides and the Server enrollment guide.

- For an installed service, edit the file selected by its saved
  `HOME`, `XDG_CONFIG_HOME`, and `--config` settings.
- Removing the key or the file leaves the saved name on the Server. To
  clear it, set `display_name = ""`, restart the Worker, and verify the
  change with `azami team show --team TEAM`.
- Anyone who can read the seat can see its saved name even when the Worker
  is offline. Keep secrets and internal machine names out of the setting.

The CLI conventions document the optional field and the existing ID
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
