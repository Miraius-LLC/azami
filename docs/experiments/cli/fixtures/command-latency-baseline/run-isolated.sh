#!/bin/sh
set -eu
if [ "$#" -ne 5 ]; then
    printf 'Usage: sh run-isolated.sh CLI PROBE DOCKER_CONTEXT ROUNDS OUTPUT\n' >&2
    exit 2
fi
cli=$1 probe=$2 context=$3 rounds=$4 output=$5
mode=${AZAMI_LATENCY_MODE:-formation}
mkdir "$output"
docker_local() { docker --context "$context" "$@"; }
container=
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ -n "$container" ]; then
        docker_local stop "$container" > /dev/null || status=1
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
container=$(docker_local run --rm --detach \
    --publish 127.0.0.1::5432 \
    --env POSTGRES_PASSWORD=latency-fixture \
    --health-cmd 'pg_isready -U postgres' --health-interval 1s \
    --health-retries 20 postgres:19)
printf '%s\n' "$container" > "$output/container-id"
tries=0
until [ "$(docker_local inspect --format '{{.State.Health.Status}}' "$container")" = healthy ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 30 ] || exit 1
    sleep 1
done
port=$(docker_local port "$container" 5432/tcp | awk -F: '/^127\.0\.0\.1:/{print $2}')
test -n "$port"
docker_local exec "$container" postgres --version > "$output/postgres-version.txt"
grep -q ' 19\.' "$output/postgres-version.txt"
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export AZAMI_TEST_POSTGRES_ADMIN_URL="postgres://postgres:latency-fixture@127.0.0.1:$port/postgres?sslmode=disable"
export AZAMI_LATENCY_CLI="$cli" AZAMI_LATENCY_ROUNDS="$rounds"

sample_backend() {
    backend=$1; test_name=$2; shift 2
    status=0
    AZAMI_LATENCY_TLS_BACKEND="$backend" "$probe" "worker_connection::$test_name" --exact --nocapture "$@" \
        > "$output/$backend.private" 2>&1 || status=$?
    {
        printf 'case\tindex\texit\tns\n'
        awk -F '\t' 'NF==4 && $1 ~ /^[a-z][a-z-]*$/ && $2 ~ /^[0-9]+$/ && \
            $3 ~ /^-?[0-9]+$/ && $4 ~ /^[0-9]+$/' "$output/$backend.private"
    } > "$output/$backend.tsv"
    printf '%s %s\n' "$backend" "$status"
    [ "$status" -eq 0 ]
}
sqlite=0 postgres=0
case "$mode" in
    formation|supplement|subscribed-close)
        if [ "$mode" = supplement ]; then export AZAMI_LATENCY_SUPPLEMENT=1; fi
        if [ "$mode" = subscribed-close ]; then export AZAMI_LATENCY_SUBSCRIBED_CLOSE=1; fi
        sample_backend sqlite coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes || sqlite=$?
        sample_backend postgres postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes --ignored || postgres=$?
        ;;
    tls)
        name=private_ca::code_enrollment::latency_fixture_enrollment_administration
        sample_backend sqlite "$name" || sqlite=$?
        sample_backend postgres "$name" || postgres=$?
        ;;
    services)
        name=private_ca::code_enrollment::latency_fixture_service_readiness
        sample_backend sqlite "$name" || sqlite=$?
        sample_backend postgres "$name" || postgres=$?
        ;;
    member-census)
        export AZAMI_LATENCY_CENSUS=1 AZAMI_DELAY_PROFILE=1
        sample_backend postgres postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes --ignored
        test "$(wc -l < "$output/postgres.tsv")" -eq 40
        exit
        ;;
    round-trips)
        export AZAMI_ROUND_TRIP_PROFILE=1
        sample_backend postgres postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes --ignored || postgres=$?
        sample_backend sqlite coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes || sqlite=$?
        [ "$sqlite" -eq 0 ] && [ "$postgres" -eq 0 ]
        exit
        ;;
    *) exit 2 ;;
esac
test "$(wc -l < "$output/sqlite.tsv")" -gt 1
test "$(wc -l < "$output/postgres.tsv")" -gt 1
[ "$sqlite" -eq 0 ] && [ "$postgres" -eq 0 ]
