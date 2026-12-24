# Claude 2.1.348 continuation probes

## Clear transition evidence after implementation review

An isolated macOS PTY using stock Claude Code 2.1.348 and disposable
configuration emitted both `SessionEnd` with `reason: "clear"` and
`SessionStart` with `source: "clear"` for one interactive `/clear`.
Both hook processes had a `CLAUDE_CODE_SESSION_ID` matching their
respective payloads. The probe captured only event shape and marker
agreement. Outbound network access was blocked and no real account
credential was present. It exercised the Claude event pair separately
from the Worker and Ledger regression tests.

## Foreground clear and retained callers

The foreground trial reused the disposable PTY, loopback model and
kernel-peer checks from the self-rebind research. After `/clear`, the
Claude PID and native socket inode stayed the same, and the PID
registration showed the new session. The socket peer remained the
foreground Claude process.

| Caller | Seat writes in the scratch model |
| --- | ---: |
| Bash child retained from A after clear | 0 |
| Ordinary shell given B's session marker | 0 |
| Bash from another Claude terminal | 0 |
| Normal Bash from B | 1 |

The scratch model kept the same Member. The retained child still
descended from the foreground Claude process and still used A's
session marker. The trial exercised real Claude and the OS peer
checks. The Worker, Server, and both Ledger backends remain separate
acceptance checks for the feature.

A follow-up inspected the first UserPromptSubmit in B after clear.
Before the fixture explicitly submitted any input to B, releasing the
retained A Bash caused Claude to generate a background-command completion
notification in B. Its hook had a prompt ID, B's session marker and no
Azami Delivery marker. The model only processed Bash probes, so this
did not cause an extra model write. Under the current unmarked-input
rule, this notification would count as use. The probe established the
case for a Claude-generated completion notification in the foreground.
It did not establish a general discriminator for provider-generated
notifications.

A second run compared the completion event with an explicit native
prompt on B. Both had the same hook fields listed in the submission
origin comparison, a prompt ID, and a shell session marker matching
the hook session. The completion type was visible in the prompt text.
The hook supplied no separate origin field.

In another isolated run, B's PID registration contained the field
`version` with value `2.1.348` after the socket peer PID was
rechecked. This puts a version claim on the same registration already
checked for session and socket identity. Azami still needs to compare
that claim with the live foreground runtime before accepting the local
classification.

The Rust relay fixture sends a use report over the private Unix socket
and checks the peer PID and the serialized fields. Its only data is a
session ID and a prompt ID inside the use variant. It exercises the
local transport independently of the Server and does not move seats.

## Submission origin comparison

Use the disposable macOS setup from the
[background lineage trial](../../../../docs/research/claude-seat-lineage.md).
Keep A running, start B with `claude --bg --fork-session --resume OLD.jsonl`,
and verify B's registered messaging socket and kernel peer. Use a
private home, private PTYs, loopback model stub and no Herdr. Record the
full UserPromptSubmit JSON in a private hook log.

1. Send a plain prompt with no Azami frame to B's registered native
   socket. Wait for the prompt hook and the completed turn.
2. Use the job ID returned by the background command with `claude attach`
   in a separate fixture PTY. Submit exactly the same text using the
   attach terminal's composer and wait for its completed turn. This PTY
   input simulated the person's submit. Task and Message control
   deliveries still used only the native socket.
3. Compare keys and values in the two hook payloads. Re-read the
   registration to check that B's PID, session and socket stayed the same.

The two submissions both reached UserPromptSubmit on the same B.
Both payloads contained `cwd`, `hook_event_name`, `permission_mode`,
`prompt`, `prompt_id`, `session_id` and `transcript_path`.
Only `prompt_id` differed. Both values had the same UUID shape.
This single comparison found no source field that could distinguish
interactive input from native input. The native Task and Message
controls each produced one correlated report at the scratch Receipt
listener. Using the full session UUID instead of the background job
ID did not confirm attachment in two initial attempts. Neither
attempt supplied the interactive half of the comparison.

The fields do not establish human origin, even with verified lineage,
process, user and socket. The follow-up trial below uses Azami's own
Delivery correlation.

## Background use comparison

One follow-up trial used the same isolated Claude release and a
background B launched with `--bg --fork-session --resume OLD.jsonl`.
A stayed alive. The kernel socket peer matched B's PID and UID.
The initial transcript sample had not yet exposed the shared records.
After the turns completed, B's transcript included the A seed, copied
record IDs and a parent link to A.

All inputs used B's registered native socket. The scratch SQLite model
started with A's seat and matching Bind/admission facts for the marked
controls. It applied the proposed rule to real Claude UserPromptSubmit
events. The installed Azami hook sent reports to the scratch Receipt
listener, which checked the original Delivery ID, session and token
before acknowledging a match.

