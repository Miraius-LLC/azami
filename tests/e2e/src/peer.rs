use std::{env, io, os::unix::process::CommandExt as _, path::PathBuf, process::Stdio};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::UnixStream,
    process::Command,
    sync::Barrier,
};

pub async fn run() -> io::Result<()> {
    let args: Vec<_> = env::args_os().collect();
    if let Some(result) = crate::providers::run_confined_provider(&args) {
        return result;
    }
    let first = args.get(1).and_then(|arg| arg.to_str()).unwrap_or("");
    match first {
        "terminal" => {
            rustix::process::setsid()
                .map_err(|error| io::Error::other(format!("create terminal session: {error}")))?;
            rustix::process::ioctl_tiocsctty(io::stdin()).map_err(|error| {
                io::Error::other(format!("assign controlling terminal: {error}"))
            })?;
            let error = std::process::Command::new(&args[2]).args(&args[3..]).exec();
            Err(io::Error::other(format!("start terminal command: {error}")))
        }
        "terminal-owner" => terminal_owner(&args[2]).await,
        "foreground-helper" => {
            io::copy(&mut io::stdin(), &mut io::sink())?;
            Ok(())
        }
        "agent-tool" => {
            // Stay alive as the parent, like an agent running a tool.
            let status = Command::new(&args[2]).args(&args[3..]).status().await?;
            std::process::exit(status.code().unwrap_or(1))
        }
        "retained-terminal" => retained_terminal(&args[2]).await,
        "retained-terminal-client" => retained_terminal_client(&args[2], &args[3]).await,
        _ => crate::providers::peer(&args[1..]).await,
    }
}

async fn terminal_owner(control: &std::ffi::OsStr) -> io::Result<()> {
    let mut stream = BufReader::new(UnixStream::connect(std::path::Path::new(control)).await?);
    let mut line = String::new();
    while stream.read_line(&mut line).await? != 0 {
        let request: Value = serde_json::from_str(&line)?;
        let path = |key: &str| request[key].as_str().ok_or_else(invalid);
        let args: Vec<String> = serde_json::from_value(request["args"].clone())?;
        let env: Vec<(String, String)> = serde_json::from_value(request["env"].clone())?;
        let status = Command::new(path("program")?)
            .args(args)
            .envs(env)
            .stdout(std::fs::File::create(path("stdout")?)?)
            .stderr(std::fs::File::create(path("stderr")?)?)
            .kill_on_drop(true)
            .status()
            .await?;
        stream
            .get_mut()
            .write_all(format!("{}\n", json!(status.code())).as_bytes())
            .await?;
        line.clear();
    }
    Ok(())
}

pub(super) fn variable(name: &str) -> io::Result<PathBuf> {
    env::var_os(name).map(PathBuf::from).ok_or_else(invalid)
}

pub(super) fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub(crate) fn record_provider_socket(path: &std::path::Path) -> io::Result<()> {
    let marker = json!([std::process::id(), path]);
    std::fs::write(variable("AZAMI_E2E_PROVIDER_SOCKET")?, marker.to_string())
}

fn input_fault(flag: &str, text: &str) -> bool {
    env::var(flag).is_ok_and(|body| body == "1" || text.lines().any(|line| line == body))
}

pub(super) fn discards_input(text: &str) -> bool {
    input_fault("AZAMI_E2E_DROP_INPUT", text)
}

pub(super) async fn record_input(text: &str) -> io::Result<()> {
    use std::io::Write as _;
    let (transcript, event) = match env::var_os("AZAMI_E2E_MISROUTE_INPUT") {
        Some(directory) => {
            let directory = PathBuf::from(directory);
            (
                directory.join("conversation.jsonl"),
                directory.join("input.sock"),
            )
        }
        None => (
            variable("AZAMI_E2E_TRANSCRIPT")?,
            variable("AZAMI_E2E_INPUT_EVENT")?,
        ),
    };
    let mut transcript = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(transcript)?;
    let frame = format!("{}\n", json!(text));
    transcript.write_all(frame.as_bytes())?;
    if input_fault("AZAMI_E2E_DUPLICATE_INPUT", text) {
        transcript.write_all(frame.as_bytes())?;
    }
    UnixStream::connect(event).await?;
    Ok(())
}

