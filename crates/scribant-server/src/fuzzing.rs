//! Entry points for the fuzz targets in `fuzz/` (decision 0003): a whole connection fed with
//! frames, both before sign-in (the Gate) and after (a Session, as an enrolled device); and the
//! file routes fed with HTTP requests (decision 0031).
//!
//! The server runs against a real PostgreSQL (CLAUDE.md: storage is never mocked), named by
//! `SCRIBANT_FUZZ_DATABASE_URL`, a superuser URL such as
//! `postgres://postgres:postgres@localhost:5432`. The first input sets up a database
//! `scribant_fuzz` with one org, a member and their device; inputs then change it freely.
//!
//! `rpc_connection` input: one byte choosing the starting capability (even: the Gate; odd: a
//! Session), then frames, each a little-endian `u16` length and that many bytes.
//!
//! `preview_head` input: a byte choosing the page's character set (even: UTF-8; odd: Latin-1),
//! then the page.
//!
//! `mail_records` input: any bytes, as the TXT records DNS gives for a mail domain's SPF,
//! DKIM and DMARC names (spec 6.8).
//!
//! `releases_feed` input: any bytes, as a releases feed (decision 0189). They are read both as
//! a feed whose signature is ours, and with their own tail as the signature.
//!
//! `files_http` input: a flags byte (bit 0: an upload part, else a download; bit 1: the real
//! ticket, else one from the input), a little-endian `u16` part number, then three fields split
//! by zero bytes: a ticket, a `Range` header and a body.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures::StreamExt;
use scribant_events::Hub;
use scribant_model::{EnrolmentCode, KeyKind, Namespace, OrgId, Platform};
use scribant_store::{NewEnrolment, PermissionContext, Store};
use sha2::Digest as _;
use sqlx::Connection as _;

use crate::rpc::{self, Bootstrap, Sessions, Shared};
use crate::secrets::{MasterKey, OrgKeys};

/// How long a connection stays open after its last frame, so that replies and streams run.
const LINGER: Duration = Duration::from_millis(20);

/// The longest one input may run.
const LIMIT: Duration = Duration::from_secs(5);

struct Harness {
    runtime: tokio::runtime::Runtime,
    shared: Arc<Shared>,
    org: OrgId,
    root: scribant_model::ObjectId,
    member: PermissionContext,
    device: scribant_model::DeviceId,
    tickets: Tickets,
}

/// A ticket for an upload the member began, and one for downloading a file they made.
struct Tickets {
    upload: String,
    download: String,
}

static HARNESS: OnceLock<Harness> = OnceLock::new();

