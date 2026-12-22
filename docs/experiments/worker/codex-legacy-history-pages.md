+++
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
title = "Measure Codex pickup lookups in legacy rollouts"
status = "Adopted"
reason = "The live App Server found a recent input in one RPC and needed eight to exhaust the same rollout. Bound repeated scans and keep incomplete input unknown."
+++

# Codex pickup lookups in legacy rollouts

## Preregistration

Use the installed Codex 0.179.0 App Server and a disposable home with a
synthetic 128-turn legacy JSONL rollout. Vary the lookup target between an
input marker in the latest page and a missing marker in the same rollout.
Read 16 turns per page, in descending order, with summary items and a limit
of eight requests. Count requests and wall time from the first history
request through the final history response. Keep response sizes and the
full-read control for comparison. Submit no inputs to Codex.

Use one App Server, one request at a time and a warm filesystem cache.
Run one warm-up per case, three repeat pairs for the baseline missing-marker
condition and five alternating found/missing pairs. Treat the comparison as
a diagnostic of the upstream RPC cost. Preserve the stopped and failed
samples. Check the measured time against the Worker's existing deadline
and report any case where history cannot confirm pickup. The correctness
criterion is no repeated walk after incomplete evidence, a maximum of two walks per
offer when evidence stays busy, and zero new input.

The setup probe uses 1 KiB of assistant output per turn to verify the
format. The timed cohorts use 112 KiB and 192 KiB per turn to cover roughly
14 and 24 MiB without copying any conversation. The full-read control runs
after each paginated cohort. The App Server itself is the entry point.
App Server timings exclude the Worker, TLS, network, and Ledger.

## Conditions

Baseline integration point `a29aa066` includes pagination from `29070bba`.
The candidate is the follow-up containing this record. Both conditions used
the same RPC sequence and the same Codex 0.179.0 executable for a given
fixture size. The candidate changes when the Worker stops polling. This
trial measures the upstream RPC cost and has no pair of Worker binaries.
Worker path: `apps/worker/src/delivery/native_input/codex.rs:437`.
Codex executable SHA-256:
`dff4bebb18d09865a49a8175b4872cbeebeef752e60cdce0d061fa94ad5ab7bf`.

The host was arm64 macOS 27.3, 18 logical CPUs, no VM, normal scheduling
priority, serial requests in one shared check slot. Load averages were
10.63, 13.16, and 13.70 before and after the cohorts. The slot controls
project checks and gives no CPU isolation from other host activity. Python
3.15 used newline-delimited JSON-RPC over the App Server's local stdio
transport. The harness creates a fresh home and App Server per fixture
size, sends no prompts, and closes the App Server before removing the
temporary files.

Run the [fixture](../../../xtask/src/experiments/native/codex_pages.rs) with
`cargo xtask experiment codex-legacy-history-pages 114688` and
then with `196608`. It generates real legacy JSONL records with no
prebuilt turn index. The 1 KiB setup probe found the marker in 1 RPC
(2.560 ms) and exhausted the list in 8 RPCs (15.156 ms). Its console
output is separate from the timed journal.

## Results

All 10 alternating found/missing samples for each fixture finished, as did
all six repeat samples and both warm-ups per fixture. The two conditions
matched expectations for marker presence. Times are machine-dependent.

| Rollout size | Lookup | RPCs | Samples | Median (ms) | Range (ms) | Descriptive p95/p99 (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 14.1 MiB | Found on first page | 1 | 5 | 6.952 | 6.912–7.139 | 7.139 |
| 14.1 MiB | Missing at end | 8 | 5 | 56.117 | 55.825–58.151 | 58.151 |
| 24.1 MiB | Found on first page | 1 | 5 | 10.220 | 10.125–10.479 | 10.479 |
| 24.1 MiB | Missing at end | 8 | 5 | 82.566 | 81.556–84.184 | 84.184 |

Maximum absolute A/A pair differences on the missing-marker case were
0.883 ms and 0.559 ms respectively. The eight-page lookup consumed
128 turns and ended with no cursor. Page replies were 6,370–6,503 bytes.
The one full-read control per fixture took 7.679 ms and 10.432 ms, with
48,470-byte replies for both. The fixture puts the bulk in assistant
response records that the App Server does not include in these history
replies. It exercises re-reading large rollouts. Reply overflow on a real
large conversation was not measured in this trial.

The [original sample journal](codex-legacy-history-pages-samples.jsonl)
has 40 rows and SHA-256
`0ee090c8acedb4f4fa684ee93e86516485e5840fc178ccb023812ce955d0ece0`.
The journal records both rollout digests and each request's wall time
and reply size. On found rows the scan stopped early, and the cursor
field does not describe the last response. Both timed App Server processes and their temporary homes
were released after the trial.

## Decision

Keep pagination and stop polling the same offer after incomplete
evidence. Allow at most two history scans per offer while it remains
busy. The 24.1 MiB fixture needed eight times as many RPCs and about
eight times the median wall time when the marker was absent. Both paths
fit the default 30-second delivery deadline locally. The Worker regression
tests check empty-history classification, truncated and summary-only
evidence, and the read limit without new input.

## Revisit conditions

Re-run the fixture on the same and a newer App Server if its legacy
history path stops replaying the rollout per page, or if the measured
lookup time becomes material to delivery deadlines. Include a fixture
of full Worker replies above 1 MiB before drawing conclusions about
that reply-size boundary.
