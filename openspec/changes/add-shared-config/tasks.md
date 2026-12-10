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
- [ ] 2.2.2 Connect the localized CLI and picker to the display preference
  lookup. Exercise help, version, English fallback, and OS locale selection.
- [x] 2.3 Read the versioned server user layer and preserve the existing
  unversioned user format, other server layers, and container port behavior.
  Test explicit deployment selection without working-directory discovery,
  repository policy isolation, and the v0.0.1 migration.
- [x] 2.4.1 Register the config crate in the xtask dependency rules and test
  that config introduces no dependency on Formation or Herdr.
- [x] 2.4.2 Allow the server's config dependency in ADR 0002 and xtask.
- [ ] 2.4.3 Extend ADR 0002 and xtask when adding the remaining
  host-to-config edges.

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
- [ ] 4.2 Accept the same policy sections in global user and server defaults, apply
  repository overrides and keep
  candidate decisions pinned to the integration base.
- [ ] 4.3 Test missing, duplicate, unsupported-version and secret-bearing
  files, scoped overrides, mixed change types, full-suite fallback, and
  a candidate that changes its repository policy.
- [ ] 4.4 Resolve the selected Formation and layer its typed policy over
  repository defaults. Verify server and local-user permission locks and invocation precedence.
- [ ] 4.5 Keep presentation, communication, and artifact language independent
  in CLI and Herdr tests. Verify that repository policy rejects a
  presentation-language key.
- [ ] 4.6 Verify repository-confined Formation and Markdown references,
  Role-specific seating, common Assignment guidance, and pinned policy for
  a replacement Member.
- [x] 4.7 Test versioned user policy defaults, selector/rules conflicts,
  configured and registered full-suite entry points, and the missing-suite blocker.
- [x] 4.8.1 Add the shared config validator for Formation version 1
  `[workflow]` and test source positions and typed policy resolution.
- [ ] 4.8.2 Extend the Formation parser to recognize optional `[workflow]`
  and route the original source through the host to the config validator.
  Preserve definition diagnostics and dependency boundaries.
- [ ] 4.9 Verify that opting into automatic shipping cannot grant push
  authorization.
- [ ] 4.10 Implement the version 1 key registry and verify schema acceptance,
  registered consumer defaults, and provenance for global, server, and lock
  sources. Verify that each typed invocation input reports its registered
  identifier and that unregistered flags and variables do not set values.
  Check that locked review and test requirements cannot be weakened.
- [ ] 4.11 Verify repository-only review classification, coordinator
  acceptance, and execution-context lock isolation.
- [ ] 4.12 Verify operator and coordinator Member attribution and the
  visible deferred Delivery and notice when no guaranteed route exists.
- [ ] 4.13 Exercise server deployment check defaults and provenance, the
  effective full-suite fallback, and the Worker deployment timing constraints.

## Deferred after v0.0.2

- [ ] 4.5a (Web UI) Test that the Web UI keeps presentation, communication,
  and artifact language independent.
- [ ] 4.9a (Web UI) Exercise browser-language fallback.
- [ ] 4.11a (Automatic acceptance) Verify automated acceptance with the
  repository policy and deployment lock.