/// Search over `store`, with one index directory for this process, removed first in case a
/// process with the same id left one behind.
#[allow(clippy::expect_used, reason = "fuzzing set-up fails loudly")]
fn search(store: &Store) -> scribant_search::Search {
    let dir = std::env::temp_dir().join(format!("scribant-fuzz-search-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    scribant_search::Search::new(store.clone(), &dir).expect("a search directory")
}

#[allow(clippy::expect_used, reason = "fuzzing set-up fails loudly")]
fn harness() -> &'static Harness {
    HARNESS.get_or_init(|| {
        let base = std::env::var("SCRIBANT_FUZZ_DATABASE_URL")
            .expect("set SCRIBANT_FUZZ_DATABASE_URL to a PostgreSQL superuser URL");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let (shared, org, root, member, device, tickets) = runtime.block_on(async {
            let mut admin = sqlx::PgConnection::connect(&format!("{base}/postgres"))
                .await
                .expect("connecting as superuser");
            for sql in [
                "DROP DATABASE IF EXISTS scribant_fuzz WITH (FORCE)",
                "DO $$ BEGIN CREATE ROLE scribant LOGIN PASSWORD 'scribant'; EXCEPTION WHEN duplicate_object THEN NULL; END $$",
                "CREATE DATABASE scribant_fuzz OWNER scribant",
            ] {
                sqlx::raw_sql(sql).execute(&mut admin).await.expect(sql);
            }
            scribant_store::install_audit(&format!("{base}/scribant_fuzz"), "scribant")
                .await
                .expect("installing the audit schema");
            let (_, rest) = base.split_once("://").expect("a URL");
            let (_, host) = rest.rsplit_once('@').expect("a URL with credentials");
            let store = Store::connect(&format!("postgres://scribant:scribant@{host}/scribant_fuzz"))
                .await
                .expect("connecting the store");
            let master = Arc::new(MasterKey::from_bytes(&[7; 32]).expect("a master key"));
            let created = crate::setup::create_org(&store, &master, "fuzz.example", "Fuzz", "Ada")
                .await
                .expect("creating the org");
            let org = created.org;
            let owner = PermissionContext::new(org.org, org.owner);
            let test: Namespace = "test".parse().expect("namespace");
            store
                .register_types(
                    &owner,
                    &test,
                    "[type.\"test.box\"]\nversion = 1\nparents = [\"coldline.space\", \"test.box\"]\ncapabilities = { container = [] }\n[type.\"test.box\".fields]\nname = { kind = \"text\", max = 100 }\n[annotation.\"test.reaction\"]\nshared = true\nkeyed = true\n",
                )
                .await
                .expect("registering types");
            let code = EnrolmentCode::from_random(&[1; 13]);
            let member = store
                .invite(&owner, "Ben", &code.hash())
                .await
                .expect("a member")
                .user;
            let key = p256::ecdsa::SigningKey::from_slice(&[1; 32]).expect("a key");
            let device = store
                .enrol(
                    org.org,
                    &code.hash(),
                    NewEnrolment {
                        name: "fuzz".into(),
                        platform: Platform::Linux,
                        key_kind: KeyKind::Software,
                        public_key: scribant_model::PublicKey::from_sec1(
                            key.verifying_key().to_sec1_point(false).as_bytes(),
                        )
                        .expect("a public key"),
                    },
                )
                .await
                .expect("a device")
                .id;
            let shared = shared(store, master).await;
            let tickets = seed_files(&shared, &owner, member, device, org.root.id).await;
            (
                shared,
                org.org,
                org.root.id,
                PermissionContext::new(org.org, member),
                device,
                tickets,
            )
        });
        Harness {
            runtime,
            shared,
            org,
            root,
            member,
            device,
            tickets,
        }
    })
}

/// What every connection shares, as the server makes it, over `store`.
#[allow(clippy::expect_used, reason = "fuzzing set-up fails loudly")]
async fn shared(store: Store, master: Arc<MasterKey>) -> Arc<Shared> {
    let hub = Arc::new(Hub::start(store.clone()).await.expect("event fan-out"));
    let apps = crate::apps::host(
        store.clone(),
        Arc::clone(&master) as Arc<dyn scribant_plugin_host::Sealer>,
        Arc::clone(&hub),
    )
    .expect("the built-in apps");
    Arc::new(Shared {
        releases: crate::releases::Watch::default(),
        backups_in_console: true,
        ends_at: None,
        mailgun: None,
        push_front: None,
        search: search(&store),
        sessions: Sessions::new(store.clone()),
        files: Arc::new(scribant_files::Files::new(
            store.clone(),
            scribant_files::Blobs::in_memory(),
            Arc::clone(&master) as Arc<dyn scribant_files::KeySealer>,
        )),
        store,
        hub,
        max_calls_in_flight: 64,
        keys: OrgKeys::new(master),
        apps: Arc::new(apps),
        previews: crate::previews::Fetcher::offline(
            crate::https::client_config(None).expect("the system's root certificates"),
        ),
        // The discard port: a domain check, were one reached, asks nobody outside.
        mail: crate::domains::MailDns {
            spf_include: Vec::new(),
            nameservers: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 9))],
        },
    })
}

