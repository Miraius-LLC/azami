#!/bin/sh
set -eu
if [ "$#" -ne 5 ]; then
    printf 'Usage: sh summarize-round-trips.sh CENSUS.md COVERAGE.tsv PG.tsv SQLITE.tsv LOCAL.tsv\n' >&2
    exit 2
fi
historical=$1 coverage=$2 pg=$3 sqlite=$4 local=$5
awk -v historical="$historical" -v coverage="$coverage" -v pg="$pg" -v sqlite="$sqlite" -v local="$local" '
    function clean(value) {gsub(/^[[:space:]]+|[[:space:]]+$/, "", value); return value}
    function sql(c, s) {return c+s}
    function add(value, next_value) {
        if (value=="") return next_value
        if (!index("; " value "; ", "; " next_value "; ")) return value "; " next_value
        return value
    }
    FILENAME==historical {
        if (/^\| Command \| Base median/) in_table=1
        else if (!/^\|/) in_table=0
        else if (in_table && !/^\| ---/) {
            split($0, cell, "|")
            command=clean(cell[2])
            if (command=="task wait (ready)") command="task wait"
            if (command=="message write (send)") command="message write"
            if (command=="message read (inbox)") command="message read"
            if (command=="--version") command="version"
            old[command]=clean(cell[4]) " / " clean(cell[5]) " / " clean(cell[6])
        }
        next
    }
    FILENAME==pg || FILENAME==sqlite {
        if (FNR==1) next
        split($0, row, "\t")
        name=row[1]
        command=name
        gsub(/-/, " ", command)
        if (name ~ /^message-read-/ || name=="message-history") command="message read"
        if (name=="message-list-sent") command="message list"
        if (name ~ /^task-write-/) command="task write"
        text=row[2] " / " row[3] " / " sql(row[4], row[5])
        edge=row[6]+row[7]+row[8]
        external=(edge ? edge " Herdr" : "0 Herdr") ", " row[9] " relay probes"
        if (FILENAME==pg) {
            now[command]=add(now[command],text)
            calls[command]=add(calls[command],external)
        } else {
            ref[command]=add(ref[command],row[2] " / " row[3] " / —")
        }
        next
    }
    FILENAME==local {
        if (FNR==1) next
        split($0,row,"\t")
        name=row[1]
        command=name
        gsub(/-/, " ", command)
        if (name=="root-help") command="help"
        edge=row[5]+row[6]+row[7]
        external=edge " Herdr, " row[8] " launchctl, " row[9] " managed IPC, " row[10] " Codex child"
        now[command]="Local " row[3] " / " row[4] " / 0"
        calls[command]=add(calls[command],external)
        next
    }
    FILENAME==coverage {
        if (FNR==1) {
            print "command\tDec 16 connections / requests / SQL\tNow PG connections / RPCs / SQL\tSQLite reference connections / RPCs / SQL\tMeasured external calls\tRuntime coverage"
            next
        }
        split($0,row,"\t")
        command=row[1]
        print command "\t" (old[command]!="" ? old[command] : "—") "\t" (now[command]!="" ? now[command] : "—") "\t" (ref[command]!="" ? ref[command] : "—") "\t" (calls[command]!="" ? calls[command] : "—") "\t" row[3]
        seen[command]=1
    }
    END {
        if (!seen["version"] && now["version"]!="")
            print "version\t" old["version"] "\t" now["version"] "\t—\t" calls["version"] "\tLocal flag"
    }
' "$historical" "$pg" "$sqlite" "$local" "$coverage"
