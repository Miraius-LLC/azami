# Release candidate implementation evidence

Scope: local changes and offline fixtures only. No real Release, workflow dispatch,
public tag, registry write or push was executed. Existing runtime services and
user configuration were not used. The inherited identify-prerelease-builds guard
is the baseline; stable comparator and plugin baseline selection remain unchanged.

## Executed

- xtask suite: 33 unit tests passed, two pre-existing tests ignored; the offline
  candidate integration test and seven release guard tests passed.
- Offline publication adapter suite: nine tests passed. Fixtures replace `gh`
  with a local executable and never access GitHub. Covered new creation, existing
  release no-op, partial uploads, lost create/upload responses, differing digests,
  unknown API state, corrupt checksums/classification/metadata, wrong tag commit,
  moved branch/head SHA and called-checkout mismatch.
- Image gates: RC push exclusion plus dispatch/reusable-call job exclusions checked
  from the workflow source; stable push implementation retained. No image workflow
  or container build was executed.
- dist 0.33.0: generated the overlay locally and verified the full regenerated
  YAML matches. Disposable repository plans for 0.0.3-rc.1, rc.2 and 0.0.3 passed
  the classification check; local workspace manifest/lock versions were changed
  together. A next-dev version was prepared without publishing. No tag was made
  by this rehearsal. The external release resolver was not run: its explicit
  preparation alternative is documented.
- actionlint syntax/expression validation passed with shellcheck disabled.
  The ordinary actionlint run reported five pre-existing shellcheck warnings in
  upstream cargo-dist shell blocks (SC2086/SC2129); those blocks were not repaired
  by weakening generated-workflow equality. The local shell adapters are exercised
  directly by the fixture suite.
- The initial workspace check failed clippy's items_after_test_module rule for the
  new version-parser tests. Moving the test module below production items fixed
  the issue; the final workspace check result is recorded below.

The pinned reusable platform workflow's setup hook is inspected at
[its exact source revision](https://github.com/fujimogn/develop-tools-action/blob/7ce51359bd9e1d0aada850bf83836bf35f2f0608/.github/workflows/platform-check.yml).
It runs the repository setup command before nextest, allowing each called platform
to reject a checkout SHA mismatch. Actual hosted runner execution remains unexecuted.

## Release evidence still required

Fixture success is not public channel or candidate runtime evidence. Real two-platform
archive/attestation installation, Fujii's daily use, public latest/tap invariants,
and candidate-specific SQLite/PostgreSQL upgrade/rollback exercises remain
unexecuted. No in-place RC-to-0.0.2 downgrade is promised without old-reader evidence.
The record template requires backup-only recovery with a stated data-loss cutoff
when compatibility is unknown, and blocks promotion on unexecuted mandatory checks.
The final included storage changes must be reviewed before publication approval.

GitHub assets without a trustworthy digest stop recovery; they are not treated as
missing. Expired workflow artifacts do not authorize replacement with a rebuild.
Stable image behavior is retained rather than claiming new registry immutability.

Final workspace check: `mise run check` exited 0; strict OpenSpec validation
passed all 42 items. `git diff --check` passed. PostgreSQL and release acceptance
checks above remain unexecuted; the full check does not supply that evidence.