| Input | Reports accepted by the scratch Receipt listener | Model placement writes |
| --- | ---: | ---: |
| Framed Task | 1 | 0 |
| Framed Message notice | 1 | 0 |
| Unframed native prompt as an app surrogate | 0 | 1 |
| Replay of the same unframed hook | 0 new | 0 |
| Recognizable frame with a wrong token, on a separate model seat initially at A | 0 | 1 |

The main model made one A→B move and kept the Member. The mismatched
frame produced a hook report, which the listener refused. It still
counted as use in the separate control. The fixture used real Claude,
the installed Azami hook and a loopback model stub. It modeled the
placement writer and admission evidence. It did not use the original
app, Herdr, a deployed Worker or a production Ledger.

The trial shows that an unframed prompt can demonstrate use of B
while A remains live. The background-app case remains outside the
foreground-only release. The historical input and a product seat
transfer remain unverified.

The wrong-token control above exercised the earlier classifier. Under
the current specification all marked inputs leave the seat where it is.
The control's rejected Receipt remains relevant.

## Initial background hook

Two follow-up runs used Claude Code 2.1.348 with a disposable
`bg-spare` fork and no Herdr. For the first unmarked B prompt, a
diagnostic hook opened a scratch Unix socket and forwarded only the
prompt ID and session claims. The scratch listener assigned an ingress
sequence, checked the kernel caller UID and process ancestry, looked
up B's PID registration, and connected to its registered native socket
to validate the peer. The installed Azami hook ran separately against
the scratch Receipt listener.

Both runs received B's first prompt ID and matching session marker.
B's registered PID, native socket peer and the hook's ancestry agreed.
The copied seed marker used as the fixture's lineage indicator was
absent from the first transcript read and available on a later read.
The fixture retained the original prompt ID and ingress sequence
without waiting for another prompt. The stock hook sent no report to
the Receipt listener for this unmarked input.

The copied marker was a fixture indicator. The scratch relay was not
a product Worker and the runs did not measure the time from hook
ingress to sufficient production evidence. The real Worker must
verify the bounded hold, cross-Team placement scope, and native
delivery with both Ledger backends.

## Worker, Server, and Ledger acceptance

The macOS acceptance fixture used Claude Code 2.1.348, Herdr 0.9.5,
a private home and PTYs, and a loopback model stub. Claude's process
sandbox restricted network access to loopback. The fixture used real
Azami Worker and Server processes and separate disposable SQLite and
PostgreSQL 19 Ledgers.

- The Worker observed the initial Claude binding before two Teams seated
  that conversation. A foreground fork moved both placements.
  An unmarked native peer prompt moved them back to the original
  branch. After a foreground clear, both seats stayed in place until
  an explicit prompt. An ordinary resume in a new foreground pane
  moved both placements again after the prior process exited.
- Ran an ordinary Member command from inside the seated Claude process.
  Sent a Task and private Message through Azami's native route. For
  those deliveries and move notices, the hook's receipt matched the
  original Delivery, native session, Bind digest, and input admission
  on both backends.
- Started a real background command and cleared the foreground before
  it completed. The resulting Claude completion hook left the two
  placements unchanged. A detached fork could neither move the seats
  nor run a seated Member command. A new Task reached the resumed
  foreground recipient. The detached hook log contained no framed
  delivery for that Task.
- Replaced the Worker while both foreground branches were still live.
  The new connection reported a fresh binding revision. The tested
  move required a fresh peer prompt. A separate run exercised the
  managed host's receipt socket, authenticated child bridge, and
  delivery child with the real Server. That fixture invoked the host
  directly in a private directory and did not start a LaunchAgent.
- Withheld the fixture's native peer socket on the first fork prompt.
  Restoring the socket after expiry caused no move. A fresh prompt
  whose peer reappeared inside the window moved the original seats.
  A same-UID hook process outside Claude's ancestry could not claim
  the fork.
- Interrupted the continuation reply before dispatch, then after
  committing a fresh prompt. The Worker used the read-only lookup
  each time. The first lookup had no result and the second returned
  both committed Teams. The Ledger recorded one move and one
  notification per Team for that prompt.

The ordered-intake test delays one hook behind a newer hook, verifies
the original prompt ID and sequence, and drops held evidence after
expiry. Receipt tests check the same-user socket, body-free wire shape,
and exclusion of valid, unreadable, and unverifiable Azami markers.
Herdr tests check matching process launch identity, runtime version,
missing native evidence and unsupported configurations. The Server
projection test makes a replacement launch with the same session ID
invalidate the old revision.

The two-backend continuation contract checks one transaction covering
multiple Teams, a conflicting Team, subsequent scope, Worker
authentication, lookup after rollback and commit, and older-order
rejection after use of the current branch. It lets an old Member
Message write and old input admission compete with a held continuation
commit. The old attempts fail and the pending notice has one successor
on the replacement seat. Existing rebind and Delivery tests exercise
the shared writer's definitive non-submission evidence, admitted or
uncertain attempts, original late Receipts, notice deadlines and retry
state, and Coordinator and Owner authority.
