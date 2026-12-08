# Tasks

The locale resolver and catalog can be developed independently. Before
integrating client configuration, implement the display preference API
and language policy schema from `add-shared-config` in `azami-config`.
Then wire the shared lookup into the CLI and picker and verify the
repository-policy scenarios.

## 1. Shared messages and preference resolution

- [x] 1.1a Add `packages/i18n` with generic keys, named scalar values,
  and rendering from caller-supplied Fluent resources. Reject invalid
  syntax and duplicate entries at load time. Test missing messages and
  values, interpolation, and English and Japanese plural selectors.
- [ ] 1.1b Keep the shared Fluent files in `locales/` and embed them
  from the CLI and Worker. Validate required IDs, translation coverage,
  and matching variable names across locales.
- [x] 1.2 Implement client-side preference selection using `sys-locale`.
  Test explicit precedence, blank and unsupported inputs, and English
  fallback. Verify Linux `LANGUAGE` and POSIX ordering in a child process
  and test ordered preferences such as those returned by macOS.
- [x] 1.2a Expose the selected language and its source for configuration
  explanations. Share the resolver with the language-only API. Test
  supported explicit and OS values separately from English fallback.
- [x] 1.3 Consume the display preference through `azami-config`.
  Test an absent preference falling through to the OS and a failed
  preference lookup selecting English for successful help and version.
  Verify command-specific operational configuration errors still use
  the existing failure contract.
- [x] 1.4 Document the optional release-tagged Cargo Git dependency for
  standalone Rust plugins in ADR 0002 and ADR 0006. Keep the existing
  bundled plugin dependency rule and the JSON wire contract. Verify an
  out-of-workspace fixture can consume the release source without a
  registry package and render its own catalog in both languages.
  Exercise a feature with no Formation types.
- [x] 1.5a Update xtask to permit CLI, Worker, and future Web dependency
  edges to `azami-i18n`. Test that `azami-i18n` cannot reach Formation
  or Herdr and that the API server cannot reach `azami-i18n` transitively.
- [x] 1.5b Document the localization dependency rules in ADR 0002.
- [ ] 1.6 Verify the integration with `add-shared-config`: use
  the resolved `language.communication` and `language.artifact` policies.
  Test two display languages with the same resolved policy and verify
  that both renderers preserve stored text.

## 2. CLI and Herdr presentation

- [ ] 2.1 Add a leading `--lang` prefix and `AZAMI_LANG` support. Apply
  localized metadata to the derived clap tree before full parsing. Test
  top-level and nested help, blank overrides, missing and repeated values, misplaced
  options, and the argument terminator. Verify a misplaced language flag
  produces a usage error without selecting its language, including
  when it follows another root option. Document precedence, syntax, and
  English fallback when the user configuration cannot be read.
- [ ] 2.2 Render the Herdr Formation picker's labels, prompts, and feedback
  in the CLI invoked by the Herdr UI manifest. Test both languages and verify
  that the selected Formation identity and user-authored text stay intact.
- [ ] 2.3 Update the CLI conventions and the `Actionable failure reports`
  requirement introduced by `define-cli-failures` before merging or
  archiving the localized capability. Define parity as the
  same message identity and arguments in both renderings. Compare code, retry
  safety, next commands, stream routing, and exit status across languages.
  Verify that `--json` and logs use canonical English output, and that
  formatting adds no directional marks to literal values.

## 3. Server errors

- [ ] 3.1 Send the stable error code and approved named values in server
  error details. Regenerate protocol code for the schema change and
  verify compatibility. Exercise a locale-independent error payload
  containing no localized prose or sensitive data.
- [ ] 3.2 Render the same server error facts in English and Japanese on
  clients using one server. Test an unknown code and a known code with
  missing or incompatible values. Verify the generic localized diagnostic
  retains the original code.

## 4. Worker guidance and measurement

- [ ] 4.1 Exercise rendering with fixtures for Run language from
  `extend-run-lifecycle` and Delivery keys and arguments from
  `add-message-delivery`. Wire these inputs when the respective changes
  provide their contracts. Test Japanese and
  English guidance, a repository policy change after Run start, and the
  order of guidance, verbatim body with original line endings, and token.
  Verify that the client localizes a recorded deferral without changing
  its facts. Native route and notification acceptance belong to
  `add-message-delivery`.
  Verify English guidance with a historical Run fixture that lacks a
  communication tag and with a valid but unsupported recorded tag.
  Keep compatibility fixtures for previously recorded keys and argument
  contracts. Verify structured deferral without handoff for an
  undecodable representation, an unknown key, a missing required
  argument, and an incompatible argument type. Exercise display of the recorded operator and coordinator
  Member actors once the lifecycle events expose that provenance.
- [ ] 4.2 Record CLI help and Worker guidance latency with the paired
  fixtures and budgets in the design. Verify output parity and record
  Worker retired instructions per envelope, elapsed p50, p95, and p99,
  A/A variation, sample counts, and the decision under `docs/experiments/`.

## Future Web UI

- Enable Topcoat's Fluent loading in the Web UI and read the shared
  resources directly. Verify standalone source packaging and run the
  Topcoat checker for Web messages. Keep coverage of CLI-only keys in
  the shared catalog tests.
- Verify explicit viewer preference takes precedence over browser
  languages. Verify request-local rendering from `Accept-Language` in Japanese and
  English against one API server, including missing and unsupported
  preferences. Keep English machine output. Verify cacheable responses
  vary by the browser's language header.

## Future external plugin presentation

- Carry the resolved locale in the host's versioned presentation request.
  Verify a Japanese host override reaches the plugin, and that older hosts
  and plugins continue to exchange compatible responses.
