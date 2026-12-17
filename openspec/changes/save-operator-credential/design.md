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
  local token format. The first Operator request checks server acceptance.
- Save uses the existing Client storage policy. Forget removes the
  matching keyring entry and protected file, and treats absent entries as
  already removed. A native failure that prevents confirmation is visible
  to the user. The protected file can still be removed independently.
- Explicit input takes precedence for commands that accept it.
  Configured Operator commands can use saved storage with redirected
  stdin. Member and Worker resolution remains separate.
- Success output identifies the origin and operation. Error output gives
  a local recovery step and keeps the token and native error payload out.

## Risks / Trade-offs

A session without access to the native keyring can use the protected file.
A later session that has keyring access still follows the existing lookup
precedence. An unavailable keyring can require running forget again from
a session with access. Removing a local saved token leaves any explicit
environment override and server-side token in effect.
