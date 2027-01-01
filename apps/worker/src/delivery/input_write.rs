use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
    time::{Duration, Instant},
};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

#[derive(Clone, Copy)]
pub(super) struct InputDeadline {
    pub(super) io: Instant,
    pub(super) suspend: Duration,
}

impl InputDeadline {
    pub(super) fn expired(self) -> bool {
        tokio::time::Instant::now() >= self.io.into()
            || azami_client::suspend_aware_now().is_none_or(|now| now >= self.suspend)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum InputWriteOutcome {
    Sent,
    ExpiredBeforeInput,
    Uncertain,
}

/// Gate the underlying transport, including writes buffered by a WebSocket sink.
pub(super) struct InputWriter<W> {
    inner: W,
    deadline: Option<InputDeadline>,
    wrote_bytes: bool,
    expired: bool,
}

impl<W> InputWriter<W> {
    pub(super) fn new(inner: W) -> Self {
        Self {
            inner,
            deadline: None,
            wrote_bytes: false,
            expired: false,
        }
    }

    pub(super) fn begin(&mut self, deadline: InputDeadline, wrote_bytes: bool) {
        self.deadline = Some(deadline);
        self.wrote_bytes = wrote_bytes;
        self.expired = false;
    }

    pub(super) fn finish(&mut self, sent: bool) -> InputWriteOutcome {
        let expired = self.deadline.take().is_some_and(InputDeadline::expired) || self.expired;
        self.expired = false;
        if sent {
            InputWriteOutcome::Sent
        } else if expired && !self.wrote_bytes {
            InputWriteOutcome::ExpiredBeforeInput
        } else {
            InputWriteOutcome::Uncertain
        }
    }

    fn check_deadline(&mut self) -> io::Result<()> {
        self.expired |= self.deadline.is_some_and(InputDeadline::expired);
        if self.expired {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        Ok(())
    }
}

impl<W: AsyncRead + Unpin> AsyncRead for InputWriter<W> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for InputWriter<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.check_deadline()?;
        let outcome = Pin::new(&mut self.inner).poll_write(cx, bytes);
        if let Poll::Ready(Ok(count)) = outcome {
            self.wrote_bytes |= count > 0;
        }
        outcome
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.check_deadline()?;
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.check_deadline()?;
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{future::Future, task::Waker};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    fn deadline() -> InputDeadline {
        InputDeadline {
            io: (tokio::time::Instant::now() + Duration::from_secs(5)).into_std(),
            suspend: Duration::MAX,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_expired_input_does_not_write_or_flush() {
        let (local, mut peer) = tokio::io::duplex(1);
        let mut writer = InputWriter::new(local);
        writer.begin(
            InputDeadline {
                suspend: Duration::ZERO,
                ..deadline()
            },
            false,
        );
        assert_eq!(
            writer.write_all(b"x").await.unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(
            writer.flush().await.unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(writer.finish(false), InputWriteOutcome::ExpiredBeforeInput);
        drop(writer);
        assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_partial_native_input_cannot_resume_after_expiry() {
        let (local, mut peer) = tokio::io::duplex(1);
        let mut writer = InputWriter::new(local);
        writer.begin(deadline(), false);
        let mut cx = Context::from_waker(Waker::noop());
        {
            let mut send = std::pin::pin!(writer.write_all(b"AB"));
            assert!(send.as_mut().poll(&mut cx).is_pending());
            tokio::time::advance(Duration::from_secs(7)).await;
            let mut first = [0];
            peer.read_exact(&mut first).await.unwrap();
            assert_eq!(first, *b"A");
            assert!(
                matches!(send.as_mut().poll(&mut cx), Poll::Ready(Err(error))
                if error.kind() == io::ErrorKind::TimedOut)
            );
        }
        assert_eq!(writer.finish(false), InputWriteOutcome::Uncertain);
        drop(writer);
        assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn a_native_socket_drops_the_tail_of_an_expired_frame() {
        let (local, mut peer) = tokio::net::UnixStream::pair().unwrap();
        local.writable().await.unwrap();
        let prefix = [b'A'; 65_536];
        let mut queued = 0;
        loop {
            match local.try_write(&prefix) {
                Ok(count) if count > 0 => queued += count,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                result => panic!("fixture could not fill the socket: {result:?}"),
            }
        }
        assert!(queued > 0);

        let mut writer = InputWriter::new(local);
        writer.begin(deadline(), true);
        let mut cx = Context::from_waker(Waker::noop());
        {
            let mut tail = std::pin::pin!(writer.write_all(b"B"));
            assert!(tail.as_mut().poll(&mut cx).is_pending());
            tokio::time::advance(Duration::from_secs(7)).await;
            let mut initial = vec![0; queued];
            peer.read_exact(&mut initial).await.unwrap();
            assert!(initial.iter().all(|byte| *byte == b'A'));
            tokio::task::yield_now().await;
            assert!(
                matches!(tail.as_mut().poll(&mut cx), Poll::Ready(Err(error))
                if error.kind() == io::ErrorKind::TimedOut)
            );
        }
        assert_eq!(writer.finish(false), InputWriteOutcome::Uncertain);
        drop(writer);
        assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_websocket_flush_cannot_finish_an_expired_input_frame() {
        use futures_util::SinkExt as _;
        use tokio_tungstenite::{
            WebSocketStream,
            tungstenite::{Message, protocol::Role},
        };

        let (local, mut peer) = tokio::io::duplex(1);
        let mut socket =
            WebSocketStream::from_raw_socket(InputWriter::new(local), Role::Client, None).await;
        socket.get_mut().begin(deadline(), false);
        // feed puts the frame in the sink without waiting for flush.
        socket
            .feed(Message::Text("fixture input".into()))
            .await
            .unwrap();
        let mut cx = Context::from_waker(Waker::noop());
        {
            let mut flush = std::pin::pin!(socket.flush());
            assert!(flush.as_mut().poll(&mut cx).is_pending());
            tokio::time::advance(Duration::from_secs(7)).await;
            let mut first = [0];
            peer.read_exact(&mut first).await.unwrap();
            assert_eq!(first, [0x81]);
            assert!(matches!(flush.as_mut().poll(&mut cx), Poll::Ready(Err(_))));
        }
        assert_eq!(socket.get_mut().finish(false), InputWriteOutcome::Uncertain);
        drop(socket);
        assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
    }
}
