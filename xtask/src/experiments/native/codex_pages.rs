use super::{Process, elapsed_ms, load_average, output, scratch, seconds};
use crate::experiments::{Result, file_digest, invalid};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufRead as _, BufReader, BufWriter, Write as _},
    path::Path,
    process::{ChildStdin, Command, Stdio},
    sync::mpsc,
    time::Instant,
};

const THREAD: &str = "019b0000-0000-7000-8000-000000000101";
const STAMP: &str = "2025-12-01T00:00:00.000Z";
const MARKER: &str = "AZAMI_LEGACY_PICKUP_MARKER";
const TURNS: usize = 128;

fn line(out: &mut impl std::io::Write, kind: &str, payload: &str) -> std::io::Result<()> {
    writeln!(
        out,
        r#"{{"timestamp":"{STAMP}","type":"{kind}","payload":{payload}}}"#
    )
}

fn rollout(path: &Path, size: usize) -> Result<()> {
    let mut out = BufWriter::new(File::create(path)?);
    line(
        &mut out,
        "session_meta",
        &format!(
            r#"{{"id":"{THREAD}","timestamp":"{STAMP}","cwd":"/tmp","originator":"codex_cli_rs","cli_version":"0.100.0","source":"cli","model_provider":"openai"}}"#
        ),
    )?;
    let assistant = format!(
        r#"{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"{}"}}]}}"#,
        "x".repeat(size)
    );
    for number in 0..TURNS {
        let turn = format!("00000000-0000-0000-0000-{:012x}", number + 4096);
        let marker = if number == TURNS - 1 {
            MARKER.to_owned()
        } else {
            format!("fixture request {number}")
        };
        line(
            &mut out,
            "event_msg",
            &format!(
                r#"{{"type":"task_started","turn_id":"{turn}","model_context_window":128000}}"#
            ),
        )?;
        line(
            &mut out,
            "event_msg",
            &format!(
                r#"{{"type":"user_message","message":"{marker}","images":[],"local_images":[],"text_elements":[]}}"#
            ),
        )?;
        line(
            &mut out,
            "response_item",
            &format!(
                r#"{{"type":"message","role":"user","content":[{{"type":"input_text","text":"{marker}"}}]}}"#
            ),
        )?;
        line(&mut out, "response_item", &assistant)?;
        line(
            &mut out,
            "event_msg",
            &format!(r#"{{"type":"task_complete","turn_id":"{turn}","last_agent_message":null}}"#),
        )?;
    }
    out.flush()?;
    Ok(())
}

struct Rpc {
    input: ChildStdin,
    replies: mpsc::Receiver<std::io::Result<Vec<u8>>>,
    request_id: u64,
}

impl Rpc {
    fn request(&mut self, method: &str, params: Value) -> Result<(Value, usize)> {
        self.request_id += 1;
        writeln!(
            self.input,
            "{}",
            json!({"id":self.request_id,"method":method,"params":params})
        )?;
        self.input.flush()?;
        let deadline = Instant::now() + seconds(35);
        loop {
            let raw = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|error| invalid(format!("{method}: {error}")))??;
            let reply: Value = serde_json::from_slice(&raw)?;
            if reply["id"] == self.request_id {
                return Ok((reply, raw.len().saturating_sub(1)));
            }
        }
    }

    fn sample(&mut self, group: &str, case: &str, pair: usize) -> Result<()> {
        let start = Instant::now();
        let mut cursor = Value::Null;
        let (mut sizes, mut times, mut counts) = (Vec::new(), Vec::new(), Vec::new());
        let mut found = false;
        let marker = if case == "found" {
            MARKER
        } else {
            "NO_SUCH_MARKER"
        };
        for _ in 0..8 {
            let begin = Instant::now();
            let (reply, size) = self.request("thread/turns/list", json!({
                "threadId":THREAD,"limit":16,"cursor":cursor,"sortDirection":"desc","itemsView":"summary",
            }))?;
            sizes.push(size);
            times.push(elapsed_ms(begin, 3));
            if let Some(error) = reply.get("error") {
                println!(
                    "{}",
                    json!({"group":group,"case":case,"pair":pair,"error":error["code"],"message":error["message"]})
                );
                return Ok(());
            }
            let page = &reply["result"];
            let turns = page["data"]
                .as_array()
                .ok_or_else(|| invalid("missing turns in app-server response"))?;
            counts.push(turns.len());
            found = turns
                .iter()
                .flat_map(|turn| turn["items"].as_array().into_iter().flatten())
                .filter(|item| item["type"] == "userMessage")
                .flat_map(|item| item["content"].as_array().into_iter().flatten())
                .any(|field| {
                    field["type"] == "text"
                        && field["text"]
                            .as_str()
                            .is_some_and(|text| text.contains(marker))
                });
            if found {
                break;
            }
            cursor = page["nextCursor"].clone();
            if cursor.as_str().is_none_or(str::is_empty) {
                break;
            }
        }
        println!(
            "{}",
            json!({"group":group,"case":case,"pair":pair,"found":found,"calls":times.len(),
            "ms":elapsed_ms(start,3),"pages_ms":times,"pages_bytes":sizes,"page_turns":counts,
            "cursor_remaining":cursor.as_str().is_some_and(|cursor| !cursor.is_empty())})
        );
        Ok(())
    }
}

