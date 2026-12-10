# Tasks

The locale resolver and catalog are shared by the CLI and Worker's
catalog fixtures. The workflow follow-up tracks host and protocol wiring.

## 1. Shared messages and preference resolution

- [x] 1.1a Add `packages/i18n` with generic keys, named scalar values,
  and rendering from caller-supplied Fluent resources. Reject invalid
  syntax and duplicate entries at load time. Test missing messages and
  values, interpolation, and English and Japanese plural selectors.
- [x] 1.1b Keep the shared Fluent files in `locales/` and embed them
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
## 2. CLI and Herdr presentation

- [x] 2.1 Add a leading `--lang` prefix and `AZAMI_LANG` support. Apply
  localized metadata to the derived clap tree before full parsing. Test
  top-level and nested help, blank overrides, missing and repeated values, misplaced
  options, and the argument terminator. Verify a misplaced language flag
  produces a usage error without selecting its language, including
  when it follows another root option. Document precedence, syntax, and
  English fallback when the user configuration cannot be read.
- [x] 2.3.1 Exercise localized CLI failure output from the same failure
  value, with stable code, retry safety, next command, and exit status.
  Keep JSON diagnostic text in English. See
  [failure report tests](../../../apps/cli/tests/failure_reports.rs) and
  [shared renderer tests](../../../apps/cli/src/failure/tests.rs).

## 4. Worker catalog

- [x] 4.1.1 Exercise the embedded Worker guidance catalog in English and
  Japanese with a named value in a
  [Worker fixture](../../../apps/worker/src/catalog.rs). The recorded
  guidance envelope and live handoff are separate from this fixture.

## Deferred after v0.0.2

Tasks 1.6, 2.2, the remaining part of 2.3, 3.1–3.2, and the remaining
part of 4.1 moved to
[workflow localization](../localize-formation-workflow/tasks.md).
The API server keeps typed error codes and does not render CLI messages.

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
  preferences. Translate server facts in the request's language even
  when the API server uses a different locale. Keep English machine
  output. Verify cacheable responses vary by the browser's language header.

## Future external plugin presentation

- Carry the resolved locale in the host's versioned presentation request.
  Verify a Japanese host override reaches the plugin, and that older hosts
  and plugins continue to exchange compatible responses.
