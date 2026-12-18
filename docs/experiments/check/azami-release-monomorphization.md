+++
date = "2026-12-19"
topic = "check"
trial_kind = "diagnosis"
title = "Survey monomorphization in the Azami release binary"
status = "On hold"
reason = "The release baseline finds repeated JSON writer symbols and plausible RPC duplication, but does not isolate substantial code that a type-independent split would remove."
revisit_when = "Profile generic copies and IR in azami-client on the same Linux release entry point, then compare one established candidate with matched A/A and A/B samples."
+++

# Survey monomorphization in the Azami release binary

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
visible. Wall time describes this build under observed load. The sample
does not establish controlled repeatability or a build-time improvement.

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
