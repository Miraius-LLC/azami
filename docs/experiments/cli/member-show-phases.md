+++
date = "2026-12-27"
topic = "cli"
trial_kind = "latency"
title = "Attribute the time in one member show invocation"
status = "Adopted"
reason = "Normal invocations skip localized help construction and retain the same help and failure output."
revisit_when = "Repeat for the same command and pinned fixture after changing runtime startup or seat preparation."
+++

# Member show latency by phase

## Preregistration

Compare the successful `azami --json member show` path on
`0432846fe` with a short, isolated SQLite ledger, an enrolled Worker,
and an isolated Claude PTY and Herdr endpoint. Run 40 measured calls with
two warm-ups excluded. Report the median and nearest-rank p95 in
milliseconds. Use a local HTTPS Server with a private fixture CA to
measure transport separately from the previously profiled cleartext
loopback. Preserve full phase timings and account for overlapping spans.
Keep diagnostic builds separate from installed executables.

## Conditions

The phase run used an Apple M5 Pro on macOS 27.3 with Rust 1.100.1 and
debug builds. It ran one active CLI at a time. The isolated fixture used
a small SQLite Ledger, a disposable Server, an enrolled Worker, a real
PTY with a Claude stand-in, and a fake Herdr endpoint. The HTTP fixture
included the compatibility harness's loopback proxy. The HTTPS fixture
connected directly to the Server and trusted only its private fixture
CA. Host load was shared. Compare the two transports as separate
profiles rather than an A/B for a production TLS deployment.

The timing probe adds numeric phase markers to separate executables
without changing the shipped product. For the transport breakdown, it
times the whole connection and the inner TCP/DNS connector. The
difference includes TLS and connector overhead. SQLx supplies SELECT
elapsed time and counts inside the Server handler spans. The full
instrumentation and raw output are available from the maintainers.

## Baseline results

There were 40 measured successful calls per transport, with one
Prepare and one Execute each. Values are median / nearest-rank p95,
in ms. Indented rows are part of an enclosing phase. Medians of
different samples do not add up to the whole-command median.

| Interval | HTTP | HTTPS |
| --- | ---: | ---: |
| Whole invocation | 20.055 / 21.266 | 29.834 / 37.372 |
| Launch to main | 5.560 / 5.956 | 5.728 / 6.024 |
| Main through argument parsing | 4.723 / 4.813 | 4.684 / 4.774 |
| Runtime setup and dispatch before member show | 0.715 / 0.766 | 0.720 / 0.805 |
| Operational configuration load and resolution | 0.155 / 0.195 | 0.150 / 0.194 |
| Credential and client preparation | 0.110 / 0.136 | 0.111 / 0.144 |
| Initial owned-caller probe | 0.230 / 0.348 | 0.228 / 0.307 |
| Local Worker socket, two lookups | 2.865 / 3.298 | 2.966 / 3.442 |
| Prepare client call including connection | 1.952 / 2.173 | 11.397 / 12.046 |
| ↳ Connection, one per invocation | 0.149 / 0.195 | 9.037 / 9.392 |
| ↳ TCP/DNS inside the connector | 0.135 / 0.172 | 0.158 / 0.209 |
| ↳ TLS plus remainder of connector | — | 8.896 / 9.210 |
| ↳ Prepare Server handler | 0.645 / 0.807 | 0.675 / 0.845 |
| ↳ Prepare SELECT time, three statements | 0.147 / 0.169 | 0.155 / 0.187 |
| Execute client call | 1.867 / 2.255 | 2.054 / 4.766 |
| ↳ Execute Server handler | 1.006 / 1.329 | 1.022 / 3.707 |
| ↳ Execute SELECT time, five statements | 0.223 / 0.279 | 0.236 / 0.320 |
| Response rendering through process exit | 1.225 / 1.323 | 1.287 / 1.395 |

Prepare reads the Worker registration to identify the Node, checks the
registration in its Ledger view, and selects the caller's seated
Teams. Execute rechecks the complete set of placements, verifies the
selected status read, loads the visible history suffix, and fetches
display names. The measured SELECT events count SQL calls, including a
nested MAX as part of its statement. Execute reused Prepare's
connection in all 80 calls. No retry was observed in either run.

