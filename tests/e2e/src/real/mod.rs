//! Local models and launch isolation for real provider adapters.

pub(crate) mod conversation;
pub(crate) mod terminal;

pub use conversation::RealConversation;
pub use terminal::TerminalConversation;

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::{
    io::BufReader,
    net::{UnixListener, UnixStream},
    time::{Instant, timeout_at},
};
use tokio::{net::TcpListener, sync::Notify, task::JoinHandle};

pub struct Control {
    socket: UnixListener,
    tool: String,
}

impl Control {
    pub fn new(path: &Path, peer: &Path, binary: &Path) -> io::Result<Self> {
        let quote = |path: &Path| {
            path.to_str()
                .map(|text| format!("'{}'", text.replace('\'', "'\\''")))
                .ok_or_else(|| io::Error::other("fixture path must be UTF-8"))
        };
        let tool = format!(
            "AZAMI_E2E_CONTROL={} AZAMI_E2E_BINARY={} {} --remote",
            quote(path)?,
            quote(binary)?,
            quote(peer)?,
        );
        Ok(Self {
            socket: UnixListener::bind(path)?,
            tool,
        })
    }

    pub fn tool(&self) -> &str {
        &self.tool
    }

    pub async fn accept(&self, deadline: Instant) -> io::Result<BufReader<UnixStream>> {
        let signal = crate::trace::Signal::begin("real-agent fixture CLI connection");
        match timeout_at(deadline, self.socket.accept()).await {
            Ok(Ok((stream, _))) => {
                signal.seen("fixture control connected");
                Ok(BufReader::new(stream))
            }
            Ok(Err(error)) => {
                signal.tool_failed("the fixture listener failed before Azami CLI invocation");
                Err(error)
            }
            Err(_) => {
                signal.tool_failed(
                    "the model-driven fixture tool never connected to invoke Azami CLI",
                );
                Err(io::Error::other("the provider did not open its CLI"))
            }
        }
    }

    pub async fn invoke(
        &self,
        args: &[&str],
        stdin: Option<&str>,
        deadline: Instant,
        language: Option<&str>,
    ) -> crate::Result<serde_json::Value> {
        let mut stream = self.accept(deadline).await?;
        // Dropping the stream lets the tool exit and the provider finish its turn.
        let request = serde_json::json!({"args": args, "stdin": stdin, "json": language.is_none(), "language": language});
        crate::world::exchange_with_peer(&mut stream, deadline, request, args).await
    }
}

#[derive(Clone)]
pub(crate) struct ModelCommand {
    pub call_id: String,
    pub command: String,
}

#[derive(Default)]
struct Commands {
    commands: BTreeMap<String, ModelCommand>,
    hold: Option<(String, Arc<TurnHold>)>,
}

#[derive(Default)]
pub struct TurnHold {
    pub entered: Notify,
    pub release: Notify,
}

#[derive(Default)]
pub struct ModelState {
    commands: Mutex<Commands>,
    seen: Mutex<HashSet<String>>,
    pub input_changed: Notify,
}

impl ModelState {
    pub fn command(&self, marker: String, command: String) {
        let previous = self.commands.lock().unwrap().commands.insert(
            marker,
            ModelCommand {
                call_id: uuid::Uuid::new_v4().simple().to_string(),
                command,
            },
        );
        assert!(previous.is_none(), "fixture prompt reused");
    }

    pub fn hold(&self, marker: String) -> Arc<TurnHold> {
        let hold = Arc::new(TurnHold::default());
        let previous = self
            .commands
            .lock()
            .unwrap()
            .hold
            .replace((marker, hold.clone()));
        assert!(previous.is_none(), "fixture already has a held turn");
        hold
    }

    pub fn has_read(&self, body: &str) -> bool {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .any(|prompt| prompt.contains(body))
    }

