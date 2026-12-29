//! Link previews over a real server (spec 8.1, 10.2, decision 0055): a preview kept for the org
//! comes back without a fetch; an address the server may not reach has nothing to show; the
//! org's policy turns previews off; and a request that is not an http or https address of at
//! most 2,048 bytes fails.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{Mode, world};
use scribant_proto::scribant_capnp::{link_preview, previews, session};
use serde_json::json;
use tokio::task::LocalSet;

async fn previews_of(session: &session::Client) -> previews::Client {
    session
        .previews_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_previews()
        .unwrap()
}

/// What came back: a found preview's title, image size and type, or `none` or `off`.
#[derive(Debug, PartialEq)]
enum Got {
    Found(String, usize, String),
    Nothing,
    Off,
}

async fn external(previews: &previews::Client, url: &str) -> Result<Got, capnp::Error> {
    let mut request = previews.external_request();
    request.get().set_url(url);
    let reply = request.send().promise.await?;
    let preview = reply.get()?.get_preview()?;
    Ok(match preview.which()? {
        link_preview::Found(found) => {
            let found = found?;
            Got::Found(
                found.get_title()?.to_string()?,
                found.get_image()?.len(),
                found.get_image_type()?.to_string()?,
            )
        }
        link_preview::None(()) => Got::Nothing,
        link_preview::Off(()) => Got::Off,
    })
}

#[tokio::test]
async fn previews_come_from_the_orgs_store_and_never_from_inside_the_network() {
    let w = world(Mode::Proxy).await;
    // What the server would have fetched and kept; the fragment is not part of the address.
    let kept = json!({
        "url": "https://example.com/post",
        "site_name": "Example",
        "title": "A post",
        "description": null,
        "image_type": "image/png",
        "image_size": [40, 20],
    });
    w.store
        .keep_preview(
            &w.ben,
            "https://example.com/post",
            Some(&kept),
            Some(&[1, 2, 3]),
        )
        .await
        .unwrap();
    LocalSet::new()
        .run_until(async {
            let c = w.connect().await;
            let ben = c.sign_in(&w).await;
            let previews = previews_of(&ben).await;

            assert_eq!(
                external(&previews, "https://example.com/post#comments")
                    .await
                    .unwrap(),
                Got::Found("A post".into(), 3, "image/png".into())
            );
            for inside in [
                "http://127.0.0.1/",
                "http://localhost:8080/admin",
                "http://169.254.169.254/latest/meta-data/",
                "http://[::1]/",
                "http://intranet/",
            ] {
                assert_eq!(
                    external(&previews, inside).await.unwrap(),
                    Got::Nothing,
                    "{inside}"
                );
            }
            for malformed in [
                "not a link".to_owned(),
                "ftp://example.com/".to_owned(),
                "javascript:alert(1)".to_owned(),
                format!("https://example.com/{}", "a".repeat(2048)),
            ] {
                assert!(
                    external(&previews, &malformed).await.is_err(),
                    "{malformed}"
                );
            }

            // The org turns previews off: none are given, and those kept are forgotten.
            w.store.set_external_previews(&w.ada, false).await.unwrap();
            assert_eq!(
                external(&previews, "https://example.com/post")
                    .await
                    .unwrap(),
                Got::Off
            );
            assert_eq!(
                w.store
                    .cached_preview(&w.ben, "https://example.com/post")
                    .await
                    .unwrap(),
                None
            );
        })
        .await;
}
