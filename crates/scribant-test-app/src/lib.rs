//! A small task-board app that does all its work through the Scribant SDK (decision 0029).
//!
//! It exists to prove the SDK: it depends on `scribant-sdk` alone, as every app must, and its
//! actions use each interface: objects and queries, links, grants, the directory, annotations,
//! notifications and settings. The plugin host's tests run it against a real store, as different users.
//!
//! Its actions take JSON input and give JSON data back:
//!
//! | Action | Input | Does |
//! | --- | --- | --- |
//! | `setup` | `space`, `name` | Creates a board in a space |
//! | `add_task` | `board`, `title`, `priority` | Creates a task on a board |
//! | `start` | `task` | Moves a task from `open` to `doing` |
//! | `urgent` | `board` | Lists the board's open tasks of priority 4 or more, most urgent first |
//! | `relate` | `task`, `to` | Links one task to another; gives both ends' links |
//! | `share` | `board`, `group`, `role` | Grants a group, found by name, a role on a board |
//! | `unshare` | `board`, `grant` | Revokes that grant |
//! | `nudge` | `task`, `group`, `message` | Notifies a group, found by name, about a task |
//! | `flag` | `task`, `note` | Flags a task for the user, privately |
//! | `configure` | `label`, `token` | Stores a label, and a token as a secret |
//! | `summary` | `board` | The board's tasks, the user's flags on them, and the label |
//! | `rename_space` | `space`, `name` | Tries to change a space, which its scopes do not allow |
//! | `panic` | | Panics, as a faulty app might |

use scribant_sdk::{
    Action, App, BoxFuture, Error, FieldName, Filter, LinkType, NewObject, Object, ObjectId, Order,
    OrderBy, Query, Result, RoleName, Sdk, TypeName, Value, json,
};

/// The app's manifest: identity, scopes, and the types and kind it declares.
pub const MANIFEST: &str = r#"
[plugin]
id        = "testapp"
name      = "Test Board"
version   = "1.0.0"
sdk       = "1"
publisher = "Scribant"

[scopes]
types     = { "testapp.*" = ["read", "write"], "coldline.space" = ["read"] }
directory = "read"
notify    = true

[type."testapp.board"]
version = 1
parents = ["coldline.space"]
capabilities = { container = [] }

[type."testapp.board".fields]
name = { kind = "text", required = true, max = 100 }

[type."testapp.task"]
version = 1
parents = ["testapp.board"]
lifecycle = { states = ["open", "doing", "done"], initial = "open", transitions = [["open", "doing"], ["doing", "done"]] }

[type."testapp.task".fields]
title    = { kind = "text", required = true, max = 200, column = true }
priority = { kind = "integer", min = 1, max = 5, column = true }

[annotation."testapp.flag"]
shared = false
on = ["testapp.task"]

[annotation."testapp.flag".fields]
note = { kind = "text", max = 200 }
"#;

/// The test app.
#[derive(Debug, Default, Clone, Copy)]
pub struct TestApp;

fn board_type() -> Result<TypeName> {
    name("testapp.board")
}

fn task_type() -> Result<TypeName> {
    name("testapp.task")
}

fn flag_kind() -> Result<TypeName> {
    name("testapp.flag")
}

fn name(text: &str) -> Result<TypeName> {
    text.parse()
        .map_err(|_| Error::Refused(format!("`{text}` is not a type name")))
}

fn text<'a>(input: &'a Value, field: &str) -> Result<&'a str> {
    input
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Refused(format!("`{field}` is missing")))
}

fn parsed<T: std::str::FromStr>(input: &Value, field: &str) -> Result<T> {
    text(input, field)?
        .parse()
        .map_err(|_| Error::Refused(format!("`{field}` is not valid")))
}

fn ids(objects: &[Object]) -> Vec<String> {
    objects.iter().map(|o| o.id.to_string()).collect()
}

impl TestApp {
    async fn setup(sdk: &Sdk, input: &Value) -> Result<Value> {
        let space: ObjectId = parsed(input, "space")?;
        let board = sdk
            .objects()
            .create(NewObject::new(
                board_type()?,
                space,
                json!({ "name": text(input, "name")? }),
            ))
            .await?;
        Ok(json!({ "board": board.id }))
    }

    async fn add_task(sdk: &Sdk, input: &Value) -> Result<Value> {
        let board: ObjectId = parsed(input, "board")?;
        let mut body = json!({ "title": text(input, "title")? });
        if let Some(priority) = input.get("priority") {
            body["priority"] = priority.clone();
        }
        let task = sdk
            .objects()
            .create(NewObject::new(task_type()?, board, body))
            .await?;
        Ok(json!({ "task": task.id, "state": task.lifecycle_state }))
    }

    async fn start(sdk: &Sdk, input: &Value) -> Result<Value> {
        let task = sdk.objects().get(parsed(input, "task")?).await?;
        let started = sdk
            .objects()
            .transition(task.id, task.version, "doing")
            .await?;
        Ok(json!({ "state": started.lifecycle_state }))
    }

    async fn urgent(sdk: &Sdk, input: &Value) -> Result<Value> {
        let board: ObjectId = parsed(input, "board")?;
        let priority: FieldName = "priority"
            .parse()
            .map_err(|_| Error::Refused("bad field".into()))?;
        let mut query = Query::new(task_type()?)
            .filter(Filter::Inside(board))
            .filter(Filter::Lifecycle("open".into()))
            .filter(Filter::Range {
                field: priority.clone(),
                min: Some(json!(4)),
                max: None,
            });
        query.order = Order {
            by: OrderBy::Field(priority),
            descending: true,
        };
        let page = sdk.objects().query(query).await?;
        let titles: Vec<Value> = page.items.iter().map(|t| t.body["title"].clone()).collect();
        Ok(json!({ "titles": titles }))
    }

