# Design

Select rows from the authorized Team projection before applying the page limit. The open view uses the latest assignment sequence for each open Task and lists the current Member's work. The coordinator can also see work assigned to other Members of that Team. A Result from before a handover does not count for the current assignment.

Keep ascending ledger sequences and seat-scoped cursors. Continue in the selected view and start from the beginning when switching views. The history view retains authorized cancellation and Delivery evidence. The default terminal view shows one summary line per Task. `team show` still surfaces Delivery problems.
