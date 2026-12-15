#!/bin/sh
set -eu
if [ "$#" -lt 4 ]; then
    echo "Usage: sh run.sh POSTGRES_BIN CURRENT_TEST BEFORE_TEST NEW_OUTPUT_DIR [server|clean|workers|wait|double|before|dense ...]" >&2
    exit 2
fi
pg=$1
current=$2
before=$3
output=$4
shift 4
if [ "$#" -eq 0 ]; then
    set -- server clean workers wait double before
fi
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
mkdir "$output"
scratch=$(mktemp -d /tmp/azami-idle-db.XXXXXX)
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
uname -sm >>"$output/environment.txt"
shasum -a 256 "$current" "$before" | awk 'NR==1{print "current", $1} NR==2{print "before", $1}' >>"$output/environment.txt"
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
failed=0
for mode do
    count=11700
    registrations=24
    binary=$current
    case "$mode" in
        server|workers|wait) ;;
        clean) registrations=0 ;;
        double) count=23400 ;;
        before) binary=$before ;;
        dense) registrations=64 ;;
        *) exit 2 ;;
    esac
    database="fixture_$mode"
    createdb --host="$scratch" --port="$port" --username=fixture --no-password --maintenance-db=postgres "$database"
    bun "$fixture/relay.ts" "$port" >"$scratch/ports" 2>"$output/$mode-relay.log" &
    relay=$!
    for _ in $(seq 1 100); do
        test ! -s "$scratch/ports" || break
        sleep 0.05
    done
    read -r proxy meter < "$scratch/ports"
    uptime | awk -F 'load average[s]?:' -v mode="$mode" '{print "load", mode, $2}' >>"$output/environment.txt"
    printf '%s\n' "$mode"
    status=0
    AZAMI_IDLE_MODE="$mode" AZAMI_IDLE_ROWS="$count" AZAMI_IDLE_REGISTRATIONS="$registrations" \
    AZAMI_IDLE_DIRECT_DB="postgres://fixture@127.0.0.1:$port/$database?sslmode=disable" \
    AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL="postgres://fixture@127.0.0.1:$proxy/$database?sslmode=disable" \
    AZAMI_IDLE_COUNTER="http://127.0.0.1:$meter" \
        "$binary" worker_connection::idle_history_probe --ignored --exact --nocapture --test-threads=1 >"$output/$mode.raw" 2>&1 || status=$?
    sed -n 's/^.*\(IDLE_SEED\)/\1/p; /^IDLE_BEGIN/p; /^IDLE_END/p; /^IDLE_CPU/p; /^IDLE_SQL/p; /^IDLE_HISTORY/p; /^IDLE_FOREGROUND/p; /^test result:/p' \
        "$output/$mode.raw" >"$output/$mode.txt"
    printf 'EXIT %s\n' "$status" >>"$output/$mode.txt"
    kill "$relay"
    wait "$relay" 2>/dev/null || :
    relay=
    if [ "$status" -ne 0 ]; then failed=1; fi
done
exit "$failed"
