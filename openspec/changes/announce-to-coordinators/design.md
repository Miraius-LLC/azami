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

Start with the owner-keyed `azami_active_team_names` index. If an active
Team can have an owner without a name in the supported ledger, include it
by querying its start event and the absence of an end event using the
ledger's existing indexes. Deduplicate Team IDs before loading state.
Read histories only for these active, same-owner candidates; skip ended
histories at the query boundary. Reuse the existing directory and Message
eligibility rules. Exclude vacant or unbound coordinator roles and
revoked or missing Worker registrations. A disconnected registered
Worker remains eligible. Exclude the acting coordinator's seat for a
coordinator send. An Operator includes every eligible seat. Sort by
immutable Team ID and refuse an empty audience with zero Messages. If a
coordinator is the only eligible seat, explain that no other coordinator
is eligible.

The draft limits below are reviewable starting values for the shared
writer, not measured capacity. Enforce them without new settings.

| Bound | Draft maximum |
| --- | --- |
| Active same-owner candidate Teams examined, then eligible recipients | 64 candidates and 32 recipients |
| SQL statements for a normal send, including transaction control and the existing quota and notice work | 512 total across Prepare and Execute; 512 for a manual lookup |
| Writer fence hold budget | 500 ms per phase, from acquisition to transaction completion |
| Returned application payload | 64 KiB each for send or lookup, budgeted with the longest possible per-recipient notice state |

Use a bounded candidate query with one extra row to detect overflow.
Read registration and quota information in sets keyed by distinct Node
or recipient IDs, and aggregate notice counts once per submission.
Compute a conservative SQL and response bound for the full pinned set
during Prepare, including per-copy writes and the lookup read. Bound
lookup by the same frozen list and read notice evidence in the same
snapshot. A known over-limit audience or plan fails in Prepare before
persisting a preparation or handing out an ID. Do not truncate the
audience or split the write. Use the remaining writer budget as the
database-operation deadline, reserving time for commit. If runtime work
cannot finish before commit, roll back. If a commit was attempted and
its result is uncertain, report same-ID lookup rather than claiming
zero recorded. Prepare cannot promise Execute's runtime under later
load; use the same deadline there.

## Commit and reconcile

Prepare pins the source, digest, deadline, recipient Team and Member IDs,
and placement epochs. A fresh Prepare whose response did not reach the
CLI may resolve again. Once the CLI learns the ID, Execute and any
recovery use the pinned set. At Execute, recheck each pinned seat in
the writer transaction. New Teams do not join. A Team that ended or a
recipient whose placement or eligibility changed before commit causes
the whole write to record zero Messages.

Record one existing private Message per recipient in one submission
transaction. Use the public Command ID only for the first Message in the
pinned order. Allocate random unused internal command IDs for the other
Messages within that transaction, in a reserved namespace such as
`message-announcement-child:`; reject that namespace at external command
ID ingress and check the existing preparation and command-result keys
before inserting. Keep the database unique constraint as the final check.
Mark these rows as announcement children. Store their ordered IDs in the
first Message's intent, alongside its own endpoint and original sender.
Commit the child list, Message rows, bodies, command results and notice
dispositions together. Retain the first row's metadata after body expiry.

Prepare/resume, Execute and manual lookup reject an internal child
Command ID. A child may still have an ordinary Message ID for a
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
| The announcement exceeds a Prepare budget or the write hits a storage or Message quota limit | Explain which limit was reached and show zero recorded on a confirmed refusal. Use the existing quota guidance where applicable; a known too-large audience may use explicit single-Team Messages. |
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
- Refuse a child command at Prepare/resume, Execute and lookup, including
  an attempted external ID collision. Confirm the recipient can still
  read that child's Message without access to sibling receipts.
- Send as a coordinator with peers, as the only eligible coordinator, and
  as Operator. Exercise ended Teams, vacant seats, an offline Worker,
  another owner, and re-seating between Prepare and Execute. Test the
  English and Japanese notices for Operator attribution and absence of
  reply guidance.
- Preregister a PostgreSQL trial for both credentials using a typical
  audience, the draft limits, many ended Teams, and a writer under
  concurrent ordinary work. Record connections, RPCs, SQL statements,
  fence hold time and response bytes separately. Exercise every limit
  with an over-limit case. Check that a Prepare budget refusal and a
  storage-quota refusal record zero, while a full notice queue records
  every Message with the affected notice marked skipped.
