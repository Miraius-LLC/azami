#!/bin/sh
set -eu
pg_tools=${AZAMI_TEST_PG_BIN:-$(dirname "$(command -v initdb)")}
message_db_root=$(mktemp -d /tmp/azami-message-db.XXXXXX)
cleanup() {
    if "$pg_tools/pg_ctl" -D "$message_db_root/data" status >/dev/null 2>&1; then
        "$pg_tools/pg_ctl" -D "$message_db_root/data" -w stop -m fast >/dev/null
    fi
    if "$pg_tools/pg_ctl" -D "$message_db_root/data" status >/dev/null 2>&1; then
        printf 'Disposable PostgreSQL is still running.\n' >&2
        exit 1
    fi
    rm -r "$message_db_root"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
message_db_port=$(mise exec -- bun -e 'const listener=Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(listener.port); listener.stop();')
"$pg_tools/initdb" -D "$message_db_root/data" -A trust -U azami --no-locale -E UTF8 >/dev/null
"$pg_tools/pg_ctl" -D "$message_db_root/data" -l "$message_db_root/server.log" -o "-h 127.0.0.1 -p $message_db_port -k $message_db_root" -w start >/dev/null
message_db_origin="postgresql://azami@127.0.0.1:$message_db_port"
psql -X "$message_db_origin/postgres" -v ON_ERROR_STOP=1 -c 'CREATE DATABASE message_stage_one' -c 'CREATE DATABASE message_before' >/dev/null
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export AZAMI_TEST_POSTGRES_URL="$message_db_origin/message_stage_one"
export AZAMI_TEST_POSTGRES_MESSAGE_E2E_URL="$message_db_origin/message_stage_one"
export AZAMI_TEST_POSTGRES_SEATED_LIST_URL="$message_db_origin/message_stage_one"
export AZAMI_TEST_MESSAGE_BASELINE_URL="$message_db_origin/message_before"
"$@"
