//! Пересылка байтов между клиентом и прокси.

use super::upstream::Stream;
use std::future::Future;
use std::io::Result;
use std::pin::Pin;
use std::sync::atomic::{AtomicU8, Ordering};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;

/// Буфер пересылки. Открытых, но молчащих туннелей у программ десятки, поэтому начинается с малого
/// и растёт, только пока данные идут сплошным потоком.
const SMALL: usize = 4 * 1024;
const LARGE: usize = 64 * 1024;

/// Размер буфера для следующего чтения: заполнился целиком — больше, пришла мелочь — снова малый.
fn next_size(size: usize, got: usize) -> usize {
    if got == size {
        (size * 4).min(LARGE)
    } else if got <= SMALL {
        SMALL
    } else {
        size
    }
}

/// Чем закончился обмен.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum End {
    /// Закрыл клиент, или соединение остановили мы.
    Quiet,
    /// Прокси закрыл свою сторону первым.
    ByProxy,
    /// Соединение с прокси оборвалось.
    Broken,
}

/// Гоняет байты в обе стороны, пока обе не закончатся, одна не оборвётся или не наступит `stop`. Возвращает, сколько
/// отдал клиент и сколько получил: считается и то, что прошло до обрыва.
/// `heard` зовётся, когда что-то пришло от прокси, `moved` — после каждой переданной порции: отдано и получено.
pub(super) async fn copy_both(client: &mut TcpStream, up: Box<dyn Stream>, stop: impl Future<Output = ()>, heard: impl Fn(), moved: impl Fn(u64, u64)) -> (u64, u64, End) {
    let (mut from_client, mut to_client) = client.split();
    let (mut from_up, mut to_up) = tokio::io::split(up);
    let (mut sent, mut received) = (0, 0);
    let mut broken = false;
    // кто закончил первым: 1 — клиент, 2 — прокси
    let first = AtomicU8::new(0);
    let ended = |side: u8| {
        let _ = first.compare_exchange(0, side, Ordering::Relaxed, Ordering::Relaxed);
    };
    let both = async {
        let out = |n: u64| {
            sent += n;
            moved(n, 0);
        };
        let back = |n: u64| {
            received += n;
            moved(0, n);
        };
        let up_side = async { copy(&mut from_client, &mut to_up, || {}, out).await.map(|()| ended(1)).map_err(|failed| failed == Failed::Write) };
        let down_side = async { copy(&mut from_up, &mut to_client, &heard, back).await.map(|()| ended(2)).map_err(|failed| failed == Failed::Read) };
        if let Err(by_proxy) = tokio::try_join!(up_side, down_side) {
            broken = by_proxy;
        }
    };
    tokio::select! {
        _ = both => {}
        _ = stop => {}
    }
    let end = match (broken, first.into_inner()) {
        (true, _) => End::Broken,
        (false, 2) => End::ByProxy,
        _ => End::Quiet,
    };
    (sent, received, end)
}

#[derive(PartialEq)]
enum Failed {
    Read,
    Write,
}

/// Одна сторона. Конец входа передаётся дальше, а вторая сторона продолжает работать.
async fn copy(from: &mut (impl AsyncRead + Unpin), to: &mut (impl AsyncWrite + Unpin), got_some: impl Fn(), mut sent_on: impl FnMut(u64)) -> std::result::Result<(), Failed> {
    let mut buf = vec![0; SMALL];
    loop {
        let got = from.read(&mut buf).await.map_err(|_| Failed::Read)?;
        if got == 0 {
            return to.shutdown().await.map_err(|_| Failed::Write);
        }
        got_some();
        to.write_all(&buf[..got]).await.map_err(|_| Failed::Write)?;
        // у TLS запись без flush может остаться в буфере
        to.flush().await.map_err(|_| Failed::Write)?;
        sent_on(got as u64);
        let size = next_size(buf.len(), got);
        if size != buf.len() {
            buf = vec![0; size];
        }
    }
}

/// Поток, у которого часть входных байтов уже прочитана: сначала отдаются они.
struct Prefixed {
    early: Vec<u8>,
    given: usize,
    io: Box<dyn Stream>,
}

/// Возвращает в поток то, что было прочитано лишним. Без лишнего поток остаётся как есть.
pub(super) fn with_prefix(io: Box<dyn Stream>, early: Vec<u8>) -> Box<dyn Stream> {
    if early.is_empty() {
        io
    } else {
        Box::new(Prefixed { early, given: 0, io })
    }
}

impl AsyncRead for Prefixed {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<Result<()>> {
        let this = &mut *self;
        let left = &this.early[this.given..];
        if left.is_empty() {
            return Pin::new(&mut this.io).poll_read(cx, buf);
        }
        let n = left.len().min(buf.remaining());
        buf.put_slice(&left[..n]);
        this.given += n;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Prefixed {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn prefix_is_read_first_in_any_portions_and_writes_pass_through() {
        let (near, mut far) = tokio::io::duplex(64);
        let mut s = with_prefix(Box::new(near), b"abcde".to_vec());
        far.write_all(b"fg").await.unwrap();
        let mut two = [0u8; 2];
        for want in [b"ab", b"cd"] {
            s.read_exact(&mut two).await.unwrap();
            assert_eq!(&two, want);
        }
        s.read_exact(&mut two).await.unwrap();
        assert_eq!(&two, b"ef");
        s.write_all(b"out").await.unwrap();
        let mut got = [0u8; 3];
        far.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"out");
    }

    #[test]
    fn buffer_grows_under_a_steady_stream_and_shrinks_after_it() {
        let mut size = SMALL;
        for want in [16 * 1024, LARGE, LARGE] {
            size = next_size(size, size);
            assert_eq!(size, want);
        }
        assert_eq!(next_size(LARGE, LARGE / 2), LARGE);
        assert_eq!(next_size(LARGE, 200), SMALL);
        assert_eq!(next_size(SMALL, 200), SMALL);
    }

    #[tokio::test]
    async fn half_closed_tunnel_keeps_sending_the_answer() {
        let ln = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client = TcpStream::connect(ln.local_addr().unwrap()).await.unwrap();
        let (mut side, _) = ln.accept().await.unwrap();
        let (near, mut site) = tokio::io::duplex(1024);
        let relay = tokio::spawn(async move { copy_both(&mut side, Box::new(near), std::future::pending(), || {}, |_, _| {}).await });
        client.write_all(b"question").await.unwrap();
        client.shutdown().await.unwrap();
        let mut question = Vec::new();
        site.read_to_end(&mut question).await.unwrap();
        assert_eq!(question, b"question");
        let answer: Vec<u8> = (0..300_000).map(|i| (i % 251) as u8).collect();
        let sent = answer.clone();
        let writer = tokio::spawn(async move {
            site.write_all(&sent).await.unwrap();
        });
        let mut got = Vec::new();
        client.read_to_end(&mut got).await.unwrap();
        writer.await.unwrap();
        assert!(got == answer);
        assert_eq!(relay.await.unwrap(), (8, 300_000, End::Quiet));
    }
}
