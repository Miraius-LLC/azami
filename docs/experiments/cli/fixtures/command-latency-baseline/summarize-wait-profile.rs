use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read};

type Range = (u128, u128);

#[derive(Default)]
struct Sample {
    epoch: u128,
    probe: u128,
    control: u128,
    matched: bool,
    marks: HashMap<String, u128>,
    rpc: Vec<(String, Range)>,
    connect: Vec<Range>,
    batches: Vec<(u128, u128)>,
    observation: u128,
}

fn union(mut ranges: Vec<Range>) -> u128 {
    ranges.sort_unstable();
    let mut end = 0;
    let mut total = 0;
    for (a, b) in ranges {
        total += b.saturating_sub(a.max(end));
        end = end.max(b);
    }
    total
}

fn ms(nanos: u128) -> f64 {
    nanos as f64 / 1_000_000.0
}

fn main() -> io::Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let mut samples = BTreeMap::<u32, Sample>::new();
    for line in input.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let [kind, index, rest @ ..] = fields.as_slice() else {
            continue;
        };
        let sample = samples.entry(index.parse().unwrap()).or_default();
        let number = |value: &str| value.parse::<u128>().unwrap();
        match (*kind, rest) {
            ("sample", ["probe", epoch, duration, "0"]) => {
                sample.epoch = number(epoch);
                sample.probe = number(duration);
            }
            ("sample", ["control", _, duration, "0"]) => {
                sample.control = number(duration);
            }
            ("matched", ["1"]) => sample.matched = true,
            ("phase", ["mark", label, epoch]) => {
                sample.marks.insert((*label).to_owned(), number(epoch));
            }
            ("phase", ["rpc", method, start, end]) => {
                sample
                    .rpc
                    .push(((*method).to_owned(), (number(start), number(end))));
            }
            ("phase", ["connection", start, end, "1"]) => {
                sample.connect.push((number(start), number(end)));
            }
            ("phase", ["observation", wall]) => {
                sample.observation += number(wall);
            }
            ("phase", ["batch", requested, held]) => {
                sample.batches.push((number(requested), number(held)));
            }
            _ => {}
        }
    }

    println!(
        "index\tcontrol_ms\tprobe_ms\tstartup_ms\tconnect_ms\trpc_without_connect_ms\t\
        other_ms\tprepare_ms\tscan_ms\tbody_ms\tobservation_ms\trpc_count\tbatch_count\thold_slot_count"
    );
    for (index, sample) in samples {
        if !sample.matched {
            continue;
        }
        let at = |label: &str| sample.marks[label];
        let startup = at("prepare_begin") - sample.epoch;
        let connections = union(sample.connect.clone());
        let rpc_only = union(
            sample
                .rpc
                .iter()
                .map(|(_, range)| *range)
                .chain(sample.connect.iter().copied())
                .collect(),
        ) - connections;
        let other = sample
            .probe
            .saturating_sub(startup + connections + rpc_only);
        println!(
            "{index}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}\t{}",
            ms(sample.control),
            ms(sample.probe),
            ms(startup),
            ms(connections),
            ms(rpc_only),
            ms(other),
            ms(at("prepare_end") - at("prepare_begin")),
            ms(at("result_found") - at("result_scan_begin")),
            ms(at("body_found") - at("result_found")),
            ms(sample.observation),
            sample.rpc.len(),
            sample.batches.len(),
            sample.batches.iter().filter(|(_, held)| *held == 1).count(),
        );
    }
    Ok(())
}
