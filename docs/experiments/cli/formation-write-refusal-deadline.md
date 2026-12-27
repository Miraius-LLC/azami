+++
date = "2026-12-28"
topic = "cli"
trial_kind = "diagnosis"
title = "Measure Formation write refusals during a caller observation gap"
status = "On hold"
reason = "Persistent Prepare 503s reproduced 10-second refusals without Execute; restoring the same observation let both writes commit. The original incident lacks matching phase evidence."
revisit_when = "Match an operational refusal to its command, stage, and diagnostic before changing the wait."
+++

# Formation write refusal deadline

## Protocol

Use `63e23668dfd39791d9b7a1d376080354853fddf1` plus temporary
timing spans in a disposable TLS Server with SQLite, a fixture Worker
stream and a substitute Herdr session. Use a verified coordinator and
an explicit recipient for fresh Message writes and Task creation.
Remove only the caller's pane from the current Server projection, while
keeping the sender's local view and the recipient unchanged. Compare
a persistent gap, restoration of the same pane and conversation after
2.2 seconds, and a different current session. Record CLI and Server
boundaries, attempt codes, requested delays, Execute calls and Ledger
facts. Keep invocation arguments and credentials isolated. The
operational Server, Worker and windows were outside the fixture.

Separately exercise the real macOS receiving Worker's selector in its
unit fixture with an injected 1.95-second first probe returning an
empty foreground. Compare a persistent empty result, a later successful
observation and an explicit conversation mismatch. This second fixture
does not run a real receiver or submit input.

## Deadlines and boundaries

The references are to the fixed source, without the diagnostic overlay.

| Where | Budget or waiting rule | Source |
| --- | --- | --- |
| New Message or Task assignment | The CLI starts one 10,000 ms deadline. An explicitly configured unary deadline overrides the default. Local checks, Prepare and Execute use the original cap. | `packages/config/src/resolve.rs:30–33,136–145`; `apps/azami/src/main.rs:687–733`; `apps/azami/src/formation_entry.rs:369–387,540–555,1411–1445`; `packages/client/src/lib.rs:3030–3039`. |
| Task report | `task write` instead uses the ordinary unary deadline, 30 seconds by default. It was not a measured fixture command. | `apps/azami/src/main.rs:721–732`; `apps/azami/src/formation_entry.rs:1538–1573`; `packages/config/src/resolve.rs:30–31,345–346`. |
| Sender's local caller and terminal | Resolve and confirm before Prepare. After a successful Prepare, confirm the same binding again before issuing Execute. A managed Worker target lookup has a 2-second socket budget; it is a different boundary from the Herdr snapshot's 2-second budget. Both are inside the caller's remaining budget on the measured command route. | `apps/azami/src/formation_entry.rs:137–173,301–320`; `apps/azami/src/main.rs:3219–3344,4417–4427`; `apps/azami/src/composition.rs:256–275`; `apps/worker/src/target_resolution.rs:12,41–65`; `plugins/herdr/src/observation.rs:50,327–369,999–1013`. |
| Server Prepare observation gate | A missing pane in a current projection can return Unavailable (503). A conflicting positively observed session returns PermissionDenied (403). This gate reads the current projection; it does not dispatch the command or ask the receiving Worker to wait. | `apps/server/src/workers/formation_entry/prepare.rs:24–68,91–103,349–381,416–437`; `apps/server/src/workers/registry.rs:1336–1353`; `apps/server/src/workers.rs:657–671`; `apps/server/src/run_commands.rs:2243–2247`. |
| CLI waiting after Prepare refusals | Retry classified unavailability after 25, 50, 100, 200 and 400 ms, then up to 500 ms per attempt. The final wait is clipped at the same deadline. A definitive refusal returns immediately. Expiry returns the saved observation failure if one was observed. | `packages/client/src/formation_entry.rs:149–169,344–391`; `packages/client/src/lib.rs:113–114,2931–2936,2972–3014`. |
| Execute and recipient handoff | The CLI sends Execute only after successful Prepare and a local recheck. Message returns the recorded outcome and Task creation returns the recorded assignment. The receiving Worker later sees a Delivery with its own remaining budget, at most 30 seconds by default. | `apps/azami/src/formation_entry.rs:369–410,558–605,1470–1490`; `apps/server/src/workers/formation_entry.rs:761–800`; `apps/worker/src/connection/direct.rs:601–615`; `packages/config/src/resolve.rs:33`. |
| Receiving macOS Claude Worker | First probe uses the Delivery deadline. After a transient foreground failure, retry every 100 ms with an additional budget of at most 8 seconds, also bounded by the Delivery deadline. A conversation mismatch is not in the retry set. A persistent selection failure defers Delivery. | `apps/worker/src/delivery.rs:1782–1799,1855–1914,2024–2041,2079–2109`. |
| Later input permit | A 5-second default input lease and 1-second Server grace concern a Delivery that has reached admission. They are not part of the rejected CLI Prepare budget or the measured receiver selection wait. | `packages/config/src/schema.rs:125–150`. |

