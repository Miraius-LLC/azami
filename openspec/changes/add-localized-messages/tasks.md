# Tasks

## 1. Shared messages and preference resolution

- [ ] 1.1 Add `packages/i18n` and embed the shared Fluent resources. Reject
  missing or duplicate message IDs, missing translations, invalid Fluent,
  and inconsistent variable names across locales. Test value insertion,
  reordered variables, and English and Japanese plural selectors.
- [ ] 1.2 Implement client-side preference selection using `sys-locale`.
  Test the explicit precedence, empty inputs and normalization, Linux
  `LANGUAGE` and POSIX ordering, macOS preference ordering, and English
  fallback when no OS preference matches.
- [ ] 1.3 Read the user `lang` key from the existing user config location.
  Verify the default and absolute XDG paths and reject `lang` in system
  and project files. Test missing config falling through to the OS and
  unreadable or invalid config selecting English for successful help and
  version. Test server startup with valid `lang` and its existing failure
  report for invalid operational configuration.
- [ ] 1.4 Expose the locale and catalog rendering API under semantic
  versioning. Document the optional presentation library in ADR 0006.
  Exercise an external plugin-style catalog in both languages and verify
  independent keys.
- [ ] 1.5 Update ADR 0002 and the xtask dependency rules to allow client
  rendering edges and reject direct or transitive server dependencies on
  `azami-i18n`. Exercise an allowed client edge and rejected server paths.

## 2. CLI and Herdr presentation

- [ ] 2.1 Add a leading `--lang` prefix and `AZAMI_LANG` support. Apply
  localized metadata to the derived clap tree before full parsing. Test
  top-level and nested help, missing and repeated values, misplaced
  options, and the argument terminator. Document the precedence and syntax.
- [ ] 2.2 Render the Herdr Formation picker's labels, prompts, and feedback
  in the CLI invoked by the Herdr UI manifest. Test both languages and verify
  that the selected Formation identity and user-authored text stay intact.
- [ ] 2.3 Update the CLI conventions and the `Actionable failure reports`
  requirement introduced by `define-cli-failures`. Define parity as the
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

## Future Web UI

- Enable Topcoat's Fluent loading in the Web UI and read the shared
  resources directly. Verify standalone source packaging and run the
  Topcoat checker for Web messages. Keep coverage of CLI-only keys in
  the shared catalog tests.
- Verify request-local rendering from `Accept-Language` in Japanese and
  English against one API server, including missing and unsupported
  preferences. Keep English machine output. Verify cacheable responses
  vary by the browser's language header.

## Future external plugin presentation

- Carry the resolved locale in the host's versioned presentation request.
  Verify a Japanese host override reaches the plugin, and that older hosts
  and plugins continue to exchange compatible responses.