/// Gives the member a space they may add to, a file in it and an upload under way, so that
/// inputs reach past the ticket checks.
#[allow(clippy::expect_used, reason = "fuzzing set-up fails loudly")]
async fn seed_files(
    shared: &Shared,
    owner: &PermissionContext,
    member: scribant_model::PrincipalId,
    device: scribant_model::DeviceId,
    root: scribant_model::ObjectId,
) -> Tickets {
    let member_ctx = PermissionContext::new(owner.org(), member);
    let space = shared
        .store
        .create(
            owner,
            scribant_store::NewObject::new(
                scribant_model::builtin::space(),
                root,
                serde_json::json!({ "name": "Files" }),
            ),
        )
        .await
        .expect("a space")
        .id;
    shared
        .store
        .grant(
            owner,
            space,
            member,
            &"coldline.editor".parse().expect("a role"),
            None,
            None,
        )
        .await
        .expect("a grant");
    let request = |body: &[u8]| scribant_files::UploadRequest {
        target: scribant_store::UploadTarget::NewFile {
            parent: space,
            id: None,
        },
        name: "seed.txt".into(),
        media_type: "text/plain".into(),
        size: body.len() as u64,
        sha256: sha2::Sha256::digest(body).into(),
    };
    let seed = b"seed content".as_slice();
    let begun = shared
        .files
        .begin_upload(&member_ctx, device, request(seed))
        .await
        .expect("an upload");
    shared
        .files
        .put_part(owner.org(), begun.ticket.as_str(), 0, seed)
        .await
        .expect("a part");
    let finished = shared
        .files
        .finish_upload(&member_ctx, begun.upload.id)
        .await
        .expect("a file");
    let (download, _, _) = shared
        .files
        .download_ticket(
            &member_ctx,
            device,
            uuid::Uuid::now_v7(),
            finished.file.id,
            None,
            scribant_store::Rendition::Content,
        )
        .await
        .expect("a download ticket");
    let open = shared
        .files
        .begin_upload(&member_ctx, device, request(&[0; 100]))
        .await
        .expect("an upload");
    let upload_ticket = open.ticket.as_str().to_owned();
    let download_ticket = download.as_str().to_owned();
    Tickets {
        upload: upload_ticket,
        download: download_ticket,
    }
}

/// Splits fuzz input into frames.
#[must_use]
pub fn split_frames(data: &[u8]) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    let mut rest = data;
    while let [a, b, tail @ ..] = rest {
        let len = usize::from(u16::from_le_bytes([*a, *b]));
        let take = len.min(tail.len());
        frames.push(tail[..take].to_vec());
        rest = &tail[take..];
    }
    frames
}

/// Runs a server connection fed with the frames in `data`. Must not panic, hang or exhaust
/// memory, whatever `data` holds.
///
/// # Panics
/// If the connection is still running [`LIMIT`] after its input ends: that is a hang, which
/// the fuzzer must report.
pub fn rpc_connection(data: &[u8]) {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let frames = split_frames(rest);
    let h = harness();
    let bootstrap = if mode % 2 == 0 {
        Bootstrap::Gate
    } else {
        Bootstrap::Session(h.member.clone(), h.device)
    };
    let local = tokio::task::LocalSet::new();
    h.runtime.block_on(local.run_until(async move {
        let incoming = futures::stream::iter(frames).chain(
            futures::stream::once(tokio::time::sleep(LINGER)).filter_map(|()| async { None }),
        );
        let (mut outgoing, run) = rpc::serve_with(
            Arc::clone(&h.shared),
            (h.org, "fuzz.example".to_owned()),
            None,
            incoming,
            bootstrap,
        );
        tokio::task::spawn_local(async move { while outgoing.next().await.is_some() {} });
        assert!(
            tokio::time::timeout(LIMIT, run).await.is_ok(),
            "a connection did not end within {LIMIT:?} of its input"
        );
    }));
}

/// Reads `data` as a page's head, for a link preview (decision 0055), as the server reads a page
/// it fetched: as Latin-1 or UTF-8 by the first byte, then scanned. Must not panic, and every
/// field it gives must keep within its limits.
///
/// # Panics
/// If a field breaks its limits.
pub fn preview_head(data: &[u8]) {
    use crate::previews::html;
    let Some((charset, page)) = data.split_first() else {
        return;
    };
    let content_type = if charset % 2 == 0 {
        "text/html"
    } else {
        "text/html; charset=windows-1252"
    };
    let head = html::head(&crate::previews::decode_page(page, content_type));
    let within = |text: &Option<String>, max: usize| {
        text.as_ref().is_none_or(|t| {
            !t.is_empty() && t.chars().count() <= max && !t.chars().any(char::is_control)
        })
    };
    assert!(within(&head.title, html::MAX_TITLE));
    assert!(within(&head.description, html::MAX_DESCRIPTION));
    assert!(within(&head.site_name, html::MAX_SITE_NAME));
    assert!(
        head.image
            .as_ref()
            .is_none_or(|i| i.len() <= html::MAX_IMAGE_URL)
    );
}

