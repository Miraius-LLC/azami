use std::process::Output;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub fn epoch() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

pub fn trace(case: &str, sample: usize, began: u128, started: Instant, output: &Output) {
    let elapsed = started.elapsed().as_nanos();
    println!(
        "DELAY_SAMPLE {case} {sample} {began} {elapsed} {}",
        output.status.code().unwrap_or(-1),
    );
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        let Some(raw) = line.strip_prefix("WAIT_PHASE ") else {
            continue;
        };
        let words: Vec<_> = raw.split_whitespace().collect();
        let number = |value: &str| value.parse::<u128>().is_ok();
        let label = |value: &str| {
            value
                .bytes()
                .all(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        };
        let valid = match words.as_slice() {
            ["mark", tag, ns] => label(tag) && number(ns),
            ["rpc", method, first, last] => label(method) && number(first) && number(last),
            ["connection", first, last, ok] => number(first) && number(last) && number(ok),
            ["batch", budget, held] => number(budget) && number(held),
            ["observation", wall] => number(wall),
            _ => false,
        };
        if valid {
            println!("DELAY_PHASE {case} {sample} {raw}");
        }
    }
}
