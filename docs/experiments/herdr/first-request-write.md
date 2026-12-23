+++
date = "2026-12-24"
topic = "herdr"
trial_kind = "latency"
title = "Write the first Herdr API request before yielding"
status = "Adopted"
reason = "The live CLI crossover reduced invocations at or above 100 ms from 107 of 300 to zero across five commands. All invocations exited successfully."
+++

# First API request write

## Whole-command results

The live CLI crossover is the primary adoption evidence. The baseline
was the deployed `8fbcc3d63` binary and the candidate was a release build
of that revision with `631c14bbe` applied. Both used the same running
Azami Server and Herdr 0.9.5 on an Apple Silicon Mac with one-minute load
around 4. Each sample started a new CLI process with the same command and
inputs. The runner alternated pair order and recorded process wall time
through exit. The Message command listed sent, undelivered Messages.

| Command | Before p50 / p95 (ms) | After p50 / p95 (ms) | At or above 100 ms, before / after |
| --- | ---: | ---: | ---: |
| Member show | 35.5 / 154.1 | 27.8 / 36.3 | 25 / 0 |
| Task list | 24.5 / 150.8 | 21.8 / 36.5 | 18 / 0 |
| Task read | 37.1 / 150.5 | 29.9 / 39.6 | 26 / 0 |
| Message list | 20.4 / 242.5 | 18.6 / 32.5 | 19 / 0 |
| Pane list | 16.0 / 128.5 | 15.4 / 17.8 | 19 / 0 |

The coordinator reported exit 0 for all 600 timed invocations, with
60 samples per arm for each command. The runner reported the 31st and
58th sorted samples as p50 and p95. The published table preserves that
convention. These aggregates describe this deployment and workload.
The per-invocation series and an A/A run are unavailable for this
crossover. The timing-only runner and its private inputs are retained
by the maintainers. Its SHA-256 is
`96ecc3b4a268fb63826e3bd76c897e23498dd44398708b27179df7855748d9da`.

## Preregistration

Compare the existing Tokio connect-then-write path with the candidate
in `plugins/herdr/src/connection.rs` on base `afd954a01`. Measure a
read-only `session.snapshot`, `pane.get`, and `pane.process_info`
through one running Herdr 0.9.5 endpoint. Wrapping the actual candidate
helper in the same Rust release harness keeps the runtime, request
content, pane, and response handling shared between arms. Use bounded
requests. Stop on malformed or failed responses and retain earlier rows.
The harness sends no input to any pane.

For each method, record five same-path pairs for A/A and 100 A/B pairs
with alternating order. Measure from immediately before request creation
until the response is parsed, and compare median, nearest-rank p95, and
count above 50 ms. Adopt if the candidate materially reduces the tail
beyond A/A variation, without changing successful replies or delivery
classification. Report per-method samples separately.

The first crossover used a current-thread runtime and plain process-info
reads. A follow-up uses the CLI's one-worker multi-thread runtime and puts
the existing peer process stamp before or after the first process-info
write, matching the two stamped paths. Both arms check the same peer again
after the reply. Also run 20 clearly separate positive-control snapshots
with a deliberate 50 µs pause after connecting. This control checks whether
the running Herdr can exhibit the documented delay. It is outside the
before/after statistics.

If the unperturbed crossover misses the failure mode, run a separate
100-pair snapshot crossover. Apply the same 50 µs pause immediately
after the connect step returns to the async caller. The old path has
yet to write at this point. The candidate has already attempted its
first write. This control measures the effect of a caller stall of fixed
duration.

## Conditions

- Apple Silicon Mac, 18 logical CPUs, macOS 27.3, Rust 1.100.1 release
  profile, Herdr 0.9.5. The running endpoint reported version 0.9.5.
  The installed Herdr binary SHA-256 was
  `b077adc578c6792dee34731cb5159a9cb64aa1afa32f8ffc4de7c79929a3b6b0`.
- Product candidate `631c14bbeada612a280e16ee56ab25c8162d26f7`
  on `afd954a0128e0c5e4e231c0c4ea7a643a1cfc220`.
- The same running session served both arms serially. The harness chose
  the first visible pane from a snapshot and checked the response kind,
  request ID, and pane ID where present. It recorded timings only.
  All fixture requests were read-only.
