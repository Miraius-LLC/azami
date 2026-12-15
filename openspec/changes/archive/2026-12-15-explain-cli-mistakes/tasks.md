# Tasks

## 1. Reconcile prerequisites

- [x] 1.1 Reconcile the implementation with the available command tree, centralize command-dependent repair text using clap metadata, and omit unavailable member current guidance; preserve no implicit discovery or retry.
- [x] 1.2 Confirm the cli-failures base is integrated before applying this additive delta; verify strict specification validation and review archive ordering.

## 2. Parser diagnostics and shared presentation

- [x] 2.1 Add typed safe parse details, only the reason/arguments/input_position JSON contract and prioritized, deduplicated next commands; verify existing envelope fields, codes, exits and retry safety remain stable with focused output tests covering types, omissions, complete JSON examples and first-command ordering and document the fields in CLI conventions.
- [x] 2.2 Map missing arguments, unknown options/commands and malformed values to canonical metadata, positions, safe clap-provided candidates (no independent search) and relevant help; verify cases 1–7 in Japanese, English and JSON, including no-candidate and nested-command cases, and document complete English/Japanese repair examples.
- [x] 2.3 Add the fixed equals-syntax guidance for possible hyphen-leading values; verify the rejected separated form and accepted equals form using parser-only tests that execute no mutation, cover `--acceptance --touching` and `--acceptance --help` without consuming the next option, and document why quoting alone is insufficient. Retain equals syntax rather than enabling allow_hyphen_values, as established by the standalone prototype.
- [x] 2.4 Verify supplied sentinel secrets, IDs, paths and control characters never appear in terminal output, JSON or diagnostic logs; cover parser contexts and fallback paths in focused regression tests.

## 3. Credential and Member guidance

- [x] 3.1 Preserve local credential absence versus remote rejection in typed failures and localized text; verify distinct reasons with unchanged public codes/exits for cases 12 and 15 and a mocked remote rejection, and document the recovery routes.
- [x] 3.2 Add opaque structured details for definitive Member binding rejection, preserving available Worker help without advertising unavailable member current; verify cases 10 and 11 remain indistinguishable, rendering makes no IPC/network calls, and uncertain outcomes are unchanged. Document ownership alongside identity guidance.

## 4. Integration verification

- [x] 4.1 Recheck the 15-case coverage table against canonical commands in all three output modes using parser-only or disposable read-only fixtures; verify case 9 remains unchanged, page-size zero remains valid, and cases 13–14 belong to their prerequisite proposals and no live Run mutation occurs.
- [x] 4.2 Run strict OpenSpec validation, git diff --check and the required workspace check for the implementation; record actual failures/skips and review the diff for changes outside diagnostic scope.

## 5. Pairing input and unseated reads

- [x] 5.1 Add localized guidance for definitive rejection of a standard-input pairing token and for seat-dependent reads without a seat. Retain public classifications and actor boundaries.
- [x] 5.2 Verify rejected plain tokens and references, terminal and JSON guidance, and command-specific Operator alternatives without touching live credentials or seats.
- [x] 5.3 Verify hidden terminal input and restoration after completion and interruption, and check the required selectors for Operator read guidance.
