# Design

## Context

A busy turn can block conversation input while the Member's CLI calls
still work. The inbox already reads stored Messages regardless of input
status. Unqualified `message read` deliberately requests one row.
`message read --history` reads a page and supplies its continuation.

## Decisions

- Read the count from the existing direct-delivery projection using the
  verified Team and Member, in the existing Formation Prepare snapshot.
  Reuse the durable distinction between awaiting input and confirmed
  handoff, including the shared acceptance and pickup rules in
  [unify-task-direct-delivery](../unify-task-direct-delivery/design.md).
  Count each original readable Message once. Include readable uncertain
  outcomes while input remains unconfirmed. Exclude expired or removed
  bodies, internal notices without an inbox item, and Task/Report rows.
  A Task is inspected through a different command and is outside this
  hint even after it shares the direct-delivery table.
- Return the count with the verified actor in the existing Prepare
  response. Opt in from human-mode invocations so JSON callers and
  other clients need no count. Attach the lookup to the existing
  authorized SQL projection where possible. No added client RPC,
  Worker query, table, index or write. A separate SQL statement is
  a measured fallback to review before adopting.
- Use one invocation-scoped output sink. After successful command output,
  write a localized standard error line. Retain standard output for
  scripts, and omit the hint from JSON mode and commands without a
  verified Member preparation. Prefer the explicitly selected Team.
  If the command has no Team and returns several verified seats,
  select the first Team with waiting Messages in stable Team ID order.
  Name that Team in the one-line hint and qualify its history command.
  The count describes only the inbox the command will open.
- The history display already uses the Message short reference also
  preferred by direct offers. Add a short instruction for a waiting
  item to recognize the same reference if it later arrives and avoid
  acting twice. Preserve the existing exact-read and inbox JSON contracts.
  A read never records input or cancels delivery. Codex exposes an
  experimental `thread/queue/delete` on App Server, but it is not a
  portable operation and does not reach a foreground `--no-daemon` TUI
  through the shared server. It also cannot remove a Message already
  picked up or one still waiting in Azami. See the
  [Codex 0.180.0 protocol](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/app-server-protocol/src/protocol/common.rs)
  and [CLI flags](https://learn.chatgpt.com/docs/developer-commands).

  The delivery writer can allocate an alternate Receipt reference when
  the preferred reference collides. Keep the existing Receipt reference
  and show the stable, readable Message ID alongside it when it differs,
  so a read before allocation remains identifiable. Include a
  collision control before committing to the wording.

## Verification and Cost

Before and after, compare paired warm Member command latency with 0 and 2
waiting Messages in the same isolated deployments. Count successful runs
only, record median and p95, RPC count, and SQL statement/plan differences.
Use at least 20 successful samples per mode after warmup. Check SQLite
and PostgreSQL query plans on realistic inbox sizes; keep JSON on the
existing query path. Investigate a repeatable slowdown before landing.

Estimated production additions: 95–145 lines (storage and Server 30–45,
wire and client 10–15, CLI and localized output 45–65, alternate-reference
compatibility 10–20). Generated files
and tests are excluded. The estimate assumes the indexed waiting
projection and existing Prepare transaction can be reused.
