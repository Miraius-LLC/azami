#!/bin/sh
set -eu
if [ "$#" -ne 5 ]; then
    printf 'Usage: run-fixture.sh write|delivery PROBE DB_URL CONTROL ROUNDS\n' >&2
    exit 2
fi
kind=$1 probe=$2 database=$3 control=$4 rounds=$5
case "$database" in postgres://*@127.0.0.1:*) ;; *) echo 'Use a loopback disposable database' >&2; exit 2;; esac
export AZAMI_TEST_POSTGRES_DISPOSABLE=1 AZAMI_SURVEY_ROUNDS="$rounds"
export AZAMI_SURVEY_CLI="${AZAMI_SURVEY_CLI:?Set the absolute path of the pinned CLI}"
case "$kind" in
    write)
        export AZAMI_OPEN_WAIT_COST=1 AZAMI_SURVEY_SQL=1
        export AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL="$database" AZAMI_SURVEY_CONTROL="$control"
        exec "$probe" worker_connection::postgres_member_cli_round_trip_budget --exact --ignored --nocapture
        ;;
    delivery)
        export AZAMI_TEST_BINARY="$AZAMI_SURVEY_CLI" AZAMI_TEST_CODEX="${AZAMI_TEST_CODEX:?Set the absolute path of the native Codex binary}"
        export AZAMI_SURVEY_DELIVERY_CONTROL="$control" AZAMI_SURVEY_DELIVERY_DB="$database"
        exec "$probe" owned_codex_terminal_round_trip --exact --ignored --nocapture
        ;;
    *) exit 2 ;;
esac
