## Context

The enrollment protocol and Ledger already carry an optional device label,
but the requesting CLI leaves it empty.

## Goals / Non-Goals

Make the registration preview recognizable in English and Japanese and retain
request replay and approval checks. The label does not establish device identity.

## Decisions

Capture the operating system machine name once when staging a new request.
Save it with the pending request so that retrying the same start after a
rename sends the original label. If the name is unavailable or exceeds the
existing label constraints, omit it. Render the administrator reminder after
the requested effects and before the approval prompt.

## Risks / Trade-offs

An administrator can use a familiar name as a cue, but names may be duplicated
or supplied by another requester. The preview explicitly describes the value
as unverified and leaves the live-screen proof in place.
