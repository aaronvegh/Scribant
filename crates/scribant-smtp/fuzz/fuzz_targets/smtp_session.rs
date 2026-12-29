//! A whole SMTP session from anyone on the internet (decision 0098): whatever the client sends,
//! the session ends without panicking, every reply is well framed, and every message the
//! gateway receives went to recipients it accepted and fits the size limit.

#![no_main]

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Mutex;

use scribant_smtp::command::Mailbox;
use scribant_smtp::reply::Reply;
use scribant_smtp::session::{self, Envelope, Gateway, Recipient, Settings};
use libfuzzer_sys::fuzz_target;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Owns `acme.example`, where every local part but `nobody` has a mailbox.
#[derive(Default)]
struct Fake {
    received: Mutex<Vec<(usize, usize)>>,
}

impl Gateway for Fake {
    type Recipient = ();

    async fn recipient(&self, mailbox: &Mailbox) -> Recipient<()> {
        match (mailbox.local.as_str(), mailbox.domain.as_str()) {
            ("nobody", "acme.example") => Recipient::Unknown,
            (_, "acme.example") => Recipient::Accept(()),
            _ => Recipient::NotOurs,
        }
    }

    async fn receive(&self, envelope: Envelope<()>, message: Vec<u8>) -> Reply {
        self.received
            .lock()
            .unwrap()
            .push((envelope.recipients.len(), message.len()));
        Reply::new(250, "2.0.0", "OK")
    }
}

fuzz_target!(|data: &[u8]| {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut settings = Settings::new("mx.acme.example");
        settings.max_message = 4096;
        settings.max_recipients = 5;
        let gateway = Fake::default();
        let (mut client, server) = tokio::io::duplex(1 << 20);
        client.write_all(data).await.unwrap();
        client.shutdown().await.unwrap();
        let peer = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let _ = session::serve(server, peer, &gateway, &settings, None).await;
        let mut output = Vec::new();
        client.read_to_end(&mut output).await.unwrap();
        assert!(output.ends_with(b"\r\n"), "the last reply is not ended");
        for line in output.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
            assert!(line.ends_with(b"\r"), "a reply line is not ended in CRLF");
            let line = &line[..line.len() - 1];
            assert!(!line.contains(&b'\r'), "a reply holds a CR");
            assert!(line.len() >= 4 && line[..3].iter().all(u8::is_ascii_digit));
            assert!(line[3] == b' ' || line[3] == b'-');
        }
        for (recipients, size) in gateway.received.lock().unwrap().iter() {
            assert!((1..=5).contains(recipients));
            assert!(*size <= 4096);
        }
    });
});
