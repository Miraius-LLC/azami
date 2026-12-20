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
