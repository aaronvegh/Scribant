//! A test DNS server, answering for mail domains' records from a zone the test fills.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use hickory_proto::op::{Message, MessageType, OpCode, ResponseCode};
use hickory_proto::rr::rdata::{A, MX, TXT};
use hickory_proto::rr::{Name, RData, Record, RecordType};
use tokio::net::UdpSocket;

/// Records by lower-case name, without a final dot, and type.
pub type Zone = Arc<Mutex<HashMap<(String, RecordType), Vec<RData>>>>;

/// An authoritative DNS server on a random port of 127.0.0.1, answering from `zone`: an empty
/// answer for a type a known name lacks, and NXDOMAIN for other names.
pub async fn dns_server(zone: Zone) -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buffer = vec![0u8; 4096];
        loop {
            let (n, from) = socket.recv_from(&mut buffer).await.unwrap();
            let Ok(query) = Message::from_vec(&buffer[..n]) else {
                continue;
            };
            let mut response = Message::response(query.metadata.id, OpCode::Query);
            response.metadata.authoritative = true;
            response.metadata.recursion_desired = query.metadata.recursion_desired;
            response.metadata.message_type = MessageType::Response;
            if let Some(edns) = query.edns.clone() {
                response.edns = Some(edns);
            }
            {
                let zone = zone.lock().unwrap();
                for q in &query.queries {
                    response.add_query(q.clone());
                    let name = q.name().to_ascii().trim_end_matches('.').to_lowercase();
                    match zone.get(&(name.clone(), q.query_type())) {
                        Some(records) => {
                            for data in records {
                                response.add_answer(Record::from_rdata(
                                    q.name().clone(),
                                    60,
                                    data.clone(),
                                ));
                            }
                        }
                        None if zone.keys().any(|(n, _)| *n == name) => {}
                        None => response.metadata.response_code = ResponseCode::NXDomain,
                    }
                }
            }
            let bytes = response.to_vec().unwrap();
            socket.send_to(&bytes, from).await.unwrap();
        }
    });
    addr
}

/// Adds a TXT record.
pub fn publish_txt(zone: &Zone, name: &str, value: &str) {
    let chunks: Vec<&[u8]> = value.as_bytes().chunks(255).collect();
    publish(zone, name, RData::TXT(TXT::from_bytes(chunks)));
}

/// Adds an MX record pointing at `host`.
pub fn publish_mx(zone: &Zone, name: &str, preference: u16, host: &str) {
    let host = Name::from_ascii(format!("{host}.")).unwrap();
    publish(zone, name, RData::MX(MX::new(preference, host)));
}

/// Adds an A record.
pub fn publish_a(zone: &Zone, name: &str, address: std::net::Ipv4Addr) {
    publish(zone, name, RData::A(A(address)));
}

/// Adds a record.
pub fn publish(zone: &Zone, name: &str, data: RData) {
    zone.lock()
        .unwrap()
        .entry((name.to_owned(), data.record_type()))
        .or_default()
        .push(data);
}
