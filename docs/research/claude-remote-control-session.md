# Claude Code Remote Control and seated session identity

## Disposable observation

A coordinator reported that two local coordinator panes stopped receiving
Azami Messages after starting Remote Control. This report does not identify
which check failed or establish that both incidents had the same cause.

The probe used Claude Code 2.1.348 and Herdr 0.9.5 on macOS with a disposable
Herdr server, HOME, Claude configuration, and project. Claude was launched
with a fixture UUID and dummy API key, a loopback model endpoint, and a
sandbox excluding external IP traffic and the Keychain services. The stock
Herdr Claude integration was installed in this home. A sibling hook recorded
the event source and ID, and compared `CLAUDE_CODE_SESSION_ID` in the hook
child. The foreground PID came from `herdr pane process-info --pane`, and
its Claude registry was read in the fixture.

| Signal | Before `/remote-control` | After successful connection | After disconnect |
| --- | --- | --- | --- |
| Local conversation ID | A. The launch UUID, SessionStart payload, and foreground PID's Claude registry agreed. | Unmeasured | Unmeasured |
| Foreground PID | One Claude process, P. | Unmeasured | Unmeasured |
| `CLAUDE_CODE_SESSION_ID` | A in the startup hook child. The process's visible launch environment in `ps eww` had no such entry. | Unmeasured | Unmeasured |
| `SessionStart` and source | One event, `startup`, ID A, with a transcript path in its payload. | Unmeasured | Unmeasured |
| Herdr `agent_session` | A with source `herdr:claude`, on the same fixture pane. | Unmeasured | Unmeasured |

The interactive command reported that Remote Control required a Claude
subscription and that the fixture was using `ANTHROPIC_API_KEY`. The probe
stopped there. The refusal matcher initially timed out because it expected
different wording. The final screen captured the refusal. The initial
setup attempt also used a positional pane ID for process inspection and
was restarted with `--pane` before attempting Remote Control. The
`SessionEnd(other)` for A in the fixture log was from fixture teardown.
It supplies no evidence about a Remote Control disconnect.

