# Tasks

## 1. Reconcile prerequisites

- [ ] 1.1 Confirm canonical Task/noun commands and member current are available, and reconcile the identity ownership exceptions listed in design.md; verify both proposals retain no implicit discovery or retry and have no contradictory message-preservation or append-first ordering rules; member current must precede existing configuration help.
- [ ] 1.2 Confirm the cli-failures base is integrated before applying this additive delta; verify strict specification validation and review archive ordering.

## 2. Parser diagnostics and shared presentation

- [ ] 2.1 Add typed safe parse details, only the reason/arguments/input_position JSON contract and prioritized, deduplicated next commands; verify existing envelope fields, codes, exits and retry safety remain stable with focused output tests covering types, omissions, complete JSON examples and first-command ordering and document the fields in CLI conventions.
- [ ] 2.2 Map missing arguments, unknown options/commands and malformed values to canonical metadata, positions, safe clap-provided candidates (no independent search) and relevant help; verify cases 1–7 in Japanese, English and JSON, including no-candidate and nested-command cases, and document complete English/Japanese repair examples.
- [ ] 2.3 Add the fixed equals-syntax guidance for possible hyphen-leading values; verify the rejected separated form and accepted equals form using parser-only tests that execute no mutation, cover `--acceptance --touching` and `--acceptance --help` without consuming the next option, and document why quoting alone is insufficient. Retain equals syntax rather than enabling allow_hyphen_values, as established by the standalone prototype.
- [ ] 2.4 Verify supplied sentinel secrets, IDs, paths and control characters never appear in terminal output, JSON or diagnostic logs; cover parser contexts and fallback paths in focused regression tests.

## 3. Credential and Member guidance

- [ ] 3.1 Preserve local credential absence versus remote rejection in typed failures and localized text; verify distinct reasons with unchanged public codes/exits for cases 12 and 15 and a mocked remote rejection, and document the recovery routes.
- [ ] 3.2 Add member current once for definitive Member binding rejection; verify cases 10 and 11 remain indistinguishable, rendering makes no IPC/network calls, and uncertain outcomes are unchanged. Document ownership alongside identity guidance.

## 4. Integration verification

- [ ] 4.1 Recheck the 15-case coverage table against canonical commands in all three output modes using parser-only or disposable read-only fixtures; verify case 9 remains unchanged, page-size zero remains valid, and cases 13–14 belong to their prerequisite proposals and no live Run mutation occurs.
- [ ] 4.2 Run strict OpenSpec validation, git diff --check and the required workspace check for the implementation; record actual failures/skips and review the diff for changes outside diagnostic scope.
