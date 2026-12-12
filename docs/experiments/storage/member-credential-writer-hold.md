# Member credential writer hold time

## Trial records

- **Adopted — incremental Member credential revalidation on ordinary Run updates.** Target: `packages/storage/src/ledger.rs:785` at baseline `7a1da718f614780abcda738f8d6629634ac9e6e7` and `packages/storage/src/ledger.rs:786` at reviewed candidate `33bdc3ca008a290f5134487aa242dbf647a68dbf` (landed as `9629f42136e7b549e4ee3b646ffe5cd9d1bcfc47`); inline probe and ordered v1 fixture are in Reproduction. Conditions: AMD Ryzen 9 9955HX/Linux, client on CPU 30 and local PostgreSQL on CPU 28, bundled SQLite and PostgreSQL 19.0, one timed client; shared-host one-minute load 73.06–78.03 for baselines and 55.88–65.34 for comparison. VM: No machine conditions recorded. Result: baseline A/A median absolute differences 0.043–22.046 ms across 24 pairs per backend, history size and sequence; 48 comparison blocks per row (96 calls per condition per build). Median paired excess reductions at 1,000 / 10,000 Events were 9.440 / 102.370 ms for SQLite and 4.715 / 88.265 ms for PostgreSQL. Reason: both 10,000-Event cohorts met the 20 ms criterion and preserved replay outcomes. Machine dependence: absolute timings are local to the tested host and backends; production effects are undetermined. The fixture payload, measurement executable, and original process output SHA-256 values are recorded separately below.

## Preregistered protocol

Measure how long credential issuance owns the Ledger writer when a Run advances
after the Server reads the Member seat. The baseline is
`7a1da718f614780abcda738f8d6629634ac9e6e7`. Test SQLite and PostgreSQL 19.0
with exactly 1,000 and 10,000 Events per Run and the same
`Storage::with_member_credential_snapshot` entry point. Compare an unchanged
sequence with a sequence one Event behind. The extra Event is an Assignment
with the same seat. Both requests must invoke the same issuance callback and
return the same success. Treat any setup failure or mismatched outcome as a
failed cohort and retain its output.

A synthetic Run contains a start, a bound coordinator seat, and distinct
Assignments with empty touching. The callback checks the same active
coordinator Role and binding. The measurement build instruments the interval
from return of `begin_ledger_write` to return of the writer transaction's
`finish`, using a monotonic clock. This excludes acquiring the writer and the
upstream Run read. It includes authentication, the bounded issuance callback,
and commit or rollback acknowledgement. For PostgreSQL, the end boundary
includes return transit from the database. The Server's HTTP exchange and
execution of the real issuance callback are outside the timed workload.

Run on Linux x86-64 with the locked Rust release profile, a current-thread
runtime, one measurement process per backend, and localhost PostgreSQL over
a private Unix socket or a local SQLite file. Pin the measurement process
and its SQLite worker to CPU 30, and PostgreSQL to CPU 28. PostgreSQL and
SQLite have independent fresh fixture files. Warm each condition six times.
For each history length collect 24 serial four-call blocks. Alternate the
order of two stale calls and two fresh calls across blocks. Report each
condition separately and use the paired stale calls and paired fresh calls
as A/A checks. Keep every sample, with no outlier exclusions. Check the
fixture digest, outcomes, executable digest, and environment before interpreting
the results. Descriptive tails from this sample do not establish production
percentiles.

A 10,000-Event median of at least 20 ms of additional writer occupancy,
exceeding three times the median absolute stale A/A difference, justifies
prototyping a narrower read. Treat the threshold as a local responsiveness
budget for operations queued on the same writer. If the paired effect is
smaller, retain the current implementation unless a representative workload
shows a material delay. A qualifying optimization must preserve both success
and rejection behavior and remove the observed excess in matched A/B trials.
Real-world frequency of this race and end-to-end operator latency remain
unmeasured. Limit concurrent compilation to eight jobs and use one timed
client at a time. Keep timings descriptive if background host load makes
the comparison inconclusive.

## Baseline results

Measured on 2026-12-12 on an AMD Ryzen 9 9955HX, Linux 7.3.6-3-cachyos,
with Rust 1.100.1 and SQLx 0.9.1. The host was shared. One-minute load
was 78.03 before SQLite, 75.39 between cohorts, and 73.06 after PostgreSQL.
No experiment-owned builds were running during timing. SQLite used its
bundled engine. PostgreSQL 19.0 ran against an isolated data directory
and Unix socket. The captured test binary SHA-256 was
`e88594b4846ba7b8b3bbcdc8faa60233938acd3e8b68a0efd8adfeedc198f835`.

Each row has 48 completed timing samples after six warm-ups. Both backends
completed all planned calls with identical issuance results. A/A noise is
the median absolute difference of the two calls of a condition within a
block. The excess is the median of the difference between the two
condition means in each block. All times are milliseconds.

