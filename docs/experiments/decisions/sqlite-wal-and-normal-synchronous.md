+++
date = "2026-12-07"
area = "Storage"
title = "Use SQLite WAL with synchronous=NORMAL"
status = "On hold"
experiment = "Consider SQLite write-ahead logging with synchronous=NORMAL after changing each command to use one transaction."
result = "The comparison against the revised transaction path is pending."
reason = "Revisit after measuring again with one transaction per command."
topic = "storage"
trial_kind = "latency"
revisit_when = "Compare SQLite WAL synchronous modes after each command uses one transaction."
+++
