//! A TCP proxy between the client and the server that a test can cut, to take the client
//! offline, and restore.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// A proxy to one address.
pub struct Proxy {
    addr: SocketAddr,
    /// Where new connections go.
    upstream: Arc<Mutex<SocketAddr>>,
    cut: Arc<watch::Sender<bool>>,
    /// Bytes the client may still send before the proxy cuts; negative for no limit.
    budget: Arc<AtomicI64>,
    accepted: Arc<AtomicUsize>,
    /// How many times the connections there were have been stalled: one made before the last
    /// time carries nothing either way, and stays open.
    stalls: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl Proxy {
    /// Starts a proxy to `upstream` on a free local port.
    pub async fn start(upstream: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binding the proxy");
        let addr = listener.local_addr().expect("the proxy's address");
        let (cut, watching) = watch::channel(false);
        let cut = Arc::new(cut);
        let budget = Arc::new(AtomicI64::new(-1));
        let accepted = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&accepted);
        let stalls = Arc::new(AtomicUsize::new(0));
        let stalling = Arc::clone(&stalls);
        let cutter = Arc::clone(&cut);
        let spending = Arc::clone(&budget);
        let upstream = Arc::new(Mutex::new(upstream));
        let target = Arc::clone(&upstream);
        let task = tokio::spawn(async move {
            loop {
                let Ok((inbound, _)) = listener.accept().await else {
                    return;
                };
                counter.fetch_add(1, Ordering::SeqCst);
                if *watching.borrow() {
                    // Offline: the connection is dropped at once.
                    continue;
                }
                let mut cut = watching.clone();
                let cutter = Arc::clone(&cutter);
                let spending = Arc::clone(&spending);
                let stalling = Arc::clone(&stalling);
                let born = stalling.load(Ordering::SeqCst);
                let upstream = *target.lock().unwrap();
                tokio::spawn(async move {
                    let Ok(outbound) = TcpStream::connect(upstream).await else {
                        return;
                    };
                    let (mut from_client, mut to_client) = inbound.into_split();
                    let (mut from_server, mut to_server) = outbound.into_split();
                    // Client to server, counted against the budget.
                    let up = async {
                        let mut buffer = vec![0u8; 16 * 1024];
                        loop {
                            let Ok(n) = from_client.read(&mut buffer).await else {
                                return;
                            };
                            if n == 0 {
                                return;
                            }
                            if stalling.load(Ordering::SeqCst) != born {
                                // Dead without a word: nothing more passes, and nothing closes.
                                std::future::pending::<()>().await;
                            }
                            let left = spending.load(Ordering::SeqCst);
                            if left >= 0 {
                                let n = i64::try_from(n).unwrap();
                                if spending.fetch_sub(n, Ordering::SeqCst) <= n {
                                    // Spent: send what the budget allows, then cut.
                                    let allowed = usize::try_from(left.max(0)).unwrap();
                                    let _ = to_server.write_all(&buffer[..allowed]).await;
                                    spending.store(-1, Ordering::SeqCst);
                                    cutter.send_replace(true);
                                    return;
                                }
                            }
                            if to_server.write_all(&buffer[..n]).await.is_err() {
                                return;
                            }
                        }
                    };
                    let down = async {
                        let mut buffer = vec![0u8; 16 * 1024];
                        loop {
                            let Ok(n) = from_server.read(&mut buffer).await else {
                                return;
                            };
                            if stalling.load(Ordering::SeqCst) != born {
                                // The server may close its end; the client is never told.
                                std::future::pending::<()>().await;
                            }
                            if n == 0 || to_client.write_all(&buffer[..n]).await.is_err() {
                                return;
                            }
                        }
                    };
                    tokio::select! {
                        () = up => {}
                        () = down => {}
                        _ = cut.wait_for(|c| *c) => {}
                    }
                });
            }
        });
        Self {
            addr,
            upstream,
            cut,
            budget,
            accepted,
            stalls,
            task,
        }
    }

    /// Where to connect.
    pub const fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// How many connections it has accepted: a client that reconnects makes another.
    pub fn connections(&self) -> usize {
        self.accepted.load(Ordering::SeqCst)
    }

    /// Drops every connection, and every new one until [`Proxy::restore`].
    pub fn cut(&self) {
        self.cut.send_replace(true);
    }

    /// Lets the client send `bytes` more, then cuts as [`Proxy::cut`] does: the network failing
    /// in the middle of whatever it was sending.
    pub fn cut_after(&self, bytes: u64) {
        self.budget
            .store(i64::try_from(bytes).unwrap(), Ordering::SeqCst);
    }

    /// Stops carrying anything on the connections there are, without closing them, for good: what
    /// iOS does to a suspended app's sockets (decision 0006). Connections made afterwards work.
    pub fn stall(&self) {
        self.stalls.fetch_add(1, Ordering::SeqCst);
    }

    /// Whether the proxy is cut.
    pub fn is_cut(&self) -> bool {
        *self.cut.borrow()
    }

    /// Sends new connections to `upstream`, such as a server started again elsewhere.
    pub fn set_upstream(&self, upstream: SocketAddr) {
        *self.upstream.lock().unwrap() = upstream;
    }

    /// Lets connections through again.
    pub fn restore(&self) {
        self.cut.send_replace(false);
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.cut();
        self.task.abort();
    }
}
