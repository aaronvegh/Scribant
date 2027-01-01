//! The desk and its places, with a real PostgreSQL: a visitor gets a place, which runs its
//! server and is passed on to only while it is theirs; ended, by them, by its time or by its
//! size, everything in it is gone and another org is built. The kept places are for the
//! review key. A desk started again goes on with the demos there are.
//!
//! The fixture's command and the server are stand-ins here: a script that prints what the
//! command prints, and one that echoes. The Compose package's test runs the real ones.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use scribant_demo::places::Desk;
use scribant_demo::settings::{Limits, Settings};
use scribant_demo::{place, relay, web};
use scribant_model::EnrolmentLink;
use serde_json::Value;
use testcontainers::runners::AsyncRunner as _;
use testcontainers::{ContainerAsync, ImageExt as _};
use testcontainers_modules::postgres::Postgres;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

const SITE: &str = "https://site.example";
const REVIEW: &str = "a-review-key-long-enough";

/// Prints what `scribant fixtures` prints of the org it builds, another code each time, and
/// leaves a file where the server keeps its files.
const FIXTURE: &str = r#"#!/bin/sh
set -eu
config=$3
place=$(dirname "$(dirname "$config")")
count="$(dirname "$place")/built"
echo x >> "$count"
n=$(wc -l < "$count" | tr -d ' ')
[ -f "$place/config/passphrase" ] && [ -f "$place/data/master.key" ]
[ ! -e "$place/data/files" ]
mkdir "$place/data/files" && echo "org $n" > "$place/data/files/org"
echo "host: demo.example"
echo "signing key fingerprint: 4da0 0ec6 79de 0436 528d 05f8 734b fc0c 5abf b9ab 4f00 d909 740d 39e8 b5e9 ca35"
printf 'owner (Ada) enrolment code: 7K3QD-M0XWE-4RT9B-HZ%03d\n' "$n"
"#;

/// Answers what it is sent, at the address its settings name.
const SERVER: &str = r#"#!/usr/bin/env python3
import re, socketserver, sys
port = int(re.search(r'files_dir = ".*/(\d)/data/files"', open(sys.argv[2]).read()).group(1))
class Echo(socketserver.BaseRequestHandler):
    def handle(self):
        while data := self.request.recv(1024):
            self.request.sendall(data)
socketserver.ThreadingTCPServer.allow_reuse_address = True
socketserver.ThreadingTCPServer.daemon_threads = True
socketserver.ThreadingTCPServer(("127.0.0.1", int("BASE" + str(port))), Echo).serve_forever()
"#;

struct Bench {
    _postgres: ContainerAsync<Postgres>,
    root: PathBuf,
    settings: Settings,
    admin: String,
}

fn script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A port of whose tens, with each place's number after them, nothing has any, at any of this
/// machine's addresses. They are below 32768, from where Linux gives ports to connections
/// going out: one of another process's could take a port between this and its use.
fn free_tens(from: u16) -> u16 {
    (from..from + 300)
        .find(|tens| {
            (0..10).all(|n| std::net::TcpListener::bind(("0.0.0.0", tens * 10 + n)).is_ok())
        })
        .unwrap()
}

