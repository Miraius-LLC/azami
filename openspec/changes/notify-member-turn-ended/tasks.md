# Tasks

## 1. Confirmed window loss and notice delivery

- [x] 1.1 Verify zero notices across replacement and observation loss for
  30 open-Task windows, then one genuine disappearance on the current
  Herdr generation.
- [x] 1.2 Recheck current placement and open Tasks for a localized direct
  Message. Cover moves, repeated reports, rebind, Team end, restart and
  a planned close preceding rebind. Verify isolated Herdr delivery and
  the existing recovery command.
- [x] 1.3 In an ordinary terminal without Herdr, verify one confirmed
  native window closure and zero notices across observation disconnect,
  restoration, conversation exit and pane reuse. Leave unsupported
  observations disabled.
- [ ] 1.4 Reuse existing Message and Delivery persistence on SQLite and
  PostgreSQL. Verify zero supplemental records when existing rows
  can explain an addressed route, handoff, failure or expiry. Test
  the minimal facts for no coordinator, missing placement and
  otherwise lost evidence at body removal. Verify identity reuse on
  duplicate observations and recovery after COMMIT before wake,
  the send cutoff, Team-end behavior and retention with Team history.
- [ ] 1.5 Drive the existing Role retarget operation under the input
  fence with proven non-submission, waiting without proof, admitted
  input and an unresolved attempt. Verify only proven non-submission
  moves, with the old outcome and reference preserved for unresolved
  input across rotation and restart. Verify authorized Team status,
  original author access, and zero notices about notice expiry or
  failure.

Stage 1 verification uses a real disposable Linux PTY hangup and the
Server's Worker observation RPC. The 30-window fixture records no
notice across Worker replacement or an observation gap and uses both
the complete host layout and the native close report for positive
cases. The SQLite and PostgreSQL 19 fixture covers duplicate
observation, pending placement, reopening the Ledger, promotion to one
Message, body sweep, retargeting after verified non-submission, and
preservation of the previous recipient and input reference on unknown
outcome. It also covers expiry before addressing, Team closure with a
pending fact, and absence of a second notice about an unsuccessful
notice. The Server fixture compares the coordinator and Operator status
views. The storage fixture discards the acknowledgement after an
addressed notice commits, opens a new connection, and verifies the
original Command range and one waiting Message. A confirmed Codex
queue admission before turn start keeps its old recipient and input
reference across Role rotation. The original Member can still read
the sent Message and its body after that rotation, and the Server
fixture reads the original author's Report body through Task history.
A named Team read retains its notice set when a Task cancellation
commits during the read.
The shared fixture replays that cancellation, seats a new Member,
and records a notice for new work before ending the Team. The legacy
path rejects an offer with a different window, reports an admitted
notice as unconfirmed until a Receipt exists, and shows it as handed
off after its body expires.

- **1.4 remaining:** The fixture creates the missing-placement fact
  through the writer, but seeds the no-coordinator fact to verify that
  its recorded reason survives a later placement. It does not exercise
  incident recording with no coordinator. Add an explicit assertion
  that the addressed cases leave zero supplemental rows. Body sweep
  already preserves the authoritative Message and Delivery evidence.
  An outcome with no surviving evidence would need its own test if
  cleanup ever removes those records.
- **1.5 remaining:** Rotate the coordinator while an offer is still
  waiting and neither a non-submission proof nor an input outcome has
  arrived, then verify that the original recipient and reference stay
  pinned. The fixture already covers proven non-submission, accepted
  input before turn start, and an explicitly unknown input outcome.

## 2. Unanswered published Task recovery check

- [ ] 2.1 Arm the existing deadline at publication and make response,
  subscription expiry and notification wake claim the same check under
  `recovery_checks`. Fix all three race orders in tests: subscription
  expires first, wake expires first, and response claims first then
  blocks on storage beyond the deadline. For the expiry winners verify
  one release and one notice while ordinary recovery proceeds. For
  the response winner verify neither expiry path acts, including
  when the response reports capacity or placement waiting.
- [ ] 2.2 Verify no notice from an unpolled subscription, an unarmed
  schedule after restart, a retired generation or a superseded head.
  Use a new published check after restart. When expiry claims first
  and eligibility still holds, verify exactly one notice even if a late
  matching response arrives before the notice writer runs. Verify that
  a duplicate wake or lost notice acknowledgement cannot duplicate
  the notice or authorize more input. Preserve existing display for
  overdue capacity waits without publication and unknown input outcome.
  Verify no full-queue scan is introduced.

## 3. Verified turn completion

- [ ] 3.1 With a supported owned Codex build, capture redacted native
  start and final status, interruption, continuation and structured
  wait. Test an ordinary terminal without Herdr. Verify Stop, including
  a continuing Stop hook, cannot qualify by itself. Keep other
  configurations disabled until equivalent completion and attachment
  evidence is verified.
- [ ] 3.2 Verify a trustworthy Report boundary without a synchronous
  hook round trip or a change to installed Codex hooks and trust. Test
  Progress and Result during the turn, another Task's Report, earlier
  Reports, ambiguous ordering or assignment, cancellation, reassignment,
  replacement, mismatched and overlapping turns.
- [ ] 3.3 Verify end-to-end notice delivery once per Report boundary,
  before the first Report and after a new Report. Cover an ordinary
  reply wait where intervention is unnecessary and the line stays
  factual. Cover structured waits, duplicated events, a
  lost acknowledgement and a turn started by a notice.
