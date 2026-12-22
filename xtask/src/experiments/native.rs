mod codex_pages;
mod handoff;
mod history;
mod image_pin;
mod isolation;
mod restart;
mod worker;

use super::{Result, command_output, invalid, wait};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::{
    fs::{self, File},
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, ExitStatus},
    time::{Duration, Instant},
};

pub(super) fn run(name: &str, args: &[String]) -> Result<()> {
    match (name, args) {
        ("codex-legacy-history-pages", [size]) => codex_pages::run(size, false),
        ("codex-legacy-history-pages", [size, flag]) if flag == "--probe" => {
            codex_pages::run(size, true)
        }
        ("exact-history-capacity", [pg, baseline, candidate, output]) => {
            history::capacity(pg, baseline, candidate, output, "A1,A2,A3,B1,B2,A4")
        }
        ("exact-history-capacity", [pg, baseline, candidate, output, flag, legs])
            if flag == "--legs" =>
        {
            history::capacity(pg, baseline, candidate, output, legs)
        }
        ("history-weight", [pg, binary, probe]) => history::weight(pg, binary, probe),
        ("managed-image-pin", [phase, repo, scratch, image]) => {
            image_pin::run(phase, repo, scratch, image)
        }
        ("help-isolate", args) => isolation::run(args),
        ("single-process-worker", [binary]) => worker::single_process(binary),
        ("single-worker-stage1", [new]) => worker::stage_one(new, None),
        ("single-worker-stage1", [new, old]) => worker::stage_one(new, Some(old)),
        ("single-worker-stage1-restart", args) => restart::run(args),
        ("in-place-worker-exec", [hook, old, new]) => handoff::run(hook, old, new),
        _ => Err(invalid("unknown experiment or invalid arguments")),
    }
}

fn seconds(value: u64) -> Duration {
    Duration::from_secs(value)
}

fn scratch(parent: &str, prefix: &str) -> io::Result<tempfile::TempDir> {
    tempfile::Builder::new().prefix(prefix).tempdir_in(parent)
}

fn random_hex<const N: usize>() -> Result<String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|error| invalid(error.to_string()))?;
    Ok(bytes
        .into_iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn load_average() -> Result<Vec<f64>> {
    let text = if cfg!(target_os = "linux") {
        fs::read_to_string("/proc/loadavg")?
    } else {
        output(
            Command::new("/usr/sbin/sysctl").args(["-n", "vm.loadavg"]),
            2,
        )?
    };
    let readings: Vec<_> = text
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .take(3)
        .collect();
    if readings.len() != 3 {
        return Err(invalid("could not read the three load averages"));
    }
    Ok(readings)
}

fn output(command: &mut Command, budget: u64) -> Result<String> {
    String::from_utf8(command_output(command, seconds(budget))?)
        .map_err(|error| invalid(error.to_string()))
}

fn ports() -> io::Result<(u16, u16)> {
    let first = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let second = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    Ok((first.local_addr()?.port(), second.local_addr()?.port()))
}

fn poll<T>(label: &str, budget: u64, mut check: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let deadline = Instant::now() + seconds(budget);
    while Instant::now() < deadline {
        if let Some(value) = check()? {
            return Ok(value);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err(invalid(format!("fixture deadline: {label}")))
}

struct Process(Child);

impl Process {
    fn start(command: &mut Command) -> io::Result<Self> {
        Ok(Self(command.spawn()?))
    }

    fn id(&self) -> u32 {
        self.0.id()
    }

    fn wait(&mut self, budget: u64) -> Result<ExitStatus> {
        wait(&mut self.0, seconds(budget))?.ok_or_else(|| invalid("fixture process timed out"))
    }

    fn stop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            if let Ok(pid) = i32::try_from(self.id()) {
                let _ = kill(Pid::from_raw(pid), Signal::SIGTERM);
            }
            let _ = self.wait(10);
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
    }
}

fn log_to(command: &mut Command, path: &Path) -> io::Result<()> {
    let file = File::create(path)?;
    command.stdout(file.try_clone()?).stderr(file);
    Ok(())
}

struct Response {
    status: u16,
    headers: std::collections::BTreeMap<String, String>,
    body: Vec<u8>,
}

struct Http {
    stream: BufReader<TcpStream>,
    port: u16,
}

impl Http {
    fn connect(port: u16, timeout: Duration) -> io::Result<Self> {
        let stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        Ok(Self {
            stream: BufReader::new(stream),
            port,
        })
    }

    fn request(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Response> {
        let socket = self.stream.get_mut();
        write!(
            socket,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: {}\r\n",
            self.port,
            body.len()
        )?;
        for (name, value) in headers {
            write!(socket, "{name}: {value}\r\n")?;
        }
        socket.write_all(b"\r\n")?;
        socket.write_all(body)?;
        let mut line = String::new();
        self.stream.read_line(&mut line)?;
        let status = line
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .ok_or_else(|| invalid("invalid fixture HTTP response"))?;
        let mut headers = std::collections::BTreeMap::new();
        loop {
            line.clear();
            if self.stream.read_line(&mut line)? == 0 {
                return Err(invalid("fixture closed its HTTP response headers"));
            }
            if line == "\r\n" {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
            }
        }
        let mut body = Vec::new();
        if headers
            .get("transfer-encoding")
            .is_some_and(|value| value == "chunked")
        {
            loop {
                line.clear();
                self.stream.read_line(&mut line)?;
                let size =
                    usize::from_str_radix(line.trim().split(';').next().unwrap_or_default(), 16)
                        .map_err(|_| invalid("invalid fixture HTTP chunk"))?;
                if size == 0 {
                    loop {
                        line.clear();
                        if self.stream.read_line(&mut line)? == 0 || line == "\r\n" {
                            break;
                        }
                    }
                    break;
                }
                let start = body.len();
                body.resize(start + size, 0);
                self.stream.read_exact(&mut body[start..])?;
                self.stream.read_exact(&mut [0; 2])?;
            }
        } else if let Some(length) = headers.get("content-length") {
            body.resize(
                length
                    .parse()
                    .map_err(|_| invalid("invalid fixture HTTP content length"))?,
                0,
            );
            self.stream.read_exact(&mut body)?;
        }
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}

fn elapsed_ms(start: Instant, digits: i32) -> f64 {
    let scale = 10_f64.powi(digits);
    (start.elapsed().as_secs_f64() * 1000.0 * scale).round_ties_even() / scale
}
