//! Delivering one message to its recipients (decision 0099): through a relay, or directly to
//! each recipient domain's mail servers, found by their MX records (RFC 5321 5.1).
//!
//! Each recipient gets a [`Delivery`]: sent, deferred to try again, or failed for good. A
//! failure of the whole session defers or fails each recipient it was for alike.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use mail_auth::hickory_resolver::config::{
    ConnectionConfig, NameServerConfig, ResolverConfig, ResolverOpts,
};
use mail_auth::hickory_resolver::net::runtime::TokioRuntimeProvider;
use mail_auth::hickory_resolver::net::{DnsError, NetError};
use mail_auth::hickory_resolver::proto::op::ResponseCode;
use mail_auth::hickory_resolver::proto::rr::{Name, RData};
use mail_auth::hickory_resolver::{TokioResolver, system_conf::read_system_conf};
use tokio::net::TcpStream;

use crate::client::{self, Envelope, Outcome, SendError, Session};

/// How long connecting to a server may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a DNS query may take.
const DNS_TIMEOUT: Duration = Duration::from_secs(5);

/// The most MX hosts tried for one domain.
const MAX_HOSTS: usize = 5;

/// The most addresses tried for one host.
const MAX_ADDRESSES: usize = 4;

/// What happened to one recipient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// Taken by the server, which said this.
    Sent(String),
    /// Not this time; tried again later. Why.
    Deferred(String),
    /// Not ever. Why, and whether the address itself was refused (a `5.x.x` reply for it),
    /// which counts toward its being undeliverable.
    Failed {
        /// Why.
        reason: String,
        /// Whether the address itself was refused.
        hard: bool,
    },
}

/// Where mail goes.
#[derive(Debug, Clone)]
pub enum Route {
    /// Everything through one relay, at `host` and `port`, with this session.
    Relay {
        /// The relay's host, connected to by name.
        host: String,
        /// Its port.
        port: u16,
        /// How to talk to it: its name for its certificate, its TLS and sign-in.
        session: Session,
    },
    /// Straight to each domain's MX hosts, at `port` (25, but for tests), with opportunistic
    /// TLS, greeting them as `hello`.
    Direct {
        /// The port.
        port: u16,
        /// The name given in `EHLO`.
        hello: String,
    },
}

/// The DNS resolver could not be made.
#[derive(Debug, thiserror::Error)]
#[error("the DNS resolver could not be set up: {0}")]
pub struct ResolverError(String);

/// Delivers messages along a [`Route`].
#[derive(Clone)]
pub struct Deliverer {
    route: Route,
    resolver: TokioResolver,
}

impl std::fmt::Debug for Deliverer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deliverer")
            .field("route", &self.route)
            .finish_non_exhaustive()
    }
}

impl Deliverer {
    /// A deliverer along `route`, asking `nameservers` for MX records, or the system's when
    /// there are none.
    ///
    /// # Errors
    /// If no resolver can be made.
    pub fn new(route: Route, nameservers: &[SocketAddr]) -> Result<Self, ResolverError> {
        let (config, mut options) = if nameservers.is_empty() {
            read_system_conf().map_err(|e| ResolverError(e.to_string()))?
        } else {
            let servers = nameservers
                .iter()
                .map(|addr| {
                    let mut udp = ConnectionConfig::udp();
                    udp.port = addr.port();
                    let mut tcp = ConnectionConfig::tcp();
                    tcp.port = addr.port();
                    NameServerConfig::new(addr.ip(), true, vec![udp, tcp])
                })
                .collect();
            (
                ResolverConfig::from_name_servers(servers),
                ResolverOpts::default(),
            )
        };
        options.timeout = DNS_TIMEOUT;
        options.attempts = 2;
        options.edns0 = true;
        let resolver = TokioResolver::builder_with_config(config, TokioRuntimeProvider::default())
            .with_options(options)
            .build()
            .map_err(|e| ResolverError(e.to_string()))?;
        Ok(Self { route, resolver })
    }

    /// Sends `message` from `from` (the envelope sender) to each of `recipients`, and says
    /// what happened to each, in their order.
    pub async fn deliver(
        &self,
        from: &str,
        recipients: &[String],
        message: &[u8],
    ) -> Vec<Delivery> {
        match &self.route {
            Route::Relay {
                host,
                port,
                session,
            } => {
                let stream = connect_by_name(host, *port).await;
                attempt(stream, session, from, recipients, message).await
            }
            Route::Direct { port, hello } => {
                let mut by_domain: BTreeMap<String, Vec<usize>> = BTreeMap::new();
                for (n, to) in recipients.iter().enumerate() {
                    let domain = to.rsplit_once('@').map_or("", |(_, d)| d);
                    by_domain
                        .entry(domain.to_ascii_lowercase())
                        .or_default()
                        .push(n);
                }
                let mut out = vec![Delivery::Deferred(String::new()); recipients.len()];
                for (domain, indices) in by_domain {
                    let to: Vec<String> = indices.iter().map(|&n| recipients[n].clone()).collect();
                    let done = self.direct(&domain, *port, hello, from, &to, message).await;
                    for (n, delivery) in indices.into_iter().zip(done) {
                        out[n] = delivery;
                    }
                }
                out
            }
        }
    }

