//! Local sockets for tests on Windows, where Tokio has no listener for them.

use std::{io::ErrorKind, path::Path, time::Duration};

use socket2::{Domain, SockAddr, Socket, Type};
use tokio::{net::TcpStream, time::sleep};

pub(crate) fn listen(path: &Path) -> Socket {
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    socket.bind(&SockAddr::unix(path).unwrap()).unwrap();
    socket.listen(1).unwrap();
    socket.set_nonblocking(true).unwrap();
    socket
}

/// Wait for a connection without a blocking call, which would outlive a failed test.
pub(crate) async fn accept(listener: &Socket) -> TcpStream {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match listener.accept() {
                Ok((peer, _)) => {
                    peer.set_nonblocking(true).unwrap();
                    return TcpStream::from_std(peer.into()).unwrap();
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    sleep(Duration::from_millis(5)).await;
                }
                Err(error) => panic!("accept: {error}"),
            }
        }
    })
    .await
    .expect("no connection arrived")
}
