# 0015 — Own managed agent processes in Azami

Status: proposed.

## Context

Restarting an interactive agent and proving the new seat require
process ownership and a verified native session. A terminal host can
observe processes and display a session. These observations alone do
not give it authority to control a Formation seat. Azami needs a
contract that also works with another terminal host.

## Decision

Azami owns the opted-in interactive child through a local parent. That
parent owns launch, observed exit, and fresh launch, with the same
controlling terminal. It gives the enrolled Worker evidence for a
specific live parent, launch and native session. The Server owns
seating and authorization. Ordinary seating requires current Worker
observation independently of startup proof. Member commands and native
Delivery keep their ordinary observation and Receipt paths. A terminal
adapter can open a terminal for the parent and present its state.

An invocation from a different terminal cannot stop a live agent until
the agent runtime can jointly guarantee an idle turn, empty draft and
exclusive stop admission. A terminal adapter supplies presentation and
placement. The first change starts a new Claude Code session only after
observed local exit and an explicit coordinator request.

## Consequences

Azami can use Herdr for its first interactive fixture. A host without
equivalent current Worker observations can launch the parent locally
and leave the child unseated. Each advertised host needs its own
interactive verification. A returning session ID cannot restore the
old seat. Strict runtime ordering of live session changes with enqueue
or Execute is a separate capability and remains disabled on Claude Code
2.1.348.

See the [managed Claude Code proposal](../../openspec/changes/archive/2026-12-27-manage-claude-sessions/proposal.md)
for the first release and [ADR 0006](0006-plugins.md) for plugin boundaries.