    /// Sends to `domain`'s MX hosts in order of preference, until one takes the session.
    async fn direct(
        &self,
        domain: &str,
        port: u16,
        hello: &str,
        from: &str,
        to: &[String],
        message: &[u8],
    ) -> Vec<Delivery> {
        let all = |d: Delivery| vec![d; to.len()];
        let hosts = match self.mx_hosts(domain).await {
            Ok(hosts) => hosts,
            Err(delivery) => return all(delivery),
        };
        let mut last = Delivery::Deferred(format!("no server for {domain} could be reached"));
        for host in hosts.into_iter().take(MAX_HOSTS) {
            let addresses = match self.addresses(&host).await {
                Ok(addresses) => addresses,
                Err(why) => {
                    last = Delivery::Deferred(why);
                    continue;
                }
            };
            let session = Session {
                hello: hello.to_owned(),
                server: host.clone(),
                security: client::Security::Opportunistic,
                credentials: None,
            };
            for ip in addresses.into_iter().take(MAX_ADDRESSES) {
                let stream = connect(SocketAddr::new(ip, port)).await;
                let done = attempt(stream, &session, from, to, message).await;
                // A session that failed for a reason another server may not have is tried
                // there; anything the server answered for each recipient is final.
                if done.iter().all(|d| matches!(d, Delivery::Deferred(_)))
                    && let Some(Delivery::Deferred(why)) = done.first()
                {
                    last = Delivery::Deferred(format!("{host}: {why}"));
                    continue;
                }
                return done;
            }
        }
        all(last)
    }

    /// `domain`'s mail hosts, by preference: its MX records, or the domain itself when it
    /// has none (RFC 5321 5.1). A domain that does not exist, or says it takes no mail with a
    /// null MX (RFC 7505), fails for good.
    async fn mx_hosts(&self, domain: &str) -> Result<Vec<String>, Delivery> {
        let failed = |reason: String| Delivery::Failed { reason, hard: true };
        let Ok(name) = Name::from_ascii(domain) else {
            return Err(failed(format!("{domain} is not a domain")));
        };
        match self.resolver.mx_lookup(name).await {
            Ok(lookup) => {
                let mut found: Vec<(u16, String)> = lookup
                    .answers()
                    .iter()
                    .filter_map(|r| match &r.data {
                        RData::MX(mx) => Some((
                            mx.preference,
                            mx.exchange
                                .to_lowercase()
                                .to_ascii()
                                .trim_end_matches('.')
                                .to_owned(),
                        )),
                        _ => None,
                    })
                    .collect();
                if found.iter().any(|(_, host)| host.is_empty()) {
                    return Err(failed(format!("{domain} takes no mail")));
                }
                found.sort();
                found.dedup_by(|a, b| a.1 == b.1);
                if found.is_empty() {
                    return Ok(vec![domain.to_owned()]);
                }
                Ok(found.into_iter().map(|(_, host)| host).collect())
            }
            Err(NetError::Dns(DnsError::NoRecordsFound(none))) => {
                if none.response_code == ResponseCode::NXDomain {
                    Err(failed(format!("{domain} does not exist")))
                } else {
                    Ok(vec![domain.to_owned()])
                }
            }
            Err(e) => Err(Delivery::Deferred(format!(
                "the MX records of {domain} could not be read: {e}"
            ))),
        }
    }

    /// `host`'s addresses, IPv6 first as the resolver orders them.
    async fn addresses(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(vec![ip]);
        }
        let name = Name::from_ascii(host).map_err(|_| format!("{host} is not a host name"))?;
        let lookup = self
            .resolver
            .lookup_ip(name)
            .await
            .map_err(|e| format!("{host} could not be found: {e}"))?;
        let found: Vec<IpAddr> = lookup.iter().collect();
        if found.is_empty() {
            return Err(format!("{host} has no address"));
        }
        Ok(found)
    }
}

async fn connect(addr: SocketAddr) -> Result<TcpStream, SendError> {
    match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await {
        Ok(stream) => Ok(stream?),
        Err(_) => Err(SendError::TimedOut),
    }
}

async fn connect_by_name(host: &str, port: u16) -> Result<TcpStream, SendError> {
    match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port))).await {
        Ok(stream) => Ok(stream?),
        Err(_) => Err(SendError::TimedOut),
    }
}

/// One session's outcome for each of `to`.
async fn attempt(
    stream: Result<TcpStream, SendError>,
    session: &Session,
    from: &str,
    to: &[String],
    message: &[u8],
) -> Vec<Delivery> {
    let sent = match stream {
        Ok(stream) => {
            let envelope = Envelope { from, to, message };
            client::send(stream, session, &envelope).await
        }
        Err(e) => Err(e),
    };
    match sent {
        Ok(outcomes) => outcomes.into_iter().map(delivery).collect(),
        Err(e) => {
            let why = e.to_string();
            let each = if e.is_temporary() {
                Delivery::Deferred(why)
            } else {
                // The session, the sender or the message was refused, not the address.
                Delivery::Failed {
                    reason: why,
                    hard: false,
                }
            };
            vec![each; to.len()]
        }
    }
}

fn delivery(outcome: Outcome) -> Delivery {
    match outcome {
        Outcome::Sent(reply) => Delivery::Sent(reply.summary()),
        Outcome::Refused(reply) if reply.is_permanent() => Delivery::Failed {
            reason: reply.summary(),
            hard: true,
        },
        Outcome::Refused(reply) => Delivery::Deferred(reply.summary()),
    }
}

#[cfg(test)]
mod tests;
