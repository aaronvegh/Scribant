//! Phase 1 step 8, from the client (spec 8.6, decision 0033): a notification arrives by sync
//! and alerts once, unless the device is muted; it is marked read and cleared; and one whose
//! object the user can no longer view by the time the device connects never arrives.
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
use scribant_client_core::Account;
use scribant_client_core::view::{Change, NotificationSettingsView, NotificationView};
use scribant_model::{AnnotationId, Namespace, ObjectId, PrincipalId, builtin};
use scribant_store::{PermissionContext, StoreError};

/// The alerts `device` has raised since `since` changes.
fn alerts(device: &Device, since: usize) -> Vec<(u32, NotificationView)> {
    device.changes.lock().unwrap()[since..]
        .iter()
        .filter_map(|c| match c {
            Change::Notified { count, latest, .. } => Some((*count, latest.clone())),
            _ => None,
        })
        .collect()
}

async fn listed(account: &Account) -> Vec<NotificationView> {
    account.notifications().await.unwrap()
}

async fn has(account: &Account, n: usize) -> Vec<NotificationView> {
    eventually(&format!("{n} notifications"), || async {
        let shown = listed(account).await;
        (shown.len() == n && shown.iter().all(|s| !s.pending)).then_some(shown)
    })
    .await
}

#[tokio::test]
async fn notifications_arrive_alert_unless_muted_and_never_once_access_is_lost() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let bob_ctx = PermissionContext::new(w.ada.org(), bob_id);
    let app: Namespace = "builds".parse().unwrap();

    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, ada_id).await;
    let route = Proxy::start(w.server.addr()).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, route.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;
    eventually("Bob's directory", || async {
        bob.directory().await.unwrap().map(|_| ())
    })
    .await;

    // Ada shares a restricted space with Bob: he is notified, and his device alerts once.
    let since = bob_device.changes.lock().unwrap().len();
    let room = ada.create_space("Launch", None, true).await.unwrap();
    ada.grant(&room, &bob_id.to_string(), "coldline.viewer")
        .await
        .unwrap();
    settled(&ada).await;
    let shown = has(&bob, 1).await;
    let share = &shown[0];
    assert_eq!(share.trigger, "share");
    assert_eq!(share.object, room);
    assert_eq!(share.actor.as_deref(), Some(ada_id.to_string().as_str()));
    assert!(share.alert);
    assert!(!share.read);
    assert!(!share.at.is_empty());
    let raised = alerts(&bob_device, since);
    assert_eq!(raised.len(), 1, "{raised:?}");
    assert_eq!(raised[0].0, 1);
    assert_eq!(raised[0].1.id, share.id);
    // Nobody is notified of their own doing.
    assert!(listed(&ada).await.is_empty());

    // Bob reads it.
    bob.mark_notification(&share.id, true).await.unwrap();
    eventually("the share to be read", || async {
        let shown = listed(&bob).await;
        (shown.len() == 1 && shown[0].read && !shown[0].pending).then_some(())
    })
    .await;

    // Bob mutes this Mac. An app's notification arrives, but does not alert.
    bob.set_notification_settings(NotificationSettingsView {
        this_device_muted: true,
        ..NotificationSettingsView::default()
    })
    .await
    .unwrap();
    settled(&bob).await;
    eventually("the mute to be final", || async {
        bob.notification_settings()
            .await
            .unwrap()
            .this_device_muted
            .then_some(())
    })
    .await;
    let room_id: ObjectId = room.parse().unwrap();
    let since = bob_device.changes.lock().unwrap().len();
    w.store
        .notify_for_app(
            &w.ada,
            &app,
            room_id,
            &[bob_id],
            "Build failed",
            Some("main"),
        )
        .await
        .unwrap();
    let shown = has(&bob, 2).await;
    let build = shown.iter().find(|n| n.trigger == "app").unwrap();
    assert_eq!(build.app.as_deref(), Some("builds"));
    assert_eq!(build.title.as_deref(), Some("Build failed"));
    assert_eq!(build.text.as_deref(), Some("main"));
    assert_eq!(shown[0].id, build.id, "newest first");
    assert!(alerts(&bob_device, since).is_empty(), "muted");

    // Unmuted, the next one alerts.
    bob.set_notification_settings(NotificationSettingsView::default())
        .await
        .unwrap();
    settled(&bob).await;
    eventually("the mute to be lifted", || async {
        (!bob.notification_settings().await.unwrap().this_device_muted).then_some(())
    })
    .await;
    let since = bob_device.changes.lock().unwrap().len();
    w.store
        .notify_for_app(&w.ada, &app, room_id, &[bob_id], "Build fixed", None)
        .await
        .unwrap();
    has(&bob, 3).await;
    eventually("the alert", || async {
        let raised = alerts(&bob_device, since);
        (raised.len() == 1 && raised[0].1.title.as_deref() == Some("Build fixed")).then_some(())
    })
    .await;

    // Bob clears one.
    bob.clear_notification(&build.id).await.unwrap();
    settled(&bob).await;
    has(&bob, 2).await;

    // Access lost before delivery: while Bob is offline, he is notified about the space and
    // then loses it. When his Mac connects, the notification never arrives, nothing alerts,
    // and the space's notifications go with it.
    route.cut();
    offline(&bob).await;
    let since = bob_device.changes.lock().unwrap().len();
    w.store
        .notify_for_app(&w.ada, &app, room_id, &[bob_id], "Deploy started", None)
        .await
        .unwrap();
    // What Bob holds on the server now, while he can still view the space.
    let held: Vec<AnnotationId> = w
        .store
        .annotations(&bob_ctx, room_id)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| a.kind == builtin::notification())
        .map(|a| a.id)
        .collect();
    assert_eq!(held.len(), 3, "the share, the fix and the deploy");
    let grant = ada
        .grants(&room)
        .await
        .unwrap()
        .into_iter()
        .find(|g| g.principal == bob_id.to_string())
        .unwrap()
        .id;
    ada.revoke(&room, &grant).await.unwrap();
    settled(&ada).await;
    route.restore();
    live(&bob).await;
    eventually("the space to be gone from Bob's Mac", || async {
        bob.object(&room).await.unwrap().is_none().then_some(())
    })
    .await;
    settled(&bob).await;
    assert!(listed(&bob).await.is_empty());
    assert!(alerts(&bob_device, since).is_empty());
    // Nor can it be fetched, as a device woken by a push would (spec 5.10).
    for id in held {
        assert!(matches!(
            w.store.notification(&bob_ctx, id).await,
            Err(StoreError::NoSuchNotification(_))
        ));
    }
}