    pub(crate) async fn next(
        &self,
        user_text: &[&str],
        tool_results: &[&str],
    ) -> Option<(String, ModelCommand)> {
        {
            let mut seen = self.seen.lock().unwrap();
            for &text in user_text {
                if !seen.contains(text) {
                    seen.insert(text.to_owned());
                }
            }
        }
        self.input_changed.notify_one();
        let (hold, command) = {
            let mut state = self.commands.lock().unwrap();
            let hold = if state.hold.as_ref().is_some_and(|(marker, _)| {
                user_text
                    .last()
                    .is_some_and(|text| text.contains(marker.as_str()))
            }) {
                state.hold.take().map(|(_, hold)| hold)
            } else {
                None
            };
            // A response may be discarded before its tool runs. Keep its call ID
            // until the provider returns a result for that exact call.
            state
                .commands
                .retain(|_, command| !tool_results.contains(&command.call_id.as_str()));
            let command = state
                .commands
                .iter()
                .find(|(marker, _)| user_text.iter().any(|text| text.contains(marker.as_str())))
                .map(|(marker, command)| (marker.clone(), command.clone()));
            (hold, command)
        };
        if let Some(hold) = hold {
            hold.entered.notify_one();
            hold.release.notified().await;
        }
        command
    }
}

pub struct LocalModel {
    pub state: Arc<ModelState>,
    pub address: SocketAddr,
    server: JoinHandle<io::Result<()>>,
}

impl LocalModel {
    pub async fn start(router: impl FnOnce(Arc<ModelState>) -> axum::Router) -> io::Result<Self> {
        let state = Arc::new(ModelState::default());
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let router = router(state.clone());
        let server = tokio::spawn(async move { axum::serve(listener, router).await });
        Ok(Self {
            state,
            address,
            server,
        })
    }
}

impl Drop for LocalModel {
    fn drop(&mut self) {
        self.server.abort();
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ConversationInput {
    pub conversation: PathBuf,
    pub turn: Option<String>,
    pub text: String,
}

pub(crate) fn rollout_files(directory: &Path) -> io::Result<Vec<PathBuf>> {
    if !directory.exists() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            files.extend(rollout_files(&path)?);
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
            files.push(path);
        }
    }
    Ok(files)
}

pub(crate) fn completed_lines(
    contents: &str,
) -> impl Iterator<Item = io::Result<serde_json::Value>> + '_ {
    contents
        .split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .map(|line| serde_json::from_str(line).map_err(io::Error::other))
}

pub fn sandbox(
    directory: &Path,
    disposable: &Path,
    model: SocketAddr,
    server: SocketAddr,
    runtime: Option<&Path>,
) -> io::Result<PathBuf> {
    if !cfg!(target_os = "macos") || !Path::new("/usr/bin/sandbox-exec").is_file() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "real agents need the macOS sandbox",
        ));
    }
    let real_home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("the account home is unknown"))?
        .canonicalize()?;
    let disposable = disposable.canonicalize()?;
    if disposable.starts_with(&real_home) {
        return Err(io::Error::other(
            "place the disposable agent files outside the account home",
        ));
    }
    let path = directory.join("agent.sb");
    let real_home = serde_json::json!(real_home);
    let disposable = serde_json::json!(disposable);
    let runtime_read = if let Some(runtime) = runtime {
        let executable = runtime.canonicalize()?;
        if let Some(bundle) = executable
            .ancestors()
            .find(|path| path.extension().is_some_and(|extension| extension == "app"))
        {
            format!("(allow file-read* (subpath {}))", serde_json::json!(bundle))
        } else {
            format!(
                "(allow file-read* (literal {}))",
                serde_json::json!(executable)
            )
        }
    } else {
        String::new()
    };
    fs::write(
        &path,
        format!(
            r#"(version 1)
(allow default)
(deny network*)
(allow network* (local unix-socket))
(allow network-outbound (remote ip "localhost:{}"))
(allow network-outbound (remote ip "localhost:{}"))
(deny file-read* (subpath {real_home}))
{runtime_read}
(deny file-write*)
(allow file-write* (subpath {disposable}) (literal "/dev/null") (literal "/dev/tty") (literal "/dev/ptmx") (regex #"^/dev/ttys[0-9]+$"))
(deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.securityd.xpc") (global-name "com.apple.SecurityServer"))
"#,
            model.port(),
            server.port()
        ),
    )?;
    Ok(path)
}

pub struct HostConversation {
    pub command: tokio::process::Command,
    pub profile: PathBuf,
    pub inputs: fn(&Path) -> io::Result<Vec<ConversationInput>>,
    pub model: LocalModel,
    pub control: Control,
    pub finish_turn: conversation::TurnFinished,
    pub input_timeout: std::time::Duration,
    pub ready: &'static [&'static str],
}
