use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

/// BEP 29 - Micro Transport Protocol (uTP)
/// uTP is a reliable transport protocol built on UDP, with LEDBAT congestion control.
/// This module provides a unified `TransportStream` that can wrap either a standard
/// TCP stream or a uTP stream, allowing the `peer::run_peer` loop to use either
/// transparently.

pub enum TransportStream {
    Tcp(TcpStream),
    // Utp(UtpSocket), // Placeholder for full uTP implementation
}

impl TransportStream {
    pub fn from_tcp(stream: TcpStream) -> Self {
        TransportStream::Tcp(stream)
    }

    pub fn peer_addr(&self) -> std::io::Result<SocketAddr> {
        match self {
            TransportStream::Tcp(stream) => stream.peer_addr(),
        }
    }
}

impl AsyncRead for TransportStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            TransportStream::Tcp(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for TransportStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            TransportStream::Tcp(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            TransportStream::Tcp(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            TransportStream::Tcp(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}
