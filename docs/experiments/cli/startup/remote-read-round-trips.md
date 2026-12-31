+++
[[trials]]
date = "2026-12-31"
topic = "cli"
trial_kind = "latency"
title = "Count HTTPS exchanges for seated reads"
status = "On hold"
reason = "Five seated reads already reuse one connection for two dependent RPCs. A read-only result on the existing Prepare RPC could save one network round trip."
revisit_when = "Compare one-shot pane list responses and attributed RPC counts over matched HTTPS runs. Require one fewer RPC, unchanged output and failure behavior, and rejection after a caller or placement change."
anchor = "results"

[[trials]]
date = "2026-12-31"
topic = "cli"
trial_kind = "latency"
title = "Return the seated pane inventory from Prepare"
status = "Stopped"
reason = "A seat move or Team close after the response can leave the local binding unchanged. Only the later Execute checks that remote authority again."
revisit_when = "Reopen if a design can preserve the post-Prepare authority check in one RPC. Fence the caller, move the seat or close the Team before release, and require zero stale output before timing the one-RPC path."
anchor = "one-response-pilot"
+++

# HTTPS round trips for seated reads

## Preregistration

Count new TCP connections and ordered TLS and application flights in three
serial passes of five read-only commands and a local Node show control. Each
sample starts a fresh CLI process with the same unqualified command and uses
the invoking terminal's existing seat. Record exit and wall time, keep
failed or ambiguous samples, and distinguish packet observations from RPC
method names. No candidate, A/A timing comparison, or adoption claim.

## Conditions

The arm B CLI was `3922c41379e4d7f79c23c67b15bb8a61936eac40`, SHA-256
`328e20406dc4b7f61a0c6d143244eb54138d6d7bd269aff755b4cea5a5fd8e89`.
Code line numbers below refer to that revision. The capture started at
00:15 UTC on an arm64 macOS 27.3 client with 10 logical CPUs and starting
load averages of 5.21, 5.67 and 5.79. The ordinary remote HTTPS deployment
remained in use. The test did not reserve a quiet period. Per-command
timings include fresh process startup. The earlier December 31 timing
cohort compared CLI revisions `0928495f2` and `3922c4137` against the same
Server, with three sweeps of 20 successful samples per arm and form,
excluding one warm-up per sweep.

The interface capture filtered the configured destination and port.
It retained timestamp, anonymous TCP flow ordinal, direction, flags and
payload length. The interface-wide packet-metadata filter was unavailable
without elevated privileges. No TLS decryption, network addresses, body
bytes or credentials were saved. The capture reports zero kernel drops.
Socket ownership was unavailable, so a command window with overlapping
flows is ambiguous. One separate TLS-only control, with certificate and host
verification, negotiated TLS 1.3 and HTTP/2 (`h2`) with exit 0. This
identifies what the endpoint negotiates when the client offers h2 and
HTTP/1.1. It does not expose individual CLI RPC names.

<a id="results"></a>

## Results

| Command | CLI route and result at `3922c4137` | New TCP connections in capture | Healthy TCP / TLS / separate auth / application RPCs | Earlier B p50 / p95 range, ms |
| --- | --- | --- | --- | --- |
| `pane list` | `apps/azami/src/main.rs:1596,2191,2353` → `PaneList` / `ListPanes`, `apps/server/src/workers/formation_entry/read.rs:221` | 1 in 3/3 | 1 / 1 / 0 / 2 | 150–220 / 335–439 |
| `member list` | `apps/azami/src/main.rs:1355,1893` → `MemberList` / `Show`, `apps/server/src/workers/formation_entry/read.rs:228` | 1 in 3/3 | 1 / 1 / 0 / 2 | 263–300 / 532–678 |
| `team show` | `apps/azami/src/main.rs:816,1818,2698` → `TeamShow` / `Show`, `apps/server/src/workers/formation_entry/read.rs:228` | 1 in 3/3 | 1 / 1 / 0 / 2 | 249–381 / 478–573 |
| `task list` | `apps/azami/src/main.rs:811,1796` → `TaskList` / `ListTasks`, `apps/server/src/workers/formation_entry/read.rs:166` | 1 in 3/3 | 1 / 1 / 0 / 2 | 124–257 / 333–661 |
| `message read` | `apps/azami/src/team_messages.rs:166–180` → `MessageRead` / `ReadMessage`, `apps/azami/src/formation_entry.rs:1885–1910`, `apps/server/src/workers/team_messages.rs:65–103` | 1 in 2/3, one overlap with 2 matching flows | 1 / 1 / 0 / 2 on attributed route | 213–249 / 368–454 |
| `node show` | `apps/azami/src/main.rs:3562,3591` → local Worker status, `apps/azami/src/worker_service.rs:1813–1846` | 0 in 3/3 | 0 / 0 / 0 / 0 | 35–40 / 45–51 |

