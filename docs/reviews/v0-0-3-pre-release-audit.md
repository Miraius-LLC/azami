# v0.0.3 pre-release audit

The audit began on 2026-12-30 at `33264869b`. Eight independent reviews
covered correctness, domain responsibilities, refactoring, and latency
in four pairs. The scope was roughly 210,000 lines of product source,
excluding tests and generated code. A second pass examined larger files
and followed callers across boundaries. Three findings from immediately
before the audit are included here.

The review prioritized reproducible harm, measured improvements, and
removals that preserve existing behavior. The results below cover scoped
checks. The [acceptance evidence](v0-0-3-acceptance-evidence.md) and
[publication checks](../release.md#publication-checks) track release qualification.

## Fixes and verification

| Finding | Resolution and evidence |
| --- | --- |
| Already-seated windows and clipped Picker guidance | Show that the window is seated, explain which window to use, and shorten the clipped label. The reproduction and all 16 Picker scenarios passed after the changes (`bdccd242d`, `704005303`). |
| Windows tests expecting POSIX examples | Make three assertions check the platform's shell syntax. The focused suite passed on Windows (`33264869b`). |
| Reports handed off before a conversation exits | Notify the author when reading could not be confirmed and retain the original Report for lookup. The handoff and notice regression passed on SQLite and PostgreSQL 19 (`f4d537d51`). |
| Manual seat moves and recovery | Preserve a seat while its original conversation is still live. Allow recovery when current observations place that conversation only at its new address. SQLite and PostgreSQL 19 checks passed, along with the CLI recovery tests (`e54ccab95`, `2a855aba4`, `0f50878be`). |
| Missing Ledger tests | Restore registration and retain the valid refusal cases. The focused tests passed on SQLite and PostgreSQL 19. The remaining historical Event policy is recorded below (`6511c0a69`, `2ee83e161`). |
| Saved Result retry without a Task ID | Show a replaceable `TASK_ID` and tell the reader how to find it with `azami task list`. An isolated SQLite run kept the saved body after a literal-placeholder failure and reused the original Command ID and body after substitution. PowerShell command rendering and cleanup were checked with a stand-in on macOS (`f28928e46`, `fe9e19a90`). |
| PowerShell reply and seating examples | Quote replies for the receiving shell. In seating examples, target Member IDs that begin with `id=` or `-` exactly, and omit examples for IDs that require shell-specific escaping. The focused rendering tests passed for both shell forms. A separate Windows check exercised the straight apostrophe and four typographic apostrophes on both PowerShell versions (`5d8c6403c`, `4326bd8af`, `83a4e5622`). |
| Windows Task wait continuation and Message lookup help | Document explicit cursors and preserve their JSON in the displayed commands. Both final commands preserved every character in eight native Windows checks using PowerShell 5.1 and PowerShell 7.6 in Windows, Legacy, and Standard modes. Show the POSIX and PowerShell Message lookup forms in both help languages and the CLI guide (`6a4639999`, `fe3cc4bfc`, `2b562ea1e`, `2297f1a06`). |
| Implicit Member addition counts an occupied window | Exclude the same seated window without excluding a new window that reuses the pane number. The candidate-selection regression passed (`45c2c9e6d`). |
| Retained activity appears current | Mark retained observations stale and clear the activity value. Observation-gap tests cover the retained row (`efb864eb9`). |
| Interrupted owned Codex Result loses recovery identifiers | Log the original Command and Report IDs and lookup guidance. The Worker diagnostic regression covers the interrupted response path (`9c0706f05`). |
| Active-turn Report notice and interrupted reconciliation | Keep the Report pending while checking the accepted turn. End reconciliation without another input when the pickup deadline passes. Server regressions passed on both backends. Worker tests used a Codex stand-in and verified one final response and zero Report reinputs (`3d0ea163f`, `525be6d3d`). |
| Setup overwrites concurrent settings or accepts EOF | Preserve unrelated settings when saving the display name. Closing input cancels the name prompt while Enter and explicit noninteractive input retain their behavior. Focused regressions cover stale settings and the input paths (`a316e5e09`, `df53db657`). |
| Linux setup without a systemd user manager | Continue installing skills and hooks when managed Worker startup was left unselected. The stand-in regression passed. An installed Linux run remains outstanding (`1bd0e8d25`). |
| Admission cleanup stalls after Server restart | Scan past settled, slow, and unreadable records so that other Teams can progress. Focused regressions passed on SQLite and PostgreSQL 19 (`65ee4eccd`, `1a07e9b4b`). |
| Oversized Report input blocks until EOF | Reject input as soon as it exceeds 64 KiB. The regression counts bytes read and verifies that reading stops at the first excess byte (`55f82a6d8`). |
| Picker lookup timeout hides verified vacant windows | Keep the verified window observation when the Team lookup times out. The focused Picker regression covers that completion order (`c680c5dee`). |
| Unrelated history slows enrolled Team queries | Load selected histories and keep foreground replay permits available during cold directories. Both backends reproduced the initial contention regression and passed the follow-up. See the measurements below (`bc82e961c`, `e4a47c033`). |
| Disconnected Picker tests and redundant fixtures | Retire 12 inactive tests after preserving distinct assertions through live Picker paths. Remove unused translations and a duplicate credential test. The revision-only draft test failed with the comparison disabled and passed after restoration (`9147f5697`, `9b565fa8f`, `c4f19bde2`, `b0f5d050e`, `1631d8e12`). |
| Offline reason missing during Message lookup | Report an offline Worker for unoffered direct Messages. Preserve the legacy offer path. Focused checks passed on SQLite and PostgreSQL 19 (`acde3e447`, `1f16699e0`). |
| Conflicting Unix Task wait checkpoints | Keep the saved position and offer explicit-cursor continuation after a conflict. Accept an identical saved position. The regression covers both outcomes (`5ade7febd`). |
| Overlapping delivery requests block other Teams | Release the preparation lock before building the rejection. A regression also completed another Team's Prepare (`1c0ebf7f9`). |
| Repeated history reads during conflicting window Heartbeats | Reuse committed history, recheck seat evidence, and keep existing notice decisions. Five focused checks ran on SQLite and PostgreSQL 19. See the PostgreSQL contention trial below (`733acdff5`). |
| Lookup after seat movement rejects a committed deferral | Recognize the actual Event sequence when reconciling the move. The regression passed on SQLite and PostgreSQL 19 (`d5cb1a010`). |
| Windows owned Codex suppresses a valid Message retry | Clear the admission only with definitive evidence that no input occurred. Preserve conflicting evidence from another turn. Stand-ins on macOS exercised refusal and retry. Native Windows verification remains outstanding (`859279f49`, `4dce74395`, `d5cc4ca3f`). |
| Window names disappear in a narrow Picker | Keep window names visible at about 40 columns. An automated frame test passed with ASCII names. A native terminal check remains outstanding (`0d22a0368`). |
| Setup hides Worker recovery failure after plugin removal | Report the removal failure and the unconfirmed Worker restart together. Focused tests cover both errors and the single-failure output (`d2650ec79`). |
| Team status misses start Receipts after a seat move | Include the rebound Delivery when computing JSON status. Regression cases cover rebound start Receipts on SQLite and PostgreSQL 19 (`2efc40327`). |
| Window-closure notices lost while seats are checked | Keep a retry candidate until a current seating read confirms its state. Three SQLite regressions reproduced a closure added after the read, a snapshot that skipped the read, and a failed write under the same observation number. Each affected recipient received one notice after recovery (`288fa936d`, `bb17553d6`, `b79512987`, `34d9154f2`). The combined change still needs its PostgreSQL 19 run in the final platform checks. |
| A full mailbox or unreadable Team blocks other Teams' closure notices | Record each Team independently and retry after mailbox capacity returns. The initial isolation fix passed on SQLite and PostgreSQL 19. The later capacity and seating changes passed on SQLite (`e33ac700b`, `34d9154f2`) and await the final PostgreSQL 19 run. |
| Node revocation rolls back after a recovery-guidance read fails | Commit the revocation before reading guidance, and distinguish unavailable guidance from an empty list. Revocation survived the failed read on SQLite and PostgreSQL 19. Output checks cover both languages and JSON (`36847ae99`, `8b44dd8ff`). |
| A Claude Code Result can be shown twice after a Worker interruption | Check the original conversation before retrying. An isolated socket trial reduced writes of the same Report from two to one, with one recorded Report. If the Server never sent the offer, delivery resumes with the body once, including when a new connection overlaps the old one. The recovery and overlap regressions passed on SQLite and PostgreSQL 19 (`b4a6e0b6d`, `514e9ba60`, `32711095d`). |

### Measurements supporting adopted changes

- In [enrolled Team reads](../experiments/storage/enrolled-team-reads.md#results),
  summary p95 fell from 511.709 to 1.286 ms on SQLite and from 380.440 to
  4.872 ms on PostgreSQL 19, with 24 samples per revision and backend.
  [Under two cold Node directories](../experiments/storage/enrolled-team-reads.md#foreground-contention-results),
  a short read's p95 moved from 3.917 to 12.491 ms on SQLite and from
  785.825 to 594.416 ms on PostgreSQL 19 from the pre-change baseline to
  the follow-up. These were synthetic tests using unoptimized builds.
- In the [conflicting Heartbeat trial](../experiments/server/conflicting-window-heartbeat.md#results),
  concurrent writer acquisition p95 fell from 224.139 to 2.861 ms with
  one conflicting window, 30,003 Events, and 60 pairs per revision on
  PostgreSQL 19. The first cold read and frequency in use remain unmeasured.

## Declined changes

| Finding | Reason |
| --- | --- |
| Reduce copies and reads in Team and Task listings | Paired CLI median savings of 3.41 and 3.48 ms were within A/A p95 differences of 12.08 and 10.21 ms. Task paging gains were also small and inconsistent. [Listing copies](../experiments/server/initial-observation-and-formation-reads.md#immutable-run-handles) · [Task page reads](../experiments/server/initial-observation-and-formation-reads.md#task-page-seek) |
| Index ended Team lookups | The trial moved p95 from 38.3 to 29.5 ms, below the preset 20 ms improvement threshold. The index adds write and migration cost. |
| Remove one Picker query | The measured gain of 0.5–2.6 ms was too small to justify the change. |
| Change eight-character lookup conventions | Collisions already have a safe recovery path with the complete identifier. |

## Deferred work

| Finding | Reason |
| --- | --- |
| Initial observation reads serialize across windows | The [PostgreSQL trial](../experiments/server/initial-observation-and-formation-reads.md#initial-snapshot) accepted all 80 attempts. At 50 windows with relayed database delay, p95 was 1.301 s against 5 s. Measure overlap with other writes first. |
| Decisions depend on display strings | Design typed outcomes that preserve existing Ledger and provider behavior. Keep unknown Codex refusals conservative until structured evidence is available. |
| A crash can lose an unconfirmed-start notice before it is sent | Reproduce the interval before adding durable recovery that also prevents duplicate notices. |
| Smaller latency candidates | Measure repeated reads, result construction, and lock holds before adopting individual changes. |
| Broader behavior-preserving cleanup | The audit grouped 90 candidates. Qualify each group where shell, provider, or OS behavior can differ. Keep the startup hook while fixtures and the plugin contract depend on it. |
| Old seating examples can target a reused Team name | Only a saved example combined with a rename and reuse of the old name can misdirect it. Keep ordinary examples readable. |
| Windows Message lookup can read a pipe before refusing it | Verify both piped and interactive input on native Windows before changing the read order. |
| Native Codex startup probes many ordinary terminal windows serially | The 34-window estimate of about 5.1 s is calculated. Measure actual startup before changing concurrency. |
| Very large Picker inventories can exceed the 128 KiB response limit | Measure the cutoff with synthetic layouts before splitting the response. |
| Repeatedly canceling recovering Tasks may retain Server state | Measure retention and cleanup timing before changing the recovery path. |
| Five retired Event shapes disagree with the specification | All five are no longer written. v0.0.3 starts with a fresh Ledger, so align the specification and both backend suites before supporting older Ledgers. |
| Managed Claude replacement, continuation, or seat movement can return an uncertain result under delivery contention | Reproduce the timeout before changing response order. The original Command ID remains usable for lookup. |
| Clock skew near delivery expiry can allow late input | Reproduce the boundary with a controlled skew before changing expiry behavior. |
| Interrupted enrollment followed by revocation can strand a pending credential | Automatic removal could discard valid credentials. Safe manual removal needs a way to identify and recheck the intended enrollment on each OS. |
| Windows owned Codex can repeatedly reconcile an expired notice | Measure contention with Messages before changing reconciliation. Uncertain input already prevents resending the body. |
| A slow database can delay the first startup probe response | Reproduce the probe gap and verify readiness and shutdown ordering before moving startup work. |
| A very large Team can exceed the first-read expiry budget on every pass | The threshold case remains unmeasured and other Teams can still progress. |
| An oversized Windows Codex Task list can return no items | The synthetic case required about 50 titles around 21 KiB each. `azami task list` remains available. |
| A move can repeat a Task failure notice when the prior handoff is unrecorded | Recovery needs to distinguish notice state across windows. The Task and Report bodies are unaffected. |
| Writers and simultaneous cold lists can exhaust database connections | Measure short reads under pool contention before changing connection use. |

See the [experiment index](../experiments/README.md) for follow-up measurements
and the [documentation index](../README.md#folders) for related records.
