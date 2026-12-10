# Deliver guarded Herdr text

## Why

Native input availability varies by runtime and session. A future Herdr
text route needs an atomic session check at the host boundary, including
the final submit action.

## What changes

Add an opt-in guarded route to the
[Message Delivery](../add-message-delivery/proposal.md) contract once the
host supports it. Keep selection before admission, and preserve the
existing evidence and no-repeat rules on all eligible routes.
