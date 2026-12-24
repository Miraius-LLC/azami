#!/bin/sh
set -eu
if [ "$#" -ne 5 ]; then
    printf '%s\n' 'Usage: run-postgres.sh STOCK_CLI TEST_BINARY DOCKER_CONTEXT OUTPUT formation|node' >&2
    exit 2
fi
cli=$1 probe=$2 context=$3 out=$4 cohort=$5
mkdir -m 700 "$out"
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
container=$(docker_local run --pull never --rm --detach --publish 127.0.0.1::5432 \
    --env POSTGRES_PASSWORD=writes-fixture postgres:19)
deadline=$(($(date +%s) + 30))
until docker_local exec "$container" pg_isready -U postgres >/dev/null 2>&1; do
    [ "$(date +%s)" -lt "$deadline" ] || exit 1
    sleep 1
done
port=$(docker_local port "$container" 5432/tcp | awk -F: '/^127\.0\.0\.1:/{print $2}')
test -n "$port"
docker_local exec "$container" postgres --version > "$out/postgres-version.txt"
rg -q ' 19\.' "$out/postgres-version.txt"
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export AZAMI_TEST_POSTGRES_ADMIN_URL="postgres://postgres:writes-fixture@127.0.0.1:$port/postgres?sslmode=disable"
export AZAMI_CUTOVER_CLI="$cli"
case "$cohort" in
    formation) export AZAMI_WRITES_ROUNDS="${AZAMI_WRITES_ROUNDS:-20}"; unset AZAMI_CUTOVER_SERVICE_CLI ;;
    node) export AZAMI_CUTOVER_ROUNDS="${AZAMI_CUTOVER_ROUNDS:-10}"; test -x "${AZAMI_CUTOVER_SERVICE_CLI:?}" ;;
    *) exit 2 ;;
esac
status=0
"$probe" worker_connection::postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes \
    --exact --ignored --nocapture > "$out/probe.private" 2>&1 || status=$?
awk -F '\t' '
    $1=="sample" && NF==5 {print $2 "\t" $3 "\t" $4 "\t" $5}
    $2 ~ /^[0-9]+$/ && $3 ~ /^-?[0-9]+$/ && $4 ~ /^[0-9]+$/ && NF==8 {print $1 "\t" $2 "\t" $3 "\t" $4}
' "$out/probe.private" > "$out/samples.tsv"
awk -F '\t' '($1=="receipt" && NF==4) || ($1=="phase" && NF==6) || ($1=="window" && NF==5)' \
    "$out/probe.private" > "$out/phases.tsv"
test -s "$out/samples.tsv" || exit 1
exit "$status"
