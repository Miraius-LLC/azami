# Design

## Command and authority

| Intent | Command |
| --- | --- |
| Send from a coordinator seat | `azami message write --all-coordinators [--team SOURCE]` |
| Send as Operator | `azami message write --operator --all-coordinators` |
| Look up a coordinator's write | `azami message write --team SOURCE-ID --command-id ID < /dev/null` |
| Look up an Operator's write | `azami message write --operator --command-id ID < /dev/null` |

New sends read the same bounded stdin as direct Messages. The destination
flag conflicts with a positional destination, `--member`, and
`--command-id`. Operator mode accepts only announcement send or lookup and
has no source Team selector. Default to the verified seat and use
`--team` only to disambiguate the acting Team. Validate combinations
before reading stdin or connecting. Never switch authorities on refusal.

Use the existing Formation Prepare/Execute and Message lookup. Authenticate
the Operator using the existing Operator credential path on both calls.
Admit it only to this Message destination and lookup, then pass a typed
Operator source to the same Message write transaction. Do not construct a
fake Member, Worker, or source Team. A coordinator continues through the
existing pane/session proof and writer-fenced seat check. Revalidate the
same active coordinator placement and owner at commit, with the existing
final live proof check. Operator provenance contains the authenticated
owner ID. Persist it in the intent and in a typed Message event payload;
place each Operator-authored Message event on its recipient Team. Follow the
existing Event compatibility policy. A coordinator-authored event keeps the
existing source Team and Member provenance.

## Destination and record

Derive the owner from the authenticated Operator or acting Team. Under
the Prepare writer fence, enumerate same-owner Teams on this Server using
the same active-Team and coordinator-seat rules as the directory and Message
resolver. Ignore ended Teams. Exclude vacant or unbound coordinator seats
and revoked or missing Worker registrations, without consulting live
observations or connection state. Allow the sender's own coordinator seat.
Sort by immutable Team ID. Return a typed empty-destination refusal if no
seat qualifies. Do not expose other owners' Teams or reasons.

One preparation pins the typed source, body digest, deadline and all
recipient Team IDs, Member IDs and placement epochs. A fresh Prepare
after an unobserved Prepare response may resolve the set again. After the
CLI learns the ID, resume and reconcile that ID alone. Execute checks
each pinned recipient under the writer fence. Newly started Teams do
not join this write. A pinned Team that ended, lost its coordinator, or
changed placement before commit makes the whole write fail with no
Message recorded. This gives the caller an unambiguous distinction
between a rejected write and an accepted write whose notices differ.

Write one existing private Message per recipient in a single submission
transaction. Use the public Command ID for the first, deterministically
ordered recipient and derive disjoint internal child IDs from that ID
and ordinal. Store the frozen recipient list in the first Message's
existing intent as the durable lookup index. Every Message gets its
own existing command result, receipt, body and notice row. Keep the
lookup index with Message metadata after body expiry. The first row is
the lookup anchor, never a separate Message or Delivery. A child ID
cannot start, resume or authorize an announcement lookup. A recipient
sees only their own Message through the existing read path, never the
lookup index. Operator lookup grants receipt access to the original
Operator, without a new Operator mailbox or broader body access.

Reuse existing body accounting and per-recipient limits for every copy.
Count one announcement against the sender write limit, using typed
source identity and counting only the root row. Hold the writer fence
through Message recording, command results and notice dispositions.
Rollback on storage or quota failure; there are no partial Message
commits. Read the recorded outcome before considering target changes.
Unknown or pending outcomes lead to the existing same-ID lookup, never
to a fresh send or recipient re-resolution.

## Notices and diagnostics

Use the existing native Message notice and one read command per
recipient. Suppress reply-command guidance for an announcement. Any
reply address is plain body text supplied by the sender. No new delivery
queue, rerouting, retry by the sender, or reply state is needed.

Return the original Command ID and ordered per-recipient Message IDs
and notice states on send and lookup. State that Messages were recorded.
Show pending, deferred, capacity skipped, expired, suppressed, input
unknown or receipt evidence as notice outcomes; never imply that the
person has read a Message. An eligible offline recipient can later read
their private Message with the existing retention rules. A failed notice
does not cause a resend.

| Refusal or outcome | Explanation and next action |
| --- | --- |
| Conflicting arguments or invalid body | Explain which inputs are accepted and show `azami message write --help`. |
| Missing, ambiguous or unauthorized source | Explain that a current coordinator seat or authenticated Operator is required. Offer `azami member show self` or the explicit Operator form as appropriate; do not imply that the caller may acquire Operator authority. |
| No eligible recipients or a pinned recipient changed | Say that zero Messages were recorded and why. Offer `azami team list` with the same authority; retry a fresh write only after reviewing the intended audience. |
| Quota or capacity rejection | Explain which established limit was reached at the caller's visibility level and give the existing wait or capacity guidance. State that zero Messages were recorded. |
| Unknown or pending write | Give only the same-ID lookup for that authority. If lookup is inconclusive, suggest checking with intended recipients through an existing authorized channel before deciding to send again. |
| Recorded Message with missed notice | Show the per-recipient state. Explain that the original recipient can use `azami message read` while retained. |

Retain existing error classification, retry safety, localization and
redaction conventions. Do not include contents, credentials, session or
pane identifiers, or other owners' data in diagnostics.
