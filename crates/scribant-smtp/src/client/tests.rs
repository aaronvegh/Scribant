#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use std::fmt::Write as _;

use super::*;

/// How the scripted server answers.
#[derive(Clone, Default)]
pub(crate) struct Script {
    /// What `EHLO` offers, after the greeting line.
    pub(crate) offers: Vec<&'static str>,
    /// TLS for STARTTLS, if it is offered.
    pub(crate) tls: Option<Arc<rustls::ServerConfig>>,
    /// Sent with the `220` to STARTTLS, before the handshake.
    pub(crate) inject: &'static [u8],
    /// Recipients refused, with the reply.
    pub(crate) refuse: Vec<(&'static str, &'static str)>,
    /// The reply to the end of the message.
    pub(crate) end: Option<&'static str>,
}

/// What the server saw.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    /// Every command, across sessions.
    pub(crate) commands: Vec<String>,
    /// The last message's data.
    pub(crate) data: Vec<u8>,
    /// Whether the last session used TLS.
    pub(crate) tls: bool,
}

/// A scripted server on a random port of 127.0.0.1, taking one session after another.
pub(crate) async fn server(script: Script) -> (std::net::SocketAddr, Arc<Mutex<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let log = Arc::clone(&seen);
    tokio::spawn(async move {
        loop {
            let Ok((mut tcp, _)) = listener.accept().await else {
                return;
            };
            tcp.write_all(b"220 sink.example ESMTP\r\n").await.unwrap();
            if let Some(tcp) = session(tcp, &script, &log, false).await {
                let acceptor = tokio_rustls::TlsAcceptor::from(script.tls.clone().unwrap());
                let Ok(tls) = acceptor.accept(tcp).await else {
                    continue;
                };
                log.lock().unwrap().tls = true;
                session(tls, &script, &log, true).await;
            }
        }
    });
    (addr, seen)
}

/// Serves commands until QUIT, or until STARTTLS, when the stream is handed back to be upgraded.
async fn session<S: AsyncRead + AsyncWrite + Unpin>(
    io: S,
    script: &Script,
    log: &Arc<Mutex<Seen>>,
    secure: bool,
) -> Option<S> {
    let mut io = BufReader::new(io);
    loop {
        let mut line = String::new();
        if io.read_line(&mut line).await.unwrap_or(0) == 0 {
            return None;
        }
        let line = line.trim_end().to_owned();
        log.lock().unwrap().commands.push(line.clone());
        let upper = line.to_ascii_uppercase();
        let answer: Vec<u8> = if upper.starts_with("EHLO") {
            let mut offers: Vec<&str> = script.offers.clone();
            if secure {
                offers.retain(|o| *o != "STARTTLS");
            }
            let mut out = String::from("250");
            if offers.is_empty() {
                out.push_str(" sink.example\r\n");
            } else {
                out.push_str("-sink.example\r\n");
                for (i, o) in offers.iter().enumerate() {
                    let sep = if i + 1 == offers.len() { ' ' } else { '-' };
                    write!(out, "250{sep}{o}\r\n").unwrap();
                }
            }
            out.into_bytes()
        } else if upper == "STARTTLS" {
            let mut out = b"220 2.0.0 Go ahead\r\n".to_vec();
            out.extend_from_slice(script.inject);
            io.get_mut().write_all(&out).await.unwrap();
            return Some(io.into_inner());
        } else if upper.starts_with("AUTH PLAIN") {
            b"235 2.7.0 Authenticated\r\n".to_vec()
        } else if upper.starts_with("MAIL FROM") {
            b"250 2.1.0 OK\r\n".to_vec()
        } else if let Some(to) = upper.strip_prefix("RCPT TO:<") {
            let to = to.trim_end_matches('>').to_ascii_lowercase();
            match script.refuse.iter().find(|(a, _)| *a == to) {
                Some((_, reply)) => format!("{reply}\r\n").into_bytes(),
                None => b"250 2.1.5 OK\r\n".to_vec(),
            }
        } else if upper == "DATA" {
            io.get_mut().write_all(b"354 Go ahead\r\n").await.unwrap();
            let mut data = Vec::new();
            while !data.ends_with(b"\r\n.\r\n") {
                let mut byte = [0u8; 1];
                io.read_exact(&mut byte).await.unwrap();
                data.push(byte[0]);
            }
            log.lock().unwrap().data = data;
            format!("{}\r\n", script.end.unwrap_or("250 2.0.0 Queued as 1")).into_bytes()
        } else if upper == "QUIT" {
            io.get_mut().write_all(b"221 2.0.0 Bye\r\n").await.unwrap();
            return None;
        } else {
            b"500 5.5.2 What?\r\n".to_vec()
        };
        io.get_mut().write_all(&answer).await.unwrap();
    }
}

