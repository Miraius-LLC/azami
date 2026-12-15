#!/bin/sh
set -eu
umask 077
: "${PG_SERVER_BIN:?}"
: "${PG_CLIENT_BIN:?}"
: "${BASE_TEST:?}"
: "${CANDIDATE_TEST:?}"
: "${EVIDENCE:?}"
mkdir "$EVIDENCE"
scratch=$(cd "$EVIDENCE" && pwd -P)
cleanup() {
  if "$PG_SERVER_BIN/pg_ctl" -D "$scratch/db" status >/dev/null 2>&1; then
    "$PG_SERVER_BIN/pg_ctl" -D "$scratch/db" -m fast -w stop
  fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
port=$(bun -e 'const listener = Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(listener.port);listener.stop(true);')
"$PG_SERVER_BIN/initdb" -D "$scratch/db" -U fixture --auth=trust --no-locale --encoding=UTF8 > "$scratch/init.log"
"$PG_SERVER_BIN/pg_ctl" -D "$scratch/db" -l "$scratch/postgres.log" -o "-h 127.0.0.1 -p $port -k $scratch" -w start
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
log="$scratch/samples.txt"
{
  uname -smr
  "$PG_SERVER_BIN/postgres" --version
  "$PG_CLIENT_BIN/psql" --version
  rustc --version
  shasum -a 256 "$BASE_TEST" "$CANDIDATE_TEST" | awk '{print $1}'
  sysctl -n hw.logicalcpu hw.memsize
} > "$log"
sample() (
  cohort=$1
  sample_id=$2
  arm=$3
  "$PG_CLIENT_BIN/createdb" -U fixture -h 127.0.0.1 -p "$port" "$sample_id"
  export AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL="postgres://fixture@127.0.0.1:$port/$sample_id?sslmode=disable"
  case "$cohort" in race-*) export AZAMI_HELD_GATE="$scratch/$sample_id.gate";; esac
  bin="$BASE_TEST"
  if [ "$arm" = b ]; then
    bin="$CANDIDATE_TEST"
    export AZAMI_HELD_CANDIDATE=1
  fi
  status=0
  printf 'WATCH_CASE %s %s %s load=%s\n' "$cohort" "$sample_id" "$arm" "$(uptime | sed -E 's/^.*load averages?: //')" >> "$log"
  AZAMI_HOT_WATCH="$cohort" "$bin" worker_connection::postgres_member_cli_round_trip_budget --ignored --exact --nocapture > "$scratch/$sample_id.log" 2>&1 || status=$?
  awk '/^WATCH_|^test result:/ {print}' "$scratch/$sample_id.log" >> "$log"
  printf 'WATCH_EXIT %s %s %s\n' "$cohort" "$sample_id" "$status" >> "$log"
  "$PG_CLIENT_BIN/dropdb" -U fixture -h 127.0.0.1 -p "$port" "$sample_id"
  return "$status"
)
failures=0
for cohort in ${COHORTS:-latency-1 latency-8 latency-9 latency-12 race-12 idle-1 idle-8 idle-9 idle-12 cpu-1}; do
  key=$(printf '%s' "$cohort" | tr - _)
  if [ "${WARMUPS:-1}" -gt 0 ]; then
    sample "$cohort" "${key}_warm_a" a || failures=$((failures+1))
    sample "$cohort" "${key}_warm_b" b || failures=$((failures+1))
  fi
  pair=1
  while [ "$pair" -le "${PAIRS:-10}" ]; do
    if [ "$pair" -le "${AA_PAIRS:-10}" ]; then
      sample "$cohort" "${key}_aa_${pair}_1" a || failures=$((failures+1))
      sample "$cohort" "${key}_aa_${pair}_2" a || failures=$((failures+1))
    fi
    if [ "$((pair%2))" -eq 0 ]; then order='b a'; else order='a b'; fi
    for arm in $order; do sample "$cohort" "${key}_ab_${pair}_$arm" "$arm" || failures=$((failures+1)); done
    pair=$((pair+1))
  done
done
printf 'WATCH_FAILURES %s\n' "$failures" >> "$log"
test "$failures" -eq 0
