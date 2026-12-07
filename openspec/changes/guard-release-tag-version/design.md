# Design

## Context

Lefthook runs workspace checks before a push. Git supplies each proposed
update on standard input, including the destination ref and the local object
ID. A tag-only push can contain the same commit as a branch already on the
remote.

## Goals / Non-Goals

Keep the existing shared check for branch updates and validate release tags
against the committed Cargo version files. Publishing releases and choosing the
next version are outside this change.

## Decisions

Use a Lefthook pre-push script with standard input enabled so it receives
tag-only updates. The script routes release tags to the version check and runs
the shared workspace check once if the push includes a branch update.

The version check peels annotated tags to commits and parses the Cargo files
from that commit. The destination tag names the requested release, including
when the push maps the source ref to a different name. Comparing the committed
versions makes the result independent of the checkout and permits any matching
release version.

## Risks / Trade-offs

The first tag check can build the small `xtask` binary. It runs outside the
shared check queue. A mismatch names the version file so the releaser can
correct the version before pushing again.
