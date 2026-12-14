+++
[[trials]]
date = "2026-12-15"
topic = "check"
trial_kind = "wall"
title = "Narrow the build identity Git isolation fixture"
anchor = "build-identity"
status = "On hold"
reason = "The focused fixture used 24 fewer nested builds, but its 10.30-second median saving stayed within the 16.277-second A/A bound."
revisit_when = "Repeat paired suite measurements with the same workload and qualifying negative controls."

[[trials]]
date = "2026-12-15"
topic = "check"
trial_kind = "wall"
title = "Compare APFS and RAM-backed scratch for skills recovery"
anchor = "skills-scratch"
status = "Adopted"
reason = "RAM-backed scratch shortened the recovery test by 13.147 seconds in paired median with all 17 checkpoints and 255 sync calls preserved. It is opt-in through AZAMI_TEST_SKILLS_SCRATCH; the default check does not use it."
revisit_when = "Repeat the same skills recovery comparison with an isolated RAM-backed volume and preserved recovery checks."
+++

# Focused trials for two slow workspace tests

## Preregistration

Use the worktree at `16710fc074904dc78c0eca5ce57a4614524c7282` as
the source baseline. Pin the candidate source and binary digests before
the paired runs. Cargo.lock SHA-256 is
`3664b509f2508db040178390f8e7522ab0c92c54a7289eb35f5a8bead35abe6b`.
Record the toolchain, nextest version, build profile, OS, architecture,
logical CPUs, available space, load and queue-provided build and test
limits at execution. Keep the current shared queue and its settings.
Run one pair at a time on the same machine and resources. Keep queue wait
separate. Alternate A/B and B/A. Record other load, and retain failed,
interrupted and invalid samples with their reasons. Suspend starts during
announced quiet intervals. Retain raw timing journals, SHA-256 and
cleanup information. Use the test profile and existing dependency cache
with freshly generated per-case fixtures and no random inputs beyond
temporary names. Keep checkout and dependency target placement constant.

### Build identity

