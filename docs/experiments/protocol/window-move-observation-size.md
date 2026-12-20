+++
date = "2026-12-21"
topic = "protocol"
trial_kind = "size"
title = "Observation request size for a window move"
status = "Adopted"
reason = "One complete layout report confirms removals without depending on delta order."
+++

# Observation request size for a window move

## Preregistration

Compare the Worker and Server at `11ff5ebb` and `32de5f17`.
Move one of 30 observed Codex windows to a new workspace in an isolated
Herdr session. Keep all 30 windows present, with fixed synthetic agent
status and session IDs, and check that the Server sees the moved window.
Measure the number of `ReportObservations` requests and their encoded
HTTP body bytes at the Connect client transport boundary. Count every
send attempt and exclude initial synchronization, heartbeats and picker
reads. The expected change is one complete snapshot after the two
existing deltas. Stop if the move does not reach the projection or the
baseline repeats disagree without explanation.

Run two baseline samples first for A/A, then two matched A/B pairs in
alternating order. Each sample uses a fresh Herdr session and disposable
SQLite ledger. No model calls. A sample is valid when the projection
shows the new pane in place of the old one and still has 30 windows.
Use the same locked development build and temporary measurement patch on
both revisions. Do not infer network latency or generalize byte counts to
other payloads.

## Conditions

- One Apple M5 Pro development machine on macOS 27.3, Herdr 0.9.5,
  Rust 1.100.1, locked development builds with debug information disabled.
  Samples ran serially through the shared check runner. The machine also
  carried other load. No CPU or latency claims are based on these runs.
- Each sample created 30 no-focus workspaces with one pane each, labels
  `fixture-01` to `fixture-30`, and a synthetic idle Codex observation
  with a distinct UUID on each pane. A fresh SQLite ledger served a
  freshly enrolled Worker over loopback. After the projection contained
  all 30 panes and a two-second settle, the fixture moved pane 30 with
  `herdr pane move --new-workspace --no-focus`. It waited for the
  projection to show the new pane with the old pane gone and exactly
  30 panes, then collected through five more seconds.
