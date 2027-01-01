+++
date = "2027-01-01"
topic = "check"
trial_kind = "ci-time"
title = "Run the PostgreSQL recovery soak beside the other full-check stages"
status = "On hold"
reason = "The overlapped run was 315 seconds shorter but failed one PostgreSQL test on a timing race."
revisit_when = "Fix the event race in the Team reference test, then repeat the overlapped run against the registered criteria."
+++

# PostgreSQL recovery soak beside the full-check stages

## Preregistration

The maintainer's full macOS check at `3047fbecca1d3fe0c17c044d04006ef48e4f1ffa`
took 1,444 seconds. Its PostgreSQL stage took 710 seconds, of which one
ten-minute recovery soak
(`apps/server/src/workers/team_directory_tests/delivery_soak.rs`) took 613.
The other 241 tests in that stage sum to 525 seconds across four slots.

Start PostgreSQL before the SQLite stage and run the soak in its own Nextest
process beside the later stages. Run the other PostgreSQL tests with three
slots, so that no more than four share the service. Leave every test, filter
outcome and time limit unchanged. Compare one overlapped run of the same
commit on the same host with the recorded sequential run.

Adopt the order if the run passes 2,398 SQLite and 242 PostgreSQL tests, the
soak stays within its existing five-second recovery bound, and the total time
falls by at least 300 seconds. Record the largest soak recovery time. A failed
soak, a renamed soak, a failed stage, a failed VM start and an interruption
must each make the check fail and leave no VM or checkout behind.

## Conditions

- Both runs check `3047fbecca1d3fe0c17c044d04006ef48e4f1ffa` on the same
  desktop macOS 27.3 host, in the same shared heavy-check slot, with four
  Cargo jobs and four Nextest threads. There is one run per order.
- The sequential run dates from before this trial. Other worktrees compiled
  outside the slot during the overlapped run. Its load was not sampled; one
  minute after it ended the load averages were 39.36, 46.86, and 42.66 on ten
  cores. The load during the sequential run is unknown.
- The check script is maintainer tooling outside this repository.

## Results

| Stage | Sequential | Overlapped |
| --- | --- | --- |
| Total | 1,444 s, exit 0 | 1,129 s, exit 1 |
| Clippy | 72 s | 88 s |
| PostgreSQL VM start | 66 s | 70 s |
| SQLite | 373 s, 2,398 passed | 423 s, 2,398 passed |
| Repository checks | 120 s | 155 s |
| PostgreSQL without the soak | Not separated | 257 s, 240 passed, 1 failed |
| Recovery soak | Inside the 710 s PostgreSQL stage, passed | 758 s beside other stages, including its build, passed |
| Standalone | 49 s | 77 s |

The soak recorded 420 handoffs. Recovery took 0.379 s at the median, 1.115 s
at p95, and 2.317 s at most, within its five-second bound. The sequential run
did not keep the soak's output, so there is no earlier value to compare.
The soak ended before the remaining stages did, so it no longer determines
the total time.

`postgres_team_writes_resolve_references` failed. It compares a Team's whole
event history before and after four refused commands, and the background
handling of the Team's creation notice added an event in between. The SQLite
form of the same test, at `ed029f1c1`, separates the two cases:

| Time between the first read and the refused commands | Result |
| --- | --- |
| Unchanged | 50 of 50 passed. The first read lacked the offer event in all 40 runs that recorded it. |
| Wait for the next event | 10 of 10 failed at the same assertion. The event arrived 909 to 968 ms after the first read. |

The test therefore passes only when the four commands finish before that
event. The failed run took 4.8 s, against 2.4 s in the sequential run. Whether
the overlap or the other load slowed it is unverified.

Simulated runs of the check script with stand-in commands covered a failed
test stage, a failed VM start, a failed soak, a renamed soak, and an
interruption. Each failing case exited 1. Every case, including the
interruption, left no VM, process, or checkout behind. After the measured run
the script was corrected to record when the soak ended rather than when it
was collected. The simulations were repeated; the full check was not.

## Decision

Keep the sequential order. The time criterion was met, but the run missed the
requirement that all 242 PostgreSQL tests pass.

## Follow-up

On 2027-01-02 the Team reference test was changed to wait for the recorded
deferral of the creation notice before its first read. Its comparison after
the refused commands is unchanged. With a three-second delay after the first
read, the old test failed and the new one passed on SQLite and PostgreSQL.
The overlapped run has not been repeated, so the decision stands.

## Revisit conditions

Make the Team reference test independent of the background notice without
dropping its assertion that refused commands write nothing. Then repeat the
overlapped run once against the registered criteria.

## Evidence

Maintainers hold the logs, which contain local paths. SHA-256 digests:

- sequential stage table: `159506a2af5223971ce1d006087e2e90ba936add99e52ab6beb4b4bf1115cc1f`
- overlapped stage table: `26841ace33d665c91ad45345030df5336320c676af4ab056a74536ea5935886d`
- overlapped PostgreSQL log: `57ebecd336da8e5d8210e1bb897bb0563df7e381c6455ed435a254eff9eae323`
- overlapped soak log: `bf5ce431b1e399caa7b98f96db69597536e4477c688d1bab84f33f897b07bf82`
