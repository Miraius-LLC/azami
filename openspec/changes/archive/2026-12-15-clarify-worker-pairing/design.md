# Design

## Context

See [proposal.md](proposal.md) for motivation. At the surveyed develop
revision, `apps/azami/src/main.rs:645` requires terminal stdout and rejects
JSON before printing an unlabeled Node ID and secret. Join at line 621
calls `input_credential` (line 949), which reads one line with a 4097-byte
read cap, removes trailing CR/LF, and rejects empty or over-4096-byte
values. Pairing and revoke share that reader. Join has no prompt or echo
control. Existing `IsTerminal` checks elsewhere do not implement hidden
input. CLI smoke coverage already exercises piped join and validation
before credential use.

The CLI conventions require secrets outside argv, localized human text,
and English JSON diagnostics. ADR 0003 and the existing shared client,
Worker connection, and credential-store requirements own authentication.
This proposal adds presentation requirements under `worker-connection`,
whose foundation still lives in `connect-workers-to-server` rather than
in consolidated specs.

## Goals / Non-Goals

**Goals:** Keep terminal interaction in the CLI boundary, reuse the
existing language selection and failure classification, and keep
nonterminal enrollment usable without a terminal.

**Non-Goals:** Change Operator-token entry, add unattended join keys,
change the pairing protocol, select certificate trust, or change stored
credentials. No new ADR is needed because the ownership and security
boundaries remain the same.

## Decisions

### Separate the result from instructions

Keep the Node ID, its label, the pairing-input label, and the secret on
stdout. The secret occupies its own undecorated line immediately after
its label. Illustrative English result (placeholders are not credentials):

```text
Node ID: <node-id>
Pairing input:
<pairing-input>
```

Write the next join command and the instruction to paste only the pairing
input to stderr. Use the validated canonical origin, including its port,
and shell-quote it as one argument. Do not put the input into a shell
assignment, pipe example, command argument, or stderr. Flush the result
before next-action guidance to keep the normal terminal sequence clear.
Keep the current stdout-terminal and JSON guard before token reading and
grant issuance. Redirected stderr is permitted because guidance is
secret-free. An output error after issuance retains the existing
`output_failed` contract; do not automatically issue another grant.

Putting labels on stderr would detach them from the values when users
redirect guidance. Putting all output on stderr would move the explicit
secret-display exception onto a commonly captured diagnostic stream.
Neither is needed for the requested interaction.

### Use a join-specific terminal reader

At join's existing credential-input point, branch on stdin terminal
status. For pipes and files, call the existing bounded reader unchanged.
For terminal stdin, use hidden line input with the same input validation
and terminal restoration. The terminal branch must not reopen a
controlling terminal for a pipe or change pairing/revoke token input.
Preserve endpoint and timing rejection before prompting or reading.

Prefer a maintained terminal-input primitive that can read the selected
stdin, send prompts only to stderr, and restore echo on cancellation and
handled errors. Verify those properties before selecting a dependency;
a helper that always opens `/dev/tty` does not meet the pipe contract.
Keep dependency and failure types within the CLI/application boundary.
Minimize temporary secret copies and use protected/zeroizing buffers.
Do not move terminal policy into the client or credential store.

The join prompt tells the user to paste the pairing input and press Enter,
and explains that the input will not appear on screen.
Use one hidden line on Enter with no confirmation step. Empty terminal
input follows the current authentication rejection. EOF after nonempty
input follows existing line validation; EOF without input rejects.
Cancellation and terminal setup/read failures stop before enrollment.
New failure paths must use the project's typed failure classification,
including retry safety, next commands, and exit status. Never fall back
to visible input if echo suppression fails. Restore settings on handled
interrupts as well as normal/error returns; an uncatchable process kill
cannot promise cleanup.

### Preserve structured output and language selection

Labels and human guidance use the resolved presentation language via the
existing i18n boundary. The adopted policy for `--json` with terminal
stdin is to keep input hidden but suppress prose
prompts so stderr remains usable for JSON diagnostics. Normal terminal
output mode prompts on stderr even if stdout is redirected. No new
option, confirmation, or language-resolution path is introduced.

### Coordinate through a boundary, not shared implementation scope

[Private-network pairing](../2026-12-28-trust-private-network-certificates/proposal.md)
first preserves the current enrollment flow while adding CA trust.
Its tasks 0.1-0.4 own CA requirements, transfer, exact-origin verification,
and direct-network acceptance. This change neither implements those tasks
nor changes their files. Its later tasks 1.2/1.4 replace pre-issued input
with short-code approval and must reconcile these presentation requirements
when that replacement ships. That future protocol is not a dependency for
this UX improvement.

The delta uses ADDED requirements with unique names; it does not partially
copy or replace the pending enrollment/reconnect requirement. Archive the
foundational `connect-workers-to-server` capability before this dependent
change, or reconcile archive ordering explicitly without duplicating its
Purpose or dropping its requirements.

## Risks / Trade-offs

- Terminal scraping and the documented second-line instruction change
  → update help and both enrollment guides together; keep the raw secret
  easy to copy and do not promise stable terminal line numbers.
- The reader's cap is applied before trimming, including at CRLF size
  boundaries → preserve the actual existing reader for pipes and add
  boundary regressions instead of silently replacing it with read-to-EOF.
- Echo can remain disabled after a mishandled interrupt → verify the
  terminal library's cancellation behavior with PTY tests on supported
  platforms; restore settings through the input operation's cleanup path.
- Separate stdout/stderr streams may be displayed differently by capture
  tools → keep the secret and its label together on terminal stdout and
  guarantee stderr guidance contains no secret.
- JSON plus terminal stdin has no human prompt → retain a clean diagnostic
  stream under the adopted policy. Interactive users normally use terminal
  output mode.

## Migration Plan

No data migration or server rollout ordering is required. Ship CLI output,
help/localization, and guide updates together after the proposal is
accepted. Existing piped join callers keep their input contract. Reverting
the CLI presentation change does not change credentials, pairing validity,
or stored Node identity. Run focused input/PTY tests and the normal
workspace and strict OpenSpec checks during implementation; drafting this
proposal does not constitute execution of those runtime checks.
