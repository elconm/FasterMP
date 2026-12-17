use std::io::{self, IoSliceMut, Write};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};

use quinn::udp::{RecvMeta, Transmit, UdpSocketState};
use quinn::{AsyncUdpSocket, UdpPoller};
use tokio::io::{Interest, ReadBuf};
use tokio::net::UdpSocket;

pub(crate) fn refused(e: io::Error) -> crate::Error {
    // The mod treats "refused" as terminal, unlike loss of a connection.
    crate::Error::SocketSetup(e)
}

#[derive(Debug)]
pub(super) struct Transport {
    io: UdpSocket,
    tuned: Option<UdpSocketState>,
    plain: AtomicBool,
    last_error: std::sync::Mutex<Option<Instant>>,
}

impl Transport {
    pub(super) fn open(
        socket: std::net::UdpSocket,
        force: bool,
        tune: impl FnOnce(&std::net::UdpSocket) -> io::Result<UdpSocketState>,
    ) -> io::Result<(Self, std::net::UdpSocket)> {
        let (socket, tuned) = if force {
            let _ = writeln!(io::stderr(), "FasterMP: plain UDP (SIXM_PLAIN_UDP=1)");
            (socket, None)
        } else {
            match tune(&socket) {
                Ok(state) => {
                    let _ = writeln!(io::stderr(), "FasterMP: tuned UDP");
                    (socket, Some(state))
                }
                Err(e) => {
                    let _ = writeln!(io::stderr(), "FasterMP: plain UDP (tuning failed: {e})");
                    // A failed setup may already have enabled UDP_GRO. A clone
                    // shares that option and recv_from would lose boundaries.
                    #[cfg(any(target_os = "linux", target_os = "android"))]
                    let socket = {
                        let addr = socket.local_addr()?;
                        drop(socket);
                        std::net::UdpSocket::bind(addr)?
                    };
                    (socket, None)
                }
            }
        };
        socket.set_nonblocking(true)?;
        let raw = socket.try_clone()?;
        // Do not let a restarted server inherit the old port.
        #[cfg(windows)]
        socket2::SockRef::from(&raw).set_no_inherit(true)?;
        let io = UdpSocket::from_std(socket)?;
        let plain = AtomicBool::new(tuned.is_none());
        Ok((
            Self {
                io,
                tuned,
                plain,
                last_error: Default::default(),
            },
            raw,
        ))
    }

    fn send(
        &self,
        tx: &Transmit<'_>,
        tuned_send: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if !self.plain.load(Ordering::Relaxed) {
            match tuned_send() {
                Err(e) if matches!(e.raw_os_error(), Some(10022 | 22)) => {
                    if !self.plain.swap(true, Ordering::Relaxed) {
                        let _ = writeln!(
                            io::stderr(),
                            "FasterMP: plain UDP send (tuned send failed: {e})"
                        );
                    }
                }
                result => return self.drop_send_error(result),
            }
        }
        // Quinn might still have a GSO transmit buffered from before the
        // switch. Keep packet boundaries. Once a prefix went out, drop the
        // unsent suffix on backpressure like normal UDP loss; asking Quinn to
        // retry the batch would duplicate the prefix.
        let size = tx.segment_size.unwrap_or(tx.contents.len()).max(1);
        for (i, bytes) in tx.contents.chunks(size).enumerate() {
            let result = self.io.try_send_to(bytes, tx.destination).map(|_| ());
            if let Err(e) = result {
                if e.kind() == io::ErrorKind::WouldBlock && i != 0 {
                    return Ok(());
                }
                return self.drop_send_error(Err(e));
            }
        }
        Ok(())
    }

    fn drop_send_error(&self, result: io::Result<()>) -> io::Result<()> {
        if let Err(e) = result {
            if e.kind() == io::ErrorKind::WouldBlock {
                return Err(e);
            }
            // Match Quinn's normal send semantics: an unrelated UDP send
            // error loses a packet, not the entire connection.
            if let Ok(mut last) = self.last_error.try_lock()
                && last.is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
            {
                *last = Some(Instant::now());
                let _ = writeln!(io::stderr(), "FasterMP: UDP send dropped: {e}");
            }
        }
        Ok(())
    }

    fn receiver(&self) -> Option<&UdpSocketState> {
        // Linux/Android must still decode GRO after switching sends.
        if self.plain.load(Ordering::Relaxed)
            && !cfg!(any(target_os = "linux", target_os = "android"))
        {
            return None;
        }
        self.tuned.as_ref()
    }
}

// A separate retained readiness future per connection: poll_send_ready
// alone stores only one waker, even on a socket shared by many players.
struct Writable {
    socket: Arc<Transport>,
    waiting: Option<Pin<Box<dyn Future<Output = io::Result<()>> + Send + Sync>>>,
}

