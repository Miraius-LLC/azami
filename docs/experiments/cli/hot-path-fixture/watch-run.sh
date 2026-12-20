#!/bin/sh
# Same disposable PostgreSQL setup as run.sh. Use a test binary built with watch.ts.
set -eu
umask 077
: "${PG_SERVER_BIN:?Set PostgreSQL server bin directory}"
: "${PG_CLIENT_BIN:?Set PostgreSQL client bin directory}"
: "${HOT_TEST_BINARY:?Set absolute test executable}"
: "${HOT_CLI_BINARY:?Set matching CLI executable}"
: "${HOT_DATA_DIR:?Set fresh directory for originals and fixture cluster}"
mkdir "$HOT_DATA_DIR"
scratch=$(cd "$HOT_DATA_DIR" && pwd -P)
cleanup() {
  if "$PG_SERVER_BIN/pg_ctl" -D "$scratch/db" status >/dev/null 2>&1; then
    "$PG_SERVER_BIN/pg_ctl" -D "$scratch/db" -m fast -w stop
  fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
port=$(bun -e 'const listener = Bun.listen({hostname: "127.0.0.1", port: 0, socket: {data() {}}}); console.log(listener.port); listener.stop(true);')
"$PG_SERVER_BIN/initdb" -D "$scratch/db" -U fixture --auth=trust --no-locale --encoding=UTF8 > "$scratch/init.log"
"$PG_SERVER_BIN/pg_ctl" -D "$scratch/db" -l "$scratch/postgres.log" -o "-h 127.0.0.1 -p $port -k $scratch" -w start
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
log="$scratch/samples.txt"
{
  uname -sm
  "$PG_SERVER_BIN/postgres" --version
  shasum -a 256 "$HOT_CLI_BINARY" "$HOT_TEST_BINARY" | awk '{print $1}'
  sysctl -n hw.logicalcpu hw.memsize
} > "$log"
sample() {
  cohort=$1
  sample_id=$2
  "$PG_CLIENT_BIN/createdb" -U fixture -h 127.0.0.1 -p "$port" "$sample_id"
  export AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL="postgres://fixture@127.0.0.1:$port/$sample_id?sslmode=disable"
  printf 'WATCH_CASE %s %s load=%s\n' "$cohort" "$sample_id" "$(uptime | sed -E 's/^.*load averages?: //')" >> "$log"
  status=0
  AZAMI_HOT_WATCH="$cohort" "$HOT_TEST_BINARY" worker_connection::postgres_member_cli_round_trip_budget --ignored --exact --nocapture > "$scratch/$sample_id.log" 2>&1 || status=$?
  awk '/^WATCH_|^test result:/ {print}' "$scratch/$sample_id.log" >> "$log"
  printf 'WATCH_EXIT %s %s %s\n' "$cohort" "$sample_id" "$status" >> "$log"
  test "$status" -eq 0
}
if [ "${HOT_WATCH_COHORT:-}" = swap ]; then
  sample swap warm_swap
  for arm in 1_a 1_b 2_b 2_a 3_a 3_b; do sample swap "swap_$arm"; done
  exit 0
fi
for cohort in cap progress eight; do sample "$cohort" "warm_$cohort"; done
for pair in 1 2 3; do
  if [ "$pair" -eq 2 ]; then
    for cohort in eight progress cap; do
      sample "$cohort" "${cohort}_${pair}_b"
      sample "$cohort" "${cohort}_${pair}_a"
    done
  else
    for cohort in cap progress eight; do
      sample "$cohort" "${cohort}_${pair}_a"
      sample "$cohort" "${cohort}_${pair}_b"
    done
  fi
done
