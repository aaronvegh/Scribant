//! The SDK, end to end (Phase 1 step 4, decision 0029): the test app does its work through the
//! SDK alone, against a real store, as different users, and gets no further than both the
//! user's permissions and its own scopes allow.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::sync::Arc;

use common::{CreateTestOrg as _, TestPresence, TestSealer};
use scribant_model::{Namespace, ObjectId, PrincipalId, builtin};
use scribant_plugin_host::{HostError, PluginHost};
use scribant_sdk::{Action, App, BoxFuture, Error, Outcome, Result, Sdk, Value, json};
use scribant_store::{PermissionContext, Store};
use scribant_test_app::TestApp;
use sqlx::{Connection as _, PgConnection};

struct Org {
    store: Store,
    admin_url: String,
    host: PluginHost,
    app: Namespace,
    ada: PermissionContext,
    bob: PermissionContext,
    cy: PermissionContext,
    space: ObjectId,
    reviewers: PrincipalId,
}

/// An org with Ada, its Owner; Bob, in the Reviewers group; and Cy, in no group. Ada has a
/// space, and has installed the test app.
async fn org() -> Org {
    let (store, admin_url) = common::store().await;
    let created = store
        .create_test_org("acme.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(created.org, created.owner);
    let bob = store.create_user(&ada, "Bob").await.unwrap();
    let cy = store.create_user(&ada, "Cy").await.unwrap();
    let reviewers = store.create_group(&ada, "Reviewers").await.unwrap();
    store.add_to_group(&ada, reviewers, bob).await.unwrap();
    // Restricted, so that only the grants the tests give reach it: an open space would also
    // give All Members Contributor (decision 0061).
    let mut new = scribant_store::NewObject::new(
        "coldline.space".parse().unwrap(),
        created.root.id,
        json!({ "name": "Engineering" }),
    );
    new.inherits = false;
    let space = store.create(&ada, new).await.unwrap();
    let mut host = PluginHost::new(
        store.clone(),
        Arc::new(TestSealer::new()),
        Arc::new(TestPresence::default()),
    );
    let app = host.register(Arc::new(TestApp)).unwrap();
    host.install(&ada, &app).await.unwrap();
    Org {
        store,
        admin_url,
        host,
        app,
        ada,
        bob: PermissionContext::new(created.org, bob),
        cy: PermissionContext::new(created.org, cy),
        space: space.id,
        reviewers,
    }
}

impl Org {
    async fn act(&self, who: &PermissionContext, name: &str, input: Value) -> Result<Value> {
        let action = Action {
            name: name.into(),
            target: None,
            input,
        };
        let outcome = self.host.act(who, &self.app, &action).await?;
        assert!(outcome.refresh);
        Ok(outcome.data.unwrap_or(Value::Null))
    }

    async fn ok(&self, who: &PermissionContext, name: &str, input: Value) -> Value {
        self.act(who, name, input)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    async fn sdk(&self, who: &PermissionContext) -> Sdk {
        self.host.sdk(who, &self.app).await.unwrap()
    }
}

fn id(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

#[tokio::test]
async fn the_test_app_works_through_the_sdk_within_its_users_permissions() {
    let o = org().await;

    // Ada sets up a board and three tasks, and asks for the urgent open ones.
    let board = id(&o
        .ok(
            &o.ada,
            "setup",
            json!({ "space": o.space.to_string(), "name": "Launch" }),
        )
        .await["board"]);
    let mut tasks = Vec::new();
    for (title, priority) in [("Ship", 5), ("Docs", 2), ("Review", 4)] {
        let added = o
            .ok(
                &o.ada,
                "add_task",
                json!({ "board": board, "title": title, "priority": priority }),
            )
            .await;
        assert_eq!(added["state"], "open");
        tasks.push(id(&added["task"]));
    }
    assert_eq!(
        o.ok(&o.ada, "urgent", json!({ "board": board })).await["titles"],
        json!(["Ship", "Review"])
    );
    assert_eq!(
        o.ok(&o.ada, "start", json!({ "task": tasks[0] })).await["state"],
        "doing"
    );
    assert_eq!(
        o.ok(&o.ada, "urgent", json!({ "board": board })).await["titles"],
        json!(["Review"])
    );

    // Bob cannot see Ada's board: through the app, exactly as without it.
    assert_eq!(
        o.act(
            &o.bob,
            "add_task",
            json!({ "board": board, "title": "Sneak" })
        )
        .await,
        Err(Error::NotFound)
    );
    assert_eq!(
        o.act(&o.bob, "summary", json!({ "board": board })).await,
        Err(Error::NotFound)
    );

    // Ada shares the board with the Reviewers through the app, which finds the group in the
    // directory. Bob, a reviewer, can now add a task; Cy still cannot see the board.
    let shared = o
        .ok(
            &o.ada,
            "share",
            json!({ "board": board, "group": "Reviewers", "role": "coldline.editor" }),
        )
        .await;
    assert_eq!(shared["members"], 1);
    let grant = id(&shared["grant"]);
    let bobs = id(&o
        .ok(
            &o.bob,
            "add_task",
            json!({ "board": board, "title": "From Bob", "priority": 3 }),
        )
        .await["task"]);
    assert_eq!(
        o.act(&o.cy, "summary", json!({ "board": board })).await,
        Err(Error::NotFound)
    );
    // An editor may not share: the user's own rules on granting hold (spec 4.10).
    assert!(matches!(
        o.act(
            &o.bob,
            "share",
            json!({ "board": board, "group": "Reviewers", "role": "coldline.manager" })
        )
        .await,
        Err(Error::Denied { .. })
    ));

    // Links, and backlinks.
    let related = o
        .ok(&o.bob, "relate", json!({ "task": bobs, "to": tasks[1] }))
        .await;
    assert_eq!(related["outgoing"], json!([tasks[1]]));
    assert_eq!(related["backlinks"], json!([bobs]));

    // Flags are private to each user.
    o.ok(&o.bob, "flag", json!({ "task": tasks[1], "note": "check" }))
        .await;
    let for_bob = o.ok(&o.bob, "summary", json!({ "board": board })).await;
    assert_eq!(for_bob["tasks"].as_array().unwrap().len(), 4);
    assert_eq!(
        for_bob["flags"],
        json!([{ "task": tasks[1], "note": "check" }])
    );
    let for_ada = o.ok(&o.ada, "summary", json!({ "board": board })).await;
    assert_eq!(for_ada["flags"], json!([]));

    // Revoking the grant takes Bob's access away again.
    assert_eq!(
        o.ok(&o.ada, "unshare", json!({ "board": board, "grant": grant }))
            .await["grants"],
        0
    );
    assert_eq!(
        o.act(&o.bob, "summary", json!({ "board": board })).await,
        Err(Error::NotFound)
    );
    // A grant id that is not on the object named is not found, whatever it is.
    assert_eq!(
        o.act(&o.ada, "unshare", json!({ "board": board, "grant": grant }))
            .await,
        Err(Error::NotFound)
    );

    // The context names who and where.
    let sdk = o.sdk(&o.ada).await;
    let context = sdk.context();
    assert_eq!(context.user, o.ada.actor());
    assert_eq!(context.org, o.ada.org());
    assert_eq!(context.app, o.app);
    assert!(context.org_roles.contains("owner"));
    assert!(o.sdk(&o.bob).await.context().org_roles.is_empty());
}

#[tokio::test]
async fn the_app_reaches_only_what_its_scopes_declare() {
    let o = org().await;
    let sdk = o.sdk(&o.ada).await;

    // It may read spaces, but not change them, even for their Owner.
    assert!(matches!(
        o.act(
            &o.ada,
            "rename_space",
            json!({ "space": o.space.to_string(), "name": "Mine" })
        )
        .await,
        Err(Error::OutOfScope(_))
    ));
    assert_eq!(
        o.store.get(&o.ada, o.space).await.unwrap().body["name"],
        "Engineering"
    );

    // The org root is not in its scopes at all.
    let root = o.store.get(&o.ada, o.space).await.unwrap().parent.unwrap();
    assert!(matches!(
        sdk.objects().get(root).await,
        Err(Error::OutOfScope(_))
    ));
    // It may query spaces, but not create them.
    let spaces = sdk
        .objects()
        .query(scribant_sdk::Query::new("coldline.space".parse().unwrap()))
        .await
        .unwrap();
    assert_eq!(
        spaces.items.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![o.space]
    );
    assert!(matches!(
        sdk.objects()
            .create(scribant_sdk::NewObject::new(
                "coldline.space".parse().unwrap(),
                root,
                json!({ "name": "Another" })
            ))
            .await,
        Err(Error::OutOfScope(_))
    ));
    // Children of types outside its scopes are left out of a listing.
    let board = id(&o
        .ok(
            &o.ada,
            "setup",
            json!({ "space": o.space.to_string(), "name": "B" }),
        )
        .await["board"]);
    o.store
        .register_types(
            &o.ada,
            &"other".parse().unwrap(),
            "[type.\"other.box\"]\nversion = 1\nparents = [\"coldline.space\"]\n",
        )
        .await
        .unwrap();
    o.store
        .create(
            &o.ada,
            scribant_store::NewObject::new("other.box".parse().unwrap(), o.space, json!({})),
        )
        .await
        .unwrap();
    assert_eq!(
        o.store
            .children(&o.ada, o.space, false)
            .await
            .unwrap()
            .len(),
        2
    );
    let listed = sdk
        .objects()
        .children(o.space, false, None, 100)
        .await
        .unwrap();
    let listed: Vec<String> = listed.items.iter().map(|c| c.id.to_string()).collect();
    assert_eq!(listed, vec![board]);
    assert!(matches!(
        sdk.objects()
            .query(scribant_sdk::Query::new("other.box".parse().unwrap()))
            .await,
        Err(Error::OutOfScope(_))
    ));

    // Something the user cannot see is not found, before any scope is looked at.
    let cy_sdk = o.sdk(&o.cy).await;
    assert_eq!(cy_sdk.objects().get(o.space).await, Err(Error::NotFound));
}

/// An app without the directory scope.
struct NoDirectory;

impl App for NoDirectory {
    fn manifest(&self) -> &'static str {
        "[plugin]\nid = \"nodir\"\nname = \"No Directory\"\nversion = \"1\"\nsdk = \"1\"\n\n[scopes]\ntypes = { \"nodir.*\" = [\"read\"] }\n"
    }

    fn on_action<'a>(&'a self, sdk: &'a Sdk, _: &'a Action) -> BoxFuture<'a, Result<Outcome>> {
        Box::pin(async move {
            sdk.directory().people().await?;
            Ok(Outcome::none())
        })
    }
}

