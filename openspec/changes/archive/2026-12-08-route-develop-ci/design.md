# Design

## Workflow ownership

`ci-develop.yml` starts two parallel jobs. The common job checks documentation
and scans Git history. The second calls `ci.yml`, which owns the Rust and
PostgreSQL job and its caches. A direct push to `main` starts `ci.yml` once.
Platform coverage keeps its own invocation path.

## Check inputs

On a push to `develop`, the documentation checker validates tracked files.
On a pull request, it checks the range from the merge base to the head
commit. Full checkout history provides the merge base and the refs used
by the secret scan. The documentation profile uses public repository
conventions. The secret scanner runs a pinned release with a verified
checksum and redacts findings in its output.

## Permissions

Use the `pull_request` event with read-only repository permissions.
Public downloads and the local reusable workflow allow the checks to run
without repository secrets. Checkout does not retain credentials.
