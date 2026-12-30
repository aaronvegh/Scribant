//! Passing each place's port on to its server (decision 0198). The places are on a network
//! with no way in or out, so a visitor's connection comes to the desk, which carries its
//! bytes. It cannot read them: TLS ends in the place.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use anyhow::Context as _;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};

/// Carries connections to `port` on to `server`, while `open` is true. One that comes while
/// it is not is closed, and those there are end when it turns false.
///
/// # Errors
/// If the port cannot be listened on.
pub async fn listen(
    port: u16,
    server: String,
    at_once: usize,
    open: watch::Receiver<bool>,
) -> anyhow::Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
        .await
        .with_context(|| format!("listening on port {port}"))?;
    let bound = listener.local_addr()?;
    let places = Arc::new(Semaphore::new(at_once));
    let task = tokio::spawn(async move {
        loop {
            let visitor = match listener.accept().await {
                Ok((visitor, _)) => visitor,
                Err(error) => {
                    tracing::warn!(%error, port, "a connection could not be taken");
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    continue;
                }
            };
            if !*open.borrow() {
                continue;
            }
            let Ok(permit) = Arc::clone(&places).try_acquire_owned() else {
                tracing::warn!(port, "a demo has all the connections it may");
                continue;
            };
            let (server, mut open) = (server.clone(), open.clone());
            tokio::spawn(async move {
                let _permit = permit;
                tokio::select! {
                    () = carry(visitor, &server) => {}
                    _ = open.wait_for(|open| !open) => {}
                }
            });
        }
    });
    Ok((bound, task))
}

async fn carry(mut visitor: TcpStream, server: &str) {
    let Ok(mut place) = TcpStream::connect(server).await else {
        tracing::debug!(server, "a demo's server did not answer");
        return;
    };
    let _ = visitor.set_nodelay(true);
    let _ = place.set_nodelay(true);
    // How it ended is the two ends' to know.
    let _ = tokio::io::copy_bidirectional(&mut visitor, &mut place).await;
}
