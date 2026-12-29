//! References in bodies (spec 4.5, 4.14, decision 0027): a writer may refer only to what they
//! can see, and an object they cannot see is refused exactly as one that does not exist.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    clippy::needless_pass_by_value,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_model::{ObjectId, PrincipalId, RoleName};
use scribant_store::{NewObject, PermissionContext, StoreError};
use serde_json::{Value, json};

/// Ada's org, with a box Bob edits (posts are `test.post`, in the common test types), and a box he cannot see, each holding a note.
struct Setup {
    w: World,
    bob: PermissionContext,
    open: ObjectId,
    secret: ObjectId,
    open_note: ObjectId,
    secret_note: ObjectId,
}

async fn create(
    w: &World,
    who: &PermissionContext,
    kind: &str,
    parent: ObjectId,
    body: Value,
) -> Result<ObjectId, StoreError> {
    w.store
        .create(who, NewObject::new(kind.parse().unwrap(), parent, body))
        .await
        .map(|o| o.id)
}

async fn setup() -> Setup {
    let w = world().await;
    let open = create(&w, &w.ctx, "test.box", w.space, json!({ "name": "Open" }))
        .await
        .unwrap();
    let secret = create(&w, &w.ctx, "test.box", w.space, json!({ "name": "Secret" }))
        .await
        .unwrap();
    let open_note = create(&w, &w.ctx, "test.note", open, json!({}))
        .await
        .unwrap();
    let secret_note = create(&w, &w.ctx, "test.note", secret, json!({}))
        .await
        .unwrap();
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let editor: RoleName = "coldline.editor".parse().unwrap();
    w.store
        .grant(&w.ctx, open, bob, &editor, None, None)
        .await
        .unwrap();
    let bob = w.ctx_as(bob);
    Setup {
        w,
        bob,
        open,
        secret,
        open_note,
        secret_note,
    }
}

fn paragraph(content: Value) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": content }] })
}

fn object_link(id: ObjectId) -> Value {
    paragraph(json!([{ "type": "text", "text": "see", "marks": [
        { "type": "link", "attrs": { "href": format!("coldline:{id}") } },
    ] }]))
}

fn image(id: ObjectId) -> Value {
    paragraph(json!([{ "type": "image", "attrs": { "file": id.to_string(), "alt": "" } }]))
}

/// The message of a reference error, with `id` written as `<id>`.
fn refused(result: Result<ObjectId, StoreError>, id: ObjectId) -> String {
    match result {
        Err(error @ StoreError::Reference { .. }) => {
            error.to_string().replace(&id.to_string(), "<id>")
        }
        other => panic!("expected a reference error, got {other:?}"),
    }
}

#[tokio::test]
async fn an_object_the_writer_cannot_see_is_refused_as_missing() {
    let s = setup().await;
    let nowhere = ObjectId::generate();
    let bodies: [fn(ObjectId) -> Value; 3] = [
        |id| json!({ "link": id }),
        |id| json!({ "body": object_link(id) }),
        |id| json!({ "body": image(id) }),
    ];
    for body in bodies {
        let hidden = refused(
            create(&s.w, &s.bob, "test.post", s.open, body(s.secret_note)).await,
            s.secret_note,
        );
        let missing = refused(
            create(&s.w, &s.bob, "test.post", s.open, body(nowhere)).await,
            nowhere,
        );
        // The same answer, so the id reveals nothing, not even the hidden object's type.
        assert_eq!(hidden, missing);
        assert!(hidden.contains("no object <id> in this org"), "{hidden}");
        assert!(!hidden.contains("test.note"));
    }
    // Ada sees both notes, so she may link to either.
    let body = json!({ "link": s.secret_note, "body": object_link(s.open_note) });
    create(&s.w, &s.w.ctx, "test.post", s.open, body)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_visible_object_of_the_wrong_type_is_named() {
    let s = setup().await;
    let message = refused(
        create(
            &s.w,
            &s.bob,
            "test.post",
            s.open,
            json!({ "body": image(s.open_note) }),
        )
        .await,
        s.open_note,
    );
    assert!(message.contains("points at a `test.note`"), "{message}");
    // A link to a visible object of any type is fine.
    let post = create(
        &s.w,
        &s.bob,
        "test.post",
        s.open,
        json!({ "link": s.open, "body": object_link(s.open_note) }),
    )
    .await;
    assert!(post.is_ok(), "{post:?}");
}

#[tokio::test]
async fn a_mention_names_someone_in_the_org() {
    let s = setup().await;
    let ada = s.w.ctx.actor();
    let mention = |id: PrincipalId| {
        paragraph(
            json!([{ "type": "mention", "attrs": { "kind": "user", "id": id.to_string(), "label": "Ada" } }]),
        )
    };
    let post = create(
        &s.w,
        &s.bob,
        "test.post",
        s.open,
        json!({ "body": mention(ada) }),
    )
    .await;
    assert!(post.is_ok(), "{post:?}");
    let stranger = PrincipalId::generate();
    let result = create(
        &s.w,
        &s.bob,
        "test.post",
        s.open,
        json!({ "body": mention(stranger) }),
    )
    .await;
    match result {
        Err(StoreError::Reference { path, message }) => {
            assert_eq!(path, "body.content[0].content[0].attrs.id");
            assert!(message.contains("no principal"), "{message}");
        }
        other => panic!("expected a reference error, got {other:?}"),
    }
}

#[tokio::test]
async fn a_kept_reference_survives_losing_sight_of_it() {
    let s = setup().await;
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    let grant =
        s.w.store
            .grant(&s.w.ctx, s.secret_note, s.bob.actor(), &viewer, None, None)
            .await
            .unwrap();
    let post = create(
        &s.w,
        &s.bob,
        "test.post",
        s.open,
        json!({ "link": s.secret_note }),
    )
    .await
    .unwrap();
    s.w.store.revoke(&s.w.ctx, grant.id).await.unwrap();
    // Bob can no longer see the note, but may still edit the rest of his post.
    let text = paragraph(json!([{ "type": "text", "text": "hi" }]));
    let edited =
        s.w.store
            .update(&s.bob, post, 1, json!({ "body": text }))
            .await;
    assert!(edited.is_ok(), "{edited:?}");
    let linked =
        s.w.store
            .update(&s.bob, post, 2, json!({ "body": object_link(s.open_note) }))
            .await;
    assert!(linked.is_ok(), "{linked:?}");
    // He may not point the link at another object he cannot see.
    let hidden = create(&s.w, &s.w.ctx, "test.note", s.secret, json!({}))
        .await
        .unwrap();
    let relinked =
        s.w.store
            .update(&s.bob, post, 3, json!({ "link": hidden }))
            .await;
    assert!(
        matches!(&relinked, Err(StoreError::Reference { message, .. }) if message.contains("no object")),
        "{relinked:?}"
    );
}
