# Tasks

## 1. Shared resolver

- [x] 1.1.1 Add `azami-config`, user-file discovery, the versioned client
  and server envelope, and safe file diagnostics.
- [x] 1.1.2 Add typed declarations for executable configuration sources and
  resolve values across the registered layers.
- [x] 1.2.1 Test file locations, absent files, type and version errors,
  unknown fields, and credential rejection during file loading.
- [x] 1.2.2 Test precedence across executable configuration sources.

## 2. Consumers and compatibility

- [x] 2.1 Wire the CLI and Worker to the resolver and deliver resolved
  Herdr settings through the public plugin contract.
- [x] 2.1.1 Share the Worker and Member origin fallback and validate Worker
  endpoint arguments consistently. Verify origin-bound credential lookup,
  deployment timing validation, and provider socket precedence.
- [x] 2.2.1 Expose the config-side display preference lookup, with separate
  outcomes for explicit values, missing preferences, and unavailable inputs.
  Test precedence and preserve strict operational validation.
- [x] 2.2.2 Connect the localized CLI to the display preference lookup.
  The [CLI smoke suite](../../../apps/azami/tests/cli_smoke.rs) exercises
  localized help, help and version with unusable configuration, English
  fallback, and OS locale selection. The picker portion moved to
  [Herdr picker task 3.2](../archive/2026-12-21-add-herdr-formation-picker/specs/herdr-formation-picker/spec.md#requirement-inspect-public-settings-and-setup-guidance).
- [x] 2.3 Read the versioned server user layer and preserve the existing
  unversioned user format, other server layers, and container port behavior.
  Test explicit deployment selection without working-directory discovery,
  repository policy isolation, and the v0.0.1 migration.
- [x] 2.4.1 Register the config crate in the xtask dependency rules and test
  that config introduces no dependency on Formation or Herdr.
- [x] 2.4.2 Allow the server's config dependency in ADR 0002 and xtask.
## 3. Explain and verify

- [x] 3.1.1 Expose a serializable explanation of public resolved values
  with stable keys and source identifiers. Keep lock declarations and
  winning values separate, and test credential omission.
- [x] 3.1.2 Implement `azami config explain` and JSON output with actionable
  failure reporting. Extend the shared CLI failure table with
  `invalid_configuration` and verify the code, exit status, output
  streams, and next command.
- [x] 3.2 Document the versioned file and server-only user-file migration.
  Link the repository config documentation to ADR 0008 and document both
  lookup paths and the `[shipping.checks]` section it refers to.
- [x] 3.3 Verify default startup, cross-platform file discovery, server
  compatibility, and the human and JSON output contracts.
- [x] 3.4 Implement the protected credential store and verify priority,
  file permissions, origin and scope binding, and failed enrollment.
- [x] 3.5 Register the latency protocol before measuring, then record the
  A/A and AB/BA startup and resolver results in `docs/experiments/config`.

## 4. Repository policy

- [x] 4.1 Discover the two repository paths at the Git root, reject duplicates,
  validate the versioned policy sections, and report repository origins.
- [x] 4.7 Test versioned user policy defaults, selector/rules conflicts,
  configured and registered full-suite entry points, and the missing-suite blocker.
- [x] 4.8.1 Add the shared config validator for Formation version 1
  `[workflow]` and test source positions and typed policy resolution.
- [ ] 4.12 Verify operator and coordinator Member attribution and the
  visible deferred Delivery and notice when no guaranteed route exists.

Task 4.5, covering CLI and Herdr language independence and rejection of
repository presentation preferences, moved to
[localized workflow task 1.1](../localize-formation-workflow/tasks.md#1-extend-localized-workflow-surfaces).

## Deferred after v0.0.2

- [ ] 4.5a (Web UI) Test that the Web UI keeps presentation, communication,
  and artifact language independent.
- [ ] 4.9a (Web UI) Exercise browser-language fallback.

The repository shipping policy follow-up is closed under
[ADR 0014](../../../docs/adr/0014-keep-checks-and-shipping-outside-core.md).
The resolver, validation, and explanation coverage stays here.
