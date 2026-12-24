+++
[[trials]]
date = "2026-12-24"
topic = "cli"
trial_kind = "diagnosis"
title = "Locate Message write timeouts at the shared deadline"
status = "On hold"
reason = "Controlled delays reproduced slow success and an unknown outcome. The original call had no Command ID to correlate with a request phase."
anchor = "results"
revisit_when = "A later incident has a Command ID and phase evidence from the original invocation."
+++

# Message write outcome at the shared deadline

## Conditions

The report that prompted this investigation contained
`client_outcome_unknown` and a shell timing of about 10.4 seconds.
It had no original Command ID for matching the CLI call with Server
activity. The timing included shell work outside the invocation, and
the later successful send's acceptance timestamp was generated inside
the storage transaction. Neither observation identifies where the
original call spent its time.

The diagnostic branch used product code from `afd954a01` and added
test fixtures through `5d7069b62`. The entry point was
`azami message write member` with a seated sender. The original
Prepare and seat recheck share the invocation deadline in
`apps/azami/src/formation_entry.rs:340–346`, and the old CLI classified
the failed post-Prepare recheck at line 403. The runs used the default
10-second deadline with disposable Ledgers. No machine conditions
recorded. Elapsed time is monotonic from CLI spawn to exit. Each row is
a single observation. Host sensitivity was not measured.

## Results

### PostgreSQL 19 writer contention

A separate connection held the Ledger's writer advisory lock. A relay
identified the request phase, and PostgreSQL reported one waiter
before the fixture released or retained the lock. The release runs
released it about 9.2 seconds into the call.

| Held phase | Lock release | Wire requests | Elapsed (ms) | Exit and outcome | Message rows at CLI reply |
| --- | --- | ---: | ---: | --- | ---: |
| Prepare | After CLI exit | 1 | 10,014 | 7, `client_deadline_exceeded` | 0 |
| Execute | Before deadline | 2 | 9,245 | 0, success | 1 |
| Execute | After CLI exit | 2 | 10,021 | 9, `client_outcome_unknown` | 0 |

An earlier Execute-only run under the same lock control returned in
9,245 ms with one row when released and 10,015 ms with zero rows when
held through the reply. In the expiry case, the fixture stopped the
disposable Server while the lock was still held. Zero rows at the
reply is a point-in-time observation. The trial did not measure a
later commit after the lock was released.

### Herdr and TLS before Execute

The SQLite runs withheld the Herdr acknowledgement during initial
seat resolution or during seat verification after Prepare. The TLS
run withheld the handshake reply after receiving the ClientHello.

| Held phase | Reply released | Formation RPCs | Elapsed (ms) | Exit and outcome |
| --- | --- | --- | ---: | --- |
| Initial Herdr resolution | After CLI exit | 0 | 10,012 | 7, `client_deadline_exceeded` |
| Post-Prepare Herdr verification | About 9.2 s in | Prepare + Execute | 9,208 | 0, success |
| Post-Prepare Herdr verification | After CLI exit | Prepare only | 10,010 | 9, `client_outcome_unknown` |
| TLS handshake | After CLI exit | 0 | 10,013 | 7, `client_deadline_exceeded` |

The post-Prepare expiry reproduced exit 9 on the measured revision
even though Execute never went over the wire. The later
`c602e98d0` code classifies failed local verification before Execute
as a typed refusal. The old exit code describes the diagnostic build
only.

[Original timed sample lines](message-write-outcome-samples.txt) include
the earlier Execute-only run. Extract SHA-256:
`28c8e40601cdf0891b2ff8fe0f0ca6d5d189d561c2e21dbca86529952862a0ff`.
Source log SHA-256 values, in extract order:

- PostgreSQL writer control: `b9a79c741b6411cef0e648ea39491dfee9ade04e32cee097d797e3a75f3703d2`
- PostgreSQL Execute-only control: `cdd0c94d5757ab7e5faa53881da70d5768df7f4ca71b86231ae70cd9f0b47372`
- SQLite Herdr and TLS control: `f83d125e4bed135dee5323d7e0390dee993cc4d384e62fec3e56172aef1d06c8`

The shorter proxy controls and concurrent caller timings are covered by the
[Message write burst record](../../storage/message-write-burst.md#terminal-diagnostics).

## Decision

Both a queued Execute and a delayed local check reproduced the observed
class of timing, leaving the incident's cause unresolved. A lookup must
use the original Command ID. Once the command budget is exhausted,
the timeout alone cannot establish whether a write committed. The
permanent regression covers a lost reply on the same-ID repeat, an
explicit lookup with the original Command ID, and exactly one Message.

The timing fixture is omitted because it forces individual phases for
diagnosis. The permanent tests already cover typed refusal before Execute
and same-ID lookup after a lost Execute reply.

## Revisit conditions

Reopen the diagnosis when a seated Member's Message write at the same
default deadline reports an unknown outcome and the original Command
ID can be matched to a request phase. Compare Prepare and Execute
entry and reply timings and the recorded outcome for that ID.
