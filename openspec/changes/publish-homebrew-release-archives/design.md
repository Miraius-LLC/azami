## Decisions

- Call the Homebrew workflow from the cargo-dist publish phase after GitHub
  Release hosting succeeds. Limit the update to stable tags in the Azami
  repository and require the tap and checksum downloads to be public.
- Compare the published release asset digests with the corresponding
  checksum files before rendering the formula. The formula installs the
  binary for the supported host and supplies the checksum to Homebrew.
- Use a tap-scoped workflow credential for the update. Permit the first
  migration from a source formula at the same version. Skip equal archive
  versions and never replace a newer formula. A concurrent update can
  fail the non-force push and is checked again when the failed job reruns.

## Trade-offs

A failed tap update can leave the GitHub Release available before Homebrew
offers that version. Maintainers can rerun the failed job against the
published artifacts.
