//! Single-reader terminal input. A private PTY provides OS canonical editing.
use std::{
    io::{self, Write},
    os::fd::OwnedFd,
    thread,
    time::Duration,
};

use azami_i18n::{Catalog, Language};
use crossterm::{
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute,
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{Mode, OFlags, fcntl_setfl, open},
    io::{FdFlags, fcntl_setfd},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{
        InputModes, LocalModes, OptionalActions, OutputModes, QueueSelector, SpecialCodeIndex,
        Termios, tcflush, tcgetattr, tcsetattr,
    },
};
use tokio::sync::mpsc;

use super::{ConsoleAction, ConsoleEvent};

// The draft must fit in the PTY canonical buffer including its delimiter.
// Reject overlong input before handing it to the kernel, which can discard it.
#[cfg(target_os = "linux")]
const MAX_DRAFT: usize = 4095;
#[cfg(target_os = "macos")]
const MAX_DRAFT: usize = 1023;
const LITERAL_NEXT: u8 = 22;
const REPRINT: u8 = 18;
const ERASE: u8 = 127;
const KILL: u8 = 21;
const WORD_ERASE: u8 = 23;

pub(super) struct Console {
    master: OwnedFd,
    slave: OwnedFd,
    events: mpsc::Receiver<io::Result<Event>>,
    reader: Option<thread::JoinHandle<()>>,
    original: Option<Termios>,
    catalog: Box<Catalog>,
    typing: bool,
    draft_bytes: usize,
    waiting_task: bool,
    pending_prompt: Option<String>,
}

impl Console {
    pub(super) fn open(language: Language) -> io::Result<Self> {
        let (send, events) = mpsc::channel(1);
        let mut console = Self::editor(language, events)?;
        let stdin = io::stdin();
        let original = tcgetattr(&stdin)?;
        let mut raw = original.clone();
        raw.make_raw();
        raw.output_modes = original.output_modes;
        tcsetattr(&stdin, OptionalActions::Now, &raw)?;
        console.original = Some(original);
        execute!(io::stdout(), EnableBracketedPaste)?;
        console.reader = Some(
            thread::Builder::new()
                .name("codex-terminal-input".into())
                .spawn(move || {
                    while !send.is_closed() {
                        let stdin = io::stdin();
                        let mut fds = [PollFd::new(&stdin, PollFlags::IN)];
                        if poll(&mut fds, Some(&Timespec::default())).is_ok()
                            && fds[0].revents().intersects(PollFlags::HUP | PollFlags::ERR)
                        {
                            return;
                        }
                        match event::poll(Duration::from_millis(50)) {
                            Ok(false) => continue,
                            Ok(true) => match event::read() {
                                Ok(event @ Event::Paste(_)) => {
                                    if send.blocking_send(Ok(event)).is_err() {
                                        return;
                                    }
                                }
                                Ok(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                                    if send.blocking_send(Ok(Event::Key(key))).is_err() {
                                        return;
                                    }
                                }
                                Ok(_) => {}
                                Err(error) => {
                                    let _ = send.blocking_send(Err(error));
                                    return;
                                }
                            },
                            Err(error) => {
                                let _ = send.blocking_send(Err(error));
                                return;
                            }
                        }
                    }
                })?,
        );
        Ok(console)
    }

    fn editor(language: Language, events: mpsc::Receiver<io::Result<Event>>) -> io::Result<Self> {
        let catalog = azami_cli::product_catalog(language).map_err(io::Error::other)?;
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
        fcntl_setfd(&master, FdFlags::CLOEXEC)?;
        fcntl_setfl(&master, OFlags::RDWR | OFlags::NONBLOCK)?;
        grantpt(&master)?;
        unlockpt(&master)?;
        let slave = open(
            ptsname(&master, Vec::new())?,
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )?;
        let mut cooked = tcgetattr(&slave)?;
        cooked.output_modes.remove(OutputModes::OPOST);
        cooked.local_modes.insert(
            LocalModes::ICANON
                | LocalModes::IEXTEN
                | LocalModes::ECHO
                | LocalModes::ECHOE
                | LocalModes::ECHOK,
        );
        cooked
            .local_modes
            .remove(LocalModes::ISIG | LocalModes::ECHONL | LocalModes::EXTPROC);
        cooked
            .input_modes
            .remove(InputModes::IXON | InputModes::IXOFF | InputModes::IGNCR);
        cooked
            .input_modes
            .insert(InputModes::ICRNL | InputModes::IUTF8);
        cooked.special_codes[SpecialCodeIndex::VERASE] = ERASE;
        cooked.special_codes[SpecialCodeIndex::VKILL] = KILL;
        cooked.special_codes[SpecialCodeIndex::VWERASE] = WORD_ERASE;
        cooked.special_codes[SpecialCodeIndex::VREPRINT] = REPRINT;
        cooked.special_codes[SpecialCodeIndex::VLNEXT] = LITERAL_NEXT;
        tcsetattr(&slave, OptionalActions::Now, &cooked)?;

        Ok(Self {
            master,
            slave,
            events,
            reader: None,
            original: None,
            catalog: Box::new(catalog),
            typing: false,
            draft_bytes: 0,
            waiting_task: false,
            pending_prompt: None,
        })
    }

