#!/bin/sh
set -eu
if [ "$#" -ne 7 ]; then
    printf '%s\n' 'Usage: run.sh BASE CANDIDATE PROBE DOCKER_CONTEXT OUTPUT ROUNDS aa|ab' >&2
    exit 2
fi
base=$1 candidate=$2 probe=$3 context=$4 out=$5 rounds=$6 mode=$7
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
[ "$mode" = aa ] || [ "$mode" = ab ]
mkdir -m 700 "$out"
docker_local() { docker --context "$context" "$@"; }
container=
cleanup() {
    result=$?
    trap - EXIT HUP INT TERM
    if [ -n "$container" ]; then docker_local stop "$container" >/dev/null || result=1; fi
    exit "$result"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
openssl=$(command -v openssl)
password=$("$openssl" rand -hex 18)
host_port=$(bun -e 'const server = Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(server.port); server.stop()')
container=$(docker_local run --pull never --rm --detach --publish "127.0.0.1:$host_port:5432" \
    --env "POSTGRES_PASSWORD=$password" postgres:19)
deadline=$(($(date +%s) + 30))
until docker_local exec "$container" pg_isready -U postgres >/dev/null 2>&1; do
    [ "$(date +%s)" -lt "$deadline" ] || exit 1
    sleep 1
done
port=$(docker_local port "$container" 5432/tcp | awk -F: '/^127\.0\.0\.1:/{print $2}')
test -n "$port"
docker_local exec "$container" postgres --version > "$out/postgres-version.txt"
rg -q ' 19\.' "$out/postgres-version.txt"
docker_local exec "$container" createdb -U postgres server_pair
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export AZAMI_TEST_POSTGRES_ADMIN_URL="postgres://postgres:$password@127.0.0.1:$port/postgres?sslmode=disable"
until psql "$AZAMI_TEST_POSTGRES_ADMIN_URL" -Atc "SELECT current_database()" >/dev/null 2>&1; do
    [ "$(date +%s)" -lt "$deadline" ] || exit 1
    sleep 1
done
export AZAMI_PAIR_BASE="$base" AZAMI_PAIR_CANDIDATE="$candidate" AZAMI_PAIR_ROUNDS="$rounds"
if [ "$mode" = aa ]; then export AZAMI_PAIR_AA=1; else unset AZAMI_PAIR_AA; fi
if [ "${AZAMI_PAIR_WORKER_ONLY:-0}" = 0 ]; then
    result=0
    bun "$fixture/server.ts" "$base" "$candidate" "$out/server" "$rounds" "$mode" "$openssl" > "$out/server.private" 2>&1 || result=$?
    awk -F '\t' '$1=="sample" && NF==8 || $1=="complete" && NF==5' "$out/server.private" > "$out/server.tsv"
    [ "$result" -eq 0 ] || exit "$result"
    [ "${AZAMI_PAIR_SERVER_ONLY:-0}" = 0 ] || exit 0
fi
result=0
"$probe" worker_connection::postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes \
    --exact --ignored --nocapture > "$out/worker.private" 2>&1 || result=$?
awk -F '\t' '$1=="sample" && NF==8 || $1=="phase" && NF==6' "$out/worker.private" > "$out/worker.tsv"
exit "$result"
