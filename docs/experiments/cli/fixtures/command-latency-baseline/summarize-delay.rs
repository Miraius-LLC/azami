use std::collections::BTreeMap;
use std::io::{self, Read};

type Interval = (u128, u128);

#[derive(Default)]
struct Sample {
    start: u128,
    elapsed: u128,
    exit: i32,
    connections: Vec<Interval>,
    requests: Vec<Interval>,
    marks: BTreeMap<String, u128>,
    local: u128,
    wait_start: Option<u128>,
    wait_requests: Vec<Interval>,
}

fn coverage(mut intervals: Vec<Interval>) -> u128 {
    intervals.sort_unstable();
    let mut edge = 0;
    let mut total = 0;
    for (start, end) in intervals {
        total += end.saturating_sub(start.max(edge));
        edge = edge.max(end);
    }
    total
}

fn ms(value: u128) -> f64 {
    value as f64 / 1_000_000.0
}

fn main() -> io::Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let mut samples = BTreeMap::<(&str, usize), Sample>::new();
    let mut closure = Vec::new();
    for line in input.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let n = |value: &str| value.parse::<u128>().unwrap();
        match fields.as_slice() {
            ["DELAY_WAIT", start, pushed, end] => closure.push((n(start), n(pushed), n(end))),
            ["DELAY_SAMPLE", case, run, start, elapsed, status] => {
                let sample = samples.entry((case, run.parse().unwrap())).or_default();
                sample.start = n(start);
                sample.elapsed = n(elapsed);
                sample.exit = status.parse().unwrap();
            }
            ["DELAY_PHASE", case, run, phase @ ..] => {
                let sample = samples.entry((case, run.parse().unwrap())).or_default();
                match phase {
                    ["connection", first, last, "1"] => {
                        sample.connections.push((n(first), n(last)))
                    }
                    ["rpc", _, first, last] => sample.requests.push((n(first), n(last))),
                    ["observation", elapsed] => sample.local += n(elapsed),
                    ["mark", "wait_rpc_begin", t] => sample.wait_start = Some(n(t)),
                    ["mark", "wait_rpc_end", t] => {
                        sample
                            .wait_requests
                            .push((sample.wait_start.take().unwrap(), n(t)));
                    }
                    ["mark", label, t] => {
                        sample.marks.insert(label.to_string(), n(t));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    println!(
        "case\tsample\texit\twall_ms\tstartup_ms\tconnect_ms\trpc_ms\tlocal_ms\twait_ms\tother_ms\trpc_count\tlocal_provider_ms\tclose_push_ms"
    );
    for ((case, run), sample) in samples {
        let at = |label: &str| sample.marks[label];
        let startup = at("cli_main") - sample.start;
        let connect = coverage(sample.connections.clone());
        let completed = coverage(
            sample
                .requests
                .iter()
                .chain(&sample.connections)
                .copied()
                .collect(),
        );
        let subphase = |name: &str| {
            if case != "worker-status" {
                return 0;
            }
            at(&format!("{name}_end")) - at(&format!("{name}_begin"))
        };
        let local = sample.local
            + [
                "registration",
                "provider",
                "service_manager",
                "codex",
                "managed_child",
            ]
            .into_iter()
            .map(subphase)
            .sum::<u128>();
        let deadline_wait = sample
            .wait_requests
            .iter()
            .find_map(|&(first, last)| {
                (sample.exit == 7
                    && !sample
                        .requests
                        .iter()
                        .any(|&(start, end)| first <= start && end <= last))
                .then_some(last - first)
            })
            .unwrap_or(0);
        let (push, receipt_wait) = closure
            .iter()
            .find(|&&(start, _, end)| sample.requests.iter().any(|&(a, b)| a <= start && end <= b))
            .map(|&(start, pushed, end)| (pushed - start, end - pushed))
            .unwrap_or_default();
        let wait = deadline_wait + push + receipt_wait;
        let rpc = completed.saturating_sub(connect + push + receipt_wait);
        let other = sample
            .elapsed
            .saturating_sub(startup + connect + rpc + local + wait);
        println!(
            "{case}\t{run}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{}\t{:.3}\t{:.3}",
            sample.exit,
            ms(sample.elapsed),
            ms(startup),
            ms(connect),
            ms(rpc),
            ms(local),
            ms(wait),
            ms(other),
            sample.requests.len(),
            ms(subphase("provider")),
            ms(push),
        );
    }
    Ok(())
}