    #[cfg(test)]
    pub(super) fn fixture(language: Language) -> (Self, mpsc::Sender<io::Result<Event>>) {
        let (events, receiver) = mpsc::channel(2);
        (Self::editor(language, receiver).unwrap(), events)
    }

    pub(super) fn close(&mut self) {
        self.events.close();
    }

    pub(super) fn busy(&self) -> bool {
        self.typing || self.pending_prompt.is_some()
    }

    pub(super) fn typing(&self) -> bool {
        self.typing
    }

    pub(super) fn has_pending_prompt(&self) -> bool {
        self.pending_prompt.is_some()
    }

    pub(super) fn take_prompt(&mut self) -> Option<String> {
        self.pending_prompt.take()
    }

    pub(super) fn keep_prompt(&mut self, prompt: String) {
        self.pending_prompt = Some(prompt);
    }

    fn text(&self, key: &str) -> io::Result<String> {
        self.catalog.render(key, &[]).map_err(io::Error::other)
    }

    pub(super) fn status(&self, display: &mut impl Write) -> io::Result<()> {
        let status = if self.typing && self.has_pending_prompt() {
            "cli-owned-console-typing-command"
        } else if self.typing {
            "cli-owned-console-typing"
        } else if self.pending_prompt.is_some() {
            "cli-owned-console-prompt-waiting"
        } else {
            "cli-owned-console-waiting"
        };
        writeln!(display, "{}", self.text(status)?)?;
        if self.waiting_task {
            writeln!(display, "{}", self.text("cli-owned-console-task-waiting")?)?;
        }
        display.flush()
    }

    pub(super) async fn notice(&self, display: &mut impl Write, text: &[u8]) -> io::Result<()> {
        writeln!(display)?;
        display.write_all(text)?;
        writeln!(display)?;
        self.status(display)?;
        if self.typing {
            self.write(&[REPRINT]).await?;
        }
        Ok(())
    }

    async fn localized_notice(&self, display: &mut impl Write, key: &str) -> io::Result<()> {
        self.notice(display, self.text(key)?.as_bytes()).await
    }

    pub(super) async fn task_waiting(&mut self, display: &mut impl Write) -> io::Result<()> {
        if !self.waiting_task {
            self.waiting_task = true;
            self.notice(display, b"").await?;
        }
        Ok(())
    }

    pub(super) fn task_started(&mut self, display: &mut impl Write) -> io::Result<()> {
        if self.waiting_task {
            self.waiting_task = false;
            self.status(display)?;
        }
        Ok(())
    }

    pub(super) async fn receive(&mut self) -> ConsoleEvent {
        let mut bytes = [0; 4096];
        tokio::select! {
            biased;
            event = self.events.recv() => match event {
                Some(Ok(event)) => ConsoleEvent::Key(event),
                Some(Err(error)) => ConsoleEvent::Line(Err(error)),
                None => ConsoleEvent::Closed,
            },
            size = ready(|| rustix::io::read(&self.master, &mut bytes)), if self.typing => match size {
                Ok(0) => ConsoleEvent::Closed,
                Ok(size) => ConsoleEvent::Echo(bytes[..size].to_vec()),
                Err(error) => ConsoleEvent::Line(Err(error)),
            },
        }
    }