pub(super) fn run(size: &str, probe: bool) -> Result<()> {
    let size = size
        .parse()
        .map_err(|_| invalid("invalid assistant body size"))?;
    let base = scratch("/tmp", "azami-pages-")?;
    let home = base.path().join("codex");
    let directory = home.join("sessions/2025/12/01");
    fs::create_dir_all(&directory)?;
    let stream = directory.join(format!("rollout-2025-12-01T00-00-00-{THREAD}.jsonl"));
    rollout(&stream, size)?;
    let (bytes, sha256) = file_digest(&stream)?;
    let version = output(Command::new("codex").arg("--version"), 10)?;
    println!(
        "{}",
        json!({"version":version.trim(),"rollout_bytes":bytes,"rollout_sha256":sha256,
        "turns":TURNS,"reply_limit":1048576,"load_start":load_average()?})
    );
    let mut process = Process::start(
        Command::new("codex")
            .args(["app-server", "--stdio"])
            .env_clear()
            .env("HOME", base.path())
            .env("CODEX_HOME", home)
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("NO_COLOR", "1")
            .env("RUST_LOG", "error")
            .current_dir(base.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(File::create(base.path().join("stderr"))?),
    )?;
    let (send, replies) = mpsc::sync_channel(16);
    let stdout = process.0.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).split(b'\n') {
            let line = line.map(|mut line| {
                line.push(b'\n');
                line
            });
            if send.send(line).is_err() {
                break;
            }
        }
    });
    let mut rpc = Rpc {
        input: process.0.stdin.take().unwrap(),
        replies,
        request_id: 0,
    };
    let trial = (|| -> Result<()> {
        let (response, _) = rpc.request("initialize", json!({"clientInfo":{"name":"azami","version":"1"},"capabilities":{"experimentalApi":true}}))?;
        if response.get("result").is_none() {
            return Err(invalid(format!("app-server initialization: {response}")));
        }
        writeln!(rpc.input, r#"{{"method":"initialized"}}"#)?;
        rpc.input.flush()?;
        for case in ["found", "missing"] {
            rpc.sample("warmup", case, 0)?;
        }
        if !probe {
            for pair in 1..=3 {
                for _ in 0..2 {
                    rpc.sample("same", "missing", pair)?;
                }
            }
            for pair in 1..=5 {
                let cases = if pair % 2 == 1 {
                    ["found", "missing"]
                } else {
                    ["missing", "found"]
                };
                for case in cases {
                    rpc.sample("different", case, pair)?;
                }
            }
            let start = Instant::now();
            let (reply, size) = rpc.request(
                "thread/read",
                json!({"threadId":THREAD,"includeTurns":true}),
            )?;
            println!(
                "{}",
                json!({"group":"control","case":"full","calls":1,"ms":elapsed_ms(start,3),
                "reply_bytes":size,"result":reply.get("result").is_some(),"load_end":load_average()?})
            );
        }
        Ok(())
    })();
    drop(rpc);
    let _ = process.wait(5);
    let _ = reader.join();
    trial
}