| Backend | Events | Sequence | Min | P50 | P95 | P99 | A/A noise | Paired excess |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SQLite | 1,000 | Fresh | 0.019 | 0.126 | 0.255 | 0.293 | 0.043 | |
| SQLite | 1,000 | Stale | 5.978 | 8.754 | 10.994 | 12.331 | 1.130 | 8.516 |
| SQLite | 10,000 | Fresh | 0.022 | 0.149 | 0.298 | 0.382 | 0.051 | |
| SQLite | 10,000 | Stale | 84.819 | 107.606 | 166.614 | 194.641 | 13.561 | 109.194 |
| PostgreSQL | 1,000 | Fresh | 0.707 | 3.330 | 7.005 | 9.108 | 1.446 | |
| PostgreSQL | 1,000 | Stale | 9.845 | 16.420 | 29.674 | 35.011 | 2.622 | 14.750 |
| PostgreSQL | 10,000 | Fresh | 0.462 | 2.681 | 14.168 | 25.437 | 1.552 | |
| PostgreSQL | 10,000 | Stale | 57.099 | 90.779 | 190.899 | 220.603 | 22.046 | 95.010 |

The 10,000-Event excess passed the preregistered threshold on both
backends. These measurements quantify writer occupancy in the synthetic
race. The frequency and latency impact in deployed Runs were unmeasured.

Fixture identity is the SHA-256 of the ordered v1 transition payloads,
with one trailing LF per payload. Both databases produced the same digests.

| Events | SHA-256 |
| ---: | --- |
| 1,000 | `a8f6c4dc7d50acc075eb7d192aeeb531b2775f32a0e3ec1eff62a8b02107836d` |
| 10,000 | `977b3d23184578e882763a22da4abbae86c7d0e9d317bc42d99b4a404412e8b0` |

The first fixture build failed before collecting samples. The follow-up
encoded the fixture digest as hex and used a checked conversion for Event
timestamps. Both measurement cohorts then exited 0. PostgreSQL was stopped
after collection and the private socket directory was removed.

### Reproduction

In a disposable checkout at the baseline, add the probe below to the end of
`packages/storage/src/ledger.rs` under a `#[cfg(test)]`
`mod credential_writer_measurement { use super::*; /* probe */ }`.
In `with_member_credential_snapshot`, add
`#[cfg(test)] let writer_started = std::time::Instant::now();` immediately
after `begin_ledger_write().await?`. Replace the final
`transaction.finish(outcome).await` with these lines:

```rust
let result = transaction.finish(outcome).await;
#[cfg(test)]
if std::env::var_os("AZAMI_SEAT_MEASUREMENT_BACKEND").is_some() {
    println!("hold_ns,{}", writer_started.elapsed().as_nanos());
}
result
```

Build the test binary with the following command.

```sh
mise exec -- cargo test --locked --release -j 8 -p azami-storage \
  --lib --no-run --message-format=json
```

Use the compiler artifact for `azami_storage` as `binary`. Run the SQLite
cohort with the command below.

```sh
AZAMI_SEAT_MEASUREMENT_BACKEND=sqlite taskset -c 30 "$binary" \
  --exact ledger::credential_writer_measurement::measure_member_credential_writer \
  --ignored --nocapture --test-threads=1
```

For PostgreSQL, start version 19.0 on CPU 28 with a fresh data directory
and a private Unix socket. Create a disposable database and set
`AZAMI_TEST_POSTGRES_URL` to its socket connection URL and
`AZAMI_TEST_POSTGRES_DISPOSABLE=1`. Set `AZAMI_SEAT_MEASUREMENT_BACKEND=postgres`
and repeat the same invocation. Use a fresh database for each process.

<details>
<summary>Baseline probe source</summary>

