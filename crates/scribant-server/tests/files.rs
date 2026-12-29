//! Files over a real server (spec 5.9, decisions 0031 and 0038): tickets from a signed-in
//! session, parts sent over HTTP, an upload cut off halfway and resumed, and downloads with
//! ranges, with content in a directory and in S3 (`SeaweedFS` in Docker).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::{ACCESS_KEY, BUCKET, Mode, World, s3_secret, seaweedfs, weed, world, world_with};
use scribant_proto::scribant_capnp::{files, session};
use scribant_server::S3Config;
use sha2::{Digest as _, Sha256};
use testcontainers::{ContainerAsync, GenericImage};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::task::LocalSet;

const PART: usize = 8 * 1024 * 1024;

async fn local<F: Future<Output = ()>>(f: F) {
    LocalSet::new().run_until(f).await;
}

/// `n` bytes that differ from part to part.
fn content(n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| u8::try_from((i.wrapping_mul(31) ^ (i >> 13)) & 0xff).unwrap())
        .collect()
}

/// A response: its status line's code, its headers in lower case, and its body.
struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

fn parse(raw: &[u8]) -> Response {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a complete head");
    let head = std::str::from_utf8(&raw[..end]).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .map(|l| {
            let (n, v) = l.split_once(':').unwrap();
            (n.trim().to_ascii_lowercase(), v.trim().to_owned())
        })
        .collect();
    Response {
        status,
        headers,
        body: raw[end + 4..].to_vec(),
    }
}

/// One HTTP/1.1 request to the server, as `host`.
async fn http(w: &World, method: &str, path: &str, extra: &str, body: &[u8]) -> Response {
    let mut tcp = tokio::net::TcpStream::connect(w.addr()).await.unwrap();
    tcp.write_all(
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n{extra}\r\n",
            w.host,
            body.len()
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    // The server may answer, and close, before reading a body it refuses.
    let _ = tcp.write_all(body).await;
    let mut raw = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match tcp.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            // A reset after the answer, from the body the server did not read.
            Err(_) if !raw.is_empty() => break,
            Err(error) => panic!("reading the response: {error}"),
        }
    }
    parse(&raw)
}