fn tls_pair() -> (Arc<rustls::ServerConfig>, Arc<rustls::ClientConfig>) {
    let made = rcgen::generate_simple_self_signed(vec!["sink.example".into()]).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let server = rustls::ServerConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![made.cert.der().clone()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(made.signing_key.serialize_der().into()),
        )
        .unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(made.cert.der().clone()).unwrap();
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    (Arc::new(server), Arc::new(client))
}

fn session_with(security: Security, credentials: Option<Credentials>) -> Session {
    Session {
        hello: "mx.acme.example".into(),
        server: "sink.example".into(),
        security,
        credentials,
    }
}

async fn send_to(
    addr: std::net::SocketAddr,
    session: &Session,
    to: &[&str],
    message: &[u8],
) -> Result<Vec<Outcome>, SendError> {
    let to: Vec<String> = to.iter().map(|&a| a.to_owned()).collect();
    let stream = TcpStream::connect(addr).await.unwrap();
    send(
        stream,
        session,
        &Envelope {
            from: "bounce+1@acme.example",
            to: &to,
            message,
        },
    )
    .await
}

#[tokio::test]
async fn each_recipient_gets_its_own_answer() {
    let (addr, seen) = server(Script {
        offers: vec!["SIZE 1000000", "8BITMIME"],
        refuse: vec![("gone@outside.example", "550 5.1.1 No such user")],
        ..Script::default()
    })
    .await;
    let outcomes = send_to(
        addr,
        &session_with(Security::Opportunistic, None),
        &["grace@outside.example", "gone@outside.example"],
        b"Subject: Hi\r\n\r\n.hidden dot\r\nline\r\n",
    )
    .await
    .unwrap();
    assert!(matches!(&outcomes[0], Outcome::Sent(r) if r.code == 250));
    assert!(
        matches!(&outcomes[1], Outcome::Refused(r) if r.code == 550 && r.enhanced() == Some("5.1.1"))
    );
    let seen = seen.lock().unwrap();
    assert!(!seen.tls);
    assert!(
        seen.commands
            .contains(&"MAIL FROM:<bounce+1@acme.example> SIZE=34 BODY=8BITMIME".to_owned()),
        "{:?}",
        seen.commands
    );
    assert_eq!(
        seen.data,
        b"Subject: Hi\r\n\r\n..hidden dot\r\nline\r\n.\r\n"
    );
}

#[tokio::test]
async fn a_refusal_after_data_is_every_accepted_recipients() {
    let (addr, _) = server(Script {
        end: Some("451 4.3.0 Try later"),
        refuse: vec![("gone@outside.example", "550 5.1.1 No such user")],
        ..Script::default()
    })
    .await;
    let outcomes = send_to(
        addr,
        &session_with(Security::Opportunistic, None),
        &["grace@outside.example", "gone@outside.example"],
        b"Subject: Hi\r\n\r\nHello",
    )
    .await
    .unwrap();
    assert_eq!(outcomes[0].reply().code, 451);
    assert!(matches!(outcomes[0], Outcome::Refused(_)));
    assert_eq!(outcomes[1].reply().code, 550);
}

#[tokio::test]
async fn opportunistic_tls_takes_any_certificate() {
    let (server_tls, _) = tls_pair();
    let (addr, seen) = server(Script {
        offers: vec!["STARTTLS"],
        tls: Some(server_tls),
        ..Script::default()
    })
    .await;
    let outcomes = send_to(
        addr,
        &session_with(Security::Opportunistic, None),
        &["grace@outside.example"],
        b"Subject: Hi\r\n\r\nHello\r\n",
    )
    .await
    .unwrap();
    assert!(matches!(outcomes[0], Outcome::Sent(_)));
    assert!(seen.lock().unwrap().tls);
}

#[tokio::test]
async fn the_relay_needs_tls_with_a_certificate_that_checks_before_signing_in() {
    let (server_tls, client_tls) = tls_pair();
    let credentials = Credentials {
        username: "postmaster@acme.example".into(),
        password: "secret".into(),
    };
    let (addr, seen) = server(Script {
        offers: vec!["STARTTLS", "AUTH PLAIN LOGIN"],
        tls: Some(Arc::clone(&server_tls)),
        ..Script::default()
    })
    .await;
    let session = session_with(Security::Required(client_tls), Some(credentials.clone()));
    let outcomes = send_to(
        addr,
        &session,
        &["grace@outside.example"],
        b"Subject: x\r\n\r\ny\r\n",
    )
    .await
    .unwrap();
    assert!(matches!(outcomes[0], Outcome::Sent(_)));
    {
        let seen = seen.lock().unwrap();
        assert!(seen.tls);
        let auth = seen
            .commands
            .iter()
            .position(|c| c.starts_with("AUTH PLAIN"))
            .unwrap();
        let tls = seen.commands.iter().position(|c| c == "STARTTLS").unwrap();
        assert!(tls < auth);
    }

    // No STARTTLS: nothing is sent, and the password never leaves.
    let (addr, seen) = server(Script {
        offers: vec!["AUTH PLAIN"],
        ..Script::default()
    })
    .await;
    let (_, other_roots) = tls_pair();
    let session = session_with(Security::Required(other_roots), Some(credentials.clone()));
    let error = send_to(addr, &session, &["grace@outside.example"], b"x\r\n")
        .await
        .unwrap_err();
    assert!(matches!(error, SendError::Tls(_)), "{error}");
    assert!(error.is_temporary());
    assert!(
        !seen
            .lock()
            .unwrap()
            .commands
            .iter()
            .any(|c| c.starts_with("AUTH"))
    );

    // A certificate that does not check is refused.
    let (addr, seen) = server(Script {
        offers: vec!["STARTTLS", "AUTH PLAIN"],
        tls: Some(server_tls),
        ..Script::default()
    })
    .await;
    let (_, wrong_roots) = tls_pair();
    let session = session_with(Security::Required(wrong_roots), Some(credentials));
    let error = send_to(addr, &session, &["grace@outside.example"], b"x\r\n")
        .await
        .unwrap_err();
    assert!(matches!(error, SendError::Tls(_)), "{error}");
    assert!(
        !seen
            .lock()
            .unwrap()
            .commands
            .iter()
            .any(|c| c.starts_with("AUTH"))
    );
}

