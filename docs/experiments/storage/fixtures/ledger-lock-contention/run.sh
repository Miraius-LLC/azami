#!/bin/sh
set -eu

if [ "$#" -ne 4 ]; then
    echo "Usage: sh run.sh POSTGRES_19_BIN TEST_BINARY CLI_BINARY NEW_OUTPUT_DIRECTORY" >&2
    exit 2
fi
pg=$1
test_binary=$2
cli_binary=$3
output=$4
mkdir "$output"
scratch=$(mktemp -d /tmp/ledger-lock-db.XXXXXX)
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if "$pg/pg_ctl" -D "$scratch/db" status >/dev/null 2>&1; then
        if ! "$pg/pg_ctl" -D "$scratch/db" -m fast -w stop >/dev/null; then
            echo "Temporary PostgreSQL did not stop" >&2
            exit 1
        fi
    fi
    rm -rf "$scratch"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
port=$(bun -e 'const server = Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(server.port); server.stop(true)')
"$pg/initdb" -D "$scratch/db" -U fixture --auth=trust --no-locale --encoding=UTF8 >"$scratch/init.log" 2>&1
"$pg/pg_ctl" -D "$scratch/db" -l "$scratch/postgres.log" -o "-h 127.0.0.1 -p $port -k $scratch" -w start >/dev/null
"$pg/postgres" --version >"$output/environment.txt"
printf '%s\n' 'load average before control:' >>"$output/environment.txt"
uptime | awk -F 'load average[s]?:' '{print $2}' >>"$output/environment.txt"
for binary in "$test_binary" "$cli_binary"; do
    shasum -a 256 "$binary" | awk -F/ '{print $1 $NF}' >>"$output/environment.txt"
done
export AZAMI_TEST_POSTGRES_DISPOSABLE=1 AZAMI_WRITER_PROBE=1
failed=0
for arm in control measured; do
    createdb --host="$scratch" --port="$port" --username=fixture --maintenance-db=postgres --no-password "$arm"
    AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL="postgres://fixture@127.0.0.1:$port/$arm"
    export AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL
    unset AZAMI_LOCK_PROBE_MEASURE
    if [ "$arm" = measured ]; then
        AZAMI_LOCK_PROBE_MEASURE=1
        export AZAMI_LOCK_PROBE_MEASURE
    fi
    status=0
    "$test_binary" worker_connection::postgres_writer_contention_probe --ignored --exact --nocapture --test-threads=1 >"$output/$arm.raw" 2>&1 || status=$?
    sed -n 's/^.*\(LOCK_\)/\1/p; /^test result:/p' "$output/$arm.raw" >"$output/$arm.tsv"
    printf 'EXIT %s\n' "$status" >>"$output/$arm.tsv"
    printf 'load average after %s:\n' "$arm" >>"$output/environment.txt"
    uptime | awk -F 'load average[s]?:' '{print $2}' >>"$output/environment.txt"
    if [ "$status" -ne 0 ]; then failed=1; fi
done
exit "$failed"
