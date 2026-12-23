#!/bin/sh
set -eu
if [ "$#" -ne 4 ]; then
    printf 'Usage: sh run-reconnect-postgres.sh CLI TEST DOCKER_CONTEXT OUTPUT\n' >&2
    exit 2
fi
cli=$1 test_binary=$2 context=$3 output=$4
mkdir "$output"
docker_local() { docker --context "$context" "$@"; }
container=
cleanup() {
    test_status=$?
    trap - EXIT HUP INT TERM
    if [ -n "$container" ]; then docker_local stop "$container" > /dev/null || test_status=1; fi
    exit "$test_status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
container=$(docker_local run --rm --detach --publish 127.0.0.1::5432 \
    --env POSTGRES_PASSWORD=closure-fixture \
    --health-cmd 'pg_isready -U postgres' --health-interval 1s --health-retries 20 postgres:19)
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
status=0
AZAMI_TEST_POSTGRES_DISPOSABLE=1 \
    AZAMI_TEST_POSTGRES_ADMIN_URL="postgres://postgres:closure-fixture@127.0.0.1:$port/postgres?sslmode=disable" \
    AZAMI_CLOSE_TRIAL_CLI="$cli" "$test_binary" postgres_team_close_reconnect_trial --ignored --nocapture \
    > "$output/trial.private" 2>&1 || status=$?
{
    printf 'case\tindex\texit\tns\n'
    awk -F '\t' 'NF==5 && $1=="CLOSE_RECONNECT" && $2 ~ /^[a-z-]+$/ &&
        $3 ~ /^[0-9]+$/ && $4 ~ /^[0-9]+$/ && $5 ~ /^[0-9]+$/ {
        print $2 "\t" $3 "\t" $4 "\t" $5
    }' "$output/trial.private"
} > "$output/reconnect-postgres.tsv"
[ "$status" -eq 0 ] && [ "$(wc -l < "$output/reconnect-postgres.tsv")" -eq 64 ]