To measure the remaining columns, an authorized user needs a disposable
Claude configuration signed in through claude.ai with a Remote
Control-eligible subscription and an authorized browser or mobile client.
Team or Enterprise accounts also need the feature enabled by their
organization. Use a new throwaway conversation and leave production seats
and credentials in their usual environment. [Remote Control requirements](https://code.claude.com/docs/en/remote-control#requirements).

## What a connected session would establish

Anthropic documents that Remote Control connects another client to the
running local conversation and that ending the connection can leave the
local conversation running. A separate fork is an explicit operation.
This supports expecting conversation continuity on a normal attach and
detach. It leaves the numeric PID, the identities used in local registry
and hook payloads, and the Remote Control URL's identifier in 2.1.348
unverified. The documentation distinguishes continuing with `/resume`
or `/teleport` into another conversation from attaching a remote client.
[Remote Control behavior](https://code.claude.com/docs/en/remote-control)
and [conversation persistence and forks](https://code.claude.com/docs/en/how-claude-code-works#resume-or-fork-sessions).

The [earlier mismatch investigation](native-session-mismatch.md)
compared a Herdr report, a Claude registration associated with the
foreground PID, and a separately reported conversation ID. Those values
were not all correlated at one transition. The incident establishes that
Herdr and Claude can disagree. It does not identify Remote Control as the
cause of that earlier discrepancy.

Herdr 0.9.5's installed integration publishes the local session ID from
a main-session `SessionStart` through `pane.report_agent_session`. It uses
the pane and socket environment and excludes subagent frames. There is
no measured Remote Control-specific update to that path. The
[Herdr hook source](https://github.com/herdrdev/herdr/blob/2ecf19a92fc3a7fff75b6ce3655ef04f4625ec01/src/integration/assets/claude/herdr-agent-state.sh#L46)
and [Claude hook payload](https://code.claude.com/docs/en/hooks#sessionstart)
describe the distinct observation inputs.

## Smallest path for Azami

1. **Keep the local conversation as the seat identity.** If a connected
   retest shows that the local conversation and its verified messaging
   endpoint still use A, keep A in the Herdr observation. Correct the
   existing reporter or use the same report path to refresh A if Herdr
   failed to observe it. Preserve current Delivery and Receipt checks.
   This requires no placement change. If every session ID is still A
   after the switch, check foreground, process generation, socket and
   diagnostic evidence before attributing the loss to session identity.
2. **Treat a verified new local conversation separately.** A matching PID
   does not identify a conversation. A command such as `/clear` can change
   the conversation within one pane and process. A Remote Control URL,
   label, or hook environment echo also cannot confer Member authority.
   If the runtime really moves from A to B, use a separately authorized
   placement change with a verified successor. The proposed Member
   rebind has this shape for ordinary Members and explicitly excludes
   recovering the coordinator's own lost seat. That case still needs a
   separately authorized recovery path. Preserve original Delivery
   evidence and send again only when existing non-submission checks
   permit it. [Seat continuity probe](../reviews/seat-continuity-after-clear.md)
   and [Member rebind design](../../openspec/changes/archive/2026-12-27-rebind-member-session/design.md).
3. **Classify the disagreement at the existing checks.** At one before,
   connected, and disconnected observation, record the same pane, native
   hook source and ID, PID and process generation, the matching
   registration and messaging socket, and Herdr's source and ID. Record
   the Remote Control identifier separately when visible. In the
   authorized fixture, send one distinct Azami Message per stage and
   trace its attempt and Receipt. A stored seat that matches Herdr but
   differs from the verified Claude registry fails the existing
   `agent_session_mismatch` check. A changed Herdr binding can fail the
   seat comparison earlier. These are existing refusal paths and should
   remain effective. [Herdr binding construction](../../plugins/herdr/src/observation.rs#L388),
   [Claude registry check](../../plugins/herdr/src/worker.rs#L361),
   and [Worker seat comparison](../../apps/worker/src/delivery.rs#L605).

The authenticated attach and detach, successful remote delivery,
and workspace tests were unexecuted. The local probe did not seat a
Member or connect to an Azami server. The disposable Herdr server
was stopped after observation.

## Follow-up from production transcript metadata

The coordinator observed Herdr still reporting A for the affected pane
after a reported Remote Control connection at about 19:45 local time.
The coordinator also observed an Azami
`client_member_credential_rejected` in that pane. The two transcript
filenames match their respective `sessionId` fields, A and B. I used
only the timestamps, `sessionId`, and record types. No window input or
control operation was performed.

| Approximate local time | Transcript metadata |
| --- | --- |
| 18:01:49 | A contains one `continued-in` record. Its destination was outside the metadata read. |
| 18:57:48 | B contains a `system` record with a timestamp and type absent from A. |
| 19:27:29 | B contains a `user` record with a timestamp and type absent from A. |
| 19:45:42 | A's last timestamped row with its session ID is a `queue-operation`. |
| 20:02:36 | B's last timestamped row with its session ID is a `system` record. B has user and assistant rows after the reported connection. |

B shares the exact timestamps and types of 981 assistant rows and 656
user rows with A. The two IDs are genuinely distinct and the shared
history is consistent with continuation, with B-specific activity
already present before the reported Remote Control connection. A's
last queue-operation timestamp alone does not date an ID change.
The observed A/B disagreement explains why a seat tied to A can fail in
B. These timestamps do not establish that the reported connection
created B or that a separate activation never happened earlier.

### Hook evidence and repair order

The transcript types inspected contain no independently identifiable
`SessionStart` invocation. The current installed Herdr hook matcher is
`^(startup|resume|clear|compact|fork)$`. Claude's public hook reference
lists those sources and does not document a Remote Control source.
The Herdr server log slice covering the reported connection exposed no
session-report record in its available metadata. Herdr 0.9.5 logs
successful routine `pane.report_agent_session` completions at debug
level, so missing records do not establish that no hook ran or that no
report arrived. The available log slice also begins after the
`continued-in` row. The historical source, hook dispatch, report outcome,
and foreground PID and generation at the change remain unverified.
[Claude SessionStart](https://code.claude.com/docs/en/hooks#sessionstart)
and [Herdr request log levels](https://github.com/herdrdev/herdr/blob/2ecf19a92fc3a7fff75b6ce3655ef04f4625ec01/src/logging.rs#L89).

On a future authorized fixture capture, record the hook event, source,
raw ID equality, pane, and attempted report outcome at the first
transition, then compare the accepted Herdr binding and the current
Claude registry and messaging endpoint. An event that never ran needs
an authoritative producer. A matching event that ran with B but did
not update Herdr needs the existing reporter's destination, sequence and
acceptance checked. Do not widen the matcher until the event and its
source are observed.

1. **Refresh the verified pane observation first.** The CLI compares
   the caller's `CLAUDE_CODE_SESSION_ID` with the currently observed
   pane binding before Member credential preparation. B versus A
   explains this refusal if B is the caller ID. The reported public
   code alone does not prove that the specific subreason was
   `CallerSessionMismatch`. [Caller capture](../../apps/azami/src/main.rs#L1919)
   and [caller comparison](../../apps/azami/src/main.rs#L2091).
2. **Recover the placement only if the verified ID differs from the
   stored seat.** Reporting B can fix observation. It cannot itself
   grant B the coordinator's rights. The
   `recover-coordinator-seat` proposal at `41a39280` would allow the
   owning Operator to confirm B on the same enrolled Node and exact
   target, after a complete current observation proves the old binding
   is no longer current. It preserves the Member and Message identities
   and would carry forward only eligible notices with no input
   admission, within their original deadline. It is a design, with no
   successful production recovery observed. PID equality, even with
   process generation checked, cannot grant the old seat's authority
   to a different conversation.

## Follow-up on the continuation marker

### Production metadata

Immediately before the old transcript's `continued-in` row, the sequence
was `attachment` → `cost-state` → `continued-in`. The preceding turn
ended with `system/stop_hook_summary` and `system/turn_duration`, about
two minutes earlier. The two transcripts contain zero `compact_boundary`
rows and zero rows of type `summary`. The earliest rows unique to B
include `system/local_command` and `system/bridge_status` at about
18:57 local time. These subtypes do not identify the command or prove
when B was attached to the pane. The projection used only timestamp,
session ID, type, and subtype. No text or command arguments from the
transcript were inspected.

### Claude Code 2.1.348 and Herdr 0.9.5 fixture

Each operation started from a completed synthetic turn on ID A with
Herdr showing A. The runs used fresh Claude homes, disposable Herdr
servers, the installed Herdr hook, and a loopback Anthropic Messages
stub. A sibling hook captured SessionStart source, compaction trigger,
session ID, and the hook child's `CLAUDE_CODE_SESSION_ID`. The harness
compared foreground PIDs, Herdr pane state, and fixture transcript
metadata. A follow-up prompt confirmed the active local conversation
for all rows with a foreground TUI.

| Operation | Claude ID and process | Hook source and fixture evidence | Herdr after the operation |
| --- | --- | --- | --- |
| `/compact` | A, same foreground PID | `PreCompact(manual)`, `SessionStart(compact)`, and `PostCompact(manual)`. A manual `compact_boundary` was recorded under A. | A through the next turn. |
| Automatic recovery compact after a context-limit error | A, same foreground PID | The stub returned one context-limit error. Claude emitted `PreCompact(auto)`, `SessionStart(compact)`, and `PostCompact(auto)`. An automatic `compact_boundary` was recorded under A. | A through the next turn. |
| `--resume A` after stopping the fixture process | A, replacement foreground PID | `SessionStart(resume)` on A. | A through the next turn. |
| `--continue` in the same disposable project after stopping the process | A, replacement foreground PID | `SessionStart(resume)` on A. | A through the next turn. |
| `/clear`, positive control | B, same foreground PID | `SessionEnd` on A followed by `SessionStart(clear)` on B. | B through the next turn. |
| `--resume A --fork-session`, positive control | B, replacement foreground PID | `SessionStart(fork)` on B. The next prompt's hook and transcript agreed on B. | A, including after the next turn on B. |
| `/background`, continuation control | New B in a separate background process. The fixture pane returned to the shell. | `SessionEnd` on A and `SessionStart(fork)` on B. A recorded `attachment` → `cost-state` → `continued-in`, whose successor field matched B. | B in the post-action pane report, with no Claude process in the foreground. This was session metadata only. |

The hook child's environment matched its payload ID in each scored
operation. Three earlier attempts to trigger proactive compaction by
adjusting the documented percentage and returning high synthetic usage
completed their normal turns without a compact hook or boundary. They
do not establish the behavior of proactive compaction. The successful
automatic trial exercised recovery after a context-limit error.
[Compaction hook triggers](https://code.claude.com/docs/en/hooks#precompact)
and [percentage override](https://code.claude.com/docs/en/env-vars).

### Interpretation and the stale fork

The closest reproduction of the production metadata is background
continuation. It creates a different Claude ID and reproduces the
three adjacent record types on A. This identifies a mechanism that can
produce the marker. The permitted production metadata does not establish
which action selected that mechanism. The tested manual compact,
automatic recovery compact, plain resume, and plain continue preserved
identity. Proactive compact and authenticated Remote Control remain
unverified in this fixture. [Claude background workflow](https://code.claude.com/docs/en/agent-view#send-the-session-to-the-background)
and [resume/fork behavior](https://code.claude.com/docs/en/how-claude-code-works#resume-or-fork-sessions).

The stale-Herdr fork was a separate reproduction. The installed matcher
includes `fork`, and the sibling hook saw the new ID and that source.
Herdr's Claude same-owner replacement allowlist in 0.9.5 contains
`clear`, `resume`, and `compact`. Its replacement check can retain an
anchored ID for a fork report. This is consistent with the stale
observation after the foreground fork. That trial did not trace the
stock report's request and response, and it does not identify the branch
taken during the production incident. The background trial's B report
also shows that a fork source can become visible under a different
pane lifecycle. [Herdr replacement allowlist](https://github.com/herdrdev/herdr/blob/2ecf19a92fc3a7fff75b6ce3655ef04f4625ec01/src/terminal/state.rs#L1385)
and [replacement checks](https://github.com/herdrdev/herdr/blob/2ecf19a92fc3a7fff75b6ce3655ef04f4625ec01/src/terminal/state.rs#L1597).

Keep the difference between a report about a background process and
proof of the foreground route. If a verified foreground fork can still
leave an old ID, the next narrow check is to correlate the stock hook
report outcome with the foreground PID, registry and socket while
preserving Herdr's process checks. After Herdr shows the verified new
foreground ID, recover coordinator authority through the explicit
owner path only when the stored seat refers to the old ID.

The fixture used no regular panes or deployed Azami. No authenticated
Remote Control or production Delivery test was performed. The
disposable Herdr servers and the fixture background process were stopped.