impl Bench {
    async fn new(name: &str, tens: u16, change: impl FnOnce(&mut Settings)) -> Self {
        let postgres = Postgres::default()
            .with_tag("18-alpine")
            .start()
            .await
            .expect("starting PostgreSQL in Docker");
        let port = postgres.get_host_port_ipv4(5432).await.unwrap();
        let root =
            std::env::temp_dir().join(format!("scribant-demo-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let (base, first) = (free_tens(tens), free_tens(tens + 350));
        script(&root.join("fixture"), FIXTURE);
        script(
            &root.join("server"),
            &SERVER.replace("BASE", &base.to_string()),
        );
        for (file, text) in [
            ("password", "postgres"),
            ("review", REVIEW),
            ("cert.pem", "a certificate"),
            ("key.pem", "its key"),
        ] {
            std::fs::write(root.join(file), text).unwrap();
        }
        let mut settings: Settings = toml::from_str(&format!(
            r#"
            listen = "127.0.0.1:0"
            origin = "{SITE}"
            host = "demo.example"
            first_port = {}
            places = 3
            reserved = 1
            review_key_file = "{root}/review"
            dir = "{root}/places"
            place = "127.0.0.1:{base}{{n}}"
            database = "localhost:{port}"
            database_password_file = "{root}/password"
            org_name = "Foundation Inc."
            owner_name = "Ada"
            scribant = "{root}/fixture"
            [tls]
            mode = "builtin"
            cert = "{root}/cert.pem"
            key = "{root}/key.pem"
            "#,
            first * 10 + 1,
            root = root.display(),
        ))
        .unwrap();
        change(&mut settings);
        Self {
            _postgres: postgres,
            admin: format!("postgres://postgres:postgres@localhost:{port}/postgres"),
            root,
            settings,
        }
    }

    /// The desk, as its process runs it, until it is dropped.
    async fn desk(&self) -> Running {
        let certificate = (self.root.join("cert.pem"), self.root.join("key.pem"));
        let desk = Desk::open(self.settings.clone(), certificate).unwrap();
        let mut tasks = Vec::new();
        for (n, open) in desk.ports() {
            let (_, task) = relay::listen(self.settings.port(n), self.settings.server(n), 2, open)
                .await
                .unwrap();
            tasks.push(task);
        }
        tasks.extend(desk.start());
        Running {
            site: web::router(Arc::clone(&desk)).unwrap(),
            tasks,
        }
    }

    /// The places' containers, each started again when it ends, as Docker does.
    fn containers(&self) -> Running {
        let tasks = (1..=self.settings.places)
            .map(|n| {
                let (folder, server) = (self.settings.folder(n), self.root.join("server"));
                tokio::spawn(async move {
                    loop {
                        if folder.join("data").exists() {
                            place::run(&folder, &server, std::future::pending())
                                .await
                                .unwrap();
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                })
            })
            .collect();
        Running {
            site: Router::new(),
            tasks,
        }
    }

    /// The org place `n` holds, as the fixture numbered it.
    fn org(&self, n: u16) -> Option<String> {
        std::fs::read_to_string(self.settings.folder(n).join("data/files/org")).ok()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct Running {
    site: Router,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Running {
    /// Asks as the page at the site does, from `ip`.
    async fn ask(&self, method: &str, ip: &str, headers: &[(&str, &str)]) -> (StatusCode, Value) {
        use tower::ServiceExt as _;
        let mut request = Request::builder().method(method).uri("/try/demo");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut request = request.body(Body::empty()).unwrap();
        let peer: SocketAddr = format!("{ip}:4000").parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        let response = self.site.clone().oneshot(request).await.unwrap();
        let status = response.status();
        assert_eq!(response.headers()["cache-control"], "no-store");
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    async fn start(&self, ip: &str) -> (StatusCode, Value) {
        self.ask("POST", ip, &[("origin", SITE)]).await
    }

    async fn mine(&self, token: &str) -> (StatusCode, Value) {
        let bearer = format!("Bearer {token}");
        self.ask("GET", "192.0.2.9", &[("authorization", &bearer)])
            .await
    }
}

async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while !check().await {
        assert!(tokio::time::Instant::now() < deadline, "never came: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn ready(bench: &Bench, count: usize) {
    eventually("the places to be built", async || {
        (1..=bench.settings.places)
            .filter(|n| {
                std::fs::read_to_string(bench.settings.folder(*n).join("state.json"))
                    .is_ok_and(|kept| kept.contains(r#""state":"ready""#))
            })
            .count()
            >= count
    })
    .await;
}

/// Whether the demo at `address` answers what it is sent.
async fn answers(address: &str) -> bool {
    let port: u16 = address.rsplit_once(':').unwrap().1.parse().unwrap();
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)).await else {
        return false;
    };
    let mut back = [0u8; 5];
    stream.write_all(b"hello").await.is_ok()
        && stream.read_exact(&mut back).await.is_ok()
        && &back == b"hello"
}

fn place_of(bench: &Bench, demo: &Value) -> u16 {
    let address = demo["address"].as_str().unwrap();
    let port: u16 = address
        .strip_prefix("demo.example:")
        .unwrap()
        .parse()
        .unwrap();
    port - bench.settings.first_port + 1
}

#[tokio::test(flavor = "multi_thread")]
async fn a_visitor_has_a_place_until_they_end_it_and_nothing_of_it_is_left() {
    let bench = Bench::new("visit", 1100, |_| {}).await;
    let desk = bench.desk().await;
    let _places = bench.containers();
    ready(&bench, 3).await;
    assert_eq!(desk.ask("GET", "192.0.2.1", &[]).await.1["free"], true);

    // Only the site's page may start one.
    let (status, _) = desk.ask("POST", "192.0.2.1", &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = desk
        .ask("POST", "192.0.2.1", &[("origin", "https://other.example")])
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let before = OffsetDateTime::now_utc();
    let (status, given) = desk.start("192.0.2.1").await;
    assert_eq!(status, StatusCode::OK, "{given}");
    let (demo, token) = (&given["demo"], given["token"].as_str().unwrap());
    let link = EnrolmentLink::parse(demo["link"].as_str().unwrap()).unwrap();
    assert_eq!(link.address(), demo["address"]);
    assert!(link.fingerprint_hex().starts_with("4da00ec679de0436"));
    assert!(demo["qr"]["path"].as_str().unwrap().starts_with("M0 0h1"));
    let ends_at = OffsetDateTime::parse(demo["endsAt"].as_str().unwrap(), &Rfc3339).unwrap();
    let lasts = ends_at - before;
    assert!(lasts > time::Duration::hours(23) && lasts <= time::Duration::hours(25));

    // Its server runs, with settings a server takes, and knows when it ends.
    let n = place_of(&bench, demo);
    let run = bench.settings.folder(n).join("config/run.toml");
    let config = scribant_server::Config::load(&run).unwrap();
    assert_eq!(config.demo.unwrap().ends_at, ends_at);
    assert!(!config.push.enabled && !config.releases.enabled && !config.backups.console);
    let address = demo["address"].as_str().unwrap();
    assert!(answers(address).await);
    // Another place's port leads nowhere while nobody has it.
    let other = format!("demo.example:{}", bench.settings.port(n % 3 + 1));
    assert!(!answers(&other).await);

    // The page is given the same demo again by its token, and by no other.
    let (status, again) = desk.mine(token).await;
    assert_eq!((status, &again["demo"]), (StatusCode::OK, demo));
    assert_eq!(desk.mine("not-a-token").await.0, StatusCode::NOT_FOUND);
    // The token is not kept where the desk writes things down.
    let kept = std::fs::read_to_string(bench.settings.folder(n).join("state.json")).unwrap();
    assert!(
        !kept.contains(token) && !kept.contains("192.0.2.1"),
        "{kept}"
    );

    // What the visitor left: a file, a link out of the place, and a table.
    let data = bench.settings.folder(n).join("data");
    std::fs::write(data.join("files/theirs"), "secret").unwrap();
    std::os::unix::fs::symlink(&bench.root, data.join("out")).unwrap();
    let first = bench.org(n).unwrap();
    let password = std::fs::read_to_string(run.with_file_name("password")).unwrap();

    let connected = TcpStream::connect(("127.0.0.1", bench.settings.port(n))).await;
    let mut connected = connected.unwrap();
    let bearer = format!("Bearer {token}");
    let end = [("origin", SITE), ("authorization", bearer.as_str())];
    let (status, _) = desk.ask("DELETE", "192.0.2.1", &end[1..]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        desk.ask("DELETE", "192.0.2.1", &end).await.0,
        StatusCode::OK
    );
    assert_eq!(desk.mine(token).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        desk.ask("DELETE", "192.0.2.1", &end).await.0,
        StatusCode::NOT_FOUND
    );
    // Those connected are cut off, and it is no longer passed on.
    let mut rest = Vec::new();
    let _ = connected.read_to_end(&mut rest).await;
    assert!(!answers(address).await);

    eventually("the place to be built again", async || {
        bench.org(n).is_some_and(|org| org != first)
    })
    .await;
    ready(&bench, 3).await;
    assert!(!data.join("files/theirs").exists());
    assert!(data.join("out").symlink_metadata().is_err());
    assert!(!run.exists());
    assert!(bench.root.join("review").exists(), "a link was followed");
    // Its database's login is new too.
    let now = std::fs::read_to_string(run.with_file_name("password")).unwrap();
    assert_ne!(now, password);
    let size = scribant_store::backup::database_size(&bench.admin, &format!("demo_{n}")).await;
    assert!(size.unwrap().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_places_are_kept_for_the_review_key_and_one_address_has_only_so_many() {
    let bench = Bench::new("review", 1800, |settings| {
        settings.places = 4;
        settings.limits.at_once = 2;
    })
    .await;
    let desk = bench.desk().await;
    let _places = bench.containers();
    ready(&bench, 4).await;

    for _ in 0..2 {
        assert_eq!(desk.start("192.0.2.1").await.0, StatusCode::OK);
    }
    let (status, why) = desk.start("192.0.2.1").await;
    assert_eq!(
        (status, &why["reason"]),
        (StatusCode::TOO_MANY_REQUESTS, &"enough".into())
    );
    let (status, third) = desk.start("192.0.2.2").await;
    assert_eq!(status, StatusCode::OK);

    // One is left, which is kept: nobody else is given it, and the page says when to come.
    let (status, full) = desk.start("192.0.2.3").await;
    assert_eq!((status, &full["free"]), (StatusCode::OK, &false.into()));
    let next = OffsetDateTime::parse(full["next"].as_str().unwrap(), &Rfc3339).unwrap();
    let ends = OffsetDateTime::parse(third["demo"]["endsAt"].as_str().unwrap(), &Rfc3339).unwrap();
    assert!(next > OffsetDateTime::now_utc() && next <= ends + time::Duration::minutes(10));
    assert_eq!(desk.ask("GET", "192.0.2.3", &[]).await.1["free"], false);
    let wrong = [
        ("origin", SITE),
        ("scribant-review", "a-key-that-is-not-it"),
    ];
    let (_, refused) = desk.ask("POST", "192.0.2.3", &wrong).await;
    assert_eq!(refused["free"], false);

    // The review key has it, and is told when even that is gone.
    let right = [("origin", SITE), ("scribant-review", REVIEW)];
    assert_eq!(desk.ask("GET", "192.0.2.1", &right).await.1["free"], true);
    let (status, reviewed) = desk.ask("POST", "192.0.2.1", &right).await;
    assert_eq!(status, StatusCode::OK, "{reviewed}");
    assert!(answers(reviewed["demo"]["address"].as_str().unwrap()).await);
    let (_, none) = desk.ask("POST", "192.0.2.1", &right).await;
    assert_eq!(none["free"], false, "{none}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_demo_goes_on_when_the_desk_is_started_again_and_ends_by_its_time_or_its_size() {
    let bench = Bench::new("again", 2500, |settings| {
        settings.places = 2;
        settings.reserved = 0;
        settings.minutes = 1;
        settings.limits = Limits {
            megabytes: 100,
            ..Limits::default()
        };
    })
    .await;
    let _places = bench.containers();
    let desk = bench.desk().await;
    ready(&bench, 2).await;
    let (_, large) = desk.start("192.0.2.1").await;
    let (_, timed) = desk.start("192.0.2.2").await;
    let token = timed["token"].as_str().unwrap();
    let address = timed["demo"]["address"].as_str().unwrap();
    drop(desk);
    // Aborted tasks let their ports go a moment later.
    tokio::time::sleep(Duration::from_millis(300)).await;

    let desk = bench.desk().await;
    let (status, again) = desk.mine(token).await;
    assert_eq!((status, &again["demo"]), (StatusCode::OK, &timed["demo"]));
    assert!(answers(address).await);

    // One keeps more than it may, and is ended before its time.
    let n = place_of(&bench, &large["demo"]);
    let file = bench.settings.folder(n).join("data/files/large");
    std::fs::File::create(&file)
        .unwrap()
        .set_len(200 << 20)
        .unwrap();
    let large = large["token"].as_str().unwrap();
    let ends = OffsetDateTime::parse(timed["demo"]["endsAt"].as_str().unwrap(), &Rfc3339).unwrap();
    eventually("the demo that keeps too much to end", async || {
        desk.mine(large).await.0 == StatusCode::NOT_FOUND
    })
    .await;
    assert!(OffsetDateTime::now_utc() < ends, "it ended by its time");

    eventually("the other to end by its time", async || {
        desk.mine(token).await.0 == StatusCode::NOT_FOUND
    })
    .await;
    assert!(OffsetDateTime::now_utc() >= ends);
    eventually("its port to be closed", async || !answers(address).await).await;
    ready(&bench, 2).await;
    assert!(!file.exists());
}