/// Phase 2 step 15 (spec 8.6, decision 0114): a file is shared, a comment mentions someone, and
/// a reply is posted in a thread; each tells whom it should, on their device, and no one else.
#[tokio::test]
async fn files_tell_of_shares_and_documents_of_mentions_and_replies() {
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
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, w.server.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;

    // A file in a restricted space, shared with Bob: he is told.
    let room = ada.create_space("Board", None, true).await.unwrap();
    let source = w.dir.join("budget.txt");
    std::fs::write(&source, b"numbers").unwrap();
    ada.upload_file(&room, source.to_str().unwrap(), None)
        .await
        .unwrap();
    let file = eventually("the file to arrive", || async {
        ada.children(&room, false)
            .await
            .unwrap()
            .into_iter()
            .find(|o| o.type_name == "coldline.files.file")
            .map(|o| o.id)
    })
    .await;
    ada.grant(&file, &bob_id.to_string(), "coldline.editor")
        .await
        .unwrap();
    settled(&ada).await;
    let shown = has(&bob, 1).await;
    assert_eq!(shown[0].trigger, "share");
    assert_eq!(shown[0].object, file);

    // A document Bob may comment on. He starts a thread mentioning Ada: she is told.
    let plan = ada
        .import_document(
            &room,
            "Harbour plan",
            scribant_client_core::exchange::Format::Markdown,
            b"The keeper starts in March.".to_vec(),
        )
        .await
        .unwrap();
    ada.grant(&plan, &bob_id.to_string(), "coldline.commenter")
        .await
        .unwrap();
    settled(&ada).await;
    has(&bob, 2).await;
    let thread = ObjectId::generate().to_string();
    eventually("Bob to hold the document", || async {
        bob.object(&plan).await.unwrap().map(|_| ())
    })
    .await;
    bob.post_document_comment(
        &plan,
        &thread,
        "@Ada can it be April?",
        Some("March"),
        None,
        &[ada_id.to_string()],
    )
    .await
    .unwrap();
    settled(&bob).await;
    let told = has(&ada, 1).await;
    assert_eq!(told[0].trigger, "app");
    assert_eq!(told[0].object, plan);
    assert_eq!(told[0].title.as_deref(), Some("Harbour plan"));
    assert_eq!(
        told[0].text.as_deref(),
        Some("Mentioned you in a comment: @Ada can it be April?")
    );
    assert!(told[0].alert);

    // Ada replies: Bob, who started the thread, is told; Ada is not told of her own reply.
    ada.post_document_comment(
        &plan,
        &ObjectId::generate().to_string(),
        "April works.",
        None,
        Some(&thread),
        &[],
    )
    .await
    .unwrap();
    settled(&ada).await;
    let shown = has(&bob, 3).await;
    let reply = shown
        .iter()
        .find(|n| n.trigger == "app")
        .expect("the reply's notification");
    assert_eq!(
        reply.text.as_deref(),
        Some("Replied in a thread you’re in: April works.")
    );
    assert_eq!(listed(&ada).await.len(), 1);
}