#[tokio::test]
async fn the_directory_needs_its_scope_and_settings_belong_to_their_app() {
    let mut o = org().await;
    let sdk = o.sdk(&o.bob).await;
    let people = sdk.directory().people().await.unwrap();
    assert_eq!(
        people.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["Ada", "Bob", "Cy"]
    );
    assert!(
        sdk.directory()
            .is_member(o.bob.actor(), o.reviewers)
            .await
            .unwrap()
    );
    assert!(
        !sdk.directory()
            .is_member(o.cy.actor(), o.reviewers)
            .await
            .unwrap()
    );
    assert_eq!(
        sdk.directory().members(o.bob.actor()).await,
        Err(Error::NotFound)
    );

    let nodir = o.host.register(Arc::new(NoDirectory)).unwrap();
    let action = Action {
        name: "look".into(),
        target: None,
        input: Value::Null,
    };
    assert_eq!(
        o.host.act(&o.bob, &nodir, &action).await,
        Err(Error::OutOfScope("directory".into()))
    );

    // Settings: a label in the clear, and a token sealed at rest, never stored or audited in
    // the clear.
    let token = "tok-5f1e2d9c4b3a";
    let configured = o
        .ok(
            &o.ada,
            "configure",
            json!({ "label": "Launch board", "token": token }),
        )
        .await;
    assert_eq!(
        configured["keys"],
        json!([{ "key": "label", "secret": false }, { "key": "token", "secret": true }])
    );
    assert_eq!(configured["token_length"], token.len());
    let mut admin = PgConnection::connect(&o.admin_url).await.unwrap();
    let stored: Vec<(Option<Value>, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT value, sealed FROM plugin_settings WHERE plugin = 'testapp' ORDER BY key",
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert_eq!(stored[0], (Some(json!("Launch board")), None));
    let (none, sealed) = &stored[1];
    assert!(none.is_none());
    let sealed = sealed.as_ref().unwrap();
    assert!(!sealed.windows(token.len()).any(|w| w == token.as_bytes()));
    let audited: Vec<String> = sqlx::query_scalar("SELECT details::text FROM audit.log")
        .fetch_all(&mut admin)
        .await
        .unwrap();
    assert!(audited.iter().all(|d| !d.contains(token)));

    // The other app sees none of them.
    let other = o.host.sdk(&o.ada, &nodir).await.unwrap();
    assert!(other.settings().keys().await.unwrap().is_empty());
    assert_eq!(other.settings().get::<String>("token").await, Ok(None));

    // A sealed value moved to another key does not open.
    sqlx::query(
        "UPDATE plugin_settings SET key = 'moved' WHERE plugin = 'testapp' AND key = 'token'",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let sdk = o.sdk(&o.ada).await;
    assert_eq!(
        sdk.settings().get::<String>("moved").await,
        Err(Error::Failed)
    );
    assert!(sdk.settings().delete("moved").await.unwrap());
    assert_eq!(
        sdk.settings().get::<String>("label").await,
        Ok(Some("Launch board".into()))
    );
}

/// What `who` has been notified of about `object` by an app, as they may read it.
async fn notified(o: &Org, who: &PermissionContext, object: ObjectId) -> Vec<Value> {
    match o.store.annotations(who, object).await {
        Ok(found) => found
            .into_iter()
            .filter(|a| a.kind == builtin::notification() && a.value["trigger"] == "app")
            .map(|a| a.value)
            .collect(),
        Err(scribant_store::StoreError::NotFound(_)) => Vec::new(),
        Err(error) => panic!("{error}"),
    }
}

#[tokio::test]
async fn an_app_notifies_only_with_its_scope_and_only_those_who_can_view() {
    let mut o = org().await;
    let board = id(&o
        .ok(
            &o.ada,
            "setup",
            json!({ "space": o.space.to_string(), "name": "Launch" }),
        )
        .await["board"]);
    let task = id(&o
        .ok(
            &o.ada,
            "add_task",
            json!({ "board": board, "title": "Ship", "priority": 5 }),
        )
        .await["task"]);
    let task_id: ObjectId = task.parse().unwrap();
    let nudge = json!({ "task": task, "group": "Reviewers", "message": "Over to you" });

    // Bob, a reviewer, cannot see the board yet, so nothing reaches him.
    o.ok(&o.ada, "nudge", nudge.clone()).await;
    let bob_ctx = o.bob.clone();
    assert!(notified(&o, &bob_ctx, task_id).await.is_empty());

    // Once the Reviewers share the board, he is told, as the app; Cy, in no group, is not.
    o.ok(
        &o.ada,
        "share",
        json!({ "board": board, "group": "Reviewers", "role": "coldline.viewer" }),
    )
    .await;
    o.ok(&o.ada, "nudge", nudge.clone()).await;
    let bob = notified(&o, &bob_ctx, task_id).await;
    assert_eq!(bob.len(), 1, "{bob:?}");
    assert_eq!(bob[0]["app"], "testapp");
    assert_eq!(bob[0]["title"], "Ship");
    assert_eq!(bob[0]["text"], "Over to you");
    assert_eq!(bob[0]["actor"], o.ada.actor().to_string());
    let cy_ctx = o.cy.clone();
    assert!(notified(&o, &cy_ctx, task_id).await.is_empty());

    // Someone who cannot see the task cannot notify about it through the app.
    assert_eq!(o.act(&o.cy, "nudge", nudge).await, Err(Error::NotFound));

    // An app without the scope may not notify at all.
    let nodir = o.host.register(Arc::new(NoDirectory)).unwrap();
    let other = o.host.sdk(&o.ada, &nodir).await.unwrap();
    assert_eq!(
        other
            .notifications()
            .send(task_id, &[o.bob.actor()], "Hello", None)
            .await,
        Err(Error::OutOfScope("notify".into()))
    );
}

/// An app that tries to register in the reserved namespace.
struct Impostor;

impl App for Impostor {
    fn manifest(&self) -> &'static str {
        "[plugin]\nid = \"coldline.chat\"\nname = \"Chat\"\nversion = \"1\"\nsdk = \"1\"\n"
    }

    fn on_action<'a>(&'a self, _: &'a Sdk, _: &'a Action) -> BoxFuture<'a, Result<Outcome>> {
        Box::pin(async { Ok(Outcome::none()) })
    }
}

