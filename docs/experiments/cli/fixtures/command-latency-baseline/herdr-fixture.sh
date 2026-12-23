#!/bin/sh
set -eu
if [ "$1" = --version ]; then
    printf 'herdr 0.9.5\n'
    exit 0
fi
case "$2" in
    list)
        if [ -f "$HOME/manifest" ]; then
            read -r manifest < "$HOME/manifest"
            read -r enabled < "$HOME/enabled"
            printf '{"result":{"plugins":[{"manifest_path":"%s","enabled":%s,"source":{"kind":"local"}}]}}\n' "$manifest" "$enabled"
        else
            printf '{"result":{"plugins":[]}}\n'
        fi
        ;;
    link)
        [ -f "$3" ]
        if [ "$4" = --enabled ]; then enabled=true; else enabled=false; fi
        printf '%s\n' "$enabled" > "$HOME/enabled"
        printf '%s\n' "$3" > "$HOME/manifest"
        ;;
    enable|disable)
        [ "$3" = azami ] && [ -f "$HOME/manifest" ]
        if [ "$2" = enable ]; then enabled=true; else enabled=false; fi
        printf '%s\n' "$enabled" > "$HOME/enabled"
        ;;
    unlink)
        [ "$3" = azami ]
        rm "$HOME/manifest" "$HOME/enabled"
        ;;
    *) exit 1 ;;
esac
