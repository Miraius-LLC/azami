#!/bin/sh
set -eu
# Group by case and outcome, then sort by time for nearest-rank statistics.
printf 'case\texit\tfirst_ms\twarm_n\tp50_ms\tp95_ms\tmin_ms\tmax_ms\twarm_first_half_p50_ms\twarm_second_half_p50_ms\n'
awk -F '\t' 'NR>1 && NF==4 {print $1, $3, $2, $4}' "$1" |
    LC_ALL=C sort -k1,1 -k2,2n -k4,4n |
    awk '
        function median(values, count) {
            return (count % 2 ? values[(count+1)/2] : (values[count/2]+values[count/2+1])/2) / 1000000
        }
        function report() {
            if (key == "") return
            printf "%s\t%s\t%s\t%d", name, status, first, n
            if (n) {
                rank = int((95*n+99)/100)
                printf "\t%.3f\t%.3f\t%.3f\t%.3f", median(warm,n), warm[rank]/1000000, warm[1]/1000000, warm[n]/1000000
                if (a) printf "\t%.3f", median(half_a,a); else printf "\tNA"
                if (b) printf "\t%.3f", median(half_b,b); else printf "\tNA"
            } else printf "\tNA\tNA\tNA\tNA\tNA\tNA"
            printf "\n"
        }
        {
            if (key != $1 SUBSEP $2) {
                report()
                name=$1; status=$2; key=$1 SUBSEP $2
                first="NA"; n=a=b=0
            }
            if ($3 == 0) first=sprintf("%.3f", $4/1000000)
            else {
                warm[++n]=$4
                if ($3<=10) half_a[++a]=$4; else half_b[++b]=$4
            }
        }
        END { report() }
    '