pub(super) async fn cli_control_with(
    configure: impl Fn(&mut Command),
    provider_event: impl AsyncFnMut(&str) -> io::Result<Value>,
) -> io::Result<()> {
    if env::var_os("AZAMI_E2E_CAPTURE_TERMINAL_INPUT").is_some() {
        tokio::select! {
            result = serve_cli_control(configure, provider_event) => result,
            result = capture_terminal_input() => result,
        }
    } else {
        serve_cli_control(configure, provider_event).await
    }
}

async fn capture_terminal_input() -> io::Result<()> {
    let (finished, result) = tokio::sync::oneshot::channel();
    // Closing the fixture terminal ends this reader. Do not tie a blocking
    // terminal read to the asynchronous runtime's shutdown.
    std::thread::Builder::new()
        .name("fixture terminal input".into())
        .spawn(move || {
            let _ = finished.send(read_terminal_input());
        })?;
    result.await.map_err(io::Error::other)?
}

fn read_terminal_input() -> io::Result<()> {
    use std::{
        io::{Read as _, Write as _},
        os::unix::net::UnixStream,
    };
    let mut terminal = std::fs::File::open("/dev/tty")?;
    let mut transcript = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(variable("AZAMI_E2E_TERMINAL_TRANSCRIPT")?)?;
    let mut buffer = [0; 4096];
    loop {
        let read = terminal.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        transcript.write_all(&buffer[..read])?;
        UnixStream::connect(variable("AZAMI_E2E_INPUT_EVENT")?)?;
    }
}

async fn serve_cli_control(
    configure: impl Fn(&mut Command),
    provider_event: impl AsyncFnMut(&str) -> io::Result<Value>,
) -> io::Result<()> {
    let stream = UnixStream::connect(variable("AZAMI_E2E_CONTROL")?).await?;
    serve_control_stream(stream, configure, provider_event).await
}

async fn serve_control_stream(
    stream: UnixStream,
    configure: impl Fn(&mut Command),
    mut provider_event: impl AsyncFnMut(&str) -> io::Result<Value>,
) -> io::Result<()> {
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    while stream.read_line(&mut line).await? != 0 {
        let request: Value = serde_json::from_str(&line)?;
        if request["exit"] == true {
            return Ok(());
        }
        let output = if let Some(event) = request["provider_event"].as_str() {
            provider_event(event).await?
        } else if let Some(requests) = request.as_array() {
            let start = Barrier::new(requests.len());
            let results = futures_util::future::try_join_all(
                requests
                    .iter()
                    .map(|request| invoke_cli(request, Some(&start), &configure)),
            )
            .await?;
            Value::Array(results)
        } else {
            invoke_cli(&request, None, &configure).await?
        };
        let mut response = output.to_string();
        response.push('\n');
        stream.get_mut().write_all(response.as_bytes()).await?;
        line.clear();
    }
    Ok(())
}