Target [the Git isolation test](../../../apps/cli/tests/build_identity.rs#L265)
and [its Git subprocess helper](../../../xtask/tests/support/git.rs#L58).
A runs the existing fixture. B exercises the real Cargo build script with
both existing inherited Git environments, using a focused fixture to
check a local commit and clean/dirty state. The ordinary, index, linked
worktree and shared-target cases keep their existing assertions. See the
coverage inventory below. Stop if the narrower poisoned-environment
fixture cannot preserve the relevant isolation assertions.

Entry point is `mise exec -- cargo nextest run --locked --profile ci -p azami-cli --test build_identity`
under `run-heavy-check`. Use a nextest binary listing for each warmed
variant so trial runs reuse that same test binary via nextest metadata.
Each variant has one outer preparation build. All nested Cargo targets
are freshly created as in the existing test. Measure the nextest suite
wall and capture each nested Cargo duration and count using identical
temporary probes for A and B. Compare exact test IDs and statuses.
A/A 3 pairs and A/B 4 pairs, 35 minutes of active time. Adopt only if the
median paired suite-wall reduction is at least 10 s and exceeds the
largest absolute A/A pair difference. Both Git environments must still
check the decoy repository byte for byte. The real builds must verify
commit and clean/dirty output. A negative control that retains the
poisoned environment at the build boundary must fail before using it.
Run the normal workspace check and verify its inventory before adopting.

| Property | Candidate coverage |
| --- | --- |
| Two inherited Git environments and before/after decoy contents | Same parent harness in both arms |
| Child Git commands and real build-script environment | Existing isolation helper and explicit build-script assertion in both environments |
| Local repository commit and clean/dirty build output | Check in both environments with the same real generator |
| Git-free and nested archive discovery | Keep in the subprocess in both environments |
| Commit-only freshness, tracked/untracked edits and recovery, documentation-only edit, linked worktree separation and lost Git file | Existing unpoisoned watch and linked-worktree cases |
| Index and shared target semantics | Existing dedicated unpoisoned cases |

### Skills scratch

Target [the 17 boundary cases](../../../apps/cli/src/skills/tests.rs#L211)
and [durable writes](../../../apps/cli/src/skills/storage.rs#L454).
A uses a private APFS directory and B uses a disposable RAM-backed
volume on the same machine. Only fixture scratch placement varies.
Confirm the filesystem, available space and actual fixture paths.
Keep the same warmed test executable, run with a fresh private
`TMPDIR` each time, and preserve all 17 boundaries and sync calls.
Record mount and detach wall separately. A RAM-backed run cannot
demonstrate durable behavior across power failure.

Entry point is `mise exec -- cargo nextest run --locked --profile ci -p azami-cli --lib -E 'test(=skills::tests::interrupted_staging_is_preserved_and_install_starts_fresh)'`
under `run-heavy-check`. Prepare one test binary and run A/A 3 pairs
and A/B 4 pairs, with a 20-minute active budget. Record nextest's per-case
wall seconds as the primary metric, operation counts and outcomes.
Adopt only if the median paired reduction is at least 3 s and exceeds
the largest A/A pair difference, all boundary and sync counts and
recovery outcomes match, and a negative control confirms the test still
rejects a lost retained copy on both media. Defer use if volume setup
and cleanup consume the benefit in representative operation. Stop if
the volume or matching check cannot be established without changing the
host's existing configuration.

## Conditions

Both trials use the same Apple Silicon development host with 18 logical
CPUs, macOS 27.2.1, Rust 1.100.1 and nextest 0.9.152. The account-wide
queue has four slots. The admitted workload used eight Cargo build jobs
and eight nextest threads, as provided by the queue. The project used
the locked dependency graph and its existing dependency caches. Other
workloads ran on the host. The results can vary with host load, caches
and storage. Queue admission is separate from measured check or case
time.

An index-only admission waited 1,525 s and successfully generated both
preregistration entries. The first trial admission waited 1,619 s. It
ran from 02:30:00 to 02:31:01 JST. One baseline sample per trial passed
its tests but lacked some required probe output because the probe edits
did not match their intended source lines. Both samples were invalid
and excluded from the pairs. No comparison used either result. The
first attempt restored both sets of sources and detached the disposable
RAM disk. The corrected probes preserve the preregistered samples,
metrics, inputs and thresholds.

The second trial admission waited 681 s, beginning at 02:43:22 JST.
The one-, five- and fifteen-minute load averages at admission were
7.71, 9.85 and 10.80. All corrected build identity samples completed
within the 35-minute budget. The arrivals and load values for each
individual sample are in the restricted journal.

## Results

### Build identity suite

These are nextest suite-wall seconds. The original suite lists the
same eight test identities as the candidate, with the same passing
outcomes in every valid sample. The last column shows A minus B for
candidate pairs and absolute time difference for baseline pairs.

| Pair | Order | First (s) | Second (s) | Difference (s) |
| --- | --- | ---: | ---: | ---: |
| A/A 1 | A/A | 15.476 | 31.753 | 16.277 |
| A/A 2 | A/A | 27.470 | 40.937 | 13.467 |
| A/A 3 | A/A | 23.138 | 37.335 | 14.197 |
| A/B 1 | A/B | 32.900 | 15.886 | +17.014 |
| A/B 2 | B/A | 16.219 | 19.804 | +3.585 |
| A/B 3 | A/B | 13.896 | 36.055 | −22.159 |
| A/B 4 | B/A | 40.619 | 85.320 | +44.701 |

The candidate cut nested `cargo build` invocations from **71 to 47**
per full suite, including both decoy child runs. The median paired
reduction was **10.30 s**, below the A/A bound of **16.277 s**.
The slowest baseline observation spent 85.313 of its 85.320 s in
the isolation case. Suite timing varied widely even within A/A. The
sample establishes fewer builds and leaves the wall-time effect
inconclusive. No samples were dropped for timing alone.

The candidate passed under both decoy environments. The deliberate
negative control reintroduced the decoy
Git directory only for a disposable Cargo child. It failed the build
script's environment assertion before identity generation. The
decoy snapshot remained equal. The full workspace check was not run
because the candidate did not qualify for verification.

### Skills recovery test

Both filesystems were APFS. A used ordinary disk-backed scratch and B
used a 256 MiB RAM disk. The benchmark binary was identical on both
media. The primary metric below is nextest's individual case time,
excluding crate build, fixture-volume setup and teardown. The last
column uses the same sign and ordering conventions as the identity
table.

| Pair | Order | First (s) | Second (s) | Difference (s) |
| --- | --- | ---: | ---: | ---: |
| A/A 1 | A/A | 12.344 | 13.380 | 1.036 |
| A/A 2 | A/A | 12.957 | 12.787 | 0.170 |
| A/A 3 | A/A | 11.344 | 13.070 | 1.726 |
| A/B 1 | A/B | 13.693 | 0.201 | +13.492 |
| A/B 2 | B/A | 0.234 | 15.707 | +15.473 |
| A/B 3 | A/B | 12.545 | 0.202 | +12.343 |
| A/B 4 | B/A | 0.199 | 13.000 | +12.801 |

The median paired reduction was **13.147 s**, above the 3 s minimum
and the **1.726 s** A/A bound. Each of the 14 valid samples passed with
the same 17 operation and checkpoint combinations and **255** sync
calls. Each fixture was created under the assigned scratch directory.
Removing a retained file failed the preservation assertion on both
media. The setup timestamps span about 3 s, and unmount and eject
completed within the same logged second. That one setup and teardown
cost was below the measured saving for the targeted case. This
experiment did not measure the whole workspace's wall-time response.
It does not separate the costs of individual sync calls and other I/O.

### Originals and cleanup

The rerun used one queue admission from 02:43:22 to 02:53:38 JST,
running the two trials serially. Both trial scripts exited successfully.
The source probes and the build identity candidate were restored after
the experiment. Both RAM disks were unmounted and detached, and the
trial scratch directories were removed. The normal build target and
restricted evidence were retained.

The public inputs are the pinned revision and `Cargo.lock`. The
restricted journal includes both attempts, compiled binaries, exact
probe sources, runner scripts, case logs and summaries. Contact project
maintainers with artifact ID `do9-slow-trials-16710fc` and the manifest
checksum to inspect the originals.

| Evidence | SHA-256 |
| --- | --- |
| Per-case, probe and runner manifest | `edd06a57e546dd6cdee9a9e8a8b89c0e3e68cdbbc58b7b0cb43f846a755454ef` |
| Invalid first attempt queue log | `d3e550e164702eb828e09307e4730763d3d3dfac1dede044f1e21ff5451ac29c` |
| Valid trial queue log | `5bf521e42621edc3e3d49985b33e1873a96a570031e7e32e2455c0680d43ab72` |
| Identity runner log | `c87e5412a29a4078597e4c51051d2f187c6759c94d753d4b1e46ab49e9386f6a` |
| Skills runner log | `faf81508f38af732836b0720fd0949ff04f99eae2d9e4804af4ec66dbca5a80a` |
| Uninstrumented identity candidate source | `fd60e12ae922c979f616b4105c6060e64c1370c6fd96a99b30c9b3d067715df4` |
| Identity A executable | `5083123390aa0d784ca4c001c1fbdffd292b5196cf1b9dc9386c34c1d59fd624` |
| Identity B executable | `3de9e96b2d70f1ddd64a9cda0cb08830df9e908a0a4c8c84924ba16d2ab885e6` |
| Skills A/B executable | `94fb8eb07b5941d791cba43d477a34b60aed1e92b8297ac2b3cd8f4e547339e9` |
| Adopted skills source | `301c0fd8e80faa22c90fec4aad2ef7d8c4e098bfe995dc3de04528ad1ce5f5cb` |
| Adopted skills test executable | `7c3cbd46683c96b221a0c5a40c7624be6c0328ce651c17ab0ea6b7242d25dad9` |
| Adopted-path verification log | `7f8a14ac6690db4a0943149d0ddcc374de3fd685168c5b8076baf489b564b203` |

## Decision

**Build identity — On hold.** The reduction in nested build count is
repeatable. The median time reduction fits within the ordinary A/A
spread, so the checkout keeps the existing fixture.

**Skills scratch — Adopted for the recovery case.** The durable
write implementation and default fixture placement are retained.
Set the test-only `AZAMI_TEST_SKILLS_SCRATCH` to an existing writable
directory on a prepared RAM-backed volume to use the measured placement
for this one case. The test creates and removes its own private fixture
directories there. The test runner leaves provisioning and removal
of the volume to the caller.

```sh
run-heavy-check -- env AZAMI_TEST_SKILLS_SCRATCH="$ram_scratch" \
  mise exec -- cargo nextest run --locked --profile ci -p azami-cli --lib \
  -E 'test(=skills::tests::interrupted_staging_is_preserved_and_install_starts_fresh)'
```

The final code passed all 14 skills tests with its ordinary scratch
placement. The same executable passed the one recovery test with
the override on a disposable RAM disk and with `TMPDIR` pointing
to a nonexistent directory, exercising the explicit placement. It
removed all fixture contents and the volume was detached. These
checks used a separate shared queue slot after a 143 s wait.
Workspace-wide and PostgreSQL checks were outside this verification.

## Revisit conditions

Repeat the build identity comparison on the same source and fixture inputs
when matched A/A pairs show a tighter elapsed-time band. Keep both
poisoned environments and the existing eight test identities and apply
the same 10 s minimum and A/A comparison. Any proposal to provision
RAM-backed storage automatically needs a separate whole-check
measurement that includes volume management and reports coverage.
