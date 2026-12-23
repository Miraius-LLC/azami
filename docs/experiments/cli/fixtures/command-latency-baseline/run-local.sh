#!/bin/sh
set -eu
if [ "$#" -ne 2 ]; then
    printf 'Usage: sh run-local.sh CLI OUTPUT\n' >&2
    exit 2
fi
cli=$1 output=$2
fixture=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
mkdir "$output"
rustc --edition=2024 "$fixture/time-command.rs" -o "$output/time-command"
timer="$output/time-command"
openssl req -x509 -newkey rsa:2048 -nodes -subj '/CN=localhost' \
    -days 1 -addext 'subjectAltName=DNS:localhost' \
    -keyout "$output/fixture-key.pem" -out "$output/fixture-ca.pem" \
    > /dev/null 2>&1
printf 'case\tindex\texit\tns\n' > "$output/local.tsv"
i=0
while [ "$i" -le 20 ]; do
    fresh="$output/home-$i"
    mkdir -p "$fresh/home/.codex" "$fresh/home/.claude" "$fresh/bin" "$fresh/xdg" "$fresh/data" "$fresh/runtime" "$fresh/tmp"
    chmod 700 "$fresh/home" "$fresh/xdg" "$fresh/data" "$fresh/runtime" "$fresh/tmp"
    cp "$fixture/herdr-fixture.sh" "$fresh/bin/herdr"
    chmod 700 "$fresh/bin/herdr"
    call() {
        label=$1; shift
        (
            cd "$fresh"
            env -i HOME="$fresh/home" XDG_CONFIG_HOME="$fresh/xdg" \
                XDG_DATA_HOME="$fresh/data" XDG_RUNTIME_DIR="$fresh/runtime" \
                CODEX_HOME="$fresh/home/.codex" CLAUDE_CONFIG_DIR="$fresh/home/.claude" \
                TMPDIR="$fresh/tmp" PATH="$fresh/bin:/usr/bin:/bin" \
                "$timer" "$label" "$i" "$cli" --lang en "$@" --json
        ) >> "$output/local.tsv"
    }
    call skills-install skills install --agent codex
    call skills-uninstall skills uninstall --agent codex
    call hooks-install hooks install --agent codex
    call hooks-uninstall hooks uninstall
    call plugin-enable config plugin enable herdr
    call plugin-disable config plugin disable herdr
    call plugin-remove config plugin remove herdr
    # No Worker is enrolled in this home.
    call setup-noninteractive setup --yes --agent codex
    mkdir -p "$fresh/xdg/azami"
    printf "version = 1\nserver_url = 'https://127.0.0.1:1'\n" > "$fresh/xdg/azami/config.toml"
    call worker-forget worker forget https://127.0.0.1:1
    call operator-forget operator forget
    cat > "$fresh/server.toml" <<CONFIG
listen = "127.0.0.1:7420"
health_port = 7421
database_url = "sqlite://$fresh/ledger.sqlite?mode=rwc"
tls_cert = "$output/fixture-ca.pem"
tls_key = "$output/fixture-key.pem"
tls_ca = "$output/fixture-ca.pem"
CONFIG
    call server-migrate-fresh-sqlite server migrate --config "$fresh/server.toml"
    call server-trust-export server trust-export https://localhost:7420 --config "$fresh/server.toml"
    (
        cd "$fresh"
        env -i HOME="$fresh/home" XDG_CONFIG_HOME="$fresh/xdg" \
            "$cli" --lang en server trust-export https://localhost:7420 \
            --config "$fresh/server.toml" --json > "$fresh/trust.json"
    )
    call worker-trust-import worker trust-import "$fresh/trust.json"
    i=$((i + 1))
done
