#!/bin/sh
set -eu
if [ "$#" -lt 5 ]; then
    printf 'Usage: sh run.sh PG_BIN PROBE CLI OUTPUT ROUNDS [base-1 half double base-2]\n' >&2
    exit 2
fi
pg=$1 probe=$2 cli=$3 output=$4 rounds=$5
shift 5
[ "$#" -gt 0 ] || set -- base-1 half double base-2
case $("$pg/postgres" --version) in
    *' 19.'*|*' 19devel'*) ;;
    *) printf 'PostgreSQL 19 is required\n' >&2; exit 2 ;;
esac
mkdir "$output"
scratch=$(mktemp -d /tmp/azami-census-db.XXXXXX)
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if "$pg/pg_ctl" -D "$scratch/db" status >/dev/null 2>&1; then
        "$pg/pg_ctl" -D "$scratch/db" -m fast -w stop >/dev/null || exit 1
    fi
    rm -rf "$scratch"
    printf 'cleanup complete\n' >> "$output/environment.txt"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
# Both listeners belong to this disposable instance and bind to loopback.
port=$(bun -e 'const s = Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(s.port); s.stop(true)')
"$pg/initdb" -D "$scratch/db" -U fixture --auth=trust --no-locale --encoding=UTF8 >"$scratch/init.log" 2>&1
"$pg/pg_ctl" -D "$scratch/db" -l "$scratch/postgres.log" -o "-h 127.0.0.1 -p $port -k $scratch" -w start >/dev/null
{
    "$pg/postgres" --version
    uname -smr
    getconf _NPROCESSORS_ONLN
    rustc --version
    bun --version
    shasum -a 256 "$probe" "$cli" | awk 'NR==1{print "probe", $1} NR==2{print "cli", $1}'
} >"$output/environment.txt"
"$probe" worker_connection::census_inventory --exact --nocapture --test-threads=1     | sed -n 's/^.*\(INVENTORY \)/\1/p' >"$output/inventory.txt"
test -s "$output/inventory.txt"
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
for cohort do
    case "$cohort" in
        base-1|base-2) rows=11800 ;;
        half) rows=5900 ;;
        double) rows=23600 ;;
        *) exit 2 ;;
    esac
    database=fixture_$(printf '%s' "$cohort" | tr - _)
    createdb --host="$scratch" --port="$port" --username=fixture --no-password --maintenance-db=postgres "$database"
    url="postgres://fixture@127.0.0.1:$port/$database?sslmode=disable"
    uptime | awk -F 'load average[s]?:' -v c="$cohort" '{print "load-start", c, $2}' >>"$output/environment.txt"
    status=0
    AZAMI_CENSUS_COHORT="$cohort" AZAMI_IDLE_ROWS="$rows" AZAMI_CENSUS_ROUNDS="$rounds" \
        AZAMI_IDLE_DIRECT_DB="$url" AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL="$url" \
        "$probe" worker_connection::census_probe --exact --ignored --nocapture --test-threads=1 \
        >"$output/$cohort.private" 2>&1 || status=$?
    sed -n 's/^.*\(SEED \)/\1/p; /^SAMPLE /p; /^SERVER /p; /^RPC /p; /^test result:/p' \
        "$output/$cohort.private" >"$output/$cohort.txt"
    printf 'EXIT %s\n' "$status" >>"$output/$cohort.txt"
    uptime | awk -F 'load average[s]?:' -v c="$cohort" '{print "load-end", c, $2}' >>"$output/environment.txt"
    printf '%s exit %s\n' "$cohort" "$status"
    [ "$status" -eq 0 ] || exit "$status"
done
