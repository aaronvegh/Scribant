//! The server never runs out of file descriptors (decision 0081): a connection that sends no
//! request, or sits idle, is closed, and beyond `max_connections` new ones wait until one
//! closes.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "integration tests")]

mod common;

use std::time::{Duration, Instant};

use common::{Mode, world_with};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Reads until the server closes the connection, or `within` passes.
async fn closed_within(tcp: &mut TcpStream, within: Duration) -> bool {
    let mut buf = [0u8; 1024];
    tokio::time::timeout(within, async {
        loop {
            match tcp.read(&mut buf).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
        }
    })
    .await
    .is_ok()
}

/// Asks for `/healthz`; the response's first line, if one comes within `within`.
async fn health(tcp: &mut TcpStream, within: Duration) -> Option<String> {
    tcp.write_all(b"GET /healthz HTTP/1.1\r\nHost: test\r\n\r\n")
        .await
        .unwrap();
    let mut buf = [0u8; 1024];
    let n = tokio::time::timeout(within, tcp.read(&mut buf))
        .await
        .ok()?
        .ok()?;
    String::from_utf8_lossy(&buf[..n])
        .lines()
        .next()
        .map(str::to_owned)
}

#[tokio::test]
async fn a_connection_that_sends_nothing_or_goes_idle_is_closed() {
    let w = world_with(Mode::Proxy, |c| c.header_timeout_secs = 1).await;

    let started = Instant::now();
    let mut silent = TcpStream::connect(w.addr()).await.unwrap();
    assert!(closed_within(&mut silent, Duration::from_secs(5)).await);
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "closed too soon"
    );

    // One that asked and was answered is closed once it sits idle as long.
    let mut idle = TcpStream::connect(w.addr()).await.unwrap();
    assert_eq!(
        health(&mut idle, Duration::from_secs(5)).await.as_deref(),
        Some("HTTP/1.1 200 OK")
    );
    assert!(closed_within(&mut idle, Duration::from_secs(5)).await);
}

#[tokio::test]
async fn beyond_the_limit_a_connection_waits_until_one_closes() {
    let w = world_with(Mode::Proxy, |c| {
        c.max_connections = 2;
        c.header_timeout_secs = 60;
    })
    .await;

    let mut first = TcpStream::connect(w.addr()).await.unwrap();
    let mut second = TcpStream::connect(w.addr()).await.unwrap();
    assert!(health(&mut first, Duration::from_secs(5)).await.is_some());
    assert!(health(&mut second, Duration::from_secs(5)).await.is_some());

    // The kernel takes the third, but the server does not serve it while two are open.
    let mut third = TcpStream::connect(w.addr()).await.unwrap();
    assert_eq!(health(&mut third, Duration::from_secs(1)).await, None);

    // Once one closes, the third is served.
    drop(first);
    let mut answer = [0u8; 64];
    let n = tokio::time::timeout(Duration::from_secs(5), third.read(&mut answer))
        .await
        .expect("the third connection was served once one closed")
        .unwrap();
    assert!(String::from_utf8_lossy(&answer[..n]).starts_with("HTTP/1.1 200 OK"));
    drop(second);
}
