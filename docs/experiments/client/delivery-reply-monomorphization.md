+++
date = "2026-12-19"
topic = "client"
trial_kind = "size"
title = "Share type-independent Delivery RPC retry work"
status = "Declined"
reason = "All dist pairs saved 128 bytes of .text against the registered 8 KiB floor. The Delivery reply symbol group was unchanged and both ELF files grew."
revisit_when = "Use matched Linux release and dist Azami builds when source or emitted-code inspection identifies substantial duplicated retry work. Keep the registered size, build-cost, and correctness criteria."
+++

# Share type-independent Delivery RPC retry work

## Preregistration

### Question and candidate

Can a shared retry decision and delay reduce the linked Delivery RPC
code in the dist executable? The earlier symbol survey found 8 symbols
and 24,064 bytes in release and 4 symbols and 67,052 bytes in dist for the
normalized `delivery_reply` closure group. A group can merge different
closure sites, and inlining can move code to other groups. Treat these
measurements as a lead, and establish a new baseline for this trial.
[Release and dist symbol survey](../check/azami-release-monomorphization.md#mono-watch-profiles)

At `packages/client/src/lib.rs:1275`, callers send typed RPC requests and
receive a typed response or an Event ID. Try one split at
`packages/client/src/lib.rs:2843`. Move the retry decision and delay out of
`with_one_retry` into a concrete async helper taking the absolute deadline
and whether the first result was `Unavailable`. Keep the typed await,
response extraction, and optional second attempt in the existing generic
wrapper. Retain the concrete deadline, call-options, and error helpers,
and keep `delivery_rpc_error` as the Delivery classifier. Both Delivery
and Worker observation already use `with_one_retry`, so verify both
callers. Keep the generated stubs and public signatures. Use the current
Rust types and add only the helper needed for sharing. Consider another
standard-library type only when it expresses the behavior more clearly
or makes the same boundary useful to other callers. Judge the change
by emitted code and behavior. The compiler may inline the helper again.
[Delivery caller](../../../packages/client/src/lib.rs#L1275)
[Retry helper](../../../packages/client/src/lib.rs#L2843)

### Behavior to preserve

- Compute one deadline from the unary budget capped by the enclosing
  invocation deadline. Both attempts use that deadline, including
  `timeout_at` and the remaining timeout in the RPC call options.
- Retry only `ClientError::Unavailable`, once, after the existing 25 ms
  delay and only when the remaining budget exceeds that delay. Reuse the
  original request, Command ID and connection generation. Preserve the
  second result and cancellation behavior.
- Preserve local `DeadlineExceeded`, the Delivery-specific RPC rejection
  codes and recovery actions, and the existing fallback RPC mapping.
  Preserve the observation caller's own error mapping and outcome.
  Keep typed success responses and the empty Event ID refusal.
- Preserve the single-attempt input admission path. Its missing or
  uncertain response still requires reconciliation. Keep the separate
  backoff path outside this change.

### Inputs and commands

Baseline A is clean `480a306634f11c607fc27ac4a575d4f75d457ba3`. Pin
candidate B after review and record its exact commit and source diff
before running the build. Use the locked checkout as the build fixture,
with the same lockfile, workspace features, paths, target and arguments
for A and B. Record each input commit, lockfile SHA-256, and the SHA-256
and reported revision of every unstripped ELF. The candidate commit and
binary digests are pending.

Use one x86-64 GNU/Linux development host, Rust and Cargo 1.100.1, and
mono-watch v0.1.1. Use the shared heavy-check queue with one isolated
build at a time, eight Cargo jobs, a fixed CPU affinity across samples,
cached dependency downloads and a fresh target for each build. Disable
incremental compilation, compiler wrappers and extra Rust flags. Check
available CPU and memory, disk space, kernel and tool versions and
permission to count user-mode instructions. Record VM and CPU details,
affinity, queue wait, colocated activity and load with each pair. Expect
no competing heavy workload. Record deviations and withhold timing
conclusions on pairs with materially different load.

For each profile (`release` or `dist`), build the same executable with
the workspace defaults, including Thin LTO and one codegen unit for
dist. Set `CARGO_TARGET_DIR` to a new directory on the same build
filesystem for every sample and use a primed Cargo source cache:

```sh
{
    time -p env CARGO_INCREMENTAL=0 perf stat -x, -e instructions:u \
        -o "$sample_perf_log" -- \
        cargo build --locked --offline --profile "$profile" --timings \
            -p azami --bin azami -j 8
} > "$sample_build_log" 2>&1
```

Record whole-build user-mode retired instructions and elapsed wall
seconds for this command. Keep Cargo unit timings for diagnosis. If
the counter is unavailable, record that outcome and use the same Cargo
command without perf for the size evidence. Time is descriptive for
any cohort with incompatible counter or load conditions.

Scan each executable with the
[registered mono-watch command](../check/azami-release-monomorphization.md#mono-watch-profile-survey-conditions),
using its revision, profile and fixed crate list from Cargo metadata.
Keep the full JSON and compare by exact normalized group name within
each profile. Count and sum bytes for `delivery_reply`, `with_one_retry`,
and any new helper. Report individual groups, and report a subtotal
only for distinct addresses when attribution can be established.
An absent group can reflect inlining. Check callers and the new helper
before treating a name change as a reduction. Record the ELF `.text`
and file bytes. Compare normalized verification outputs and exit codes.
Normalize only scratch paths, revision labels, and timestamps or reported
durations outside the assertions.

Run the same tests on both revisions outside the timed builds. Apply the
same test-only changes to A and B for verification. Keep the measured
baseline at the original commit and the measured candidate diff limited
to production code. Run these commands from the workspace root:

```sh
cargo test --locked -p azami-client --lib
cargo test --locked -p azami-client --lib tests::worker_observation_retry_preserves_request_and_outcome -- --exact
cargo test --locked -p azami-client --lib tests::unary_retry_keeps_the_original_deadline_and_requires_more_than_the_delay -- --exact
cargo test --locked -p azami-worker --lib connection::tests::a_lost_begin_response_allows_reconnect_without_retrying_admission -- --exact
cargo test --locked -p azami-worker --lib connection::tests::expired_bind_and_receipt_reconnect_without_repeating_either_rpc -- --exact
cargo test --locked -p azami-worker --lib delivery::tests::a_lost_begin_response_consumes_the_local_admission_attempt -- --exact
cargo test --locked -p azami-worker --lib delivery::tests::evidence_only_and_unspecified_offers_never_request_admission_or_input -- --exact
cargo test --locked -p azami-worker --lib delivery::tests::reconcile_builds_a_receipt_only_from_existing_proof_without_submitting -- --exact
cargo test --locked -p azami-worker --lib delivery::tests::lost_begin_reoffer_reconciles_the_original_delivery_without_input -- --exact
```

- The observation loopback starts with generation `generation`,
  sequence 7 and a pane removal for `fixture-pane`. First Unavailable
  followed by Accepted, SnapshotRequired, or another Unavailable uses
  exactly two calls. Compare the protobuf bytes, sequence, generation
  and payload. Return the corresponding outcome or Unavailable after
  the second call. An InvalidArgument response uses one call and
  retains the existing ServerErrorUnknown classification.
- Use a paused clock for the shared one-retry helper. Test 24 ms and
  exactly 25 ms remaining with one call and no retry. With 26 ms
  remaining and Unavailable, issue exactly two calls 25 ms apart,
  passing the same absolute deadline on both calls. Return the second
  result.
- Use the existing Worker gate, reconnect, and evidence-only tests.
  Supplement them with a loopback Worker fixture. An Unavailable Begin
  response leaves the outcome unknown after one Begin RPC. Reoffer the
  original Delivery ID as Reconcile, run its evidence lookup and record
  its Receipt with the original correlation and Command IDs. Begin
  stays at one and provider input stays at zero. The existing
  expired-Bind/Receipt test retains its two distinct RPCs, one each, and
  the typed generation-expired rejection.

### Samples and decision rule

Run one untimed baseline warm-up per profile to prime the download
cache before measured builds. A sample is one fresh-target build and
its resulting ELF. Collect two A/A pairs and three A/B pairs per
profile in the order A/A, A/B, B/A, A/A, A/B. Keep each pair together
in the queue and alternate the order of the two profiles across rounds.
Reread the first baseline and candidate ELF in each profile with
mono-watch and require identical JSON per ELF. These repeated reads
check the analyzer. The fresh A/A builds measure build variation.

Allow up to 100 minutes of execution per profile, excluding waiting for
the shared queue, and up to 12 minutes per build. Keep all attempted
pairs, including failed, interrupted and invalid runs. If a sample is
interrupted or has mismatched inputs or competing heavy load, record the
reason and repeat the full pair once within the budget. Stop on a
correctness regression or unexplained A/A output or size difference.
Record an incomplete cohort as inconclusive. Report the pair values,
median paired differences, and largest absolute A/A difference per
metric and profile. The sample supports a local size decision and
descriptive build-cost comparisons. Runtime RPC latency and other
compilers or platforms are outside the claim.

Adopt only if the behavior checks pass, all three dist pairs save at
least 8 KiB of `.text` and exceed the largest dist A/A size difference,
and release `.text` does not grow beyond its A/A spread in any pair.
The 8 KiB floor is a practical whole-binary gain for adding the helper,
about one eighth of the earlier dist group. Check the changed symbol
groups and emitted callers for evidence that the retry work is shared.
Treat a shift in named attribution alone as inconclusive.

A build-instruction increase across all three pairs in either profile
that exceeds both its A/A spread and 1% of the paired baseline is a
reason to leave the change on hold. If retired instructions cannot be collected,
retain the size observations and leave adoption on hold.
A consistent wall-time regression beyond both A/A spread and 5% in
comparable load conditions also leaves the change on hold pending
explanation. Smaller differences or mixed signs are inconclusive. Do
not adopt on copy counts, line counts, or build time alone.

Preserve sample logs, ELF hashes, scan JSON, fixture details and the
attempt journal in durable evidence storage. Record the manifest SHA-256
and access instructions here, then verify that the trial's temporary
processes and build artifacts were cleaned up.

## Conditions

Ran December 19, 2026 on a GNU/Linux x86-64 development host with Linux
7.3.6 and an AMD Ryzen 9 9955HX KVM guest. The build had 32 visible
CPUs, affinity 0–31 and eight Cargo jobs. It used Rust and Cargo 1.100.1,
LLVM 23.1.5, mono-watch v0.1.1 and perf 7.3.7. The observed baseline was
`480a306634f11c607fc27ac4a575d4f75d457ba3`, and the production-only candidate was
`c6efe4ae142fa9ec479bf53ea8d47e83b3c0fb44`. The lockfile SHA-256 was
`05713392ad6f9dc4002d864dacd28b4bb46b6cdfdf7bef00786ba59777ff43e6`.
Builds reused source downloads, removed each target before the next
sample and reported the expected clean input revision.
Each profile had one unmeasured warm-up.

Pairs acquired their own slots in a two-slot build queue and ran one
build at a time for this trial. Other work sometimes occupied the second
slot. One-minute load during measured build boundaries ranged from
`2.84` to `11.10`. Keep the wall-clock observations
descriptive because the amount of competing work changed. Queue wait and
the symbol scan are outside the compiler wall time and instruction totals.

The test-only fixture patch had SHA-256
`65663d170982c9395fcc67e347aa6c6ebc687d0da109ebeaadcaeb0af3fe9361`.
Both revisions passed the client library suite (68 passed, one ignored),
two focused client cases, and six exact Worker cases.
A first fixture build failed before sampling because the generated
SnapshotRequired response stores a boxed message. The amended fixture
passed on both revisions. This setup failure is in the originals.

## Results

Ten pairs completed, five per profile with two A/A and three A/B.
All 20 sampled builds and symbol scans succeeded. The two A/A pairs per
profile matched on ELF hashes, sizes and full scan JSON. Repeated mono-watch
reads of the same ELF during the first two rounds also matched.

| Profile | A ELF SHA-256 | B ELF SHA-256 | A → B .text (B) | A → B ELF (B) |
| --- | --- | --- | ---: | ---: |
| release | `71d44974d127728ee09a210392c387ad02e05e16fdeacd097542412ee3cf9238` | `62169b4e224c34737ddcdbcca72d8319b304cc19ba2948a0f64166f65bb0b749` | 30,402,614 → 30,402,614 | 54,180,968 → 54,186,160 |
| dist | `ad291132468f5e31564ab4c3d8ac4d523628219dd3ba74ea3255ce50eee3642c` | `e7f023d21d1527c4ffe62b9ae6b6f28763e845482dbb737ffeb5194b01a0a35a` | 24,052,806 → 24,052,678 | 37,052,176 → 37,052,552 |

Each row reports the observed run order. The metric columns read A to B
even for the B/A rows. A/A rows read from the first build to the second.
Instruction values are user-mode retired instructions in trillions.

| Profile | Round and order | Δ .text (B) | Δ ELF (B) | Instructions (×10¹²) | Build wall (s) |
| --- | --- | ---: | ---: | ---: | ---: |
| release | 1 A/A | 0 | 0 | 3.467494 → 3.467445 | 143.23 → 155.81 |
| release | 2 A/B | 0 | +5,192 | 3.467174 → 3.467181 | 128.99 → 121.01 |
| release | 3 B/A | 0 | +5,192 | 3.467377 → 3.466828 | 118.09 → 114.85 |
| release | 4 A/A | 0 | 0 | 3.467406 → 3.467232 | 110.35 → 113.36 |
| release | 5 A/B | 0 | +5,192 | 3.467267 → 3.467056 | 114.49 → 120.30 |
| dist | 1 A/A | 0 | 0 | 2.898059 → 2.898680 | 220.95 → 231.83 |
| dist | 2 A/B | −128 | +376 | 2.898572 → 2.898367 | 180.00 → 210.87 |
| dist | 3 B/A | −128 | +376 | 2.898837 → 2.899176 | 184.01 → 201.15 |
| dist | 4 A/A | 0 | 0 | 2.898273 → 2.898821 | 175.29 → 174.84 |
| dist | 5 A/B | −128 | +376 | 2.898374 → 2.898855 | 198.96 → 199.51 |

| Profile | Max A/A .text spread (B) | Max A/A instruction spread | Max A/A wall spread (s) | Median A/B instruction change | Median A/B wall change (s) |
| --- | ---: | ---: | ---: | ---: | ---: |
| release | 0 | 174,394,310 | 12.58 | −210,888,611 | -3.24 |
| dist | 0 | 620,709,137 | 10.88 | +338,971,213 | 17.14 |

The A/B instruction differences ranged from -0.0158% to +0.0166%.
No profile reached the registered 1% instruction-regression threshold.
Dist elapsed time increased in all three pairs by 0.55 to 30.87 seconds.
One increase fell within the 10.88-second dist A/A spread. Release
changes had mixed signs. Competing load limits interpretation of
these wall-time observations.

| Profile | Normalized mono-watch group | A copies / bytes | B copies / bytes |
| --- | --- | ---: | ---: |
| release | `ConnectedWorker::delivery_reply::{closure}::{closure}::{closure}` | 8 / 24,064 | 8 / 24,064 |
| release | `wait_for_unary_retry::{closure}` | No named group | 4 / 1,828 |
| dist | `ConnectedWorker::delivery_reply::{closure}::{closure}::{closure}` | 4 / 67,052 | 4 / 67,052 |
| dist | `wait_for_unary_retry::{closure}` | No named group | 1 / 496 |

Both profiles retained the same Delivery reply group counts and bytes.
The concrete helper gained a named group, while the main group's unchanged
size gives no evidence that this split eliminated substantial duplicated
code. The symbol counts can differ from type-specific instance counts.

Restricted maintainer evidence `2026-12-19-azami-delivery-reply-monomorphization`
retains the 20 full scan records, fixture setup and test logs, compiler and perf
output, queue observations, patches and analysis scripts. Contact the
project maintainers for those originals. Its `SHA256SUMS` has digest
`faf1024524e1489853455a68cf31eb3001ba7baa4035103646a52e3e1889ba04`.
The executable hashes above identify the measured inputs to the scans. The temporary scanner, builds
and test checkout were removed after preserving and verifying the logs.

## Decision

Declined. Each of the three dist pairs saved 128 bytes of `.text` against the
8 KiB minimum. Release `.text` stayed flat and the complete ELF grew
in both profiles. The behavioral checks passed. Leave the candidate
implementation out of the shipped change and retain this result and
the verification patch for follow-up. These size results apply to the
tested GNU/Linux target and toolchain. Other targets are unmeasured.

## Revisit conditions

Reopen if source or emitted-code inspection identifies substantial
type-independent work still duplicated across the actual Delivery
callers. Preregister one candidate and rerun the matched Linux release
and dist `azami` builds and behavior checks. Apply the same 8 KiB
dist `.text` floor or record a new threshold and rationale before
measuring a different proposal.