/// Sends one HTTP request, made from `data`, to the file routes. Must not panic, hang or exhaust
/// memory, whatever `data` holds.
///
/// # Panics
/// If the request is not answered within [`LIMIT`].
pub fn files_http(data: &[u8]) {
    use tower::ServiceExt as _;
    let [flags, a, b, rest @ ..] = data else {
        return;
    };
    let part = u16::from_le_bytes([*a, *b]);
    let mut fields = rest.splitn(3, |byte| *byte == 0);
    let ticket = fields.next().unwrap_or_default();
    let range = fields.next().unwrap_or_default();
    let body = fields.next().unwrap_or_default().to_vec();
    let h = harness();
    let upload = flags & 1 == 1;
    let ticket = if flags & 2 == 2 {
        if upload {
            h.tickets.upload.clone()
        } else {
            h.tickets.download.clone()
        }
    } else {
        // Every byte, escaped, so the path is always a valid URI.
        ticket.iter().fold(String::new(), |mut s, byte| {
            use std::fmt::Write as _;
            let _ = write!(s, "%{byte:02X}");
            s
        })
    };
    let (method, path) = if upload {
        ("PUT", format!("/files/upload/{ticket}/{part}"))
    } else {
        ("GET", format!("/files/download/{ticket}"))
    };
    let mut request = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header(axum::http::header::HOST, "fuzz.example")
        .header(axum::http::header::CONTENT_LENGTH, body.len());
    if !range.is_empty()
        && let Ok(value) = axum::http::HeaderValue::from_bytes(range)
    {
        request = request.header(axum::http::header::RANGE, value);
    }
    let Ok(request) = request.body(axum::body::Body::from(body)) else {
        return;
    };
    let routes = crate::files_http::routes(Arc::clone(&h.shared));
    h.runtime.block_on(async move {
        let answered = tokio::time::timeout(LIMIT, async move {
            let Ok(response) = routes.oneshot(request).await;
            let _ = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024).await;
        })
        .await;
        assert!(
            answered.is_ok(),
            "a file request was not answered within {LIMIT:?}"
        );
    });
}

/// Joins frames into fuzz input, starting with `bootstrap`'s byte.
fn join_frames(as_session: bool, frames: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![u8::from(as_session)];
    for frame in frames {
        let len = u16::try_from(frame.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&frame[..usize::from(len).min(frame.len())]);
    }
    out
}

struct NullListener;

impl scribant_proto::scribant_capnp::sync_listener::Server for NullListener {
    async fn directory(
        self: std::rc::Rc<Self>,
        _: scribant_proto::scribant_capnp::sync_listener::DirectoryParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }

    async fn resync(
        self: std::rc::Rc<Self>,
        _: scribant_proto::scribant_capnp::sync_listener::ResyncParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }

    async fn events(
        self: std::rc::Rc<Self>,
        _: scribant_proto::scribant_capnp::sync_listener::EventsParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }

    async fn caught_up(
        self: std::rc::Rc<Self>,
        _: scribant_proto::scribant_capnp::sync_listener::CaughtUpParams,
        _: scribant_proto::scribant_capnp::sync_listener::CaughtUpResults,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }
}

struct NullPresence;

impl scribant_proto::scribant_capnp::presence_listener::Server for NullPresence {
    async fn changed(
        self: std::rc::Rc<Self>,
        _: scribant_proto::scribant_capnp::presence_listener::ChangedParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }

    async fn ended(
        self: std::rc::Rc<Self>,
        _: scribant_proto::scribant_capnp::presence_listener::EndedParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }
}