#[tokio::test]
async fn nothing_sent_before_the_handshake_is_read_as_if_it_came_over_tls() {
    let (server_tls, _) = tls_pair();
    let (addr, _) = server(Script {
        offers: vec!["STARTTLS"],
        tls: Some(server_tls),
        inject: b"250 2.0.0 Injected\r\n",
        ..Script::default()
    })
    .await;
    let error = send_to(
        addr,
        &session_with(Security::Opportunistic, None),
        &["grace@outside.example"],
        b"x\r\n",
    )
    .await
    .unwrap_err();
    assert!(matches!(error, SendError::Protocol), "{error}");
}

#[tokio::test]
async fn a_message_over_the_servers_size_is_not_sent() {
    let (addr, seen) = server(Script {
        offers: vec!["SIZE 10"],
        ..Script::default()
    })
    .await;
    let error = send_to(
        addr,
        &session_with(Security::Opportunistic, None),
        &["grace@outside.example"],
        b"Subject: longer than ten\r\n\r\n",
    )
    .await
    .unwrap_err();
    assert!(matches!(error, SendError::TooLarge(10)));
    assert!(!error.is_temporary());
    assert!(
        !seen
            .lock()
            .unwrap()
            .commands
            .iter()
            .any(|c| c.starts_with("MAIL"))
    );
}

#[test]
fn reply_lines_are_read_strictly() {
    assert_eq!(
        parse_reply_line(b"250-mx.example\r\n").unwrap(),
        ReplyLine {
            code: 250,
            more: true,
            text: "mx.example"
        }
    );
    assert_eq!(parse_reply_line(b"250").unwrap().text, "");
    assert!(!parse_reply_line(b"550 5.1.1 No").unwrap().more);
    for bad in [
        &b"25"[..],
        b"2500 x",
        b"abc x",
        b"199 x",
        b"600 x",
        b"250_x",
        b"250 a\rb",
        b"250 \xff",
    ] {
        assert!(parse_reply_line(bad).is_err(), "{bad:?}");
    }
    assert!(parse_reply_line(&[b'2'; MAX_REPLY_LINE + 1]).is_err());
}

#[test]
fn ehlo_offers_are_read() {
    let lines: Vec<String> = [
        "mx.example",
        "PIPELINING",
        "SIZE 52428800",
        "auth login plain",
        "STARTTLS",
        "SMTPUTF8",
    ]
    .iter()
    .map(|&l| l.to_owned())
    .collect();
    assert_eq!(
        Offers::read(&lines),
        Offers {
            starttls: true,
            auth_plain: true,
            size: Some(52_428_800),
            eight_bit: false,
            smtputf8: true
        }
    );
}

#[test]
fn enhanced_codes_are_found_only_where_they_are() {
    let reply = |text: &str| ServerReply {
        code: 550,
        text: text.into(),
    };
    assert_eq!(reply("5.1.1 No such user").enhanced(), Some("5.1.1"));
    assert_eq!(reply("5.7.26 Unauthenticated").enhanced(), Some("5.7.26"));
    for none in ["No such user", "5.1 x", "6.1.1 x", "5.1.1.1 x", "5.a.1 x"] {
        assert_eq!(reply(none).enhanced(), None, "{none}");
    }
}

#[test]
fn dots_are_doubled_and_lines_end_in_crlf() {
    assert_eq!(dot_stuffed(b"a\r\n.b\r\n"), b"a\r\n..b\r\n.\r\n");
    assert_eq!(
        dot_stuffed(b".start\nbare lf"),
        b"..start\r\nbare lf\r\n.\r\n"
    );
    assert_eq!(dot_stuffed(b""), b".\r\n");
}
