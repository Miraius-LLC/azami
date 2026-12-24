# Design

## Command and authority

| Intent | Command |
| --- | --- |
| Send from a coordinator seat | `azami message write --all-coordinators [--team SOURCE]` |
| Send as Operator | `azami message write --operator --all-coordinators` |
| Look up a coordinator's write | `azami message write --team SOURCE-ID --command-id ID < /dev/null` |
| Look up an Operator's write | `azami message write --operator --command-id ID < /dev/null` |

New sends use bounded stdin. The destination flag conflicts with a
positional destination, `--member`, and `--command-id`. Operator mode
accepts announcement send and lookup and has no source Team selector.
`--all` is the short spelling of `--all-coordinators`.
Default to the verified seat and use `--team` to disambiguate. Check
arguments before reading stdin or connecting. Keep the selected authority
on refusal.

With either credential, an uninterrupted send or manual lookup uses one
transport and two RPCs, Prepare and Execute, with zero per-recipient RPCs.
Scope the existing Operator authentication to announcement send and lookup.
A coordinator keeps the existing pane/session proof, writer-fenced seat
check, and final live proof check. Recheck the same coordinator placement
and owner at commit.

Extend only the Message sender type to represent the existing Member
placement or an authenticated Operator ID. Carry that distinction through
the intent, Message row, receipt, and notice. Keep Member authorship and
replay as they are. Place each Operator-authored Message event on its
recipient Team, with `actor_kind = operator` and `actor_operator_id` in
the existing ledger fields. Extend the versioned Message event decoder and
replay to accept Operator attribution for this event and check ownership
against the Team at that point in history. The Operator ID lives in the
event actor fields; the event payload does not repeat it. Operator notices
identify the sender as Operator. Do not create a seat, sender Team,
Operator mailbox, or general Operator body-read permission.

## Select and bound the audience

Use the owner-keyed `azami_active_team_names` index for named Teams.
Include unnamed Teams from their owner-bearing start events, excluding
Teams with an end event using the ledger's existing indexes. Apply the
owner and active filters to the combined set and deduplicate by Team ID.
Fetch at most 65 candidate IDs across both paths. If the 65th exists,
refuse the whole announcement before reading any Team history. This
bounds candidate replay even though the unnamed path may scan historical
event rows.

Replay only the selected active Teams. Reuse the existing directory and
Message eligibility rules. Exclude vacant or unbound coordinator roles and
revoked or missing Worker registrations. A current Worker observation of
a different, verified session also excludes the previous coordinator
seat. Keep the seat eligible when that evidence is absent, including a
missing pane, missing session, or continuity-only observation. Exclude
the acting coordinator's seat for a coordinator send. An Operator
includes every eligible seat. Sort by immutable Team ID and refuse an
empty audience with zero Messages. If a coordinator is the only
eligible seat, explain that no other coordinator is eligible.

Prepare enforces 64 candidate Teams and 32 eligible recipients without
new settings. The 33rd eligible seat causes a whole-write refusal
before persisting a preparation or handing out an ID. The write never
truncates or splits the audience. Read registration and quota information
in sets keyed by distinct Node or recipient IDs, and aggregate notice
counts once per submission.

Use the existing operation and preparation deadlines and transport size
limit. Check that the pinned IDs, wire framing and longest notice state
fit the existing response limit before reserving if field bounds alone
do not establish a fit. Read a confirmed lookup from the frozen list
under the same transport contract.

The trial targets are at most 512 SQL statements for a normal send
across Prepare and Execute, 500 ms of writer fence hold per phase, and
64 KiB per encoded send or lookup response. Use them to assess the
measured path. There is no runtime SQL counter, independent response
limit, or additional writer timer. Measure acquisition wait separately
from hold time, which includes transaction completion.

## Commit and reconcile

Prepare pins the source, digest, deadline, recipient Team and Member IDs,
and placement epochs, along with the IDs skipped for missing coordinator
seats. Send and lookup report the same skipped IDs. A fresh Prepare whose response did not reach the
CLI may resolve again. Once the CLI learns the ID, Execute and any
recovery use the pinned set. At Execute, recheck each pinned seat in
the writer transaction. New Teams do not join. A Team that ended or a
recipient whose placement or eligibility changed before commit causes
the whole write to be refused.

For a terminal Execute refusal, including a deadline reached during
submission, use the existing Message savepoint and preparation closure.
While holding the same writer fence, roll back the submission writes,
close the preparation and commit that closure before confirming zero
recorded. A delayed Submit under that ID then cannot commit. If the
server cannot confirm the closure or the result of the submission
commit, report the outcome as unknown and give the same-ID read-only
lookup command.

Record one existing private Message per recipient in one submission
transaction. Use the public Command ID only for the first Message in the
pinned order. Allocate random unused internal command IDs for the other
Messages within that transaction. Check for collisions against existing
preparations, command results and older Event command IDs before
inserting. Keep the database unique constraint as the final check.
Mark these rows as announcement children. Store their ordered IDs in the
first Message's intent, alongside its own endpoint and original sender.
Commit the child list, Message rows, bodies, command results and notice
dispositions together. Retain the first row's metadata after body expiry.

