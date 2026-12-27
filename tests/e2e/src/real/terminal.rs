//! A real conversation in an isolated ordinary terminal.

use std::{
    fs::{self, File},
    io::{self, Read as _, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::Arc,
};

use rustix::termios::{Winsize, tcsetwinsize};
use tokio::{
    process::{Child, Command},
    task::JoinHandle,
    time::Instant,
};

use crate::{Result, world::Console};

use super::{
    Control, ConversationInput, LocalModel, ModelState, RealConversation, conversation::Submit,
};

pub struct TerminalConversation {
    pub conversation: RealConversation<'static>,
    pub model: Arc<ModelState>,
    child: Child,
    terminal_input: File,
    pub(crate) provider_pid: Option<u32>,
    pub(crate) delivery_socket: Option<PathBuf>,
    stop_output: Option<UnixStream>,
    output: JoinHandle<io::Result<()>>,
}

pub(crate) struct Launch<'a> {
    pub command: Command,
    pub terminal: File,
    pub ready: &'a str,
    pub directory: &'a Path,
    pub profile: PathBuf,
    pub inputs: fn(&Path) -> io::Result<Vec<ConversationInput>>,
    pub model: LocalModel,
    pub control: Control,
    pub deadline: Instant,
    pub submit: Option<Box<Submit<'static>>>,
    pub turn_finished: super::conversation::TurnFinished,
}

impl TerminalConversation {
    pub(crate) async fn start(launch: Launch<'_>) -> Result<Self> {
        let Launch {
            mut command,
            terminal,
            ready,
            directory,
            profile,
            inputs,
            model,
            control,
            deadline,
            submit,
            turn_finished,
        } = launch;
        tcsetwinsize(
            &terminal,
            Winsize {
                ws_row: 28,
                ws_col: 100,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )?;
        let mut console = Console::new(terminal.try_clone()?)?;
        let mut child = command.spawn()?;
        tokio::select! {
            ready = console.until(ready, deadline) => ready?,
            status = child.wait() => {
                let mut startup = String::new();
                let _ = terminal.try_clone()?.read_to_string(&mut startup);
                eprintln!("TERMINAL STARTUP OUTPUT {startup:?}");
                return Err(io::Error::other(format!("agent exited before its terminal was ready: {}", status?)).into());
            },
        }
        let reader = terminal.try_clone()?;
        let log = fs::File::create(directory.join("terminal.log"))?;
        let (stop_output, stop_signal) = UnixStream::pair()?;
        let output = tokio::task::spawn_blocking(move || drain(reader, log, stop_signal, deadline));
        let state = model.state.clone();
        let terminal_input = terminal.try_clone()?;
        let submit = submit.unwrap_or_else(|| {
            let terminal = Arc::new(terminal);
            Box::new(move |marker| {
                let terminal = terminal.clone();
                Box::pin(async move {
                    write!(&*terminal, "{marker}\r")?;
                    Ok(())
                })
            })
        });
        let conversation = RealConversation::new(profile, inputs, model, control, submit, deadline)
            .with_turn_completion(turn_finished);
        Ok(Self {
            conversation,
            model: state,
            child,
            terminal_input,
            provider_pid: None,
            delivery_socket: None,
            stop_output: Some(stop_output),
            output,
        })
    }

    pub(crate) fn send_terminal_line(&self, line: &str) -> io::Result<()> {
        write!(&self.terminal_input, "{line}\r")
    }

    pub(crate) fn pid(&self) -> Option<u32> {
        self.provider_pid.or_else(|| self.child.id())
    }

    pub(crate) async fn await_exit(mut self, deadline: Instant) -> Result<()> {
        let status = tokio::time::timeout_at(deadline, self.child.wait()).await??;
        drop(self.stop_output.take());
        (&mut self.output).await??;
        if !status.success() {
            return Err(io::Error::other(format!("agent did not exit cleanly: {status}")).into());
        }
        Ok(())
    }

    pub async fn stop(mut self) -> Result<()> {
        self.child.kill().await?;
        drop(self.stop_output.take());
        (&mut self.output).await??;
        Ok(())
    }
}

impl Drop for TerminalConversation {
    fn drop(&mut self) {
        drop(self.stop_output.take());
    }
}

fn drain(mut terminal: File, mut log: File, stop: UnixStream, deadline: Instant) -> io::Result<()> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut buffer = [0; 4096];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        let duration = Timespec {
            tv_sec: remaining.as_secs() as i64,
            tv_nsec: remaining.subsec_nanos().into(),
        };
        let mut fds = [
            PollFd::new(&terminal, PollFlags::IN),
            PollFd::new(&stop, PollFlags::IN),
        ];
        match poll(&mut fds, Some(&duration)) {
            Ok(0) => return Ok(()),
            Err(rustix::io::Errno::INTR) => continue,
            result => {
                result?;
            }
        }
        if !fds[1].revents().is_empty() {
            return Ok(());
        }
        match terminal.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(bytes) => log.write_all(&buffer[..bytes])?,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(error) if matches!(error.raw_os_error(), Some(5 | 9)) => {
                return Ok(());
            }
            Err(error) => return Err(error),
        }
    }
}
