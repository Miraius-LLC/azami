# Error explanations audit

Static review of develop at `10e93e2c`. Examples below are consequences
inferred from the cited branches and English message catalog. No commands
were sent to reproduce failures, and no diagnostic, database, or agent
tests were run. This audit covers the command envelope, Formation and
Worker RPC adapters, ledger errors, and user-visible delivery outcomes.

## How failures reach the caller

The ledger classifies lifecycle refusals before the application wraps them
in `RunCommandError`, `LoadRunError`, `ReadRunError`, or
`DeliveryReceiptError`. The read, write, authentication, and Worker
adapters do not share a complete wire error mapping.
`packages/storage/src/ledger.rs:245–321`,
`packages/application/src/lib.rs:34–41`,
`packages/application/src/run_commands.rs:24–58`,
`packages/application/src/run_reads.rs:190–200`,
`apps/server/src/run_commands.rs:981–1086`,
`apps/server/src/formation_reads.rs:104–115`,
`apps/server/src/workers.rs:1360–1379`.

The client admits a fixed set of status/code pairs for Formation and a
different set for Worker Delivery. The CLI then chooses code, exit,
retry safety, and the next command, and localizes the explanation.
For example, a known refusal can still receive only generic command help,
and fallback prose may be just `Command failed (CODE).` when a code has no
catalog entry. The contract is documented in the
[CLI conventions](../conventions/cli.md#failure-codes-and-recovery).
`packages/client/src/lib.rs:198–279,2107–2141,2203–2242`,
`apps/cli/src/failure.rs:328–767,889–925,932–1002,1005–1036`.

## Findings in severity order

P1 means a write or delivery outcome is unclear, or work can be left pending
without actionable feedback. P2 means the wrong repair, unnecessary waiting, or
avoidable escalation is plausible. P3 is mainly confirmation or diagnostic
friction. Each row has one primary category. **Grouped** combines distinct
causes, **Lost type** drops a classification at a boundary, **Guidance** has
insufficient explanation or next steps, and **Silent** lacks a visible
acknowledgement or disposition.

| Rank | Severity | Kind | Code evidence | Example visible to the caller | Suggested distinction and recovery |
| ---: | --- | --- | --- | --- | --- |
| 1 | P1 | Lost type | `packages/storage/src/ledger.rs:66–74,120–137`; `apps/server/src/run_commands.rs:1005–1011,1034–1086`; `packages/client/src/lib.rs:1998–2019,2107–2141`. Failed COMMIT and failed ROLLBACK both become `LedgerError::Write`; generic Internal bypasses the client's retryable/possibly-committed branch. | A Task write whose COMMIT acknowledgement was lost can end as `client_server_error_unknown` with version guidance, although the write may exist. | Mark indeterminate write commit explicitly and carry the caller's original command ID for authorized inspection. Retain a definitive rejection when its transaction never committed and that fact is known. Never infer safety from elapsed time or suggest a fresh command ID. |
| 2 | P1 | Lost type | `apps/server/src/run_commands.rs:498–542`; `apps/server/src/workers/registry.rs:529–551`; `packages/client/src/lib.rs:241–267,1998–2019`. A post-commit dispatch/deferral error can return from the creation RPC. | `task create` can report a Delivery-side error after the Task already committed. Submitting a new Task may duplicate the work. | Include the authorized Task ID and mark creation as recorded when that is known. Describe dispatch separately as queued, deferred, or unconfirmed and point to the existing Team view. |
| 3 | P1 | Silent | `apps/server/src/workers/registry.rs:503–524,544–551`; `apps/server/src/run_commands.rs:524–542`; `apps/cli/src/formation.rs:328–350`. A vanished reserved generation returns success but leaves a pending offer. | A coordinator gets a Task ID while no agent receives the prompt. Later status can show pending rather than the failed dispatch stage. | Surface the stale reservation on the create result or authorized status and say no dispatch was confirmed. Let the existing recovery rules decide whether a later attempt is safe. |
| 4 | P1 | Silent | `apps/worker/src/delivery.rs:1060–1094`. Bind conflict and bind/admission deadline return `OutcomeUnknown`; the outer match consumes it and selected definitive refusals. | An open Task has no turn, and the Worker handler returns success even though it could not confirm admission. | Report the last known stage and distinguish superseded offers from unknown binding/admission. Preserve evidence-only reconciliation and never claim non-input from timeout. |
| 5 | P1 | Grouped | `apps/server/src/workers/registry.rs:424–479`; `apps/cli/src/formation.rs:352–367`. Disconnected, missing capability, retirement pause, old generation, no sender and full queue can all become `worker_unavailable`. | A busy Worker and an offline Worker suggest the same recovery even though only one needs connectivity repair. | Distinguish queue capacity, maintenance pause, peer compatibility and unavailable connection using bounded states. Preserve the current reservation fence and avoid reporting process internals. |
| 6 | P1 | Silent | `apps/worker/src/delivery.rs:79–109,1023–1044`. Older peers without payload deferral support get a local diagnostic followed by success. Refused deferral writes can also be swallowed. | A long Codex Task remains open while the size reason is visible only on the Worker. | Where the peer supports it, expose the existing scoped size reason and suggest shortening the rendered request. For old peers or refused writes, retain an actionable Worker warning and report the coordinator's status as unconfirmed if the server has evidence. Never truncate the request. |
| 7 | P1 | Guidance | `apps/azami/src/worker_pairing.rs:108–129`; `apps/cli/src/failure.rs:531–542`; `locales/en.ftl:224–225,373`. Remote issuance precedes two local saves. The error from saving the credential is generic, whereas origin-save failure is explicit. | A one-use pairing input was consumed, but the CLI says to use an owner-only file or enroll again. Repeating may leave an unwanted Node registration. | Say issuance succeeded and which local save was not confirmed. Use the known Node and selected server for recovery or owning Operator inspection. Never print the issued secret. |
| 8 | P2 | Grouped | `apps/azami/src/main.rs:1137–1146,1282–1315`; `apps/server/src/workers.rs:303–325,375–415,459–461,911–953`; `apps/cli/src/failure.rs:733–741`. Local context, preparation/exchange and current credential rechecks converge on opaque binding rejection. | Running outside a pane and trying from a pane whose session changed can both produce `client_member_credential_rejected` with Worker help. | Distinguish locally proven missing pane, unavailable observation and changed selection. Say preparation, exchange or use when known; keep unknown versus forbidden Team/seat and proof internals opaque. |
| 9 | P2 | Lost type | `apps/azami/src/main.rs:699–725`; `packages/client/src/lib.rs:1654–1702,1739–1771`. The report runner projects other preparation failures to Member credential rejection for its internal retry classifier; a possible prior commit can deliberately supersede later errors. | Initial non-retryable preparation preserves the original diagnostic. During refresh, an otherwise specific seat-selection failure can show as binding rejection. A possibly committed write can instead yield an unknown outcome. | Preserve typed preparation context where available and retain the uncertain-write result as primary if dispatch may already have happened. Retain the original Team, Task, kind and command ID. |
| 10 | P2 | Lost type | `apps/server/src/run_commands.rs:1034–1042,1077–1085`; `packages/client/src/lib.rs:198–267,2107–2141`; `packages/storage/src/ledger/report_content.rs:18,36–38`. `report_body_too_large` and `ledger_invalid_command` fall back to `invalid_arguments`; `ledger_invalid_event` on the TaskClosure fallback and `delivery_outcome_recorded` are absent from Formation preconditions. | An oversized report can get usage help without the 64 KiB limit. An unrecognized valid-status code can instead produce `client_server_error_unknown`. | Add allowlisted reasons and suitable recovery for user-correctable conditions. Keep internal invariant failures opaque and correlate locally. Verify status/code compatibility at both ends. |
| 11 | P2 | Lost type | `apps/server/src/workers.rs:765–799,1024–1043,1152–1158`; `packages/client/src/lib.rs:2203–2242`; `apps/worker/src/connection.rs:1181–1186`. Unknown Worker preconditions and Aborted map to `Unavailable` even when no transient outage is indicated. | A Worker sees temporary unavailability after a missing capability or stale retirement operation and may reconnect without fixing it. | Separate unsupported capability, stale generation or transition, and temporary backend failure. Reconnect only where it can restore the original authority; keep managed transition state intact. |
| 12 | P2 | Lost type | `apps/server/src/lib.rs:83–130,185–187`; `apps/server/src/workers.rs:71–100`; `packages/client/src/lib.rs:2114–2141`. Some routes return bare HTTP statuses before the handler; the rich ended-Team detail is conditional and a reader-lease refusal is a bare 503. | A Member command against an ended Team or an expired server reader can look like credential rejection or server unavailability. The report-read exception has its own path. | Keep externally probing credentials opaque. Carry an allowlisted ended-Team reason only after validating matching authority, and a service-level not-ready stage without exposing a database identity. |
| 13 | P2 | Lost type | `packages/application/src/run_commands.rs:24–34`; `apps/server/src/run_commands.rs:997–1011`; `apps/server/src/formation_reads.rs:104–115`. `RunCommandError::Load` hits the generic command arm. Read load errors other than two authorization cases become Internal. | `team show` cannot distinguish a failed ledger read from unreadable history, and its next command can be a version check. | Classify read-preparation failure, temporary storage failure and unreadable history separately where safe. Give the caller the selected Team inspection command or ask the operator to inspect server readiness. |
| 14 | P2 | Grouped | `apps/worker/src/delivery.rs:889–923,995–1017`; `apps/cli/src/formation.rs:352–410`. First-attempt native route failures have broader persisted labels than local diagnostics. | No Codex executable, unsupported agent, and missing Claude socket can appear under a broad route or observation condition on the coordinator's side. | Keep pre-admission route checks as bounded reason codes, distinguishing unavailable executable, runtime support and observation/socket. Suggest the relevant Worker or pane check without logging PATH or socket paths remotely. |
| 15 | P2 | Grouped | `apps/server/src/workers/registry.rs:57–80`; `apps/server/src/run_commands.rs:1022–1032`; `packages/client/src/lib.rs:262–267`. Identity pending has a typed detail. Other target eligibility failures remain one group. | A changed target and a target lacking sufficiently current observations can both say to select a current session and confirm the plan. | Preserve the identity-pending distinction and add safe observation-stale or target-changed guidance when the caller was authorized to see that target. Never return a replacement binding or authorize a different target. |
| 16 | P2 | Guidance | `apps/server/src/config.rs:57–85`; `apps/azami/src/main.rs:1972–2002`; `apps/cli/src/failure.rs:446–448,700–705`. Typed invalid port and API/health collision reach tracing via `log_code`; public CLI code and action are generic. | Startup JSON can say `server_failed` with server help even though the local listener validation knows why it stopped. | Preserve the safe local listener reason and say which setting to correct or which ports must differ. Do not print the full deployment configuration. |
| 17 | P2 | Guidance | `apps/server/src/lib.rs:365–417`; `apps/azami/src/main.rs:1956–1969`; `apps/cli/src/failure.rs:494–496,798–804`. Reported health causes already render specifically, but client setup and unexpected HTTP status lack a public cause and all share the same recheck action. | Pointing the health port at a different listener can yield the same generic probe failure as inability to construct the local health client. | Separate client setup, unexpected response and listener failure, with compatible unknown fallback. Explain the selected health setting and whether to recheck or fix it first. |
| 18 | P2 | Grouped | `apps/cli/src/hook_settings.rs:248–268,514–540,549–611`; `apps/cli/src/failure.rs:473–489,812–819`. Read, parse, shape and publish I/O converge; lock busy and snapshot changed share a conflict, while ownership and partial update already receive some context. | Invalid Codex JSON can appear as generic hook install failure. A stale write conflict offers retry, although another edit may need inspection. | Say provider and stage, distinguish parse, permissions, lock contention and edited settings, and report which provider already changed. Never include hook content. |
| 19 | P2 | Guidance | `apps/azami/src/worker_pairing.rs:64–104`. Inspection errors are dropped with `.ok()`; replacement approval can still proceed with no known Node or Team counts. | A replacement prompt cannot say whether impact was zero or could not be inspected. | Represent unknown impact explicitly and distinguish absent local credential, refused lookup and unreachable prior server. Keep explicit confirmation and avoid showing other owners' seats. |
| 20 | P2 | Silent | `apps/worker/src/connection.rs:423–447`. Managed observation setup or input-enable failures deemed reconnectable drop the subscription and restart before the normal connection recovery notice. | A managed Worker process is running and cycling before ready, but the initialization branch emits no reason. | Emit one deduplicated health transition for observation initialization or input-enable failure and the next operator inspection step. Preserve bounded reconnect and existing delivery gates. |
| 21 | P3 | Grouped | `apps/azami/src/main.rs:1869–1893,1911–1920`; `apps/cli/src/failure.rs:565–574`. Empty Worker input now has its own code; too long still maps to authentication failure and redirected read/UTF-8 errors to invalid configuration. | A too-long pipe gets credential guidance although the server never saw the input. | Distinguish maximum length, unreadable stdin and invalid encoding locally. Explain first-line input without echoing bytes; retain separate empty input. |
| 22 | P3 | Grouped | `apps/cli/src/formation.rs:1018–1024`; `apps/cli/src/failure.rs:405–407,805–806`; `locales/en.ftl:75`. Empty report and read/encoding failure reuse one failure. | A broken report pipe tells the user to supply non-empty UTF-8 even when the producer had text. | Say whether no content was read, UTF-8 was invalid, or the input could not be read. Confirm no report was submitted and suggest checking the pipe. |
| 23 | P3 | Silent | `apps/azami/src/main.rs:1487–1498,211–219`. `worker recover` verifies the saved credential and persists the origin but writes no terminal success; JSON falls back to a unit result. | A user running recovery after an origin-save error sees exit 0 with no confirmation of what was verified or saved. | Report verified stored enrollment and saved origin, without implying that a Worker started or that a previous uncertain join was resolved. |
| 24 | P3 | Silent | `apps/azami/src/main.rs:781–793,1065–1075`; `apps/cli/src/hook_settings.rs:469–497,623–641`. Uninstall does not populate per-file outcomes and emits only legacy warnings when present. | `hooks uninstall` exits 0 without distinguishing removed from already absent; JSON has no per-file removal status. | Give per-provider removed, absent and preserved outcomes, following the existing install output shape where applicable. |
| 25 | P3 | Guidance | `apps/azami/src/worker_output.rs:292–317`. The bounded final-report fallback drops the actionable fields and emits an unlocalized generic message. | A long Worker failure can retain its code and exit but have an empty `next_commands` list. | Reserve space for the stable code, safe brief cause and one applicable next step. Omit bulky context first and preserve the existing output bound. |

## Baseline corrections and limits

- **The three reported setup examples are fixed on this baseline.**
  Empty Worker input has `worker_input_empty` with a stdin hint.
  Successful `worker join` reports the Node and selected server.
  `hooks install` reports updated and already configured files, with
  provider file outcomes and warnings in JSON.
  `apps/azami/src/main.rs:764–779,1885–1893`,
  `apps/azami/src/worker_pairing.rs:116–129`,
  `apps/cli/src/hook_settings.rs:446–492,633–639`.
- **Reader renewal and an ordinary write have different paths.**
  Renewal already records transaction stage, timing and the original
  statement category where known. The server process returns typed
  `ledger_reader_lease_expired` or `ledger_reader_renewal_failed` and
  machine-readable stage. Its timing and original transaction failure
  remain in the initiating log. Row 1 concerns an ordinary command's
  uncertain COMMIT acknowledgement and does not depend on a variant
  named `CommitUnknown` in this revision.
  `packages/storage/src/ledger/event_registry.rs:189–250`,
  `apps/server/src/lib.rs:191–205`,
  `apps/azami/src/main.rs:594–605`,
  `apps/cli/src/failure.rs:497–499,713–719`.
- **Keep opacity and existing safety decisions.** Use locally observed
  setup stages and authorized facts from the selected Team to add context.
  Unknown or unauthorized Teams, token presence and validity, Worker
  generation, private paths, SQL text, and report input need no disclosure
  across an untrusted boundary. Explicitly distinguish recorded, refused,
  and unknown outcomes before suggesting a retry. Known Result or queue
  handoff alone does not establish turn-start Receipt evidence.
  `apps/server/src/workers.rs:375–415`,
  `apps/server/src/run_commands.rs:1055–1075`,
  `packages/client/src/lib.rs:1764–1771,1998–2019`,
  `apps/cli/src/failure.rs:974–985`.

Totals by primary category: **7 grouped causes**, **7 lost classifications**,
**5 guidance gaps**, and **6 silent outcomes**.