/// Plays a short real session against the server, as an enrolled device, and returns what the
/// client sent as fuzz input, to seed the corpus: a create, a get, a list, a history, a sync
/// presence (decision 0032) and a notification's fetch (0033). Also returns a Gate-side seed: a challenge and an answer.
///
/// # Panics
/// If the session fails; it is the fuzzing set-up.
#[must_use]
#[allow(
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "a scripted session, which fails loudly"
)]
pub fn seeds() -> Vec<Vec<u8>> {
    use capnp_rpc::RpcSystem;
    use capnp_rpc::rpc_twoparty_capnp::Side;
    use scribant_proto::scribant_capnp::{gate, search_request, session};
    use scribant_proto::wire::FrameVatNetwork;

    let h = harness();
    let mut seeds = Vec::new();
    for as_session in [true, false] {
        let local = tokio::task::LocalSet::new();
        let frames = h.runtime.block_on(local.run_until(async move {
            let (to_server, from_client) = futures::channel::mpsc::unbounded::<Vec<u8>>();
            let (to_client, from_server) = futures::channel::mpsc::unbounded::<Vec<u8>>();
            let bootstrap = if as_session {
                Bootstrap::Session(h.member.clone(), h.device)
            } else {
                Bootstrap::Gate
            };
            let (mut server_out, run) =
                rpc::serve_with(Arc::clone(&h.shared), (h.org, "fuzz.example".to_owned()), None, from_client, bootstrap);
            tokio::task::spawn_local(run);
            tokio::task::spawn_local(async move {
                while let Some(frame) = server_out.next().await {
                    if to_client.unbounded_send(frame).is_err() {
                        break;
                    }
                }
            });
            let (network, mut client_out) = FrameVatNetwork::new(from_server, Side::Client);
            let mut rpc = RpcSystem::new(Box::new(network), None);
            let recorded = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let root: capnp::capability::Client = rpc.bootstrap(Side::Server);
            tokio::task::spawn_local(rpc);
            let record = std::rc::Rc::clone(&recorded);
            tokio::task::spawn_local(async move {
                while let Some(frame) = client_out.next().await {
                    record.borrow_mut().push(frame.clone());
                    if to_server.unbounded_send(frame).is_err() {
                        break;
                    }
                }
            });
            if as_session {
                let session = session::Client { client: root };
                let objects = session
                    .objects_request()
                    .send()
                    .promise
                    .await
                    .expect("objects")
                    .get()
                    .expect("objects")
                    .get_objects()
                    .expect("objects");
                let space = scribant_model::ObjectId::generate();
                let mut mutate = objects.mutate_request();
                {
                    let mut m = mutate.get().init_batch(2);
                    let mut first = m.reborrow().get(0);
                    first.set_id(scribant_model::MutationId::generate().as_uuid().as_bytes());
                    let mut c = first.init_create();
                    c.set_id(space.as_uuid().as_bytes());
                    c.set_type("coldline.space");
                    c.set_parent(h.root.as_uuid().as_bytes());
                    c.set_body("{\"name\":\"Fuzz\"}");
                    let mut second = m.get(1);
                    second.set_id(scribant_model::MutationId::generate().as_uuid().as_bytes());
                    let mut u = second.init_update();
                    u.set_object(space.as_uuid().as_bytes());
                    u.set_base(1);
                    u.set_patch("{\"name\":\"Fuzzed\"}");
                }
                let _ = mutate.send().promise.await;
                // Annotations (decision 0028), in a batch of their own.
                let mut annotate = objects.mutate_request();
                {
                    let mut m = annotate.get().init_batch(2);
                    let mut first = m.reborrow().get(0);
                    first.set_id(scribant_model::MutationId::generate().as_uuid().as_bytes());
                    let mut a = first.init_annotate();
                    a.set_object(space.as_uuid().as_bytes());
                    a.set_kind("test.reaction");
                    a.set_key("+1");
                    a.set_value("{}");
                    let mut second = m.get(1);
                    second.set_id(scribant_model::MutationId::generate().as_uuid().as_bytes());
                    let mut c = second.init_clear_annotation();
                    c.set_object(space.as_uuid().as_bytes());
                    c.set_kind("test.reaction");
                    c.set_key("+1");
                }
                let _ = annotate.send().promise.await;
                let mut annotations = objects.annotations_request();
                annotations.get().set_id(space.as_uuid().as_bytes());
                let _ = annotations.send().promise.await;
                let mut get = objects.get_request();
                get.get().set_id(space.as_uuid().as_bytes());
                let _ = get.send().promise.await;
                let mut list = objects.list_request();
                list.get().set_parent(space.as_uuid().as_bytes());
                let _ = list.send().promise.await;
                let mut history = objects.history_request();
                history.get().set_id(space.as_uuid().as_bytes());
                let _ = history.send().promise.await;
                let mut sync = session.sync_request();
                {
                    let mut p = sync.get();
                    p.set_cursor(0);
                    p.reborrow()
                        .init_scopes(1)
                        .get(0)
                        .set_object(space.as_uuid().as_bytes());
                    p.set_listener(capnp_rpc::new_client(NullListener));
                }
                let _ = sync.send().promise.await;
                if let Ok(devices) = session.devices_request().send().promise.await {
                    let devices = devices
                        .get()
                        .expect("devices")
                        .get_devices()
                        .expect("devices");
                    let _ = devices.list_request().send().promise.await;
                    let _ = devices.offer_request().send().promise.await;
                    let mut revoke = devices.revoke_request();
                    revoke.get().set_device(&[1; 16]);
                    let _ = revoke.send().promise.await;
                }
                if let Ok(admin) = session.admin_request().send().promise.await {
                    let admin = admin.get().expect("admin").get_admin().expect("admin");
                    let mut invite = admin.invite_request();
                    invite.get().set_name("Cy");
                    let _ = invite.send().promise.await;
                }
                let mut join = session.presence_request();
                join.get().set_listener(capnp_rpc::new_client(NullPresence));
                if let Ok(presence) = join.send().promise.await {
                    let presence = presence
                        .get()
                        .expect("presence")
                        .get_presence()
                        .expect("presence");
                    let mut watch = presence.watch_request();
                    watch.get().set_container(space.as_uuid().as_bytes());
                    let _ = watch.send().promise.await;
                    let mut idle = presence.set_active_request();
                    idle.get().set_active(false);
                    let _ = idle.send().promise.await;
                    for typing in [true, false] {
                        let mut signal = presence.typing_request();
                        signal.get().set_container(space.as_uuid().as_bytes());
                        signal.get().set_typing(typing);
                        let _ = signal.send().promise.await;
                    }
                    let mut unwatch = presence.unwatch_request();
                    unwatch.get().set_container(space.as_uuid().as_bytes());
                    let _ = unwatch.send().promise.await;
                }
                // A notification's fetch (decision 0033): one that is not there, and a short id.
                if let Ok(notifications) = session.notifications_request().send().promise.await {
                    let notifications = notifications
                        .get()
                        .expect("notifications")
                        .get_notifications()
                        .expect("notifications");
                    for id in [&[5; 16][..], &[5; 3][..]] {
                        let mut fetch = notifications.fetch_request();
                        fetch.get().set_id(id);
                        let _ = fetch.send().promise.await;
                    }
                }
                // Searches (decision 0035): one with every filter, and one with a short id.
                let mut search = session.search_request();
                {
                    let mut r = search.get().init_request();
                    r.set_text("launch caf");
                    r.reborrow().init_types(1).set(0, "coldline.space");
                    r.set_within(&[6; 16]);
                    r.set_author(&[6; 16]);
                    r.set_modified_from(1);
                    r.set_modified_to(1_900_000_000_000_000);
                    r.set_has_attachment(true);
                    r.reborrow().init_states(1).set(0, "open");
                    r.set_include_trashed(true);
                    r.set_titles_only(true);
                    r.set_order(search_request::Order::Newest);
                    r.set_after(2);
                    r.set_limit(5);
                }
                let _ = search.send().promise.await;
                let mut search = session.search_request();
                {
                    let mut r = search.get().init_request();
                    r.set_within(&[6; 3]);
                    r.set_limit(5);
                }
                let _ = search.send().promise.await;
                // App actions (decision 0053): a channel made and a message posted in it, then
                // a malformed id, app and input.
                if let Ok(apps) = session.apps_request().send().promise.await {
                    let apps = apps.get().expect("apps").get_apps().expect("apps");
                    let channel = scribant_model::ObjectId::generate();
                    let calls = [
                        (
                            &[7; 16][..],
                            "coldline.chat",
                            "channel.create",
                            format!(
                                r#"{{"id":"{channel}","space":"{space}","name":"fuzz","kind":"open"}}"#
                            ),
                        ),
                        (
                            &[8; 16][..],
                            "coldline.chat",
                            "message.post",
                            format!(
                                r#"{{"id":"{}","conversation":"{channel}","body":{{"type":"doc","content":[{{"type":"paragraph","content":[{{"type":"text","text":"hi "}},{{"type":"mention","attrs":{{"kind":"here","id":null,"label":"here"}}}}]}}]}}}}"#,
                                scribant_model::ObjectId::generate()
                            ),
                        ),
                        (&[9; 3][..], "coldline.chat", "channel.join", "{}".to_owned()),
                        (&[9; 16][..], "Not An App", "x", "[1,".to_owned()),
                    ];
                    for (id, app, name, input) in calls {
                        let mut act = apps.act_request();
                        act.get().set_id(id);
                        act.get().set_app(app);
                        act.get().set_name(name);
                        act.get().set_input(input.as_str());
                        let _ = act.send().promise.await;
                    }
                }
            } else {
                let gate = gate::Client { client: root };
                let mut challenge = gate.challenge_request();
                challenge.get().set_client_nonce(&[2; 32]);
                let _ = challenge.send().promise.await;
                let mut auth = gate.authenticate_request();
                auth.get().set_device_id(&[1; 16]);
                auth.get()
                    .set_signature(&[0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01]);
                let _ = auth.send().promise.await;
                let mut challenge = gate.challenge_request();
                challenge.get().set_client_nonce(&[3; 32]);
                let _ = challenge.send().promise.await;
                let mut enrol = gate.enrol_request();
                {
                    let mut p = enrol.get();
                    p.set_code("01234-56789-ABCDE-FGHJK");
                    p.set_public_key(&[4; 65]);
                    p.set_name("Fuzz");
                    p.set_platform("linux");
                    p.set_key_kind("software");
                    p.set_signature(&[0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01]);
                }
                let _ = enrol.send().promise.await;
            }
            tokio::time::sleep(LINGER).await;
            recorded.borrow().clone()
        }));
        seeds.push(join_frames(as_session, &frames));
    }
    seeds
}

