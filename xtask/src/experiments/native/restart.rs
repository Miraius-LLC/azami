use super::worker::{LaunchAgent, plist, xml_arguments, xml_escape};
use super::{elapsed_ms, output, poll, random_hex, scratch};
use crate::experiments::{Result, invalid};
use serde_json::json;
use std::{
    fs::{self, OpenOptions, Permissions},
    io::{self, Read as _, Write as _},
    net::Shutdown,
    os::unix::{
        fs::{FileTypeExt as _, PermissionsExt as _},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const MAC: bool = cfg!(target_os = "macos");

fn measure_receiver(mode: &str, root: &Path) -> Result<()> {
    let endpoint = root.join("receipt.sock");
    let listener = if mode == "retry" {
        let socket = UnixListener::bind(&endpoint)?;
        fs::set_permissions(&endpoint, Permissions::from_mode(0o600))?;
        socket
    } else {
        UnixListener::from(nix::unistd::dup(io::stdin()).map_err(io::Error::from)?)
    };
    if !endpoint.metadata()?.file_type().is_socket()
        || listener.local_addr()?.as_pathname().is_none()
    {
        return Err(invalid("expected a managed Unix listening socket"));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut term=tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        let mut spool=OpenOptions::new().create(true).append(true).open(root.join("spool"))?;
        fs::write(root.join("pid.next"),std::process::id().to_string())?;
        fs::rename(root.join("pid.next"),root.join("pid"))?;
        let (send,finish)=tokio::sync::oneshot::channel();
        thread::spawn(move || {
            let receive=(|| -> io::Result<()> {
                for peer in listener.incoming() {
                    let mut peer=peer?;
                    let mut payload=Vec::new();
                    (&mut peer).take(128).read_to_end(&mut payload)?;
                    if !payload.is_empty() {
                        spool.write_all(&payload)?;
                        spool.sync_all()?;
                        if let Err(error)=peer.write_all(b"saved\n")
                            && !matches!(error.kind(),io::ErrorKind::BrokenPipe|io::ErrorKind::ConnectionReset)
                        { return Err(error); }
                    }
                }
                Ok(())
            })();
            let _=send.send(receive);
        });
        let result=tokio::select! {
            _=term.recv()=>Ok(()),
            result=finish=>result.map_err(|_| invalid("receipt receiver stopped unexpectedly"))?.map_err(Into::into),
        };
        fs::remove_file(root.join("pid"))?;
        if mode=="retry" { fs::remove_file(&endpoint)?; }
        result
    })
}

fn systemctl(args: &[&str]) -> Result<String> {
    output(Command::new("systemctl").arg("--user").args(args), 18)
}

fn quote_systemd(argument: &str) -> String {
    format!(
        "\"{}\"",
        argument
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$")
    )
}

enum Manager {
    Mac(LaunchAgent),
    Linux {
        service: String,
        socket: Option<String>,
    },
}

impl Manager {
    fn start(root: &Path, mode: &str) -> Result<Self> {
        let binary = std::env::current_exe()?;
        let args = vec![
            binary.to_string_lossy().into_owned(),
            "experiment".into(),
            "single-worker-stage1-restart".into(),
            "receive".into(),
            mode.into(),
            root.to_string_lossy().into_owned(),
        ];
        let label = format!("org.azami.trial.receipt.{}", random_hex::<5>()?);
        let endpoint = root.join("receipt.sock");
        if MAC {
            let definition = root.join(format!("{label}.plist"));
            let socket = if mode == "manager" {
                format!(
                    "<key>Sockets</key><dict><key>Receipt</key><dict><key>SockPathName</key><string>{}</string><key>SockPathMode</key><integer>384</integer></dict></dict><key>inetdCompatibility</key><dict><key>Wait</key><true/></dict>",
                    xml_escape(&endpoint.to_string_lossy())
                )
            } else {
                String::new()
            };
            let stderr = if mode == "retry" {
                format!(
                    "<key>StandardErrorPath</key><string>{}</string>",
                    xml_escape(&root.join("receiver.log").to_string_lossy())
                )
            } else {
                String::new()
            };
            fs::write(
                &definition,
                plist(&format!(
                    "<key>Label</key><string>{label}</string><key>ProgramArguments</key><array>{}</array><key>RunAtLoad</key><true/><key>KeepAlive</key><false/><key>Umask</key><integer>63</integer>{socket}{stderr}",
                    xml_arguments(&args)
                )),
            )?;
            let mut job = LaunchAgent::new(&label, definition);
            job.bootstrap()?;
            Ok(Self::Mac(job))
        } else {
            let service = format!("{label}.service");
            let service_path = root.join(&service);
            let socket = (mode == "manager").then(|| format!("{label}.socket"));
            let args = args
                .iter()
                .map(|arg| quote_systemd(arg))
                .collect::<Vec<_>>()
                .join(" ");
            let standard_input = if socket.is_some() {
                "StandardInput=socket\n"
            } else {
                ""
            };
            fs::write(
                &service_path,
                format!("[Service]\nType=exec\nExecStart={args}\nUMask=0077\n{standard_input}"),
            )?;
            if let Some(socket) = &socket {
                let path = root.join(socket);
                fs::write(
                    &path,
                    format!(
                        "[Socket]\nListenStream={}\nSocketMode=0600\nRemoveOnStop=yes\n",
                        endpoint.display()
                    ),
                )?;
                systemctl(&[
                    "link",
                    "--runtime",
                    &service_path.to_string_lossy(),
                    &path.to_string_lossy(),
                ])?;
            } else {
                systemctl(&["link", "--runtime", &service_path.to_string_lossy()])?;
            }
            let manager = Self::Linux { service, socket };
            if let Self::Linux { service, socket } = &manager {
                if let Some(socket) = socket {
                    systemctl(&["start", socket])?;
                }
                systemctl(&["start", service])?;
            }
            Ok(manager)
        }
    }

    fn stop_receiver(&self) -> Result<()> {
        match self {
            Self::Mac(job) => job.signal(),
            Self::Linux { service, .. } => systemctl(&["stop", service]).map(|_| ()),
        }
    }

    fn start_receiver(&self) -> Result<()> {
        match self {
            Self::Mac(job) => job.restart(),
            Self::Linux { service, .. } => systemctl(&["start", service]).map(|_| ()),
        }
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        if let Self::Linux { service, socket } = self {
            let _ = systemctl(&["stop", service]);
            if let Some(socket) = socket {
                let _ = systemctl(&["stop", socket]);
                let _ = systemctl(&["disable", "--runtime", service, socket]);
            } else {
                let _ = systemctl(&["disable", "--runtime", service]);
            }
            let _ = systemctl(&["daemon-reload"]);
        }
    }
}

fn python_error(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::NotFound => "FileNotFoundError",
        io::ErrorKind::ConnectionRefused => "ConnectionRefusedError",
        io::ErrorKind::ConnectionReset => "ConnectionResetError",
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "TimeoutError",
        io::ErrorKind::BrokenPipe => "BrokenPipeError",
        io::ErrorKind::PermissionDenied => "PermissionError",
        _ => "OSError",
    }
}

