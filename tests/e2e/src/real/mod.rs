//! Local models and launch isolation for real provider adapters.

pub(crate) mod claude;
pub(crate) mod codex;

use std::{
    collections::BTreeMap,
    fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::UnixListener,
    time::{Instant, timeout_at},
};
use tokio::{net::TcpListener, sync::Notify, task::JoinHandle};

pub(crate) struct Control {
    socket: UnixListener,
    tool: String,
}

impl Control {
    pub(crate) fn new(path: &Path, peer: &Path, binary: &Path) -> io::Result<Self> {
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

    pub(crate) fn tool(&self) -> &str {
        &self.tool
    }

    pub(crate) async fn invoke(
        &self,
        args: &[&str],
        stdin: Option<&str>,
        deadline: Instant,
    ) -> io::Result<serde_json::Value> {
        timeout_at(deadline, async {
            let (stream, _) = self.socket.accept().await?;
            let mut stream = BufReader::new(stream);
            let request = serde_json::json!({"args": args, "stdin": stdin});
            stream
                .get_mut()
                .write_all(format!("{request}\n").as_bytes())
                .await?;
            let mut reply = String::new();
            if stream.read_line(&mut reply).await? == 0 {
                return Err(io::Error::other("the provider tool closed before replying"));
            }
            // The tool exits when its only request stream closes, so the
            // provider is free to return to an idle turn after every CLI call.
            stream.get_mut().shutdown().await?;
            serde_json::from_str(&reply).map_err(io::Error::other)
        })
        .await
        .map_err(|_| io::Error::other(format!("provider tool did not finish CLI {args:?}")))?
    }
}

#[derive(Default)]
struct Commands {
    commands: BTreeMap<String, String>,
    hold: Option<(String, Arc<TurnHold>)>,
}

#[derive(Default)]
pub(crate) struct TurnHold {
    pub(crate) entered: Notify,
    pub(crate) release: Notify,
}

#[derive(Default)]
pub(crate) struct ModelState {
    commands: Mutex<Commands>,
    seen: Mutex<Vec<String>>,
    pub(crate) input_changed: Notify,
}

impl ModelState {
    pub(crate) fn command(&self, marker: String, command: String) {
        let previous = self
            .commands
            .lock()
            .unwrap()
            .commands
            .insert(marker, command);
        assert!(previous.is_none(), "fixture prompt reused");
    }

    pub(crate) fn hold(&self, marker: String) -> Arc<TurnHold> {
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

    pub(crate) fn has_read(&self, body: &str) -> bool {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .any(|prompt| prompt.contains(body))
    }

    async fn next(&self, user_text: &[&str]) -> Option<(String, String)> {
        self.seen
            .lock()
            .unwrap()
            .extend(user_text.iter().map(|text| (*text).to_owned()));
        self.input_changed.notify_one();
        let (hold, command) = {
            let mut state = self.commands.lock().unwrap();
            let hold = if state
                .hold
                .as_ref()
                .is_some_and(|(marker, _)| user_text.contains(&marker.as_str()))
            {
                state.hold.take().map(|(_, hold)| hold)
            } else {
                None
            };
            let command = user_text.iter().find_map(|marker| {
                state
                    .commands
                    .remove(*marker)
                    .map(|command| ((*marker).to_owned(), command))
            });
            (hold, command)
        };
        if let Some(hold) = hold {
            hold.entered.notify_one();
            hold.release.notified().await;
        }
        command
    }
}

pub(crate) struct LocalModel {
    pub(crate) state: Arc<ModelState>,
    pub(crate) address: SocketAddr,
    server: JoinHandle<io::Result<()>>,
}

impl LocalModel {
    pub(crate) async fn start(
        router: impl FnOnce(Arc<ModelState>) -> axum::Router,
    ) -> io::Result<Self> {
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
pub(crate) struct ConversationInput {
    pub(crate) conversation: PathBuf,
    pub(crate) turn: Option<String>,
    pub(crate) text: String,
}

fn rollout_files(directory: &Path) -> io::Result<Vec<PathBuf>> {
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

fn completed_lines(contents: &str) -> impl Iterator<Item = io::Result<serde_json::Value>> + '_ {
    contents
        .split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .map(|line| serde_json::from_str(line).map_err(io::Error::other))
}

pub(crate) fn sandbox(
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
(allow file-write* (subpath {disposable}) (literal "/dev/null") (regex #"^/dev/ttys[0-9]+$"))
(deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.securityd.xpc") (global-name "com.apple.SecurityServer"))
"#,
            model.port(),
            server.port()
        ),
    )?;
    Ok(path)
}