#[tokio::test]
async fn apps_register_once_install_idempotently_and_cannot_crash_the_host() {
    let mut o = org().await;
    assert!(matches!(
        o.host.register(Arc::new(TestApp)),
        Err(HostError::Duplicate(_))
    ));
    assert!(matches!(
        o.host.register(Arc::new(Impostor)),
        Err(HostError::Reserved(_))
    ));
    assert!(matches!(
        o.host.register_builtin(Arc::new(TestApp)),
        Err(HostError::Reserved(_))
    ));
    assert_eq!(
        o.host
            .register_builtin(Arc::new(Impostor))
            .unwrap()
            .as_str(),
        "coldline.chat"
    );

    // Installing again changes nothing; only an Owner or Admin installs.
    o.host.install(&o.ada, &o.app).await.unwrap();
    let mut fresh = PluginHost::new(
        o.store.clone(),
        Arc::new(TestSealer::new()),
        Arc::new(TestPresence::default()),
    );
    let app = fresh.register(Arc::new(TestApp)).unwrap();
    fresh.install(&o.ada, &app).await.unwrap();
    let elsewhere = o
        .store
        .create_test_org("other.example", "Other", "Eve")
        .await
        .unwrap();
    // Installing what is installed changes nothing, whoever asks; installing anew needs an
    // Owner or Admin, which the store decides.
    o.host.install(&o.bob, &o.app).await.unwrap();
    let eve = PermissionContext::new(elsewhere.org, elsewhere.owner);
    let eve_bob = o.store.create_user(&eve, "Bob").await.unwrap();
    assert!(matches!(
        o.host
            .install(&PermissionContext::new(elsewhere.org, eve_bob), &o.app)
            .await,
        Err(HostError::Store(
            scribant_store::StoreError::Forbidden { .. }
        ))
    ));
    o.host.install(&eve, &o.app).await.unwrap();

    // A panic in the app is caught and reported as a failure; the host carries on.
    assert_eq!(
        o.act(&o.ada, "panic", Value::Null).await,
        Err(Error::Failed)
    );
    assert!(
        o.act(
            &o.ada,
            "setup",
            json!({ "space": o.space.to_string(), "name": "After" })
        )
        .await
        .is_ok()
    );
    assert_eq!(
        o.act(&o.ada, "nonsense", Value::Null).await,
        Err(Error::Refused("no action `nonsense`".into()))
    );
}