fn hook(root: &Path, tag: &str, retry: bool) -> (String, f64) {
    let started = Instant::now();
    let budget = Duration::from_millis(900);
    let mut phase = "connect";
    let result = (|| -> io::Result<&str> {
        let mut peer = loop {
            let remaining = budget.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Ok("connect-timeout");
            }
            match UnixStream::connect(root.join("receipt.sock")) {
                Ok(peer) => break peer,
                Err(error)
                    if retry
                        && matches!(
                            error.kind(),
                            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                        ) =>
                {
                    thread::sleep(Duration::from_millis(25).min(remaining))
                }
                Err(error) => return Err(error),
            }
        };
        phase = "ack";
        peer.set_write_timeout(Some(
            budget
                .saturating_sub(started.elapsed())
                .max(Duration::from_millis(1)),
        ))?;
        writeln!(peer, "{tag}")?;
        peer.shutdown(Shutdown::Write)?;
        let mut ack = Vec::new();
        while ack.len() < 6 {
            peer.set_read_timeout(Some(
                budget
                    .saturating_sub(started.elapsed())
                    .max(Duration::from_millis(1)),
            ))?;
            let mut part = [0; 6];
            let count = peer.read(&mut part[..6 - ack.len()])?;
            if count == 0 {
                break;
            }
            ack.extend_from_slice(&part[..count]);
        }
        Ok(if ack == b"saved\n" { "saved" } else { "no-ack" })
    })();
    let value = result
        .map(str::to_owned)
        .unwrap_or_else(|error| format!("{phase}-{}", python_error(&error)));
    (value, elapsed_ms(started, 2))
}

