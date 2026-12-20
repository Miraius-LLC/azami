#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
    printf '%s\n' "Usage: sh smoke.sh POSTGRES_BIN_DIRECTORY PSQL" >&2
    exit 2
fi
pg_bin=$1
psql=$2
fixture=$(mktemp -d /tmp/azami-db-smoke.XXXXXXXX)
port=55484
started=0
cleanup() {
    if [ "$started" -eq 1 ]; then
        "$pg_bin/pg_ctl" -D "$fixture/db" -m fast -w stop > "$fixture/stop.log"
        if "$pg_bin/pg_ctl" -D "$fixture/db" status >/dev/null 2>&1; then
            printf '%s\n' "cleanup: disposable PostgreSQL still running" >&2
            return 1
        fi
        printf '%s\n' "cleanup: disposable PostgreSQL stopped and Bun relay closed"
    fi
    # Remove only the scratch directory created by this invocation.
    rm -rf -- "$fixture"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

"$pg_bin/initdb" -D "$fixture/db" -U azami_fixture --auth-local=trust \
    --auth-host=reject --no-locale --encoding=UTF8 > "$fixture/init.log" 2>&1 || {
    cat "$fixture/init.log" >&2
    exit 1
}
cat > "$fixture/db/pg_hba.conf" <<'HBA'
local all azami_fixture trust
hostssl postgres azami_fixture 127.0.0.1/32 trust
HBA
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
    -subj '/CN=127.0.0.1' -addext 'subjectAltName=IP:127.0.0.1' -days 1 \
    -keyout "$fixture/server.key" -out "$fixture/server.crt" > "$fixture/cert.log" 2>&1
chmod 600 "$fixture/server.key"

"$pg_bin/pg_ctl" -D "$fixture/db" -l "$fixture/postgres.log" -w start \
    -o "-h 127.0.0.1 -p $port -k $fixture -c ssl=on -c ssl_cert_file=$fixture/server.crt -c ssl_key_file=$fixture/server.key" \
    > "$fixture/start.log" 2>&1 || {
    cat "$fixture/start.log" "$fixture/postgres.log" >&2
    exit 1
}
started=1
"$pg_bin/postgres" --version
AZAMI_LATENCY_SMOKE_PORT=$port AZAMI_LATENCY_SMOKE_CA="$fixture/server.crt" \
    AZAMI_LATENCY_SMOKE_PSQL=$psql \
    bun --no-env-file "$(dirname "$0")/smoke.ts"