```rust
#[tokio::test]
#[ignore = "manual credential writer timing"]
async fn measure_member_credential_writer() {
    use sha2::{Digest, Sha256};

    let sqlite = tempfile::tempdir().unwrap();
    let url = match std::env::var("AZAMI_SEAT_MEASUREMENT_BACKEND").unwrap().as_str() {
        "sqlite" => format!("sqlite://{}?mode=rwc", sqlite.path().join("ledger.db").display()),
        "postgres" => crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap(),
        _ => panic!("unknown measurement backend"),
    };
    let storage = Storage::connect(&url).await.unwrap();
    storage.migrate(crate::MigrationMode::Explicit).await.unwrap();

    let origin = "https://measurement.example.test";
    let member = MemberId("lead-member".into());
    let role = RoleId("lead".into());
    let binding = SeatBinding {
        node_id: "measurement-node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let worker = [23; 32];
    assert!(storage.create_worker_pairing(
        &binding.node_id, origin, &[22; 32], std::time::Duration::from_secs(300),
    ).await.unwrap());
    assert_eq!(
        storage.redeem_worker_pairing(origin, &[22; 32], &worker).await.unwrap(),
        crate::workers::WorkerPairingOutcome::Enrolled(binding.node_id.clone()),
    );

    let first = include_str!("../tests/fixtures/ledger-v1.jsonl").lines().next().unwrap();
    let RunTransition::Start(start) = v1::decode(first).unwrap() else {
        panic!("fixture starts a Run");
    };
    let operator = SeatingActor::Operator { operator_id: "operator".into() };
    let actor = LedgerActor {
        member: Some(member.clone()),
        role: Some(role.clone()),
        session_id: Some(binding.session_id.clone()),
    };

    for length in [1_000, 10_000] {
        let run = RunId(format!("measurement-{length}"));
        let mut hasher = Sha256::new();
        let mut transaction = storage.begin_ledger_write().await.unwrap();
        for index in 0..length {
            let event_id = format!("{}-{index}", run.0);
            let transition = match index {
                0 => RunTransition::StartWithSeating {
                    start: start.clone(),
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: 1,
                },
                1 => RunTransition::ChangeSeat(SeatingChange::Add {
                    role: role.clone(), member: member.clone(), binding: binding.clone(),
                }),
                _ => RunTransition::IssueAssignment {
                    by: member.clone(),
                    assignment: Assignment {
                        id: AssignmentId(event_id.clone()),
                        member: member.clone(),
                        summary: "Measure writer hold time".into(),
                        touching: vec![],
                        acceptance: vec!["Fixture stays stable".into()],
                    },
                },
            };
            hasher.update(v1::encode(&transition).unwrap().as_bytes());
            hasher.update(b"\n");
            let command = if index <= 1 { format!("{}-0", run.0) } else { event_id.clone() };
            let entry = NewLedgerEvent {
                event_id,
                occurred_at: i64::try_from(index).unwrap(),
                source_at: None,
                actor: if index <= 1 { LedgerActor::default() } else { actor.clone() },
                node_id: None,
                command_id: Some(command),
                causation_id: None,
                event: RunEvent { run: run.clone(), transition },
            };
            append(transaction.connection(), &entry, (index <= 1).then_some(&operator), None, None)
                .await.unwrap();
        }
        transaction.finish(Ok(())).await.unwrap();
        let history = storage.read_run_events(&run).await.unwrap();
        assert_eq!(history.len(), length as usize);
        let newest = history.last().unwrap().sequence;
        let previous = history[history.len() - 2].sequence;
        let verify = |current: &Run| {
            !current.is_ended() && current.occupant(&role) == Some(&member)
                && current.seat_binding(&member) == Some(&binding)
        };
        let projected = Run::replay(&history.into_iter().map(|row| row.entry.event).collect::<Vec<_>>()).unwrap();
        assert!(verify(&projected));
        println!("fixture,{length},{}", hex::encode(hasher.finalize()));
        let invoke = |sequence| storage.with_member_credential_snapshot(
            (&run, sequence), &binding.node_id, origin, &worker, verify, || "issued",
        );
        for iteration in 0..6 {
            for (label, sequence) in [("fresh", newest), ("stale", previous)] {
                println!("sample,{length},warmup,{iteration},{label}");
                assert_eq!(invoke(sequence).await, Ok("issued"));
            }
        }
        for trial in 0..24 {
            let order = if trial % 2 == 0 {
                [("fresh", newest), ("fresh", newest), ("stale", previous), ("stale", previous)]
            } else {
                [("stale", previous), ("stale", previous), ("fresh", newest), ("fresh", newest)]
            };
            for (label, sequence) in order {
                println!("sample,{length},timed,{trial},{label}");
                assert_eq!(invoke(sequence).await, Ok("issued"));
            }
        }
    }
}
```

</details>

### Baseline samples

Durations are nanoseconds in encounter order for each condition. Consecutive
pairs in each timed row belong to the same block. No samples were excluded.

<details>
<summary>Raw baseline samples</summary>

