//! Scribant's Issues app (spec 8.11, decision 0104): issue lists in spaces, numbered issues with a
//! status, a severity, an assignee, a component and a milestone, and comments on them.
//!
//! It is built in, and does all its work through the SDK alone (spec 7.8, decision 0029). Its
//! types are the platform's (`scribant_model::builtin`), and belong to it: the store writes them
//! only while this app acts for someone, so the rules below hold however a client calls.
//!
//! Every action takes JSON input and gives the objects it made or changed as JSON data:
//!
//! | Action | Input | Does |
//! | --- | --- | --- |
//! | `list.create` | `id`, `space`, `name`, `key`, `description`, `components` | Makes an issue list in a space |
//! | `list.update` | `list`, `base`, `name`, `key`, `description`, `components` | Changes it |
//! | `milestone.create` | `id`, `list`, `name`, `due` | Makes a milestone in a list |
//! | `milestone.update` | `milestone`, `base`, `name`, `due`, `closed` | Changes it, or closes or reopens it |
//! | `issue.file` | `id`, `list`, `title`, `description`, `severity`, `component`, `milestone`, `assignee`, `attachments` | Files an issue, in triage |
//! | `issue.update` | `issue`, `base`, and any of `title`, `description`, `severity`, `component`, `milestone`, `assignee`, `attachments` | Changes it; a null clears a field |
//! | `issue.status` | `issue`, `status` | Moves it to `triage`, `open`, `progress`, `fixed` or `wontfix` |
//! | `comment.post` | `id`, `issue`, `body`, `attachments` | Comments on an issue |
//! | `comment.edit` | `comment`, `base`, `body`, `attachments` | Changes the author's own comment |
//! | `comment.delete` | `comment`, `base` | Moves a comment to the trash, for its author or a manager |
//!
//! The rules it keeps: an issue's component is one of its list's, its milestone is in its list,
//! and its assignee is an active person. An issue in triage that has both a severity and an
//! assignee becomes open. Whoever is assigned an issue by someone else is told, and a change of
//! status tells the issue's reporter and assignee. The store numbers each issue; its key is its
//! list's key and that number, such as `BUG-142`.

mod comments;
mod issues;
mod lists;

use scribant_sdk::{Action, App, BoxFuture, Error, Outcome, Result, Sdk, TypeName};

/// The app's manifest. Its types are built in, so it declares only who it is and what it may
/// reach: its own types, the spaces that hold issue lists, the directory, to check an assignee,
/// and notifications, to tell people of assignments and status changes.
pub const MANIFEST: &str = r#"
[plugin]
id        = "coldline.issues"
name      = "Issues"
version   = "1.0.0"
sdk       = "1"
publisher = "Scribant"

[scopes]
types     = { "coldline.issues.*" = ["read", "write"], "coldline.space" = ["read"] }
directory = "read"
notify    = true
"#;

/// The Issues app.
#[derive(Debug, Default, Clone, Copy)]
pub struct Issues;

/// The names the app uses: its types.
pub(crate) mod names {
    pub(crate) const LIST: &str = "coldline.issues.list";
    pub(crate) const MILESTONE: &str = "coldline.issues.milestone";
    pub(crate) const ISSUE: &str = "coldline.issues.issue";
    pub(crate) const COMMENT: &str = "coldline.issues.comment";
}

/// A name the app knows is valid.
pub(crate) fn name(text: &str) -> Result<TypeName> {
    text.parse().map_err(|_| {
        // The names are constants here, so this is a bug, not the user's doing.
        Error::Failed
    })
}

impl App for Issues {
    fn manifest(&self) -> &'static str {
        MANIFEST
    }

    fn on_action<'a>(&'a self, sdk: &'a Sdk, action: &'a Action) -> BoxFuture<'a, Result<Outcome>> {
        Box::pin(async move {
            let input = &action.input;
            let data = match action.name.as_str() {
                "list.create" => lists::create(sdk, input).await?,
                "list.update" => lists::update(sdk, input).await?,
                "milestone.create" => lists::create_milestone(sdk, input).await?,
                "milestone.update" => lists::update_milestone(sdk, input).await?,
                "issue.file" => issues::file(sdk, input).await?,
                "issue.update" => issues::update(sdk, input).await?,
                "issue.status" => issues::status(sdk, input).await?,
                "comment.post" => comments::post(sdk, input).await?,
                "comment.edit" => comments::edit(sdk, input).await?,
                "comment.delete" => comments::delete(sdk, input).await?,
                other => return Err(Error::Refused(format!("Issues has no action `{other}`"))),
            };
            Ok(Outcome::none().with_data(data))
        })
    }
}
