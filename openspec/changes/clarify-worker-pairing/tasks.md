# Tasks

## 1. Label pairing results and explain the next action

- [ ] 1.1 Add localized Node ID and pairing-input labels to Worker pairing
  stdout, keeping the secret alone on the following line. Verify the
  result with a PTY fixture in English and Japanese, and verify that
  JSON/nonterminal stdout still rejects before grant issuance.
- [ ] 1.2 Write secret-free join guidance to stderr using the validated
  origin as one shell argument. Verify origin/port preservation, redirected
  stderr, absence of both credentials from guidance, and output-failure
  classification without automatic grant replay.
- [ ] 1.3 Update pairing help and the enrollment examples in
  `docs/getting-started.md` and `docs/conventions/cli.md`. Verify the examples
  match the labeled result and never tell users to copy by line number or
  put a secret in argv.

## 2. Add hidden terminal input only to join

- [ ] 2.1 Add the join-specific stdin-terminal branch and stderr prompt
  through the existing localization boundary. Verify a terminal input
  primitive supports selected stdin and restoration; add any dependency
  under existing workspace rules. Use PTY tests to verify Enter completes
  hidden input, both display languages, redirected stdout, and JSON mode
  without prose prompts. Verify pairing/revoke keep their existing reader.
- [ ] 2.2 Handle cancellation and terminal setup/read failures with typed
  classification. Verify echo restoration after success, cancellation,
  and handled errors; no visible-input fallback, enrollment request, or
  secret-bearing diagnostic on failure. Preserve endpoint and timing
  validation before credential input in the existing smoke cases.
- [ ] 2.3 Preserve the existing pipe/file reader and add focused regression
  cases for LF, CRLF, EOF without newline, empty input, whitespace, size
  boundaries around the 4097-byte read cap, multiple lines, and a pipe
  remaining open after the first line. Verify no prompt, controlling
  terminal access, or changed credential-store behavior.
- [ ] 2.4 Update join help and both enrollment guides to describe hidden
  terminal entry, unchanged redirected input, and JSON prompt suppression.
  Verify examples against the implemented CLI and selected-language help.

## 3. Verify the complete enrollment interaction

- [ ] 3.1 Exercise pairing followed by terminal and piped join with the
  existing enrollment fixture. Verify protected credential persistence,
  rejection without replacing prior credentials, and existing TLS,
  expiry, reuse, scope, and revocation coverage. Report runtime checks
  actually executed and platform coverage; do not label inspected tests
  as passing.
- [ ] 3.2 Run `mise run check` and
  `mise exec -- .config/openspec-ci validate --all --strict` from the
  checkout root. Record outcomes and review the final diff for accidental
  protocol, storage, Operator-token, or private-network proposal changes.

## Workflow follow-up

- Keep this draft unimplemented until the proposal is reviewed.
- Before archive, ensure `connect-workers-to-server` has established the
  `worker-connection` base, then verify these additive requirements retain
  the existing enrollment/reconnect contract.
