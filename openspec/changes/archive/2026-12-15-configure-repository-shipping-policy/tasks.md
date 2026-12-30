Remove `skip_specs` from `.openspec.yaml` when adding the spec delta.

## 1. Wire Formation policy inputs

- [ ] 1.1 Recognize the optional version 1 `[workflow]` table in the pure
  parser. Preserve the table and source positions for host validation via
  the existing config-side parser. Accept omission and preserve ordinary
  unknown-key and malformed-definition diagnostics. Permit the workflow
  language, guidance, shipping, and check sections, but reject nested
  Formation references, repository review overrides, locks, secrets,
  and invalid fields with English line and column diagnostics before
  creating a Run. Preserve the dependency boundary between the two crates.
  See the [shared configuration contract](../2026-12-30-add-shared-config/tasks.md#4-repository-policy).
- [ ] 1.2 Validate the optional root `shipper` against declared Role IDs
  with a located diagnostic, preserve omission, and allow a valid `shipper`
  alongside `[workflow]`. Record `shipper_role_declared` atomically at Run
  start and restore the declared Role on replay. Keep host workflow
  validation before Run creation. Add the Shipper declaration and
  replay requirements to this change's spec delta.
  Manual Integration owns handoff eligibility and the vacant-role or
  coordinator fallback.
- [ ] 1.3 Load the explicitly selected Formation ahead of the repository
  default. Resolve definition and Markdown references at the selected
  repository revision, confined to regular files under the Git root,
  rejecting absolute paths, traversal, symlinks, missing files, and
  unknown Roles. At Run start record effective policy and its source
  revision. Send common then Role guidance at seating, common rules with
  each Assignment without changing its body, and pinned Role guidance to
  replacement Members. Preserve authorization and the rule that absent
  optional guidance contributes nothing. Update ADR 0002 and dependency
  checks with any host edges this work introduces. Define the Formation
  reference and scoped guidance requirements in this change's spec delta.

## 2. Enforce repository and deployment policy

- [ ] 2.1 Apply global and server defaults, repository overrides, typed
  Formation overrides, and permitted invocation precedence. Pin Candidate
  evaluation to the Integration base and record the revision and chosen
  file with the evidence. A Candidate cannot change its own policy.
  Keep missing, duplicate, unsupported-version, and credential-bearing
  file cases in integration coverage. Follow [policy resolution by owning section](../2026-12-30-add-shared-config/specs/shared-config/spec.md#requirement-resolve-policy-by-owning-section)
  and define Candidate policy pinning in this change's spec delta.
- [ ] 2.2 Apply server-deployment and local-user locks in their own
  contexts. Use an inherited value when the lock supplies none. Reject
  weakened review or check requirements and selector replacements that
  cannot establish preservation. Keep locked check and winning value
  provenance separate. Verify the version 1 registry end to end, including
  declared defaults, types, option source identifiers, and ignored
  unregistered inputs. Define permission-sensitive overrides and
  rejected review or check downgrades in this change's spec delta.
- [ ] 2.3 Evaluate change-type review requirements from the pinned
  repository file alone. Preserve required independent review for mixed
  change types, require it for any unclassified change, and refer the
  exception to the coordinator. Neither invocation nor coordinator
  declarations can waive the requirement. Apply selector or rules as a
  single policy, use the effective full suite when unconfigured or
  unclassified, and block when no required entry point exists. Pass
  selectors the fixed range and ignore the old `.azami/verify.toml` path.
- [ ] 2.4 Supply the resolved policy and lock evidence to manual
  Integration for coordinator or policy-qualified acceptance and Shipper
  handoff. Verify that opting in never grants push authorization, weakens
  review or verification, or performs Git writes. The policy must respect
  deployment and local locks. The acceptance event and handoff remain with [manual Integration](../2026-12-15-record-manual-integration/tasks.md).
- [ ] 2.5 Verify server-side check defaults and their provenance, the
  effective registered full-suite fallback, and that Worker deployment
  timing remains scoped to its existing validation. Remote user settings
  do not provide server defaults.

The [shared config resolver](../../../../packages/config/src/resolve.rs)
and [Formation workflow fixtures](../../../../packages/config/tests/formation_workflow.rs)
cover typed input resolution and configuration-side validation.
[Verification fixtures](../../../../packages/config/tests/verification.rs)
cover the existing selection and full-suite fallback. Exercise host and
command entry points when connecting these building blocks.
