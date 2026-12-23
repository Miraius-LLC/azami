#!/bin/sh
set -eu
if [ "$#" -ne 6 ]; then
    printf '%s\n' 'Usage: sh run-postgres.sh AZAMI PROBE DOCKER_CONTEXT ROUNDS NEW_OUTPUT_DIRECTORY COHORT' >&2
    exit 2
fi
cli=$1 probe=$2 context=$3 rounds=$4 output=$5 cohort=$6
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
mkdir -m 700 "$output"
docker_local() { docker --context "$context" "$@"; }
container=
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ -n "$container" ]; then docker_local stop "$container" >/dev/null || status=1; fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
container=$(docker_local run --rm --detach --publish 127.0.0.1::5432 \
    --env POSTGRES_PASSWORD=cutover-fixture postgres:19)
deadline=$(($(date +%s) + 30))
until docker_local exec "$container" pg_isready -U postgres >/dev/null 2>&1; do
    [ "$(date +%s)" -lt "$deadline" ] || exit 1
    sleep 1
done
port=$(docker_local port "$container" 5432/tcp | awk -F: '/^127\.0\.0\.1:/{print $2}')
test -n "$port"
docker_local exec "$container" postgres --version > "$output/postgres-version.txt"
grep -q ' 19\.' "$output/postgres-version.txt"
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export AZAMI_TEST_POSTGRES_ADMIN_URL="postgres://postgres:cutover-fixture@127.0.0.1:$port/postgres?sslmode=disable"
export AZAMI_CUTOVER_CLI="$cli" AZAMI_CUTOVER_ROUNDS="$rounds"

record_load() {
    # Keep only the label and the three machine-wide load averages.
    printf '%s\t%s\n' "$1" "$(uptime | sed 's/.*load averages: *//;s/,//g')"
}
sample() {
    name=$1; test=$2; shift 2
    record_load "$name-start" >> "$output/load.tsv"
    status=0
    "$probe" "$test" --exact --nocapture "$@" > "$output/$name.private" 2>&1 || status=$?
    awk -F '\t' '/^case\tindex\t/ || (NF==8 && $2 ~ /^[0-9]+$/ && $3 ~ /^-?[0-9]+$/ && $4 ~ /^[0-9]+$/)' \
        "$output/$name.private" > "$output/$name.tsv"
    record_load "$name-end" >> "$output/load.tsv"
    [ "$(wc -l < "$output/$name.tsv")" -gt 1 ] || return 1
    return "$status"
}
case "$cohort" in
    node) sample node worker_connection::postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes --ignored ;;
    formation) unset AZAMI_CUTOVER_SERVICE_CLI; sample formation worker_connection::postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes --ignored ;;
    admin) sample admin worker_connection::private_ca::code_enrollment::cutover_latency_server_commands ;;
    startup)
        round=0
        while [ "$round" -le "$rounds" ]; do
            docker_local exec "$container" createdb -U postgres "cutover_$round"
            round=$((round + 1))
        done
        bun "$fixture/startup.ts" "$cli" "$output/isolated" "$rounds" > "$output/startup.tsv"
        ;;
    *) exit 2 ;;
esac
