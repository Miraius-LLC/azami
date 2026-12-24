//! Hidden Windows pseudoconsole and isolated process support.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    process::{Child, ChildStdin, Command},
    sync::watch,
    time::{Instant, timeout_at},
};

pub mod world;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WINDOWS_POWERSHELL: &str = "System32/WindowsPowerShell/v1.0";

fn system_root() -> io::Result<PathBuf> {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::other("SystemRoot is required to start Windows test processes"))
}

fn powershell() -> io::Result<Command> {
    let path = system_root()?
        .join(WINDOWS_POWERSHELL)
        .join("powershell.exe");
    let mut command = background_command(&path);
    command.args(["-NoProfile", "-NonInteractive"]);
    Ok(command)
}

/// Start a Windows fixture process that does not need a terminal.
pub fn background_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW).kill_on_drop(true);
    command
}

/// Run the Windows peer request inside the caller's isolated environment.
/// Only the launcher supplies the request and evidence paths.
pub async fn run_relay() -> crate::Result<()> {
    let mut args = env::args_os().skip(1);
    let (Some(mode), Some(request), Some(evidence), Some(expires), None) = (
        args.next(),
        args.next(),
        args.next(),
        args.next(),
        args.next(),
    ) else {
        return Err(io::Error::other("Expected: execute REQUEST EVIDENCE DEADLINE_MS").into());
    };
    if mode != "execute" {
        return Err(io::Error::other("Expected the Windows execute request").into());
    }
    let expires: u64 = expires
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid relay deadline"))?
        .parse()?;
    let time_left =
        (UNIX_EPOCH + Duration::from_millis(expires)).duration_since(SystemTime::now())?;
    let deadline = Instant::now() + time_left;
    let request: Value = serde_json::from_slice(&fs::read(request)?)?;
    let program: PathBuf = serde_json::from_value(request["program"].clone())?;
    let arguments: Vec<String> = serde_json::from_value(request["arguments"].clone())?;
    let body: Option<String> = serde_json::from_value(request["body"].clone())?;
    if !program.is_absolute() {
        return Err(io::Error::other("The Windows relay requires an absolute executable").into());
    }

    let output = child_output(&program, arguments, body, deadline).await?;

    let evidence = PathBuf::from(evidence);
    fs::create_dir(&evidence)?;
    fs::write(evidence.join("stdout"), output.stdout)?;
    fs::write(evidence.join("stderr"), output.stderr)?;
    let code = output
        .status
        .code()
        .ok_or_else(|| io::Error::other("The Windows relay did not record a CLI exit code"))?;
    fs::write(evidence.join("exit"), code.to_string())?;
    Ok(())
}

pub(crate) async fn cli_output(
    program: &Path,
    arguments: Vec<String>,
    body: Option<String>,
) -> io::Result<std::process::Output> {
    let args = ["--lang".to_owned(), "en".to_owned(), "--json".to_owned()]
        .into_iter()
        .chain(arguments);
    child_output(program, args, body, Instant::now() + Duration::from_secs(8)).await
}

async fn child_output(
    program: &Path,
    arguments: impl IntoIterator<Item = String>,
    body: Option<String>,
    deadline: Instant,
) -> io::Result<std::process::Output> {
    let mut command = background_command(program);
    command
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if body.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    timeout_at(deadline, async {
        let mut child = command.spawn()?;
        let input = child.stdin.take();
        let write = async {
            if let Some((mut input, body)) = input.zip(body) {
                input.write_all(body.as_bytes()).await?;
            }
            Ok::<_, io::Error>(())
        };
        let (output, ()) = tokio::try_join!(child.wait_with_output(), write)?;
        Ok::<_, io::Error>(output)
    })
    .await
    .map_err(|_| io::Error::other("The Windows relay deadline elapsed"))?
}

/// A temporary root with an inheritable ACL for the calling user only.
pub async fn private_root(deadline: Instant) -> io::Result<tempfile::TempDir> {
    let root = tempfile::Builder::new().prefix("aze-").tempdir()?;
    let mut command = powershell()?;
    let script = include_str!("windows/private-directory.ps1");
    let status = timeout_at(
        deadline,
        command
            .args(["-Command", script])
            .env("AZAMI_E2E_PRIVATE_ROOT", root.path())
            .status(),
    )
    .await
    .map_err(|_| io::Error::other("Timed out restricting the Windows E2E directory"))??;
    if !status.success() {
        return Err(io::Error::other(format!(
            "Could not restrict the Windows E2E directory: {status}"
        )));
    }
    Ok(root)
}

