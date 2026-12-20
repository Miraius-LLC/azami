#!/bin/sh
set -eu
source_dir=$1
artifact_dir=$2
pgbin=$3
cd "$source_dir"
mise trust .config/mise.toml >/dev/null
export PATH="$pgbin:$PATH"
export CARGO_TARGET_DIR="$artifact_dir/target"
export AZAMI_TEST_WORKER_SQLITE_DIR=/dev/shm
export AZAMI_OPEN_WAIT_COST=1
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export RUST_MIN_STACK=8388608
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_TEST_DEBUG=0
port=$(bun -e 'const server = Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(server.port); server.stop()')
pgdir=$(mktemp -d "$artifact_dir/pg.XXXXXX")
trap 'pg_ctl -D "$pgdir" -m fast -w stop >/dev/null 2>&1 || :' EXIT
initdb -D "$pgdir" --auth=trust --no-locale >/dev/null
pg_ctl -D "$pgdir" -l "$pgdir/postgres.log" -o "-h 127.0.0.1 -p $port -k $pgdir" -w start >/dev/null
for sample in warm suffix; do
    createdb -h 127.0.0.1 -p "$port" "$sample"
    url="postgresql://$(id -un)@127.0.0.1:$port/$sample"
    AZAMI_ROUTINE_COUNTS="$sample" AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL="$url" cargo test --locked -p azami --test cli_smoke postgres_member_cli_round_trip_budget -- --ignored --nocapture
done
