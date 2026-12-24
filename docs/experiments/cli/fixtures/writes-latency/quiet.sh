#!/bin/sh
set -eu
log=$1
shift
probe() {
    count=$(ps -axo comm= | awk '/\/(cargo|cargo-nextest|rustc|nextest|sccache)$/ { count++ } END { print count+0 }')
    printf '%s\t%s\t%s\n' "$(date -u +%FT%TZ)" "$count" \
        "$(uptime | sed 's/.*load averages: *//;s/,//g')"
    [ "$count" -eq 0 ]
}
probe > "$log" || exit 75
(
    while :; do
        probe >> "$log" || :
        sleep 1
    done
) &
monitor=$!
trap 'kill "$monitor" 2>/dev/null || :' EXIT
status=0
"$@" || status=$?
kill "$monitor" 2>/dev/null || :
wait "$monitor" 2>/dev/null || :
probe >> "$log" || :
awk -F '\t' '$2 != 0 {bad=1} END {exit bad}' "$log" || exit 75
exit "$status"
