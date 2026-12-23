#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 4 ]]; then
    printf 'Usage: bash run.sh PG_BIN TEST_BINARY OUTPUT ROUNDS\n' >&2
    exit 2
fi
pg=$1
test_binary=$2
output=$3
rounds=$4
fixture=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
umask 077
mkdir "$output"
scratch=$(mktemp -d /var/tmp/azami-census-pg.XXXXXX)
cleanup() {
    status=$?
    trap - EXIT
    if [[ -n ${proxy:-} ]]; then
        kill "$proxy" 2>/dev/null || :
        wait "$proxy" 2>/dev/null || :
    fi
    if "$pg/pg_ctl" -D "$scratch/data" status >/dev/null 2>&1; then
        "$pg/pg_ctl" -D "$scratch/data" -m fast -w stop > "$output/stop.log" || status=1
    fi
    printf '%s\n' "$status" > "$output/exit"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 143' TERM
trap 'exit 130' INT
port=$(bun -e 'const s = Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(s.port); s.stop(true)')
"$pg/initdb" -D "$scratch/data" -U fixture --auth=trust --no-locale --encoding=UTF8 >"$output/init.log"
"$pg/pg_ctl" -D "$scratch/data" -l "$output/postgres.log" \
  -o "-h 127.0.0.1 -p $port -k $scratch -c log_statement=all -c log_parameter_max_length=0 -c log_line_prefix='%m [%p] '" -w start
export PGGSSENCMODE=disable
mkfifo "$scratch/ready.fifo"
exec 3<>"$scratch/ready.fifo"
bun "$fixture/pg-wire.ts" "$port" >"$output/wire.log" 2>"$output/wire.stderr" &
proxy=$!
IFS= read -r -t 12 ready <&3
exec 3>&-
[[ "$ready" =~ ^READY\ ([0-9]+)$ ]]
proxy_port=${BASH_REMATCH[1]}
export AZAMI_CENSUS_URL="postgres://fixture@127.0.0.1:$proxy_port/postgres?sslmode=disable"
export AZAMI_CENSUS_ROUNDS=$rounds AZAMI_TEST_POSTGRES_DISPOSABLE=1
export PATH="$pg:$PATH"
{
    "$pg/postgres" --version
    uname -smr
    getconf _NPROCESSORS_ONLN
    rustc --version
    bun --version
    uptime
} >"$output/environment.txt"
timeout 240 "$test_binary" worker_connection::postgres_command_census \
  --exact --ignored --nocapture --test-threads=1 >"$output/probe.log" 2>&1
