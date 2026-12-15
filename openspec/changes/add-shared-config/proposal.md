# Proposal

## Why

The CLI, Worker, and Herdr integration need a consistent way to read
configuration and explain which source supplied a value. A shared resolver
also lets language selection use the same file location and precedence
without making help depend on operational configuration.

## What Changes

- Define `packages/config` (`azami-config`) as the shared resolver for
  typed defaults, versioned user TOML, registered environment variables,
  and explicit options.
- Load one versioned repository policy file for v0.0.2. Define Formation
  selection and Member guidance, communication and artifact language,
  shipping, review by change type, and check selection.
- Resolve and explain repository policy and typed layer inputs. Keep
  personal presentation language separate. [ADR 0014](../../../docs/adr/0014-keep-checks-and-shipping-outside-core.md)
  leaves check and shipping decisions to repository tools.
- Define diagnostics with file positions and an origin-aware
  `azami config explain` command.
- Resolve credentials through designated inputs and protected storage
  outside user TOML.
- Resolve Herdr settings in the host and pass only the settings the provider
  needs through the plugin contract.
- Preserve explicit central-server deployment settings and listener
  behavior. Remove implicit discovery of `.azami/config.toml` in
  v0.0.2 and document the v0.0.1 migration to an explicit deployment
  file. Keep presentation language and message rendering separate.

## Capabilities

### New Capabilities

- `shared-config`: Resolve, validate, and explain client configuration
  consistently across the CLI, Worker, and Herdr integration.

### Modified Capabilities

- `cli-failures`: Classify invalid shared configuration with a stable code
  and exit status.

## Impact

Implementation will add the config crate, wire the host surfaces, and add
dependency rules, command documentation, and tests. Deployments that relied on the working-directory configuration file
must migrate to `--config` or `AZAMI_CONFIG` before upgrading.