pub(super) async fn invoke_cli(
    request: &Value,
    start: Option<&Barrier>,
    configure: &impl Fn(&mut Command),
) -> io::Result<Value> {
    let args = request["args"].as_array().ok_or_else(invalid)?;
    let binary = variable("AZAMI_E2E_BINARY")?;
    // An agent started by this process can run the command instead.
    let mut command = match request["through"].as_str() {
        Some(agent) => {
            let mut command = Command::new(env::current_exe()?.with_file_name(agent));
            command.arg("agent-tool").arg(binary);
            command
        }
        None => Command::new(binary),
    };
    command.args(["--lang", request["language"].as_str().unwrap_or("en")]);
    if request["json"] != false {
        command.arg("--json");
    }
    configure(&mut command);
    for (name, value) in request["env"].as_object().into_iter().flatten() {
        command.env(name, value.as_str().ok_or_else(invalid)?);
    }
    for arg in args {
        command.arg(arg.as_str().ok_or_else(invalid)?);
    }
    let stdin = request["stdin"].as_str();
    let mut child = command
        .stdin(stdin.map_or_else(Stdio::null, |_| Stdio::piped()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    // Release the input only once every sender has started.
    if let Some(start) = start {
        start.wait().await;
    }
    if let Some(stdin) = stdin {
        child
            .stdin
            .take()
            .ok_or_else(invalid)?
            .write_all(stdin.as_bytes())
            .await?;
    }
    let output = child.wait_with_output().await?;
    Ok(json!({
        "status": output.status.code(),
        "stdout": String::from_utf8_lossy(&output.stdout),
        "stderr": String::from_utf8_lossy(&output.stderr),
    }))
}

async fn retained_terminal(endpoint: &std::ffi::OsStr) -> io::Result<()> {
    let listener = tokio::net::UnixListener::bind(std::path::Path::new(endpoint))?;
    println!("retained terminal ready");
    loop {
        let (stream, _) = listener.accept().await?;
        serve_terminal_agent(stream).await?;
    }
}

async fn serve_terminal_agent(stream: UnixStream) -> io::Result<()> {
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    if stream.read_line(&mut line).await? == 0 {
        return Ok(());
    }
    let request: Value = serde_json::from_str(&line)?;
    let path = |key: &str| request[key].as_str().ok_or_else(invalid);
    let args: Vec<String> = serde_json::from_value(request["args"].clone())?;
    let env: Vec<(String, String)> = serde_json::from_value(request["env"].clone())?;
    let mut child = Command::new(path("program")?)
        .args(args)
        .env_clear()
        .envs(env)
        .current_dir(path("cwd")?)
        .kill_on_drop(true)
        .spawn()?;
    std::fs::write(
        path("pid_file")?,
        child.id().ok_or_else(invalid)?.to_string(),
    )?;
    line.clear();
    tokio::select! {
        status = child.wait() => {
            let frame = format!("{}\n", status?.code().unwrap_or(1));
            let _ = stream.get_mut().write_all(frame.as_bytes()).await;
        }
        disconnected = stream.read_line(&mut line) => {
            disconnected?;
            child.kill().await?;
        }
    }
    Ok(())
}

async fn retained_terminal_client(
    endpoint: &std::ffi::OsStr,
    request: &std::ffi::OsStr,
) -> io::Result<()> {
    let mut stream = BufReader::new(UnixStream::connect(std::path::Path::new(endpoint)).await?);
    stream.get_mut().write_all(&std::fs::read(request)?).await?;
    stream.get_mut().write_all(b"\n").await?;
    let mut result = String::new();
    stream.read_line(&mut result).await?;
    match result.trim() {
        "0" => Ok(()),
        code => Err(io::Error::other(format!("terminal agent exited {code}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn provider_events_reuse_the_peer_connection() -> crate::Result<()> {
        let (peer, control) = UnixStream::pair()?;
        let mut count = 0;
        let server = serve_control_stream(
            peer,
            |_| {},
            async |event| {
                if event != "clear-session" {
                    return Err(invalid());
                }
                count += 1;
                Ok(json!({"session": format!("fixture-session-{count}")}))
            },
        );
        let client = async {
            let mut control = BufReader::new(control);
            for expected in ["fixture-session-1", "fixture-session-2"] {
                control
                    .get_mut()
                    .write_all(b"{\"provider_event\":\"clear-session\"}\n")
                    .await?;
                let mut line = String::new();
                control.read_line(&mut line).await?;
                let result: Value = serde_json::from_str(&line)?;
                assert_eq!(result["session"], expected);
            }
            control.get_mut().write_all(b"{\"exit\":true}\n").await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        };
        let (server, client) = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            tokio::join!(server, client)
        })
        .await?;
        server?;
        client?;
        assert_eq!(count, 2);
        Ok(())
    }
}
