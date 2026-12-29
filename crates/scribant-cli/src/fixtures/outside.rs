//! The world outside the org, for its mail (decisions 0098 to 0100): a DNS server that answers
//! for the org's mail domain and its customers' domains, and the customers' mail server, which
//! takes what the org sends them. Both listen on this machine alone. Customers write in over
//! real SMTP to the server's own gateway, which checks them against this DNS as it checks any
//! mail; the server's mail going out finds the customers' server by their MX records here.

use std::collections::{BTreeSet, HashMap};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};

use hickory_proto::op::{Message, MessageType, OpCode, ResponseCode};
use hickory_proto::rr::rdata::{A, MX, TXT};
use hickory_proto::rr::{Name, RData, Record, RecordType};
use scribant_smtp::command::Mailbox;
use scribant_smtp::reply::Reply;
use scribant_smtp::session::{Envelope, Gateway, Recipient, Settings};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

/// The name the server's own gateway greets with, which the org's MX record names.
pub(super) const GATEWAY: &str = "mx.fixtures.example";

/// The customers' mail server, which their domains' MX records name.
const CUSTOMERS_MX: &str = "mx.customers.example";

/// Records by lower-case name, without a final dot, and type.
type Zone = Arc<Mutex<HashMap<(String, RecordType), Vec<RData>>>>;

pub(super) struct Outside {
    zone: Zone,
    /// Where the DNS server listens.
    pub(super) dns: SocketAddr,
    /// The port the customers' server listens on, at 127.0.0.1.
    pub(super) mx_port: u16,
    /// Addresses the customers' server refuses, as a mailbox that no longer exists.
    gone: Arc<Mutex<BTreeSet<String>>>,
    /// The recipients of each message the customers' server took.
    taken: Arc<Mutex<Vec<Vec<String>>>>,
}

impl Outside {
    /// Starts the DNS server and the customers' mail server.
    pub(super) async fn start() -> anyhow::Result<Self> {
        let zone: Zone = Arc::default();
        let dns = dns_server(Arc::clone(&zone)).await?;
        let gone: Arc<Mutex<BTreeSet<String>>> = Arc::default();
        let taken: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).await?;
        let mx_port = listener.local_addr()?.port();
        let customers = Arc::new(Customers {
            gone: Arc::clone(&gone),
            taken: Arc::clone(&taken),
        });
        tokio::spawn(scribant_smtp::listener::run(
            listener,
            customers,
            Arc::new(Settings::new(CUSTOMERS_MX)),
            None,
            scribant_smtp::listener::Limits::default(),
        ));
        let outside = Self {
            zone,
            dns,
            mx_port,
            gone,
            taken,
        };
        outside.publish(CUSTOMERS_MX, RData::A(A(Ipv4Addr::LOCALHOST)));
        Ok(outside)
    }

    fn publish(&self, name: &str, data: RData) {
        self.zone
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry((name.to_lowercase(), data.record_type()))
            .or_default()
            .push(data);
    }

    /// Publishes a TXT record.
    pub(super) fn publish_txt(&self, name: &str, value: &str) {
        let chunks: Vec<&[u8]> = value.as_bytes().chunks(255).collect();
        self.publish(name, RData::TXT(TXT::from_bytes(chunks)));
    }

    /// Publishes an MX record, given as `preference host`, as a domain's records say it.
    pub(super) fn publish_mx(&self, name: &str, value: &str) -> anyhow::Result<()> {
        let (preference, host) = value
            .split_once(' ')
            .ok_or_else(|| anyhow::anyhow!("an MX record is `preference host`: {value:?}"))?;
        let host = Name::from_ascii(format!("{}.", host.trim().trim_end_matches('.')))?;
        self.publish(name, RData::MX(MX::new(preference.parse()?, host)));
        Ok(())
    }

    /// Publishes a customer's domain: mail from it comes from this machine, which its SPF
    /// record allows, and mail to it goes to the customers' server. A domain that is not
    /// `genuine` names another sender in its SPF record, so its mail fails the check.
    pub(super) fn customer_domain(&self, domain: &str, genuine: bool) -> anyhow::Result<()> {
        if genuine {
            self.publish_txt(domain, "v=spf1 ip4:127.0.0.1 -all");
            self.publish_txt(&format!("_dmarc.{domain}"), "v=DMARC1; p=none");
        } else {
            self.publish_txt(domain, "v=spf1 ip4:203.0.113.9 -all");
        }
        self.publish_mx(domain, &format!("10 {CUSTOMERS_MX}"))
    }

    /// Has the customers' server refuse mail to `address` from now on.
    pub(super) fn gone(&self, address: &str) {
        self.gone
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(address.to_lowercase());
    }

    /// How many messages the customers' server has taken.
    pub(super) fn taken(&self) -> usize {
        self.taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

/// The customers' server: takes mail for any address but those gone.
struct Customers {
    gone: Arc<Mutex<BTreeSet<String>>>,
    taken: Arc<Mutex<Vec<Vec<String>>>>,
}

impl Gateway for Customers {
    type Recipient = String;

    async fn recipient(&self, mailbox: &Mailbox) -> Recipient<String> {
        let address = format!("{}@{}", mailbox.local, mailbox.domain).to_lowercase();
        if self
            .gone
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&address)
        {
            Recipient::Unknown
        } else {
            Recipient::Accept(address)
        }
    }

    async fn receive(&self, envelope: Envelope<String>, _message: Vec<u8>) -> Reply {
        self.taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(envelope.recipients);
        Reply::new(250, "2.0.0", "Queued")
    }
}

