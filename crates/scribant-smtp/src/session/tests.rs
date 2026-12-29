use std::sync::Mutex;

use tokio::io::{AsyncReadExt, DuplexStream};

use super::*;

/// A gateway that owns `acme.example`, where only `help` and `ada` have mailboxes.
#[derive(Default)]
struct Fake {
    received: Mutex<Vec<(Envelope<String>, Vec<u8>)>>,
}

impl Gateway for Fake {
    type Recipient = String;

    async fn recipient(&self, mailbox: &Mailbox) -> Recipient<String> {
        // Local parts on the org's own domains are matched in any case, as the store does.
        match (
            mailbox.local.to_lowercase().as_str(),
            mailbox.domain.as_str(),
        ) {
            ("help" | "ada", "acme.example") => Recipient::Accept(mailbox.to_string()),
            ("busy", "acme.example") => Recipient::TryLater,
            (_, "acme.example") => Recipient::Unknown,
            _ => Recipient::NotOurs,
        }
    }

    async fn receive(&self, envelope: Envelope<String>, message: Vec<u8>) -> Reply {
        if message.windows(7).any(|w| w == b"refuse!") {
            return Reply::new(554, "5.7.1", "Refused");
        }
        self.received.lock().unwrap().push((envelope, message));
        Reply::new(250, "2.0.0", "Stored")
    }
}

fn settings() -> Settings {
    let mut settings = Settings::new("mx.acme.example");
    settings.max_message = 1000;
    settings.max_recipients = 3;
    settings
}

const PEER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 7));

/// Sends `script` all at once, as a pipelining client may, and returns every reply line.
async fn run(
    script: &[u8],
    gateway: &Fake,
    settings: &Settings,
) -> (Vec<String>, Result<(), SessionError>) {
    let (mut client, server) = tokio::io::duplex(1 << 20);
    client.write_all(script).await.unwrap();
    client.shutdown().await.unwrap();
    let result = serve(server, PEER, gateway, settings, None).await;
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    (output.lines().map(str::to_owned).collect(), result)
}

fn codes(lines: &[String]) -> Vec<&str> {
    lines.iter().map(|l| &l[..4]).collect()
}

#[tokio::test]
async fn a_message_to_known_recipients_is_received_with_dots_unstuffed() {
    let gateway = Fake::default();
    let script = b"EHLO client.example\r\n\
        MAIL FROM:<grace@outside.example> SIZE=100\r\n\
        RCPT TO:<help@acme.example>\r\n\
        RCPT TO:<nobody@acme.example>\r\n\
        RCPT TO:<someone@elsewhere.example>\r\n\
        RCPT TO:<Ada@ACME.example>\r\n\
        DATA\r\n\
        Subject: hi\r\n\
        \r\n\
        ..a line that began with a dot\r\n\
        .\r\n\
        QUIT\r\n";
    let (lines, result) = run(script, &gateway, &settings()).await;
    result.unwrap();
    assert_eq!(lines[0], "220 mx.acme.example ESMTP Scribant");
    let after_ehlo: Vec<&str> = codes(&lines)
        .into_iter()
        .skip_while(|c| *c != "250 ")
        .skip(1)
        .collect();
    assert_eq!(
        after_ehlo,
        [
            "250 ", "250 ", "550 ", "550 ", "250 ", "354 ", "250 ", "221 "
        ]
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "550 5.1.1 No such recipient here")
    );
    assert!(lines.iter().any(|l| l == "550 5.7.1 Relaying denied"));
    let received = gateway.received.lock().unwrap();
    let (envelope, message) = &received[0];
    assert_eq!(
        envelope.recipients,
        ["help@acme.example", "Ada@acme.example"]
    );
    assert_eq!(envelope.helo, "client.example");
    assert_eq!(
        envelope.from.as_ref().map(ToString::to_string).as_deref(),
        Some("grace@outside.example")
    );
    assert!(!envelope.tls);
    assert_eq!(
        message,
        b"Subject: hi\r\n\r\n.a line that began with a dot\r\n"
    );
}

#[tokio::test]
async fn ehlo_offers_starttls_only_when_it_can() {
    let gateway = Fake::default();
    let (lines, _) = run(b"EHLO c\r\nQUIT\r\n", &gateway, &settings()).await;
    assert!(lines.iter().any(|l| l == "250-SIZE 1000"));
    assert!(!lines.iter().any(|l| l.contains("STARTTLS")));
    let (lines, _) = run(b"EHLO c\r\nSTARTTLS\r\nQUIT\r\n", &gateway, &settings()).await;
    assert!(lines.iter().any(|l| l == "454 4.7.0 TLS not available"));
}