In a separate paired HTTP run with transaction boundaries instrumented,
Prepare opened and finished one read transaction per invocation, and
Execute opened and finished two. Begin includes pool acquisition.
Measured begin and finish times are shown as median / p95 in ms.

| RPC | Begin calls | Begin time | Finish calls | Finish time |
| --- | ---: | ---: | ---: | ---: |
| Prepare | 1 | 0.084 / 0.144 | 1 | 0.054 / 0.083 |
| Execute | 2 | 0.203 / 0.260 | 2 | 0.115 / 0.168 |

## Argument parsing comparison

The normal parser was building localized help across the command tree
before parsing a successful invocation. The count regression failed
with one localized construction at `22d558284` and passed with zero
at `7f1d5ab61`. The product uses the same clap definitions and builds
the localized tree if the initial parse needs help or a diagnostic.
The help and error path can perform a preliminary parse. Byte comparisons
covered root help, Member show help, setup help, and two malformed JSON
commands in English and Japanese.

The paired fixture changed only the CLI binary within each run. It
ran 40 calls per side after two warm-up pairs, reversed launch order
every pair, and checked the paired JSON results after excluding the time-dependent
observation age and receipt time. One-minute host load
at the two starts was 18.38 and 19.93. The side-by-side debug
binaries had SHA-256 values `fbdd4d6649aa715010db9038bc3a6ed895c8f90ba87948d82a1f84b162564386` and `bb972ed53079e0fbe7e5d409cab6b4cade2802f2082c5186e698da4a4b7f1992`.
The first attempt at a paired harness ran zero cases because its
instrumentation was restored before the test build. It was excluded. A second pilot compared observation age as if it were a
constant and was also excluded. The completed runs required the exact
sample count and compared the stable output fields.

Values are median / nearest-rank p95 in ms. The last column is
the distribution of differences within matched pairs.

| Comparison | Side one | Side two | Paired difference |
| --- | ---: | ---: | ---: |
| Whole command, baseline vs. baseline | 22.725 / 30.793 | 22.450 / 30.076 | -0.032 / 8.836 |
| Whole command, baseline vs. candidate | 22.166 / 34.657 | 16.526 / 28.022 | -5.438 / -2.504 |
| Argument parsing, baseline vs. baseline | 4.580 / 4.944 | 4.700 / 4.872 | 0.035 / 0.534 |
| Argument parsing, baseline vs. candidate | 4.449 / 4.795 | 0.559 / 0.604 | -3.907 / -3.535 |

- [Paired timings](fixtures/member-show-phases/evidence/parse-pairs.tsv)
  SHA-256 `1c500388d15c36ced819854d579b88fab61ef1de200a2b0ceb1d554a6c2c6d84`
- [HTTP phase timings](fixtures/member-show-phases/evidence/http-phases.tsv)
  SHA-256 `6f71dab53f541236aaebdaa7d575d37929ad8fbacbf71267716fc9f3cb6e5323`
- [HTTPS phase timings](fixtures/member-show-phases/evidence/https-phases.tsv)
  SHA-256 `590b3de26e012332ab8bcc6754a171fbe101656249d9619166be08aa98becbd0`

The regular path's startup, one secure connection, and separate
Prepare and Execute checks serve different purposes. The improvement
targets the redundant rendering work in the largest removable local
phase. The fixture does not explain the production p95.

## Read-only collector for a regular seat

[The collector](fixtures/member-show-phases/run-live.py) runs only
`azami --json member show` from the caller's existing shell. Supply a
regular CLI and a separate instrumented build of the same source.
It alternates the two binaries, records elapsed time for both, and
records numeric spans for the diagnostic executable. Its total
sampling budget is 105 seconds. It creates the destination TSV with
mode 0600 and discards CLI output. Smoke runs with four successful
calls each worked against the isolated HTTP and HTTPS fixtures.

The regular binary has no internal timing markers. The separate
binary can expose local startup, settings, credentials, Worker
round trips, connection setup, individual RPC attempts, retries,
and exit. It cannot break down the existing Worker's internal
observation or the regular Server's SQL. No product or configuration
is replaced. No live seat was used during preparation.

## Revisit conditions

If a live tail reproduces, compare the two binaries' whole-call
distributions before attributing timing from the diagnostic build to
the regular one. Within the diagnostic samples, relate each long
call to the recorded Worker, connection, and RPC attempts, including
any retry wait. Leave unobserved Server and Worker work unattributed.