/// An authoritative DNS server on a random port of 127.0.0.1, answering from `zone`: an empty
/// answer for a type a known name lacks, and NXDOMAIN for other names.
async fn dns_server(zone: Zone) -> anyhow::Result<SocketAddr> {
    let socket = UdpSocket::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).await?;
    let addr = socket.local_addr()?;
    tokio::spawn(async move {
        let mut buffer = vec![0u8; 4096];
        loop {
            let Ok((n, from)) = socket.recv_from(&mut buffer).await else {
                return;
            };
            let Some(bytes) = buffer.get(..n).and_then(|q| answer(&zone, q)) else {
                continue;
            };
            if let Err(error) = socket.send_to(&bytes, from).await {
                tracing::warn!(%error, "the fixture's DNS server could not answer");
            }
        }
    });
    Ok(addr)
}

fn answer(zone: &Zone, query: &[u8]) -> Option<Vec<u8>> {
    let query = Message::from_vec(query).ok()?;
    let mut response = Message::response(query.metadata.id, OpCode::Query);
    response.metadata.authoritative = true;
    response.metadata.recursion_desired = query.metadata.recursion_desired;
    response.metadata.message_type = MessageType::Response;
    response.edns.clone_from(&query.edns);
    let zone = zone.lock().unwrap_or_else(PoisonError::into_inner);
    for q in &query.queries {
        response.add_query(q.clone());
        let name = q.name().to_ascii().trim_end_matches('.').to_lowercase();
        match zone.get(&(name.clone(), q.query_type())) {
            Some(records) => {
                for data in records {
                    response.add_answer(Record::from_rdata(q.name().clone(), 60, data.clone()));
                }
            }
            None if zone.keys().any(|(n, _)| *n == name) => {}
            None => response.metadata.response_code = ResponseCode::NXDomain,
        }
    }
    response.to_vec().ok()
}

/// A customer's mail, sent to the server's gateway at `smtp` from this machine, as their own
/// server would send it. Returns the gateway's answer.
pub(super) async fn write_in(
    smtp: SocketAddr,
    from: &str,
    to: &str,
    message: &[u8],
) -> anyhow::Result<String> {
    let domain = from
        .rsplit_once('@')
        .map_or("customers.example", |(_, d)| d);
    let session = scribant_smtp::client::Session {
        hello: format!("mail.{domain}"),
        server: "localhost".into(),
        security: scribant_smtp::client::Security::Opportunistic,
        credentials: None,
    };
    let stream = TcpStream::connect(smtp).await?;
    let outcomes = scribant_smtp::client::send(
        stream,
        &session,
        &scribant_smtp::client::Envelope {
            from,
            to: &[to.to_owned()],
            message,
        },
    )
    .await?;
    Ok(outcomes
        .first()
        .map(|o| o.reply().summary())
        .unwrap_or_default())
}
