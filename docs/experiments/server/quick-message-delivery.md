# Message delivery with historical Events and pending notices

## Preregistration

Does retained history and pending notice recovery delay input for a fresh
private Message? Compare the same product revision and observed recipient
in a quiet Ledger and a Ledger with 20,000 historical Events and 64
pending legacy Message notices on the same Node. The legacy notices target
the other window so FIFO in the measured recipient does not explain delay.
Use the real CLI, Server, and Worker from `b80655942` and the existing
isolated Herdr and Codex App Server protocol fixtures. The endpoint records
receipt of `thread/queue/add`, before acknowledgment. No model is called.

Run on one Linux host under the shared check runner, with fresh SQLite
and disposable PostgreSQL 19 databases. Use the test profile. For each
backend run quiet/loaded, then loaded/quiet. Each arm takes two warm-ups
and 12 samples. Record elapsed time starting at the CLI invocation and
from the recorded Message's acceptance timestamp to provider submission.
Keep one CLI invocation outstanding and require the unique body and
destination on every submission. Report p50 and nearest-rank p95 by
backend and cohort. At 24 samples, p99 is descriptive only.

Investigate a loaded increase of at least 50 ms at p95 above the matching
quiet p95 and the within-condition A/A spread. If it reproduces, qualify
the suspected path with timing or count evidence first. Adopt a subset
only if it recovers at least 50 ms at p95 beyond A/A variation on the
affected backend, with matched successful input and no meaningful quiet
regression. A failure to capture the input or establish the intended
backlog invalidates that sample and is recorded. Do not substitute a
transport acknowledgment for the provider submission.
