//! The help form's service, request by request (decision 0194): a real router, and a
//! stand-in for the support address's mail server that keeps what it is handed.
//!
//! A question asked on a page of the site is sent as mail, once. What is not the form, or
//! not a person, is turned away with a word the page has a sentence for. Each address has
//! its share, and so has everyone together; and mail that is not taken is said, and does
//! not count against the asker.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::similar_names,
    missing_docs,
    reason = "integration tests"
)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode};
use scribant_help::mail::MailConfig;
use scribant_help::service::{Config, Limits, router};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tower::ServiceExt as _;

const ORIGIN: &str = "https://site.example";
const PATH: &str = "/help/ask";

/// A stand-in for the support address's mail server: it takes every message, or while
/// `busy` asks for each to be sent later.
struct Sink {
    addr: SocketAddr,
    taken: Arc<Mutex<Vec<String>>>,
    busy: Arc<AtomicBool>,
}

async fn sink() -> Sink {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let taken = Arc::new(Mutex::new(Vec::new()));
    let busy = Arc::new(AtomicBool::new(false));
    let (kept, is_busy) = (Arc::clone(&taken), Arc::clone(&busy));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (kept, is_busy) = (Arc::clone(&kept), Arc::clone(&is_busy));
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                stream
                    .get_mut()
                    .write_all(b"220 sink ESMTP\r\n")
                    .await
                    .unwrap();
                let mut line = String::new();
                loop {
                    line.clear();
                    if stream.read_line(&mut line).await.unwrap() == 0 {
                        return;
                    }
                    let command = line.to_ascii_uppercase();
                    let reply: &[u8] = if command.starts_with("EHLO") {
                        b"250 sink\r\n"
                    } else if command.starts_with("MAIL") && is_busy.load(Ordering::SeqCst) {
                        b"451 4.3.0 Try again later\r\n"
                    } else if command.starts_with("DATA") {
                        stream.get_mut().write_all(b"354 Go on\r\n").await.unwrap();
                        let mut message = String::new();
                        loop {
                            line.clear();
                            stream.read_line(&mut line).await.unwrap();
                            if line == ".\r\n" {
                                break;
                            }
                            message.push_str(&line);
                        }
                        kept.lock().unwrap().push(message);
                        b"250 2.0.0 Taken\r\n"
                    } else if command.starts_with("QUIT") {
                        stream.get_mut().write_all(b"221 Bye\r\n").await.unwrap();
                        return;
                    } else {
                        b"250 OK\r\n"
                    };
                    stream.get_mut().write_all(reply).await.unwrap();
                }
            });
        }
    });
    Sink { addr, taken, busy }
}

fn config(sink: &Sink, limits: Limits) -> Config {
    Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        origin: ORIGIN.into(),
        path: PATH.into(),
        forwarded_for: true,
        mail: MailConfig {
            to: "help@acme.example".into(),
            from: "form@site.example".into(),
            from_name: "Website help form".into(),
            host: Some("127.0.0.1".into()),
            port: sink.addr.port(),
            dkim: None,
            nameservers: Vec::new(),
        },
        limits,
    }
}

/// No wait before sending, and room for a test's posts.
fn roomy() -> Limits {
    Limits {
        seconds_before_sending: 0,
        address_burst: 50,
        all_burst: 50,
        ..Limits::default()
    }
}

/// What a request was answered with: its status, its body, and `Retry-After` if it had one.
struct Answer {
    status: StatusCode,
    body: Value,
    retry_after: Option<String>,
    allowed: Option<String>,
}

async fn call(router: &Router, request: Request<Body>) -> Answer {
    let mut request = request;
    let peer: SocketAddr = "127.0.0.1:4000".parse().unwrap();
    request.extensions_mut().insert(ConnectInfo(peer));
    let response = router.clone().oneshot(request).await.unwrap();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .map(|v| v.to_str().unwrap().to_owned())
    };
    let (retry_after, allowed) = (header("retry-after"), header("access-control-allow-origin"));
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Answer {
        status,
        body,
        retry_after,
        allowed,
    }
}

/// The page is opened: its token.
async fn token(router: &Router) -> String {
    let request = Request::builder().uri(PATH).body(Body::empty()).unwrap();
    let answer = call(router, request).await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.allowed.as_deref(), Some(ORIGIN));
    answer.body["token"].as_str().unwrap().to_owned()
}

const BOUNDARY: &str = "----WebKitFormBoundary7MA4YWxk";

/// The form's fields as a browser posts them, with whatever `more` changes or adds, and a
/// file if one is given.
fn form(more: &[(&str, &str)], file: Option<(&str, &[u8])>) -> Vec<u8> {
    let mut fields = vec![
        ("name", "Kim Lee"),
        ("email", "kim@far.example"),
        ("about", "installing"),
        ("message", "It stops at step 3.\r\nWhat do I change?"),
        ("version", "0.4.0"),
        ("website", ""),
    ];
    for (name, value) in more {
        fields.retain(|(n, _)| n != name);
        fields.push((name, value));
    }
    let mut parts: Vec<(&str, Option<&str>, &[u8])> = fields
        .iter()
        .map(|(name, value)| (*name, None, value.as_bytes()))
        .collect();
    let (file_name, content) = file.unwrap_or(("", b""));
    parts.push(("file", Some(file_name), content));
    scribant_help::question::written(BOUNDARY, &parts)
}