    async fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let mut remainder = bytes;
        while !remainder.is_empty() {
            let size = editor_io(|| rustix::io::write(&self.master, remainder)).await?;
            if size == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            remainder = &remainder[size..];
        }
        Ok(())
    }

    async fn insert(&mut self, value: &str, display: &mut impl Write) -> io::Result<()> {
        let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
        if normalized.len() > MAX_DRAFT.saturating_sub(self.draft_bytes)
            || normalized
                .chars()
                .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
        {
            return self
                .localized_notice(display, "cli-owned-console-invalid-draft")
                .await;
        }
        let mut quoted = Vec::with_capacity(normalized.len());
        for byte in normalized.bytes() {
            if matches!(byte, b'\n' | b'\t') {
                quoted.push(LITERAL_NEXT);
            }
            quoted.push(byte);
        }
        self.write(&quoted).await?;
        self.draft_bytes += normalized.len();
        Ok(())
    }

    async fn finish(&mut self, display: &mut impl Write) -> io::Result<ConsoleAction> {
        self.write(b"\n").await?;
        let mut bytes = vec![0; MAX_DRAFT + 1];
        let size = editor_io(|| rustix::io::read(&self.slave, bytes.as_mut_slice())).await?;
        drain_echo(display, |bytes| rustix::io::read(&self.master, bytes))?;
        self.typing = false;
        self.draft_bytes = 0;
        let line = bytes[..size]
            .strip_suffix(b"\n")
            .ok_or(io::ErrorKind::InvalidData)?;
        let line = String::from_utf8(line.to_vec()).map_err(io::Error::other)?;
        if self.has_pending_prompt()
            && !line.trim().is_empty()
            && !line.trim_start().starts_with('/')
        {
            self.typing = true;
            self.insert(&line, display).await?;
            self.localized_notice(display, "cli-owned-console-draft-waiting")
                .await?;
            return Ok(ConsoleAction::Continue);
        }
        Ok(ConsoleAction::Line(line))
    }

    pub(super) async fn key(
        &mut self,
        event: Event,
        display: &mut impl Write,
    ) -> io::Result<ConsoleAction> {
        let key = if let Event::Key(key) = event {
            Some(key)
        } else {
            None
        };
        let control = key
            .filter(|key| key.modifiers.contains(KeyModifiers::CONTROL))
            .map(|key| key.code);
        let ctrl_d = matches!(control, Some(KeyCode::Char('d' | 'D')));
        // Some terminals send forward Delete for Ctrl+D.
        let delete = key.is_some_and(|key| {
            matches!(
                (key.code, key.modifiers),
                (KeyCode::Delete, KeyModifiers::NONE | KeyModifiers::CONTROL)
            )
        });
        if !self.busy() && (ctrl_d || delete) {
            return Ok(ConsoleAction::Closed);
        }
        if ctrl_d {
            self.localized_notice(display, "cli-owned-console-draft-kept")
                .await?;
            return Ok(ConsoleAction::Continue);
        }
        match control {
            Some(KeyCode::Char('c')) if self.busy() => {
                if self.typing {
                    tcflush(&self.slave, QueueSelector::IFlush)?;
                    self.typing = false;
                    self.draft_bytes = 0;
                    writeln!(display)?;
                } else {
                    self.pending_prompt = None;
                }
                self.status(display)?;
                return Ok(ConsoleAction::Continue);
            }
            Some(KeyCode::Char('c')) => return Ok(ConsoleAction::Interrupt),
            _ => {}
        }
        let enter = key.is_some_and(|key| key.code == KeyCode::Enter);
        if !self.typing {
            let text = key.is_some_and(|key| {
                matches!(key.code, KeyCode::Char(_))
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            });
            if !enter && !text && !matches!(event, Event::Paste(_)) {
                return Ok(ConsoleAction::Continue);
            }
            self.typing = true;
            self.status(display)?;
            if enter {
                return Ok(ConsoleAction::Continue);
            }
        }
        if enter {
            return self.finish(display).await;
        }
        match event {
            Event::Paste(value) => self.insert(&value, display).await?,
            Event::Key(key) => match (key.code, control) {
                (KeyCode::Char('u'), Some(_)) => {
                    self.write(&[KILL]).await?;
                    self.draft_bytes = 0;
                }
                (KeyCode::Char('w'), Some(_)) => self.write(&[WORD_ERASE]).await?,
                (KeyCode::Backspace, _) => self.write(&[ERASE]).await?,
                (KeyCode::Char(character), None) if !key.modifiers.contains(KeyModifiers::ALT) => {
                    self.insert(character.encode_utf8(&mut [0; 4]), display)
                        .await?;
                }
                (KeyCode::Tab, None) => self.insert("\t", display).await?,
                _ => {}
            },
            _ => {}
        }
        Ok(ConsoleAction::Continue)
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.events.close();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if let Some(original) = &self.original {
            let _ = execute!(io::stdout(), DisableBracketedPaste);
            let stdin = io::stdin();
            let _ = tcsetattr(&stdin, OptionalActions::Now, original);
        }
    }
}

