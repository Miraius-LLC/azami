# Design

## Context

R59 reproduced on a plain macOS terminal with Claude Code 2.1.354. The
Claude registration had changed from A to B while the Ledger still seated A.
When the Server already knew B, it withheld the body. When a stale offer
for A reaches the Worker first, the live Session check can refuse it.
Those delivery checks protect the intended recipient. The missing step
is a verified change of placement.

The current clear handlers retain lineage for a later unmarked prompt
and require a qualified plugin pane. Plain Claude observations already
publish an independently checked foreground launch and the live
Session binding. In an isolated 2.1.354 probe, the B hook had a matching
session marker and a transcript path, but no prompt ID or transcript file
at the time of the hook. With a prior turn in A, B's transcript appeared
after the hook, before input. Clearing a just-seated A with no prior
prompt left both transcripts absent at that point. These are macOS
observations. Qualification still needs both terminal paths and the
target platforms. The
[Claude hook contract](https://code.claude.com/docs/en/hooks#sessionstart)
describes the lifecycle events and asynchronous transcript writes.

## Goals and scope

Move eligible seats after a verified foreground `/clear` without waiting for
a prompt. Support plain terminals and qualified plugin panes. Use the
existing continuation writer, placement revisions, and Delivery rules.
Fork, resume, detached sessions, replacement processes, and changes of
terminal continue through their existing paths.

## Decisions

### Pair clear hooks from the same live launch

- Use the installed local hook relay for `SessionEnd(reason=clear)` from A
  and `SessionStart(source=clear)` from B. Capture the peer UID, PID,
  provider session marker and process ancestry while each hook is
  connected. Match End against a previously observed live A. A late End
  can use that captured A if the provider registration has already advanced.
  Resolve B from its live registration and corroborate the native socket
  peer. Require distinct Sessions, the same foreground Claude process
  (PID, start marker and boot identity), the same terminal instance and
  the same published target. Neither a session marker nor a matching
  window ID is sufficient by itself.
- Plain uses the controlling terminal and its recorded leader generation
  from the native route. Read the PID-owned registration again and verify
  the socket peer, running version and transcript identities from the
  qualified local configuration. The qualified path uses the adapter's
  current pane plus the Worker's existing terminal peer, foreground
  process and registration checks. Keep the published binding namespace
  in both paths. A provider alias change during the pair needs a fresh
  verified transition. Never merge two seats based on a shared PID or TTY.
- Assign ingress order before verification can suspend. The Start's order
  participates in the same ordering as prompt-based claims. Use the
  existing bounded, volatile clear-pair evidence and consume a pair once.
  Keep one absolute deadline from End ingress through observe and
  commit, using the existing two-second clear window and suspend-aware
  freshness checks. Order is taken at ingress even if one verifier
  completes later. Discard incomplete, superseded or expired pairs and
  evidence from a replaced Worker generation. Require the clear's exact A
  as the current lineage head. A delayed pair cannot move a different head.
- Require one uninterrupted change from A to B on the same launch.
  One direct observation of B may precede the Start hook. Bind it to the
  pending change and confirm that it is the Session in Start. A third
  Session, a reversal to A after the observed change, an authenticated
  non-clear lifecycle transition, a second unmatched clear, or loss of
  observation continuity invalidates the pending End. A late Start or
  late completion of asynchronous evidence cannot revive it. At ingress
  associate lifecycle hooks with the launch using the captured local
  caller evidence. Record the event in launch order before waiting for
  registration, peer or transcript verification. An intervening hook
  from that launch blocks consumption of the older End while its
  classification is pending. An invalidating transition closes that
  pair, so a missing Start for B cannot let a later Start for C use End
  A, even if C is verified first. Keep this check within the original
  deadline and generation. Seeing the same unchanged Session again
  does not invalidate it.
- A clear-end and clear-start pair alone cannot distinguish a direct
  A-to-B clear from A-to-C-to-B when every hook and observation for C
  is lost. Require independent evidence that ties End and Start to one
  transition, or a provider continuity guarantee that exposes a gap in
  that interval. A gap invalidates the pair. Matching launch, window,
  order and deadline cannot fill that gap.
- Acknowledge capture to the hook after obtaining the process evidence.
  Hook acknowledgement is distinct from a committed placement. Let the
  existing refresh signal local readiness when the verified B route is
  available. Use the accepted observation reply to signal the Server's B
  revision to the claim. Recheck the current target immediately before
  Commit. Use the same deadline for both signals. An observation gap that
  invalidates the source leaves the seat for the existing recovery path.

### Keep unfinished transcripts out of the prompt trust path

Use the current file pin when a transcript exists. Open it by the existing
local lookup and keep its device, inode and creation identity. A known file
pin still has to match. For a verified same-launch clear with no file yet,
allow a branch bound to its exact window, Session and launch. Store a
distinct no-transcript state in the existing branch transcript column.
That state contains no purported transcript identity. No file is created
by Azami. Distinguish a positively absent file at the uniquely resolved
local transcript path from unavailable evidence. Ambiguous candidates,
access or I/O errors, a registration mismatch, and a failed file
identity check are unavailable evidence and block the claim. A
hook-supplied path cannot establish either a file pin or absence.

A branch in this state can be the exact source of another verified clear
in the same live launch. It cannot prove ancestry for a prompt-driven
fork or resume. The existing writer may replace the state with the verified
file pin when a qualified unmarked prompt runs on that exact current
branch and launch. Compare and record the pin inside the existing write.
A known file pin is never downgraded to the no-transcript state. Existing
Readers retain the established placement and Delivery Event formats.
An older Server after a rollback cannot use a branch with no file pin as
prompt ancestry.

### Use the existing placement writer and fence Delivery by Session

Keep Observe, Commit and read-only Lookup on `ClaimContinuationSeat`.
Add an explicit clear evidence kind to the existing request and negotiate
it with a new capability. A legacy request with the field absent keeps
its prompt semantics. Mixed peers continue to use that path. The Worker
sends clear claims only to a Server that accepts the new kind. Bind the
kind to the scope and replay identity while preserving old prompt intent
digests. One Worker-generated UUID identifies the accepted pair across
Observe, Commit and Lookup. It fits the existing request correlation and
deadline fields without requiring a Claude prompt ID.

For a clear claim, retain A's observed window ID alongside its binding
and foreground launch in the Server's existing generation-scoped
foreground history. Use the A observation that precedes the transition.
A later observation of B, reuse of a pane ID, or an older history entry
with a convenient window cannot supply A's window. Missing or ambiguous
A evidence is insufficient. The Server compares the nonempty window ID
from that observation, the committed window of each source placement,
and B's current observed window ID. All three must agree, along with
the published target and launch. Exclude a placement with missing or
mismatched window evidence.

Pin that comparison to the Observe scope and repeat it under the
continuation writer with the exact A head, intended placement Events,
and current B revision. A change between Observe and Commit cannot move
the seat. Use the existing seating window update in that transaction to
keep the same Member, Role and window address on the new placement. The
usual Team conflict handling and continuation notice still apply.
Reconcile a lost reply by Lookup of the original intent without another
write. There is no new RPC, event version or migration.

A is retired for new commands and offers when the move commits. Direct
Message claims and fenced Begin still compare the exact Session and
placement. The Worker revalidates the live socket and binding immediately
before input and sends a frame naming the intended native Session. A
version must show that stock Claude rejects stale-session input during
a clear in two independently controlled cases:

1. Pause an A offer after the Worker's final target check and before any
   byte is written. Wait for B to be live, then release the old send.
2. Write an incomplete A frame on the verified socket, then complete the
   frame on that connection only after B is live.

In both cases, assert zero old input in A, B and a separate live control
window, then verify one full new Message in B. Use the Rust fixture's
lifecycle, registration and input observations with absolute deadlines.
Record which signal proved each ordering. A case that cannot exercise
the intended ordering leaves that version, OS and route unqualified.
These tests cover the interval between the final Worker check and Claude
consuming the frame.

Keep accepted, unknown and started input and late Receipts on the
original Delivery. Use the current successor rules for definitively
unsent work and eligible unadmitted notices. After commit, wake the
normal dispatch path for B. New Messages addressed to the moved Member
must go to B once. During the interval before commit, leave delivery
decisions to the current placement and existing mismatch handling.
A completed hook alone is not a delivery-ready signal. Extend the isolated
stock Claude Rust fixture delivered by R61. It waits for the Server placement
before sending its positive Message and separately tests a stale offer during
the transition. Run the same fixture assertions against the R61 baseline
before the R59 product change and against the fixed build. This isolates the
delivery behavior from the fixture migration.

### Qualify clear independently of prompt use

Replace the single version constant with one source of verified behavior
by version and operation. Keep 2.1.348's existing prompt-classification
eligibility. Target 2.1.354 for clear, per platform and observation path
where the real-provider fixture passes. The clear profile validates the
lifecycle pair, matching local hook callers and foreground identity,
before-prompt identity with or without a transcript, and rejection of
stale-session input. It must also distinguish a direct clear from the
case where no lifecycle hook, observation, or End for an intervening
Session reaches the Worker. In the negative fixture withhold every C
signal on those channels and verify that independent transition evidence
or a continuity gap still prevents the claim. If a version, OS and path
cannot make this distinction, leave automatic clear disabled for that
combination, including 2.1.354 until qualified. The positive fixture must
still move the seat on a direct clear. Declare verified version, OS and observation path
combinations in one source shared by both Worker paths. Reuse the same
Rust acceptance fixture with the candidate Claude executable supplied
through `AZAMI_TEST_STOCK_CLAUDE_BINARY`. Check the observed version and
path before attributing a pass. Prompt eligibility on 2.1.354 requires the
existing unmarked-input and automatic-completion controls independently.
Do not infer support from a version range, a matching JSON shape, or official documentation
alone. Keep an unsupported or unknown version out of the automatic move
and retain the existing explicit recovery path. No operator-maintained
list or runtime probe is needed.

## Risks and trade-offs

The same-launch proof permits a clear before either conversation has a
transcript. Until a file pin is established, the placement supports ordinary
delivery and further verified clears on that launch. A fork or resume
still needs its existing transcript proof. Two clears can overlap. An older claim cannot commit after B stops being current. When
the second clear starts before its predecessor becomes the committed
head and the Worker cannot match the exact seated source, leave the
seat for explicit recovery. Chaining across an uncommitted intermediate
placement is outside this first change.
