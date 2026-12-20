## Decisions

Resolve the recipient in the sender's authorized Team using the current seat projection. Keep the existing exact Member ID lookup first so that an existing invocation keeps its meaning when a Role ID is also a Member ID. If the ID lookup has no current seat, resolve an exact Role ID. A vacant Role has no recipient. This includes the configured Coordinator Role, such as `lead`.

Use the existing prepare and write placement checks. A new occupant after preparation must not receive the Message. Preserve the existing authority for same-Team Messages, self-targeting and coordinator-to-coordinator Messages. Return the same-Team seated candidates when a selector cannot be resolved. Expose Role and window label as additive fields in the scoped Member list. An unavailable label stays absent, and a live label must match the seat's current binding. The list also retains the existing Member ID array.

Share exact Member ID precedence and unique Role selection across Messages, Task creation and Member show. Member show searches only the rows already authorized for display. New Tasks resolve against the seating inside the writer transaction and record the immutable Member ID. A retry can resolve its Role against the original command's seating snapshot, so a later seating change cannot redirect the recorded Task. Keep the existing proof, command range and event encoding.
