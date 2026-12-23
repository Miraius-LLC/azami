+++
[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "diagnosis"
title = "Explain the close delay without a delivery subscription"
status = "Declined"
reason = "The existing closure contract gives windows a bounded chance to receive advance notice, and ordinary dispatch loses its recipient seats after Close."
revisit_when = "Repeat the same Operator close and original Command ID in a disposable Ledger. Reopen timeout attribution if exit 9 occurs without a reply drop, or reconsider the ordering if post-close handoff is required and verified after seat removal."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Skip the Team close wait without recipient subscriptions"
status = "Adopted"
reason = "With no recipient subscription, the Ledger gap fell from 5,003–5,005 ms to 2–3 ms across nine samples per build. A subscribed recipient retained the existing wait."
anchor = "results-for-skipping-the-unsubscribed-wait"

[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Keep Team close notices available during Worker reconnect"
status = "Adopted"
reason = "PostgreSQL 19 median close times were 48.923 ms without a live recipient connection, 167.081 ms for a subscribed recipient, and 172.398 ms during controlled resubscription. Reconnected recipients confirmed the notice before End."
anchor = "postgresql-19-reconnect-results"
+++

# Team close with no delivery subscription

## Preregistration

On 2026-12-21, before the new fixture run, the hypothesis was that the
pre-close notice handoff budget explains the reported five-second gap
between the notice and the End Event. Measure CLI elapsed time and the
Ledger timestamp difference from the last advance notice to the End
Event. Check the CLI exit, one End Event for the original Command ID,
notice state, and the outcome of the suggested inspection.

Use baseline `56e92251`, a loopback Server and a disposable SQLite
Ledger. Reuse the CLI round-trip fixture with a live Worker heartbeat,
two observed seats, no delivery subscription, and no open Tasks. Keep
the fixture's configured 1,200 ms unary budget. Run three samples of
the Operator CLI and three of the same EndRun RPC with the optional
notice language omitted, alternating pair order. The latter is a
diagnostic control. Compare the repeated observations within each
condition. Separately drop one real EndRun response at the loopback
proxy after the Server replies and verify its inspection command.

The wait is attributed to the notice path if the notices remain
pending, the End Event follows them by about the five-second budget,
and the omission control closes without that interval. If this is
intentional, retain the specified ordering and verify recovery.
Stop after the six timing samples and one response-loss sample.
Record failures and any trials without the required evidence.

## Conditions

The earlier trial, “Accept eight Tasks on one Worker subscription”
at `3d086d5c`, stopped during PostgreSQL fixture setup. Its last close
notice preceded the End Event by about 5.02 s. Four deliveries remained
waiting, there was one original Command range, and the CLI exited 9.

On the baseline, [the EndRun handler](../../../apps/server/src/run_commands.rs#L1785)
commits advance notices, then awaits the
[handoff check](../../../apps/server/src/workers/direct_delivery.rs#L140)
before attempting Close. A delivered or started notice removes one
recipient from the wait. Without a subscription, there is no Worker
outcome and the timer can run through the full five seconds. The second
write runs after the wait and rechecks the actor, the seats and the
lifecycle constraints. A definitive refusal can withdraw unoffered
notices and correct notices with an actual or possible handoff.

The fixture uses the Operator's normal CLI entry and the real
`FormationService/EndRun` route. The CLI already allows the five-second
notice budget on top of the configured unary budget. The original
PostgreSQL observation alone cannot identify the cause of the missing
reply.

The no-language control uses the fixture's in-process Operator client
with a 4,000 ms unary budget, so its RPC-only elapsed time omits CLI
startup. The within-Ledger timestamp gap is the primary attribution
and the RPC elapsed time is a diagnostic control only.

The rerun used a Linux x86-64 KVM guest with 32 vCPUs and 55 GiB
of RAM, Rust 1.100.1, and the debug test profile. The one-minute
load average was 16.76 at entry to the shared check slot. The
samples ran sequentially in the same fixture, using SQLite on
`/dev/shm` and loopback HTTP. The fixture reused its warm startup
state across the fresh Teams, and no other benchmark workload
was introduced. Host background work was not isolated.

Apply the [measurement-only overlay](team-close-notice-wait/fixture.patch)
to a disposable checkout of `56e92251`, then run:

```sh
AZAMI_TEST_WORKER_SQLITE_DIR=/dev/shm cargo test --locked -p azami --test cli_smoke sqlite_team_close_notice_wait_trial -- --nocapture
```

The CLI binary SHA-256 was
`1f23fb805095e0b25823e5efde05e742b304ebd3731d0e3135ed7c803f4ae0ae`.

The first SQLite attempt stopped at the post-close notice assertion
with exit 101. It expected `pending` but observed `suppressed`. The
[notice read](../../../packages/storage/src/ledger/message_notices.rs#L489)
reports suppression once the original destination is gone. The rerun
checks for unconfirmed handoff in the successful reply and suppression
in the post-close notice read. The measured boundaries and sample count
are unchanged. The [incomplete attempt](team-close-notice-wait/first-attempt.txt)
yielded no sample rows. Original
test output SHA-256:
`1d18580f22bc0d1a9a616229eb9b0c137649d74d03672606a69f03e4549bca44`.

## Results

| Condition | Samples | Elapsed p50 / p95 / p99 (ms) | Last notice to End (ms) | CLI exit |
| --- | ---: | ---: | ---: | --- |
| No subscription, ordinary close | 3 | 5,033.77 / 5,043.58 / 5,043.58 | 5,004 in each | 0 in each |
| No-language control, RPC only | 3 | 5.28 / 6.94 / 6.94 | No notices | No CLI |
| EndRun reply dropped after HTTP 200 | 1 | 5,037.50 | 5,003 | 9 |

The ordinary CLI range was 5,031.15–5,043.58 ms (12.43 ms
within-condition spread). The control ranged from 4.85 to 6.94 ms
(2.09 ms spread). Tail percentiles use nearest rank and are
descriptive with these sample sizes. The size of the wait comes
from an explicit Server timer, while the command wall times depend
on the machine. There was no candidate implementation.

All seven Teams recorded one End Event with the original Command
ID. The ordinary CLI reported both Roles as unconfirmed. The
forced-loss case returned `client_outcome_unknown`. The suggested
`azami team show --team=TEAM_ID --operator` showed `ended: true`.
Reissuing the same Close with the original Command ID returned
`closure_notice_status: replayed` and the Ledger still had one
End Event and two advance notices. The original PostgreSQL exit 9
was not reproduced without the injected reply loss in this SQLite run.

The [samples](team-close-notice-wait/samples.tsv) and
[checksums](team-close-notice-wait/SHA256SUMS) preserve the public
evidence. The full rerun output SHA-256 was
`532802b27a9cd9523f32a067117630485a424d682663a04f9353d0247b899a51`.
The test stopped the fixture heartbeat and Server and released its
private temporary Ledger and sockets.

## Decision

Keep the existing ordering. The
[closure contract](../../../openspec/specs/herdr-formation-picker/spec.md#requirement-review-and-close-the-current-team)
gives active windows a bounded chance to receive advance notice, then
allows Close even with unconfirmed handoff. The
[dispatch lookup](../../../apps/server/src/workers/direct_delivery.rs#L518)
uses the current recipient seat. [Closing the Team](../../../packages/storage/migrations/sqlite/0020_direct_delivery.sql#L38)
removes those seats, so swapping Close and dispatch would lose that
delivery route. The deferred-notice design would need explicit
post-close delivery authority and a different notification contract.
No product code or deadline change was selected.

## Revisit conditions

Repeat the two-seat no-subscription Operator close with the same 1,200 ms
unary budget. Reopen the timeout diagnosis if a fresh SQLite or PostgreSQL
fixture returns exit 9 without the response drop. Capture the client
deadline, initial notice registration time, last notice and End Event
times, and writer and response timings for the same Command ID. Reopen
the ordering decision if post-close notification is required and a
candidate can show one End Event, no late delivery to the wrong window,
and notice handoff after seat removal.

## Preregistration for skipping the unsubscribed wait

On 2026-12-21, before comparing builds, reuse the no-subscription CLI
fixture above with two seats and a 1,200 ms unary budget. On the same
Linux shared check slot, compare the parent implementation and the
candidate with identical instrumentation and alternating revision order
across three pairs. Keep the original no-language control and dropped
Operator response runs. Measure the last notice to End timestamp gap
and CLI wall time. Require exactly one End Event, two notices and two
unconfirmed Roles on both versions. Adopt if the unsubscribed gap loses
the five-second budget by more than the baseline spread and an existing
subscribed-but-unconfirmed fixture still observes the wait. Verify
Member-only inspection after a lost close response separately. Record
any interrupted attempts and the actual environment.

## Results for skipping the unsubscribed wait

Use the same [fixture overlay](team-close-notice-wait/fixture.patch) and
command above on baseline `56e92251` and the implementation accompanying
this entry. Three alternating pairs ran in one shared check slot on
the same Linux x86-64 KVM platform and 32-vCPU guest. The one-minute load
average was 7.50 at entry. Both used Rust 1.100.1, the debug test profile,
and new disposable SQLite Ledgers on `/dev/shm`. Background work was
not isolated. CLI binary SHA-256 values were
`337027c37a9d0140fc833cec4ae5da3615bf725d4aaa27962e30cba3d60d4784`
for the baseline and
`75a23cc5be1665129770195ddd9712989db4c53c1655657c37025ee464fdfbaa`
for the candidate.

| Without a recipient subscription | Ordinary CLI samples | CLI p50 / p95 / p99 (ms) | CLI range (ms) | Last notice to End (ms) |
| --- | ---: | ---: | ---: | ---: |
| Baseline | 9 | 5,036.09 / 5,046.38 / 5,046.38 | 5,032.46–5,046.38 | 5,003–5,005 |
| Candidate | 9 | 30.45 / 46.18 / 46.18 | 29.08–46.18 | 2–3 |

The CLI median fell by 5,005.64 ms against a 13.92 ms baseline
range. Tail percentiles use nearest rank and are descriptive. There
were no rejected timed samples. With notices omitted, the in-process
control ran in 4.35–7.41 ms on the baseline and 4.76–8.24 ms on the
candidate. All ordinary CLI calls exited 0, reported both Roles as
unconfirmed and recorded two notices and one End Event. The three
intentionally dropped Operator replies on each build returned exit 9
and the original inspection command still showed the committed close.
See the [raw pairs](team-close-notice-wait/no-subscription-pairs.tsv)
and [checksums](team-close-notice-wait/SHA256SUMS).
The full run output SHA-256 was
`545812532ad4857dc361c43b85eb647d1186e46e53e64dab2722842333cfee1b`.

The subscribed Picker fixture still gave an unconfirmed recipient
the full notice wait and passed in 5.81 s. The seated Coordinator lost-reply fixture received
exit 9 with a read-only close reconciliation command. It confirmed
the original close from the same seat. Running that command before
the close left the Team open. Neither Coordinator check used Operator
credentials.

Adopt the narrower wait. It preserves the recorded advance notices and
the final Close checks. A live subscription on an unrelated Node does
not hold the Team open. The decisive difference is the removed fixed
wait, while CLI overhead and Ledger round-trip times depend on the
machine. Capture subscription state at notice dispatch if the
five-second wait recurs with no subscribed recipients.

## Integration measurement

Use the installed-CLI baseline fixture from `726301458` on the
combined revision. Measure the same synthetic auxiliary Team with
one seat. Use ordinary CLI process time from launch to exit. For each
backend and subscription state, take the first observation and 20
warm observations, retaining range, median and nearest-rank p95.
Keep SQLite WAL and disposable PostgreSQL 19, the Worker heartbeat,
the existing command budget and the same outcome assertions. The
subscribed cohort must deliver the advance notice and confirm its
receipt before Close. The unsubscribed cohort must report the
unconfirmed Role and complete without the five-second wait.
The earlier baseline evidence remains separate and unchanged.

The integrated CLI uses Team show for inspection and supplies the
exact close request in `retry_same_command` after exit 9. A manual
repeat uses the original Team, Command ID and authority. The
lost-response fixture checks the resulting replay and one End
Event. The previously measured procedure used a separate
reconciliation flag.

### Integrated result

The release fixture used `c7c755f8c3d4ba037a40e257e7bd6733221fbba3`,
with develop `ac17edf416578d4ca6be3b562c836cb0fdd96e22` merged.
The CLI executable SHA-256 was
`300f64c08a7f9541dfa8f2859a453e66d2283ddf713ac5f736a9a14140604a62`.
Only the test harness was overlaid with the CLI latency fixture.
The shared macOS arm64 host had 18 logical CPUs and one-minute
load averages of 24.86 and 23.58 at the boundaries. PostgreSQL
19.0 used an arm64 disposable container on the same host.
The initial measurements used the installed `8fbcc3d6` binary.
Their different run order and background load affect the smaller
timing differences.

| Backend | Recipient subscription | Previous p50 / p95 (ms) | First after merge (ms) | Warm n | After merge p50 / p95 (ms) | Warm range (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| SQLite | None | 5,014.677 / 5,021.233 | 10.240 | 20 | 9.508 / 12.280 | 8.680–13.015 |
| PostgreSQL 19 | None | 5,043.686 / 5,109.525 | 39.154 | 20 | 21.446 / 23.350 | 19.257–24.249 |
| SQLite | Subscribed and acknowledged | 116.727 / 118.530 | 115.889 | 20 | 114.335 / 116.269 | 112.443–117.726 |
| PostgreSQL 19 | Subscribed and acknowledged | 160.719 / 211.420 | 139.643 | 20 | 136.383 / 139.390 | 134.185–142.700 |

All 84 close calls exited successfully. The subscribed fixture
verified the advance offer, its receipt and an empty unconfirmed
Role list. The Server test checks that a subscription on another
Node cannot extend the wait and that unconfirmed Roles survive.
The existing Picker tests exercise a subscribed notification with
a missing acknowledgement and the advance notice before Close.
The subscribed path retains the original deadline and receipt
poll. The smaller timing differences in its table are descriptive.

The release lost-reply test verified exit 9 and false automatic
retry safety, the suggested Team show, and the exact manual repeat
with the original Command ID. The seated repeat returned the
recorded result. Its fixture asserted exactly one End Event and
no additional lifecycle Events. The Operator diagnostics test
enforces preserving explicit Operator authority in that guidance.

The [unsubscribed SQLite](team-close-notice-wait/integrated-unsubscribed-sqlite.tsv),
[unsubscribed PostgreSQL](team-close-notice-wait/integrated-unsubscribed-postgres.tsv),
[subscribed SQLite](team-close-notice-wait/integrated-subscribed-sqlite.tsv)
and [subscribed PostgreSQL](team-close-notice-wait/integrated-subscribed-postgres.tsv)
TSVs contain each timed call and exit status. The fixture is in
the separate baseline commit `726301458`, under
`docs/experiments/cli/fixtures/command-latency-baseline`. The
[checksum manifest](team-close-notice-wait/SHA256SUMS) covers
the original and integration evidence.

## Recheck after the reconnect review

The integrated candidate above used the presence of a Delivery
subscription to choose whether to wait. A newly handshaken Worker
generation starts without a subscription. Closing the Team during
that interval could remove the recipient seat before the new
subscription could receive the recorded notice.

The corrected branch checks live connections for the captured
recipient Nodes. The registry mutex protects only that check.
If no recipient has a live connection, one receipt-state read
per recipient preserves previously recorded confirmation and
the Server proceeds without a notice wait. If a recipient has
completed Handshake, it can subscribe and confirm handoff within
the existing five-second budget. The budget and the subscribed
recipient's receipt polling are unchanged.

The reconnect regression stopped the handoff future before
Subscribe. The preceding build failed because the future finished
at that boundary. The corrected test observed an advance offer
after replacement, checked that End was absent before receipt,
recorded the receipt and then observed one End. It also verified
that the original receipt stayed confirmed after disconnect.
The unrelated-Node test used a named Team, asserted that the
advance notice had been recorded and verified the unconfirmed Role.
A follow-up narrowed this check to generations that advertise direct
delivery. A live generation-only Worker with no observations or
subscription is covered by a regression test. The timing cohorts
below compare disconnected, subscribed, and reconnecting Workers.

### PostgreSQL 19 reproduction

Measure Operator CLI process launch to exit for a fresh one-seat
Team, one first observation and 20 subsequent observations for
each of three conditions. Alternate conditions within a round.
Use a disposable PostgreSQL 19 database. Disconnected means there
is no live connection for the recipient Node. Subscribed means
the Worker observes the seated window and has opened its
subscription before Close. Reconnecting means a replacement
generation exists before Close. The fixture withholds Subscribe
until the real Server path has chosen to wait, then observes the
window and confirms its advance notice. Both receiving cases check
the notice before End and confirm the receipt. All three conditions
check exactly one End for the operation and the reported Roles.
The no-connection condition is narrower than the historical
no-subscription condition.

Use the same product revision for the CLI and the disposable test
checkout. The [fixture overlay](team-close-notice-wait/instrument-reconnect-postgres.sh)
adds a test-only signal after the Server decides to wait and
attaches a synthetic notice renderer. Apply it only in the
disposable test checkout. The [runner](team-close-notice-wait/run-reconnect-postgres.sh)
creates and removes the PostgreSQL container and saves only numeric
sample rows for publication.

```sh
sh "$fixture/instrument-reconnect-postgres.sh"
cargo build --locked --release -p azami
cargo test --locked --release -p azami-server --lib --no-run --message-format=json > "$RESULTS/build.jsonl"
probe=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="azami_server" and .executable!=null) | .executable' "$RESULTS/build.jsonl")
run-heavy-check -- sh "$fixture/run-reconnect-postgres.sh" "$cli" "$probe" "$DOCKER_CONTEXT" "$RESULTS/reconnect-postgres"
```

The focused reconnect regression failed on the earlier handoff decision
and passed after the fix. Five focused Server tests passed together.
The full `mise run check` exited zero with Nextest reporting 1,778
passed and 155 skipped. OpenSpec strict validation passed all 101
items. An initial benchmark build stopped before sampling because its
notification hook was compiled in a non-test library. The corrected
overlay gates the hook to the test binary. The first timed fixture
attempt was rejected before Close because it supplied an Operator
token through the retired environment variable. The final fixture
registers and uses a saved Operator credential in its disposable
profile. Neither attempt contributed timing samples.

### PostgreSQL 19 reconnect results

The product sources match `f8a19c56fe9e3e0db1a568b3a64293b64557a188`.
The disposable benchmark uses a macOS arm64 release CLI and PostgreSQL
19.0 on loopback. The CLI SHA-256 was
`d80c5d7a24bce813490447c4fc92b883c1223c0f82d479e33efa9e3f0eeb1c27`.
The checkout used for the CLI build had the fix applied over the
previous commit before the fix commit existed. The Server test
overlay adds only a synthetic renderer and a reconnect signal.
The sample order was disconnected, subscribed and reconnecting
within each round. Medians and nearest-rank p95 use the 20 warm
samples in each condition. The prior elapsed series used a different
no-subscription condition and is historical context.

| Recipient condition | First (ms) | Warm n | Warm p50 / p95 (ms) | Warm range (ms) |
| --- | ---: | ---: | ---: | ---: |
| No subscription and no live connection | 132.560 | 20 | 48.923 / 85.809 | 28.141–124.548 |
| Subscribed and acknowledged | 185.523 | 20 | 167.081 / 184.484 | 142.657–251.693 |
| Handshake completed, then subscribed and acknowledged during Close | 186.142 | 20 | 172.398 / 202.848 | 142.138–210.472 |

All 63 Operator CLI calls exited zero. The fixture checked one End
per command and the unconfirmed Role only in the disconnected
condition. Each receiving window confirmed the notice before End.
The [raw samples](team-close-notice-wait/reconnect-postgres.tsv)
include the first sample and exit status. Both disposable PostgreSQL
containers were removed.
