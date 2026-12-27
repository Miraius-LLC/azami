# Antigravity invocation delivery trial

The December 21, 2026 prototype at `3f9f23888` explored whether an
Antigravity CLI invocation could accept an Azami delivery over the
local Worker socket. The design review used CLI 1.6.1. It did not
establish external submission or acknowledgement for an idle,
independently launched terminal.

The archived Worker module contains seven offline fixture cases.
They cover one complete body per invocation, positive acceptance
evidence, exclusive idle and invocation claims, a blocked terminal,
local socket exchange, binding verification, and rejection after a
process or conversation change. The fixtures supply the verified
binding. The product path returned an empty response while live
observation remained unqualified. The archive does not establish a
passing test count or signed-in acceptance, and the fixture was not
rerun for this record.

Keep this result as evidence for the offline route boundary. The
[manual Member design](../../openspec/changes/archive/2026-12-28-support-antigravity-manual-members/design.md)
uses a controlled ACP session. The invocation prototype leaves live
seat identity, idle input, signed-in Task and Report delivery, and
mixed-provider operation open.