fn drain_echo(
    display: &mut impl Write,
    mut read: impl FnMut(&mut [u8]) -> rustix::io::Result<usize>,
) -> io::Result<()> {
    let mut bytes = [0; 4096];
    loop {
        match rustix::io::retry_on_intr(|| read(&mut bytes)) {
            Ok(0) | Err(rustix::io::Errno::AGAIN) => return display.flush(),
            Ok(size) => display.write_all(&bytes[..size])?,
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn terminal_delete_exits_only_without_a_draft_or_pending_prompt() {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, BufReader};

    const CHILD: &str = "AZAMI_TEST_OWNED_CONSOLE_PTY_CHILD";
    const DELETE: &[u8] = b"\x1b[3~";
    if std::env::var_os(CHILD).is_some() {
        let mut console = Console::open(Language::English).unwrap();
        writeln!(io::stdout(), "PTY ready").unwrap();
        io::stdout().flush().unwrap();
        let mut display = Vec::new();

        assert!(matches!(
            console_key_from_terminal(&mut console, &mut display).await,
            ConsoleAction::Closed
        ));
        for _ in 0..2 {
            assert!(matches!(
                console_key_from_terminal(&mut console, &mut display).await,
                ConsoleAction::Continue
            ));
        }
        console.keep_prompt("pending prompt".into());
        assert!(matches!(
            console_key_from_terminal(&mut console, &mut display).await,
            ConsoleAction::Continue
        ));
        assert_eq!(console.take_prompt().as_deref(), Some("pending prompt"));
        assert!(display.is_empty());

        console
            .key(Event::Paste("keep this draft".into()), &mut display)
            .await
            .unwrap();
        assert!(matches!(
            console_key_from_terminal(&mut console, &mut display).await,
            ConsoleAction::Continue
        ));
        assert!(matches!(
            console.finish(&mut display).await.unwrap(),
            ConsoleAction::Line(line) if line == "keep this draft"
        ));
        for _ in 0..2 {
            assert!(matches!(
                console_key_from_terminal(&mut console, &mut display).await,
                ConsoleAction::Closed
            ));
        }
        return;
    }

    let (terminal, _events) = Console::fixture(Language::English);
    let mut child = tokio::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "owned_codex::typing::terminal_delete_exits_only_without_a_draft_or_pending_prompt",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::from(rustix::io::dup(&terminal.slave).unwrap()))
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let line = lines
                .next_line()
                .await
                .unwrap()
                .expect("PTY child readiness");
            if line.ends_with("PTY ready") {
                break;
            }
        }
        for keys in [
            DELETE,
            b"\x1b[D\x1b[C",
            DELETE,
            DELETE,
            b"\x1b[3;5~\x1b[68;5u",
        ] {
            terminal.write(keys).await.unwrap();
        }
        assert!(child.wait().await.unwrap().success());
    })
    .await
    .expect("PTY child to process the terminal keys");
}

#[cfg(test)]
async fn console_key_from_terminal(console: &mut Console, display: &mut Vec<u8>) -> ConsoleAction {
    let event = console.events.recv().await.unwrap().unwrap();
    console.key(event, display).await.unwrap()
}

#[cfg(test)]
#[test]
fn interrupted_echo_read_preserves_the_submitted_line_display() {
    let mut reads = [
        Ok(1),
        Err(rustix::io::Errno::INTR),
        Ok(1),
        Err(rustix::io::Errno::AGAIN),
    ]
    .into_iter();
    let mut output = Vec::new();
    let mut echo = b"ab".iter();
    drain_echo(&mut output, |bytes| {
        let read = reads.next().unwrap();
        if read == Ok(1) {
            bytes[0] = *echo.next().unwrap();
        }
        read
    })
    .unwrap();
    assert_eq!(output, b"ab");
}

async fn ready<T>(mut operation: impl FnMut() -> rustix::io::Result<T>) -> io::Result<T> {
    loop {
        match operation() {
            Ok(value) => return Ok(value),
            Err(rustix::io::Errno::INTR) => continue,
            Err(rustix::io::Errno::AGAIN) => tokio::time::sleep(Duration::from_millis(5)).await,
            Err(error) => return Err(error.into()),
        }
    }
}

async fn editor_io<T>(operation: impl FnMut() -> rustix::io::Result<T>) -> io::Result<T> {
    tokio::time::timeout(Duration::from_secs(1), ready(operation)).await?
}
