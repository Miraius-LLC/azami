#!/bin/sh
# Run under the shared heavy-check admission command when available.
# The test program must come from an expendable, instrumented baseline copy.
set -eu
umask 077
: "${PG_SERVER_BIN:?Set the directory containing postgres, initdb, and pg_ctl}"
: "${PG_CLIENT_BIN:?Set the directory containing createdb}"
: "${HOT_TEST_BINARY:?Set the absolute path to the compiled cli_smoke executable}"
: "${HOT_CLI_BINARY:?Set the absolute path to the compiled azami executable}"
: "${HOT_DATA_DIR:?Set a fresh directory for raw data and the disposable cluster}"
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
url="postgres://fixture@127.0.0.1:$port"
log="$scratch/samples.txt"
{
  uname -sm
  "$PG_SERVER_BIN/postgres" --version
  shasum -a 256 "$HOT_CLI_BINARY" "$HOT_TEST_BINARY" | awk '{print $1}'
  sysctl -n hw.logicalcpu hw.memsize
} > "$log"
sample() {
  fixture=$1
  sample_id=$2
  case $fixture in
    task)
      for db in one history active; do
        "$PG_CLIENT_BIN/createdb" -U fixture -h 127.0.0.1 -p "$port" "${sample_id}_$db"
      done
      export AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL="$url/${sample_id}_one?sslmode=disable"
      export AZAMI_TEST_POSTGRES_ROUND_TRIPS_MANY_TEAMS_URL="$url/${sample_id}_history?sslmode=disable"
      export AZAMI_TEST_POSTGRES_ROUND_TRIPS_ACTIVE_TEAMS_URL="$url/${sample_id}_active?sslmode=disable"
      test=postgres_member_cli_round_trip_budget ;;
    message)
      "$PG_CLIENT_BIN/createdb" -U fixture -h 127.0.0.1 -p "$port" "$sample_id"
      export AZAMI_TEST_POSTGRES_MESSAGE_E2E_URL="$url/$sample_id?sslmode=disable"
      test=postgres_coordinators_discover_send_and_read_a_private_team_message ;;
  esac
  printf 'HOT_CASE %s %s load=%s\n' "$fixture" "$sample_id" "$(uptime | sed -E 's/^.*load averages?: //')" >> "$log"
  status=0
  "$HOT_TEST_BINARY" "worker_connection::$test" --ignored --exact --nocapture > "$scratch/$sample_id.log" 2>&1 || status=$?
  awk '/^HOT_|^test result:|^[a-z ]+: [0-9]+ (entry|SQL exchanges)/ {print}' "$scratch/$sample_id.log" >> "$log"
  printf 'HOT_EXIT %s %s %s\n' "$fixture" "$sample_id" "$status" >> "$log"
  test "$status" -eq 0
}
sample task warm_task
sample message warm_message
for pair in 1 2 3; do
  if [ "$pair" -eq 2 ]; then
    sample message "message_${pair}_b"
    sample task "task_${pair}_b"
    sample message "message_${pair}_a"
    sample task "task_${pair}_a"
  else
    sample task "task_${pair}_a"
    sample message "message_${pair}_a"
    sample task "task_${pair}_b"
    sample message "message_${pair}_b"
  fi
done
