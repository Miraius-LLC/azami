BEGIN { FS = OFS = "\t" }
FNR == NR {
    if (FNR > 1) {
        form = $1 FS $2
        key = form FS $3
        prior_seen[form] = 1
        prior_p50[key] = $6
        prior_p95[key] = $7
        prior_n[key] = $4
        prior_revision[key] = $12
    }
    next
}
FNR == 1 {
    print $0, "server_flavor", "baseline_revision", "baseline_p50_ms", "baseline_p95_ms", "baseline_n", "slowdown"
    next
}
{
    form = $1 FS $2
    key = form FS $3
    flavor = "local"
    if ($1 ~ /^(live|focus-live|team-show-diagnostic)\.tsv$/) flavor = "deployed-pg19"
    if ($2 == "node-show-service") flavor = "local-macos-service"
    if ($1 ~ /^(team|admin|request|focus-pg|offline-pg)\.tsv$/) flavor = "isolated-pg19"
    mark = "-"
    if (key in prior_n) {
        p50 = $6 - prior_p50[key]
        p95 = $7 - prior_p95[key]
        slower_p50 = p50 >= 10 && $6 >= 1.2 * prior_p50[key]
        slower_p95 = p95 >= 10 && $7 >= 1.2 * prior_p95[key]
        if (slower_p50 && slower_p95) mark = "p50,p95"
        else if (slower_p50) mark = "p50"
        else if (slower_p95) mark = "p95"
    } else if (form in prior_seen) {
        mark = "different-exit"
    }
    print $0, flavor, (key in prior_n ? prior_revision[key] : "-"),
        (key in prior_n ? prior_p50[key] : "-"), (key in prior_n ? prior_p95[key] : "-"),
        (key in prior_n ? prior_n[key] : "-"), mark
}
