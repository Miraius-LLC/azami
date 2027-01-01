//! Local pipes and process jobs shared by native Windows launches.

use std::{io, path::Path, time::Duration};

use azami_plugin::windows_process::{LocalPipe, connect_peer, current_logon, local_pipe};
use interprocess::os::windows::{
    named_pipe::{PipeListenerOptions, pipe_mode::Bytes, tokio::PipeListener},
    security_descriptor::SecurityDescriptor,
};
#[cfg(test)]
use process_wrap::tokio::CreationFlags;
use process_wrap::tokio::{ChildWrapper, CommandWrap, JobObject, KillOnDrop};
use tokio::{process::Command, time::timeout};
use widestring::U16CString;

pub(crate) type Listener = PipeListener<Bytes, Bytes>;

const SHUTDOWN: Duration = Duration::from_secs(2);

/// Select the local rendezvous for this Windows logon.
pub(crate) fn rendezvous() -> io::Result<std::path::PathBuf> {
    let local = current_logon()?;
    let id = local.authentication;
    Ok(format!(
        r"\\.\pipe\azami-owned-{:08x}-{:08x}",
        id.high_part(),
        id.low_part()
    )
    .into())
}

/// Listen locally with a DACL scoped to this Windows logon.
pub(crate) fn listen(path: &Path) -> io::Result<Listener> {
    let local = current_logon()?;
    let dacl =
        U16CString::from_str(format!("D:P(A;;GA;;;{})", local.sid)).map_err(io::Error::other)?;
    PipeListenerOptions::new()
        .path(local_pipe(path)?)
        .security_descriptor(Some(SecurityDescriptor::deserialize(&dacl)?))
        .create_tokio_duplex::<Bytes>()
}

/// Connect to Azami's local rendezvous and verify its server image.
pub(crate) fn connect(path: &Path, expected_image: (u64, u64)) -> io::Result<LocalPipe> {
    connect_peer(path, expected_image).map(|(pipe, _)| pipe)
}

/// Connect to an agent's local socket without a readiness driver for that socket type.
///
/// Tokio has no Windows type for local sockets. Its TCP stream carries the same
/// readiness and bytes. Do not use its TCP addresses or options.
#[cfg(test)]
pub(crate) fn connect_socket(path: &Path) -> io::Result<tokio::net::TcpStream> {
    use socket2::{Domain, SockAddr, Socket, Type};

    let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    socket.connect(&SockAddr::unix(path)?)?;
    socket.set_nonblocking(true)?;
    tokio::net::TcpStream::from_std(socket.into())
}

/// Keep the launcher's Azami and terminal identity out of the agent it starts.
///
/// Call this before setting variables for the new launch. The caller also removes
/// variables that only its agent defines.
pub(crate) fn remove_inherited_identity(command: &mut Command) {
    for (key, _) in std::env::vars_os() {
        let uppercase = key.to_string_lossy().to_ascii_uppercase();
        if uppercase.starts_with("AZAMI_")
            || crate::composition::is_host_environment_variable(&uppercase)
        {
            command.env_remove(key);
        }
    }
}

/// Start the command in a job that ends its descendants with the returned child.
pub(crate) fn spawn_in_job(command: Command) -> io::Result<Box<dyn ChildWrapper>> {
    CommandWrap::from(command)
        .wrap(KillOnDrop)
        .wrap(JobObject)
        .spawn()
}

/// Start a background command in its own job, apart from the launcher's console.
#[cfg(test)]
pub(crate) fn spawn_in_job_without_window(command: Command) -> io::Result<Box<dyn ChildWrapper>> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    CommandWrap::from(command)
        .wrap(CreationFlags(CREATE_NO_WINDOW))
        .wrap(KillOnDrop)
        .wrap(JobObject)
        .spawn()
}

/// Give the job a moment to exit by itself, then stop what remains.
pub(crate) async fn finish_job(mut child: Box<dyn ChildWrapper>) -> io::Result<()> {
    match timeout(SHUTDOWN, child.wait()).await {
        Ok(status) => status.map(drop),
        Err(_) => Box::into_pin(child.kill()).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_plugin::windows_process::{Process, image};
    use std::path::PathBuf;

    #[tokio::test]
    async fn matching_pipe_endpoints_pin_the_same_process_and_image() {
        let mut path = rendezvous().unwrap().into_os_string();
        path.push(format!("-fixture-{}", std::process::id()));
        let path = PathBuf::from(path);
        let listener = listen(&path).unwrap();
        let executable = std::env::current_exe().unwrap();
        let expected = image(&executable).unwrap();
        timeout(Duration::from_secs(5), async {
            let reject = async {
                assert_eq!(
                    connect(&path, (0, 0)).unwrap_err().kind(),
                    io::ErrorKind::PermissionDenied
                );
            };
            let (_, server) = tokio::join!(reject, listener.accept());
            drop(server.unwrap());
        })
        .await
        .unwrap();
        let (client, server) = timeout(Duration::from_secs(5), async {
            tokio::join!(
                async { connect(&path, expected).unwrap() },
                listener.accept()
            )
        })
        .await
        .unwrap();
        let server = server.unwrap();
        let server = Process::peer(&server).unwrap();
        let client = Process::peer(&client).unwrap();
        assert_eq!(server.pid, std::process::id());
        assert_eq!(client.pid, server.pid);
        assert_eq!(client.birth, server.birth);
        assert_eq!(client.image().unwrap(), expected);
    }

    #[test]
    fn remote_pipe_paths_are_rejected_before_connection() {
        assert!(local_pipe(Path::new(r"\\remote\pipe\azami")).is_err());
        assert!(local_pipe(Path::new(r"\\.\pipe\azami")).is_ok());
    }

    #[tokio::test]
    async fn local_sockets_carry_both_directions_and_end_of_file() {
        use socket2::{Domain, SockAddr, Socket, Type};
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("app.sock");
        let listener = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        listener.bind(&SockAddr::unix(&path).unwrap()).unwrap();
        listener.listen(1).unwrap();
        let mut client = connect_socket(&path).unwrap();
        let (server, _) = listener.accept().unwrap();
        server.set_nonblocking(true).unwrap();
        let mut server = tokio::net::TcpStream::from_std(server.into()).unwrap();

        // Exceed the socket buffers so both sides must wait for readiness.
        let body = vec![7; 1 << 20];
        let (reply, received) = timeout(Duration::from_secs(5), async {
            tokio::join!(
                async {
                    client.write_all(&body).await.unwrap();
                    client.shutdown().await.unwrap();
                    let mut reply = Vec::new();
                    client.read_to_end(&mut reply).await.unwrap();
                    reply
                },
                async {
                    let mut received = Vec::new();
                    server.read_to_end(&mut received).await.unwrap();
                    server.write_all(b"accepted").await.unwrap();
                    server.shutdown().await.unwrap();
                    received
                }
            )
        })
        .await
        .unwrap();
        assert_eq!(reply, b"accepted");
        assert_eq!(received, body);
    }
}
