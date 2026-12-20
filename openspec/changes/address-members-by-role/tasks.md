## 1. Recipient selection

- [x] 1.1 Verify current CLI behavior from an isolated Member and Coordinator seat.
- [x] 1.2 Resolve Role IDs and return scoped candidates using the existing Message preparation and placement checks.
- [x] 1.3 Add Role IDs and verified window labels to the existing Member listing and update CLI help.
- [x] 1.4 Verify Member and Coordinator sends, missing and vacant Roles, Member ID precedence, a foreign Team, changed placements, and English and Japanese display.

The isolated baseline CLI, Server, and Worker used commit `b500d6c5`. Both
seats could send by Member ID. Only the Coordinator could show the other Member
or create a Task for them by Member ID. None of those operations accepted the
peer's Role ID. The scoped list returned only Member IDs.

## 2. Coordinator commands and PostgreSQL

- [x] 2.1 Share member selection with Task creation and Member show.
- [x] 2.2 Prove original Task reconciliation after the selected Role becomes vacant.
- [x] 2.3 Exercise the Message conflict, placement change and candidate list on disposable PostgreSQL 19.

The SQLite and PostgreSQL CLI fixtures verify that a Coordinator can assign
and display a seated Role, an ordinary Member cannot inspect the other seat,
and both lookup and same-ID submission return the original Task after vacancy.
The storage fixture swaps the Message recipient Roles and checks that only a
new Message reaches the new occupant.
