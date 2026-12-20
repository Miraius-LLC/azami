# Tasks

## 1. Verify provider evidence

- [ ] 1.1 On the supported Claude Code and Codex builds, capture redacted
  hook shapes for a normal turn, a continued or interrupted turn, pending
  input or approval, and a detached build. Confirm that Claude start/end
  order cannot attach an old end to a new turn. Keep a configuration
  disabled if its attachment or turn boundary cannot be verified.
- [ ] 1.2 Extend existing hook ingress with bounded, body-free evidence.
  Verify a native attachment without Herdr and reject a different pane,
  session, process generation, or Worker generation.

## 2. Record and deliver one Message

- [ ] 2.1 Capture the start watermark and check current Task, seat and
  Report history in the existing writer. Cover Progress and Result before
  the decision, a Report on another Task, an earlier Report, cancellation,
  closure, reassignment, and ambiguous assignments.
- [ ] 2.2 Use existing direct Message storage and delivery. Verify one
  record after duplicate hooks, a lost acknowledgement and reconnect.
  Verify known waits and notice-generated turns do not send another
  notice. Check the one-line wording when background work is unknown.
- [ ] 2.3 Run one end-to-end coordinator delivery with Claude Code and one
  with Codex in ordinary terminals without Herdr. Check an unsupported
  peer and a disappearing seat, and verify no periodic observation pass
  or schema change is required.
