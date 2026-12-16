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
seating and authorization. The Worker verifies local evidence through
the same path for Member commands, observations and native delivery.
A terminal adapter can open a terminal for the parent and present its
state. Terminal metadata cannot grant a seat.

An invocation from a different terminal cannot stop a live agent until
the agent runtime can jointly guarantee an idle turn, empty draft and
exclusive stop admission. A terminal adapter supplies presentation and
placement. The first change starts a new Claude Code session only after
observed local exit and an explicit coordinator request.

## Consequences

Azami can use Herdr for its first interactive fixture while testing
authority without Herdr observations. Each advertised host needs its
own interactive verification. Existing unmanaged agents stay outside
the parent contract. Losing a parent or launch invalidates that
evidence; a returning session ID cannot restore the old seat.

See the [managed Claude Code proposal](../../openspec/changes/manage-claude-sessions/proposal.md)
for the first release and [ADR 0006](0006-plugins.md) for plugin boundaries.
