Remove `skip_specs` from `.openspec.yaml` when adding the spec delta.

## 1. Extend localized workflow surfaces

- [ ] 1.1 Exercise two personal presentation languages against the same
  resolved repository communication and artifact policy. Preserve
  canonical agent and Formation names, user text, recorded facts,
  actor kind, and identity. Use the existing typed configuration
  precedence. Check the independence of presentation, communication,
  and artifact language in both CLI and Herdr tests. Verify that
  repository policy rejects a presentation-language key.
  Sources: `add-localized-messages` 1.6, the two-language portion of
  `add-message-delivery` 3.2, and
  [shared config task 4.5](../add-shared-config/tasks.md#4-repository-policy).
- [ ] 1.2 Wire picker labels, prompts and feedback through the CLI
  catalog. Test both languages and preserve selected Formation
  identity and user-authored inputs. Compare terminal message identity
  and arguments, failure code, retry guidance, next commands, streams,
  and exit status. JSON and logs stay canonical English. Keep literal
  values free of formatting-added directional marks. Once parity is
  verified, align **Actionable failure reports** and the CLI conventions.
  Sources: `add-localized-messages` 2.2 and remaining 2.3, and the
  picker portion of `add-message-delivery` 3.2.
- [ ] 1.3 Extend server error details with approved, typed named values
  alongside the current stable code. Regenerate bindings and verify
  old/new compatibility. Keep transport status stable, with no
  localized server prose, secrets, or raw driver errors. Client
  renderers escape values for their surface. Exercise unknown codes
  and missing or incompatible arguments, retaining the original code
  in generic localized output. Sources: `add-localized-messages`
  **3.1 and 3.2** and **Render server errors on the client**.
- [ ] 1.4 Record the Run-start communication tag and persist the
  guidance key and named arguments for seating notices and shared
  Assignment instructions. Keep new event kinds at `schema_version: 1`
  and test data readable across upgrades. After reconnect, replay the
  original facts. Render with the Run tag even if repository policy
  changes, using English for an absent historical tag or an unsupported
  valid tag. Preserve original body and line endings, place guidance
  before the body, and keep the correlation frame at the end and out
  of the stored body. Exercise both native routes. Sources:
  `add-localized-messages` 4.1 and `add-message-delivery` 3.2 and
  **Record Member guidance with the Delivery**.
- [ ] 1.5 Keep recorded guidance keys and argument names/types readable
  for the lifetime of their Delivery records. Use a new key for an
  incompatible argument contract. On undecodable data, an unknown
  key, a missing argument, or the wrong type, record a typed deferral
  before any adapter input and retain the original body and guidance.
  Verify both client languages render the same underlying facts and
  actor provenance. Sources: remaining `add-localized-messages` 4.1,
  `add-message-delivery` 3.2, and **Preserve persisted guidance contracts**.

Existing evidence includes the [Worker catalog fixture](../../../apps/worker/src/catalog.rs),
[CLI failure report fixtures](../../../apps/cli/tests/failure_reports.rs),
and the [native Delivery envelope contract](../add-message-delivery/specs/message-delivery/spec.md#requirement-preserve-the-outbound-text-envelope).
These are inputs to the compatibility and live-wiring checks above.