- The same temporary instrumentation was applied at
  [the client transport](../../../packages/client/src/lib.rs#L3404).
  For paths ending in `/ReportObservations`, it logged
  `request.body().size_hint().exact()` and the presence of
  `Content-Encoding` immediately before sending, and logged the HTTP
  status on receipt. This counts encoded request body bytes and excludes
  headers, HTTP framing and response bytes. The instrumentation is absent
  from production. SHA-256 of the baseline and candidate probe binaries
  follows.

  - Baseline `5a87b0db1bef27576c285dd5359b1f9bc40d5a55ac75c18a7fceb769dda0564c`
  - Candidate `a1b595af4568ed28250282376cefd1911aa74805601def371cf5315698be711c`


## Results

| Revision | Reports per move | Request bodies in send order | Total request body bytes |
| --- | ---: | --- | ---: |
| Baseline `11ff5ebb` | 2 | Remove 75 B, update 238 B | 313 |
| Candidate `32de5f17` | 3 | Update 238 B, remove 75 B, snapshot 5,171 B | 5,484 |

Six valid samples comprised two A/A samples and two A/B pairs. Repeated
samples at each revision matched in count and size. The candidate adds one
request and 5,171 bytes of request body per move in this fixture. The
deltas have the same sizes. All counted responses had HTTP status 200.
No request body was compressed. Encoded sizes are independent of CPU speed
for an identical message and encoding. Pane metadata, ID lengths and the
number of panes affect the absolute byte count.

An initial paired baseline attempt ended at 29 panes because another pane
disappeared during the test. An initial pair run reused a Cargo target
directory across checkouts and its candidate retained the baseline send
order. Those observations are excluded. The final pairs use a separate
clean target for the candidate. The [sample output](window-move-observation-samples.txt)
retains the request and response trace lines, including the excluded run.
Its SHA-256 is
`c7386a7593becbc051690ae1dc41c2bed369d0a0208660aa9532cde1b98337d5`.
Full local logs include fixture paths and remain with the maintainers.

## Decision

Keep the complete report after a layout change. A single extra request
avoids deciding disappearance from a partial layout. Ordinary activity
updates use their existing path.

## Revisit conditions

Repeat with the same 30-pane, one-move fixture if the candidate sends more
than one additional report for an isolated move. Use a larger fixture if
the observed window count itself becomes a traffic concern.

## Follow-up: Move, close, and activity change

### Preregistration

Use the same transport counter with baseline `a31f0daa` and candidate
`32de5f17`, built in separate targets. On each fresh 30-window fixture,
change one idle agent to working without changing its session, move that
window to another workspace, then close the moved window. Require 30
projected windows before each operation. After the operations the expected
counts are 30, 30, and 29, respectively. Sample the operations separately
with a quiet interval so reports do not cross sample boundaries.

Count requests and encoded request body bytes. Register no increase in
either metric for the activity-only transition. For move and close,
check whether the added requests consist of one complete layout snapshot.
Run a baseline A/A first and two A/B pairs in alternating order, without
timing the operations. Exclude and repeat samples when unrelated windows
appear or disappear, a request fails, or an operation cannot be verified.

### Conditions

The development machine, Rust version and transport boundary are as above.
The initial attempts with Herdr 0.9.5 used 30 non-login shells with mocked
agent reports. Herdr reset the synthetic activity to `unknown`, so none
of the three attempts met the activity criterion. Discarded attempts are
listed with the raw observations.

For the matched comparison, use the same line-delimited Unix socket
messages as the Herdr adapter's observation tests. The fixture serves
`events.subscribe` and `session.snapshot` with fixed pane IDs, terminal IDs,
labels, and distinct synthetic Codex session UUIDs. It changes the final
pane's activity from `idle` to `working`, changes only that pane's address
while retaining its terminal ID, then removes that pane, with a separate
event and snapshot response for each operation. The actual Herdr adapter,
Worker, Connect client and Server run on both revisions. Each sample starts
with a fresh Worker connection and disposable SQLite ledger. No model is
invoked.

The instrumented Worker logs the report kind, observed activity for pane
updates, and window count for snapshots. The transport logs request body
size and HTTP status. The activity criterion requires an accepted
`working` update with the same pane address. For move and close, the harness
checks the resulting pane addresses and count through the Server projection.

### Results

| Operation | Baseline RPCs | Baseline bytes | Candidate RPCs | Candidate bytes | Increase |
| --- | ---: | ---: | ---: | ---: | ---: |
| Move one window | 2 | 315 | 3 | 5,429 | 1 RPC, 5,114 B |
| Close one window | 1 | 76 | 2 | 5,019 | 1 RPC, 4,943 B |
| Change activity only | 1 | 239 | 1 | 239 | 0 RPCs, 0 B |

Totals are uncompressed encoded request bodies. HTTP headers, framing, and
response body sizes are outside the count. In the candidate, the added
snapshot has 30 windows after a move and 29 after a close. Pane IDs and
observed activity differ from the earlier real Herdr run. The byte totals
apply to this fixture's payloads. A/A and both A/B pairs were valid, with
four baseline and two candidate samples for every operation. Within each
revision, the results were identical across samples. All counted RPCs
received HTTP 200. The [raw trace](window-layout-observation-samples.txt)
includes the three excluded startup traces and the accepted samples.
Its SHA-256 is
`17ba8264f37cf854396507796e616e69aee71572ace6ac9bbafa99ef5c58c4a5`. Full local logs retain the unfiltered command output.

Instrumented binary SHA-256 digests:

- Baseline `3116a0fecd06a22b4468847bb6674f85923be5c26610633c9dbe32d62e74b78b`
- Candidate `ccd8a028004462a0286e7b8e4d90c3da5e9513a6ce52b6dc3a2a156d66034f63`

### Decision and revisit conditions

Keep the complete layout confirmation. Each observed topology change
adds roughly 5 KB at 30 windows, while an activity-only change adds
nothing. If larger layouts or frequent changes make that cost material,
send each coherent layout delta as one atomic batch tied to the Server's
last accepted view. Apply all updates and removals in the batch before
evaluating loss. Request a full snapshot after a continuity gap or
generation change. This would keep normal move and close payloads
proportional to the changed panes. The alternative was left unimplemented
and its size was not measured.