/// Set the paths that native Windows tools need inside the fixture.
pub fn fixture_environment(
    root: &Path,
    executable_dir: &Path,
) -> io::Result<Vec<(OsString, OsString)>> {
    let system_root = system_root()?;
    let system32 = system_root.join("System32");
    let powershell = system_root.join(WINDOWS_POWERSHELL);
    let path = std::env::join_paths([executable_dir, &system32, &system_root, &powershell])
        .map_err(io::Error::other)?;
    let mut values = vec![
        (OsString::from("PATH"), path),
        (
            OsString::from("SystemRoot"),
            system_root.clone().into_os_string(),
        ),
        (OsString::from("WINDIR"), system_root.into_os_string()),
    ];
    for (folder, names) in [
        ("home", &["HOME", "USERPROFILE"][..]),
        ("local", &["LOCALAPPDATA"]),
        ("roaming", &["APPDATA"]),
        ("tmp", &["TEMP", "TMP"]),
        ("config", &["XDG_CONFIG_HOME"]),
        ("data", &["XDG_DATA_HOME"]),
        ("state", &["XDG_STATE_HOME"]),
        ("cache", &["XDG_CACHE_HOME"]),
        ("runtime", &["XDG_RUNTIME_DIR"]),
    ] {
        let path = root.join(folder);
        fs::create_dir_all(&path)?;
        for name in names {
            values.push((OsString::from(name), path.as_os_str().to_owned()));
        }
    }
    Ok(values)
}

/// Owns one pseudoconsole and the job containing its attached process tree.
pub struct Terminal {
    helper: Child,
    input: ChildStdin,
    activity: watch::Receiver<Option<String>>,
    pub pid: u32,
    pub output: PathBuf,
}

