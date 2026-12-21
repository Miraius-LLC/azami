# Tasks

## 1. Unreported turn ends and stalled Task delivery

- [ ] 1.1 On the supported Claude Code and Codex builds, capture redacted
  hook shapes for a normal turn, a continued or interrupted turn, pending
  input or approval, and a detached build. Confirm that Claude start/end
  order cannot attach an old end to a new turn. Keep a configuration
  disabled if its attachment or turn boundary cannot be verified.
- [ ] 1.2 Extend existing hook ingress with bounded, body-free evidence.
  Verify a native attachment without Herdr and reject a different pane,
  session, process generation, or Worker generation.

- [ ] 1.3 Capture the start watermark and check current Task, seat and
  Report history in the existing writer. Cover Progress and Result before
  the decision, a Report on another Task, an earlier Report, cancellation,
  closure, reassignment, and ambiguous assignments.
- [ ] 1.4 Use existing direct Message storage and delivery. Verify at most
  one notice per Team and Task after the latest Report, including before
  the first Report. Cover duplicate hooks, a lost acknowledgement and reconnect.
  Verify known waits and notice-generated turns do not send another
  notice. Check the one-line wording when background work is unknown.
- [ ] 1.5 Run one end-to-end coordinator delivery with Claude Code and one
  with Codex in ordinary terminals without Herdr. Check an unsupported
  peer and a disappearing seat, and verify no periodic observation pass
  or schema change is required.

- [ ] 1.6 Reuse the scheduled check and its response budget to wake the
  existing failure-notice writer. Cover an unpolled Worker subscription,
  slow but successful readiness, a new head, repeated expiry and restart.
  Verify that one notice names the Task and missed check without causing
  another input attempt.

## 2. Confirmed window loss (implemented)

- [x] 2.1 Start with a regression fixture for 30 open-Task windows during Worker replacement. Assert zero notices across replacement and observation loss, then confirm that one genuine disappearance on the current generation produces one notice.
- [x] 2.2 Compare continuous current observations across the Node and recheck the placement and Tasks before recording a single localized direct Message. Cover window moves, repeated reports, completed rebinds, Team end and Server restart. Send immediately when a planned close precedes its rebind.
- [x] 2.3 Run the positive path in isolated Herdr and verify the recovery command. Confirm that this stage adds no hook, periodic scan, per-turn request or migration.

## 3. Unverifiable coordinator seat

- [ ] 3.1 Preserve committed Reports and Messages during a coordinator
  placement failure, expose the reason to their authors and wake their
  existing queue on verified placement. Cover multiple authors, a
  replacement seat, direct delivery without a host plugin and one
  explanatory notice with no recursive notices.
