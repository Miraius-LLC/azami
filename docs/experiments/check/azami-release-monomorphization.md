+++
[[trials]]
date = "2026-12-19"
topic = "check"
trial_kind = "diagnosis"
title = "Survey monomorphization in the Azami release binary"
status = "On hold"
reason = "The release baseline finds repeated JSON writer symbols and plausible RPC duplication, but does not isolate substantial code that a type-independent split would remove."
revisit_when = "Profile generic copies and IR in azami-client on the same Linux release entry point, then compare one established candidate with matched A/A and A/B samples."
anchor = "baseline"

[[trials]]
date = "2026-12-19"
topic = "check"
trial_kind = "size"
title = "Share type-independent Formation RPC work"
status = "Adopted"
reason = "The queued Linux confirmation exceeded the registered .text threshold with a 0.159% reduction in both pairs. The ELF shrank and the client tests passed."
revisit_when = "Repeat matched measurements before generalizing to another target, compiler profile, or cold build."
anchor = "follow-up-rpc"

[[trials]]
date = "2026-12-19"
topic = "check"
trial_kind = "diagnosis"
title = "Survey retained function copies in release and dist builds"
status = "On hold"
reason = "The Linux profile pair prioritizes Delivery RPC retries for a source trial. The survey verifies symbol counts and sizes only."
revisit_when = "Compare a single Delivery RPC split against matched release and dist baselines with the existing client tests."
anchor = "mono-watch-profiles"
+++

# Survey monomorphization in the Azami release binary

<a id="baseline"></a>

## Preregistration

Use the baseline revision `424b7b5b7e654cd63761bf44b9207d0f4d2c0f32`.
Run one clean-target build on a native x86-64 GNU/Linux development host with
Rust 1.100.1, a populated dependency download cache if available, and up to
eight compiler jobs. Use `cargo build --locked --release --timings -p azami
--bin azami -j 8`. Record elapsed build time, Cargo unit and codegen times,
the executable size in bytes, and ELF section sizes. Cargo unit timings are
for prioritization. Inspect generic functions in the relevant crates and
enumerate call sites to distinguish production uses from test-only uses.

This is a descriptive baseline with one planned sample and no timing
comparison. If several production instantiations demonstrably share
substantial type-independent work, preregister a matched A/A and A/B trial
before changing one candidate. Preserve its behavior and run relevant
tests. Keep the baseline-only decision on hold if the signal is insufficient
for a targeted change. Stop the baseline on build failure or interference
that makes the timing unusable, and record the attempt.

## Conditions

The baseline used a disposable checkout and a fresh target directory on a
native Linux x86-64 development host (Ryzen 9 9955HX, 16 cores and 32 logical
CPUs). Cargo and rustc were 1.100.1, with LLVM 23.1.5. The build ran with
eight Cargo jobs at lower scheduling priority, using cached registry
dependencies and no compiler wrapper. The host was shared. Pre-build
one-minute load average was 10.56, with an unrelated CPU-active process
visible. A later coordination check identified an overlapping reserved
measurement on the same host. Wall time describes this build under observed
load. The sample does not establish controlled repeatability or a build-time
improvement.

The first two invocations stopped before Cargo ran. The host inventory
filter did not match localized output, then the mise shim refused the fresh
checkout configuration. The measured invocation used the installed Rust
toolchain directly and an English locale for the inventory. It used Cargo's
`release` profile. The packaging `dist` profile uses thin LTO and one codegen
unit, so its size and timings require a separate baseline.

## Results

One baseline sample completed, with exit 0 and 559 Cargo units. There were
no A/A or A/B samples, so there is no spread or before-and-after estimate.
`azami --version` reported `0.0.3-dev`, the exact revision above, and a clean
source tree. The build took **303.62 s**. The ELF executable was
**54,059,112 bytes**, including **30,504,102 bytes** of `.text` and
**2,561,020 bytes** of `.rodata`. The executable SHA-256 was
`41dcd52c87f9106a4bb24f58efaff8f11dcb31368c1e3934f216502e011ae61e`.

