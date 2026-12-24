# Task list pagination during a handover

On December 24, 2026, isolated SQLite and PostgreSQL 19 diagnostics on
`633726104` reproduced a repeated Task in the coordinator's open list.
The fixture created 51 open Tasks and read the first 50. With no change,
the saved cursor returned one Task on the next page. After transferring
a Task from the first page to a successor within the same Team, the
same cursor returned two rows. One row was the already-seen Task with
the new assignee. The stored Task ID and number of Tasks were unchanged.

The open view chooses the latest assignment Event for each Task and
uses that Event's sequence for ordering. A handover can move the same
Task past a previously issued page boundary. The review deferred
changing ordering because the repeat retains its Task ID and the
trigger requires a handover across a page boundary. If revisited,
compare an immutable Task-creation sequence for the open view while
keeping current assignment data in each row and Event ordering in the
history view.

The same diagnostics reproduced an earlier, separate omission when an
open-list cursor was reused with `--all`. That filter mismatch is now
rejected by `883fb183c`. Each original backend run passed its
diagnostic assertions. These results represent the pinned revision.
There was no new runtime check during recovery of this record.

The restricted combined diagnostic log has SHA-256
`be8df61d7b86f9d453415e983b9e59790206ed014621b1458e3bb01bf03fac16`.
The independent PostgreSQL log has SHA-256
`8ac9039515791fc453ab0b6b1404be8a12dfb30d50abea975f91918be7dc5095`.