impl std::fmt::Debug for Writable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Writable")
    }
}

impl UdpPoller for Writable {
    fn poll_writable(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let wait = this.waiting.get_or_insert_with(|| {
            let socket = this.socket.clone();
            Box::pin(async move { socket.io.writable().await })
        });
        let result = ready!(wait.as_mut().poll(cx));
        this.waiting = None;
        Poll::Ready(result)
    }
}

impl AsyncUdpSocket for Transport {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(Writable {
            socket: self,
            waiting: None,
        })
    }

    fn try_send(&self, tx: &Transmit<'_>) -> io::Result<()> {
        // TokioRuntime's wrapper uses UdpSocketState::send, which hides EINVAL.
        self.send(tx, || {
            self.io.try_io(Interest::WRITABLE, || {
                self.tuned
                    .as_ref()
                    .expect("tuned sender")
                    .try_send((&self.io).into(), tx)
            })
        })
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        if let Some(state) = self.receiver() {
            loop {
                ready!(self.io.poll_recv_ready(cx))?;
                match self.io.try_io(Interest::READABLE, || {
                    state.recv((&self.io).into(), bufs, meta)
                }) {
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                    Err(e) if matches!(e.raw_os_error(), Some(10040 | 10054)) => {
                        return discarded(meta);
                    }
                    result => return Poll::Ready(result),
                }
            }
        }
        let mut buf = ReadBuf::new(&mut bufs[0]);
        let addr = match ready!(self.io.poll_recv_from(cx, &mut buf)) {
            // Oversized datagram or an ICMP port-unreachable on Winsock.
            // Lose that datagram, not every connection on the endpoint.
            Err(e) if matches!(e.raw_os_error(), Some(10040 | 10054)) => return discarded(meta),
            result => result?,
        };
        let len = buf.filled().len();
        meta[0] = RecvMeta {
            addr,
            len,
            stride: len.max(1),
            ecn: None,
            dst_ip: None,
        };
        Poll::Ready(Ok(1))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.io.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        if self.plain.load(Ordering::Relaxed) {
            1
        } else {
            self.tuned
                .as_ref()
                .map_or(1, UdpSocketState::max_gso_segments)
        }
    }

    fn may_fragment(&self) -> bool {
        // A send failure changes the syscall, not the fragmentation
        // settings on the socket. A socket never tuned may fragment.
        self.tuned.as_ref().is_none_or(UdpSocketState::may_fragment)
    }

    fn max_receive_segments(&self) -> usize {
        self.receiver().map_or(1, UdpSocketState::gro_segments)
    }
}

