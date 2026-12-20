+++
date = "2026-12-15"
topic = "worker"
trial_kind = "diagnosis"
title = "Attribute managed Worker PATH lookups during native delivery"
status = "On hold"
reason = "The Codex route searches the saved PATH once per attempt and may search again inside launcher scripts. Herdr and the Claude socket route do not use executable lookup."
revisit_when = "On a disposable macOS Worker compare the same native binary and interpreter launcher with and without the suspect PATH entries, counting misses and timing offer-to-native input and visible turn start separately."
+++

# Managed Worker PATH lookups during native delivery

Paired delivery timing, A/A spread, and load for the external observation: Not measured or Unverified as specified below.

## Preregistration

This is a source attribution at `95375abf`, following a separate report
of slow lookups through a nonexistent automounter-backed directory. Do not
inspect or change the installed service or its environment. Before timing,
register an alternating A/A and A/B test on an expendable macOS Worker. Use
one fixed synthetic Assignment and immutable recipient, one missing directory
at a time, the same direct Codex binary and a separate cohort with an
interpreter launcher. Preserve routing, input and receipt outcomes. Collect
lookup counts and durations, Worker offer-to-native submission, and a
separately observed turn start. Keep first-touch and warm lookups separate.
Require one native submission, a preserved valid PATH order, and a paired
improvement above A/A spread before recommending a product change.

## Conditions

Pinned product source only. No candidate revision, binaries, host sampling,
fixture execution, or timing trial. A report from two macOS deployments
described about 11 ms per lookup through an absent automounter-backed entry,
while ordinary entries were near zero. Exact paths, machine identifiers,
and the original timing data are unavailable in this public record. Cache,
load, sample size, and measurement boundaries of that observation are
unverified. The 11 ms below is an input to conditional arithmetic.

## Results

[`service_path`](../../../apps/azami/src/worker_service.rs#L822)
keeps syntactically valid absolute entries in order without checking
existence or removing duplicates. [The service plan](../../../apps/azami/src/worker_service.rs#L965)
saves it and [LaunchAgent arguments](../../../apps/azami/src/worker_service.rs#L383)
restore that environment. [The managed host](../../../apps/azami/src/managed_worker.rs#L699)
starts the child at a pinned executable path with the plan environment.
Changing the live shell PATH does not update an installed definition.
[Install convergence](../../../apps/azami/src/worker_service.rs#L1398)
uses the retained plan for an existing complete registration.

| Native route or phase | Where the saved PATH is searched | Conditional delay from one slow missing entry |
| --- | --- | --- |
| Herdr observations and foreground identity | Zero executable searches. The provider uses existing Herdr Unix socket calls, including native-session lookup and foreground inspection. | Zero from this cause. |
| Claude macOS socket | Zero Worker PATH searches. Foreground inspection uses the Herdr socket and system process data, then connects directly to the Claude socket. Reverification and a second observation can cost time independently. | Zero from this cause. |
| Codex with a direct binary, successful attempt | One explicit ordered filesystem scan until the first matching executable. The capability check and queue submission both spawn the already-resolved absolute path. Each matching missing PATH entry before it is probed once. | About 11 ms per occurrence reached by the scan, zero if Codex resolves before it. |
| Codex with an interpreter resolved through PATH | The same Worker scan, plus the interpreter lookup in each of the two launcher invocations, if the relevant entry precedes the interpreter. Further launcher subprocesses depend on the wrapper and are unverified. | Up to about 33 ms for one missing entry reached by all three known searches at the reported 11 ms each. |
| Codex recovery check followed by handoff | The read-only check may repeat the Worker scan and capability probe without input. The later handoff resolves the route again. | About 22 ms for one reached entry and a direct binary. With the same interpreter launcher as above, about 55 ms when all five searches reach it. Repeated unsuccessful checks add their own costs. |

Evidence: [Herdr provider](../../../plugins/herdr/src/worker.rs#L99),
[foreground process reads](../../../plugins/herdr/src/observation.rs#L286),
[macOS Claude identity](../../../plugins/herdr/src/worker.rs#L155) and
[process configuration](../../../plugins/herdr/src/worker.rs#L245),
[Codex route selection](../../../apps/worker/src/delivery.rs#L1020),
[read-only recovery return](../../../apps/worker/src/delivery.rs#L1097),
[executable scan and probe](../../../apps/worker/src/delivery.rs#L1523),
and [absolute-path submission](../../../apps/worker/src/delivery.rs#L1622).
[The service PATH fixture](../../../apps/azami/src/worker_service/path_tests.rs#L44)
models the interpreter case. It was inspected, not executed here.

On a successful direct-binary Codex route this cost is before bind and
admission. It adds to the critical path if that lookup reaches the slow
entry. The reported value alone does not explain seconds of wakeup delay,
time spent in a capacity queue, a native thread waiting for attention, or
when the turn starts. Deferrals before starting route selection do not
perform that scan. An unsuccessful Codex lookup touches all eligible
entries, has no child submission, and can contribute to a later recovery
cycle separately. The machine dependence is expected to be high because
filesystem, mount and cache state determine the cost. Conditional counts
are source-derived and do not depend on a timing instrument. No sampled
originals or SHA-256 are available for the external 11 ms report; no new
measurements were performed and no test service was started.

## Decision

Leave changes on hold. Compare these approaches after reproducing the delay
with the actual launcher format in a disposable environment.

| Approach | Coverage and cost |
| --- | --- |
| Filter nonexistent directories once at registration | Moves one probe per supplied directory into registration and can help the Worker scan and downstream wrappers on fresh installs. A simple existence check also discards temporarily unmounted and late-created directory entries. It can slow registration, and does not fix already-saved PATHs through existing convergence. Avoid dropping permission errors as if they confirmed absence. |
| Stable deduplication at registration | Removes only excess occurrences of an identical component without probing it and preserves first-match order. A unique slow entry remains. Existing registrations still need a plan change to benefit. |
| Retain the successful executable location within a Worker generation | Avoids the Worker's repeated prefix scan. It leaves launcher-internal PATH searches. Correct requalification is needed when an executable or its PATH precedence changes, and after permission or transient lookup failures. Keep the live session and independent input-admission checks. |

## Revisit conditions

Count visits to each synthetic PATH entry and record paired milliseconds
for clean versus slow-entry paths. Include the missing executable and
temporarily absent directory cases, and report what an existing registration
would need to benefit. Use the existing
[Codex delivery evidence boundaries](../decisions/defer-codex-delivery-stage-measurement.md)
for turn visibility. Leave the delay unquantified for deployments whose
wrapper and storage topology differ from the pinned fixture.
