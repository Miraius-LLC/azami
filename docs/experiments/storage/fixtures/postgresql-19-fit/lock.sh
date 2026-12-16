# Run inside run.sh's private cluster and keep only numeric observations.
key='1096433997, 1'
lock="SELECT pg_advisory_xact_lock($key)"
counter() {
    db -F ',' -c "SELECT '$1', waits, round(wait_time::numeric, 2) FROM pg_stat_lock WHERE locktype = 'advisory'"
}

printf 'stage,waits,wait_ms\n' > "$output/lock.csv"
counter baseline >> "$output/lock.csv"
mkfifo "$scratch/holder"
db < "$scratch/holder" > "$scratch/holder.out" 2>&1 &
holder=$!
exec 3>"$scratch/holder"
printf '%s\n' "BEGIN; $lock;" >&3

poll() {
    tries=0
    while [ "$tries" -lt 50 ]; do
        if [ "$(db -c "$1")" = t ]; then return; fi
        tries=$((tries + 1))
        sleep 0.1
    done
    return 1
}

poll "SELECT EXISTS (SELECT FROM pg_locks WHERE locktype='advisory' AND granted AND classid=1096433997 AND objid=1)"
status=0
db -v VERBOSITY=verbose -c "BEGIN; SET LOCAL lock_timeout='100ms'; $lock; COMMIT" \
    > "$scratch/timeout.out" 2>&1 || status=$?
test "$status" -ne 0
grep -q '55P03' "$scratch/timeout.out"
printf 'Timed-out contender: exit=%s SQLSTATE=55P03\n' "$status" > "$output/lock-outcome.txt"
counter timeout >> "$output/lock.csv"

db -c "BEGIN; SET LOCAL deadlock_timeout='200ms'; $lock; COMMIT" \
    > "$scratch/waiter.out" 2>&1 3>&- &
waiter=$!
poll "SELECT EXISTS (SELECT FROM pg_locks WHERE locktype='advisory' AND NOT granted AND classid=1096433997 AND objid=1 AND cardinality(pg_blocking_pids(pid)) = 1)"
printf 'Waiting contender: advisory lock and one blocker observed\n' >> "$output/lock-outcome.txt"
sleep 1
printf 'COMMIT;\n' >&3
exec 3>&-
wait "$holder"
holder=
wait "$waiter"
counter acquired >> "$output/lock.csv"
awk -F, 'NR == 2 {base = $2} NR == 3 && $2 != base {exit 1} NR == 4 && ($2 != base+1 || $3 < 1000) {exit 1} END {if (NR != 4) exit 1}' "$output/lock.csv"