// Quinn charges one work item per returned meta, then ignores empty data.
fn discarded(meta: &mut [RecvMeta]) -> Poll<io::Result<usize>> {
    meta[0] = RecvMeta {
        stride: 1,
        ..RecvMeta::default()
    };
    Poll::Ready(Ok(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::socket::{Heard, Shared, stun_server};
    use std::time::Duration;
    use tokio::time::timeout;

    fn local(force: bool) -> Arc<Shared> {
        Shared::open(
            std::net::UdpSocket::bind("127.0.0.1:0").unwrap(),
            false,
            force,
        )
        .unwrap()
    }

    async fn exchange(plain_server: bool) {
        let config = crate::tls::server_config(None, false).unwrap().0;
        let addr = "127.0.0.1:0".parse().unwrap();
        let (server, mut client) = if plain_server {
            (
                local(true).endpoint(Some(config)).unwrap(),
                quinn::Endpoint::client(addr).unwrap(),
            )
        } else {
            (
                quinn::Endpoint::server(config, addr).unwrap(),
                local(true).endpoint(None).unwrap(),
            )
        };
        client.set_default_client_config(crate::tls::client_config_pinned(None).unwrap());
        let outgoing = client
            .connect(server.local_addr().unwrap(), "sixm")
            .unwrap();
        let (a, b) = tokio::join!(outgoing, async { server.accept().await.unwrap().await });
        let (a, b) = (a.unwrap(), b.unwrap());
        let (mut send, mut reply) = a.open_bi().await.unwrap();
        send.write_all(b"hello").await.unwrap();
        send.finish().unwrap();
        let (mut answer, mut recv) = b.accept_bi().await.unwrap();
        assert_eq!(recv.read_to_end(16).await.unwrap(), b"hello");
        answer.write_all(b"back").await.unwrap();
        answer.finish().unwrap();
        assert_eq!(reply.read_to_end(16).await.unwrap(), b"back");
    }

    #[tokio::test]
    async fn plain_client_to_normal_server() {
        timeout(Duration::from_secs(10), exchange(false))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn normal_client_to_plain_server() {
        timeout(Duration::from_secs(10), exchange(true))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn plain_still_sorts_knocks_and_stun() {
        let s = local(true);
        let _endpoint = s.endpoint(None).unwrap();
        let mut heard = s.listen();
        let me = s.local_addr().unwrap();
        let other = local(true);
        other.knock(me);
        assert!(
            matches!(timeout(Duration::from_secs(2), heard.recv()).await, Ok(Ok(Heard::Knock(addr))) if addr == other.local_addr().unwrap())
        );
        assert_eq!(s.outside(&[stun_server(0)]).await, [me]);
    }

    #[tokio::test]
    async fn discarded_packets_count_towards_a_receive_slice() {
        let (transport, _) = Transport::open(
            std::net::UdpSocket::bind("127.0.0.1:0").unwrap(),
            true,
            |_| unreachable!(),
        )
        .unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        sender
            .send_to(b"next", transport.local_addr().unwrap())
            .await
            .unwrap();
        let mut meta = [RecvMeta {
            len: 100,
            ..RecvMeta::default()
        }];
        let mut reads = 0;
        let mut yields = 0;
        let mut delivered = false;
        // Model Quinn's historical mode: charge msg count, skip empty data.
        while !delivered {
            let mut budget = 8;
            while budget > 0 {
                if reads == 32 {
                    let mut data = [0; 8];
                    let count = timeout(
                        Duration::from_secs(2),
                        std::future::poll_fn(|cx| {
                            transport.poll_recv(cx, &mut [IoSliceMut::new(&mut data)], &mut meta)
                        }),
                    )
                    .await
                    .unwrap()
                    .unwrap();
                    assert_eq!(count, 1);
                    assert_eq!(&data[..meta[0].len], b"next");
                    assert_eq!(meta[0].addr, sender.local_addr().unwrap());
                    delivered = true;
                    break;
                }
                let Poll::Ready(Ok(charged)) = discarded(&mut meta) else {
                    panic!("not ready");
                };
                assert_eq!(charged, 1);
                assert_eq!(meta[0].len, 0);
                assert_eq!(meta[0].stride, 1);
                budget -= charged;
                reads += 1;
            }
            if budget == 0 {
                tokio::task::yield_now().await;
                yields += 1;
            }
        }
        assert_eq!((reads, yields), (32, 4));
    }

    #[tokio::test]
    async fn refused_tuning_keeps_port_and_uses_plain() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap();
        let (transport, _) =
            Transport::open(socket, false, |_| Err(io::Error::from_raw_os_error(10022))).unwrap();
        assert_eq!(transport.local_addr().unwrap(), port);
        assert!(transport.plain.load(Ordering::Relaxed));
        assert!(transport.receiver().is_none());
        assert_eq!(transport.max_transmit_segments(), 1);
        assert_eq!(transport.max_receive_segments(), 1);
        assert!(transport.may_fragment());
        assert!(
            refused(io::Error::from_raw_os_error(10022))
                .to_string()
                .contains("refused")
        );
    }

    #[tokio::test]
    async fn invalid_send_retries_once_and_stays_plain() {
        for errno in [10022, 22] {
            let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            let (transport, _) = Transport::open(socket, true, |_| unreachable!()).unwrap();
            // Inject the tuned operation without requiring support for it on this host.
            transport.plain.store(false, Ordering::Relaxed);
            let dest = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let tx = Transmit {
                destination: dest.local_addr().unwrap(),
                contents: b"x",
                ecn: None,
                src_ip: None,
                segment_size: None,
            };
            let busy = transport.send(&tx, || Err(io::ErrorKind::WouldBlock.into()));
            assert_eq!(busy.unwrap_err().kind(), io::ErrorKind::WouldBlock);
            assert!(!transport.plain.load(Ordering::Relaxed));
            assert!(
                transport
                    .send(&tx, || Err(io::ErrorKind::ConnectionRefused.into()))
                    .is_ok()
            );
            assert!(!transport.plain.load(Ordering::Relaxed));
            timeout(Duration::from_secs(2), async {
                transport.io.writable().await.unwrap();
                transport
                    .send(
                        &Transmit {
                            contents: b"xy",
                            segment_size: Some(1),
                            ..tx
                        },
                        || Err(io::Error::from_raw_os_error(errno)),
                    )
                    .unwrap();
                transport
                    .send(&tx, || panic!("tried tuning again"))
                    .unwrap();
                for byte in b"xyx" {
                    let mut b = [0; 4];
                    assert_eq!(dest.recv_from(&mut b).await.unwrap().0, 1);
                    assert_eq!(b[0], *byte);
                }
            })
            .await
            .unwrap();
        }
    }
}