/// Any bytes, as a releases feed (decision 0189): reading them never panics, what is read
/// keeps within the feed's rules, and nothing is read of a feed whose signature is not the
/// key's.
///
/// # Panics
/// If what is read breaks the feed's rules, or an unsigned feed is read.
pub fn releases_feed(data: &[u8]) {
    use crate::releases::{self, FeedError};
    if let Ok(found) = releases::parse(data) {
        assert!(found.len() <= 500);
        assert!(
            found
                .windows(2)
                .all(|pair| pair[0].version > pair[1].version)
        );
        for release in &found {
            assert!(!release.summary.is_empty() && release.summary.len() <= 500);
            assert!(release.changes.len() <= 50);
            for image in [&release.server, &release.converter] {
                assert!(image.contains("@sha256:"));
                assert!(!image.contains(char::is_whitespace));
            }
        }
    }
    // The input's last bytes as its signature: it is never ours.
    let (feed, signature) = data.split_at(data.len().saturating_sub(96));
    assert!(matches!(
        releases::read(feed, signature, releases::OUR_KEY),
        Err(FeedError::Signature | FeedError::TooLarge)
    ));
}

/// Any bytes, as TXT records a mail domain publishes (spec 6.8): reading them as tag lists and
/// SPF records, and judging them as each record, never panics, and what is read keeps within
/// its limits.
///
/// # Panics
/// If what is read breaks its limits.
pub fn mail_records(data: &[u8]) {
    use crate::domains::{self, Answer, Domain, tags};
    let text = String::from_utf8_lossy(data);
    if let Ok(list) = tags::tag_list(&text) {
        assert!(list.len() <= tags::MAX_TERMS);
        for (i, (name, _)) in list.iter().enumerate() {
            assert!(!name.is_empty());
            assert!(list[..i].iter().all(|(n, _)| n != name));
        }
    }
    if let Ok(spf) = tags::spf(&text) {
        assert!(tags::is_spf(&text));
        assert!(spf.mechanisms.len() + spf.modifiers.len() <= tags::MAX_TERMS);
        assert!(spf.mechanisms.iter().all(|m| !m.name.is_empty()));
    }
    // The input split at its first zero byte gives two records at one name.
    let records: Vec<String> = text.splitn(2, '\0').map(str::to_owned).collect();
    let answer = Answer::Records(records);
    let domain = Domain {
        host: "acme.scribant.example",
        hosts: &[],
        name: "acme.example",
        selector: "scribant-202612",
        public_key: &[0x30, 0x0d, 0x06],
    };
    let includes = ["mailgun.org".to_owned()];
    for found in [
        domains::judge_spf(
            &domain,
            &includes,
            data.first().is_some_and(|b| b % 2 == 0),
            &answer,
        ),
        domains::judge_dkim(domain.public_key, &answer),
        domains::judge_dmarc(&answer),
    ] {
        assert!(found.records.len() <= 2);
    }
}
