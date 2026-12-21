# Design

## Entry and initial draft

Reuse the existing Herdr action, tabs, and keyboard
navigation. Read `focused_pane_id` from the Herdr launch context. Resolve
its live agent session with the same local Worker provider used by CLI
creation. Resolve the Server and Worker credential through the existing
Worker configuration and saved enrollment. The context is a pane selector.

## Trust boundary

Picker is a human-operated screen. Its terminal can use the saved
Operator credential to read Teams. Launching Picker performs reads only.
Any Operator write exposed in Picker must require an explicit human
confirmation key in the screen. Initial Team creation uses the enrolled
Worker and requires the existing review and confirmation.

Herdr can open the action on behalf of an agent and can present Picker
in a regular pane that the pane API can observe and operate. An agent
that launches Picker and then drives it using Herdr input automation,
including send-keys, violates Azami's rule against typing into windows.
The same rule applies to a regular pane. Picker relies on this rule and
does not attempt to distinguish hardware keystrokes from injected ones.

Use the shared enrolled create picker read to show eligible vacant
windows. The first stage uses the launching agent window for the
coordinator, as required by the shared create command. Other Roles may use
other eligible windows returned by the Server. Show the restriction when
choosing the coordinator. Keep the Formation's declared Role order.
Open `formation.toml` automatically if it exists and is valid in the
invoking directory, and allow choosing another file with F. The TOML
explains which Roles can be seated. Keep the chosen file contents for
confirmation. N edits the required Team name.

## Confirm and submit

Enter opens one review with the Team name, each assigned window, and each unseated Role.
Escape returns to the draft. The review requires at least 40 columns and enough height to show all
seats at once. A smaller window prompts the user to enlarge it and blocks
confirmation. C on the complete review creates a single command
with the exact confirmed pane IDs,
session IDs and binding revisions. The Server owns enrollment, vacancy,
and the final binding checks and commits the Team and seats together.
Refresh removes only choices whose bindings changed.

Display the committed name and immutable Team ID. Keep the input after a
definitive refusal and offer a next action, such as changing a duplicate
name or refreshing changed windows. An uncertain outcome retains the
original command and intent in memory. Offer read-only lookup with those
values. A missing or unavailable lookup keeps the outcome uncertain.
Display the immutable Team ID so the user can check it if they close the
popup. No popup-specific durable record is needed for this stage.

## Existing views and deferred work

The enrolled picker requests a fixed guide as part of create. The storage
writer registers it against the committed create command and original
coordinator binding. It uses the same queue, lease and native input gates as
Message notices, without creating a mailbox Message or a general Worker send
authority. Registration rolls back to a savepoint if it fails. Lookup reads
the original create result without registering a guide. The popup reports
Team success independently and gives the skill command if the guide is absent.
The Server checks the current Worker generation's capability under the same
observation guard as the final seat checks. Only a supporting generation can
cause a guide to be registered. Guide offers also require the capability at
reservation time. Pending guides and ordinary Message notices have independent
global and per-recipient limits. A guide waiting for a compatible generation
keeps its original deadline. The Worker rejects malformed offers and unknown offer
types before input admission and continues consuming its current stream. The create request uses an optional field that earlier
Servers can ignore while returning the same committed create result.

The guide's text uses fixed localized wording and a Team ID with a `run:`
prefix followed by 1 to 64 ASCII letters, digits, hyphens, or underscores.
The Server validates the ID when registering and offering a guide, and the
Worker validates it before rendering. The popup can still show the Team name.

Teams retains its existing authorized reads and Settings its existing
read-only view. Popup recovery across process
restarts, an editable Settings view, a Team purpose field, and a coordinator
on a different window are separate work.


## Location and activity

The Herdr plugin uses the invocation context and one local session snapshot
to order windows by tab and read their activity. It compares canonical Git
common directories for the invoking workspace. The interface cycles location
with L and refreshes the snapshot with R. The centered popup leaves focus restoration
to Herdr.

The CLI matches local display rows to the existing authenticated Worker
picker response by Node and pane. It keeps the Server's binding revision for
confirmation and identifies the invoking window's Teams and Roles from
current seat rows and the placement Events that establish each Role.
The Server checks the live observation's generation and revision when
returning those seats. The selected Team's history is validated when
preparing the Member credential or reading Team status. Status and the
seating view can reuse the same validated snapshot.

## Add from a seated window

Discover the opening session's seats and use a Member credential bound to
the selected Team for the roster and add-only write. Saved Operator
credentials stay confined to the existing inspection views. The draft
pins the Server's seating and binding revisions. The confirmation owns
one Command ID and the same resolved changes for retry and lookup.

Formation notifications are derived from the recorded seating outcome.
The renderer returns each recipient and that seat's individual text. The
writer reuses the recorded bindings and registers the messages before
committing seating. The current renderer supplies only the coordinator's
text. Window names and activity are display metadata from current
Server observations. Each recipient has a savepoint for notification
failure. Replay does not enqueue a second notice for any recipient.
Confirmed input and Receipts use the existing Message path. Picker shows
unconfirmed delivery separately. A request without a notice language
retains the older behavior.

## Close from a seated window

D shows the current Coordinator the Team, seat count, and unfinished Tasks
from an authorized status snapshot. If the snapshot is incomplete or the
Server reports a closure blocker, the review offers refresh and no confirmation.

C submits the same Team close operation as the CLI. The writer checks the
existing closure rules before registering one localized Message for each
current seat. The Server waits up to five seconds for the existing delivery
path to report handoff, then runs the ordinary Close check again. The
result lists seats whose handoff was unconfirmed. If Close is definitively
refused, the Server records a correction for seats that had an advance
Message. Advance and correction Messages have separate IDs derived from
the Close command and recipient. A replay cannot register either twice.
Window and conversation ownership remains with Herdr.

The Close writer compares current placements with the placements captured
when the advance notices were recorded. A change requires a fresh review.
On a definite refusal, the existing Message expiry and offer withdrawal
stop unsent advance notices. The correction goes to current Members whose
previous notice was or might have been handed off. A recorded turn start
counts as handoff. The result distinguishes unconfirmed corrections,
a replay with unknown per-seat outcomes, and a Server without notices.

If the same Member moves to a different window just after the correction is
recorded, the correction can reach the new window and that seat counts as
confirmed.

## Compact terminal layout

Use the existing terminal drawing and cell-width libraries. Share panel
geometry, selected-row styling and a pinned key footer across Picker, Teams,
Settings and Close. Keep window observations and authorization in their current
paths. Reserve the bottom panel for the currently selected Team and leave
unavailable information visibly unknown.