#[tokio::test]
async fn commands_out_of_order_are_refused() {
    let gateway = Fake::default();
    let script = b"MAIL FROM:<a@b.example>\r\n\
        HELO c\r\n\
        RCPT TO:<help@acme.example>\r\n\
        DATA\r\n\
        MAIL FROM:<a@b.example>\r\n\
        MAIL FROM:<a@b.example>\r\n\
        DATA\r\n\
        RSET\r\n\
        RCPT TO:<help@acme.example>\r\n\
        QUIT\r\n";
    let (lines, result) = run(script, &gateway, &settings()).await;
    result.unwrap();
    assert_eq!(
        codes(&lines),
        [
            "220 ", "503 ", "250 ", "503 ", "503 ", "250 ", "503 ", "554 ", "250 ", "503 ", "221 "
        ]
    );
    assert!(gateway.received.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_message_too_big_is_refused_and_the_session_goes_on() {
    let gateway = Fake::default();
    let mut script =
        b"EHLO c\r\nMAIL FROM:<a@b.example>\r\nRCPT TO:<help@acme.example>\r\nDATA\r\n".to_vec();
    for _ in 0..30 {
        script.extend_from_slice(&[b'x'; 50]);
        script.extend_from_slice(b"\r\n");
    }
    script.extend_from_slice(b".\r\nMAIL FROM:<a@b.example> SIZE=5000\r\nMAIL FROM:<a@b.example>\r\nRCPT TO:<help@acme.example>\r\nDATA\r\nsmall\r\n.\r\nQUIT\r\n");
    let (lines, result) = run(&script, &gateway, &settings()).await;
    result.unwrap();
    assert!(lines.iter().any(|l| l == "552 5.3.4 Message too big"));
    assert_eq!(lines.iter().filter(|l| l.starts_with("552 ")).count(), 2);
    assert_eq!(gateway.received.lock().unwrap()[0].1, b"small\r\n");
}

#[tokio::test]
async fn a_gateways_refusal_is_the_clients_answer() {
    let gateway = Fake::default();
    let script = b"HELO c\r\nMAIL FROM:<>\r\nRCPT TO:<help@acme.example>\r\nRCPT TO:<busy@acme.example>\r\nDATA\r\nrefuse!\r\n.\r\nQUIT\r\n";
    let (lines, _) = run(script, &gateway, &settings()).await;
    assert!(
        lines
            .iter()
            .any(|l| l == "451 4.3.0 Temporary failure, try again later")
    );
    assert!(lines.iter().any(|l| l == "554 5.7.1 Refused"));
    assert!(gateway.received.lock().unwrap().is_empty());
}

#[tokio::test]
async fn recipients_are_limited() {
    let gateway = Fake::default();
    let script = b"HELO c\r\nMAIL FROM:<a@b.example>\r\n\
        RCPT TO:<help@acme.example>\r\nRCPT TO:<help@acme.example>\r\nRCPT TO:<help@acme.example>\r\n\
        RCPT TO:<help@acme.example>\r\nQUIT\r\n";
    let (lines, _) = run(script, &gateway, &settings()).await;
    assert!(lines.iter().any(|l| l == "452 4.5.3 Too many recipients"));
}

#[tokio::test]
async fn a_bare_lf_ends_the_session() {
    let gateway = Fake::default();
    let script = b"HELO c\r\nMAIL FROM:<a@b.example>\r\nRCPT TO:<help@acme.example>\r\nDATA\r\nSubject: x\n.\nMAIL FROM:<a@b.example>\r\n";
    let (lines, result) = run(script, &gateway, &settings()).await;
    assert!(matches!(result, Err(SessionError::BareLf)));
    assert_eq!(
        lines.last().map(String::as_str),
        Some("521 5.5.2 Bare <LF> received")
    );
    assert!(gateway.received.lock().unwrap().is_empty());
}

#[tokio::test]
async fn too_many_errors_close_the_session() {
    let gateway = Fake::default();
    let script = b"NONSENSE\r\n".repeat(20);
    let (lines, result) = run(&script, &gateway, &settings()).await;
    assert!(matches!(result, Err(SessionError::TooManyErrors)));
    assert_eq!(lines.iter().filter(|l| l.starts_with("500 ")).count(), 10);
    assert_eq!(lines.last().map(|l| &l[..4]), Some("421 "));
}

#[tokio::test]
async fn a_client_that_says_nothing_is_timed_out() {
    let gateway = Fake::default();
    let mut settings = settings();
    settings.command_timeout = Duration::from_millis(50);
    let (_client, server) = tokio::io::duplex(1024);
    let result = serve(server, PEER, &gateway, &settings, None).await;
    assert!(matches!(result, Err(SessionError::TimedOut)));
}

/// A TLS server configuration for `mx.acme.example`, and a client that trusts it.
fn tls_pair() -> (Arc<rustls::ServerConfig>, tokio_rustls::TlsConnector) {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let certified = rcgen::generate_simple_self_signed(vec!["mx.acme.example".into()]).unwrap();
    let cert = certified.cert.der().clone();
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(certified.signing_key.serialize_der().into());
    let server = rustls::ServerConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.clone()], key)
        .unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert).unwrap();
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    (
        Arc::new(server),
        tokio_rustls::TlsConnector::from(Arc::new(client)),
    )
}

