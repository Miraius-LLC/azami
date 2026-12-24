#!/bin/sh
set -eu
tools=${PG19_BIN:?PostgreSQL 19 bin directory}
scratch=$(mktemp -d "${TMPDIR:-/tmp}/azami-quick-pg.XXXXXX")
printf "scratch=%s\n" "$scratch" >&2
cluster="$scratch/cluster"
cleanup() {
    if [ -f "$cluster/postmaster.pid" ]; then
        "$tools/pg_ctl" -D "$cluster" -m fast -w stop >&2
    fi
    printf 'cluster_stopped=%s\n' "$([ ! -f "$cluster/postmaster.pid" ] && echo yes || echo no)" >&2
}
trap cleanup EXIT
password=$(openssl rand -hex 16)
printf '%s\n' "$password" > "$scratch/password"
"$tools/initdb" -D "$cluster" -U probe -A scram-sha-256 --pwfile="$scratch/password" --no-locale -E UTF8 > "$scratch/init.log"
rm "$scratch/password"
port=$(ruby -rsocket -e 'server=TCPServer.new("127.0.0.1",0); puts server.addr[1]')
"$tools/pg_ctl" -D "$cluster" -o "-h 127.0.0.1 -p $port -k $scratch" -l "$scratch/postgres.log" -w start >&2
export PGHOST=127.0.0.1 PGPORT="$port" PGUSER=probe PGPASSWORD="$password"
"$tools/createdb" probe_a
"$tools/createdb" probe_b
for db in probe_a probe_b; do
    "$tools/psql" -X -q -v ON_ERROR_STOP=1 -d "$db" -f packages/storage/migrations/postgres/0001_v003_baseline.sql
done
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export AZAMI_PROBE_PG_A="postgres://probe:$password@127.0.0.1:$port/probe_a"
export AZAMI_PROBE_PG_B="postgres://probe:$password@127.0.0.1:$port/probe_b"
bun run docs/experiments/server/fixtures/current-recovery-contention/measure-index.ts
