//! `scribant probe`: holds a port for a moment, for the installer to try (decision 0188).
//!
//! The installer starts a container of the server's image that publishes the port the server
//! will listen on. Docker refuses if the port is another's. This command, in that container,
//! says a token to whoever connects; the installer connects through the server's name and
//! looks for it. So it knows the port is free, and whether the name reaches this machine.

use std::io::Read as _;
use std::net::{TcpStream, ToSocketAddrs as _};
use std::time::Duration;

use tokio::io::AsyncWriteExt as _;

/// The port the probe listens on in its container, as the server does in its own.
pub(crate) const PORT: u16 = 8443;

/// How long the probe stays: the installer stops it sooner.
const STAYS: Duration = Duration::from_mins(1);

/// How long the installer waits for a connection through the name, and for the token.
const WAITS: Duration = Duration::from_secs(5);

/// Says `token` to each connection, for a minute.
///
/// # Errors
/// If the port cannot be listened on.
pub(crate) async fn serve(token: &str) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", PORT)).await?;
    let line = format!("{token}\n");
    let _ = tokio::time::timeout(STAYS, async {
        loop {
            if let Ok((mut stream, _)) = listener.accept().await {
                let _ = stream.write_all(line.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        }
    })
    .await;
    Ok(())
}

/// Connects to `name` on `port` and looks for `token`.
///
/// # Errors
/// Why the token did not come back: the name has no address, nothing answered, or what
/// answered was not the probe.
pub(crate) fn ask(name: &str, port: u16, token: &str) -> Result<(), String> {
    let addresses: Vec<_> = (name, port)
        .to_socket_addrs()
        .map_err(|_| format!("{name} has no address"))?
        .collect();
    let mut last = format!("{name} has no address");
    for address in addresses {
        let stream = match TcpStream::connect_timeout(&address, WAITS) {
            Ok(stream) => stream,
            Err(e) => {
                last = format!("{}: {e}", address.ip());
                continue;
            }
        };
        let _ = stream.set_read_timeout(Some(WAITS));
        // The token and its line ending, and no more, whatever answers.
        let mut said = Vec::new();
        let _ = stream
            .take(u64::try_from(token.len() + 1).unwrap_or(u64::MAX))
            .read_to_end(&mut said);
        if said.strip_suffix(b"\n") == Some(token.as_bytes()) {
            return Ok(());
        }
        last = format!("something else answers at {}", address.ip());
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use std::io::Write as _;

    use super::*;

    /// Something that listens on a free port and says `words` once.
    fn says(words: &'static [u8]) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.write_all(words);
            }
        });
        port
    }

    #[test]
    fn the_token_is_looked_for_and_nothing_else_will_do() {
        assert_eq!(ask("127.0.0.1", says(b"abc123\n"), "abc123"), Ok(()));
        let other = ask("127.0.0.1", says(b"HTTP/1.1 400 Bad Request\r\n"), "abc123");
        assert_eq!(other, Err("something else answers at 127.0.0.1".into()));
        let free = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert!(ask("127.0.0.1", free, "abc123").is_err());
    }
}