    async fn relate(sdk: &Sdk, input: &Value) -> Result<Value> {
        let task: ObjectId = parsed(input, "task")?;
        let to: ObjectId = parsed(input, "to")?;
        sdk.links().link(task, to, LinkType::RelatesTo).await?;
        let outgoing = sdk.links().outgoing(task).await?;
        let backlinks = sdk.links().backlinks(to).await?;
        let ends = |links: &[(scribant_sdk::Link, Option<Object>)],
                    far: fn(&scribant_sdk::Link) -> Option<ObjectId>| {
            links
                .iter()
                .map(|(l, _)| far(l).map(|id| id.to_string()))
                .collect::<Vec<_>>()
        };
        Ok(json!({
            "outgoing": ends(&outgoing, |l| l.target),
            "backlinks": ends(&backlinks, |l| Some(l.source)),
        }))
    }

    async fn share(sdk: &Sdk, input: &Value) -> Result<Value> {
        let board: ObjectId = parsed(input, "board")?;
        let wanted = text(input, "group")?;
        let role: RoleName = parsed(input, "role")?;
        let group = sdk
            .directory()
            .groups()
            .await?
            .into_iter()
            .find(|g| g.name == wanted)
            .ok_or(Error::NotFound)?;
        let members = sdk.directory().members(group.id).await?;
        let grant = sdk
            .grants()
            .grant(board, group.id, &role, None, Some("shared by the test app"))
            .await?;
        Ok(json!({ "grant": grant.id, "members": members.len() }))
    }

    async fn unshare(sdk: &Sdk, input: &Value) -> Result<Value> {
        let board: ObjectId = parsed(input, "board")?;
        sdk.grants().revoke(board, parsed(input, "grant")?).await?;
        let left = sdk.grants().list(board).await?;
        Ok(json!({ "grants": left.len() }))
    }

    async fn nudge(sdk: &Sdk, input: &Value) -> Result<Value> {
        let task: ObjectId = parsed(input, "task")?;
        let wanted = text(input, "group")?;
        let group = sdk
            .directory()
            .groups()
            .await?
            .into_iter()
            .find(|g| g.name == wanted)
            .ok_or(Error::NotFound)?;
        let title = sdk.objects().get(task).await?.body["title"]
            .as_str()
            .unwrap_or("A task")
            .to_owned();
        sdk.notifications()
            .send(task, &[group.id], &title, Some(text(input, "message")?))
            .await?;
        Ok(Value::Null)
    }

    async fn flag(sdk: &Sdk, input: &Value) -> Result<Value> {
        let task: ObjectId = parsed(input, "task")?;
        let flag = sdk
            .annotations()
            .set(
                task,
                &flag_kind()?,
                "",
                json!({ "note": text(input, "note")? }),
            )
            .await?;
        Ok(json!({ "flag": flag.id }))
    }

    async fn configure(sdk: &Sdk, input: &Value) -> Result<Value> {
        let settings = sdk.settings();
        settings.set("label", &text(input, "label")?).await?;
        settings.set_secret("token", text(input, "token")?).await?;
        let keys: Vec<Value> = settings
            .keys()
            .await?
            .into_iter()
            .map(|k| json!({ "key": k.key, "secret": k.secret }))
            .collect();
        let token: Option<String> = settings.get("token").await?;
        Ok(json!({ "keys": keys, "token_length": token.map(|t| t.len()) }))
    }

    async fn summary(sdk: &Sdk, input: &Value) -> Result<Value> {
        let board: ObjectId = parsed(input, "board")?;
        let children = sdk.objects().children(board, false, None, 100).await?;
        let mut flags = Vec::new();
        for task in &children.items {
            for a in sdk.annotations().on(task.id).await? {
                flags.push(json!({ "task": task.id, "note": a.value["note"] }));
            }
        }
        let label: Option<String> = sdk.settings().get("label").await?;
        Ok(json!({ "tasks": ids(&children.items), "flags": flags, "label": label }))
    }

    async fn rename_space(sdk: &Sdk, input: &Value) -> Result<Value> {
        let space = sdk.objects().get(parsed(input, "space")?).await?;
        let mut patch = scribant_sdk::Map::new();
        patch.insert("name".into(), json!(text(input, "name")?));
        sdk.objects().update(space.id, space.version, patch).await?;
        Ok(Value::Null)
    }

    async fn handle(sdk: &Sdk, action: &Action) -> Result<Value> {
        let input = &action.input;
        match action.name.as_str() {
            "setup" => Self::setup(sdk, input).await,
            "add_task" => Self::add_task(sdk, input).await,
            "start" => Self::start(sdk, input).await,
            "urgent" => Self::urgent(sdk, input).await,
            "relate" => Self::relate(sdk, input).await,
            "share" => Self::share(sdk, input).await,
            "unshare" => Self::unshare(sdk, input).await,
            "nudge" => Self::nudge(sdk, input).await,
            "flag" => Self::flag(sdk, input).await,
            "configure" => Self::configure(sdk, input).await,
            "summary" => Self::summary(sdk, input).await,
            "rename_space" => Self::rename_space(sdk, input).await,
            "panic" => panic!("the test app panics on request"),
            other => Err(Error::Refused(format!("no action `{other}`"))),
        }
    }
}

impl App for TestApp {
    fn manifest(&self) -> &'static str {
        MANIFEST
    }

    fn on_action<'a>(
        &'a self,
        sdk: &'a Sdk,
        action: &'a Action,
    ) -> BoxFuture<'a, Result<scribant_sdk::Outcome>> {
        Box::pin(async move {
            let data = Self::handle(sdk, action).await?;
            Ok(scribant_sdk::Outcome::none().refresh().with_data(data))
        })
    }
}
