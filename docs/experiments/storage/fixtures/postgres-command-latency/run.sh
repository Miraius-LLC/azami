#!/bin/sh
set -eu
umask 077

if [ "$#" -ne 5 ]; then
    printf '%s\n' 'Usage: sh run.sh --smoke|--run POSTGRES_BIN_DIR PSQL CLI_SMOKE_TEST_BINARY RESULTS_FILE' >&2
    exit 2
fi
case $1 in --smoke|--run) ;; *) exit 2 ;; esac
mode=$1
pg_bin=$2
psql=$3
fixture_binary=$4
results=$5
for executable in "$pg_bin/initdb" "$pg_bin/pg_ctl" "$psql" "$fixture_binary"; do
    case $executable in /*) ;; *) exit 2 ;; esac
    test -x "$executable"
done
bun_executable=$(mise which bun)
openssl_executable=$(command -v openssl)
# The caller must choose a new journal. The fixture never overwrites evidence.
(set -C; : > "$results")
scratch=$(mktemp -d /tmp/azami-pg-latency.XXXXXXXX)
scratch=$(cd "$scratch" && pwd -P)
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
pg() { env -i PATH="$PATH" LC_ALL=C "$@"; }
cleanup() {
    if pg "$pg_bin/pg_ctl" -D "$scratch/db" status >/dev/null 2>&1; then
        pg "$pg_bin/pg_ctl" -D "$scratch/db" -m fast -w stop > "$scratch/stop.log" 2>&1 || exit 1
    fi
    if pg "$pg_bin/pg_ctl" -D "$scratch/db" status >/dev/null 2>&1; then
        exit 1
    fi
    printf '%s\n' '{"kind":"cleanup","postgres_stopped":true}' >> "$results"
    rm -rf -- "$scratch"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
marker=$(pg "$openssl_executable" rand -hex 16)
pg "$openssl_executable" rand -hex 24 > "$scratch/password"

# No existing postgresql.conf, client startup files, environment, or credentials.
pg "$pg_bin/initdb" -D "$scratch/db" --username=azami_fixture \
    --pwfile="$scratch/password" --auth-local=trust --auth-host=scram-sha-256 \
    --no-locale --encoding=UTF8 > "$scratch/init.log" 2>&1
cat > "$scratch/db/pg_hba.conf" <<'HBA'
local all azami_fixture trust
hostssl all azami_fixture 127.0.0.1/32 scram-sha-256
HBA
pg "$openssl_executable" req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
    -subj '/CN=Azami disposable latency CA' -addext 'basicConstraints=critical,CA:TRUE' \
    -days 1 -keyout "$scratch/ca.key" -out "$scratch/ca.crt" > "$scratch/cert.log" 2>&1
pg "$openssl_executable" req -new -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
    -subj '/CN=127.0.0.1' -keyout "$scratch/server.key" -out "$scratch/server.csr" >> "$scratch/cert.log" 2>&1
printf '%s\n' 'basicConstraints=critical,CA:FALSE' 'extendedKeyUsage=serverAuth' 'subjectAltName=IP:127.0.0.1' > "$scratch/server.ext"
pg "$openssl_executable" x509 -req -in "$scratch/server.csr" -extfile "$scratch/server.ext" \
    -CA "$scratch/ca.crt" -CAkey "$scratch/ca.key" -CAcreateserial -days 1 \
    -out "$scratch/server.crt" >> "$scratch/cert.log" 2>&1
chmod 600 "$scratch/server.key"
# Let PostgreSQL own a private socket even if the fixed direct port is busy.
# A failed bind stops the trial. The runner also authenticates the marker.
port=55486
pg "$pg_bin/pg_ctl" -D "$scratch/db" -l "$scratch/postgres.log" -w start \
    -o "-h 127.0.0.1 -p $port -k $scratch -c ssl=on -c ssl_cert_file=$scratch/server.crt -c ssl_key_file=$scratch/server.key -c azami.latency_fixture=$marker -c log_connections=all" \
    > "$scratch/start.log" 2>&1
# Staging home only. No file or variable from the ordinary Azami environment is used.
mkdir "$scratch/home"
env -i PATH="$PATH" HOME="$scratch/home" LC_ALL=C \
    "$bun_executable" --no-env-file "$(dirname "$0")/run.ts" \
    "$mode" "$scratch" "$port" "$marker" "$psql" "$fixture_binary" "$results"