async fn read_reply(stream: &mut (impl AsyncRead + Unpin)) -> Vec<String> {
    let mut lines = Lines::new(stream);
    let mut out = Vec::new();
    loop {
        let line = String::from_utf8(lines.next(1000).await.unwrap()).unwrap();
        let last = line.as_bytes().get(3) == Some(&b' ');
        out.push(line);
        if last {
            return out;
        }
    }
}

async fn send(stream: &mut (impl AsyncWrite + Unpin), line: &str) {
    stream
        .write_all(format!("{line}\r\n").as_bytes())
        .await
        .unwrap();
}

#[tokio::test]
async fn starttls_upgrades_the_session_and_forgets_what_came_before() {
    let gateway = Arc::new(Fake::default());
    let (server_config, connector) = tls_pair();
    let (mut client, server) = tokio::io::duplex(1 << 16);
    let serving = {
        let gateway = Arc::clone(&gateway);
        tokio::spawn(async move {
            serve(server, PEER, &*gateway, &settings(), Some(server_config)).await
        })
    };
    read_reply(&mut client).await;
    send(&mut client, "EHLO c").await;
    assert!(
        read_reply(&mut client)
            .await
            .iter()
            .any(|l| l == "250 STARTTLS")
    );
    send(&mut client, "STARTTLS").await;
    assert_eq!(
        read_reply(&mut client).await,
        ["220 2.0.0 Ready to start TLS"]
    );
    let name = rustls::pki_types::ServerName::try_from("mx.acme.example").unwrap();
    let mut tls: tokio_rustls::client::TlsStream<DuplexStream> =
        connector.connect(name, client).await.unwrap();
    // The greeting is not repeated, and EHLO must be sent again (RFC 3207 4.2).
    send(&mut tls, "MAIL FROM:<a@b.example>").await;
    assert_eq!(
        read_reply(&mut tls).await,
        ["503 5.5.1 Send EHLO or HELO first"]
    );
    send(&mut tls, "EHLO c").await;
    let ehlo = read_reply(&mut tls).await;
    assert!(!ehlo.iter().any(|l| l.contains("STARTTLS")));
    send(&mut tls, "STARTTLS").await;
    assert_eq!(read_reply(&mut tls).await, ["503 5.5.1 TLS already active"]);
    for line in [
        "MAIL FROM:<a@b.example>",
        "RCPT TO:<help@acme.example>",
        "DATA",
    ] {
        send(&mut tls, line).await;
        read_reply(&mut tls).await;
    }
    send(&mut tls, "secret\r\n.").await;
    assert_eq!(read_reply(&mut tls).await, ["250 2.0.0 Stored"]);
    send(&mut tls, "QUIT").await;
    read_reply(&mut tls).await;
    serving.await.unwrap().unwrap();
    assert!(gateway.received.lock().unwrap()[0].0.tls);
}

#[tokio::test]
async fn commands_pipelined_after_starttls_are_refused() {
    let gateway = Fake::default();
    let (server_config, _) = tls_pair();
    let (mut client, server) = tokio::io::duplex(1 << 16);
    client
        .write_all(b"EHLO c\r\nSTARTTLS\r\nMAIL FROM:<forged@acme.example>\r\n")
        .await
        .unwrap();
    let result = serve(server, PEER, &gateway, &settings(), Some(server_config)).await;
    assert!(matches!(result, Err(SessionError::PipelinedAfterStartTls)));
    drop(client.shutdown().await);
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    assert!(output.ends_with(
        "554 5.5.1 Commands sent after STARTTLS before the TLS handshake are refused\r\n"
    ));
}
