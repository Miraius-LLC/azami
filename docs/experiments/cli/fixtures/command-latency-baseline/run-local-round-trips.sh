#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
    printf 'Usage: sh run-local-round-trips.sh CLI OUTPUT\n' >&2
    exit 2
fi
cli=$1 output=$2
mkdir "$output"
export AZAMI_WAIT_PHASE_PROBE=1 AZAMI_SEAT_PHASE_PROBE=1

printf 'case\tsample\tconnections\trpcs\therdr_subscribe\therdr_snapshot\therdr_other\tlaunchctl\tmanaged_status\tcodex_help\n' > "$output/local.tsv"
sample() {
    label=$1 index=$2
    shift 2
    "$cli" --lang en "$@" > /dev/null 2> "$output/stderr.private"
    awk -F '\t' -v label="$label" -v sample="$index" '
        /^WAIT_PHASE connection / {connection++}
        /^WAIT_PHASE rpc / {rpc++}
        $1=="SEAT_PHASE" && $2=="events.subscribe" {subscribes++}
        $1=="SEAT_PHASE" && $2=="session.snapshot" {snapshots++}
        $1=="SEAT_PHASE" && ($2=="pane.get" || $2=="pane.process_info" || $2=="other_herdr_request") {other++}
        /^WAIT_PHASE mark launchctl_call / {launchctl++}
        /^WAIT_PHASE mark managed_status_call / {managed++}
        /^ROUND_LOCAL codex_queue_help$/ {codex++}
        END {printf "%s\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\n",
            label,sample,connection,rpc,subscribes,snapshots,other,launchctl,managed,codex}
    ' "$output/stderr.private" >> "$output/local.tsv"
}

for index in 0 1 2; do
    sample worker-status "$index" worker status --json
    sample version "$index" --version
    sample root-help "$index" help
    sample config-explain "$index" config explain --json
    sample skills-status "$index" skills status --json
    sample skills-show "$index" skills show member
done