impl Terminal {
    pub async fn spawn(
        directory: &Path,
        program: &Path,
        arguments: &[&str],
        environment: &[(OsString, OsString)],
        deadline: Instant,
    ) -> io::Result<Self> {
        let script = directory.join("terminal.ps1");
        let launch = directory.join("terminal-launch.json");
        let output = directory.join("terminal-output.log");
        fs::write(
            directory.join("terminal.cs"),
            include_str!("windows/terminal.cs"),
        )?;
        fs::write(&script, include_str!("windows/terminal.ps1"))?;
        fs::write(
            &launch,
            serde_json::to_vec(&json!({
                "program": program, "arguments": arguments, "directory": directory, "output": &output,
            }))?,
        )?;
        let mut helper = powershell()?
            .env_clear()
            .envs(environment.iter().map(|(key, value)| (key, value)))
            .args([OsStr::new("-File"), script.as_os_str(), launch.as_os_str()])
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(fs::File::create(directory.join("terminal-helper.log"))?)
            .spawn()?;
        let input = helper
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Missing terminal control input"))?;
        let mut ready = String::new();
        let mut control = BufReader::new(
            helper
                .stdout
                .take()
                .ok_or_else(|| io::Error::other("Missing terminal readiness output"))?,
        );
        timeout_at(deadline, control.read_line(&mut ready))
            .await
            .map_err(|_| io::Error::other("Timed out starting a private pseudoconsole"))??;
        let ready: Value = serde_json::from_str(&ready).map_err(|error| {
            io::Error::other(format!("Private terminal did not start: {error}"))
        })?;
        let pid = ready["pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|pid| *pid != 0)
            .ok_or_else(|| io::Error::other("Missing terminal process ID"))?;
        let (activity, receiver) = watch::channel(None);
        tokio::spawn(async move {
            let mut lines = control.lines();
            loop {
                let failure = match lines.next_line().await {
                    Ok(Some(line)) if line == "output" => None,
                    Ok(Some(line)) => Some(format!("Unexpected terminal control line: {line:?}")),
                    Ok(None) => break,
                    Err(error) => Some(format!("Terminal control read failed: {error}")),
                };
                let failed = failure.is_some();
                if activity.send(failure).is_err() || failed {
                    break;
                }
            }
        });
        Ok(Self {
            helper,
            input,
            activity: receiver,
            pid,
            output,
        })
    }

    pub async fn send(&mut self, input: &str, deadline: Instant) -> io::Result<()> {
        self.request(json!({"input": input}), deadline).await
    }

    pub async fn until_output(&mut self, text: &str, deadline: Instant) -> io::Result<()> {
        timeout_at(deadline, async {
            loop {
                let output = fs::read(&self.output)?;
                if String::from_utf8_lossy(&output).contains(text) {
                    return Ok(());
                }
                if let Some(failure) = self.activity.borrow().as_ref() {
                    return Err(io::Error::other(failure.clone()));
                }
                if self.activity.changed().await.is_err() {
                    let status = self.helper.wait().await?;
                    let helper_log = self.output.with_file_name("terminal-helper.log");
                    return Err(io::Error::other(format!(
                        "Private terminal closed before emitting {text:?} ({status}); helper log: {}",
                        helper_log.display()
                    )));
                }
            }
        })
        .await
        .map_err(|_| io::Error::other(format!("Private terminal did not emit {text:?}")))?
    }

    /// Check provider evidence whenever the private terminal reports activity.
    pub async fn until_evidence(
        &self,
        deadline: Instant,
        mut check: impl FnMut() -> crate::Result<bool>,
    ) -> crate::Result<()> {
        let mut activity = self.activity.clone();
        timeout_at(deadline, async {
            loop {
                if check()? {
                    return Ok(());
                }
                if let Some(failure) = activity.borrow().as_ref() {
                    return Err(io::Error::other(failure.clone()).into());
                }
                activity.changed().await.map_err(|_| {
                    io::Error::other("Private terminal closed before provider evidence")
                })?;
            }
        })
        .await
        .map_err(|_| io::Error::other("Provider evidence deadline elapsed"))?
    }

    pub async fn stop(mut self, deadline: Instant) -> io::Result<()> {
        self.request(json!({"stop": true}), deadline).await?;
        let status = timeout_at(deadline, self.helper.wait())
            .await
            .map_err(|_| io::Error::other("Timed out closing the private pseudoconsole"))??;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "Private terminal helper exited: {status}"
            )))
        }
    }

    async fn request(&mut self, request: Value, deadline: Instant) -> io::Result<()> {
        let mut request = serde_json::to_vec(&request)?;
        request.push(b'\n');
        timeout_at(deadline, self.input.write_all(&request))
            .await
            .map_err(|_| {
                io::Error::other("Private terminal did not accept input before the deadline")
            })?
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    #[ignore = "Run the Windows terminal smoke check explicitly"]
    async fn private_terminal_runs_commands_in_the_disposable_home() -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(20);
        let root = private_root(deadline).await?;
        if let Err(error) = check_private_terminal(root.path(), deadline).await {
            // This smoke test uses no enrollment or credentials. Retain the
            // private transcript and launcher log together on failure.
            let evidence = root.keep();
            return Err(io::Error::other(format!(
                "Private terminal check failed: {error}; evidence: {}",
                evidence.display()
            )));
        }
        Ok(())
    }

    async fn check_private_terminal(root: &Path, deadline: Instant) -> io::Result<()> {
        let mut environment = fixture_environment(root, root)?;
        environment.push((
            "AZAMI_E2E_EXPECTED".into(),
            "isolated-terminal-command".into(),
        ));
        let cmd = system_root()?.join("System32").join("cmd.exe");
        let mut terminal =
            Terminal::spawn(root, &cmd, &["/d", "/q"], &environment, deadline).await?;
        terminal.send("echo %AZAMI_E2E_EXPECTED%", deadline).await?;
        terminal
            .until_output("isolated-terminal-command", deadline)
            .await?;
        terminal.send("echo %LOCALAPPDATA%", deadline).await?;
        terminal
            .until_output(&root.join("local").display().to_string(), deadline)
            .await?;
        let pid = terminal.pid;
        terminal.stop(deadline).await?;

        // Inspect the owned process by PID once the pseudoconsole job closed.
        let mut probe = powershell()?;
        let status = timeout_at(
            deadline,
            probe
                .args(["-Command", "
                    $directory = Get-Acl -LiteralPath $env:AZAMI_E2E_ROOT
                    $identity = [Security.Principal.WindowsIdentity]::GetCurrent().User
                    $rules = $directory.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
                    if (-not $directory.AreAccessRulesProtected -or $rules.Count -ne 1 -or
                        $rules[0].IdentityReference -ne $identity -or $rules[0].IsInherited -or
                        (Get-Process -Id $env:AZAMI_E2E_PID -ErrorAction SilentlyContinue)) { exit 1 }
                "])
                .env("AZAMI_E2E_ROOT", root)
                .env("AZAMI_E2E_PID", pid.to_string())
                .status(),
        )
        .await
        .map_err(|_| io::Error::other("Timed out checking that the terminal child exited"))??;
        if !status.success() {
            return Err(io::Error::other(
                "the private ACL or terminal process cleanup check failed",
            ));
        }
        Ok(())
    }
}
