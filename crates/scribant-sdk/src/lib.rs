//! The Scribant SDK: the one interface apps and plugins use to read and change an org's data
//! (spec 7.3, 7.8, decision 0029).
//!
//! An app is handed an [`Sdk`] for each call it handles. Every call through it acts for one
//! user in one org, and is allowed only if both that user's permissions and the app's declared
//! scopes allow it (spec 7.4). The SDK has no other way in: an app crate depends on this crate
//! alone, and a CI rule refuses any dependency on the store or other internal crates
//! (`scripts/app-deps.mjs`).
//!
//! The interfaces follow spec 7.3:
//!
//! | Interface | What it does |
//! | --- | --- |
//! | [`Sdk::context`] | The org, the app, the acting user and their org roles, and a request id |
//! | [`Sdk::objects`] | Get, list, query, create, update, move, trash, restore, transition |
//! | [`Sdk::links`] | Link, unlink, outgoing links and backlinks |
//! | [`Sdk::grants`] | List, grant and revoke roles on objects |
//! | [`Sdk::directory`] | People and groups, group membership, and external contacts |
//! | [`Sdk::annotations`] | Set, clear and read annotations on objects |
//! | [`Sdk::notifications`] | Notifying people about an object |
//! | [`Sdk::messaging`] | Posting messages and mail with the notifications they cause, who is online, and mailboxes |
//! | [`Sdk::settings`] | The app's own small key-value store, with secrets kept sealed |
//!
//! [`input`] reads an action's JSON input. [`rich_text`] reads Scribant Rich Text, for the mentions in a message. Outbound HTTP, custom verbs, files and hooks other than actions
//! come with the WebAssembly host in Phase 2, which exposes this same surface through WIT.
//!
//! An app implements [`App`]: its manifest, and what it does when a user acts.

mod app;
mod error;
mod host;
pub mod input;
mod interfaces;

pub use app::{Action, App, Due, Outcome};
pub use error::{Error, Result};
pub use host::{Audience, Context, Host, NewMessage, NewObject, Reason, Remind};
pub use interfaces::{
    Annotations, Directory, Grants, Links, Messaging, Notifications, Objects, Settings,
};

/// Scribant Rich Text (spec 8.1, decision 0027): checking a body, and what it mentions.
pub mod rich_text {
    pub use scribant_model::rich_text::{Mentioned, Summary, plain_text, validate};
}

pub use futures::future::BoxFuture;
pub use scribant_model::{
    Annotation, AnnotationId, EmailAddress, FieldName, Filter, GrantId, Link, LinkType, Namespace,
    Object, ObjectId, Order, OrderBy, OrgId, PrincipalId, Query, QueryCursor, QueryPage, RoleName,
    State, TypeName,
};
pub use serde_json::{Map, Value, json};

use std::sync::Arc;

pub use host::MAX_DELEGATES;

/// A person in the directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// Their id.
    pub id: PrincipalId,
    /// Their name.
    pub name: String,
    /// Whether they are active.
    pub active: bool,
}

/// A group in the directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Its id.
    pub id: PrincipalId,
    /// Its name.
    pub name: String,
    /// Whether it is All Members, which holds everyone in the org (decision 0061).
    pub everyone: bool,
}

/// An external contact (spec 4.8): an outside address, which mail can name. It holds no grant,
/// is in no group and is not in the directory: it only receives mail it is addressed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    /// Its id, as mail names it.
    pub id: PrincipalId,
    /// Its address.
    pub address: EmailAddress,
    /// Its display name, if it has one.
    pub name: Option<String>,
}

/// A mailbox (spec 8.3, decisions 0065 and 0066): an address, read by its audience.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    /// The mailbox object.
    pub id: ObjectId,
    /// Its audience: the group the platform keeps for it, which mail to it is addressed to.
    pub audience: PrincipalId,
    /// For a personal mailbox, its user; `None` for a role mailbox.
    pub user: Option<PrincipalId>,
    /// For a role mailbox, the group it is linked to.
    pub group: Option<PrincipalId>,
    /// For a role mailbox, its address, without the `@`.
    pub address: Option<String>,
    /// For a role mailbox, its display name.
    pub name: Option<String>,
}

