//! Link previews from the client (spec 8.1, decision 0055): a `coldline:` link is previewed from
//! what the user may see, held or asked of the server, with the place it is in, and refused as
//! unavailable when they may not; an external link is previewed by the server, kept on the
//! device with its image, and still shown offline; and the org's policy turns them off.
//!
//! Clients run as the app runs them, against a real server and a real PostgreSQL in Docker,
//! Bob's through a proxy, so that he can be taken offline.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, offline, settled};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::ClientError;
use scribant_client_core::previews::LinkPreviewView;
use scribant_model::{ObjectId, PrincipalId};
use serde_json::json;

#[tokio::test]
async fn links_to_objects_and_pages_are_previewed_from_what_the_user_may_see() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, ada_id).await;
    let route = Proxy::start(w.server.addr()).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, route.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;
    eventually("Ada's directory", || async {
        ada.directory().await.unwrap().map(|_| ())
    })
    .await;

    // Ada's restricted space, and Bob's view of it.
    let secret = ada.create_space("Secret plans", None, true).await.unwrap();
    settled(&ada).await;
    let link = format!("coldline:{secret}");
    let LinkPreviewView::Object { object, place } = ada.link_preview(&link).await.unwrap() else {
        panic!("Ada sees her space");
    };
    assert_eq!(object.id, secret);
    assert_eq!(object.body["name"], "Secret plans");
    assert!(place.is_some(), "the org root holds it");
    assert_eq!(
        bob.link_preview(&link).await.unwrap(),
        LinkPreviewView::Unavailable,
        "Bob may not view it, and is told nothing of it"
    );
    assert_eq!(
        bob.link_preview(&format!("coldline:{}", ObjectId::generate()))
            .await
            .unwrap(),
        LinkPreviewView::Unavailable
    );

    // An external page, as the server fetched it for the org.
    let url = "https://example.com/post";
    let kept = json!({
        "url": url,
        "site_name": "Example",
        "title": "A post",
        "description": "About it",
        "image_type": "image/png",
        "image_size": [40, 20],
    });
    w.store
        .keep_preview(&w.ada, url, Some(&kept), Some(&[7, 7, 7]))
        .await
        .unwrap();
    let LinkPreviewView::External {
        title,
        site_name,
        image,
        ..
    } = bob.link_preview(&format!("{url}#top")).await.unwrap()
    else {
        panic!("an external preview");
    };
    assert_eq!(
        (title.as_str(), site_name.as_deref()),
        ("A post", Some("Example"))
    );
    let image = image.unwrap();
    assert_eq!((image.width, image.height), (40, 20));
    assert_eq!(
        bob.preview_image(&image.key).await.unwrap(),
        Some((vec![7, 7, 7], "image/png".into()))
    );
    assert_eq!(
        bob.link_preview("http://127.0.0.1/admin").await.unwrap(),
        LinkPreviewView::Nothing
    );
    assert!(matches!(
        bob.link_preview("ftp://example.com/").await,
        Err(ClientError::NotAllowed(_))
    ));

    // Offline, what the device kept is still shown; nothing else is asked.
    route.cut();
    offline(&bob).await;
    assert!(matches!(
        bob.link_preview(url).await.unwrap(),
        LinkPreviewView::External { .. }
    ));
    assert!(matches!(
        bob.link_preview("https://example.com/other").await,
        Err(ClientError::Network(_))
    ));

    // The org turns previews off: the device forgets what it kept.
    w.store.set_external_previews(&w.ada, false).await.unwrap();
    assert_eq!(
        ada.link_preview("https://example.com/other").await.unwrap(),
        LinkPreviewView::Off
    );
}
