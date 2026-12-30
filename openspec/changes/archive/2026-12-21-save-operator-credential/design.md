> This design records the implementation before the v0.0.3 cutover.
> The retained local operation is `azami operator forget`. See
> [code-only enrollment](../2026-12-30-use-code-enrollment-only/design.md) for acquisition
> and ordinary credential selection.

## Context

Configured Operator commands already resolve the Client credential by
canonical HTTPS or loopback HTTP origin. The resolver prefers explicit
input over the operating system keyring and protected-file fallback.
Worker enrollment is the only exposed command that writes credentials.

## Goals / Non-Goals

Let an Operator manage the token for the current origin with two local
commands. Keep the token out of arguments, output, and logs. Server-side
validation and revocation continue to happen through existing paths.

## Decisions

- Resolve the origin as a configured Operator command does, before
  reading stdin. Reuse the hidden and cancellable terminal input and
  bounded first-line handling for redirected input. Save validates the
  local token format and rejects unresolved 1Password references. The first
  Operator request checks server acceptance.
- Save uses the existing Client storage policy. After a confirmed keyring
  write, remove the protected file for the same Client origin. Report an
  unconfirmed cleanup separately from the successful save. Forget removes the
  matching keyring entry and protected file, and treats absent entries as
  already removed. Attempt both independently and report each result even
  when either operation cannot be confirmed. An unknown file location is
  unconfirmed.
- Explicit input takes precedence for commands that accept it.
  Configured Operator commands and configuration explanation can use saved
  storage with a terminal on stdin. Non-interactive agents do not use it.
  A TTY check does not isolate
  processes that share the Operator's OS account and can create a TTY.
  Member and Worker resolution remains separate.
- Success output identifies the origin and operation. Error output gives
  a local recovery step and keeps the token and native error payload out.

## Risks / Trade-offs

A session without access to the native keyring can use the protected file.
A protected-file save explicitly warns that an existing keyring entry can
take precedence once access returns. An unavailable keyring can require running forget again from
a session with access. Removing a local saved token leaves any explicit
environment override and server-side token in effect.
