use std::{
    future::Future,
    io::{self, Write as _},
    os::unix::net::UnixStream as StdUnixStream,
    path::Path,
};

use azami_plugin::ContinuityLost;
use rustix::{
    io::Errno,
    net::{AddressFamily, SocketAddrUnix, SocketType, connect},
};
use tokio::{io::AsyncWriteExt as _, net::UnixStream, time::Instant};

#[derive(Debug)]
pub(crate) enum FirstRequestError {
    Encode,
    Connect(io::Error),
    DeadlineBeforeWrite,
    Write,
}

impl From<FirstRequestError> for ContinuityLost {
    fn from(error: FirstRequestError) -> Self {
        match error {
            FirstRequestError::Encode => Self::Gap,
            _ => Self::Disconnected,
        }
    }
}

// Do not block the runtime if Herdr's listen queue is full. A caller that
// only checks endpoint presence can drop the stream without sending an RPC.
pub(crate) fn connect_socket(path: &Path) -> rustix::io::Result<(StdUnixStream, bool)> {
    let address = SocketAddrUnix::new(path)?;
    #[cfg(target_os = "linux")]
    let stream = rustix::net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        rustix::net::SocketFlags::CLOEXEC | rustix::net::SocketFlags::NONBLOCK,
        None,
    )?;
    #[cfg(not(target_os = "linux"))]
    let stream = {
        use rustix::io::{FdFlags, fcntl_setfd, ioctl_fionbio};

        let stream = rustix::net::socket(AddressFamily::UNIX, SocketType::STREAM, None)?;
        fcntl_setfd(&stream, FdFlags::CLOEXEC)?;
        ioctl_fionbio(&stream, true)?;
        stream
    };
    #[cfg(target_vendor = "apple")]
    rustix::net::sockopt::set_socket_nosigpipe(&stream, true)?;
    let connected = match connect(&stream, &address) {
        Ok(()) => true,
        Err(Errno::INPROGRESS) => false,
        Err(error) => return Err(error),
    };
    Ok((stream.into(), connected))
}

pub(crate) async fn connect_and_write(
    path: &Path,
    bytes: &[u8],
    deadline: Option<Instant>,
) -> Result<UnixStream, FirstRequestError> {
    use FirstRequestError::{Connect, DeadlineBeforeWrite, Write};

    let (mut socket, connected) = connect_socket(path).map_err(|error| Connect(error.into()))?;
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        return Err(DeadlineBeforeWrite);
    }
    // Herdr can sleep for a poll interval if it accepts before any bytes
    // arrive. Write on the connected socket before registering with Tokio.
    let written = if connected {
        match socket.write(bytes) {
            Ok(written) => written,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                0
            }
            Err(_) => return Err(Write),
        }
    } else {
        0
    };
    let mut socket = UnixStream::from_std(socket)
        .map_err(|error| if written == 0 { Connect(error) } else { Write })?;
    if !connected {
        within(deadline, socket.writable())
            .await
            .map_err(|_| DeadlineBeforeWrite)?
            .map_err(Connect)?;
        if let Some(error) = socket.take_error().map_err(Connect)? {
            return Err(Connect(error));
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(DeadlineBeforeWrite);
        }
    }
    if written < bytes.len() {
        within(deadline, socket.write_all(&bytes[written..]))
            .await
            .map_err(|_| Write)?
            .map_err(|_| Write)?;
    }
    Ok(socket)
}

async fn within<T>(
    deadline: Option<Instant>,
    step: impl Future<Output = T>,
) -> Result<T, tokio::time::error::Elapsed> {
    match deadline {
        Some(deadline) => tokio::time::timeout_at(deadline, step).await,
        None => Ok(step.await),
    }
}

#[cfg(test)]
mod tests {
    use std::{future::poll_fn, pin::pin, task::Poll, time::Duration};

    use tokio::{io::AsyncReadExt as _, net::UnixListener, time::timeout};

    use super::*;

    #[tokio::test]
    async fn connected_socket_writes_a_small_request_without_yielding() {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let endpoint = root.path().join("herdr.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        let request = b"request\n";
        let mut sending = pin!(connect_and_write(&endpoint, request, None));
        let first_poll = poll_fn(|cx| Poll::Ready(sending.as_mut().poll(cx))).await;
        let Poll::Ready(Ok(_)) = first_poll else {
            panic!("a small request on a connected socket should be written on the first poll");
        };
        timeout(Duration::from_secs(2), async {
            let (mut peer, _) = listener.accept().await.unwrap();
            let mut bytes = [0; 8];
            peer.read_exact(&mut bytes).await.unwrap();
            assert_eq!(&bytes, request);
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn partial_first_write_sends_only_the_rest_to_the_same_peer() {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let endpoint = root.path().join("herdr.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        let request: Vec<u8> = (0_u8..=250).cycle().take(1024 * 1024).collect();
        let mut sending = pin!(connect_and_write(&endpoint, &request, None));
        let first_poll = poll_fn(|cx| Poll::Ready(sending.as_mut().poll(cx))).await;
        assert!(first_poll.is_pending());

        let receive = async {
            let (mut peer, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            peer.read_to_end(&mut bytes).await.unwrap();
            bytes
        };
        let (_, received) = timeout(Duration::from_secs(2), async {
            tokio::join!(async { drop(sending.await.unwrap()) }, receive)
        })
        .await
        .unwrap();
        assert_eq!(received, request);
    }
}