```text
backend,events,phase,sequence,hold_ns...
sqlite,1000,warmup,fresh,269703,173956,149180,194994,193441,185958
sqlite,1000,warmup,stale,7954672,7128437,7142877,6696392,10690113,8371672
sqlite,1000,timed,fresh,195576,165679,202808,126686,89696,132988,267259,68578,25237,19165,138109,129973,125906,82224,167764,140342,90118,64612,198571,137629,136585,101591,169246,100508,80980,101609,293188,189775,119233,109645,255457,150461,133209,122480,183022,133099,74150,37900,212598,91721,34785,92072,206215,110939,81954,41157,170729,45155
sqlite,1000,timed,stale,8626407,7305628,8189861,8881503,7857150,9223842,7446221,9761117,5977518,6574885,7364108,7532174,7233174,6423891,7727788,9922169,8556857,9976790,9828823,10117102,6182201,7311480,7409444,7596332,6894351,9871834,12330928,10994151,11933375,10049336,8067533,8492607,10817682,10064544,10976158,9845244,9159483,9760076,8442152,10434976,7938171,9745658,8956994,8454867,9187295,10131680,9440968,7742667
sqlite,10000,warmup,fresh,241061,261600,295743,355894,262080,254304
sqlite,10000,warmup,stale,105728898,102796378,137371747,134198569,105862207,110134388
sqlite,10000,timed,fresh,199923,205905,297446,233787,100419,45125,279873,130915,77074,93656,247953,195025,120665,110686,214512,167584,108343,110317,297796,192399,132988,95126,228959,74880,31528,21681,241091,289580,210975,201657,241081,136075,84539,161492,382014,106981,37990,69120,237284,111448,132558,133039,262450,202258,64109,45064,318675,245730
sqlite,10000,timed,stale,119511718,103088995,105753784,91778715,106344387,97437336,92672674,86281604,84819233,94222149,95874818,90024497,99411996,86035334,92235278,97167551,111850595,104229626,113380454,137641532,140572759,126899813,107249419,128945604,107438323,113529713,105025604,110016779,112624602,95387568,89315352,94203735,111248169,144564215,194640957,98310137,159961362,179541846,127276708,146042617,107773989,149679252,137006656,125528189,100799058,114247984,166613802,131631933
postgres,1000,warmup,fresh,3641102,845329,1496917,5649905,3507553,6243425
postgres,1000,warmup,stale,17299591,8054929,16900165,21268146,21596018,24655004
postgres,1000,timed,fresh,4996004,1340064,4686155,4642905,5286587,3821099,6201556,7004697,5931310,3236968,1999045,3191503,4972411,3236316,3681519,6346207,3006087,3413788,1936899,2435071,1967196,2604326,2887636,5732360,4969825,3437752,707272,2778361,7317151,3387388,848455,2752122,1593136,2006278,3924342,2497236,3037335,3230827,3770573,3689674,3523163,9107736,2977653,3482216,3273046,2757362,5254047,836383
postgres,1000,timed,stale,18508770,18496858,19333492,31923554,22551283,23679662,14648679,14901612,22268816,16484739,27029029,16347693,12096730,13149759,35010982,23195638,13390618,10434133,12531603,11839941,24844509,9845034,17393838,15849953,23308338,16354827,26635674,12002073,13220720,10933187,12730845,12758797,12798391,10596157,11445164,11275116,13245948,21775864,12012955,28306486,18736586,20593606,18494444,17378780,20493879,26820681,29673952,12831855
postgres,10000,warmup,fresh,2384766,2066251,910109,1641397,695809,630568
postgres,10000,warmup,stale,79765309,81339310,78966916,73552161,65921714,71923046
postgres,10000,timed,fresh,2652476,581025,3009162,3008722,543044,3811121,1078966,4802683,2796706,2013221,942732,461763,542383,635257,3732013,4267121,2816081,3216089,14168202,25436975,14424820,10791983,5218870,4551073,2520580,3003231,2762671,900303,2590479,886426,4356931,1258461,2442404,1800033,2710253,744251,3526209,1686952,2795923,2428287,4467558,2812935,943863,777212,494172,1944172,5045457,874213
postgres,10000,timed,stale,76442892,78076723,86182638,78050855,88448623,110787559,91798160,69146429,120569737,108643634,155605324,57098541,64805359,88105993,128328892,104703241,130746008,108993919,88060137,163046657,107346260,92499111,114927424,161620002,171444658,197913049,190898965,158601383,90220734,98413651,118434808,90865597,87056712,86617742,64021976,64638787,88386937,118813174,220602542,90692595,91295001,86559323,77437540,77809104,74050582,81545666,71033495,72992354
```

</details>

Original sqlite test output SHA-256: `dd2400b250d18b554898aa4ed0a1e39fe3ceaec13b04d393287b6c176911f821`.

Original postgres test output SHA-256: `14b0dc884c066836fe7730f5abfc12e01153a5365f8babd03ba58090ad85ea8d`.

## Candidate comparison plan

After the baseline passed the threshold, register a candidate that uses the
Run already loaded at the seat read. Read only Events committed after that
snapshot. Apply ordinary Assignment and Report updates with the existing Run
validation, then compare the target seat. Use exact full replay when the suffix
includes a seating batch, an end, a Receipt, or any other Event outside that
incremental contract. No index, schema, or persistent projection changes.

Repeat the registered fixture and sampling conditions, alternating full
process order per backend in SQLite A/B/B/A and PostgreSQL B/A/A/B order.
Use a fresh database for each process. The A binary is the frozen baseline.
The B probe reconstructs the appropriate Run snapshot once, before sampling,
and copies it before each timed call so the storage operation can own it.
The copy is outside the timed boundary and represents input creation in
the probe. Production already owns the loaded Run and does not copy it.
Require equivalent fixture digests and outcomes, equivalence of the
incremental and full replay projections on both backends, and a reduction
of at least 20 ms in the 10,000-Event paired excess on both backends.

## Candidate comparison results

Each table row combines two processes and 96 timed samples per condition,
with 12 warm-ups per condition. All eight process cohorts completed.
Fresh and stale calls returned the same issuance result. The two builds
and both databases produced the same ordered fixture digests.
One-minute host load ranged from 55.88 to 65.34 across the comparison.
The candidate measurement binary SHA-256 was
`fb2ba060e74cd385f69362ca5d2a89bc4ce1421730250971f31555597f000636`.
Tables report milliseconds.

| Backend | Events | Build | Fresh P50 | Stale min | Stale P50 | Stale P95 | Stale P99 | Paired excess P50 |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| sqlite | 1000 | baseline | 0.131 | 6.236 | 9.408 | 16.880 | 27.672 | 9.521 |
| sqlite | 1000 | candidate | 0.075 | 0.081 | 0.180 | 0.365 | 0.664 | 0.090 |
| sqlite | 10000 | baseline | 0.168 | 82.201 | 102.838 | 141.617 | 245.363 | 102.578 |
| sqlite | 10000 | candidate | 0.257 | 0.241 | 0.453 | 0.743 | 1.195 | 0.223 |
| postgres | 1000 | baseline | 0.743 | 4.110 | 6.587 | 12.921 | 15.261 | 5.074 |
| postgres | 1000 | candidate | 0.900 | 0.445 | 1.460 | 6.317 | 7.894 | 0.460 |
| postgres | 10000 | baseline | 1.859 | 52.615 | 86.982 | 166.949 | 497.449 | 89.676 |
| postgres | 10000 | candidate | 1.531 | 0.615 | 2.331 | 7.097 | 9.044 | 0.614 |