- One-minute load before and after each cohort was 2.40 and 2.40 for the
  initial run, 1.63 and 1.82 for the stamped run, and 3.39 and 4.17 for
  the matched pause. The host also ran ordinary background activity.

To run the probe, temporarily include `fixtures/first-write/probe.rs`
as a test submodule of `plugins/herdr/src/connection.rs`. Build the plugin
test binary in release mode. Set `AZAMI_HERDR_FIRST_WRITE_SOCKET` to the
validated socket from `herdr status server --json` and run the exact
ignored test `connection::first_write_trial::first_request_write_crossover`.
Set `AZAMI_HERDR_FIRST_WRITE_PAUSED=1` for the matched pause. Use an
endpoint allowed for read-only measurements. Remove the temporary test
inclusion after building.

## Results

Each row below has 100 samples per arm. The A/A p95 is the absolute
paired gap in the five before/before pairs on the matching request.

| Unperturbed single-worker runtime | Before p50 / p95 (ms) | After p50 / p95 (ms) | Over 50 ms before / after | A/A gap p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| Session snapshot | 0.469 / 0.561 | 0.461 / 0.569 | 0 / 0 | 0.076 |
| Pane lookup | 0.100 / 0.109 | 0.099 / 0.111 | 0 / 0 | 0.012 |
| Stamped foreground process info | 0.149 / 0.172 | 0.148 / 0.177 | 0 / 0 | 0.023 |

The initial current-thread run also had zero samples over 50 ms in every
arm. Its p95 range across the three methods was 0.105–0.529 ms before
and 0.102–0.522 ms after. The unperturbed socket-level differences were
within A/A variation. The whole-command crossover above captures the
effect with a fresh process for each invocation.

| Snapshot control | Samples | Median (ms) | p95 (ms) | Over 50 ms |
| --- | ---: | ---: | ---: | ---: |
| Deliberate 50 µs pause, old path | 20 | 107.681 | 111.016 | 20 |
| Matched 50 µs pause, before | 100 | 109.040 | 111.093 | 100 |
| Matched 50 µs pause, after | 100 | 0.695 | 1.055 | 0 |

All three fixture executions exited 0. The matched pause demonstrates
the failure mode under caller scheduling delay. Its timings apply to
the measured Mac and Herdr build.

## Decision

Use a shared Unix connection path and serialize each request before
opening the socket. Attempt the first nonblocking write before handing
the connected stream to Tokio. Continue any remaining bytes on the
same stream. The path handles snapshots, availability checks, receipt
matching, subscriptions, pane and foreground reads, and seating
prompts. Default endpoint selection also shares socket creation and
connect. Connection setup stays nonblocking because on Linux a full
Unix accept queue can park a blocking connect inside the kernel, beyond
the Tokio deadline. [Linux Unix socket implementation](https://github.com/torvalds/linux/blob/v6.12/net/unix/af_unix.c#L1517-L1533)

Herdr's Windows path reports a pending read when the named pipe contains
zero bytes and enters the same polling wait. Azami verifies the pipe's
peer, executable image, and process generation before its pane query.
Windows retains that ordering. Windows timing was unmeasured.
[Herdr initial request reader](https://github.com/herdrdev/herdr/blob/v0.9.5/src/api/server.rs#L703-L745) ·
[Herdr pipe reader](https://github.com/herdrdev/herdr/blob/v0.9.5/src/ipc.rs#L166-L194) ·
[Upstream issue](https://github.com/herdrdev/herdr/issues/4572)

## Revisit conditions

When the minimum supported Herdr version handles an empty first read
without the poll-interval delay, repeat the fresh-process CLI comparison.
Reconsider the fast path once both variants stay below 100 ms and their
median and p95 stay within measured A/A variation. For Windows, revisit
when the verified pipe can attempt the first write immediately after
peer authentication. Preserve peer verification before any bytes leave
the process and measure the end-to-end Windows commands.

## Originals

- [Raw sample journal](fixtures/first-write/samples.tsv)
- [Release probe source](fixtures/first-write/probe.rs)

Sample journal SHA-256 `c84507e92496c9078696a1d30b78dfe0d0ae97276f11cac4a2cfd8147d31cd4b`. The maintainer archive holds the three
run logs, their binary hashes, and the original current-thread probe.
