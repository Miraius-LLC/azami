#!/bin/sh
set -eu

if [ "$#" -ne 4 ]; then
    printf 'Usage: sh run-seat-profile.sh CLI TEAM REPORTED_TASK OUTPUT\n' >&2
    exit 2
fi
cli=$1 team=$2 reported=$3 output=$4
mkdir "$output"
export AZAMI_SEAT_PHASE_PROBE=1
printf 'case\tindex\tphase\tns\n' > "$output/live.tsv"
printf 'case\tindex\texit\n' > "$output/status.tsv"
sample() {
    label=$1 round=$2
    shift 2
    status=0
    "$cli" --lang en "$@" --team "$team" --json > /dev/null 2> "$output/diagnostic.private" || status=$?
    printf '%s\t%s\t%s\n' "$label" "$round" "$status" >> "$output/status.tsv"
    awk -F '\t' -v label="$label" -v round="$round" '
        NF == 3 && $1 == "SEAT_PHASE" && $2 ~ /^[a-z_]+([.][a-z_]+)?$/ && $3 ~ /^[0-9]+$/ {
            print label "\t" round "\t" $2 "\t" $3
        }
    ' "$output/diagnostic.private" >> "$output/live.tsv"
}
round=0
while [ "$round" -le 20 ]; do
    sample task-wait "$round" task wait "$reported" --timeout=1
    sample team-show "$round" team show
    sample task-list "$round" task list
    round=$((round + 1))
done