Median paired reductions in excess occupancy across the two process pairs
(48 blocks per row):

| Backend | Events | Reduction (ms) |
| --- | ---: | ---: |
| sqlite | 1000 | 9.440 |
| sqlite | 10000 | 102.370 |
| postgres | 1000 | 4.715 |
| postgres | 10000 | 88.265 |

Both 10,000-Event cohorts met the 20 ms reduction criterion. In each
backend, the short-history test compared six incremental projections and
four full-replay fallbacks against the exact replay result. The Server
regression fixtures covered the stale snapshot of a vacated Member and
the continued eligibility of the ended coordinator after another late
Receipt. Timing measures the one-new-Assignment case. It does not quantify
the cost of falling back to full replay or the effect on a production queue.

The disposable PostgreSQL service stopped and its socket directory was
removed after timing and replay checks. Builds and full process logs
remain in the experiment checkout's ignored target directory.

### Candidate comparison samples

Times are nanoseconds. Process numbers encode the order registered above.
The timed values are in encounter order. Consecutive pairs are one block.

<details>
<summary>Raw comparison samples</summary>

```text
process,events,phase,sequence,hold_ns...
sqlite-baseline-1,1000,warmup,fresh,427208,460770,330447,300362,361926,328444
sqlite-baseline-1,1000,warmup,stale,17641410,18643412,16480291,12055605,14007621,13732959
sqlite-baseline-1,1000,timed,fresh,308136,263832,160469,128780,79227,47889,131385,35997,21270,98194,225382,83527,36377,32530,173434,59371,24837,19977,145361,112800,102672,102011,134140,40806,22831,19767,136847,38321,21370,19106,132197,37099,23173,20047,262030,250388,100459,31939,213239,54833,24285,21210,247753,164096,80983,38902,330397,227535
sqlite-baseline-1,1000,timed,stale,13319716,11070193,6582268,8848993,6830353,7307173,9669746,6450121,7830350,9389633,7598346,7872959,8440990,8752151,6411678,7007381,6235641,7033621,6845280,8554793,7493561,7817686,8450048,8132343,6599510,7765208,6360924,7638031,7886093,7225319,10135636,10710972,6576989,6854706,6871238,9343788,10417023,11885406,12832996,8630866,6883470,8364678,8626177,11105819,9328929,8826422,7391680,10265248
sqlite-baseline-1,10000,warmup,fresh,272370,191457,241300,199673,171861,197098
sqlite-baseline-1,10000,warmup,stale,271418575,95065305,102531295,86587086,107655969,127049463
sqlite-baseline-1,10000,timed,fresh,239858,274765,215463,132648,176930,56265,263692,143938,47538,32090,572641,365453,303656,299259,290603,101640,42118,31670,309438,100348,42168,29265,375861,193922,199793,260227,267049,165048,99155,127668,181269,44993,82675,35927,203732,172923,85791,39905,367618,153667,55063,33092,238244,118191,54883,36537,306893,336970
sqlite-baseline-1,10000,timed,stale,95446418,103918086,120154079,113779389,92005880,85735694,96356839,100734957,112932117,111268619,116121685,138291587,119488476,106379855,97615060,89616795,100521990,107284555,92631048,89435798,137745256,137260932,113665847,113695333,245363454,160398480,122164506,98265054,138862555,106697589,105274540,159546649,86456541,82200510,108693678,134231742,141617310,108199023,99069456,99885952,96907949,99207435,102944717,99865804,100520888,106649710,128193359,196499460
sqlite-candidate-2,1000,warmup,fresh,332521,187050,121035,94658,97974,90149
sqlite-candidate-2,1000,warmup,stale,419615,251541,271506,295221,158336,406358
sqlite-candidate-2,1000,timed,fresh,113071,69219,76402,79038,132176,73588,64491,73046,38022,71053,37160,71674,36298,69420,80831,196838,92934,71384,85200,73709,45344,69449,71483,43241,72946,45654,129993,57027,255557,206356,74589,77505,42458,75671,71845,46367,67667,104186,73817,144739,70573,91521,98524,151833,56074,84688,135374,52007
sqlite-candidate-2,1000,timed,stale,302505,188372,196497,122549,190136,129152,153757,212909,112411,155010,107201,161592,107722,159207,289420,187330,129421,179576,182722,332450,132267,211776,224770,139722,156002,254065,111609,181990,262692,313495,416048,314849,293457,241773,170609,196808,154199,205585,154009,206245,186909,173194,180587,179816,168544,164838,116888,158897
sqlite-candidate-2,10000,warmup,fresh,349874,245439,259915,282850,266898,415577
sqlite-candidate-2,10000,warmup,stale,527526,494704,501497,513790,541792,542664
sqlite-candidate-2,10000,timed,fresh,214822,173354,227825,280444,378887,225482,245127,248434,303708,250359,209310,240480,221975,177692,194673,231744,228467,240539,228386,216465,422048,389188,255838,186449,322743,222225,233015,378948,436105,348331,324727,191188,223226,433959,266339,259796,324216,287699,189363,257521,189184,264423,254045,187249,239908,229969,197169,219491
sqlite-candidate-2,10000,timed,stale,490195,374089,378287,403224,810164,410266,401239,651897,471891,752305,378227,469086,453478,398565,393055,445854,686142,425654,735695,622733,354182,433160,426597,377915,385140,941670,398353,428622,531874,572580,530080,742787,396171,415977,447776,534739,467463,560667,452325,669090,580534,467443,435024,444921,333324,576096,397192,485627
sqlite-candidate-3,1000,warmup,fresh,217345,166151,111969,175999,108864,96421
sqlite-candidate-3,1000,warmup,stale,280936,235070,197599,186589,211375,206735
sqlite-candidate-3,1000,timed,fresh,61023,64852,137055,100748,78487,116558,88715,94005,91571,75100,111557,89717,74868,74529,111308,76724,72384,72895,137997,121637,222576,193141,196628,176500,131356,117259,118371,58379,28353,61886,69600,43792,71866,65072,36717,62518,39203,74570,81191,348171,199894,321189,69671,164768,277648,209192,70220,70572
sqlite-candidate-3,1000,timed,stale,274944,397433,135794,168184,162954,179655,80521,269874,284532,142476,118761,189304,149480,169987,153176,213410,166551,260296,173815,265565,365042,182220,349623,296715,156222,145272,153978,217416,84758,234909,83477,151162,120605,165169,191458,166171,164968,663880,230140,140293,291935,214761,228347,383888,213448,217227,160108,169867
sqlite-candidate-3,10000,warmup,fresh,321240,355554,287859,229909,162543,271268
sqlite-candidate-3,10000,warmup,stale,670954,537133,536353,479747,545049,630748
sqlite-candidate-3,10000,timed,fresh,674030,266417,248523,174026,291594,261868,217365,263712,294470,275906,235621,296533,281867,269483,218137,255407,206446,329285,251008,242222,531604,422940,248814,396850,244758,270976,263443,310049,506896,300572,282608,247964,336237,353792,281095,293178,330958,370172,237664,267670,318615,260016,224890,192288,260587,212528,267900,250159
sqlite-candidate-3,10000,timed,stale,409516,567410,488673,420955,432469,437297,241451,378617,276907,392333,321210,393514,599650,595444,506978,555859,625730,424012,391663,443658,433449,392193,420466,498832,454559,546802,597256,537854,701602,505684,500135,670943,619688,430655,531553,563183,308867,619357,504964,580565,327602,364701,436535,490948,338332,531533,300531,1195244
sqlite-baseline-4,1000,warmup,fresh,342710,237543,208269,205525,235942,205855
sqlite-baseline-4,1000,warmup,stale,9375067,8386098,7799963,9396286,8785033,9241587
sqlite-baseline-4,1000,timed,fresh,268753,122129,317985,219030,228988,174055,252162,117310,1130252,130874,265255,935979,226874,69280,650575,234929,446303,78397,212878,72786,45586,30586,190566,92874,130995,81784,266407,256750,162583,89818,231363,164448,85269,47909,212127,179515,106130,118251,481089,416088,182591,92904,363138,270695,277458,207497,433340,334585
sqlite-baseline-4,1000,timed,stale,10294624,11441267,9294735,10122032,14409743,10343274,9574409,11619260,12166090,10990233,10456566,16345970,9426602,8686350,7734532,9300186,16299594,11403866,13420204,27672291,7791919,8093471,7831974,8456460,14724982,12946217,13052697,10741068,11752978,19504731,16875479,12013555,10860371,17030979,10668572,8926207,8402570,13001040,10006846,14225449,13745893,16880467,12297215,14412678,12099075,16249390,15059216,20415513
sqlite-baseline-4,10000,warmup,fresh,319476,301043,333976,210472,258913,278060
sqlite-baseline-4,10000,warmup,stale,109550449,118853951,114186050,106504167,115799934,101417834
sqlite-baseline-4,10000,timed,fresh,284793,146083,266848,206185,160230,61226,269743,205283,169307,122248,298738,187821,142697,166791,175017,115215,86241,29706,331670,211085,145863,94837,320819,336409,174747,117941,280012,247882,92392,122620,294140,160050,137477,41297,209371,88454,43130,37008,412250,572450,223157,156562,256560,204883,129223,48692,296674,238946
sqlite-baseline-4,10000,timed,stale,93441663,101808152,108431730,91784575,105060048,100153702,106937496,102970685,105032897,87815481,105263910,104651736,106920004,95419706,103136416,112106283,105692220,99743366,101270759,95410120,102730798,111566504,105086920,116782792,84075142,87160816,104110285,113089210,120726549,95113716,92509640,90128282,98653820,99966724,95660528,91804954,94178218,95976948,92525712,94104079,107645860,93527242,100305495,91451613,92170897,101472136,119922409,101742781
postgres-candidate-1,1000,warmup,fresh,5216766,962658,1013663,1728840,2445188,972727
postgres-candidate-1,1000,warmup,stale,5253055,1337611,2891864,3442461,1149167,2302973
postgres-candidate-1,1000,timed,fresh,337651,4586209,2201412,2902504,963962,550858,3023349,908898,746575,3074033,946138,1524408,1672135,468766,2974447,2952176,400549,365472,3097778,2363967,673919,1167141,430233,376063,464006,640166,975382,1930016,459849,444892,2626787,1217034,2897012,1694365,1696029,848325,383947,416708,822086,1867388,1113900,834149,692575,329255,356737,2078283,2609555,3291350
postgres-candidate-1,1000,timed,stale,6497099,1020456,2489242,616582,2699202,3421533,4056298,3367792,3210609,591013,1064008,694297,2543822,3902321,1304187,2128056,563653,526313,2175675,1947428,2916810,908728,806869,2939032,5098446,1325076,2606861,2424740,1908275,2944512,1193611,7894278,1609708,6510584,7403552,1213086,548184,514671,1589670,1295100,1104464,573031,741305,572859,1998103,5103726,2044019,4387048
postgres-candidate-1,10000,warmup,fresh,962378,432918,533969,3537700,509712,404968
postgres-candidate-1,10000,warmup,stale,861069,618166,781710,4844402,983528,691552
postgres-candidate-1,10000,timed,fresh,863053,2299446,1458866,449410,1310609,840180,2677022,2002271,1176687,2969388,482712,2296020,1003755,877019,765138,5463428,20725994,3136110,2119760,3183728,1528907,2502536,4115809,629666,428000,444750,2113329,3701225,406690,2345533,534188,1299166,1855187,2053307,847082,736977,621112,2160155,665494,670884,1677675,590744,725245,671083,3194640,1003905,2124289,2647186
postgres-candidate-1,10000,timed,stale,711129,614548,634065,655875,741035,4961470,2443726,1660874,3018129,4366337,6468456,719183,2608013,742187,1088855,808270,5853125,3912269,4020491,728641,4539732,3279929,1863813,4035360,1355723,818210,1051014,3149203,5242314,1079557,1822355,743268,768996,627063,1723299,2155007,959062,1082132,1273330,877709,802259,1523095,6432478,7216613,837074,3086296,773665,2414421
postgres-baseline-2,1000,warmup,fresh,1994737,1556278,1502707,748840,966136,913688
postgres-baseline-2,1000,warmup,stale,8628942,9218392,9382810,6121768,7269131,6733090
postgres-baseline-2,1000,timed,fresh,392102,357819,514380,366325,373358,690199,366954,331560,285565,301965,1556838,4052772,2071480,383035,608437,1384347,666305,346438,560217,355474,452897,413784,1049481,547282,700889,919639,3898634,1391951,1762834,1756592,1119723,907396,384909,4659186,4870069,2889599,3907300,3179890,454739,315228,319566,291324,3070126,1322301,745523,399145,560367,616382
postgres-baseline-2,1000,timed,stale,8124389,7078545,15261224,9210789,5160912,4153480,4698749,4387517,5201958,4543108,6920531,7373816,5496479,6686312,5831926,10977861,5473677,6134822,12945747,6848526,5610634,4283804,4976408,4109768,4932787,5293370,6163066,5454651,8374105,5241573,6027782,5210475,10419628,11144081,12417480,15107526,8384495,4882993,4552095,4445614,4187543,6567561,6685170,7460900,4764852,4535624,6080211,5248806
postgres-baseline-2,10000,warmup,fresh,434162,2054287,1048288,5539350,2201274,4078099
postgres-baseline-2,10000,warmup,stale,99544103,63398159,69423277,81021207,94099302,129857399
postgres-baseline-2,10000,timed,fresh,1743938,653020,3050660,3227560,3251445,3115671,3243069,3048997,3007719,2887716,2347886,2752583,4017126,3389001,3979775,2719440,4430077,1996471,571157,2248110,2013471,599970,449810,1019315,1092612,1980509,638313,630709,919168,417229,499623,1032750,2063385,524219,3298814,1903407,911804,496929,708213,774797,380861,552463,1717979,947351,482582,1140901,833537,770148
postgres-baseline-2,10000,timed,stale,74729541,72347700,76697990,52614983,77009350,64983361,82034298,72198152,74730382,62363748,54726929,65352801,100410993,149296839,110205372,105686009,114692056,120574525,89893553,78547614,84474658,76586710,58401786,65018227,66062337,62134408,58182105,68304657,61404745,67942109,70058443,68357677,76150106,73102791,78102041,69031285,67930207,81416034,78871811,66563404,69910819,65192021,70897942,56924095,81731092,78319900,76115771,78584344
postgres-baseline-3,1000,warmup,fresh,2742845,669620,905823,1035555,1417608,669400
postgres-baseline-3,1000,warmup,stale,7337941,4966339,6448368,6575285,6445112,6114335
postgres-baseline-3,1000,timed,fresh,470720,740343,910221,800376,1401569,458748,999649,643243,504101,718292,2030384,1067464,2271343,1737696,533196,379699,486068,1810192,479877,594931,2061171,815062,3006698,3498276,3623932,2947838,459057,1243203,3465556,673239,2418819,839518,555778,908037,499343,73509161,2855395,4113996,488592,681502,1361984,951558,617545,943162,503291,2968236,1280312,330518
postgres-baseline-3,1000,timed,stale,7565054,5301756,4424397,6036128,5645588,5431748,4655789,5272931,6474097,5809816,6304609,4461225,6605922,5117882,4701484,6917945,5358963,7030988,13047748,5417642,7935787,8668676,7547873,9963726,12920541,8788079,7621459,5053181,10311415,9216851,9015304,6851370,8912992,10191661,10979093,10485922,8276554,8760247,7490705,4394781,8426272,9835656,9948858,11019898,8441151,7035084,6373558,6745383
postgres-baseline-3,10000,warmup,fresh,3659747,3161656,2159634,3798647,355014,2596882
postgres-baseline-3,10000,warmup,stale,84826196,82891932,94308853,67074480,51709591,65079811
postgres-baseline-3,10000,timed,fresh,5958392,1419953,2804119,5268093,4056239,3758112,655384,1891805,414354,599460,3367992,4267213,3081597,4327314,2528675,4057010,1503248,810775,650755,1356294,551069,653632,2383915,652680,1621781,1383634,630048,381251,580896,499924,6011011,1251529,2077632,1825560,3680666,2947246,1696680,367265,1698493,2522854,6508140,4814053,4105440,3006066,2573949,2438476,4057251,4521338
postgres-baseline-3,10000,timed,stale,210024852,497448699,186880487,153591102,102134313,97916903,106480032,79850539,86123599,89812522,88773640,91697895,182705127,158929517,106675306,86521232,137867886,97788453,104146672,90092335,87350230,102872631,98216994,92218577,97708153,95392587,79504833,80891884,85588159,102788165,115824000,106940391,166948598,109411479,112106736,90772194,86613364,112389473,104887025,138398357,152066665,105009364,127584423,106922910,120034878,126587791,132834101,130517181
postgres-candidate-4,1000,warmup,fresh,3297931,2704042,4085303,2021687,3121080,1348850
postgres-candidate-4,1000,warmup,stale,6691481,5827178,3011246,4009090,1733017,2943530
postgres-candidate-4,1000,timed,fresh,444310,894061,525302,996341,711189,2858350,1319937,738270,560578,374388,906093,364622,550188,2203917,5035809,4206259,1437216,3006197,3007759,3007378,2978074,3017017,505225,331600,476662,1770207,2191856,4202352,459498,493962,580024,318766,470388,1080770,852353,514120,395229,2031906,3240964,552703,379880,602857,344644,325057,2370419,1346156,565757,695269
postgres-candidate-4,1000,timed,stale,3174231,2941727,6316632,4812731,3712877,831643,1954122,1784624,763727,2193438,1011871,514221,1953390,1618664,548635,448378,4010503,2080938,2473421,1287113,4133061,5004379,4622497,2495453,2301981,850659,650074,1330306,2172670,527315,662798,487442,791589,762565,707792,3368284,787450,1013313,726958,813309,568703,533026,618576,983628,661827,457554,445422,520081
postgres-candidate-4,10000,warmup,fresh,2955012,1002153,2796645,1656574,662567,902066
postgres-candidate-4,10000,warmup,stale,4537908,2116134,4248488,7914147,1340245,1117298
postgres-candidate-4,10000,timed,fresh,473094,1237763,3379043,911633,548796,2818446,1186677,1382302,603028,571556,837426,725656,2311528,1218777,546340,1765288,1533976,1767031,530682,5623858,3017006,2442304,729173,716799,2268138,4973001,1281565,3534323,1998123,2988394,4564128,3125068,3732544,4308499,964391,450021,519080,1312382,4662170,3652795,4378532,3003101,3681839,2743576,4494096,2182387,1235408,1400957
postgres-candidate-4,10000,timed,stale,2216161,1838045,1587996,1211734,3236787,2476016,2488790,3974285,1281294,1644742,1515671,1065020,1518627,897807,704637,658860,8242149,740514,951799,5656999,5785850,4603812,4991456,2246767,9044248,7097211,3515849,6037289,2668626,3984745,4174319,975893,4333196,4000584,2885290,1050413,4954376,3239883,7981582,6779137,4283663,5977398,2514128,3372349,4225033,3580199,5671226,860748
```

</details>

SHA-256 of the original process outputs:

```text
a4f5d6fdb9105eaeb898473bf5b006c7dfa8aafb81190653acbf1001d3a5a1c8  sqlite-baseline-1.log
f326abe811c6c79a17c9511fada65e2c74adfc1dcef673d5b76cbbed579817e8  sqlite-candidate-2.log
edf39b0a2f84e6ba84cbc3038cd78a780cc3a5a650e2dfea5451617f53450939  sqlite-candidate-3.log
ecf7d427f00edd19f65d4634a0327b107045018dab846e4878b0fd35298a0d4c  sqlite-baseline-4.log
bcc57eea916764cbd41c7433685d03958768383b380d0bca8bbc62a63e50a861  postgres-candidate-1.log
82f25c26c7978f333e3e3eb7c256a01afc2f42bb0a1708ecb5ee5bf036bc3708  postgres-baseline-2.log
132a83ae2364fbca6788d76df35b0bc251f4f77cb25e0e3da99be5383377ef76  postgres-baseline-3.log
06177f86d748e3a1f50ea38178b3c072e97117e3f04a72d3630c0999869d22ee  postgres-candidate-4.log
```
