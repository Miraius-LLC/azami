#!/bin/sh
set -u
if [ "$#" -ne 4 ]; then
    printf 'Usage: sh run-window.sh CLI ROOT START_HHMM END_HHMM\n' >&2
    exit 2
fi
cli=$1 root=$2 start=$3 end=$4
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
stamp=$(date +%H%M)
[ "$stamp" -ge "$start" ] && [ "$stamp" -lt "$end" ] || exit 75
date -Iseconds > "$root/window-start.txt"
uptime | awk -F 'load average[s]?:' '{print $2}' >> "$root/window-start.txt"
status=0
step() {
    name=$1; shift
    "$@"
    code=$?
    printf '%s\t%s\n' "$name" "$code" >> "$root/window-exit.tsv"
    if [ "$code" -ne 0 ]; then status=1; fi
}
builds() {
    ps -axo comm= | awk -F / '$NF ~ /^(cargo|cargo-nextest|nextest|rustc)$/ {n++} END {print n+0}'
}
builds >> "$root/window-start.txt"
if [ "$(tail -n 1 "$root/window-start.txt")" -ne 0 ]; then exit 76; fi
step live env AZAMI_SURVEY_ROUNDS=20 bun "$fixture/run.ts" live "$cli" "$root/live.tsv"
step team /usr/bin/nc -d -w 30 -U "$root/team-go.sock" > "$root/team-gate.txt"
step local env AZAMI_SURVEY_ROUNDS=20 AZAMI_SURVEY_HOME="$root/quiet-home" bun "$fixture/run.ts" local "$cli" "$root/local.tsv"
step admin /usr/bin/nc -d -w 30 -U "$root/admin-timed-go.sock" > "$root/admin-gate.txt"
step request env AZAMI_SURVEY_ROUNDS=20 bun "$fixture/request.ts" "$cli" "$root" "$root/request.tsv" "$fixture/request.exp"
step service-component env AZAMI_SURVEY_ROUNDS=20 bun "$fixture/run.ts" service-component /bin/launchctl "$root/service-component.tsv"
step plan psql "$(cat "$root/database")" -X -v origin=https://127.0.0.1:49871 -f "$fixture/plans.sql" > "$root/sql.private"
date -Iseconds > "$root/window-end.txt"
uptime | awk -F 'load average[s]?:' '{print $2}' >> "$root/window-end.txt"
builds >> "$root/window-end.txt"
exit "$status"