fn quiet_period(pid: &str) -> Result<()> {
    if MAC {
        let age = output(Command::new("ps").args(["-p", pid, "-o", "etime="]), 18)?;
        if let Some(tail) = age.trim().strip_prefix("00:")
            && let Ok(seconds) = tail.parse::<u64>()
        {
            thread::sleep(Duration::from_secs(11_u64.saturating_sub(seconds)));
        }
    } else {
        thread::sleep(Duration::from_millis(2200));
    }
    Ok(())
}

fn measure(mode: &str, cycles: &str) -> Result<()> {
    if !matches!(mode, "retry" | "manager") {
        return Err(invalid("use retry or manager"));
    }
    let cycles = cycles
        .parse::<usize>()
        .map_err(|_| invalid("invalid cycle count"))?;
    let root = scratch("/tmp", "as1-")?;
    let root = root.path();
    let ready = root.join("pid");
    let endpoint = root.join("receipt.sock");
    let manager = Manager::start(root, mode)?;
    poll("receipt ready", 17, || Ok(ready.exists().then_some(())))?;
    for index in 0..cycles {
        let old = fs::read_to_string(&ready)?;
        quiet_period(&old)?;
        manager.stop_receiver()?;
        poll("receiver stopped", 17, || {
            Ok((!ready.exists()).then_some(()))
        })?;
        let absent = !endpoint.exists();
        let tags = (0..6)
            .map(|j| format!("cycle-{index}-{j}"))
            .collect::<Vec<_>>();
        let ack = thread::scope(|scope| -> Result<_> {
            let pending = tags
                .iter()
                .map(|tag| scope.spawn(|| hook(root, tag, mode == "retry")))
                .collect::<Vec<_>>();
            if mode == "retry" {
                thread::sleep(Duration::from_millis(50));
                manager.start_receiver()?;
            }
            poll("replacement receiver", 17, || {
                Ok(fs::read_to_string(&ready).ok().filter(|pid| pid != &old))
            })?;
            pending
                .into_iter()
                .map(|pending| pending.join().map_err(|_| invalid("hook trial panicked")))
                .collect::<Result<Vec<_>>>()
        })?;
        let rows = fs::read_to_string(root.join("spool")).unwrap_or_default();
        let occurrences = tags
            .iter()
            .map(|tag| rows.lines().filter(|line| line == tag).count())
            .collect::<Vec<_>>();
        let saved = occurrences.iter().filter(|count| **count == 1).count();
        let duplicates: usize = occurrences
            .into_iter()
            .map(|count| count.saturating_sub(1))
            .sum();
        println!(
            "{}",
            json!({"mode":mode,"cycle":index+1,"socket_absent":absent,"saved":saved,"duplicates":duplicates,"acks":ack})
        );
    }
    Ok(())
}

pub(super) fn run(args: &[String]) -> Result<()> {
    match args {
        [mode, cycles] => measure(mode, cycles),
        [verb, mode, root] if verb == "receive" && matches!(mode.as_str(), "retry" | "manager") => {
            measure_receiver(mode, root.as_ref())
        }
        _ => Err(invalid("expected manager or retry and a cycle count")),
    }
}
