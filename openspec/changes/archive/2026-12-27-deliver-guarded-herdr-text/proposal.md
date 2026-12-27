# Deliver guarded Herdr text

## Why

Azami delivers directly when the agent has a supported direct route.
For an agent without a direct route, Herdr can submit through the plugin
once it can verify the intended conversation through the final submit action.

## What changes

Select guarded Herdr text only for agents without a direct route and
only when the host can enforce the conversation check. Select before
admission and preserve the [Delivery evidence and no-repeat rules](../../../specs/message-delivery/spec.md).
Defer when a supported direct route is temporarily unavailable.
