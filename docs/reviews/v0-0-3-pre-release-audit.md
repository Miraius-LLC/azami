# v0.0.3 pre-release audit

Draft decision record for the audit that began on 2026-12-30 at `33264869b`.
This record describes audit findings and fix status. Release readiness is
tracked in the [acceptance evidence](v0-0-3-acceptance-evidence.md) and
[publication checks](../release.md#publication-checks).

## Method

Eight review sessions covered four topics in independent pairs. Each pair
received the same scope and worked separately before comparing findings.

| Topic | Review focus |
| --- | --- |
| Correctness | Reproduce user-visible failures and look for equivalent paths. |
| Domain and responsibility | Trace decisions about identity, authority, delivery evidence, and retry across boundaries. |
| Refactoring | Identify duplicated or unreachable work and verify what existing callers and tests still require. |
| Latency | Isolate expensive operations and compare equivalent inputs before deciding whether to change them. |

The shared scope was the product source, about 210,000 lines excluding tests
and generated files. Review depth varied by file. The second pass opened
larger files and traced relevant functions and callers. Results distinguish
source inspection, reproduction, and measurement. The reviewers reconciled
duplicates and checked that each finding had a disposition. J1–J3 were
nearby findings from before the audit. The decision record starts the audit
findings at J4.

The review prioritized demonstrated harm, measured benefit, and code that
could be removed without losing behavior. Regression tests preceded fixes
where the failure was reproducible. Commit references identify the changes.
Release candidate inclusion and qualification require separate evidence.
`TBD` marks an open result, decision, or verification step.

## Fixes recorded at the draft baseline

These commits are reachable from the draft baseline `0f50878be`.

| Decision | Failure and correction | Commit |
| --- | --- | --- |
| J1–J2 | The Picker described an already seated window as unobserved, and its English label could be clipped. Show the seated state with guidance to use the coordinator's window and shorten the label. | `bdccd242d`, `704005303` |
| J3 | Three Windows tests expected POSIX command forms. Make the assertions follow the platform's shell syntax. The focused checks passed on Windows. | `33264869b` |
| J5 | A manual seat move could take the seat from a live conversation that had changed addresses. Verify whether the old conversation is still observed and preserve recovery at its new address. | `e54ccab95` |
| J6 | Four Ledger tests had fallen out of the suite. Restore their registration and retain the valid refusal cases on both backends. The historical-format policy discrepancy remains open under J44. | `6511c0a69`, `2ee83e161` |
| J12 | Retained activity such as idle could appear current during an observation gap. Mark the retained observation as stale and clear the activity value. | `efb864eb9` |
| J13 | An interrupted owned Codex Result response could leave the operator without a recovery identifier in the Worker log. Route the original Command and Report IDs and lookup guidance through the existing diagnostic sink. | `9c0706f05` |
| J34 | Command ID lookup dropped the offline reason shown after sending and in the sent list. Reuse the connection check for unoffered direct Messages. Keep the legacy offer path's existing lookup behavior. | `acde3e447`, `1f16699e0` |
| J37 | Parallel Unix `task wait` commands could silently disagree on the saved position and show a Report again. Keep the saved position on conflict and use the existing explicit-cursor guidance. Treat an already saved identical position as success. | `5ade7febd` |
| J50 | An enrolled coordinator could be refused at a new address for the same live conversation. Accept recovery when current observations place that conversation only at the new address and the old address is absent. Update the refusal guidance to explain the condition. | `2a855aba4`, `0f50878be` |

## Fixes with release disposition pending

These commits were available for review while drafting. Integration and
qualification on the combined release candidate remain **TBD**.

| Decision | Failure and correction | Commit or open result |
| --- | --- | --- |
| J4 | A Report handed off to a conversation that exited before reading could remain in the Ledger without a notice. Extend the unconfirmed-start notice to Reports and preserve the original Report for lookup. | `f4d537d51`. Combined evidence TBD. |
| J7 | A refused saved Result could suggest a retry without a Task ID. Use the shared Report command formatter and a replaceable Task ID when the original target could not be resolved. | `f28928e46`. Final review TBD. |
| J8, J32 | Quoted Member IDs could produce an unusable PowerShell reply or a seating example that selected another Member. Quote reply commands for the current shell. Use exact Member selection for prefixed IDs in seating examples and omit examples when an ID cannot be rendered portably. | `5d8c6403c`, `4326bd8af`, `7e3f0434b`. Seating examples still use a Team name. The disposition of old notices after Team rename and name reuse is TBD. |
| J9, J15 | Windows guidance implied automatic continuation, and copying an explicit cursor could fail under PowerShell argument handling. Explain the explicit cursor and generate a command that preserves it in the supported PowerShell modes. | `6a4639999`, `2abbc3801`. The argument form was exercised separately in PowerShell 5.1 and 7.6. Final candidate check TBD. |
| J10 | An implicit Member addition could count a window already seated in the Team as a candidate. Exclude that window from implicit selection. | `45c2c9e6d`. Final review TBD. |
| J11 | A transient Ledger read failure could lose a window-closure notice. Retain the closure evidence for recovery on a later heartbeat. | `288fa936d`. Revised retry path and review TBD. |
| J14 | A Report accepted into an active Codex turn could trigger an early unconfirmed-start notice. Keep the Report pending while Azami checks the relevant turn. | `3d0ea163f`. Follow-up for the Report reconciliation deadline TBD. |
| J16 | Setup could overwrite unrelated Worker settings changed after display-name preparation. Preserve concurrent settings when saving the name. | `a316e5e09`. Combined evidence TBD. |
| J17 | Linux setup could stop when a systemd user manager was unavailable, even with managed Worker startup unselected. Allow the remaining integration setup to proceed. | `1bd0e8d25`. Installed Linux verification TBD. |
| J18–J19 | After restart, a bounded scan could spend its budget on settled, slow, or unreadable records and delay other Teams. Advance past settled and stalled work and continue scanning eligible admissions. | `65ee4eccd`, `1a07e9b4b`. Focused regressions passed on both backends. |
| J20 | Oversized Report input could be read to EOF before rejection. Stop after the 64 KiB limit is exceeded. | `55f82a6d8`, also `59097b052`. |
| J21 | A Team lookup timeout could hide verified vacant windows in the Picker. Keep the verified window data when the lookup times out. | `c680c5dee`. |
| J22 | An enrolled window's Team query replayed unrelated history. Read only selected histories. A follow-up needs to preserve capacity for short foreground reads when cold lists overlap. | `bc82e961c`. Cold concurrent verification and final revision TBD. |
| J26 | An unreadable Team or full mailbox could roll back a healthy Team's closure notices. Skip unreadable histories and roll back only the failed capacity charge. | `64508fa46`. Reproduced and verified on SQLite and PostgreSQL 19. |
| J33 | Twelve disconnected Picker tests still looked active in the source record, alongside redundant tests and unused strings. Retire the disconnected fixtures, retain expected behavior in active Picker tests, remove unused translations, and remove the duplicate credential-boundary test. | `9147f5697`, `9b565fa8f`, `c4f19bde2`, `b0f5d050e`. Final coverage review TBD. |
| J42 | Overlapping Execute requests could reacquire a lock while rejecting a delivery and block other Teams. Release the preparation lock before building the rejection. | `1c0ebf7f9`. A regression also exercised another Team's Prepare. |
| J45 | Looking up a committed seat move could reject its recorded Task deferral as an invalid Event. Recognize the actual Event sequence during reconciliation. | `d5cb1a010`. Verified on both backends. |
| J46 | An unreadable Team record could roll back Node credential revocation. Commit the revocation first and read recovery guidance afterward. If the guidance read fails, the current CLI confirms revocation with an empty Team list and the Server logs the failure. | `4f00fc94a`. Reproduced and verified on both backends. |
| J48 | Closing display-name input during setup can accept the suggested name and continue installation. Preserve cancellation on EOF and preserve the Enter and explicit noninteractive paths. | Implementation and verification TBD. |
| J51 | A definite refusal before input on the Windows owned Codex route could retain an admission reference and suppress a valid retry. Clear that reference only when there is definitive evidence of no input. | Implementation and Windows verification TBD. A stand-in reproduced the failure. |
| J52 | If enrollment is interrupted just before local persistence and revoked in the meantime, the saved pending credential can block enrollment. Release the revoked pending enrollment so a fresh registration can proceed. | `7f68daee4`. Final review and qualification TBD. |
| J53 | Around 40 columns, Picker rows could lose their window names. Keep names legible while preserving confirmation and selection. | Implementation and terminal verification TBD. |
| J56 | Team status JSON could omit the start Receipt after a seat move. Include the rebound Delivery when deriving the status. | Implementation and verification TBD. |

The J22 prototype used 24 samples per revision for each backend and each
operation. In that fixture, SQLite p95 changed from 511.7 to 1.3 ms for
summary and 513.5 to 1.4 ms for list. PostgreSQL 19 changed from 380.4 to
4.9 ms and 413.8 to 6.3 ms respectively. These were in-process measurements
with a test build, warm history, and short synthetic inputs. CLI launch,
TLS, and cold contention are outside that measurement. The corresponding
experiment record and index entry remain TBD for the combined revision.

## Declined changes

| Decision | Reason |
| --- | --- |
| J24 | Reducing reads and copies in Team and Task listings saved about 3.4 ms in 60 samples per variant. The observed variation was about 10–12 ms. Revisit with a fixture that reproduces a material user-visible delay. |
| J30 | A partial index for ended Teams changed p95 from 38.3 to 29.5 ms, below the 20 ms improvement threshold set before the trial. An index would add write and migration work. Revisit when the lookup contributes to an observed delay on representative Ledger sizes. |
| J31 | Removing one Picker query saved 0.5–2.6 ms in the trial. Revisit if remote traces identify the same round trip as a meaningful part of the delay. |
| J36 | An eight-character identifier can collide and force explicit selection. The full identifier already provides a safe recovery path. Revisit if collision failures are observed often enough to disrupt ordinary use. |

## Deferred work and conditions for reopening

| Decision | Remaining work and reopening condition |
| --- | --- |
| J23 | Measure concurrent reporting alongside other writes before redesigning serial reads. The measured 50-window run with added network delay reached about 1.3 s at p95 against a 5 s budget, with all 80 attempts accepted. |
| J25, J38 | Move delivery and retry classification away from display strings when a typed reason can preserve behavior for existing Ledger records and supported providers. For the Codex refusal fallback, keep unknown outcomes conservative until the provider supplies a structured reason. |
| J27 | Design a durable unconfirmed-start notice handoff. First reproduce a crash between deciding and sending, then verify eventual delivery and a single notice across repeated recovery. |
| J28 | Measure individual candidates for repeated Team, seat and process reads, response construction, and time spent holding writer or file locks. Reopen only candidates with a repeatable reduction on an affected workflow. |
| J29 | Group the 90 cleanup entries by conversation and process qualification, window discovery and observation, failure and command formatting, repeated Ledger queries, and unused helpers, translations and fixtures. Five groups were identified independently. Start with a group whose existing behavior can be verified on its supported platforms and terminal modes. Keep the startup hook while fixtures use its readiness signal and the public plugin contract includes it. |
| J35 | A piped input on Windows may be read before a Message lookup refuses it. Verify both pipe and ordinary-terminal behavior on native Windows before changing input handling. |
| J39 | Measure native Codex startup with many ordinary terminal windows. The 34-window estimate of about 5.1 s is calculated from serial probes. Record actual startup latency before changing concurrency. |
| J40 | Find the Picker inventory size at which the 128 KiB response limit hides the list. Use synthetic layouts to measure the threshold before changing the response. |
| J41 | Quantify retained Server state after repeated cancellation during recovery and determine when it is released. Change the cleanup if retention is material. |
| J43 | Test a large Team history with a persistent session mismatch on heartbeat and concurrent writes. The source suggests repeated full-history reads under a writer. Measurement and disposition TBD. |
| J44 | Decide whether to read or refuse each of five retired Event shapes. Reconcile specification and tests on SQLite and PostgreSQL before supporting reuse of older Ledgers. v0.0.3 starts with a fresh Ledger. |
| J47 | Reproduce managed Claude replacement exceeding the response budget when another Node's delivery is blocked. Test continuation and seat movement in the same fixture before changing response ordering. The original Command ID remains available for reconciliation. |
| J49 | Test first input when Worker and Server clocks disagree across the expiry boundary. Use a controlled offset and capture whether input occurs after the Server's deadline. |
| J54 | Reproduce both plugin removal failure and the subsequent Worker restart failure. Preserve both outcomes in the guidance so the operator can tell whether the Worker is running. |
| J55 | After J51, measure how often the Windows owned Codex route reconciles an expired notice and whether other Messages wait behind it. Preserve the prohibition on sending the body again after uncertain input. |
| J57 | Reproduce the startup probe gap during slow PostgreSQL initialization. Verify probe availability, readiness transitions and shutdown order before moving startup work. |

## Proposed roadmap and ADR placement

Add one entry under [Later releases → Next-release verification](../roadmap/v0-0-3.md#next-release-verification)
linking to this record's deferred-work table. Keep the reopening conditions
here and put new measurements in the [experiment index](../experiments/README.md).

If the J25 design is adopted, record in [ADR 0004](../adr/0004-delivery-and-state.md)
which layer owns typed delivery evidence and retry decisions, and how display
text is derived from that evidence. Put the J44 compatibility decision under
[ADR 0005](../adr/0005-storage-and-speed.md) once the supported historical
Event forms and migration policy are agreed. The fixes recorded here apply
the existing seat, delivery, and revocation responsibilities.

Return to the [documentation index](../README.md#folders).