| Unit | Elapsed | Codegen |
| --- | ---: | ---: |
| `libsqlite3-sys` build script (run) | 119.5 s | Not reported |
| `azami-protocol` | 78.8 s | 65.8 s |
| `azami` binary | 68.9 s | Not reported |
| `azami-server` | 49.6 s | 37.8 s |
| `azami-client` | 40.7 s | 35.1 s |
| `azami-cli` | 29.3 s | 18.2 s |
| `azami-worker` | 21.1 s | 15.9 s |
| `azami-storage` | 14.8 s | 7.3 s |

Cargo units overlap. Their codegen times include ordinary optimization and
code emission. The longest unit ran the bundled SQLite build script. The
protocol unit contains generated wire bindings. Neither observation isolates
generic duplication.
[Cargo timing report](https://doc.rust-lang.org/cargo/reference/timings.html)

| Code candidate | Evidence and plausible shared work |
| --- | --- |
| `packages/client/src/lib.rs:2540`, `:2564`, `:2805` | Ten source calls to `formation_unary` use different RPC closures and result shapes. Preparation, timeout classification and retry bookkeeping include work independent of the response type. Inspect this family first. `nm` found references in generated drop glue and no separately named bodies in the sampled ELF. The scan cannot attribute inlined code or compile cost to this family. |
| `apps/worker/src/connection.rs:380`, `:1206` | The connection loop and delivery supervisor carry multiple generic futures and callbacks. Foreground and managed paths reach them. A separate test caller does not imply another production copy. There was no separately named body in the ELF scan. Prioritize measuring these state machines before changing polling or drain boundaries. |
| `apps/cli/src/output.rs:15` | The scan found 22 distinct text symbols named for `write_json`, totaling 23,067 bytes (0.076% of `.text`). The body serializes a typed report to a writer and adds a newline. Sharing the newline alone would remove little work. Erasing only the writer type could still leave distinct serializers for distinct report types. |
| `packages/config/src/lib.rs:551` | The scan found six distinct `decode` text symbols totaling 1,965 bytes. Location formatting already calls the concrete `invalid` helper. The remaining TOML deserialization depends on the schema. |

The symbol scan used `nm -S --defined-only --demangle=rust` and summed byte
sizes of distinct addresses for matching text names. Absence of a named
body does not establish absence of a monomorphization. This scan does not
count LLVM IR, indirect code or code inlined into other functions, and the
named byte totals are not estimates of removable bytes.

The [sample](azami-release-monomorphization-sample.txt) records the extracted
timing-table rows and symbol counts. Its SHA-256 is
`d5de608e53d99cfec96001c0db98e45d01de85c2c6bd3d99cdae5004ed9c86ea`.
The full Cargo report and logs are in restricted maintainer evidence under
artifact ID `2026-12-19-azami-release-monomorphization`.

| Original | SHA-256 |
| --- | --- |
| `cargo-timing.html` | `5de4a738c84dba4e51039961135d720afc34ad3de7d4c03fb89de8631bc56699` |
| `cargo.log` | `f27161d05f0ed8f766591e878ae6082bc8619c0bcf29e2f0449281bc5f4b92e2` |
| `time.txt` | `856d9ffe9bd813828c36fd4cced347d9b64e1539916839116bbf13ac9c3d7cd9` |

The disposable checkout and build outputs were removed after checking for
remaining processes and verifying the retained evidence checksums.

## Decision

On hold. No production code changed. The JSON and configuration measurements
show limited named code with little established type-independent work to move.
The client RPC family is a stronger hypothesis, but this baseline cannot
isolate the repeatable work or size impact of a split. Candidate build time,
candidate size and comparative tests were not measured. The observed wall
time depends on the host and load. The executable size describes this
target, compiler, profile and commit. Generalization to other machines,
platforms or profiles is undetermined.

## Revisit conditions

If approved in a separate tooling decision, run `cargo-llvm-lines` on
`azami-client` first under the same release target and toolchain. It ranks
functions by total generated LLVM IR lines and shows copies per function for
the selected crate. Its output can distinguish many cheap copies from fewer
large ones. Default root-crate results exclude dependencies, and IR line
counts do not measure elapsed time or executable bytes. This survey did not
install or run it.
[cargo-llvm-lines](https://github.com/dtolnay/cargo-llvm-lines)

Reopen when that diagnostic identifies repeated, type-independent work in a
production RPC path. Test a single concrete split of the client error and
replay classification first, while retaining typed request and response
handling. Use the same release command, fixed cache state, paired A/A and
A/B wall times, and ELF bytes. Require a repeatable improvement outside
A/A variation and preserve deadline, authentication, retry, and
outcome-unknown tests before adopting a change.

<a id="follow-up-rpc"></a>

## Follow-up preregistration

Test one split of `Client::formation_attempt`. Move concrete transport
preparation and failure classification out of the typed RPC future. Keep
the request, response, timeout, retry policy and outcome classification
behavior. Compare the baseline source at `424b7b5b7e654cd63761bf44b9207d0f4d2c0f32`
with candidate `64d50cb229ac3074a49c0bac35934448f1ef9ebd` on the same
Linux host and Rust toolchain.

Warm the dependency target once with the baseline release build. For every
sample, select its revision in the same checkout, touch only the client
source entry point, and build the same executable with the same eight jobs,
release profile, disabled compiler wrappers and reused target directory.
Exclude the warm-up. Collect A1, A2, B1, B2 and A3 in sequence. A1/A2 estimates
same-source spread. Compare A2/B1 and B2/A3 as opposite-order pairs. Record
wall time, user-mode retired instructions, unit timings, ELF size and .text,
and verify `azami --version`. Use `perf stat -e instructions:u`, which the
Linux host allows, for each timed build. Record before/after load averages.
The host was busy during warm-up, so instruction counts and ELF sizes carry
more weight than wall time when other work changes the load.
Run the existing azami-client library tests on both revisions after timing.
Keep each result, including setup failures, and stop on a correctness
regression. A failed sample is not a timing result.

Accept a smaller .text or a repeatable improvement in retired instructions
or wall time larger than the measured A/A spread, with passing tests.
Treat a wall-time difference
inside the A/A spread as inconclusive and retain the measured size tradeoff.
If the baseline repetitions do not rebuild the same relevant units, report
the unit differences and withhold a causal wall-time claim.

The first warm-up was interrupted after an existing shared-host measurement
reservation came to light. No A/A or A/B sample had started. Resume only
after the reserved window ends and a fresh load check shows the host is
available. Rerun the warm-up to completion before timing any sample.

## Follow-up conditions

The comparison order and initial decision rule were drafted in the working
tree on 2026-12-19 before the first timed attempt. There is no independently
timestamped copy of that draft. The candidate commit `64d50cb2` contains
only code. The first Git record containing the rule, results and decision
is `d32c6c56` at 01:44:14 JST, after the measurements. The retained Cargo
and perf logs establish the execution order but do not establish when the
decision rule was written. Treat these results as exploratory.

The host was 99.6% idle in a two-second observation immediately before
restarting. A later coordination notice confirmed another reserved
measurement began during this run. The coordinator stopped the first A1
attempt before it produced a time or counter result. The disconnect was
the visible symptom. Its logs were retained, then the comparison restarted
from A1 outside the exclusive build queue and overlapped the reserved
measurement. The interrupted warm-up log was also retained. The replacement
warm-up completed in 44.24 s and is outside the sample set. The measured
build command, excluding timing wrappers, was:

```sh
cargo build --locked --release --timings -p azami --bin azami -j 8
```

Each timed build ran at lower priority with the dependency outputs shared
among samples and the compiler wrappers disabled.

## Follow-up results

All five samples exited 0. Each rebuilt the same four units
(`azami-client`, `azami-cli`, `azami-worker`, and the `azami` executable).
The executable reported the expected clean source revision. Each baseline
binary matched the cold baseline SHA-256, and both candidate binaries
matched each other. The instruction counter reported 100% running time for
all five samples.

| Sample | Wall (s) | User-mode retired instructions | ELF bytes | .text bytes |
| --- | ---: | ---: | ---: | ---: |
| A1 | 55.47 | 812,543,722,580 | 54,059,112 | 30,504,102 |
| A2 | 38.52 | 812,599,037,023 | 54,059,112 | 30,504,102 |
| B1 | 43.06 | 806,539,188,459 | 54,020,760 | 30,455,654 |
| B2 | 39.52 | 806,658,084,274 | 54,020,760 | 30,455,654 |
| A3 | 40.31 | 812,890,676,593 | 54,059,112 | 30,504,102 |

The candidate reduced the whole ELF by **38,352 bytes (0.071%)** and
`.text` by **48,448 bytes (0.159%)**. User-mode retired instructions fell
**0.746%** for A2/B1 and **0.767%** for B2/A3. The registered A1/A2
instruction spread was **0.0068%**. The full baseline range including A3 was
**0.043%**, calculated as (maximum minus minimum) divided by the minimum.
Wall-time differences were **+4.54 s** and **−0.79 s**,
both within the **16.95 s** A1/A2 spread and in opposite directions.
This run does not establish a wall-time improvement. Instruction counts
measure the matched warm build and its child processes. They do not
attribute all savings to one function. The scope is the warm x86-64 GNU/Linux
`cargo build --release` build. This follow-up did not measure the `dist`
profile, other operating systems, or a cold baseline/candidate comparison.

Both revisions ran the same 66 azami-client library tests. Each had
**65 passed, 0 failed, 1 ignored** and exit 0. The ignored test is an opt-in
loopback latency experiment. The passing tests cover authentication,
deadline propagation, replay, conflict handling and outcome-unknown
classification.

```sh
cargo test --locked --release -p azami-client --lib -j 8 -- --test-threads=4
```

The [paired sample log](azami-formation-rpc-monomorphization-samples.txt)
includes load, instructions, Cargo unit timings and executable hashes. Its
SHA-256 is `396ffbe9d1033a13324a24107df8f1dde6bb11a8b5159d85e28312ed5223b3a5`.
The private maintainer evidence artifact
`2026-12-19-azami-formation-rpc-monomorphization` retains the Cargo reports,
perf counters, build and test logs, and both interrupted attempts. The
SHA-256 of its `SHA256SUMS` manifest is
`e3eb2e2799ee0f48ef183362d8c130f896aceaf710f9e9f4011080b1c88a3e77`.
The disposable checkout and target were removed after checking that no
experiment processes remained and verifying the retained checksums.

## Follow-up decision

After the exploratory comparison, the candidate
`64d50cb229ac3074a49c0bac35934448f1ef9ebd` was held for a queued rerun.
Transport preparation
and failure classification now use concrete functions in
`packages/client/src/lib.rs:2611` and `:2810`. The generic wrapper prepares
the call, awaits the typed response within the same deadline and delegates a
failure. The classifier accepts a borrowed callback without a new callback
allocation. The first decision was to adopt based on the smaller executable,
fewer retired instructions and passing client tests. The later overlap
notice supersedes that decision. The sizes and test outcomes remain
observations from this run. Its timing and counter readings are retained for
traceability pending a comparable run through the exclusive queue.

- Leave `write_json` alone for this trial. The symbol total includes the
  distinct typed serializers, and newline handling is small.
- Leave config `decode` alone. It already delegates location formatting
  to a concrete function, and deserialization depends on the schema.
- Leave Worker connection futures alone for this trial. The initial scan
  cannot separate production inlining from type-specific polling and drain
  behavior.

## Follow-up revisit conditions

After the other measurement ends, check the host immediately before running
and use `run-heavy-check` for the paired Linux release build. Repeat the
existing client tests in the same queued workload. Collect a separate
matched baseline before making size or performance claims about another
architecture or packaged profile.

## Queued rerun preregistration

The confirmation order and adoption threshold were committed before
confirmation in `a3f58431` on 2026-12-19 at 01:53:40 JST.

The production `azami` binary has two explicit `Runtime::block_on` call
sites, both in `apps/azami/src/main.rs`. The call at line 113 handles all
normal subcommands through one `run_invocation` future and returns `u8`.
The Unix Receipt hook at line 151 runs a separate `()` future on a
current-thread runtime and then uses background shutdown. The xtask and
test call sites are different executables. Unifying the two production
entry points would need to preserve their different result and shutdown
behavior. The RPC candidate is more promising for this rerun: ten production
calls to `formation_unary` exercise the type-independent preparation and
error handling, with no new per-call allocation.

Use the existing baseline `424b7b5b` and only the RPC candidate `64d50cb2`.
After the shared host is cleared, check for competing heavy work immediately
before entering the account-wide `run-heavy-check` queue. Run warm-up, timed
A1/A2/B1/B2/A3, and the client tests within the protected measurement window.
Record queue admission and wait separately from build execution. Preserve
the same toolchain, release entry point, warmed dependency target, and
rebuilt-unit inventory described above. If another heavy measurement
overlaps, retain and mark the affected samples and repeat them in a clear
window.

Use ELF `.text` size as the primary metric. Require at least **0.10% less
`.text` in both A/B pairs**, a whole executable no larger than baseline,
and passing tests with the same test inventory. Also require that build wall
time does not regress in both pairs by more than the A/A spread. Report
wall time and user-mode instructions separately. Neither replaces the
size threshold. If comparable samples fall short of the threshold or
regress, set the trial aside and withdraw the candidate. If measurement
conditions or test results cannot be compared, keep the trial on hold.
The earlier overlapping measurements are retained as observations and do
not contribute to this decision.

## Queued confirmation conditions

On 2026-12-19, after the other measurement was reported complete and the
queue was idle, the authorized Linux host ran the preregistered revisions
under `run-heavy-check`. The first launch stopped during checkout setup.
The next launch warmed the dependencies, then stopped before compiling A1
because the shell resolved its queue JSON parser through a shim that
refused the disposable checkout. Both attempts are excluded. The
confirmation used the warmed target and the system JSON parser. The
completed comparison ran A1, A2, B1, B2 and A3 in the same queue admission.
The queue recorded a 2 ms admission wait and successful completion. Its
event log showed one acquisition within the measurement window, and the
queue snapshots before and after each sample showed only this holder.

## Queued confirmation results

| Sample | Wall (s) | User-mode retired instructions | ELF bytes | .text bytes |
| --- | ---: | ---: | ---: | ---: |
| A1 | 47.38 | 812,709,537,120 | 54,059,112 | 30,504,102 |
| A2 | 44.63 | 812,578,417,485 | 54,059,112 | 30,504,102 |
| B1 | 46.57 | 806,790,385,236 | 54,020,760 | 30,455,654 |
| B2 | 42.42 | 806,745,382,203 | 54,020,760 | 30,455,654 |
| A3 | 43.16 | 812,814,989,571 | 54,059,112 | 30,504,102 |

Both A/B pairs reduced `.text` by **48,448 bytes (0.159%)** and the whole ELF
by **38,352 bytes (0.071%)**. Each rebuilt the same four Cargo units.
Instructions fell **0.712%** and **0.747%**, with an A1/A2 spread of
**0.016%** and a full baseline spread of **0.029%**. Wall differences were
**+1.94 s** (A2/B1) and **−0.74 s** (B2/A3), inside the **2.75 s** A1/A2
spread. A3 brings the full baseline wall spread to **4.22 s**. The
confirmation does not establish a wall-time speedup.

Both revisions ran the same 66 client-library tests. Each had **65 passed,
0 failed, 1 ignored** and exit 0. The ignored test is the optional loopback
latency experiment. The test inventory matched.

The [confirmation samples](azami-formation-rpc-confirmation-samples.txt)
include counter percentages, load and executable hashes. The sample
SHA-256 is `149e06f79a9467340ee5ac6889e33c9e43aa1745e85222ea78d89f277a07109a`.
Restricted maintainer evidence artifact
`2026-12-19-azami-formation-rpc-confirmation` retains the original queue
events, build timings, counters, test logs and failed setup logs. Its
`SHA256SUMS` manifest has SHA-256
`100900236efe748bc952d3c48a4378307f7f4993947a9aaf0dc29169402a18a5`.
The disposable checkout and build outputs were removed after verification.

## Queued confirmation decision

Adopt the RPC split. The 0.159% `.text` reduction clears the registered
0.10% threshold in both pairs. The whole ELF is smaller, client test
coverage matches, and wall time is inside the observed variation.
This decision covers the warm GNU/Linux x86-64 `cargo build --release`
entry point. The `dist` profile, cold A/B build and other operating systems
were not measured.

<a id="mono-watch-profiles"></a>

## Mono-watch profile survey preregistration

On December 19, 2026, compare retained function symbols in the same
`azami` executable at `247ff4ee1a5c91a051a06811375644a137d8facd`.
Both inputs use the locked workspace and Rust 1.100.1 on the same native
x86-64 Linux host. Vary only the Cargo profile. Build once each in
release, then dist order with separate clean targets, cached Cargo source
downloads, eight jobs, and no compiler wrapper or extra compiler flags.
Use `cargo build --locked --profile PROFILE --timings -p azami --bin azami -j 8`.
The dist profile uses thin LTO and one codegen unit. Preserve symbols for
analysis and check the reported binary revision. Log machine and queue
conditions, build exit status and binary digests. Stop after a failed
build or missing symbols and retain the attempt.

Install mono-watch v0.1.1 from its tagged Git source into a temporary root.
Analyze the unstripped ELF with schema 1 JSON and the same workspace crate
list. Repeat the read on each unchanged binary and require identical JSON
for this A/A check. Keep the release and dist cache conditions distinct,
then compare their records by normalized function name. This is one
descriptive binary pair, with no code candidate or build-time decision.
For each group report retained copies and bytes, and relate those bytes to
the whole text section. Inlined bodies may be absent. Shortlist groups with
at least two copies and 16 KiB of named code only if source inspection
suggests concrete work can be shared. Report the earlier JSON, config,
client and Worker leads even below the threshold. Adopt a later change
only under a separate preregistered source comparison with correctness
checks. No production behavior changes in this survey.

## Mono-watch profile survey conditions

The clean input was `247ff4ee` for both profiles. The GNU/Linux x86-64
build ran in a KVM guest on an AMD Ryzen 9 9955HX with 32 visible CPUs,
affinity 0–31 and eight compiler jobs. It used Rust and Cargo 1.100.1,
LLVM 23.1.5, incremental compilation disabled, separate empty targets
and the cached Cargo download store. The build family waited 0 s for
the shared queue. Another workload held a concurrent slot. Load averages
over one minute were 2.87 before release, 11.87 between profiles and 6.10
after dist. The compiler reported 2 min 59 s for release and 4 min 18 s
for dist. Treat those durations as observations under shared load.
Build-to-build variation and retired instructions were unmeasured.

The [mono-watch v0.1.1 reference](https://github.com/fujimogn/mono-watch/blob/v0.1.1/docs/reference.md)
describes the schema 1 scan. Install the tagged CLI into a temporary
root, and run the scan from the measured Azami checkout. Cargo metadata
provides the workspace package names. Replace hyphens with underscores
to match Rust's symbol names. Repeat the scan with a distinct output
file for the identical-input check.

```sh
scratch='<scratch-directory>'
binary='<unstripped-azami-elf>'
profile='<release-or-dist>'
output='<scan-json-path>'
cargo install --git https://github.com/fujimogn/mono-watch \
    --tag v0.1.1 --locked --root "$scratch/cli"
own_crates=$(cargo metadata --locked --no-deps --format-version 1 |
    bun -e '
        const metadata = JSON.parse(await Bun.stdin.text());
        const names = metadata.packages.map(({name}) => name.replaceAll("-", "_"));
        console.log(names.sort().join(","));
    ')
"$scratch/cli/bin/mono-watch" --binary "$binary" --name azami \
    --triple x86_64-unknown-linux-gnu --rustc "$(rustc --version)" \
    --build-conditions "profile=$profile; jobs=8; rustflags=default" \
    --head "$(git rev-parse HEAD)" --cache-dir "$scratch/cache" \
    --own-crates "$own_crates" --top 80 --json-out "$output"
```

## Mono-watch profile survey results

Both builds exited 0 and reported the exact clean input revision.
Each A/A comparison reread the same ELF and produced byte-for-byte
equal text and JSON. The profile comparison consists of one release/dist
build pair. ELF sizes and digests refer to the unstripped Cargo outputs
before packaging.

| Metric | Release | Dist |
| --- | ---: | ---: |
| ELF SHA-256 | `f197d0ec785ad213e3892c72b9094f52b369b441a7a104f02fbd90650b3eeb30` | `5f55ab8b381decfece999250cca8cafe6be470d5a582c2e18fdfee638500a446` |
| ELF reads for A/A | 2, identical text and JSON | 2, identical text and JSON |
| ELF file (bytes) | 54,181,232 | 37,052,088 |
| ELF `.text` (bytes) | 30,402,614 | 24,052,806 |
| Bytes attributed to function symbols | 30,030,242 | 23,842,856 |
| Counted function symbols | 50,374 | 27,641 |
| Function groups with at least two symbols | 2,629 | 1,631 |
| Workspace groups with at least two symbols | 304 | 155 |

Dist was smaller by 17,129,144 file bytes (31.61%) and 6,349,808
`.text` bytes (20.89%). The tool attributed 6,673,129 bytes to workspace
symbol names in release and 7,310,750 in dist. Profile-dependent inlining
and symbol ownership can move bytes between attributed groups.

| Function group | Release copies / bytes | Dist copies / bytes |
| --- | ---: | ---: |
| `azami::worker_service::apply_action::{closure}` | 4 / 126,047 | 1 / 33,965 |
| `azami::setup::run::{closure}` | 3 / 111,186 | 1 / 56,103 |
| `azami_storage::Storage::begin_ledger_write_with::{closure}` | 2 / 47,328 | No named group |
| `azami_worker::connection::serve_connection::{closure}` | 2 / 38,639 | 2 / 36,680 |
| `azami_client::ConnectedWorker::delivery_reply::{closure}::{closure}::{closure}` | 8 / 24,064 | 4 / 67,052 |
| `azami_client::retry_unavailable_with_backoff::{closure}` | No named group | 3 / 58,976 |
| `azami_cli::output::write_json` | 22 / 14,174 | 7 / 8,200 |
| `azami_config::decode` | 6 / 1,965 | 5 / 56,065 |
| `azami_client::Client::prepare_formation_attempt::{closure}` | 1 / 2,451 | 1 / 2,404 |
| `azami_client::classify_formation_attempt_failure` | 1 / 797 | 1 / 797 |
| `formation_attempt`, `formation_unary` and `supervise_delivery` | No separate named groups | No separate named groups |

The [profile sample table](azami-mono-watch-profile-groups.tsv) keeps the
ranked workspace and dependency groups and the earlier leads. To compare
the two records, join schema 1 JSON arrays on the exact group key and
inspect both the copy count and the summed bytes. The CLI found the
release record as its own baseline with a zero delta. It reported no
matching baseline for dist when the cache held just release. This keeps
automatic same-condition comparisons isolated. In the joined table,
an absent group means that the symbol walk did not count that key.

ELF sizes use the declared symbol size capped at the next symbol. The
tool counts one symbol per address and cannot separately count an
inlined body. The table's copy counts can differ from the number of
type-specific instances because the tool groups retained symbols by
normalized name, even across distinct closure sites.

Save this probe as `closure-probe.rs` in the scratch directory. It has
two closure sites inside a non-generic function.

```rust
use std::hint::black_box;

#[inline(never)]
fn call(function: &dyn Fn(u64) -> u64, value: u64) -> u64 {
    black_box(function)(value)
}

#[inline(never)]
fn demo(input: u64) -> u64 {
    let first = |value: u64| black_box(value).wrapping_add(17);
    let second = |value: u64| black_box(value).wrapping_mul(19);
    call(&first, input) ^ call(&second, input)
}

fn main() {
    println!("{}", demo(black_box(3)));
}
```

```sh
rustc --edition=2024 -O -C symbol-mangling-version=v0 \
    --crate-name mono_probe "$scratch/closure-probe.rs" -o "$scratch/closure-probe"
"$scratch/closure-probe"
"$scratch/cli/bin/mono-watch" --binary "$scratch/closure-probe" \
    --name mono-probe --triple x86_64-unknown-linux-gnu --rustc "$(rustc --version)" \
    --build-conditions "rustc -O; v0 symbols" --head probe \
    --cache-dir "$scratch/cache" --no-record --own-crates mono_probe \
    --top 120 --json-out "$scratch/closure-probe.json"
```

The probe grouped the two symbols under `mono_probe::demo::{closure}`
and attributed 44 bytes in total.

The sample TSV SHA-256 is
`7bc732dec14abc761c89c3d7d3953fb5c0d3c40235f3f95b9c2a376c0620f0d2`.
Restricted maintainer evidence artifact
`2026-12-19-azami-mono-watch-profiles` retains both outputs, the full
schema 1 records, commands, closure probe, compiler reports and queue
log. The SHA-256 of its `SHA256SUMS` manifest is
`14009ff58047d352c3f8ab0374ccaf119c8eee84e7a49a6006516a9c1c229c00`.
The temporary CLI, build targets, probe executable and tool caches were
removed after the run. Original logs remain available in the evidence
artifact. Access to restricted originals is through the project
maintainers.

## Mono-watch profile survey decision

On hold for a source change. Investigate
[`ConnectedWorker::delivery_reply`](../../../packages/client/src/lib.rs#L1275)
first. Its normalized group exceeds the size threshold in both profiles.
The wrapper passes a typed RPC to
[`with_one_retry`](../../../packages/client/src/lib.rs#L2843).
Each attempt uses the same deadline for the local timeout and the
remaining RPC timeout. A local expiry becomes `DeadlineExceeded`, while
[`delivery_rpc_error`](../../../packages/client/src/lib.rs#L2867) classifies
RPC failures. `with_one_retry` retries `Unavailable` once if the budget
still allows the retry delay. Inspect how much of that deadline and
error handling can be shared across typed futures while preserving
the response types and retry behavior.

Separately, the dist scan counted three symbols totaling 58,976 bytes
under
[`retry_unavailable_with_backoff`](../../../packages/client/src/lib.rs#L2809).
That helper serves a different retry path.

The next release-build lead is
[`begin_ledger_write_with`](../../../packages/storage/src/ledger.rs#L161).
Two callers supply different error callbacks to common writer-acquisition
work. Its missing dist symbol leaves the packaged impact undetermined.
`serve_connection` ranks highly in both profiles, but the state machine
owns shutdown and delivery ordering. Trace the counted copies before
considering a change. The dist growth in config `decode` is consistent
with different inlining of schema-specific TOML decoding. Investigate
attribution before changing it. `write_json` is below the threshold in
both profiles and the serializer still depends on the output type and
record type. The concrete Formation preparation and classification
helpers each have one named symbol in each profile.

## Mono-watch profile survey revisit conditions

At a pinned revision and the same x86-64 GNU/Linux compiler and Cargo
inputs, inspect a single proposed `delivery_reply` split. Set a size
threshold before building paired baseline and candidate inputs. Evaluate
each release and dist pair within its own profile and compare the named
group, the full `.text` section and the existing client tests for
deadline, retries and uncertain outcomes. Repeat the baseline build for
any timing claim. Generalization to other compilers, targets and profiles
is undetermined.