## Results

The isolated test used debug binaries on macOS with the default client
deadline. Each row is one invocation. Local and RPC values are nested
in the total. Backoff is the sum requested by the retry loop. Actual
time between requests also includes scheduling. A 403 remained exit 6
in this fixture. The final 503 produced exit 8 with observation
unavailability at Server Prepare.

| Command and control | Exit | Wall (ms) | Initial local (ms) | Prepare calls | Prepare RPC total (ms) | Nested Server Prepare (ms) | Scheduled backoff (ms) | Local recheck (ms) | Execute calls |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Message, current session differs | 6 | 62.842 | 7.892 | 1 | 3.653 | 0.214 | 0 | — | 0 |
| Message, persistent gap | 8 | 10,011.128 | 0.713 | 24 | 24.918 | 8.909 | 9,925.832 | — | 0 |
| Message, restored | 0 | 2,321.483 | 0.800 | 9 | 13.188 | 6.473 | 2,275.000 | 0.576 | 1 |
| Task create, current session differs | 6 | 15.886 | 0.918 | 1 | 1.886 | 0.987 | 0 | — | 0 |
| Task create, persistent gap | 8 | 10,012.695 | 0.937 | 24 | 29.581 | 13.696 | 9,929.979 | — | 0 |
| Task create, restored | 0 | 2,315.555 | 1.016 | 9 | 11.336 | 5.344 | 2,275.000 | 0.424 | 1 |

All 24 Prepare replies were 503s in each persistent case. For Message,
9,822.317 ms between RPCs and 154.682 ms from the last reply to exit
accounted for almost all the wall time. For Task create, those intervals
were 9,813.271 and 158.365 ms. The Server did not hold any of the requests
for seconds. Neither refused case dispatched Execute or recorded the
intended write. Each restoration returned eight 503s then a successful
Prepare and one Execute, recording the fresh Message or assignment.
That verifies the command can be accepted after waiting; the fixture
did not confirm input into a recipient conversation.

The receiving selector gave 9,949.910 ms for the persistent case.
The first injected probe took 1,952.809 ms, followed by 7,996 ms of
reobservation with 79 probes total. A restoration selected successfully
in 2,568.814 ms with seven probes. An explicit conversation mismatch
returned on the first probe without reobservation. The near-10-second
receiving case depends on actual time consumed by the first probe and
its classification. Neither the 2-second local lookup nor the Herdr
snapshot limit is a fixed first wait in that calculation. This path
cannot account for the measured CLI refusals, which never dispatched
Execute.

## Decision and limitations

The CLI's shared deadline explains the 10-second refusal when Prepare
keeps returning 503. Waiting can admit the same authorized write after
its matching observation returns; an observed replacement already
takes the immediate 403 path. Retain both behaviors. No change was
implemented.

The operational observation lacks matched phase and Command ID evidence
in this investigation. The two reproduced clocks identify possible
elapsed-time shapes. They do not attribute a historical refusal to a
particular gate. The earlier [Message deadline investigation](message/message-write-outcome-boundaries.md)
separately demonstrates transport and writer stalls and an unknown
outcome after a possible Execute.

The first caller fixture attempt used an invalid fresh-Message command-ID
argument and exited 2 before Prepare. The next attempt demonstrably
received 403 but had an incorrect assertion for the CLI exit code. Both
attempts are kept. The final caller and receiver test commands each
passed one test, exit 0. No deployed logs were read.

## Originals

The private archive contains timestamps, diagnostics and the temporary
overlay. The final caller and receiver logs have SHA-256
`fd53df87513f9bdce4f3201c38610e50eba8ccfff32bc33a48e5cd0107a2922f`
and `591b6f9ca50909cd398e73468e7f74a9df5f4998f0d91a8a46c5e3cc19ac7c0c`.
