#!/bin/sh
set -eu

push_refs=$(cat)
branch_update=false
while read -r _local_ref object remote_ref _remote_object; do
    case "$object" in
        *[!0]*) ;;
        *) continue ;;
    esac

    case "$remote_ref" in
        refs/tags/v*)
            mise exec -- cargo run --quiet --locked --package xtask -- \
                check-release-version "${remote_ref#refs/tags/}" "$object" </dev/null
            ;;
        refs/heads/*) branch_update=true ;;
    esac
done <<EOF
$push_refs
EOF

if [ "$branch_update" = true ]; then
    if printf '%s\n' "$push_refs" | sh .config/lefthook/check-record-only.sh; then
        printf '%s\n' 'Workspace check skipped for a record-only push.'
    else
        exec mise run check:shared
    fi
fi
