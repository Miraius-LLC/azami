## Context

[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md) places the
public contract in `packages/plugin`, and
[ADR 0006](../../../docs/adr/0006-plugins.md) defines plugin enablement
and execution locations. Today the public Rust API registers hooks. The
Worker needs a separate interface for provider services.

## Goals / Non-Goals

- Give the Worker typed interfaces for observation, guarded submission, and
  configuration.
- Keep existing hook implementations source compatible and keep provider
  dependencies limited to the public plugin crate among workspace crates.
- Leave Worker transport and the server projection to
  `connect-workers-to-server`. Leave seating rules, retry policy, and the
  external plugin lifecycle to their respective contracts.

## Decisions

### Compose Worker services separately from hook registration

Use additive companion contracts in `azami-plugin`. Keep the existing
`Plugin` and `HookRegistry` traits usable as published. The Worker
composition root may depend on both the public API and the bundled Herdr
provider. The provider depends on `azami-plugin` alone among workspace
crates. The Worker maps generic provider facts and results into Formation
operations. `domain/formation` stays independent of both `azami-plugin`
and `plugins/herdr`. Core owns hook dispatch and has no provider dependency.
Plugins extend behavior through the public contracts. Herdr discovery,
capability checks, subscription, and submission I/O stay in `plugins/herdr`.

### Keep one observation path

The subscription starts with a typed snapshot and supplies ordered updates
within that subscription. Carry opaque target and session identities and
structured pane, session, and activity facts. A gap or disconnect invalidates
continuity and requires a fresh snapshot. Worker normalization uses
AgentDefinition and its adapters. The Worker publishes the normalized
observations to the server. The server assigns the binding revisions in its
projection. The picker reads the projection through the shared client and
returns the affected binding revisions with its seating plan. The same
server view validates those revisions. Observation freshness helps seating
validation. Guarded submission separately checks the live binding.

### Guard the entire submission

Pass an opaque expected session binding, a target, the text, and a deadline
to the Herdr provider. The native host must enforce the binding throughout
submission, including any submit action. A successful earlier observation
cannot serve as a submission guard. A missing or unverified host precondition
yields a typed unavailable result before input. A binding mismatch or
expiry before any input yields definitive non-submission. Evidence
distinguishes confirmed handoff, definitive non-submission, and uncertainty
after possible submission.

The Worker evaluates the live session's `AgentDefinition.native_routes`
in declared order. It can advance to another route only after establishing
that the current route submitted no input. Once native routes are exhausted
without submitting input, the Worker may consider Herdr only if server
deployment policy enables `delivery.allow_herdr` (default false). The host
must still enforce the expected-session precondition. When no eligible
route can hand off, the Worker records a visible deferral and notifies the
coordinator through Message Delivery. A possible submission requires
reconciliation of the original attempt under the delivery contract.

### Pass resolved settings at activation

The Worker resolves configuration through `azami-config` and constructs a
typed view of the non-secret values declared for the provider. It supplies
the view only as part of enabled Worker-side activation. The settings type
belongs to the public plugin contract. Configuration sources, precedence,
validation, defaults, and keys belong to `azami-config`. The provider
receives neither credentials nor a resolver and does not reopen configuration
sources. The Worker applies `delivery.allow_herdr` as server deployment
policy at route selection. Herdr UI actions that launch the CLI use that
process's resolver.

### Check Rust API compatibility against the previous release

Add service interfaces and types alongside the existing hooks. Keep
implementations of published traits source compatible; avoid adding
required methods to those traits. Use the existing `cargo-semver-checks`
release gate for `azami-plugin`. It checks the previous release tag at
minor compatibility, including during the pre-1.0 series. An incompatible
change requires an explicit compatibility and migration decision before
release. The Rust API gate covers the public crate. Host capabilities are
detected at runtime, and the external plugin wire contract has its own
version history.

## Risks / Trade-offs

A host that lacks the submission guard can still provide observations. Its
Herdr text route remains deferred until the host can enforce the guard.
Observation loss temporarily reduces the choices a user can confirm, while
a fresh snapshot restores a verifiable view. Mapping generic types in the
Worker adds a boundary that keeps provider and Formation internals separate.