Prepare/resume, Execute and manual lookup reject a Command ID recorded
as a child. The persisted child marker determines refusal. A child
may still have an ordinary Message ID for a
recipient's authorized read; that ID confers no write or lookup
authority. Send and lookup expose only the original Command ID and
the ordered recipient endpoints and notice states, without child IDs.
The server may return recipient Message IDs only through the existing
authorized Message read and notice channels.

For lookup, authenticate the original sender first and read the first
Message and all its frozen children from one snapshot. Use the current
verified original Member placement or the original authenticated
Operator, even when the first recipient's Team has ended or its seat
changed. The first recipient supplies no lookup authority. A sender
who lost the original seat cannot look it up; do not suggest a new
send. The stored recipient list remains the same when notices change or
bodies expire. Manual lookup only observes recorded, pending, or
unavailable state. CLI recovery inside the original send may renew its
proof and resubmit once with the original ID and body, within the
original deadline and without resolving the audience again.

## Notices and diagnostics

Charge the sender's existing write limit once and enforce existing
per-recipient and Server-wide body and recipient limits for every copy.
Register notices in Team ID order at Submit. Once a seat obtains capacity
and gets a notice, later seats on the same Node, pane, and session receive
their Message without a notice row. Return `not_registered` for those seats
on the send and on lookup. A seat skipped for capacity does not prevent the
next seat on the same binding from getting the notice.

Reuse the existing native Message notice and its one read command. Include
the sender kind and announcement marker in the notice so both languages
show attribution and omit reply guidance. A sender can put a plain
reply address in the body. Existing Delivery recovery handles each
notice. A notice failure does not request another send.

| Refusal or outcome | Explanation and next action |
| --- | --- |
| Invalid input | Explain accepted arguments or body constraints and show `azami message write --help`. |
| Missing, ambiguous or unauthorized source | Explain the required authority. For a seated invocation, offer `azami member show self`. For an Operator invocation, explain the credential failure within Operator mode. |
| No eligible recipients or a pinned placement changed | Distinguish the two causes and show zero recorded. Offer `azami team list` or `azami team list --operator` for the selected authority. |
| The announcement exceeds a Prepare audience limit | Explain the limit and show zero recorded. Offer `azami team list` and explicit single-Team Messages for a seated coordinator. For an Operator, offer `azami team list --operator` and suggest asking a coordinator to relay it. |
| The write hits a storage or Message quota limit | Explain which limit was reached and give the existing quota guidance. Show zero recorded after the preparation closure commits. |
| Outcome unknown or pending | Offer only same-ID read-only lookup. If still inconclusive, suggest checking with intended recipients on an existing authorized channel before deciding whether to send again. |
| N recorded, one or more notices missed | Show N recorded and each notice state, including capacity skipped, expired, suppressed or uncertain. Explain that the original recipients can use `azami message read` within retention. Give the sender the same-ID lookup. |

Retain existing classification, exit, retry safety, localization and
redaction conventions. Diagnostics omit bodies, credentials, session and
pane identifiers, and other owners' data. Receipt evidence does not mean
a person read the Message.

## Acceptance to verify before implementation is accepted

- For each credential, lose the Submit reply and look up the original ID
  after the first recipient's Team ends and, in a separate case, after
  its coordinator changes. Change notice states and expire bodies.
  Assert the same ordered recipients, current notice states and no writes.
  Test a caller who lost the sender seat or has a different Operator ID.
- Refuse a recorded child command at Prepare/resume, Execute and lookup.
  Force an ID collision with an existing command, including an older
  Event without a command-result row. Confirm that an ordinary ID with a
  similar spelling remains usable and the recipient can still read the
  child's private Message without access to sibling receipts.
- Force a deadline failure after submission writes have started. After a
  confirmed zero result, submit the same ID late and verify zero Messages
  and notices. In a separate case, lose confirmation of preparation
  closure and verify that the CLI offers only same-ID lookup.
- Send as a coordinator with peers, as the only eligible coordinator, and
  as Operator. Exercise ended Teams, vacant seats, an offline Worker,
  another owner, and re-seating between Prepare and Execute. Test the
  English and Japanese notices for Operator attribution and absence of
  reply guidance.
- Test 65 active candidates with named and unnamed Teams mixed and no
  history reads. Test 33 eligible seats from at most 64 candidates.
  Both cases must refuse the entire write in Prepare and record zero.
- Preregister a PostgreSQL trial for both credentials with typical and
  maximum audiences, with a long active history amid many ended Teams,
  and with concurrent ordinary writes. Verify ended histories are never
  replayed. Record rows scanned, connections, RPCs, SQL statements,
  fence acquisition wait, fence hold time and encoded response bytes.
  Verify that the longest supported IDs fit the existing transport.
- Check that storage-quota refusal records zero after closure, while a
  full notice queue records every Message and marks the affected notices
  as skipped.
