#!/bin/sh
set -eu
if [ "$#" -lt 4 ] || [ "$#" -gt 5 ]; then
    echo "Usage: sh lab.sh POSTGRES_BIN PROFILE_TEST PROFILE_CLI NEW_OUTPUT_DIR [api|db]" >&2
    exit 2
fi
pg=$1
test_binary=$2
cli_binary=$3
output=$4
mode=${5:-api}
case "$mode" in api|db) ;; *) exit 2;; esac
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
mkdir "$output"
scratch=$(mktemp -d /tmp/azami-profile-db.XXXXXX)
relay=
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ -n "$relay" ]; then
        kill "$relay" 2>/dev/null || :
        wait "$relay" 2>/dev/null || :
    fi
    if "$pg/pg_ctl" -D "$scratch/db" status >/dev/null 2>&1; then
        "$pg/pg_ctl" -D "$scratch/db" -m fast -w stop >/dev/null || exit 1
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
shasum -a 256 "$test_binary" "$cli_binary" | awk '{n=split($2,p,"/"); print $1, p[n]}' >>"$output/environment.txt"
{
    printf '\\timing on\n'
    for n in $(seq 1 21); do printf 'SELECT 1;\n'; done
} > "$scratch/queries"
export AZAMI_TEST_POSTGRES_DISPOSABLE=1 AZAMI_WRITER_PROBE=1 AZAMI_LOCK_PROBE_MEASURE=1
unset AZAMI_READ_PROBE AZAMI_READ_PROBE_DELAY_MS AZAMI_READ_PROBE_DB_ONLY AZAMI_READ_PROBE_SEED_URL
if [ "$mode" = db ]; then
    delays=${AZAMI_READ_PROBE_DB_DELAY:-"0 2 15 40"}
    export AZAMI_READ_PROBE_DB_ONLY=1
else
    delays=0
fi
for delay in $delays; do
    database="lab_$delay"
    createdb --host="$scratch" --port="$port" --username=fixture --no-password --maintenance-db=postgres "$database"
    direct="postgres://fixture@127.0.0.1:$port/$database?sslmode=disable"
    link=$direct
    if [ "$mode" = db ]; then
        bun "$fixture/postgres-link.ts" "$port" "$delay" >"$scratch/port" &
        relay=$!
        for n in $(seq 1 100); do
            test ! -s "$scratch/port" || break
            sleep 0.05
        done
        proxy_port=$(cat "$scratch/port")
        test -n "$proxy_port"
        link="postgres://fixture@127.0.0.1:$proxy_port/$database?sslmode=disable"
        AZAMI_READ_PROBE_SEED_URL=$direct
        export AZAMI_READ_PROBE_SEED_URL
    fi
    uptime | awk -F 'load average[s]?:' -v label="$delay" '{print "load", label, $2}' >>"$output/environment.txt"
    psql -X --no-password "$link" -f "$scratch/queries" | awk '/^Time:/ {print "PROFILE_SELECT", $2}' >"$output/sql-$delay.txt"
    AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL=$link
    export AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL
    status=0
    "$test_binary" worker_connection::postgres_writer_contention_probe --ignored --exact --nocapture --test-threads=1 >"$output/cohort-$delay.raw" 2>&1 || status=$?
    sed -n 's/^.*\(LOCK_SEED\)/\1/p; /^LOCK_COMMAND/p; /^LOCK_SAMPLE/p; /^LOCK_FAILURES/p; /^PROFILE_/p; /^test result:/p' \
        "$output/cohort-$delay.raw" >"$output/cohort-$delay.txt"
    printf 'EXIT %s\n' "$status" >>"$output/cohort-$delay.txt"
    test "$status" -eq 0 || exit "$status"
    if [ -n "$relay" ]; then
        kill "$relay"
        wait "$relay" 2>/dev/null || :
        relay=
    fi
done
