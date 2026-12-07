#!/usr/bin/env bash
set -euo pipefail

git diff --cached --name-only --diff-filter=ACMRT -z -- |
    while IFS= read -r -d '' path; do
        if git --literal-pathspecs grep --cached -q -I -E -e '^(<<<<<<<|>>>>>>>)' -- "$path"; then
            printf 'Resolve the staged conflict marker in %q and stage the fix.\n' "$path" >&2
            exit 1
        else
            status=$?
            if [[ "$status" -ne 1 ]]; then
                exit "$status"
            fi
        fi
    done
