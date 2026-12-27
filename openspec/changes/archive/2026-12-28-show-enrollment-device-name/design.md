## Context

The enrollment protocol and Ledger already carry an optional device label,
but the requesting CLI leaves it empty.

## Goals / Non-Goals

Make the registration preview recognizable in English and Japanese, approve
it in one step, and retain request replay and the code's protections. The label does not establish device identity.

## Decisions

Capture the operating system machine name once when staging a new request.
Save it with the pending request so that retrying the same start after a
rename sends the original label. If the name is unavailable or exceeds the
existing label constraints, omit it. Render the administrator reminder after
the requested effects and before the approval prompt.

Approve with `y` after the preview. The short code already selects one pending
request, and its length, expiry, single use, and failed-attempt limits resist
guessing. Reserve the removed RPC field numbers. Read enrollment records that
earlier development builds saved with a phrase digest and ignore the digest.

## Risks / Trade-offs

An administrator can use a familiar name as a cue, but names may be duplicated
or supplied by another requester. The preview explicitly describes the value
as unverified. An administrator who approves a code forwarded by someone else
registers that person's machine. [RFC 8628, section 5.4](https://www.rfc-editor.org/rfc/rfc8628.html#section-5.4)
describes this risk. The preview and its reminder are the defense, and an
administrator can revoke a mistaken Node with `azami server node delete`.