fn post(token: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(Method::POST)
        .uri(format!("{PATH}?token={token}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
}

/// Posts the form from a page of the site, at `from`.
async fn ask(router: &Router, token: &str, body: Vec<u8>, from: &str) -> Answer {
    let request = post(token)
        .header("origin", ORIGIN)
        .header("x-forwarded-for", from)
        .body(Body::from(body))
        .unwrap();
    call(router, request).await
}

#[tokio::test]
async fn a_question_is_sent_as_mail_once() {
    let sink = sink().await;
    let router = router(&config(&sink, roomy())).unwrap();
    let token = token(&router).await;
    let log = "scribant  | listening on 0.0.0.0:443\n";
    let body = form(&[], Some(("server.log", log.as_bytes())));
    let answer = ask(&router, &token, body.clone(), "203.0.113.9").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.body, json!({ "sent": true }));
    assert_eq!(answer.allowed.as_deref(), Some(ORIGIN));

    let taken = sink.taken.lock().unwrap().clone();
    assert_eq!(taken.len(), 1);
    let read = scribant_smtp::message::read(taken[0].as_bytes()).unwrap();
    assert_eq!(read.from.unwrap().address, "form@site.example");
    assert_eq!(read.to[0].address, "help@acme.example");
    assert_eq!(read.reply_to[0].address, "kim@far.example");
    assert_eq!(read.reply_to[0].name.as_deref(), Some("Kim Lee"));
    assert_eq!(read.subject, "Installing: It stops at step 3.");
    assert!(
        read.text
            .starts_with("It stops at step 3.\nWhat do I change?"),
        "{}",
        read.text
    );
    assert!(read.text.contains("Server version: 0.4.0"), "{}", read.text);
    assert_eq!(read.attachments.len(), 1);
    assert_eq!(read.attachments[0].name, "server.log");
    assert_eq!(read.attachments[0].content, log.as_bytes());

    // The same post again, as a program replays it or a person presses twice.
    let again = ask(&router, &token, body, "203.0.113.9").await;
    assert_eq!(again.status, StatusCode::BAD_REQUEST);
    assert_eq!(again.body, json!({ "sent": false, "reason": "expired" }));
    assert_eq!(sink.taken.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn what_is_not_the_form_or_not_a_person_is_turned_away() {
    let sink = sink().await;
    let router = router(&config(&sink, roomy())).unwrap();
    let token = token(&router).await;
    let refused = |answer: &Answer| {
        (
            answer.status,
            answer.body["reason"].as_str().map(str::to_owned),
        )
    };

    // Another site's page, and a program that names no page.
    let elsewhere = post(&token)
        .header("origin", "https://elsewhere.example")
        .body(Body::from(form(&[], None)))
        .unwrap();
    assert_eq!(
        refused(&call(&router, elsewhere).await),
        (StatusCode::FORBIDDEN, Some("origin".into()))
    );
    let nameless = post(&token).body(Body::from(form(&[], None))).unwrap();
    assert_eq!(call(&router, nameless).await.status, StatusCode::FORBIDDEN);
    // Not a form's post.
    let plain = Request::builder()
        .method(Method::POST)
        .uri(format!("{PATH}?token={token}"))
        .header("origin", ORIGIN)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from("name=Kim"))
        .unwrap();
    assert_eq!(
        refused(&call(&router, plain).await),
        (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Some("unreadable".into())
        )
    );
    let damaged = ask(&router, &token, b"--nothing".to_vec(), "203.0.113.9").await;
    assert_eq!(
        refused(&damaged),
        (StatusCode::BAD_REQUEST, Some("unreadable".into()))
    );

    // No token, and one nobody gave: known before the body is read.
    let none = ask(&router, "", form(&[], None), "203.0.113.9").await;
    assert_eq!(
        refused(&none),
        (StatusCode::BAD_REQUEST, Some("expired".into()))
    );
    let made_up = ask(&router, &"A".repeat(70), form(&[], None), "203.0.113.9").await;
    assert_eq!(
        refused(&made_up),
        (StatusCode::BAD_REQUEST, Some("expired".into()))
    );

    // The field no person sees, filled in: told it was sent, and nothing is.
    let trap = ask(
        &router,
        &token,
        form(&[("website", "https://spam.example")], None),
        "203.0.113.9",
    )
    .await;
    assert_eq!(
        (trap.status, &trap.body),
        (StatusCode::OK, &json!({ "sent": true }))
    );

    // Not a question: the page is told the field.
    let bad = ask(
        &router,
        &token,
        form(&[("email", "kim at far")], None),
        "203.0.113.9",
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        bad.body,
        json!({ "sent": false, "reason": "email", "field": "email" })
    );
    let short = ask(
        &router,
        &token,
        form(&[("message", "Help")], None),
        "203.0.113.9",
    )
    .await;
    assert_eq!(
        short.body,
        json!({ "sent": false, "reason": "too_short", "field": "message" })
    );
    let links = "See http://a.example http://b.example http://c.example";
    let spam = ask(
        &router,
        &token,
        form(&[("message", links)], None),
        "203.0.113.9",
    )
    .await;
    assert_eq!(spam.body["reason"], "links");

    // A file that is neither a picture nor a text, and one too large to read.
    let program = ask(
        &router,
        &token,
        form(&[], Some(("run.exe", b"MZ\x90\0\xff\xfe"))),
        "203.0.113.9",
    )
    .await;
    assert_eq!(
        program.body,
        json!({ "sent": false, "reason": "file_kind", "field": "file" })
    );
    let huge = vec![b'a'; scribant_help::question::MAX_BODY + 1];
    let huge = ask(
        &router,
        &token,
        form(&[], Some(("big.log", &huge))),
        "203.0.113.9",
    )
    .await;
    assert_eq!(huge.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        huge.body,
        json!({ "sent": false, "reason": "file_size", "field": "file" })
    );

    // None of it was mail, and none of it used the token up.
    assert!(sink.taken.lock().unwrap().is_empty());
    assert_eq!(
        ask(&router, &token, form(&[], None), "203.0.113.9")
            .await
            .status,
        StatusCode::OK
    );

    // Sooner than a person writes anything.
    let patient = self::router(&config(
        &sink,
        Limits {
            seconds_before_sending: 60,
            ..roomy()
        },
    ))
    .unwrap();
    let token = self::token(&patient).await;
    let soon = ask(&patient, &token, form(&[], None), "203.0.113.9").await;
    assert_eq!(
        refused(&soon),
        (StatusCode::BAD_REQUEST, Some("too_soon".into()))
    );
    assert_eq!(sink.taken.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn each_address_has_its_share_and_so_has_everyone() {
    let sink = sink().await;
    let limits = Limits {
        seconds_before_sending: 0,
        address_burst: 2,
        address_per_hour: 2,
        all_burst: 3,
        all_per_hour: 3,
        tokens_burst: 6,
        tokens_per_hour: 6,
    };
    let router = router(&config(&sink, limits)).unwrap();
    let send = async |from: &str| {
        let token = token(&router).await;
        ask(&router, &token, form(&[], None), from).await
    };
    assert_eq!(send("203.0.113.9").await.status, StatusCode::OK);
    assert_eq!(send("203.0.113.9").await.status, StatusCode::OK);
    // One address's share is used up; another's is not. The web server in front adds the
    // last address, whatever the sender wrote before it.
    let third = send("203.0.113.9").await;
    assert_eq!(third.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(third.body, json!({ "sent": false, "reason": "too_often" }));
    assert!(third.retry_after.unwrap().parse::<u64>().unwrap() > 0);
    assert_eq!(
        send("198.51.100.1, 203.0.113.9").await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        send("203.0.113.9, 198.51.100.1").await.status,
        StatusCode::OK
    );
    // Everyone's share is used up, whoever asks next.
    assert_eq!(
        send("198.51.100.2").await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(sink.taken.lock().unwrap().len(), 3);
    // And one address is given only so many tokens: six were, above.
    let request = Request::builder().uri(PATH).body(Body::empty()).unwrap();
    assert_eq!(
        call(&router, request).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn mail_that_is_not_taken_is_said_and_does_not_count() {
    let sink = sink().await;
    let limits = Limits {
        seconds_before_sending: 0,
        address_burst: 1,
        address_per_hour: 0,
        all_burst: 1,
        all_per_hour: 0,
        ..Limits::default()
    };
    let router = router(&config(&sink, limits)).unwrap();
    sink.busy.store(true, Ordering::SeqCst);
    let first = token(&router).await;
    let later = ask(&router, &first, form(&[], None), "203.0.113.9").await;
    assert_eq!(later.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(later.body, json!({ "sent": false, "reason": "later" }));
    assert!(sink.taken.lock().unwrap().is_empty());
    // The asker tries again, with the page's new token, and the one share is still theirs.
    sink.busy.store(false, Ordering::SeqCst);
    let second = token(&router).await;
    assert_eq!(
        ask(&router, &second, form(&[], None), "203.0.113.9")
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(sink.taken.lock().unwrap().len(), 1);
}

#[test]
fn settings_that_cannot_be_used_stop_the_service_from_starting() {
    let sink = Sink {
        addr: "127.0.0.1:25".parse().unwrap(),
        taken: Arc::default(),
        busy: Arc::default(),
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _guard = runtime.enter();
    for origin in ["site.example", "https://site.example/help", ""] {
        let mut config = config(&sink, roomy());
        config.origin = origin.into();
        assert!(router(&config).is_err(), "{origin}");
    }
    let mut config = config(&sink, roomy());
    config.path = "help/ask".into();
    assert!(router(&config).is_err());
    // A site named with a slash after it is the site all the same.
    let mut config = self::config(&sink, roomy());
    config.origin = format!("{ORIGIN}/");
    assert!(router(&config).is_ok());
}
