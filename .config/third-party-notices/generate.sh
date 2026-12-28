#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

cd "$(dirname "$0")/../.."
output=THIRD-PARTY-NOTICES.txt
if [[ $# -gt 1 || ( $# -eq 1 && $1 != --check ) ]]; then
    printf 'Usage: %s [--check]\n' "$0" >&2
    exit 2
fi

mkdir -p target
scratch=$(mktemp -d target/third-party-notices.XXXXXX)
trap 'rm -f "${scratch:?}/"{licenses,metadata,extra,all}.json "${scratch:?}/"{graph,notices.txt}; rmdir "${scratch:?}"' EXIT

cargo about generate --locked --fail --format json \
    --manifest-path apps/azami/Cargo.toml --config .config/cargo-about.toml \
    > "$scratch/licenses.json"
if ! jq -e '.licenses | length > 0' "$scratch/licenses.json" >/dev/null; then
    printf 'No dependency license texts were collected.\n' >&2
    exit 1
fi
if ! jq -e -f .config/third-party-notices/check-mit.jq "$scratch/licenses.json" >/dev/null; then
    printf 'Review MIT entries without upstream attribution and the windows-permissions 0.2.4 exception.\n' >&2
    exit 1
fi

# Cargo's per-target graph includes the Apple Keychain dependencies that
# cargo-about 0.9.3 omits. Require a packaged license for any missing entry.
for platform in x86_64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc; do
    cargo tree --locked --package azami --target "$platform" --edges normal \
        --prefix none --format '{p}' | awk '{ print $1 " " $2 }'
done > "$scratch/graph"
cargo metadata --locked --format-version 1 > "$scratch/metadata.json"
jq -r --rawfile graph "$scratch/graph" --slurpfile gathered "$scratch/licenses.json" '
    ($graph | split("\n") | map({key: ., value: true}) | from_entries) as $normal |
    ([$gathered[0].licenses[].used_by[].crate | "\(.name) v\(.version)"]) as $covered |
    .packages[] | "\(.name) v\(.version)" as $key |
    select(.source != null and $normal[$key] and ($covered | index($key) | not)) |
    [.name, .version, (.license // "-"), .manifest_path] | @tsv
' "$scratch/metadata.json" |
    while IFS=$'\t' read -r crate version license manifest; do
        text_file="${manifest%/Cargo.toml}/LICENSE-APACHE"
        if [[ "$license" != 'MIT OR Apache-2.0' || ! -s "$text_file" ]]; then
            printf 'Review the missing license for %s %s (%s).\n' "$crate" "$version" "$license" >&2
            exit 1
        fi
        jq -c --arg name "$crate" --arg version "$version" \
            --arg manifest "$manifest" --rawfile text "$text_file" -n '
            {id: "Apache-2.0", name: "Apache License 2.0", text: $text,
             used_by: [{crate: {name: $name, version: $version, manifest_path: $manifest}}]}
        '
    done > "$scratch/extra.json"
jq --slurpfile extra "$scratch/extra.json" '
    .licenses += $extra |
    .licenses |= (group_by([.id, .text]) | map(
        .[0] + {used_by: (map(.used_by[]) | unique_by([.crate.name, .crate.version]))}
    ))
' "$scratch/licenses.json" > "$scratch/all.json"

dbus_attributions() {
    local directory=$1 source
    printf '%s\n' \
        'D-Bus 1.14.4 (statically linked on Linux): AFL-2.1 is selected for' \
        'the C library. The Tcl-derived code retains its own license.' \
        'Corresponding vendored source (vendor/dbus) and build recipe:' \
        'https://static.crates.io/crates/libdbus-sys/libdbus-sys-0.2.7.crate' \
        'Upstream release: https://dbus.freedesktop.org/releases/dbus/dbus-1.14.4.tar.xz' ''

    # The pinned crate lists its Linux C inputs in these three arrays.
    awk '
        /^const (SOURCE_FILES|INTERNAL_FILES|UNIX_SOURCES):/ { in_sources=1; next }
        /^\];/ { in_sources=0 }
        in_sources && /^[[:space:]]+"\.\/vendor\/dbus\/dbus\/[^"]+\.c",$/ {
            sub(/^[[:space:]]+"\.\//, ""); sub(/",$/, ""); print
        }
    ' "$directory/build_vendored.rs" |
        while IFS= read -r source; do
            printf '%s\n\n' "$source"
            awk '/^#/ { exit } { print }' "$directory/$source"
        done

    for source in "$directory"/vendor/dbus/dbus/*.h; do
        printf '%s\n\n' "${source#"$directory"/}"
        awk '/^#/ { exit } { print }' "$source"
    done
}

{
    printf '%s\n\n' 'Third-party notices for Azami'
    printf '%s\n' \
        'This file covers the dependencies of the Azami binary for Linux x86-64,' \
        'macOS arm64, and Windows x64 (MSVC). Licenses are grouped by' \
        'the dependency versions to which they apply. Upstream NOTICE and' \
        'copyright files are reproduced in the last section.' ''

    jq -r '
        .licenses | sort_by(.id, .text)[] |
        select(.id != "MIT" or .source_path != null) |
        "\(.name) (\(.id))",
        ("Applies to: " + ([.used_by[].crate | "\(.name) \(.version)"] | unique | join(", "))),
        "", .text, ""
    ' "$scratch/all.json"

    printf '%s\n' \
        'MIT License (MIT)' \
        'Applies to: windows-permissions 0.2.4' '' \
        'The published Cargo.toml declares license = "MIT".' \
        'Published authors field: authors = ["Daniel Dulaney <dan@dulaney.xyz>"]' \
        'Upstream repository: https://github.com/danieldulaney/windows-permissions-rs' \
        'Upstream commit: 8740e4efbd88dd01046ad9c169894f3a52eb6e2c' \
        'Checked 2026-12-28: the published crate and that upstream revision' \
        'contain no LICENSE file. The standard MIT permission text follows.' ''
    awk '/^Permission is hereby granted/ { text = 1 } text { print }' LICENSE
    printf '\n'

    printf '%s\n' 'Upstream notices, copyright files, and bundled component licenses' ''
    jq -r '
        [.licenses[].used_by[].crate] | unique_by(.name, .version)[] |
        [.name, .version, (.manifest_path | sub("/Cargo.toml$"; ""))] | @tsv
    ' "$scratch/all.json" |
        while IFS=$'\t' read -r crate version directory; do
            case "$crate" in
                libdbus-sys)
                    if [[ "$version" != 0.2.7 || ! -s "$directory/vendor/dbus/COPYING" || \
                          ! -s "$directory/vendor/dbus/dbus/dbus-hash.c" ]]; then
                        printf 'Review the vendored D-Bus licenses for %s %s.\n' "$crate" "$version" >&2
                        exit 1
                    fi
                    dbus_attributions "$directory"
                    ;;
                regex-syntax)
                    if [[ ! -s "$directory/src/unicode_tables/LICENSE-UNICODE" ]]; then
                        printf 'Review the Unicode table license for %s %s.\n' "$crate" "$version" >&2
                        exit 1
                    fi
                    ;;
            esac
            find "$directory" -type f \( -iname 'notice' -o -iname 'notice.*' \
                -o -iname 'notice-*' -o -iname 'notice_*' \
                -o -iname 'copyright' -o -iname 'copyright.*' \
                -o -iname 'third-party-notices*' -o -iname 'license*' \
                -o -iname 'copying*' \) -print | sort |
                while IFS= read -r notice; do
                    relative=${notice#"$directory"/}
                    case "$crate:$relative" in
                        libdbus-sys:vendor/dbus/cmake/modules/COPYING-CMAKE-SCRIPTS)
                            # Linux builds the library with cc, without these CMake modules.
                            continue
                            ;;
                        libdbus-sys:vendor/dbus/COPYING|regex-syntax:src/unicode_tables/LICENSE-UNICODE|\
                        ring:third_party/fiat/LICENSE|ring:src/polyfill/once_cell/LICENSE-*|\
                        tracing-core:src/spin/LICENSE)
                            ;;
                        *)
                            case "$relative" in
                                */[Ll][Ii][Cc][Ee][Nn][Ss][Ee]*|*/[Cc][Oo][Pp][Yy][Ii][Nn][Gg]*)
                                    printf 'Review bundled license %s %s: %s\n' "$crate" "$version" "$relative" >&2
                                    exit 1
                                    ;;
                                LICENSE-UNICODE) ;;
                                [Ll][Ii][Cc][Ee][Nn][Ss][Ee]*|[Cc][Oo][Pp][Yy][Ii][Nn][Gg]*)
                                    # Root crate licenses are selected by cargo-about.
                                    continue
                                    ;;
                            esac
                            ;;
                    esac
                    printf '%s %s — %s\n\n' "$crate" "$version" "$relative"
                    cat "$notice"
                    printf '\n\n'
                done
        done
} | awk '
    { sub(/[[:blank:]\r]+$/, "") }
    !length($0) { blank++; next }
    { while (blank > 0) { print ""; blank-- } print }
' > "$scratch/notices.txt"

if [[ ${1-} == --check ]]; then
    if ! cmp -s "$output" "$scratch/notices.txt"; then
        printf '%s is out of date. Run mise run third-party-notices.\n' "$output" >&2
        exit 1
    fi
else
    mv "$scratch/notices.txt" "$output"
fi
