//! The listener on port 25 (decision 0098): it accepts connections, keeps to the limits on
//! sessions, and runs each one.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tracing::Instrument;

use crate::reply::replies;
use crate::session::{self, Gateway, SessionError, Settings};

/// How many sessions may run at once, from anyone and from one address.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Sessions at once, in all.
    pub sessions: usize,
    /// Sessions at once from one address.
    pub per_address: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            sessions: 200,
            per_address: 20,
        }
    }
}

/// The sessions open from each address.
#[derive(Debug, Default)]
struct PerAddress(Mutex<HashMap<IpAddr, usize>>);

impl PerAddress {
    /// Counts a session from `peer`, if it has fewer than `limit` open.
    fn enter(self: &Arc<Self>, peer: IpAddr, limit: usize) -> Option<Leave> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let count = open.entry(peer).or_default();
        if *count >= limit {
            return None;
        }
        *count += 1;
        Some(Leave {
            table: Arc::clone(self),
            peer,
        })
    }
}

/// Uncounts a session when it ends.
struct Leave {
    table: Arc<PerAddress>,
    peer: IpAddr,
}

impl Drop for Leave {
    fn drop(&mut self) {
        let mut open = self.table.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.peer) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.peer);
            }
        }
    }
}

/// Accepts connections on `listener` until the task is dropped, running a session for each.
/// A failed accept pauses briefly, as the server's other listeners do, rather than spinning.
pub async fn run<G>(
    listener: TcpListener,
    gateway: Arc<G>,
    settings: Arc<Settings>,
    tls: Option<Arc<rustls::ServerConfig>>,
    limits: Limits,
) where
    G: Gateway + 'static,
{
    let sessions = Arc::new(Semaphore::new(limits.sessions));
    let per_address = Arc::new(PerAddress::default());
    loop {
        let (mut stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::warn!(%error, "the SMTP listener could not accept a connection");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        // Mail arrives from IPv4 addresses mapped into IPv6 on a dual-stack socket; they are
        // counted, and checked by SPF, as the IPv4 addresses they are.
        let peer = peer.ip().to_canonical();
        let permit = Arc::clone(&sessions).try_acquire_owned().ok();
        let counted = per_address.enter(peer, limits.per_address);
        let (Some(permit), Some(counted)) = (permit, counted) else {
            tracing::info!(%peer, "an SMTP connection was refused: too many sessions");
            tokio::spawn(async move {
                let _ = stream.write_all(&replies::too_busy().to_wire()).await;
                let _ = stream.shutdown().await;
            });
            continue;
        };
        let gateway = Arc::clone(&gateway);
        let settings = Arc::clone(&settings);
        let tls = tls.clone();
        let span = tracing::info_span!("smtp_session", %peer);
        tokio::spawn(
            async move {
                let _permit = permit;
                let _counted = counted;
                match session::serve(stream, peer, &*gateway, &settings, tls).await {
                    Ok(()) => tracing::debug!("the SMTP session ended"),
                    Err(SessionError::Io(error)) => {
                        tracing::debug!(%error, "the SMTP session's connection failed");
                    }
                    Err(error) => tracing::info!(%error, "the SMTP session ended badly"),
                }
            }
            .instrument(span),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_from_one_address_are_counted_and_uncounted() {
        let table = Arc::new(PerAddress::default());
        let peer: IpAddr = "192.0.2.1".parse().unwrap();
        let first = table.enter(peer, 2).unwrap();
        let second = table.enter(peer, 2).unwrap();
        assert!(table.enter(peer, 2).is_none());
        assert!(table.enter("192.0.2.2".parse().unwrap(), 2).is_some());
        drop(first);
        assert!(table.enter(peer, 2).is_some());
        drop(second);
    }
}