All 18 CLI invocations exited zero. In the 14 unambiguous HTTPS command
windows the TCP SYN-to-SYN/ACK range was 12.7–145.8 ms and the first
client-data to server-data range was 14.2–20.8 ms. In each window the flow
had a TLS handshake-shaped exchange followed by two application
request/response bursts. The second application request followed the first
response. An overlap in the second Message read window had two successful
TCP and TLS-shaped exchanges with overlapping application data. The
capture cannot assign both flows to processes, so it does not establish an
extra connection or retry by that invocation. The three local Node
commands took 36.7–43.3 ms.

The HTTPS capture directly counts cold TCP and observes encrypted flights.
The application exchange names and bearer handling come from source and
the [December 24 RPC-attributed census](../postgres-command-round-trips.md#results).
That independent isolated census directly counted one physical Server
connection and two RPCs for each of the five forms on `4b9384db6`. Its SQL
and PostgreSQL exchange counts are for a separate network boundary.

The success path is local caller verification → TCP → TLS 1.3 → authenticated
Prepare → local caller recheck → authenticated Execute. The network floor is
approximately four sequential RTTs on an already resolved origin. TLS
certificate verification and HTTP/2 control frames add work but no
independent application authentication request. DNS, TCP failures, retry
backoff, local sockets, and Server processing are outside the four-RTT
estimate.

- `apps/azami/src/formation_entry.rs:149–212` verifies the caller locally
  and sends its pane, session, and intended operation to Prepare.
  `apps/azami/src/main.rs:4548–4561` loads an enrolled Worker credential
  locally. `packages/client/src/formation_entry.rs:130–163,344–353,835–845`
  builds the HTTPS transport with bearer credentials and sends Prepare.
  Its application Handshake is conditional on exact-recipient Message
  **write**. It is absent on these five reads.
- `apps/server/src/workers/formation_entry/prepare.rs:110–180,852–885`
  checks the caller and credential, resolves scope, and issues proof.
  `apps/azami/src/formation_entry.rs:303–336` then verifies the caller
  again before Execute. Explicit selection, ambiguity, and launch checks
  are resolved before sending the read.
- `packages/client/src/formation_entry.rs:240–247,310–339,570–586`
  passes the original HTTP transport to Execute, with the bearer and
  Prepare proof. `packages/client/src/lib.rs:3310–3354` builds the shared
  HTTP client and negotiates HTTP/1 or HTTP/2 via TLS.
  `apps/server/src/workers/formation_entry.rs:804–866` checks the
  credential-bound proof and dispatches. The per-placement reads and their
  checks remain inside one Execute.
- `apps/azami/src/formation_entry.rs:672–749` can re-prepare after transient
  failures, retaining the original seat constraint. This adds calls, and
  potentially a connection. On an unseated Unix caller, `pane list` can
  fall back after a rejected Prepare to the enrolled Picker view on a new
  transport with Handshake then ReadPickerView
  (`apps/azami/src/main.rs:2353–2366,2619–2646` and
  `packages/client/src/lib.rs:2633–2669,2751–2767`). Explicit-Team
  `member list` and `team show` can use a similar summary fallback.
  These separate routes were not timed.

### Options

| Option | Expected network effect per successful seated command | Scope and limit |
| --- | --- | --- |
| Reuse the HTTP/TLS connection within the invocation | 4 → 4 serial RTTs | Already shared. Reuse across fresh processes would need an allowed owner of the live connection. A new daemon, state file, or broader authority in the existing local Worker is outside this proposal. |
| Dispatch independent RPCs together | 4 → 4 | There is no independent RPC in this path. Execute needs Prepare's scope and proof. Even if internal queries for several placements can run concurrently, the browser-to-Server path still has two RPCs. |
| Remove a redundant Handshake or bearer exchange | 4 → 4 | The measured routes have no such exchange. The enrolled Picker fallback does negotiate, but has a separate capability and a different response. Avoid counting a fallback optimization as a gain for seated reads. |
| Return a read-only pane view from the existing Prepare RPC when requested | 4 → 3, 2 → 1 application RPC, 1 TCP and 1 TLS unchanged | Pilot only `pane list`. An optional request and response field can use the pattern of the existing `seating_view` response field in `packages/protocol/proto/azami/v1/formation.proto:1855–1897`. New CLI uses the old proof and Execute if a compatible older Server omits the view. Retain Server checks for live scope and CLI binding/launch recheck before rendering. An unseated caller continues through its enrolled path. |
| Extend a validated one-call read to status, tasks or Messages | At most 4 → 3 for each | Carry the originally selected view, cursor, or Message selector and keep result-to-actor checks, ambiguous selection, and same-seat retry behavior. Message bodies require an explicit check of the existing before-release contract, including a stale shell after a conversation switch. No write or wait entry joins the pilot. |

At the morning path's reported 23–52 ms RTT, eliminating one serial read
exchange is worth about 23–52 ms of network time at that RTT, with a larger
saving when that specific exchange coincides with a high-RTT episode. It
does not explain all of the 124–381 ms medians or 333–678 ms p95s. The
capture did not separate the local verification phases from Server ledger
or scheduling time. Network latency and local contention determine the
observed benefit.

### Earlier decisions

- [Seated list entry](../team/seated-list-entry.md) already reduced the
  three lists from three connections and seven RPCs to one and two.
  [The Message entry experiment](../../storage/message-shared-entry.md#results)
  adopted one connection and two RPCs for reads. The remaining dependent
  exchange is the subject of this trial.
- [Seated reads through the managed Worker](managed-caller-read-latency.md)
  declined using a session ID inherited by an older shell. A shell survived
  `/clear` and continued to supply the old value. The accepted performance
  work preserved both caller checks. Keep that regression in the pilot.
- [Client construction](../../decisions/cli-runtime-startup.md) declined
  a standalone Rustls roots/plain HTTP construction change under its
  measured threshold. This census proposes no trust or startup change.
  [Seated latency attribution](../../storage/live-read-latency.md)
  deferred a PostgreSQL round-trip change pending more attribution.
  That decision concerns a different link from the WAN path here.

## Decision

Keep the normal route and prototype the one-response Pane list view first
under the existing Prepare RPC. The proof-dependent Execute is the only
remaining application network exchange that could be removed. Pane list
returns a view from the observation projection, which keeps the first
candidate away from Message bodies and historical ledger reads. No product
candidate was implemented or benchmarked.

## Revisit conditions

Use matched A/A and A/B with the same seat and fixture. Count decoded RPC
methods with an isolated HTTPS endpoint before timing. Verify one TCP/TLS,
one RPC on the new pair, and the original two RPCs with an older Server.
For eligible one-call reads, compare normalized output and refusal codes
with the two-call path. Force a caller switch, placement move, observation
gap, and duplicate seat before serving a response, plus a caller change
before CLI output. Keep the current refusal and no-output behavior.
Extend to other reads only if one full RTT is removed and the authority and
output conditions hold.

## Originals

- [Publishable command and connection samples](remote-read-round-trip-samples.tsv),
  SHA-256 `b5efbcd017b22f47c4a0d4bd613e04e24bbfdfef8188456afc3a4205c0eaf5c2`.
- Restricted source packet metadata, SHA-256
  `47f726e45a37308dac52cb3e95710b9e0d9f8016c34570dc057d68036a344bcb`
  and command sample journal, SHA-256
  `35b72169c6ea0028c57fecb3f4e20c23008e64bf852d4a13fe523c9b518f9fa2`.
- Earlier HTTPS timing summary, SHA-256
  `8c770e10942746f6741c71771e265069d6d29d3d6764710e9cea519d75fd2ea7`.
  Contact the maintainers for the restricted originals by checksum.

<a id="one-response-pilot"></a>

## One-response pilot

### Preregistration

At `0dd1108acbf73d968262883f9348e7ebfe8431a2`, first require the proposed
result on Prepare to preserve the present authorization boundary. Hold the
successful Prepare response at a barrier, then change the caller
conversation, move its seat from another authorized pane, or close its
only Team. Require no output from that response. Only after passing this
gate, compare twenty alternating invocations per arm at additional
loopback-proxy RTTs of 0, 25, and 50 ms. Record RPC counts and actual
finished command times for both arms. Use the same old-Server fallback and
unchanged output on the success path.

### Conditions

Source review only at the revision above. The 18 live reads in the earlier
trial were run on a different revision. No proxy, fixture, candidate,
test execution, or additional live calls for this pilot.

### Results

`apps/azami/src/formation_entry.rs:303–336` rechecks the caller after
Prepare. The compared binding consists of origin, pane, session and
owned generation (`apps/azami/src/main.rs:3211–3220,3420–3431`).
It carries no live Team status, remote placement, or authorization
revision. A remote mutation can leave every compared field unchanged.

| Commit at the barrier after the Server has completed Prepare | Local recheck | Current Execute for `pane list` | Prepare result alone |
| --- | --- | --- | --- |
| Change the caller from conversation A to B | Rejects changed binding | The CLI does not send it | Can be discarded by the same local recheck |
| Move the caller's only Member seat to a different observed pane while the old pane keeps running A | The original binding still matches | The fresh Ledger snapshot excludes the moved seat. The prepared scope does not match | The CLI sees the same response and local binding as when the seat stays in place |
| Close the caller's only Team while the pane keeps running A | The original binding still matches | The fresh Ledger snapshot excludes ended Teams for PaneList. The prepared scope does not match | The CLI sees the same response and local binding as when the Team stays open |

For these last two orders, Prepare can finish every currently proposed
Server check and produce identical result bytes in the unchanged and the
revoked cases. Commit the mutation **after** the response is fixed, then
release it to the same local caller. Its local input is identical in the
two cases. Rendering the authorized case would also render the revoked
case. Placing another check inside Prepare, returning the placement event
ID, or comparing a shorter expiry does not supply the missing later
observation. The existing two-step path rejects revocations committed
before Execute checks the Ledger. It does not promise to observe a
revocation committed after that check.

The current PaneList branch calls `consume_prepared_read` before building
the inventory and checks caller observation again afterwards
(`apps/server/src/workers/formation_entry/read.rs:221–226`). The consume
step opens a new Ledger authority read and passes its placements to the
proof comparison (`read.rs:4–77`). The Ledger includes only the current
occupant with the same binding and skips the ended Team
(`packages/storage/src/ledger/member_entry.rs:363–404`). The proof compares
the scope at consume time
(`apps/server/src/workers/formation_entry.rs:232–256,404–418`).
This is the later check that the response-only design would remove.

### Decision

Stopped at the authority gate. Keep the existing two RPCs on the successful
seated path, with approximately four network RTTs for a cold HTTPS
invocation. The hypothetical three-RTT path and the 0, 25, and 50 ms
timing differences were not measured. Product change is zero lines.

The same remote change prevents reducing the other four reads on these
terms. Member list and Team show share the Show handler, with in-transaction
authority for a scoped read. Task list also binds its cursor to the seat.
Message read checks its placement and live observation while reading the
body. See `apps/server/src/workers/formation_entry/read.rs:134–147,166–212,228–265`
and `apps/server/src/workers/team_messages.rs:72–103`. The estimate for
expanding a qualifying one-response path is therefore zero routes under
the current constraints. There is no viable implementation to size.

### Revisit conditions

Proceed only if the client can observe a remote authority change after
Prepare and before releasing the result without adding the removed
exchange or weakening the existing boundary. Run the three barrier cases
on real authorization, including an unchanged-control success case.
Then measure the fixed 0, 25, and 50 ms cohorts.