/// Starts sending part `n` but stops after `sent` of its `len` bytes, as when the network
/// drops, and waits for the server to give up on it.
async fn cut_off(w: &World, ticket: &str, n: u32, part: &[u8], sent: usize) {
    let mut tcp = tokio::net::TcpStream::connect(w.addr()).await.unwrap();
    tcp.write_all(
        format!(
            "PUT /files/upload/{ticket}/{n} HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\n\r\n",
            w.host,
            part.len()
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    tcp.write_all(&part[..sent]).await.unwrap();
    drop(tcp);
}

async fn files_of(session: &session::Client) -> files::Client {
    session
        .files_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_files()
        .unwrap()
}

/// The parts of an upload that have arrived.
async fn arrived(files: &files::Client, id: &[u8]) -> Vec<u32> {
    let mut request = files.upload_request();
    request.get().set_id(id);
    let reply = request.send().promise.await.unwrap();
    reply
        .get()
        .unwrap()
        .get_upload()
        .unwrap()
        .get_parts()
        .unwrap()
        .iter()
        .collect()
}

async fn download_ticket(files: &files::Client, file: &[u8]) -> (String, u64) {
    let mut request = files.download_request();
    request.get().set_file(file);
    let reply = request.send().promise.await.unwrap();
    let r = reply.get().unwrap();
    (
        r.get_ticket().unwrap().to_string().unwrap(),
        r.get_content().unwrap().get_size(),
    )
}

#[tokio::test]
async fn an_upload_cut_off_halfway_resumes_and_downloads_in_ranges() {
    let w = world(Mode::Proxy).await;
    resumes_and_downloads(&w).await;
}

/// How many objects are stored for one blob.
async fn objects_of(
    container: &ContainerAsync<GenericImage>,
    org: uuid::Uuid,
    blob: &[u8],
) -> usize {
    let blob = uuid::Uuid::from_slice(blob).unwrap();
    let listed = weed(
        container,
        &format!("fs.ls /buckets/{BUCKET}/orgs/{org}/blobs/{blob}"),
    )
    .await;
    listed
        .lines()
        .filter(|line| line.trim().parse::<u32>().is_ok())
        .count()
}

#[tokio::test]
async fn files_kept_in_s3_upload_download_and_are_removed() {
    let (container, endpoint) = seaweedfs().await;
    let dir = tempfile::tempdir().unwrap();
    let secret = s3_secret(dir.path());
    let w = world_with(Mode::Proxy, |config| {
        config.files_dir = None;
        config.files_s3 = Some(S3Config {
            bucket: BUCKET.into(),
            region: "us-east-1".into(),
            endpoint: Some(endpoint),
            endpoint_ca: None,
            access_key_id: Some(ACCESS_KEY.into()),
            secret_access_key_file: Some(secret),
        });
    })
    .await;
    resumes_and_downloads(&w).await;

    // A cancelled upload's parts are removed from the bucket.
    local(async {
        let c = w.connect().await;
        let ben = c.sign_in(&w).await;
        let files = files_of(&ben).await;
        let body = content(PART + 10);
        let mut request = files.begin_upload_request();
        {
            let mut r = request.get();
            r.set_parent(w.space.as_uuid().as_bytes());
            r.set_name("draft.bin");
            r.set_media_type("application/octet-stream");
            r.set_size(body.len() as u64);
            r.set_sha256(&Sha256::digest(&body));
        }
        let reply = request.send().promise.await.unwrap();
        let r = reply.get().unwrap();
        let ticket = r.get_ticket().unwrap().to_string().unwrap();
        let id = r.get_upload().unwrap().get_id().unwrap().to_vec();
        let put = http(
            &w,
            "PUT",
            &format!("/files/upload/{ticket}/0"),
            "",
            &body[..PART],
        )
        .await;
        assert_eq!(put.status, 204);
        assert_eq!(objects_of(&container, w.ada.org().as_uuid(), &id).await, 1);
        let mut cancel = files.cancel_upload_request();
        cancel.get().set_id(&id);
        cancel.send().promise.await.unwrap();
        assert_eq!(objects_of(&container, w.ada.org().as_uuid(), &id).await, 0);
    })
    .await;
}

/// The whole life of an upload and its downloads, on whichever storage `w` uses.
async fn resumes_and_downloads(w: &World) {
    local(async {
        let c = w.connect().await;
        let ben = c.sign_in(w).await;
        let files = files_of(&ben).await;
        let body = content(PART + PART / 2);
        let sha256 = Sha256::digest(&body);

        let mut request = files.begin_upload_request();
        {
            let mut r = request.get();
            r.set_parent(w.space.as_uuid().as_bytes());
            r.set_name("plan v2.bin");
            r.set_media_type("application/octet-stream");
            r.set_size(body.len() as u64);
            r.set_sha256(&sha256);
        }
        let reply = request.send().promise.await.unwrap();
        let r = reply.get().unwrap();
        let ticket = r.get_ticket().unwrap().to_string().unwrap();
        let upload = r.get_upload().unwrap();
        assert_eq!(upload.get_part_size(), PART as u64);
        assert!(upload.get_parts().unwrap().is_empty());
        let id = upload.get_id().unwrap().to_vec();

        // The first part arrives; the second is cut off halfway.
        let (first, second) = body.split_at(PART);
        let put = http(w, "PUT", &format!("/files/upload/{ticket}/0"), "", first).await;
        assert_eq!(put.status, 204);
        cut_off(w, &ticket, 1, second, second.len() / 2).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(arrived(&files, &id).await, vec![0]);

        // Finishing now is refused: a part is missing.
        let mut finish = files.finish_upload_request();
        finish.get().set_id(&id);
        let error = finish.send().promise.await.err().unwrap();
        assert!(error.to_string().contains("missing 1 part"), "{error}");

        // A part of the wrong size, or a part the upload has not got, is refused; so is a
        // ticket that is not one, and one for another org's host.
        let short = http(
            w,
            "PUT",
            &format!("/files/upload/{ticket}/1"),
            "",
            &second[1..],
        )
        .await;
        assert_eq!(short.status, 400);
        let beyond = http(w, "PUT", &format!("/files/upload/{ticket}/2"), "", b"x").await;
        assert_eq!(beyond.status, 400);
        let unknown = http(
            w,
            "PUT",
            &format!("/files/upload/{}/0", "0".repeat(64)),
            "",
            first,
        )
        .await;
        assert_eq!(unknown.status, 404);
        let too_big = http(
            w,
            "PUT",
            &format!("/files/upload/{ticket}/0"),
            "",
            &vec![0; PART + 1],
        )
        .await;
        assert_eq!(too_big.status, 413);

        // The client asks what arrived, sends the rest, and finishes.
        let put = http(w, "PUT", &format!("/files/upload/{ticket}/1"), "", second).await;
        assert_eq!(put.status, 204);
        assert_eq!(arrived(&files, &id).await, vec![0, 1]);
        let mut finish = files.finish_upload_request();
        finish.get().set_id(&id);
        let reply = finish.send().promise.await.unwrap();
        let file = reply.get().unwrap().get_file().unwrap();
        assert_eq!(
            file.get_type().unwrap().to_str().unwrap(),
            "coldline.files.file"
        );
        let file_id = file.get_id().unwrap().to_vec();
        // The ticket is used up.
        let late = http(w, "PUT", &format!("/files/upload/{ticket}/0"), "", first).await;
        assert_eq!(late.status, 404);

        // Whole, as a download that cannot run as a page.
        let (ticket, size) = download_ticket(&files, &file_id).await;
        assert_eq!(size, body.len() as u64);
        let path = format!("/files/download/{ticket}");
        let whole = http(w, "GET", &path, "", b"").await;
        assert_eq!(whole.status, 200);
        assert_eq!(whole.body, body);
        assert_eq!(whole.header("accept-ranges"), Some("bytes"));
        assert_eq!(
            whole.header("content-disposition"),
            Some("attachment; filename*=UTF-8''plan%20v2.bin")
        );
        assert_eq!(whole.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(whole.header("cache-control"), Some("private, no-store"));
        assert!(
            whole
                .header("content-security-policy")
                .unwrap()
                .contains("sandbox")
        );

        // A range across the parts, a range from the end, and one past it.
        let from = PART - 10;
        let range = http(
            w,
            "GET",
            &path,
            &format!("Range: bytes={from}-{}\r\n", PART + 9),
            b"",
        )
        .await;
        assert_eq!(range.status, 206);
        assert_eq!(range.body, body[from..PART + 10]);
        assert_eq!(
            range.header("content-range"),
            Some(format!("bytes {from}-{}/{}", PART + 9, body.len()).as_str())
        );
        let tail = http(w, "GET", &path, "Range: bytes=-5\r\n", b"").await;
        assert_eq!(tail.body, body[body.len() - 5..]);
        let past = http(
            w,
            "GET",
            &path,
            &format!("Range: bytes={}-\r\n", body.len()),
            b"",
        )
        .await;
        assert_eq!(past.status, 416);
        assert_eq!(
            past.header("content-range"),
            Some(format!("bytes */{}", body.len()).as_str())
        );
        let other = http(
            w,
            "GET",
            &format!("/files/download/{}", "f".repeat(64)),
            "",
            b"",
        )
        .await;
        assert_eq!(other.status, 404);
    })
    .await;
}

#[tokio::test]
async fn a_download_ticket_ends_with_its_session() {
    let w = world(Mode::Proxy).await;
    let body = b"short".to_vec();
    // The session runs on its own `LocalSet`; dropping it closes the connection.
    let path = LocalSet::new()
        .run_until(async {
            let c = w.connect().await;
            let ben = c.sign_in(&w).await;
            let files = files_of(&ben).await;
            let mut request = files.begin_upload_request();
            {
                let mut r = request.get();
                r.set_parent(w.space.as_uuid().as_bytes());
                r.set_name("short.txt");
                r.set_media_type("text/plain");
                r.set_size(body.len() as u64);
                r.set_sha256(&Sha256::digest(&body));
            }
            let reply = request.send().promise.await.unwrap();
            let r = reply.get().unwrap();
            let ticket = r.get_ticket().unwrap().to_string().unwrap();
            let id = r.get_upload().unwrap().get_id().unwrap().to_vec();
            let put = http(&w, "PUT", &format!("/files/upload/{ticket}/0"), "", &body).await;
            assert_eq!(put.status, 204);
            let mut finish = files.finish_upload_request();
            finish.get().set_id(&id);
            let reply = finish.send().promise.await.unwrap();
            let file_id = reply
                .get()
                .unwrap()
                .get_file()
                .unwrap()
                .get_id()
                .unwrap()
                .to_vec();
            let (ticket, _) = download_ticket(&files, &file_id).await;
            let path = format!("/files/download/{ticket}");
            let served = http(&w, "GET", &path, "", b"").await;
            assert_eq!(served.status, 200);
            assert_eq!(served.body, body);
            assert_eq!(served.header("content-type"), Some("text/plain"));
            path
        })
        .await;
    let ended = tokio::time::timeout(common::PATIENCE, async {
        while http(&w, "GET", &path, "", b"").await.status != 404 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(ended.is_ok(), "the ticket outlived its session");
}

/// Runs a Chat action as the session's person, and gives its data, or its refusal.
async fn chat(
    session: &session::Client,
    name: &str,
    input: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    use scribant_proto::scribant_capnp::action_result;
    let apps = session
        .apps_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_apps()
        .unwrap();
    let mut request = apps.act_request();
    request
        .get()
        .set_id(scribant_model::MutationId::generate().as_uuid().as_bytes());
    request.get().set_app("coldline.chat");
    request.get().set_name(name);
    request.get().set_input(input.to_string().as_str());
    let reply = request.send().promise.await.unwrap();
    let result = reply.get().unwrap().get_result().unwrap();
    match result.which().unwrap() {
        action_result::Done(outcome) => Ok(serde_json::from_str(
            outcome.unwrap().get_data().unwrap().to_str().unwrap(),
        )
        .unwrap()),
        action_result::Refused(why) => Err(why.unwrap().to_string().unwrap()),
        _ => Err("not found".into()),
    }
}

#[tokio::test]
async fn a_file_uploaded_to_attach_is_posted_with_its_message() {
    use scribant_model::{LinkType, ObjectId};
    use serde_json::json;
    let w = world(Mode::Proxy).await;
    local(async {
        let c = w.connect().await;
        let ben = c.sign_in(&w).await;
        let files = files_of(&ben).await;

        // The org's Attachments container, made as it is first asked for.
        let reply = files.attachments_request().send().promise.await.unwrap();
        let container = reply.get().unwrap().get_container().unwrap();
        assert_eq!(
            container.get_type().unwrap().to_str().unwrap(),
            "coldline.attachments"
        );
        let container = container.get_id().unwrap().to_vec();

        // Ben uploads a file into it with an id he chose, as a client does before posting.
        let chosen = ObjectId::generate();
        let body = b"the plan".to_vec();
        let mut request = files.begin_upload_request();
        {
            let mut r = request.get();
            r.set_parent(&container);
            r.set_new_file(chosen.as_uuid().as_bytes());
            r.set_name("plan.txt");
            r.set_media_type("text/plain");
            r.set_size(body.len() as u64);
            r.set_sha256(&Sha256::digest(&body));
        }
        let reply = request.send().promise.await.unwrap();
        let r = reply.get().unwrap();
        assert_eq!(
            r.get_upload().unwrap().get_new_file().unwrap(),
            chosen.as_uuid().as_bytes(),
            "the upload says which id it will make"
        );
        let ticket = r.get_ticket().unwrap().to_string().unwrap();
        let upload = r.get_upload().unwrap().get_id().unwrap().to_vec();
        let put = http(&w, "PUT", &format!("/files/upload/{ticket}/0"), "", &body).await;
        assert_eq!(put.status, 204);
        let mut finish = files.finish_upload_request();
        finish.get().set_id(&upload);
        let reply = finish.send().promise.await.unwrap();
        let file = reply.get().unwrap().get_file().unwrap().get_id().unwrap().to_vec();
        assert_eq!(file, chosen.as_uuid().as_bytes(), "made with the chosen id");

        // Posted in a channel, the file is attached to the message.
        let made = chat(
            &ben,
            "channel.create",
            &json!({ "space": w.space.to_string(), "name": "plans", "kind": "open" }),
        )
        .await
        .unwrap();
        let channel = made["channel"]["id"].as_str().unwrap().to_owned();
        let words = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Here it is" }] }] });
        let posted = chat(
            &ben,
            "message.post",
            &json!({
                "id": ObjectId::generate().to_string(),
                "conversation": channel,
                "body": words,
                "attachments": [chosen.to_string()],
            }),
        )
        .await
        .unwrap();
        let message: ObjectId = posted["message"]["id"].as_str().unwrap().parse().unwrap();
        let links = w.store.links_from(&w.ben, message).await.unwrap();
        assert!(
            links
                .iter()
                .any(|(l, _)| l.link_type == LinkType::Attachment && l.target == Some(chosen)),
            "{links:?}"
        );

        // A file that is not there is refused, and nothing is posted.
        let refused = chat(
            &ben,
            "message.post",
            &json!({
                "id": ObjectId::generate().to_string(),
                "conversation": channel,
                "body": words,
                "attachments": [ObjectId::generate().to_string()],
            }),
        )
        .await;
        assert!(refused.is_err(), "{refused:?}");
    })
    .await;
}
