# Storage integration test binaries

## Hypothesis and decision criteria

Cargo builds and links a separate executable for each top-level integration
test target. Combining the five storage targets into one should reduce cold
test compilation work, while keeping the ordinary library build unchanged.
The storage crate has the highest target count in this workspace.

Measure retired user instructions with `perf stat -e instructions:u`.
Elapsed time and total bytes of the integration executables are secondary.
For each entry point, freeze the largest absolute paired relative difference
from three completed A/A pairs. Then collect four A/B pairs in AB, BA, AB,
BA order. Adopt only if the median paired instruction saving in the cold
test compile exceeds both its frozen A/A width and 0.5%, at least three
pairs improve, and the median instruction change in the ordinary build
does not exceed its A/A width or 0.5%, whichever is larger. Stop before
A/B if either A/A width exceeds 2%, a build fails, or a counter has less
than 99% coverage. Preserve the exact multiset of nextest test names and
ignored states, the test bodies and fixtures, and the workspace checks.

## Conditions

- Baseline: `2a18d2a132dcadb1d421ab57f30e52398f13dc12`.
- Inputs: the locked storage package and its existing tests and fixtures.
  The candidate changes only how the test source is compiled into targets.
- Fixed setup: Rust 1.100.1 on x86-64 Linux and an AMD Ryzen 9 9955HX.
  Use four Cargo jobs, repository default development and test profiles,
  incremental compilation disabled, and no compiler cache. Use cached
  registry downloads, offline Cargo, and a new empty target directory for
  every measured command. Keep operating-system caches as they are.
- Entry points: `cargo build --locked --offline -p azami-storage -j 4`
  and `cargo test --locked --offline -p azami-storage -j 4 --tests --no-run`.
  The latter compiles test targets without timing their execution.
- Serialize entire pairs through a shared local build slot. Record host load
  at each start. Collect the nextest inventory outside the timed region.
- Input identifiers at the baseline are Git blob
  `2569802438cac5a99bfc1a23f8975f7d297fe34d` for `Cargo.lock` and Git tree
  `f078a9144db6e9446dcace3cf49888808031f3d1` for
  `packages/storage/tests`. The candidate keeps the fixture at its original
  path. The elapsed column uses Cargo's reported build duration because
  this host's perf event for duration returned zero.
- OS kernel: Linux 7.3.6-3-cachyos.

## Integration targets at the baseline

| Package | Targets |
| --- | ---: |
| azami-storage | 5 |
| azami-formation | 3 |
| azami-protocol | 2 |
| azami | 1 |
| azami-cli | 1 |
| xtask | 1 |
| **Total** | **13** |

The candidate reduces the storage count to one and leaves all other
packages unchanged. Tests stay at the top level of the test crate so
their discovered names stay the same when the binary name changes.

## Measurement setup correction

The first two baseline builds completed, but binary size collection
stopped because it assumed a fixed Cargo output directory. The measured
series started again with empty targets and read executable paths from
Cargo's output. It uses the same commands, profiles, and decision criteria.
Paired relative differences use the mean instruction count of the two
runs as the denominator.

In the first A/B pair, size collection stopped after Cargo completed
the candidate build. Cargo used a relative executable path when the
target directory was under the current checkout. The recorded perf
counter, Cargo duration and executable size recover the completed
sample. The candidate test sample's starting load was unavailable.
The remaining A/B pairs resolve each reported path relative to the
checkout that ran Cargo.

## Results

The candidate's merged test file has Git blob ID
`7088ed6334d46a673625a68feeea706ddf50ed9d`. The experiment collected three
A/A pairs and four A/B pairs per workload, with full instruction-counter
coverage in all 28 observations. Known one-minute host load ranged from
55.29 to 134.16. See the [sample data](storage-integration-test-binaries.csv)
for the order, counts, elapsed times, and artifact sizes.

| Workload | A/A maximum instruction difference | Median paired A/B instruction saving | A/B pairs improved |
| --- | ---: | ---: | ---: |
| Cold library build | 0.00849% | Approximately 0% | 2/4 |
| Cold test compile | 0.01002% | 6.623% | 4/4 |

| Workload | A median user instructions | B median user instructions | A median Cargo seconds (range) | B median Cargo seconds (range) |
| --- | ---: | ---: | ---: | ---: |
| Cold library build | 362,337,468,484 | 362,320,011,647 | 74 (56.62–131) | 85 (66–110) |
| Cold test compile | 428,138,437,271 | 400,692,368,524 | 110 (88–161) | 96 (90–102) |

Test compilation instruction savings ranged from 6.609% to 6.632% across
the four pairs. Integration executables occupied 551,517,184 bytes
across five files in A and 120,236,976 bytes in one file in B, a 78.20%
reduction. This excludes the library's unit-test executable and other build
artifacts. Run-to-run elapsed times varied under host load. The results
quantify cold compilation work and executable size for this crate.
End-to-end CI and test execution time were not measured.

The `cargo nextest list --locked --offline -p azami-storage --message-format
json` inventories matched on the sorted multiset of test names and ignored
flags. Both listed 24 cases: 8 unit tests (one ignored) and 16 integration
tests. All 16 integration cases in B belong to the single `storage`
binary. Binary IDs change because the cases share a target. Test names,
test bodies and fixture content are preserved, with local helper names
disambiguated in the merged source.

## Decision

Adopt the storage consolidation. The paired test compilation saving
exceeds the frozen A/A width and the 0.5% minimum, all four pairs improve,
the ordinary build stays within tolerance, and the test inventory
matches. See the [decision record](../decisions/merge-storage-integration-test-binaries.md).
