#!/bin/sh
set -eu

if [ "$#" -ne 4 ]; then
    printf 'Usage: sh run-formation-transport.sh CLI TEAM FIXTURE OUTPUT\n' >&2
    exit 2
fi
cli=$1 team=$2 fixture=$3 output=$4
mkdir "$output"
export AZAMI_WAIT_PHASE_PROBE=1

printf 'case\tindex\texit\tconnections\trpcs\tprepare\texecute\n' > "$output/transport.tsv"
live() {
    label=$1 index=$2
    shift 2
    status=0
    "$cli" --lang en --json "$@" > /dev/null 2> "$output/last-live.private" || status=$?
    awk -v label="$label" -v sample="$index" -v status="$status" '
        $1 == "WAIT_PHASE" && $2 == "connection" { connection++ }
        $1 == "WAIT_PHASE" && $2 == "rpc" { rpc++ }
        $1 == "WAIT_PHASE" && $2 == "rpc" && $3 == "PrepareFormationEntry" { prepare++ }
        $1 == "WAIT_PHASE" && $2 == "rpc" && $3 == "ExecuteFormationEntry" { execute++ }
        END { printf "%s\t%d\t%d\t%d\t%d\t%d\t%d\n", label, sample, status, connection, rpc, prepare, execute }
    ' "$output/last-live.private" >> "$output/transport.tsv"
}

index=0
while [ "$index" -lt 3 ]; do
    live team-show "$index" team show --team "$team"
    live team-list "$index" team list
    live member-list "$index" member list --team "$team"
    live pane-list "$index" pane list
    live task-list "$index" task list --team "$team"
    live message-list "$index" message list --sent --team "$team"
    AZAMI_LATENCY_CLI="$cli" AZAMI_LATENCY_ROUNDS=0 AZAMI_LATENCY_TRANSPORT_INDEX="$index" \
        "$fixture" worker_connection::coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes \
        --exact --nocapture > "$output/fixture-$index.private" 2>&1
    awk -F '\t' 'NF==7 && $1 ~ /^isolated-[a-z-]+$/ && $2 ~ /^[0-9]+$/ && $3 ~ /^[0-9]+$/ &&
        $4 ~ /^[0-9]+$/ && $5 ~ /^[0-9]+$/ && $6 ~ /^[0-9]+$/ && $7 ~ /^[0-9]+$/' \
        "$output/fixture-$index.private" >> "$output/transport.tsv"
    index=$((index + 1))
done
