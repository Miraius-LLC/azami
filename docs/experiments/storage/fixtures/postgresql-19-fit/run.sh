#!/bin/sh
set -eu
umask 077

pg=$1
psql=${PSQL:-"$pg/psql"}
mkdir "$2"
output=$(cd "$2" && pwd -P)
scratch=$(mktemp -d /tmp/azami-pg-fit.XXXXXXXX)
scratch=$(cd "$scratch" && pwd -P)
holder=
pg_exec() { env -i PATH=/usr/bin:/bin LC_ALL=C "$@"; }
db() { pg_exec "$psql" -XqAt -v ON_ERROR_STOP=1 -h "$scratch" -p 55479 -U fixture -d postgres "$@"; }

cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ -n "$holder" ]; then
        exec 3>&-
        wait "$holder" || :
    fi
    if pg_exec "$pg/pg_ctl" -D "$scratch/db" status >/dev/null 2>&1; then
        pg_exec "$pg/pg_ctl" -D "$scratch/db" -m fast -w stop >/dev/null || exit 1
    fi
    test ! -S "$scratch/.s.PGSQL.55479" || exit 1
    rm -rf "$scratch"
    printf 'Private cluster stopped, socket removed\n' > "$output/cleanup.txt"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

{
    pg_exec "$pg/postgres" --version
    pg_exec "$psql" --version
    shasum -a 256 "$pg/postgres" | awk '{print "postgres SHA-256: " $1}'
    uname -smr
    getconf _NPROCESSORS_ONLN
    uptime | awk -F'load averages?:? ' '{split($2, load); print "one-minute load: " load[1]}'
} > "$output/environment.txt"
pg_exec "$pg/initdb" -D "$scratch/db" -U fixture --auth-local=trust --auth-host=reject --no-locale --encoding=UTF8 > "$scratch/init.log" 2>&1
pg_exec "$pg/pg_ctl" -D "$scratch/db" -l "$scratch/server.log" \
    -o "-c listen_addresses= -k $scratch -p 55479 -c shared_buffers=128MB" -w start >/dev/null

db -F ',' -c "SELECT name, setting, unit FROM pg_settings WHERE name IN ('data_checksums','io_method','io_min_workers','io_max_workers','log_lock_waits','deadlock_timeout','jit','default_toast_compression','ssl','password_encryption','synchronous_commit','fsync','shared_buffers','lock_timeout','statement_timeout','transaction_timeout','idle_in_transaction_session_timeout','idle_session_timeout','track_io_timing','track_wal_io_timing','max_locks_per_transaction','compute_query_id') ORDER BY name" > "$output/settings.csv"

fixture=docs/experiments/storage/fixtures/postgresql-19-fit
if [ "${3:-}" = lock ]; then
    # shellcheck source=docs/experiments/storage/fixtures/postgresql-19-fit/lock.sh
    . "$fixture/lock.sh"
    exit
fi
migration=packages/storage/migrations/postgres/0003_formation_ledger.sql
for schema in a1 a2 b; do
    codec=pglz
    if [ "$schema" = b ]; then codec=lz4; fi
    {
        printf 'CREATE SCHEMA %s; SET search_path = %s, public; SET default_toast_compression = %s;\n' "$schema" "$schema" "$codec"
        cat "$migration"
        cat "$fixture/seed.sql"
    } | db >/dev/null
    db -F ',' -c "SELECT '$schema', pg_total_relation_size('$schema.azami_ledger_events'), count(*), count(*) FILTER (WHERE pg_column_compression(transition) = '$codec'), count(*) FILTER (WHERE pg_column_toast_chunk_id(transition) IS NOT NULL) FROM $schema.azami_ledger_events" >> "$output/fixture.csv"
done
awk -F, 'NF != 5 || $3 != 40000 || $4 != 20000 || $5 != 20000 {exit 1} END {if (NR != 3) exit 1}' "$output/fixture.csv"

query=$(sed -n '/^const READ_RANGE:/,/ORDER BY sequence";$/p' packages/storage/src/ledger.rs |
    sed -e '1d' -e 's/^ *"SELECT/SELECT/' -e 's/";$//' -e "s/\$1/'run:team-0'/g; s/\$2/1/g; s/\$3/40000/g")
for schema in a1 a2 b; do
    db -F ',' -c "SET search_path = $schema, public; SELECT '$schema', count(*), md5(string_agg(row_to_json(r)::text, '' ORDER BY sequence)) FROM ($query) AS r" >> "$output/row-hashes.csv"
done
awk -F, 'NR == 1 {hash = $3} $2 != 5000 || $3 != hash || length($3) != 32 {exit 1} END {if (NR != 3) exit 1}' "$output/row-hashes.csv"

measure() {
    db -c "SET search_path = $1, public; SET max_parallel_workers_per_gather = 0; EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, SERIALIZE TEXT, FORMAT JSON) $query"
}
printf 'phase,pair,order,schema,execution_ms,serialization_ms,shared_hits,shared_reads,plan\n' > "$output/timings.csv"
sample() {
    measure "$2" > "$scratch/plan.json"
    jq -c '.[0] | {plan: .Plan, execution_ms: ."Execution Time", serialization: .Serialization}' "$scratch/plan.json" >> "$output/plans.jsonl"
    jq -r --arg phase "$phase" --arg pair "$pair" --arg order "$1" --arg schema "$2" '.[0] | [$phase,$pair,$order,$schema,."Execution Time",.Serialization."Time",.Plan."Shared Hit Blocks",.Plan."Shared Read Blocks",.Plan."Node Type"] | @csv' "$scratch/plan.json" |
        tr -d '"' >> "$output/timings.csv"
}
for schema in a1 a2 b; do
    measure "$schema" >/dev/null
    measure "$schema" >/dev/null
done
for phase in aa ab; do
    other=a2
    if [ "$phase" = ab ]; then other=b; fi
    pair=1
    while [ "$pair" -le 8 ]; do
        if [ "$((pair % 2))" -eq 1 ]; then
            sample 1 a1
            sample 2 "$other"
        else
            sample 1 "$other"
            sample 2 a1
        fi
        pair=$((pair + 1))
    done
done
db -c "CREATE EXTENSION amcheck; SELECT count(*) AS heap_issues FROM verify_heapam('b.azami_ledger_events', on_error_stop => false, check_toast => true); SELECT bt_index_check('b.azami_ledger_events_run_sequence', true);" > "$scratch/integrity.txt"
jq -Rs . "$scratch/integrity.txt" > "$output/integrity.json"
