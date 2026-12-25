# CLI and client command-path audit

2026-12-16 · source revision `ec282484`. Scope is command dispatch,
local preparation, and client transport. The companion audits cover server-side
queries and elapsed time.

## Counting and retry rules

A count such as **1 / 2** means one independently created server HTTP transport
and two API requests on an uninterrupted successful route, including
handshakes. Physical connections can differ when a peer closes, a connector
retries, or a transport reconnects. Local Herdr, configuration and service
manager calls are outside this count. HTTP management and readiness requests
are labeled separately. Each list row counts one requested page. Retries,
invalid arguments, a rejected request and compatibility probes can change
the counts. No new timing, SQL, or live-server measurements were performed.

The independent evidence for Team show, Task list and Message is the
[live-read experiment and its three candidates](../experiments/storage/live-read-latency.md#decision).
Its measured connection/request counts agree with the routes below. All other
counts here are code-derived.

The common verified entry uses one transport for prepare and execution.
A legacy unary operation creates a transport, handshakes and invokes the
operation. Legacy seat discovery adds **1 / 2**. Its separate Member credential
exchange adds **1 / 3** (handshake, prepare, exchange). Message RPCs create a
transport per action without another handshake. See
[shared preparation](../../packages/client/src/formation_entry.rs#L93),
[Member exchange](../../packages/client/src/lib.rs#L769),
[seat discovery/channel](../../packages/client/src/lib.rs#L1514),
[legacy unary calls](../../packages/client/src/lib.rs#L2278), and
[Message transport](../../packages/client/src/team_messages.rs#L61).

Retry classifications used in the table:

- **Waits** means bounded waiting for retryable availability failures. Typed
  authority, invalid request and stale-target failures remain final. A shared
  read that loses its issuer must reacquire proof for the same placement and
  targets. The cause of the separate Member credential rejection is outside this
  audit.
- **Does not wait** means a single check or a local operation with no server
  cutover retry. Local polling is described below.
- **Must not replay** means a possibly dispatched mutation must stay uncertain
  unless the operation supports replay or reconciliation under the original ID
  and actor. A handshake or a demonstrably pre-dispatch failure can still wait
  where the implementation supports it. See
  [shared read/write recovery](../../apps/azami/src/formation_entry.rs#L132),
  [legacy dispatch classification](../../packages/client/src/lib.rs#L2302) and
  [backoff](../../packages/client/src/lib.rs#L2530).

## Command coverage

The parser defines aliases on the same dispatch paths. Counts below apply to
valid invocations on their normal routes. For seated multi-context reads, **n**
is the number of contexts actually read after selection. Team and Member labels
are selectors. They do not imply a separate client resolution RPC.

| Command | Server transports / requests | Cutover behavior and source |
| --- | ---: | --- |
| `team show` | Seated **1 / 2**; Operator **1 / 2** | Waits. [Dispatch](../../apps/azami/src/main.rs#L1045), [seated contexts](../../apps/azami/src/main.rs#L1248). |
| `team list` | Seated **3 / 7**; Operator **1 / 2** | Waits. The seated route discovers all contexts and exchanges for one anchor; the directory request reads one page. [Dispatch](../../apps/azami/src/main.rs#L1065). |
| `team create` | Enrolled unseated **3 / 6**; seated follow-on **4 / 9**; Operator **2 / 4** | Waits on read preparation and the ID-protected StartRun. Without an explicit source Team an already-seated caller can fall through from enrolled creation; the RPC counts for that fallthrough are included in **4 / 9**. Explicit ID on the enrolled route adds **1 / 2** for lookup on a miss, or is **1 / 2** total on a hit. Preserve the original intent and preflight result. [Authority selection](../../apps/azami/src/main.rs#L1766), [enrolled lookup and submit](../../apps/cli/src/formation.rs#L3025), [ordinary create](../../apps/cli/src/formation.rs#L3561), [replay](../../packages/client/src/lib.rs#L1730). |
| `team rename`, `team close` | Seated **3 / 7**; Operator **1 / 2** | Waits before dispatch when safe; must not replay uncertain writes blindly. [Dispatch](../../apps/azami/src/main.rs#L1108), [mutation methods](../../packages/client/src/lib.rs#L1774). |
| `team abandon-input` (hidden) | Operator **1 / 2** | Same pre-dispatch rule; must not replay uncertain write blindly. [Command](../../apps/cli/src/formation.rs#L2747), [client](../../packages/client/src/lib.rs#L1853). |
| `member show` | Seated **1 / 2**; explicit Operator target **1 / 2** | Waits. Seated self and target reads use shared execution. [Dispatch](../../apps/azami/src/main.rs#L895), [context preparation](../../apps/azami/src/main.rs#L1382). |
| `member list` | Seated **1+2n / 2+5n**; Operator **1 / 2** | Waits. An explicit Team in seated mode returns the restricted Message recipient view. [Context loop](../../apps/azami/src/main.rs#L1382). |
| `member add` (including `--new-role`), `member delete`, `member move` | Seated **4 / 9**; Operator **2 / 4** | Waits during the picker read and safe pre-dispatch failures. A recorded plan short-circuits Apply (**3 / 7** or **1 / 2**). Must not replay an uncertain plan blindly, switch to a fresh ID, or resolve the labels against a new plan. [Add](../../apps/cli/src/formation.rs#L2329), [delete and move](../../apps/cli/src/formation.rs#L3620). |
| `pane list` | Seated **1+2n / 2+5n**; Operator **1 / 2** | Waits. Operator and Member return distinct scopes. [Buffered per-seat read](../../apps/azami/src/main.rs#L1609). |
| `task list` | Seated **1 / 2** | Waits. [Dispatch](../../apps/azami/src/main.rs#L1248), [shared contexts](../../apps/azami/src/formation_entry.rs#L664). |
| `task read` | Seated **1 / 2**, including omitted Task | Waits. [Shared Task read](../../apps/azami/src/formation_entry.rs#L438). |
| `task create`, `task write` | Seated **1 / 2**, including omitted Task for write | Waits with the same ID and actor. If dispatch is uncertain, shared entry reconciles using lookup only. [Shared writes](../../apps/azami/src/formation_entry.rs#L132), [Task dispatch](../../apps/azami/src/formation_entry.rs#L270). |
| `task close`, `task cancel` | Seated **3 / 7**; Operator cancel **1 / 2** | Waits before dispatch when safe, must not replay uncertain writes blindly. [Close and cancel](../../apps/cli/src/formation.rs#L1464), [client](../../packages/client/src/lib.rs#L1850). |
| `task wait` | Shared reader **1 / 2** to open, then one RPC per batch/page or matching body | Waits within one invocation deadline; reader renewal rechecks the same context. On the legacy reader route, setup alone is **3 / 6**. [Preparation](../../apps/azami/src/main.rs#L3106), [reading and recovery](../../apps/azami/src/main.rs#L3494). Excluded from the polling candidate list. |
| `message read`, `message write --command-id` | Seated **3 / 6** | Waits and reacquires authority under the verified binding when the retry calls for it. Write-by-ID is lookup only. Pending is returned without polling the notice. [Dispatch](../../apps/azami/src/team_messages.rs#L46), [lookup](../../apps/azami/src/team_messages.rs#L108). |
| New `message write` | Seated **4 / 7** | Waits on preparation. Submit uses its prepared ID, and on uncertainty checks that same ID. A confirmed Pending can submit the original request once. Must not resend with a new ID or resolve a mutable destination name again. [Submit and recovery](../../apps/azami/src/team_messages.rs#L161). |
| `worker recover` | **1 / 1** | Waits on authenticated negotiation. Saves the recovered origin locally once, after that check. [Dispatch](../../apps/azami/src/main.rs#L2189), [handshake](../../packages/client/src/lib.rs#L1546). |
| `worker join` | First enrollment **1 / 2**. Add **1 / 2** per distinct old origin inspected with a saved credential. | The old-enrollment handshake waits. The inspection RPC is one-shot and failures can leave impact unknown. Enrollment is one attempt, including its current handshake. Must not replay a possibly consumed pairing input. [Origin inspection](https://github.com/Miraius-LLC/azami/blob/7eb610cce2251d54408ab1b7d1668b4409eedb0d/apps/azami/src/worker_pairing.rs#L129), [Enroll](../../packages/client/src/lib.rs#L1395), [inspection](../../packages/client/src/lib.rs#L1479). |
| `worker pairing`, `worker revoke` | **1 / 1** HTTP | One request. Must not replay after possible dispatch. [CLI](https://github.com/Miraius-LLC/azami/blob/7eb610cce2251d54408ab1b7d1668b4409eedb0d/apps/azami/src/worker_pairing.rs#L20), [client](../../packages/client/src/lib.rs#L1315). |
| `worker start` | Variable, long-lived connection generations | Reconnects as a service, not a short command retry. Observation and Delivery commands have a narrow retry policy plus their generation and identity checks. [Connection](../../apps/worker/src/connection.rs), [internal retries](../../packages/client/src/lib.rs#L1001). |
| `worker install`, `worker status`, `worker restart`, `worker uninstall` | **0 / 0** from the CLI itself | No server cutover retry in the CLI. Local manager polling is below. The managed child has its own connection lifecycle. [Service dispatch](../../apps/azami/src/worker_service.rs#L1380). |
| `server check-ready` | **1 / 1** loopback HTTP | Does not wait or retry. One readiness observation is the command contract. [Dispatch](../../apps/azami/src/main.rs#L983). |
| `server start`, `server migrate` | **0 / 0** CLI-to-server API | Server lifecycle and database work. No client cutover retry applies. [Dispatch](../../apps/azami/src/main.rs#L946). |
| `help`, `--help`, `--version`, `config explain`, `skills install/status/uninstall/show`, `hooks install/uninstall` | **0 / 0** | Local work. No server retry applies. [Parser inventory](../../apps/cli/src/lib.rs#L85). |
| `hook-receipt` (hidden) | **0 / 0** | Private local socket dispatch. Do not turn a hook callback into a blocking network retry. [Entry](../../apps/cli/src/lib.rs#L295). |
| `herdr-picker-popup` (hidden) | **1 / 2** each for refresh/navigation page/detail, confirm, or requested lookup | User actions drive reads. Confirmation uses enrolled StartRun with the stable ID; an uncertain result uses lookup under the original source. No status polling. [Tabs](https://github.com/Miraius-LLC/azami/blob/ba780910a73618ce9ffa2815ab4d170e13f9513f/apps/azami/src/herdr_picker.rs#L375), [create and lookup](https://github.com/Miraius-LLC/azami/blob/ba780910a73618ce9ffa2815ab4d170e13f9513f/apps/azami/src/herdr_picker/create.rs#L64). |

Team rename, close and abandon-input given a Team name instead of an immutable
ID take a diagnostic read only (**1 / 2**), then ask for the ID. This
refusal cannot be folded into an automatic write.
[Name-only diagnostic](../../apps/azami/src/main.rs#L371).

The legacy fallback is reached when the shared-entry probe and negotiation
(**1 / 2**) identify a peer without the shared capability. Its
exchange plus legacy request is the same **3 / 7** seated pattern. Legacy
implicit Task selection can also exchange again and read Team status
(**5 / 12** before counting the capability probe). Legacy contextual
reads fall back to the per-context **1+2n / 2+5n** shape. This audit
does not recommend work on those fallback paths.
[Legacy selector](../../apps/azami/src/main.rs#L731) ·
[capability probe](../../packages/client/src/formation_entry.rs#L101).

## 1. Repeated connections and RPCs

These are implementation estimates, not measured savings. Line estimates
cover product Rust, excluding tests and generated bindings. Fully achieving
the shared-entry targets requires a corresponding server/protocol intent.
Transport and RPC changes are alternatives when they remove the same work.

| Candidate | Estimated lines and savings | Conditions |
| --- | --- | --- |
| Message lookup, read and send | **100–170** plus wire. Experiment candidate 1 targets **3 fewer RPCs** per route, **6 → 3** and **7 → 4**. Carrying all phases on the same authenticated transport would target **3 → 1** and **4 → 1** transports. | Reuse scoped proof, immutable sender and resolved target, same-ID reconciliation and independent Delivery state. Do not combine Prepare and Submit in a way that loses the pinned authority or allows delayed Submit after a refusal. [CLI](../../apps/azami/src/team_messages.rs#L46), [client](../../packages/client/src/team_messages.rs#L61). |
| Seated `team list` | **55–100** plus wire. Shared prepare/execute target **3 / 7 → 1 / 2**. | Prepare captures the complete seat set; execute checks the anchor and page scope. Keep cursor identity, explicit filters, and live-seat rejection. Operator path stays **1 / 2**. [Dispatch](../../apps/azami/src/main.rs#L1065). |
| Seated `member list` | **40–80** if shared MemberShow can carry list intent, plus wire changes where needed. Target **1+2n / 2+5n → 1 / 2** if a single execute can return all scoped contexts. | Preserve the explicit-Team recipient-only view, no-seat behavior, labels, and all-or-error buffered output. Do not give Member calls the Operator view. [Context loop](../../apps/azami/src/main.rs#L1382). |
| Seated `pane list` | **65–110** plus wire. Same target **1+2n / 2+5n → 1 / 2** if the response carries every authorized context. | Retain machine filtering, distinct minimal Member inventory, per-actor attribution, and atomic output. Keep checks for every enumerated context. [Dispatch](../../apps/azami/src/main.rs#L1609). |
| Seated `task close/cancel`, `team rename/close` | **60–110 per intent** plus wire. Target **3 / 7 → 1 / 2** normal case; lookup on uncertainty can cost extra. | Keep the disposition, original Command ID, actor and target, lifecycle and active Task rules, and typed failures. Do not change Operator operations or make an ambiguous write replayable as part of a transport change. [Client methods](../../packages/client/src/lib.rs#L1774). |
| `team create`, `member add/delete/move`, popup actions | **25–55** for same-origin transport reuse across preparation and execution in one invocation, with **one fewer transport / zero fewer RPCs** for a picker read plus mutation. The interactive popup should not keep authority based on its open duration. | Both operations remain. Require the exact reviewed session, revision, role and recovered ID. The enrolled discovery and creation picker have different jobs. A lookup miss before choosing authority cannot be eliminated by presuming the caller remains unseated. [Create](../../apps/cli/src/formation.rs#L3025), [plan](../../apps/cli/src/formation.rs#L3620), [popup](https://github.com/Miraius-LLC/azami/blob/ba780910a73618ce9ffa2815ab4d170e13f9513f/apps/azami/src/herdr_picker/create.rs#L64). |
| Message transport reuse (experiment candidate 3) | **25–55**, **2 fewer transports for read/lookup, 3 fewer for send**, **zero fewer RPCs**. | Fallback if moving authorization to shared entry is too large. Keep per-request credentials and fresh retries after replacement. The earlier loopback experiment found no win. [Candidate and evidence](../experiments/storage/live-read-latency.md#decision). |

Experiment candidate 2 avoids a repeated snapshot read on the server for
Team show and Task list. The CLI is already at **1 / 2** for those commands.
There is no separate CLI change or API saving to claim.

## 2. Where an operation stops during replacement

The table separates safe wait/retry from unsafe replay for every command.
One-shot network gaps are in Worker enrollment. The **handshake**
before `worker join`. An estimated **8–20 lines** could reuse the existing
bounded retry around that handshake alone. It saves **0 / 0** when the
server is available and may make extra attempts during replacement. The
Enroll request still executes once. Separately, the preceding read-only
enrollment inspection could use the same bounded retry as Member discovery
(**10–20 lines, 0 / 0 saved**) while preserving the time budget and uncertainty
when no inspection succeeds. Defer both until failed joins or missed impact
details during cutover are observed.
[Enroll](../../packages/client/src/lib.rs#L1395) ·
[Inspection](../../packages/client/src/lib.rs#L1479).

Keep one-shot readiness and leave pairing/revocation without blind retries.
Legacy mutations leave possible dispatch uncertain, and the shared writer
has an explicit lookup-only path. Task wait's stream/reader renewal is
intentional. Member credential acquisition already retries the whole
challenge on transient replacement with the same verified binding.
[Acquisition retry](../../apps/azami/src/main.rs#L2486).
Adding a generic outer retry around command dispatch would repeat stdin
consumption, writes, or output after a recorded outcome.

## 3. Repeated local preparation

All estimates here save **zero server transports and RPCs** directly.

- **Message** captures Member settings for discovery, then again to create the
  Worker client, then again to obtain the Member credential. It resolves the
  Worker credential again on those stages. Estimated **20–45 lines** to reuse
  the captured settings and an already-resolved Worker client on the same
  verified attempt, subject to preserving current origin and credential
  validation. Candidate 1 can remove more of this work. Never cache credentials
  across invocations or bypass the local before/after checks. [Message
  preparation](../../apps/azami/src/team_messages.rs#L46), [Member
  capture](../../apps/azami/src/main.rs#L1822), [placement
  checks](../../apps/worker/src/member_credentials.rs#L24).
- **All Formation CLI commands except Task wait's deadline calculation** load
  settings to select the invocation deadline, then load them at dispatch. Task
  wait uses its explicit timeout but phase setup still resolves its selected
  caller separately. Estimated **30–60 lines** for passing the captured
  configuration within one invocation if profiling shows the duplicated read
  matters. Preserve original deadline, diagnostic precedence when the caller
  is outside a pane, and fresh pane/session/Worker binding checks.
  [Deadline](../../apps/azami/src/main.rs#L514), [dispatch
  capture](../../apps/azami/src/main.rs#L1709), [Task wait
  setup](../../apps/azami/src/main.rs#L3106).
- **Seated Team/pane/Member lists, non-shared writes, and enrolled Team create**
  repeat settings/credential and provider setup between discovery and scoped
  authority. A per-attempt capture removes the duplicate local settings
  reads, reusing the Message change. Skip a second proposal with the same
  savings. The pre/post-Herdr observations are security checks, so do not
  cache away the second observation. Shared entry also resolves settings to
  pin an origin before proof and revalidates binding after proof.
  [Seated discovery](../../apps/azami/src/main.rs#L1873), [shared
  binding](../../apps/azami/src/formation_entry.rs#L23).
- **Enrolled Team create with an explicit ID and a lookup miss** reads and
  parses the same Formation file in lookup and submit preparation. Estimated
  **15–30 lines** to reuse one validated payload and canonical intent after
  the miss, saving **one file read and parse**. Keep the lookup before
  authority selection and the original intent digest. A successful lookup or
  a new create without an explicit ID does not duplicate this parse.
  [Orchestration](../../apps/azami/src/main.rs#L1766), [file and
  digest](../../apps/cli/src/formation.rs#L3025).
- **Worker install/restart/uninstall** start manager processes repeatedly to
  observe owned state. On macOS, restart/uninstall perform an owned inspection
  at entry and again entering stop; the final checks observe states after
  explicit changes. Estimated **10–25 lines** to pass the immediately prior
  observation into stop only if a local process count shows it matters and
  ownership remains checked at the signal boundary. Keep the post-stop checks
  that protect another process or replacement registration. Worker status's
  manager inspection, enablement, Linux linger, and selected executable
  version are different facts. Its selected executable is queried once;
  runtime build identity is read separately. [Stop and
  restart](../../apps/azami/src/worker_service.rs#L607), [Linux
  control](../../apps/azami/src/worker_service/systemd.rs#L242),
  [status and version](../../apps/azami/src/worker_service.rs#L1045).
- **Worker join** already deduplicates saved, configured and requested origins.
  Each inspected origin represents potentially different enrollment impact.
  **Zero proposed lines**. Do not infer one origin's authority from another or
  turn discovery into a permanent cache. [Deduplication](https://github.com/Miraius-LLC/azami/blob/7eb610cce2251d54408ab1b7d1668b4409eedb0d/apps/azami/src/worker_pairing.rs#L129).

## 4. Polling outside Task wait

No other public `--wait` flag was found in the command definitions. No other
short command polls the server for a state transition. Message lookup returns
its current notice state. Team, Member and pane listings read on request.
Picker tabs refresh on navigation or a key action.
[Parser](../../apps/cli/src/lib.rs#L85) ·
[Message lookup](../../apps/azami/src/team_messages.rs#L108) ·
[Picker keys](https://github.com/Miraius-LLC/azami/blob/ba780910a73618ce9ffa2815ab4d170e13f9513f/apps/azami/src/herdr_picker.rs#L535).

- **Worker install/restart** wait for a PID after launch with a five-second
  window and 50 ms sleeps, using the selected manager's inspection.
  **Worker restart/uninstall** check for stop with 100 ms sleeps on both
  managers. Linux uses a nonblocking stop job and each observation has its
  own bounded manager call. Keep the actual PID/ownership and stop checks;
  leave the polling unless local profiling identifies material process
  churn. **0 proposed lines, 0 / 0 saved**. [Start and stop
  loops](../../apps/azami/src/worker_service.rs#L607), [Linux
  stop](../../apps/azami/src/worker_service/systemd.rs#L259).
- **Worker service-manager subprocesses and selected executable version** use
  local bounded child polling at 20 ms. Terminal enrollment input also waits
  in 20 ms cycles when input is pending. These are child/terminal waits, not
  repeated server requests. **0 proposed lines, 0 / 0 saved**.
  [Manager subprocess](../../apps/azami/src/worker_service.rs#L144),
  [version subprocess](../../apps/azami/src/worker_service.rs#L1201),
  [terminal input](https://github.com/Miraius-LLC/azami/blob/7eb610cce2251d54408ab1b7d1668b4409eedb0d/apps/azami/src/worker_pairing.rs#L432).
- **Worker start** has long-lived managed reconnect, readiness and lock waits.
  It is a service loop. **0 proposed lines, no projected request saving**.
  [Managed waits](../../apps/azami/src/managed_worker.rs#L1320).
  A delayed CLI notice and retry backoff are timers rather than periodic
  status requests. [Notice](../../apps/azami/src/main.rs#L448).

## Recommended order

1. Measure and compare shared Message entry against transport-only reuse. Use
   the measured **3 / 6** and **4 / 7** baselines. Pick one implementation.
2. Evaluate Member `team list` next. It has the same legacy fixed overhead
   and a clear one-page comparison against the existing shared Task list.
3. Measure seated `member list` and `pane list` with one and several seats.
   Keep separate recipient and inventory contracts, and take only a candidate
   whose reduction is material.
4. Measure local Message settings and credential reads after step 1; remove
   duplicate capture only if it survives that change and costs enough to see.
5. Defer shared entry for lower-frequency mutations and transport reuse in
   picker/write pairs until the command census shows user-visible cost.
   Preserve intentional RPC boundaries for selecting and applying a plan.

Keep single-probe readiness, uncertainty after a one-time mutation,
cross-origin enrollment inspection, before/after pane checks, and bounded
local service polling. Leave legacy-only paths unchanged. Verification for
this record is source inspection and comparison with the existing experiment.
Product tests and new benchmarks were not run.