/// A change to a role mailbox: each field given is set (decision 0066).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailboxChange {
    /// A new address, without the `@`.
    pub address: Option<String>,
    /// A new display name.
    pub name: Option<String>,
    /// Another group to link it to.
    pub group: Option<PrincipalId>,
    /// Support on or off (decision 0103).
    pub support: Option<bool>,
    /// The key its tickets are numbered after, such as `SUPPORT`.
    pub ticket_key: Option<String>,
}

/// The org's home (spec 8.2, decision 0061): an open space named for the org, and its #home
/// channel, which every member is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Home {
    /// The space.
    pub space: ObjectId,
    /// Its #home channel.
    pub channel: ObjectId,
}

/// A grant of a role on an object (spec 4.10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// Its id.
    pub id: GrantId,
    /// The object.
    pub object: ObjectId,
    /// Who holds it.
    pub principal: PrincipalId,
    /// The role.
    pub role: RoleName,
    /// Who granted it.
    pub granted_by: PrincipalId,
    /// When.
    pub granted_at: time::OffsetDateTime,
    /// When it lapses, if it does.
    pub expires_at: Option<time::OffsetDateTime>,
    /// Why, if the granter said.
    pub reason: Option<String>,
    /// For an implicit grant, the field of the object it comes from (spec 4.12); it changes
    /// only with that field, and cannot be revoked.
    pub field: Option<FieldName>,
}

/// A link with the object at its far end, if the user can view it and the app may read it.
pub type Linked = (Link, Option<Object>);

/// One page of a container's children.
#[derive(Debug, Clone, PartialEq)]
pub struct Children {
    /// The children, in id order.
    pub items: Vec<Object>,
    /// Whether more follow the last one.
    pub more: bool,
}

/// A setting's key, and whether its value is secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingKey {
    /// The key.
    pub key: String,
    /// Whether the value is sealed at rest and kept out of logs.
    pub secret: bool,
}

/// The SDK as an app sees it during one call: everything it does acts for the call's user.
#[derive(Clone)]
pub struct Sdk {
    host: Arc<dyn Host>,
}

impl std::fmt::Debug for Sdk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sdk")
            .field("context", self.host.context())
            .finish_non_exhaustive()
    }
}

impl Sdk {
    /// The SDK over a host. The server makes one for each call; an app never needs to.
    #[must_use]
    pub fn new(host: Arc<dyn Host>) -> Self {
        Self { host }
    }

    /// Who and where this call is.
    #[must_use]
    pub fn context(&self) -> &Context {
        self.host.context()
    }

    /// Objects.
    #[must_use]
    pub fn objects(&self) -> Objects<'_> {
        Objects::new(self.host.as_ref())
    }

    /// Links between objects.
    #[must_use]
    pub fn links(&self) -> Links<'_> {
        Links::new(self.host.as_ref())
    }

    /// Grants on objects.
    #[must_use]
    pub fn grants(&self) -> Grants<'_> {
        Grants::new(self.host.as_ref())
    }

    /// People and groups. Needs the `directory` scope.
    #[must_use]
    pub fn directory(&self) -> Directory<'_> {
        Directory::new(self.host.as_ref())
    }

    /// Annotations on objects.
    #[must_use]
    pub fn annotations(&self) -> Annotations<'_> {
        Annotations::new(self.host.as_ref())
    }

    /// Notifying people. Needs the `notify` scope.
    #[must_use]
    pub fn notifications(&self) -> Notifications<'_> {
        Notifications::new(self.host.as_ref())
    }

    /// Posting messages. Needs `write` on the message's type.
    #[must_use]
    pub fn messaging(&self) -> Messaging<'_> {
        Messaging::new(self.host.as_ref())
    }

    /// The app's settings in this org.
    #[must_use]
    pub fn settings(&self) -> Settings<'_> {
        Settings::new(self.host.as_ref())
    }
}
